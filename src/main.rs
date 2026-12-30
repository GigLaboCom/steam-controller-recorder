//! Records what a Steam Controller sends, one control after another, into one text file.
//! It only reads the controller, and it has no network code.

mod check;
mod demo;
mod devices;
mod model;
mod record;
mod system;

use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event as Key, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal;
use hidapi::HidApi;
use serde_json::{Value, json};

use crate::model::{Model, Step, path_of};
use crate::record::{End, Screen, Session};

const HELP: &str = "\
Records what a Steam Controller sends, so that programs can support it without owning one.
It only reads the controller, writes nothing to it, and does not use the network.

  steam-controller-recorder              make the two recordings
  steam-controller-recorder --demo       see how it goes, with a made-up controller
  steam-controller-recorder --list       what controller is found
  steam-controller-recorder check FILE   what a recording says
  steam-controller-recorder --version
";

type Failure = Box<dyn std::error::Error>;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let done = match arguments[..] {
        [] => record(false),
        ["--demo"] => record(true),
        ["--list"] => list(),
        ["check", file] => check(file),
        ["--version"] => {
            println!("steam-controller-recorder {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["--help" | "-h"] => {
            print!("{HELP}");
            Ok(())
        }
        _ => Err(HELP.into()),
    };
    let code = match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    };
    // Started with a double click, the window closes together with the program, and nobody could read the end.
    if cfg!(windows) && matches!(arguments[..], [] | ["--demo"]) {
        println!("\nPress Q to close this window.");
        while Keyboard::ask().is_ok_and(|key| key != 'q') {}
    }
    code
}

fn list() -> Result<(), Failure> {
    let api = HidApi::new()?;
    let found = devices::find(&api);
    if found.is_empty() {
        println!("No Steam Controller found.");
    }
    for one in &found {
        println!("{} model: {}", one.model.name(), one.about);
    }
    for one in system::inputs() {
        println!("the system's own list: {one}");
    }
    Ok(())
}

fn check(file: &str) -> Result<(), Failure> {
    print!("{}", check::read(&fs::read_to_string(file)?)?.say());
    Ok(())
}

/// What to listen to: the real controller or the made-up one.
struct Source {
    model: Model,
    path: &'static str,
    opened: Vec<devices::Opened>,
    /// The system's own list before the controller was opened.
    before: Vec<Value>,
}

fn source() -> Result<Source, Failure> {
    let before = system::inputs();
    let api = HidApi::new()?;
    let found = devices::find(&api);
    let first = found.first().ok_or("No Steam Controller found. Connect it and turn it on.")?;
    let (model, path) = (first.model, path_of(first.product));
    let same: Vec<_> = found.into_iter().filter(|one| one.model == model).collect();
    let (opened, refused) = devices::open(&api, &same);
    if opened.is_empty() {
        let hint = if cfg!(target_os = "linux") {
            "Install the package `steam-devices`, then disconnect the controller\n\
             and connect it again. Ubuntu, Debian: sudo apt install steam-devices"
        } else if cfg!(target_os = "macos") {
            "Open System Settings, Privacy & Security, Input Monitoring,\n\
             and allow Terminal there. Then close Terminal and start this program again."
        } else {
            "Close other programs that use the controller."
        };
        let refused = refused.join("\n");
        return Err(
            format!("The controller is found, but the system does not let it be read.\n{hint}\n({refused})").into()
        );
    }
    Ok(Source { model, path, opened, before })
}

