//! A controller that is not there: to see how the recording goes, and to test the arithmetic of `check`
//! on numbers that are known beforehand. It does what the screen asks for.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::devices::Event;
use crate::model::{Axes, Model, Round, Step};

/// The demo's reports come this often.
const INTERVAL: Duration = Duration::from_millis(4);
/// The demo's "Steam gamepad" is this far behind.
const BEHIND: Duration = Duration::from_millis(8);
/// Every report with this number is lost on the way.
pub const LOST_EVERY: u32 = 100;

/// The hand gets to the control in this time.
const REACH: f32 = 900.0;

/// How long the hand takes for the step, in milliseconds. After a pause it does it again, like a person whose press
/// did not count: on a busy computer a short press can fall between two reports.
fn length(step: &Step) -> f32 {
    let action = if let Some(times) = step.press {
        420.0 * times as f32
    } else if let Some(secs) = step.hold {
        secs * 1000.0 + 300.0
    } else if step.round.is_empty() {
        return f32::INFINITY;
    } else {
        1700.0
    };
    REACH + action + 1000.0
}

/// The buttons and the axes, so many milliseconds after the step began.
pub fn state(step: &Step, ms: f32) -> (u32, Axes) {
    let (bit, mut axes) = (step.bit.unwrap_or(0), Axes::default());
    let ms = ms - REACH;
    if ms < 0.0 {
        return (0, axes);
    }
    if let Some(times) = step.press {
        let (period, down) = if times > 3 { (200.0, 110.0) } else { (420.0, 240.0) };
        let into = ms % period;
        let pressed = ms < period * times as f32 && into < down;
        for (index, id) in ["l2", "r2"].into_iter().enumerate() {
            if step.id == id && pressed {
                axes.triggers[index] = (into / 120.0).min(1.0);
            }
        }
        return (if pressed { bit } else { 0 }, axes);
    }
    if let Some(secs) = step.hold {
        let held = ms < secs * 1000.0 + 300.0;
        if held {
            (axes.left_stick, axes.left_pad) = ([-0.9, 0.0], [0.3, 0.2]);
        }
        return (if held { bit } else { 0 }, axes);
    }
    if step.round.is_empty() || ms > 1700.0 {
        return (0, axes);
    }
    let (y, x) = (ms / 1500.0 * std::f32::consts::TAU).sin_cos();
    for round in &step.round {
        let place = match round {
            Round::LeftStick => &mut axes.left_stick,
            Round::RightStick => &mut axes.right_stick,
            Round::LeftPad => &mut axes.left_pad,
            Round::RightPad => &mut axes.right_pad,
        };
        *place = [0.9 * x, 0.9 * y];
    }
    (bit, axes)
}

/// A state report as the controller sends it.
pub fn report(model: Model, number: u32, micros: u32, buttons: u32, axes: &Axes) -> Vec<u8> {
    let mut bytes = vec![0; if model == Model::Y2026 { 46 } else { 64 }];
    let mut put = |at: usize, pair: [f32; 2]| {
        for (index, value) in pair.into_iter().enumerate() {
            bytes[at + 2 * index..][..2].copy_from_slice(&((value * 32767.0) as i16).to_le_bytes());
        }
    };
    match model {
        Model::Y2026 => {
            for (at, pair) in [
                (6, axes.triggers),
                (10, axes.left_stick),
                (14, axes.right_stick),
                (18, axes.left_pad),
                (24, axes.right_pad),
            ] {
                put(at, pair);
            }
            bytes[0] = 0x45;
            bytes[1] = number as u8;
            bytes[2..6].copy_from_slice(&buttons.to_le_bytes());
            bytes[30..34].copy_from_slice(&micros.to_le_bytes());
        }
        Model::Y2015 => {
            let both = buttons & 0x0080_0000 != 0;
            let finger = buttons & 0x0008_0000 != 0 || both && number.is_multiple_of(2);
            put(16, if finger { axes.left_pad } else { axes.left_stick });
            put(20, axes.right_pad);
            bytes[..4].copy_from_slice(&[1, 0, 1, 0x3c]);
            bytes[4..8].copy_from_slice(&number.to_le_bytes());
            bytes[8..11].copy_from_slice(&buttons.to_le_bytes()[..3]);
            bytes[10] |= if finger { 0x08 } else { 0 };
            bytes[11..13].copy_from_slice(&axes.triggers.map(|pulled| (pulled * 255.0) as u8));
        }
    }
    bytes
}

/// Plays the step the recording is at.
pub fn play(
    model: Model,
    pace: f32,
    current: Arc<AtomicUsize>,
    to: Sender<Event>,
    stop: Arc<AtomicBool>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let steps = model.steps();
        let start = Instant::now();
        let (mut index, mut began) = (0, start);
        let mut twin: Vec<(Instant, i32)> = Vec::new();
        let (mut number, mut held) = (0_u32, 0);
        while !stop.load(Ordering::Relaxed) {
            let at = Instant::now();
            let now = current.load(Ordering::Relaxed);
            if now != index {
                (index, began) = (now, at);
            }
            let mut ms = began.elapsed().as_secs_f32() * 1000.0 / pace;
            if ms > length(&steps[index]) {
                (began, ms) = (at, 0.0);
            }
            let (buttons, axes) = state(&steps[index], ms);
            if buttons != held {
                held = buttons;
                twin.push((at + BEHIND, i32::from(buttons != 0)));
            }
            number += 1;
            if !number.is_multiple_of(LOST_EVERY) {
                let bytes = report(model, number, start.elapsed().as_micros() as u32, buttons, &axes);
                if to.send(Event::Report { device: 0, at, bytes }).is_err() {
                    return;
                }
            }
            twin.retain(|&(due, value)| {
                let waits = due > at;
                if !waits {
                    let value = json!({"kind": 1, "code": 304, "value": value});
                    let _ = to.send(Event::Twin { at: due, value });
                }
                waits
            });
            thread::sleep(INTERVAL.mul_f32(pace.max(0.1)));
        }
    })
}
