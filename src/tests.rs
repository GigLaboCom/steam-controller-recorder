//! The whole way of a recording, with the made-up controller.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::devices::{self, Event};
use crate::model::{Axes, Model, Step};
use crate::record::{End, Progress, Session};
use crate::{check, demo};

fn head(model: Model) -> Value {
    json!({"format": 1, "model": model.name(), "path": "cable", "system": "test", "steam": false, "demo": true})
}

fn session<'a>(steps: &'a [Step], events: &'a Receiver<Event>, pace: f32) -> Session<'a, Vec<u8>> {
    let start = Instant::now();
    let current = Arc::new(AtomicUsize::new(0));
    Session { model: Model::Y2026, steps, pace, start, events, file: Vec::new(), reports: 0, parts: None, current }
}

fn send(to: &Sender<Event>, buttons: u32) {
    let bytes = demo::report(Model::Y2026, 1, 0, buttons, &Axes::default());
    to.send(Event::Report { device: 0, at: Instant::now(), bytes }).unwrap();
}

/// Only these steps, by their names.
fn steps(names: &[&str]) -> Vec<Step> {
    Model::Y2026.steps().into_iter().filter(|step| names.contains(&step.id.as_str())).collect()
}

/// A recording made without a clock: 4 ms between reports, each 100th lost, Steam 8 ms behind.
fn exact() -> String {
    let mut lines = vec![head(Model::Y2026).to_string()];
    let (mut t, mut number, mut held) = (0_u64, 0_u32, 0);
    for step in &Model::Y2026.steps() {
        lines.push(json!({"t": t, "step": step.id}).to_string());
        for into in (0..4000).step_by(4) {
            let (buttons, axes) = demo::state(step, into as f32);
            number += 1;
            if !number.is_multiple_of(demo::LOST_EVERY) {
                let bytes = demo::report(Model::Y2026, number, t as u32, buttons, &axes);
                lines.push(json!({"t": t + 300, "d": 0, "r": devices::hex(&bytes)}).to_string());
            }
            if buttons != held {
                held = buttons;
                let twin = json!({"kind": 1, "code": 304, "value": i32::from(buttons != 0)});
                lines.push(json!({"t": t + 300 + 8000, "twin": twin}).to_string());
            }
            t += 4000;
        }
    }
    lines.push(json!({"t": t, "end": "done", "reports": number}).to_string());
    lines.join("\n")
}

#[test]
fn check_finds_the_numbers_that_were_put_in() {
    let recording = check::read(&exact()).unwrap();
    let timings = recording.timings();
    let one = &timings[0].1;
    assert!((one.interval.at(0.5) - 4.0).abs() < 0.01, "{}", one.interval.at(0.5));
    let all = (one.reports as u64) + one.lost.unwrap();
    assert_eq!(one.lost.unwrap(), all / u64::from(demo::LOST_EVERY));
    assert!(one.late.as_ref().unwrap().at(1.0) < 0.01, "even delivery is not late");

    let controls = recording.controls();
    assert!(controls.iter().all(|one| one.seen != Some(false)), "{}", recording.say());
    assert!(recording.short().contains("All 31 controls answered"), "{}", recording.short());
    let presses = |id: &str| controls.iter().find(|one| one.id == id).unwrap().presses.len();
    assert_eq!((presses("a"), presses("fast")), (3, 10));

    let (behind, missed) = recording.behind(&controls).unwrap();
    // A lost report can hide the first moment of a press, so allow for one interval.
    assert!((behind.at(0.5) - 8.0).abs() < 0.01, "{}", behind.at(0.5));
    assert_eq!(missed, 0);
}

#[test]
fn a_late_report_is_seen_as_late() {
    let mut lines = vec![head(Model::Y2026).to_string(), json!({"t": 0, "step": "rest"}).to_string()];
    for number in 0..500_u32 {
        let t = number * 4000;
        let late = if number % 10 == 5 { 3000 } else { 0 };
        let bytes = devices::hex(&demo::report(Model::Y2026, number, t, 0, &Axes::default()));
        lines.push(json!({"t": t + 1000 + late, "d": 0, "r": bytes}).to_string());
    }
    let recording = check::read(&lines.join("\n")).unwrap();
    let late = recording.timings().remove(0).1.late.unwrap();
    assert!(late.at(0.5) < 0.01);
    assert!((late.at(0.95) - 3.0).abs() < 0.01, "{}", late.at(0.95));
}