/// Both recordings, without Steam and with it, from one start of the program.
fn record(demo: bool) -> Result<(), Failure> {
    println!("Steam Controller recorder {}\n", env!("CARGO_PKG_VERSION"));
    if demo {
        println!("THIS IS A DEMO, four times faster. No controller, the reports are made up.\n");
    }
    println!("You will make two recordings, about two minutes each:");
    println!("the first without Steam, the second with it.");
    println!("Nothing is written to the controller, and nothing is sent anywhere.");

    let mut files = Vec::new();
    for with_steam in [false, true] {
        println!("\n{}", what_to_do(with_steam));
        let Some(source) = ready(with_steam, demo)? else { break };
        let steam = if demo { with_steam } else { system::steam_runs() };
        let (end, file) = record_one(source, steam, demo)?;
        files.push(file);
        if end == End::Stopped {
            break;
        }
    }
    if let Some(first) = files.first() {
        println!("\n{}", what_to_send(&files, demo));
        if !demo {
            system::show(first);
        }
    }
    Ok(())
}

fn what_to_do(with_steam: bool) -> String {
    if with_steam {
        return "\
RECORDING 2 of 2, WITH STEAM
  1. Start Steam and wait for its window.
  2. If you have a game that works with the controller, start it too,
     and come back to this window.
  3. Press S on the keyboard to start. Q finishes without this recording."
            .into();
    }
    let close = if cfg!(target_os = "macos") {
        "in the menu at the top of the screen choose Steam, Quit Steam"
    } else if cfg!(windows) {
        "right-click its icon near the clock and choose Exit Steam"
    } else {
        "in its menu choose Steam, Exit"
    };
    format!(
        "\
RECORDING 1 of 2, WITHOUT STEAM
  1. Close Steam completely:
     {close}.
  2. Connect the controller and turn it on.
  3. Without Steam the controller moves the mouse and presses keys.
     So close what must not be clicked, and keep this window in front.
  4. Press S on the keyboard to start. Q quits."
    )
}

/// Wait until the person has done what was asked. None: they do not want this recording.
fn ready(with_steam: bool, demo: bool) -> Result<Option<Source>, Failure> {
    let mut asked = false;
    while Keyboard::ask()? != 'q' {
        if demo {
            return Ok(Some(Source { model: Model::Y2026, path: "cable", opened: Vec::new(), before: Vec::new() }));
        }
        // Said only once: if Steam is not recognized here, a second S goes on without it.
        if system::steam_runs() != with_steam && !asked {
            asked = true;
            let what = if with_steam { "not running yet. Start it" } else { "still running. Close it completely" };
            println!("\nSteam is {what}, then press S again.");
            continue;
        }
        match source() {
            Ok(source) => return Ok(Some(source)),
            Err(error) => println!("\n{error}\nThen press S again. Q quits."),
        }
    }
    Ok(None)
}

fn record_one(source: Source, steam: bool, demo: bool) -> Result<(End, PathBuf), Failure> {
    let steps = source.model.steps();
    let pace = if demo { demo::PACE } else { 1.0 };
    println!("\nController: {} model, {}. Steam is {}.", source.model.name(), source.path, running(steam));
    println!("Do what each line says. The next one comes by itself. Q stops.");

    let (path, file) = new_file(&source, steam, demo)?;
    let keyboard = Keyboard::take()?;
    let (to, events) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let abouts: Vec<Value> = source.opened.iter().map(|one| one.about.clone()).collect();
    let start = Instant::now();
    let threads = if demo {
        vec![demo::play(steps.clone(), pace, to.clone(), stop.clone())]
    } else {
        system::listen_to_twin(&to, &stop);
        devices::listen(source.opened, &to, &stop)
    };
    drop(to);

    let file = BufWriter::new(file);
    let mut session = Session { model: source.model, steps: &steps, pace, start, events: &events, file, reports: 0 };
    session.line(&json!({
        "format": 1,
        "recorder": env!("CARGO_PKG_VERSION"),
        "demo": demo,
        "model": source.model.name(),
        "path": source.path,
        "system": format!("{} ({}, {})", system::version(), std::env::consts::OS, std::env::consts::ARCH),
        "steam": steam,
        "devices": abouts,
        "inputs_before": source.before,
        "inputs_during": system::inputs(),
    }))?;
    let mut screen = Terminal { keyboard: &keyboard, number: String::new(), say: String::new() };
    let end = session.run(&mut screen)?;
    screen.leave_line();
    stop.store(true, Ordering::Relaxed);
    for thread in threads {
        let _ = thread.join();
    }
    drop(session);
    drop(keyboard);

    println!("\n{}", check::read(&fs::read_to_string(&path)?)?.short());
    println!("Saved: {}", shown(&path));
    Ok((end, path))
}

