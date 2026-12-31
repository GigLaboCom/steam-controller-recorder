//! One thread that looks for controllers, asks whether Steam runs, and opens the chosen one. The HID library
//! is used from this thread only.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use hidapi::HidApi;
use serde_json::Value;

use crate::devices;
use crate::model::{Model, path_of};
use crate::system::{self, Steam};

/// What to listen to: the real controller or the made-up one.
pub struct Source {
    pub model: Model,
    pub path: &'static str,
    pub opened: Vec<devices::Opened>,
    /// The system's own list before the controller was opened.
    pub before: Vec<Value>,
}

#[derive(Clone, Default)]
pub struct Status {
    pub found: Vec<Model>,
    pub steam: Steam,
}

type Answer = Sender<Result<Source, String>>;

pub struct Finder {
    demo: bool,
    status: Arc<Mutex<Status>>,
    /// While a recording goes, nothing else is asked of the system.
    rests: Arc<AtomicBool>,
    orders: Sender<(Model, Answer)>,
}

impl Finder {
    pub fn start(demo: bool) -> Self {
        let (orders, work) = mpsc::channel::<(Model, Answer)>();
        let status = Arc::new(Mutex::new(Status::default()));
        let rests = Arc::new(AtomicBool::new(false));
        let (to, resting) = (status.clone(), rests.clone());
        thread::spawn(move || {
            if demo {
                let found = vec![Model::Y2015, Model::Y2026];
                *to.lock().unwrap_or_else(PoisonError::into_inner) = Status { found, steam: Steam::Closed };
            }
            let mut wait = Duration::ZERO;
            loop {
                match work.recv_timeout(wait) {
                    Ok((model, answer)) => {
                        let source = if demo { Ok(made_up(model)) } else { open(model) };
                        resting.store(source.is_ok(), Ordering::Relaxed);
                        let _ = answer.send(source);
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        if !demo && !resting.load(Ordering::Relaxed) {
                            let status = Status { found: found(), steam: system::steam() };
                            *to.lock().unwrap_or_else(PoisonError::into_inner) = status;
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                wait = Duration::from_secs(1);
            }
        });
        Self { demo, status, rests, orders }
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn open(&self, model: Model, answer: Answer) {
        let _ = self.orders.send((model, answer));
    }

    /// The recording is over, look again. The demo has its "Steam" running for the second one.
    pub fn go_on(&self) {
        self.rests.store(false, Ordering::Relaxed);
        if self.demo {
            let mut status = self.status.lock().unwrap_or_else(PoisonError::into_inner);
            status.steam = if status.steam == Steam::Closed { Steam::Running } else { Steam::Closed };
        }
    }
}

fn found() -> Vec<Model> {
    let Ok(api) = HidApi::new() else { return Vec::new() };
    let mut models = Vec::new();
    for one in devices::find(&api) {
        if !models.contains(&one.model) {
            models.push(one.model);
        }
    }
    models
}

fn made_up(model: Model) -> Source {
    Source { model, path: "cable", opened: Vec::new(), before: Vec::new() }
}

fn open(model: Model) -> Result<Source, String> {
    let before = system::inputs();
    let api = HidApi::new().map_err(|error| error.to_string())?;
    let same: Vec<_> = devices::find(&api).into_iter().filter(|one| one.model == model).collect();
    let first = same.first().ok_or("The controller is not found. Connect it and turn it on.")?;
    let path = path_of(first.product);
    let (opened, refused) = devices::open(&api, &same);
    if opened.is_empty() {
        let hint = if cfg!(target_os = "linux") {
            "Install the package steam-devices: it lets programs read Valve's controllers.\n\
             Ubuntu, Debian: sudo apt install steam-devices\n\
             Then take the controller or its receiver out, put it back, and press Start again."
        } else if cfg!(target_os = "macos") {
            "Open System Settings, Privacy & Security, Input Monitoring, and allow Terminal there.\n\
             Then close Terminal and start this program again."
        } else {
            "Close other programs that use the controller, and press Start again."
        };
        let why = refused.first().map_or("", String::as_str);
        return Err(format!("The system does not let the controller be read.\n{hint}\n({why})"));
    }
    Ok(Source { model, path, opened, before })
}