/// Both controllers, every step, with nobody pressing "go on": each step ends by itself when it is done.
#[test]
fn the_whole_way_with_the_made_up_controller() {
    let ways = [Model::Y2015, Model::Y2026].map(|model| {
        thread::spawn(move || {
            let (steps, pace) = (model.steps(), 0.06);
            let (to, events) = mpsc::channel();
            let (stop, current) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
            let thread = demo::play(model, pace, current.clone(), to, stop.clone());
            let mut session = Session { model, current, ..session(&steps, &events, pace) };
            session.line(&head(model)).unwrap();
            let mut last = 0;
            let end = session.run(&mut |progress: &Progress| last = progress.step).unwrap();
            stop.store(true, Ordering::Relaxed);
            thread.join().unwrap();
            assert_eq!((end, last), (End::Done, steps.len() - 1));
            let recording = check::read(&String::from_utf8(session.file).unwrap()).unwrap();
            assert!(recording.controls().iter().all(|one| one.seen != Some(false)), "{}", recording.say());
            assert!(recording.say().contains("THIS IS A DEMO"));
        })
    });
    for way in ways {
        way.join().unwrap();
    }
}

#[test]
fn a_step_waits_for_its_button_and_names_the_wrong_one() {
    let (l1, r1) = (0x0008_0000, 0x0000_0200);
    let (to, events) = mpsc::channel();
    let seen = Arc::new(Mutex::new(Progress::default()));
    let shared = seen.clone();
    let thread = thread::spawn(move || {
        let steps = steps(&["l1"]);
        let mut session = session(&steps, &events, 0.1);
        let end = session.run(&mut |progress| shared.lock().unwrap().clone_from(progress)).unwrap();
        (end, String::from_utf8(session.file).unwrap())
    });
    let look = || {
        thread::sleep(Duration::from_millis(60));
        seen.lock().unwrap().clone()
    };
    send(&to, r1);
    send(&to, 0);
    let wrong = look();
    assert_eq!((wrong.wrong, wrong.presses, wrong.passed), (Some(r1), 0, false));
    assert!(wrong.busy, "the controller has just been used");
    send(&to, l1);
    let right = look();
    assert_eq!((right.wrong, right.presses), (None, 0), "it counts when the button is let go");
    send(&to, 0);
    let (end, text) = thread.join().unwrap();
    assert_eq!(end, End::Done);
    assert!(!text.contains("skipped"));
}

#[test]
fn a_control_that_does_not_work_can_be_left_out_and_is_named() {
    let (to, events) = mpsc::channel();
    to.send(Event::Skip).unwrap();
    let steps = steps(&["l4"]);
    let mut session = session(&steps, &events, 0.1);
    session.line(&head(Model::Y2026)).unwrap();
    send(&to, 0);
    assert_eq!(session.run(&mut |_| {}).unwrap(), End::Done);
    let text = String::from_utf8(session.file).unwrap();
    assert!(text.contains(r#""skipped":"l4""#), "{text}");
    let short = check::read(&text).unwrap().short();
    assert!(short.contains("0 of 1 controls answered") && short.contains("L4"), "{short}");
}

#[test]
fn a_silent_controller_is_an_answer_too() {
    let (to, events) = mpsc::channel();
    to.send(Event::Stop).unwrap();
    let steps = Model::Y2026.steps();
    let mut session = session(&steps, &events, 0.1);
    session.line(&head(Model::Y2026)).unwrap();
    assert_eq!(session.run(&mut |_| {}).unwrap(), End::Silent);
    let recording = check::read(&String::from_utf8(session.file).unwrap()).unwrap();
    assert!(recording.say().contains("Reports: none"));
    assert!(recording.short().contains("sent nothing"));
}

#[test]
fn a_controller_that_is_taken_out_ends_the_recording() {
    let (to, events) = mpsc::channel();
    to.send(Event::Gone { device: 0, at: Instant::now() }).unwrap();
    let steps = Model::Y2026.steps();
    let mut session = Session { parts: Some(1), ..session(&steps, &events, 0.1) };
    assert_eq!(session.run(&mut |_| {}).unwrap(), End::Gone);
}

#[test]
fn an_unknown_report_leaves_only_its_kind_and_length() {
    let (to, events) = mpsc::channel();
    let bytes = [&[0x43, 1, 2][..], b"SERIAL-0123456789-SERIAL-0123456789"].concat();
    to.send(Event::Report { device: 0, at: Instant::now(), bytes }).unwrap();
    to.send(Event::Stop).unwrap();
    let steps = Model::Y2026.steps();
    let mut session = session(&steps, &events, 0.1);
    session.run(&mut |_| {}).unwrap();
    let text = String::from_utf8(session.file).unwrap();
    assert!(text.contains(r#""other":"430102""#), "{text}");
    assert!(!text.contains(&devices::hex(b"SERIAL")));
}

#[test]
fn a_broken_file_is_refused_with_the_line() {
    assert!(check::read("").is_err());
    assert!(check::read("{\"format\": 2}").is_err());
    let error = check::read(&format!("{}\n{{", head(Model::Y2026))).err().unwrap();
    assert!(error.starts_with("line 2"), "{error}");
}