fn what_to_send(files: &[PathBuf], demo: bool) -> String {
    let list: String = files.iter().map(|file| format!("  {}\n", shown(file))).collect();
    let (what, them) = if files.len() == 1 { ("this file", "it") } else { ("these files", "them") };
    let demo = if demo { "\n\nTHIS WAS A DEMO: there is nothing to send." } else { "" };
    format!(
        "\
DONE, thank you! Now send {what}:

{list}
  1. Open this page and sign in:
     {}/issues/new
  2. Drag {them} into the text field and press Create.

No GitHub account? Send {them} to whoever gave you this program.
There is only plain text inside, you can look first.{demo}",
        env!("CARGO_PKG_REPOSITORY")
    )
}

fn running(steam: bool) -> &'static str {
    if steam { "running" } else { "closed" }
}

/// A path as people write it, with `~` for the home folder.
fn shown(path: &Path) -> String {
    let short = std::env::home_dir().and_then(|home| path.strip_prefix(home).ok().map(Path::to_owned));
    match short {
        Some(short) if cfg!(unix) => format!("~/{}", short.display()),
        _ => path.display().to_string(),
    }
}

/// A new file beside the program, or in the current folder if that one is closed for writing.
/// The end is `.txt` because GitHub takes it as it is and every system opens it with a double click.
fn new_file(source: &Source, steam: bool, demo: bool) -> io::Result<(PathBuf, File)> {
    let start = if demo { "demo" } else { "steam-controller" };
    let name =
        format!("{start}-{}-{}-{}-steam-{}", source.model.name(), source.path, std::env::consts::OS, running(steam));
    let program = std::env::current_exe()?;
    let beside = program.parent().ok_or_else(|| io::Error::other("the program is in no folder"))?;
    new_file_in(beside, &name).or_else(|_| new_file_in(&std::env::current_dir()?, &name))
}

/// A file that is there is never written over.
fn new_file_in(folder: &Path, name: &str) -> io::Result<(PathBuf, File)> {
    for number in 1..1000 {
        let end = if number == 1 { String::new() } else { format!("-{number}") };
        let path = folder.join(format!("{name}{end}.txt"));
        match File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other("there are too many recordings in this folder"))
}

/// The keyboard while the recording goes. The controller types too: in its mouse mode it sends the arrows and
/// Enter, and left in the terminal they would run the last command once more. So every key is taken here,
/// and what is left is thrown away at the end.
struct Keyboard;

impl Keyboard {
    fn take() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        Ok(Self)
    }

    fn key(&self, wait: Duration) -> io::Result<Option<char>> {
        if !event::poll(wait)? {
            return Ok(None);
        }
        Ok(match event::read()? {
            Key::Key(key) if key.kind == KeyEventKind::Press => match key.code {
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => Some('q'),
                KeyCode::Char(letter) => Some(letter.to_ascii_lowercase()),
                _ => None,
            },
            _ => None,
        })
    }

    /// Wait for S or Q.
    fn ask() -> io::Result<char> {
        let keyboard =
            Self::take().map_err(|error| io::Error::other(format!("This needs a terminal window: {error}")))?;
        loop {
            if let Some(key @ ('s' | 'q')) = keyboard.key(Duration::from_secs(1))? {
                return Ok(key);
            }
        }
    }
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        let until = Instant::now() + Duration::from_millis(300);
        while Instant::now() < until {
            if event::poll(Duration::from_millis(20)).unwrap_or(false) {
                let _ = event::read();
            }
        }
        let _ = terminal::disable_raw_mode();
    }
}

