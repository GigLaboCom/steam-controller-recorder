//! A controller that is not there: to see how the recording goes, and to test the arithmetic of `check`
//! on numbers that are known beforehand.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::devices::Event;
use crate::model::Step;

/// The demo's steps are this much shorter: nobody has to press anything.
pub const PACE: f32 = 0.25;
/// The demo's reports come this often.
pub const INTERVAL: Duration = Duration::from_millis(4);
/// The demo's "Steam gamepad" is this far behind.
pub const BEHIND: Duration = Duration::from_millis(8);
/// Every report with this number is lost on the way.
pub const LOST_EVERY: u32 = 100;

/// A state report of the 2026 controller, the kind it sends over a cable.
pub fn report(number: u32, micros: u32, buttons: u32) -> Vec<u8> {
    let mut bytes = vec![0; 46];
    bytes[0] = 0x45;
    bytes[1] = number as u8;
    bytes[2..6].copy_from_slice(&buttons.to_le_bytes());
    bytes[30..34].copy_from_slice(&micros.to_le_bytes());
    bytes
}

/// Is the button down at this moment of the step? A press of 80 ms every 400 ms, after half a second.
pub fn pressed(step: &Step, into: Duration, pace: f32) -> bool {
    let ms = into.as_secs_f32() * 1000.0 / pace;
    let press = ((ms - 500.0) / 400.0).floor();
    ms >= 500.0 && press < step.presses.unwrap_or(1) as f32 && (ms - 500.0) % 400.0 < 80.0
}

/// Plays all the steps by the same clock as the recording.
pub fn play(steps: Vec<Step>, pace: f32, to: Sender<Event>, stop: Arc<AtomicBool>) -> JoinHandle<()> {
    thread::spawn(move || {
        let start = Instant::now();
        let mut twin: Vec<(Instant, i32)> = Vec::new();
        let (mut number, mut held) = (0_u32, false);
        let mut step_start = start;
        for step in &steps {
            let length = Duration::from_secs_f32(step.secs * pace);
            while step_start.elapsed() < length && !stop.load(Ordering::Relaxed) {
                let down = step.bit.is_some() && pressed(step, step_start.elapsed(), pace);
                let at = Instant::now();
                if down != held {
                    held = down;
                    twin.push((at + BEHIND, i32::from(down)));
                }
                number += 1;
                if !number.is_multiple_of(LOST_EVERY) {
                    let buttons = if down { step.bit.unwrap_or(0) } else { 0 };
                    let bytes = report(number, start.elapsed().as_micros() as u32, buttons);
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
                thread::sleep(INTERVAL);
            }
            step_start += length;
        }
    })
}
