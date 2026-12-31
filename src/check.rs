//! What a recording says: which controls answered, how often reports come, how many are lost, how evenly
//! they arrive, and how far Steam's gamepad is behind the controller itself.

use std::collections::BTreeMap;
use std::fmt::Write;

use serde_json::Value;

use crate::devices::unhex;
use crate::model::{Model, Step};

/// A gap longer than this is a pause, not a late report, in microseconds.
const PAUSE: u64 = 100_000;
/// Steam's gamepad has to answer a press within this time to count as its answer.
const ANSWER: u64 = 500_000;
/// The two clocks drift apart, so the best delivery is looked for again in every such span.
const DRIFT_SPAN: u64 = 2_000_000;

struct Report {
    t: u64,
    bytes: Vec<u8>,
}

pub struct Recording {
    head: Value,
    model: Model,
    devices: BTreeMap<u64, Vec<Report>>,
    others: BTreeMap<String, u64>,
    /// When a step began, and its name.
    steps: Vec<(u64, String)>,
    /// When a button of Steam's gamepad went down.
    twin: Vec<u64>,
    end: String,
}

pub fn read(text: &str) -> Result<Recording, String> {
    let mut lines = text.lines().enumerate();
    let (_, first) = lines.next().ok_or("the file is empty")?;
    let head: Value = serde_json::from_str(first).map_err(|error| format!("line 1: {error}"))?;
    if head["format"] != 1 {
        return Err("this is not a recording of format 1".into());
    }
    let model = head["model"].as_str().and_then(Model::from_name).ok_or("the model is not known")?;
    let mut all = Recording {
        head,
        model,
        devices: BTreeMap::new(),
        others: BTreeMap::new(),
        steps: Vec::new(),
        twin: Vec::new(),
        end: "cut off".into(),
    };
    let mut held: BTreeMap<u64, u64> = BTreeMap::new();
    for (index, line) in lines {
        let value: Value = serde_json::from_str(line).map_err(|error| format!("line {}: {error}", index + 1))?;
        let t = value["t"].as_u64().unwrap_or(0);
        if let Some(bytes) = value["r"].as_str() {
            let bytes = unhex(bytes).ok_or_else(|| format!("line {}: not hex", index + 1))?;
            all.devices.entry(value["d"].as_u64().unwrap_or(0)).or_default().push(Report { t, bytes });
        } else if let Some(kind) = value["other"].as_str() {
            *all.others.entry(kind.into()).or_default() += 1;
        } else if let Some(step) = value["step"].as_str() {
            all.steps.push((t, step.into()));
        } else if let Some(end) = value["end"].as_str() {
            all.end = end.into();
        } else if let Some(twin) = value.get("twin") {
            if twin["kind"] == 1 && twin["value"] == 1 {
                all.twin.push(t);
            } else if let Some(buttons) = twin["buttons"].as_u64() {
                let before = held.insert(twin["slot"].as_u64().unwrap_or(0), buttons).unwrap_or(0);
                if buttons & !before != 0 {
                    all.twin.push(t);
                }
            }
        }
    }
    // Each thread is in order, but the threads are not in order with each other.
    all.devices.values_mut().for_each(|reports| reports.sort_by_key(|report| report.t));
    all.twin.sort_unstable();
    Ok(all)
}

/// Times in microseconds, from the smallest.
#[derive(Debug, Default)]
pub struct Spread(Vec<u64>);

impl Spread {
    fn of(mut values: Vec<u64>) -> Self {
        values.sort_unstable();
        Self(values)
    }

    /// In milliseconds.
    pub fn at(&self, share: f64) -> f64 {
        let last = self.0.len().saturating_sub(1);
        self.0.get((last as f64 * share).round() as usize).map_or(0.0, |&value| value as f64 / 1000.0)
    }
}

pub struct Timing {
    pub reports: usize,
    pub per_second: f64,
    pub interval: Spread,
    pub pauses: usize,
    /// None when the counter does not go up by one, so it cannot tell.
    pub lost: Option<u64>,
    /// How much later than the best delivery nearby. None without a clock in the reports.
    pub late: Option<Spread>,
}

fn timing(model: Model, reports: &[Report]) -> Timing {
    let gaps: Vec<u64> = reports.windows(2).map(|two| two[1].t - two[0].t).collect();
    let (even, pauses): (Vec<u64>, Vec<u64>) = gaps.into_iter().partition(|&gap| gap <= PAUSE);
    let active: u64 = even.iter().sum();
    Timing {
        reports: reports.len(),
        per_second: if active == 0 { 0.0 } else { even.len() as f64 * 1e6 / active as f64 },
        interval: Spread::of(even),
        pauses: pauses.len(),
        lost: lost(model, reports),
        late: late(model, reports),
    }
}