struct Terminal<'a> {
    keyboard: &'a Keyboard,
    number: String,
    say: String,
}

impl Terminal<'_> {
    /// The seconds go away from the line that is over.
    fn leave_line(&self) {
        if !self.say.is_empty() {
            print!("\r{}       {}\r\n", self.number, self.say);
        }
    }
}

impl Screen for Terminal<'_> {
    fn step(&mut self, number: usize, of: usize, step: &Step) {
        self.leave_line();
        self.number = format!("[{number:>2}/{of}]");
        self.say.clone_from(&step.say);
    }

    fn tick(&mut self, left: Duration) {
        // The seconds go first: a line that did not fit would not be drawn over but repeated.
        print!("\r{} {:>2.0} s  {}", self.number, left.as_secs_f32().ceil(), self.say);
        let _ = io::stdout().flush();
    }

    fn stopped(&mut self) -> bool {
        while let Ok(true) = event::poll(Duration::ZERO) {
            if let Ok(Some('q')) = self.keyboard.key(Duration::ZERO) {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Quiet;

    impl Screen for Quiet {
        fn step(&mut self, _: usize, _: usize, _: &Step) {}
        fn tick(&mut self, _: Duration) {}
        fn stopped(&mut self) -> bool {
            false
        }
    }

    fn head() -> Value {
        json!({"format": 1, "model": "2026", "path": "cable", "system": "test", "steam": false, "demo": true})
    }

    /// A recording made without a clock: 4 ms between reports, each 100th lost, Steam 8 ms behind.
    fn exact() -> String {
        let steps = Model::Y2026.steps();
        let mut lines = vec![head().to_string()];
        let (mut t, mut number, mut held) = (0_u64, 0_u32, false);
        for step in &steps {
            lines.push(json!({"t": t, "step": step.id}).to_string());
            for into in (0..(step.secs * 1000.0) as u64).step_by(4) {
                let down = step.bit.is_some() && demo::pressed(step, Duration::from_millis(into), 1.0);
                number += 1;
                if !number.is_multiple_of(demo::LOST_EVERY) {
                    let bytes = demo::report(number, t as u32, if down { step.bit.unwrap() } else { 0 });
                    lines.push(json!({"t": t + 300, "d": 0, "r": devices::hex(&bytes)}).to_string());
                }
                if down != held {
                    held = down;
                    let twin = json!({"kind": 1, "code": 304, "value": i32::from(down)});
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
        let a = controls.iter().find(|one| one.id == "a").unwrap();
        assert_eq!(a.presses.len(), 3);

        let (behind, missed) = recording.behind(&controls).unwrap();
        // A lost report can hide the first moment of a press, so allow for one interval.
        assert!((behind.at(0.5) - 8.0).abs() < 0.01, "{}", behind.at(0.5));
        assert_eq!(missed, 0);
    }

    #[test]
    fn a_late_report_is_seen_as_late() {
        let mut lines = vec![head().to_string(), json!({"t": 0, "step": "rest"}).to_string()];
        for number in 0..500_u32 {
            let t = number * 4000;
            let late = if number % 10 == 5 { 3000 } else { 0 };
            let bytes = devices::hex(&demo::report(number, t, 0));
            lines.push(json!({"t": t + 1000 + late, "d": 0, "r": bytes}).to_string());
        }
        let recording = check::read(&lines.join("\n")).unwrap();
        let late = recording.timings().remove(0).1.late.unwrap();
        assert!(late.at(0.5) < 0.01);
        assert!((late.at(0.95) - 3.0).abs() < 0.01, "{}", late.at(0.95));
    }

    #[test]
    fn the_whole_way_with_the_demo_controller() {
        let steps = Model::Y2026.steps();
        let pace = 0.03;
        let (to, events) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let start = Instant::now();
        let thread = demo::play(steps.clone(), pace, to, stop);
        let mut session =
            Session { model: Model::Y2026, steps: &steps, pace, start, events: &events, file: Vec::new(), reports: 0 };
        session.line(&head()).unwrap();
        assert_eq!(session.run(&mut Quiet).unwrap(), End::Done);
        let text = String::from_utf8(session.file).unwrap();
        thread.join().unwrap();
        let recording = check::read(&text).unwrap();
        assert_eq!(recording.controls().len(), steps.len());
        assert!(recording.timings()[0].1.reports > 100);
        assert!(recording.say().contains("THIS IS A DEMO"));
    }

    #[test]
    fn a_silent_controller_ends_the_recording_early_and_that_is_said() {
        let steps = Model::Y2026.steps();
        let (_to, events) = mpsc::channel();
        let start = Instant::now();
        let mut session = Session {
            model: Model::Y2026,
            steps: &steps,
            pace: 0.01,
            start,
            events: &events,
            file: Vec::new(),
            reports: 0,
        };
        session.line(&head()).unwrap();
        assert_eq!(session.run(&mut Quiet).unwrap(), End::Silent);
        let text = String::from_utf8(session.file).unwrap();
        let recording = check::read(&text).unwrap();
        assert!(recording.say().contains("Reports: none"));
        assert!(recording.short().contains("sent nothing"));
    }

    #[test]
    fn a_control_that_did_not_answer_is_named() {
        let all = exact();
        let from = all.find(r#""step":"l4""#).unwrap();
        let from = all[..from].rfind('\n').unwrap() + 1;
        let to = all.find(r#""step":"l5""#).unwrap();
        let to = all[..to].rfind('\n').unwrap() + 1;
        let step = all[from..].lines().next().unwrap();
        let without = format!("{}{step}\n{}", &all[..from], &all[to..]);
        let short = check::read(&without).unwrap().short();
        assert!(short.contains("30 of 31 controls answered") && short.contains("(L4)"), "{short}");
    }

    /// Terminal on a Mac opens with 80 columns.
    #[test]
    fn everything_fits_into_80_columns() {
        let files = ["one.txt".into(), "two.txt".into()];
        let mut lines = vec![what_to_do(false), what_to_do(true), what_to_send(&files, true)];
        for step in [Model::Y2015, Model::Y2026].into_iter().flat_map(Model::steps) {
            lines.push(format!("[31/34]  5 s  {}", step.say));
        }
        for line in lines.iter().flat_map(|text| text.lines()) {
            assert!(line.chars().count() < 80, "{line}");
        }
    }

    #[test]
    fn a_recording_is_never_written_over() {
        let folder = std::env::temp_dir().join(format!("recorder-test-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let names: Vec<_> = (0..2).map(|_| new_file_in(&folder, "one").unwrap().0).collect();
        assert_eq!(names, [folder.join("one.txt"), folder.join("one-2.txt")]);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn an_unknown_report_leaves_only_its_kind_and_length() {
        let (to, events) = mpsc::channel();
        let bytes = [&[0x43, 1, 2][..], b"SERIAL-0123456789-SERIAL-0123456789"].concat();
        to.send(devices::Event::Report { device: 0, at: Instant::now(), bytes: bytes.clone() }).unwrap();
        let steps = &Model::Y2026.steps()[..1];
        let mut session = Session {
            model: Model::Y2026,
            steps,
            pace: 0.01,
            start: Instant::now(),
            events: &events,
            file: Vec::new(),
            reports: 0,
        };
        session.run(&mut Quiet).unwrap();
        let text = String::from_utf8(session.file).unwrap();
        assert!(text.contains(r#""other":"430102""#), "{text}");
        assert!(!text.contains(&devices::hex(b"SERIAL")));
    }

    #[test]
    fn a_broken_file_is_refused_with_the_line() {
        assert!(check::read("").is_err());
        assert!(check::read("{\"format\": 2}").is_err());
        let error = check::read(&format!("{}\n{{", head())).err().unwrap();
        assert!(error.starts_with("line 2"), "{error}");
    }
}
