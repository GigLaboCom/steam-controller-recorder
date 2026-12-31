//! Finding the controller and reading it. Nothing here writes to a device: no output report, no feature
//! report, not even a question about the firmware. `tests/read_only.rs` watches over that.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};
use std::time::Instant;

use hidapi::{BusType, DeviceInfo, HidApi, HidDevice};
use serde_json::{Value, json};

use crate::model::{Model, VALVE, path_of};

/// What the threads that listen send to the one that writes.
pub enum Event {
    Report {
        device: usize,
        at: Instant,
        bytes: Vec<u8>,
    },
    Gone {
        device: usize,
        at: Instant,
    },
    /// Steam's own gamepad, as a game sees it.
    Twin {
        at: Instant,
        value: Value,
    },
    /// Valve's devices in the system's own list, while the controller is read.
    Inputs {
        at: Instant,
        list: Vec<Value>,
    },
    /// The person goes on without this control.
    Skip,
    /// The person ends the recording.
    Stop,
}

pub struct Found {
    pub model: Model,
    pub product: u16,
    /// What goes into the file. No serial number, no address, no path.
    pub about: Value,
    info: DeviceInfo,
}

pub struct Opened {
    pub about: Value,
    device: HidDevice,
}

/// Every part of a Valve controller that speaks Valve's own protocol. The parts that pretend to be a mouse
/// and a keyboard are left alone.
pub fn find(api: &HidApi) -> Vec<Found> {
    let mut seen = HashSet::new();
    api.device_list()
        .filter(|info| info.vendor_id() == VALVE && info.usage_page() >= 0xff00)
        .filter(|info| seen.insert(info.path().to_owned()))
        .filter_map(|info| {
            let product = info.product_id();
            Some(Found { model: Model::of(product)?, product, about: about(info), info: info.clone() })
        })
        .collect()
}

fn about(info: &DeviceInfo) -> Value {
    let bus = match info.bus_type() {
        BusType::Usb => "usb",
        BusType::Bluetooth => "bluetooth",
        _ => "unknown",
    };
    json!({
        "product": format!("{:04x}", info.product_id()),
        "path": path_of(info.product_id()),
        "bus": bus,
        "interface": info.interface_number(),
        "usage": format!("{:04x}:{:04x}", info.usage_page(), info.usage()),
        "release": format!("{:04x}", info.release_number()),
    })
}

/// Open what can be opened. The second list says why the rest could not be.
pub fn open(api: &HidApi, found: &[Found]) -> (Vec<Opened>, Vec<String>) {
    let (mut opened, mut refused) = (Vec::new(), Vec::new());
    for one in found {
        match one.info.open_device(api) {
            Ok(device) => {
                let mut about = one.about.clone();
                let mut descriptor = [0; 4096];
                if let Ok(length) = device.get_report_descriptor(&mut descriptor) {
                    about["descriptor"] = hex(&descriptor[..length]).into();
                }
                opened.push(Opened { about, device });
            }
            Err(error) => refused.push(format!("28de:{:04x}: {error}", one.product)),
        }
    }
    (opened, refused)
}

/// One thread for each part. The time is taken right after the read, before anything else is done.
pub fn listen(opened: Vec<Opened>, to: &Sender<Event>, stop: &Arc<AtomicBool>) -> Vec<JoinHandle<()>> {
    opened
        .into_iter()
        .enumerate()
        .map(|(device, one)| {
            let (to, stop) = (to.clone(), stop.clone());
            thread::spawn(move || {
                let mut buffer = [0; 1024];
                while !stop.load(Ordering::Relaxed) {
                    let read = one.device.read_timeout(&mut buffer, 100);
                    let at = Instant::now();
                    let event = match read {
                        Ok(0) => continue,
                        Ok(length) => Event::Report { device, at, bytes: buffer[..length].to_vec() },
                        Err(_) => Event::Gone { device, at },
                    };
                    let gone = matches!(event, Event::Gone { .. });
                    if to.send(event).is_err() || gone {
                        break;
                    }
                }
            })
        })
        .collect()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok()).collect()
}
