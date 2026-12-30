//! The recording: ask for one control after another and write down everything that comes, with its time.
//!
//! The steps go by the clock, not by a key. In its mouse mode the controller itself presses Enter, Esc and
//! the arrows, so a key could not tell the person from the controller.

use std::io::{self, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::devices::{Event, hex};
use crate::model::{Model, Step};

/// If the controller has said nothing for this many steps, it is not going to.
const SILENT_STEPS: usize = 6;

/// What the recording needs from the screen. The tests have their own.
pub trait Screen {
    fn step(&mut self, number: usize, of: usize, step: &Step);
    fn tick(&mut self, left: Duration);
    /// Has the person asked to stop?
    fn stopped(&mut self) -> bool;
}

#[derive(Debug, PartialEq, Eq)]
pub enum End {
    Done,
    Silent,
    Stopped,
}

pub struct Session<'a, W: Write> {
    pub model: Model,
    pub steps: &'a [Step],
    /// Less than 1 in the demo and in the tests: the steps are shorter, the screen counts their usual seconds.
    pub pace: f32,
    pub start: Instant,
    pub events: &'a Receiver<Event>,
    pub file: W,
    pub reports: u64,
}

impl<W: Write> Session<'_, W> {
    pub fn line(&mut self, value: &Value) -> io::Result<()> {
        writeln!(self.file, "{value}")
    }

    fn time(&self, at: Instant) -> u64 {
        at.saturating_duration_since(self.start).as_micros() as u64
    }

    pub fn run(&mut self, screen: &mut dyn Screen) -> io::Result<End> {
        let steps = self.steps;
        for (index, step) in steps.iter().enumerate() {
            if index == SILENT_STEPS && self.reports == 0 {
                return self.end(End::Silent);
            }
            screen.step(index + 1, steps.len(), step);
            let now = Instant::now();
            self.line(&json!({"t": self.time(now), "step": step.id}))?;
            let until = now + Duration::from_secs_f32(step.secs * self.pace);
            while let Some(left) = until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) {
                screen.tick(left.div_f32(self.pace));
                if screen.stopped() {
                    return self.end(End::Stopped);
                }
                self.take(until.min(Instant::now() + Duration::from_millis(100)))?;
            }
        }
        self.end(End::Done)
    }

    /// Write what comes until this moment.
    fn take(&mut self, until: Instant) -> io::Result<()> {
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(left) {
                Ok(event) => self.write(event)?,
                Err(RecvTimeoutError::Timeout) => return Ok(()),
                Err(RecvTimeoutError::Disconnected) => {
                    std::thread::sleep(left);
                    return Ok(());
                }
            }
            if left.is_zero() {
                return Ok(());
            }
        }
    }

    fn write(&mut self, event: Event) -> io::Result<()> {
        let value = match event {
            Event::Report { device, at, bytes } => {
                self.reports += 1;
                let t = self.time(at);
                if self.model.is_state(&bytes) {
                    json!({"t": t, "d": device, "r": hex(&bytes)})
                } else {
                    let kind = hex(&bytes[..bytes.len().min(3)]);
                    json!({"t": t, "d": device, "other": kind, "length": bytes.len()})
                }
            }
            Event::Gone { device, at } => json!({"t": self.time(at), "d": device, "gone": true}),
            Event::Twin { at, value } => json!({"t": self.time(at), "twin": value}),
        };
        self.line(&value)
    }

    fn end(&mut self, end: End) -> io::Result<End> {
        while let Ok(event) = self.events.try_recv() {
            self.write(event)?;
        }
        let word = match end {
            End::Done => "done",
            End::Silent => "silent",
            End::Stopped => "stopped",
        };
        self.line(&json!({"t": self.time(Instant::now()), "end": word, "reports": self.reports}))?;
        self.file.flush()?;
        Ok(end)
    }
}
