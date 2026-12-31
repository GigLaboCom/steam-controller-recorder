//! One recording on its way: the file, the threads that listen, and the one that writes.

use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::devices::{self, Event};
use crate::finder::Source;
use crate::model::{Model, Step};
use crate::record::{End, Progress, Session};
use crate::system::{self, Steam};
use crate::{check, demo};

/// Where the files are sent.
pub const ISSUES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues/new");

/// The demo is a little faster than a person.
const DEMO_PACE: f32 = 0.6;

pub struct Outcome {
    pub summary: String,
    pub file: Option<PathBuf>,
    /// The second recording makes sense only after a first one that was not stopped.
    pub next_model: Option<Model>,
}

pub struct Recording {
    pub model: Model,
    pub steps: Vec<Step>,
    progress: Arc<Mutex<Progress>>,
    orders: Sender<Event>,
    thread: Option<JoinHandle<io::Result<End>>>,
    file: PathBuf,
}

impl Recording {
    pub fn start(source: Source, steam: Steam, demo: bool) -> io::Result<Self> {
        let model = source.model;
        let (path, file) = new_file(&source, steam, demo)?;
        let steps = model.steps();
        let progress = Arc::new(Mutex::new(Progress::default()));
        let (orders, events) = mpsc::channel();
        let abouts: Vec<Value> = source.opened.iter().map(|one| one.about.clone()).collect();
        let head = json!({
            "format": 1,
            "recorder": env!("CARGO_PKG_VERSION"),
            "demo": demo,
            "model": model.name(),
            "path": source.path,
            "system": format!("{} ({}, {})", system::version(), std::env::consts::OS, std::env::consts::ARCH),
            "steam": steam.word(),
            "devices": abouts,
            "inputs_before": source.before,
        });
        let (to, shared, all) = (orders.clone(), progress.clone(), steps.clone());
        let thread = thread::spawn(move || {
            let stop = Arc::new(AtomicBool::new(false));
            let current = Arc::new(AtomicUsize::new(0));
            let pace = if demo { DEMO_PACE } else { 1.0 };
            let parts = (!demo).then_some(source.opened.len());
            let start = Instant::now();
            let threads = if demo {
                vec![demo::play(model, pace, current.clone(), to.clone(), stop.clone())]
            } else {
                system::listen_to_twin(&to, &stop);
                note_inputs(to.clone());
                devices::listen(source.opened, &to, &stop)
            };
            drop(to);
            let file = BufWriter::new(file);
            let mut session =
                Session { model, steps: &all, pace, start, events: &events, file, reports: 0, parts, current };
            session.line(&head)?;
            let end = session.run(&mut |progress| {
                shared.lock().unwrap_or_else(PoisonError::into_inner).clone_from(progress);
            });
            stop.store(true, Ordering::Relaxed);
            for thread in threads {
                let _ = thread.join();
            }
            end
        });
        Ok(Self { model, steps, progress, orders, thread: Some(thread), file: path })
    }

    pub fn progress(&self) -> Progress {
        self.progress.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn skip(&self) {
        let _ = self.orders.send(Event::Skip);
    }

    pub fn stop(&self) {
        let _ = self.orders.send(Event::Stop);
    }

    pub fn stop_and_wait(&mut self) {
        self.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    /// None while it goes.
    pub fn outcome(&mut self) -> Option<Outcome> {
        if !self.thread.as_ref()?.is_finished() {
            return None;
        }
        let end = self.thread.take()?.join().unwrap_or_else(|_| Err(io::Error::other("the recording broke off")));
        let end = match end {
            Ok(end) => end,
            Err(error) => {
                let summary = format!("The file could not be written: {error}");
                return Some(Outcome { summary, file: Some(self.file.clone()), next_model: None });
            }
        };
        let said =
            fs::read_to_string(&self.file).map_err(|error| error.to_string()).and_then(|text| check::read(&text));
        let mut summary = said.map_or_else(|error| error, |recording| recording.short());
        if end == End::Gone {
            summary = format!("The controller was disconnected, so the recording ended early.\n{summary}");
        }
        let next_model = matches!(end, End::Done | End::Silent).then_some(self.model);
        Some(Outcome { summary, file: Some(self.file.clone()), next_model })
    }
}

/// A second after the controller was opened: has the system taken its own gamepad away?
fn note_inputs(to: Sender<Event>) {
    if cfg!(target_os = "linux") {
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(1));
            let _ = to.send(Event::Inputs { at: Instant::now(), list: system::inputs() });
        });
    }
}

/// A path as people write it, with `~` for the home folder.
pub fn shown(path: &Path) -> String {
    let short = std::env::home_dir().and_then(|home| path.strip_prefix(home).ok().map(Path::to_owned));
    match short {
        Some(short) if cfg!(unix) => format!("~/{}", short.display()),
        _ => path.display().to_string(),
    }
}

/// A new file beside the program, or in the current folder if that one is closed for writing.
/// The end is `.txt` because GitHub takes it as it is and every system opens it with a double click.
fn new_file(source: &Source, steam: Steam, demo: bool) -> io::Result<(PathBuf, File)> {
    let start = if demo { "demo" } else { "steam-controller" };
    let steam = steam.word();
    let name = format!("{start}-{}-{}-{}-steam-{steam}", source.model.name(), source.path, std::env::consts::OS);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_is_never_written_over() {
        let folder = std::env::temp_dir().join(format!("recorder-test-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let names: Vec<_> = (0..2).map(|_| new_file_in(&folder, "one").unwrap().0).collect();
        assert_eq!(names, [folder.join("one.txt"), folder.join("one-2.txt")]);
        fs::remove_dir_all(&folder).unwrap();
    }
}