fn lost(model: Model, reports: &[Report]) -> Option<u64> {
    let steps: Vec<u64> = reports
        .windows(2)
        // After a pause a short counter may have gone round, so it says nothing.
        .filter(|two| two[1].t - two[0].t <= PAUSE)
        .filter_map(|two| {
            let (before, size) = model.counter(&two[0].bytes)?;
            let (after, _) = model.counter(&two[1].bytes)?;
            Some((u64::from(after) + size - u64::from(before)) % size)
        })
        .collect();
    let by_one = steps.iter().filter(|&&step| step == 1).count();
    (by_one * 2 > steps.len()).then(|| steps.iter().map(|step| step.saturating_sub(1)).sum())
}

fn late(model: Model, reports: &[Report]) -> Option<Spread> {
    let mut clock = 0_u64;
    let mut last = None;
    let mut spans: BTreeMap<u64, Vec<i64>> = BTreeMap::new();
    for report in reports {
        let now = model.clock(&report.bytes)?;
        clock += u64::from(now.wrapping_sub(last.unwrap_or(now)));
        last = Some(now);
        spans.entry(report.t / DRIFT_SPAN).or_default().push(report.t as i64 - clock as i64);
    }
    if clock == 0 {
        return None;
    }
    let late = spans.values().flat_map(|span| {
        let best = span.iter().min().copied().unwrap_or(0);
        span.iter().map(move |delay| (delay - best) as u64)
    });
    Some(Spread::of(late.collect()))
}

pub struct Control {
    pub id: String,
    pub reports: usize,
    /// None when the step asks for no single button.
    pub seen: Option<bool>,
    pub presses: Vec<Press>,
    pub asked: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    pub down: u64,
    pub up: Option<u64>,
}

fn presses(model: Model, reports: &[&Report], bit: u32) -> Vec<Press> {
    let mut found: Vec<Press> = Vec::new();
    let mut held = false;
    for report in reports {
        let Some(buttons) = model.buttons(&report.bytes) else { continue };
        let now = buttons & bit != 0;
        if now && !held {
            found.push(Press { down: report.t, up: None });
        } else if held
            && !now
            && let Some(last) = found.last_mut()
        {
            last.up = Some(report.t);
        }
        held = now;
    }
    found
}

impl Recording {
    pub fn timings(&self) -> Vec<(u64, Timing)> {
        self.devices.iter().map(|(&device, reports)| (device, timing(self.model, reports))).collect()
    }

    pub fn controls(&self) -> Vec<Control> {
        let known: BTreeMap<String, Step> =
            self.model.steps().into_iter().map(|step| (step.id.clone(), step)).collect();
        let mut controls = Vec::new();
        for (index, (from, id)) in self.steps.iter().enumerate() {
            let to = self.steps.get(index + 1).map_or(u64::MAX, |next| next.0);
            let bit = known.get(id).and_then(|step| step.bit);
            let mut count = 0;
            let mut found = Vec::new();
            for reports in self.devices.values() {
                let here: Vec<&Report> = reports.iter().filter(|report| (*from..to).contains(&report.t)).collect();
                count += here.len();
                found.extend(bit.into_iter().flat_map(|bit| presses(self.model, &here, bit)));
            }
            controls.push(Control {
                id: id.clone(),
                reports: count,
                seen: bit.map(|_| !found.is_empty()),
                presses: found,
                asked: known.get(id).and_then(|step| step.press),
            });
        }
        controls
    }

    /// How long after the controller Steam's gamepad showed the same press, and how many it did not show.
    pub fn behind(&self, controls: &[Control]) -> Option<(Spread, usize)> {
        if self.twin.is_empty() {
            return None;
        }
        let (mut delays, mut missed) = (Vec::new(), 0);
        let mut next = 0;
        let compared = controls.iter().filter(|one| ["a", "b", "x", "y", "fast"].contains(&one.id.as_str()));
        for press in compared.flat_map(|one| &one.presses) {
            next += self.twin[next..].partition_point(|&t| t < press.down);
            match self.twin.get(next) {
                Some(&t) if t - press.down <= ANSWER => {
                    delays.push(t - press.down);
                    next += 1;
                }
                _ => missed += 1,
            }
        }
        Some((Spread::of(delays), missed))
    }

