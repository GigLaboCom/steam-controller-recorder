//! The recording: ask for one control after another and write down everything that comes, with its time.
//!
//! A step is over when its control was used, so there is no hurry. The controller itself moves the mouse and
//! presses keys meanwhile, so the screen must not take its clicks for the person's: see `Progress::busy`.

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::devices::{Event, hex};
use crate::model::{Axes, Model, Step};

/// After a step the screen shows for this long that it worked.
const PRAISE: Duration = Duration::from_millis(450);
/// A click this soon after a button of the controller is the controller's own.
const OWN_CLICK: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Done,
    /// Not one report about buttons came, and the person ended it.
    Silent,
    Stopped,
    /// The controller or its receiver was taken out.
    Gone,
}

/// What the screen shows.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub step: usize,
    /// How much of the step is done, from 0 to 1.
    pub part: f32,
    pub presses: u32,
    /// The directions that were gone through, a bit for each, for each thing to go round.
    pub round: Vec<u8>,
    /// The step is over, the next one comes in a moment.
    pub passed: bool,
    /// The bit of the last button that was pressed instead of the asked one.
    pub wrong: Option<u32>,
    pub buttons: u32,
    pub axes: Axes,
    /// How many reports about buttons and axes came.
    pub states: u64,
    /// Has a button of the controller changed just now?
    pub busy: bool,
}

/// One step on its way.
struct Task<'a> {
    step: &'a Step,
    touches: u32,
    presses: u32,
    round: Vec<u8>,
    wrong: Option<u32>,
    /// Since when the bit is held, or nothing was touched.
    since: Instant,
    held: Duration,
}

impl<'a> Task<'a> {
    fn new(step: &'a Step, touches: u32, now: Instant) -> Self {
        Self {
            step,
            touches,
            presses: 0,
            round: vec![0; step.round.len()],
            wrong: None,
            since: now,
            held: Duration::ZERO,
        }
    }

    fn feed(&mut self, now: Instant, before: u32, buttons: u32, axes: &Axes) {
        let (down, up) = (buttons & !before, before & !buttons);
        let bit = self.step.bit.unwrap_or(0);
        if self.step.still.is_some() && before != buttons {
            self.since = now;
        }
        if self.step.hold.is_some() {
            if buttons & before & bit != 0 {
                self.held += now.saturating_duration_since(self.since);
            }
            self.since = now;
        }
        if self.step.press.is_some() {
            if up & bit != 0 {
                self.presses += 1;
            }
            let other = down & !bit & !self.touches;
            if down & bit != 0 {
                self.wrong = None;
            } else if other != 0 {
                self.wrong = Some(1 << other.trailing_zeros());
            }
        }
        for (seen, &what) in self.round.iter_mut().zip(&self.step.round) {
            if let Some(direction) = what.direction(axes.of(what)) {
                *seen |= 1 << direction;
            }
        }
    }

    /// From 0 to 1. `pace` is less than 1 only in the demo and in the tests.
    fn part(&self, now: Instant, pace: f32) -> f32 {
        let part = if let Some(times) = self.step.press {
            self.presses as f32 / times as f32
        } else if let Some(secs) = self.step.still {
            now.saturating_duration_since(self.since).as_secs_f32() / (secs * pace)
        } else if let Some(secs) = self.step.hold {
            self.held.as_secs_f32() / (secs * pace)
        } else {
            self.round.iter().map(|seen| seen.count_ones()).sum::<u32>() as f32 / (8 * self.round.len()) as f32
        };
        part.min(1.0)
    }
}

pub struct Session<'a, W: Write> {
    pub model: Model,
    pub steps: &'a [Step],
    pub pace: f32,
    pub start: Instant,
    pub events: &'a Receiver<Event>,
    pub file: W,
    pub reports: u64,
    /// How many parts of the controller are listened to. None for the made-up one.
    pub parts: Option<usize>,
    /// The number of the step, for the made-up controller.
    pub current: Arc<AtomicUsize>,
}

impl<W: Write> Session<'_, W> {
    pub fn line(&mut self, value: &Value) -> io::Result<()> {
        writeln!(self.file, "{value}")
    }

    fn time(&self, at: Instant) -> u64 {
        at.saturating_duration_since(self.start).as_micros() as u64
    }

    pub fn run(&mut self, show: &mut dyn FnMut(&Progress)) -> io::Result<End> {
        let steps = self.steps;
        let mut progress = Progress::default();
        // A receiver can have several controllers.
        let mut each: BTreeMap<usize, u32> = BTreeMap::new();
        let mut changed: Option<Instant> = None;
        let mut gone = 0;
        for (index, step) in steps.iter().enumerate() {
            let now = Instant::now();
            let mut task = Task::new(step, self.model.touches(), now);
            let mut passed: Option<Instant> = None;
            self.current.store(index, Ordering::Relaxed);
            self.line(&json!({"t": self.time(now), "step": step.id}))?;
            // Whatever happens next, what is recorded so far is in the file.
            self.file.flush()?;
            loop {
                let event = match self.events.recv_timeout(Duration::from_millis(15)) {
                    Ok(event) => Some(event),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return self.end(End::Gone),
                };
                let mut now = Instant::now();
                match event {
                    Some(Event::Skip) => {
                        self.line(&json!({"t": self.time(now), "skipped": step.id}))?;
                        break;
                    }
                    Some(Event::Stop) => {
                        return self.end(if progress.states == 0 { End::Silent } else { End::Stopped });
                    }
                    Some(event) => {
                        gone += usize::from(matches!(event, Event::Gone { .. }));
                        if let Event::Report { device, at, bytes } = &event
                            && let Some(buttons) = self.model.buttons(bytes)
                        {
                            now = *at;
                            progress.states += 1;
                            self.model.axes(bytes, &mut progress.axes);
                            let before = progress.buttons;
                            each.insert(*device, buttons);
                            progress.buttons = each.values().fold(0, |all, one| all | one);
                            if before != progress.buttons {
                                changed = Some(*at);
                            }
                            if passed.is_none() {
                                task.feed(*at, before, progress.buttons, &progress.axes);
                            }
                        }
                        self.write(event)?;
                        if self.parts.is_some_and(|parts| gone >= parts) {
                            return self.end(End::Gone);
                        }
                    }
                    None => {}
                }
                progress.step = index;
                progress.part = if passed.is_some() { 1.0 } else { task.part(now, self.pace) };
                progress.presses = task.presses;
                progress.round.clone_from(&task.round);
                progress.wrong = task.wrong;
                progress.busy = changed.is_some_and(|at| at.elapsed() < OWN_CLICK);
                if passed.is_none() && progress.part >= 1.0 {
                    passed = Some(Instant::now());
                }
                progress.passed = passed.is_some();
                show(&progress);
                if passed.is_some_and(|at| at.elapsed() >= PRAISE.mul_f32(self.pace)) {
                    break;
                }
            }
        }
        self.end(End::Done)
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
            Event::Inputs { at, list } => json!({"t": self.time(at), "inputs": list}),
            Event::Skip | Event::Stop => return Ok(()),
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
            End::Gone => "gone",
        };
        self.line(&json!({"t": self.time(Instant::now()), "end": word, "reports": self.reports}))?;
        self.file.flush()?;
        Ok(end)
    }
}