    /// For the person who recorded: did it work, and what was missed.
    pub fn short(&self) -> String {
        let count: usize = self.devices.values().map(Vec::len).sum();
        if count == 0 {
            return "The controller sent nothing. That is a useful answer too, please send it.".into();
        }
        let controls = self.controls();
        let asked = controls.iter().filter(|one| one.seen.is_some()).count();
        let silent: Vec<&str> =
            controls.iter().filter(|one| one.seen == Some(false)).map(|one| one.id.as_str()).collect();
        if silent.is_empty() {
            return format!("All {asked} controls answered, {count} reports.");
        }
        let mut out = format!("{} of {asked} controls answered, {count} reports.", asked - silent.len());
        // A long list is not somebody's slip, and it says nothing to the person.
        if silent.len() <= 5 {
            out += " These did not:";
            for step in self.model.steps().iter().filter(|step| silent.contains(&step.id.as_str())) {
                let _ = write!(out, "\n  {}", step.name);
            }
        }
        out
    }

    pub fn say(&self) -> String {
        let mut out = String::new();
        let word = |key: &str| self.head[key].as_str().unwrap_or("unknown").to_owned();
        // The first version wrote true or false here.
        let old = if self.head["steam"] == true { "running" } else { "closed" };
        let steam = self.head["steam"].as_str().unwrap_or(old);
        let _ = writeln!(out, "Controller {}, {}; {}; Steam {steam}", word("model"), word("path"), word("system"));
        if self.head["demo"] == true {
            let _ = writeln!(out, "THIS IS A DEMO: there was no controller");
        }
        let _ = writeln!(out, "The recording is {}\n", if self.end == "done" { "whole" } else { &self.end });

        let timings = self.timings();
        if timings.is_empty() {
            let _ = writeln!(out, "Reports: none. The controller sends nothing by itself. That is an answer too.");
        }
        for (device, one) in &timings {
            let _ = writeln!(out, "Part {device}: {} reports, {:.0} a second", one.reports, one.per_second);
            let gap = &one.interval;
            let _ = writeln!(
                out,
                "  between reports, ms: usual {:.1}, 95% under {:.1}, 99% under {:.1}, longest {:.1}; pauses: {}",
                gap.at(0.5),
                gap.at(0.95),
                gap.at(0.99),
                gap.at(1.0),
                one.pauses
            );
            let lost = one.lost.map_or("the counter does not say".into(), |lost| lost.to_string());
            let _ = writeln!(out, "  lost reports: {lost}");
            if let Some(late) = &one.late {
                let _ = writeln!(
                    out,
                    "  later than the best delivery, ms: usual {:.1}, 95% under {:.1}, 99% under {:.1}",
                    late.at(0.5),
                    late.at(0.95),
                    late.at(0.99)
                );
            }
        }
        for (kind, count) in &self.others {
            let _ = writeln!(out, "Reports of another kind, {kind}...: {count}");
        }

        let controls = self.controls();
        let _ = writeln!(out, "\nControls:");
        for one in &controls {
            let answer = match one.seen {
                Some(true) => "yes",
                Some(false) => "NO",
                None => "-",
            };
            let shortest = one.presses.iter().filter_map(|press| Some(press.up? - press.down)).min();
            let _ = write!(out, "  {:<16} {answer:<4} {:>5} reports", one.id, one.reports);
            if one.seen == Some(true) {
                let asked = one.asked.map_or(String::new(), |asked| format!(" of {asked}"));
                let _ = write!(out, ", presses: {}{asked}", one.presses.len());
            }
            if let Some(shortest) = shortest {
                let _ = write!(out, ", shortest {:.0} ms", shortest as f64 / 1000.0);
            }
            let _ = writeln!(out);
        }

        match self.behind(&controls) {
            Some((delay, missed)) => {
                let _ = writeln!(
                    out,
                    "\nSteam's gamepad is behind the controller, ms: usual {:.1}, 95% under {:.1}; presses it did not show: {missed}",
                    delay.at(0.5),
                    delay.at(0.95)
                );
            }
            None => {
                let refused =
                    self.head["inputs_before"].as_array().into_iter().flatten().any(|one| one["readable"] == false);
                let why = if refused {
                    "the system does not let it be read"
                } else {
                    "no presses came from it. It sends them only to a program that Steam started"
                };
                let _ = writeln!(out, "\nSteam's gamepad: {why}.");
            }
        }
        out
    }
}
