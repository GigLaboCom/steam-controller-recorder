//! What the system says: its version, whether Steam runs, and what a game would see of the controller.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;

use serde_json::Value;

use crate::devices::Event;

fn output(program: &str, arguments: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Without this each question would flash a black window.
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let done = command.args(arguments).output().ok()?;
    done.status.success().then(|| String::from_utf8_lossy(&done.stdout).trim().to_owned())
}

pub fn version() -> String {
    let version = if cfg!(target_os = "linux") {
        let name = std::fs::read_to_string("/etc/os-release").ok().and_then(|text| {
            text.lines().find_map(|line| line.strip_prefix("PRETTY_NAME=")).map(|name| name.trim_matches('"').into())
        });
        let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
        name.map(|name: String| format!("{name}, kernel {}", kernel.trim()))
    } else if cfg!(target_os = "macos") {
        output("sw_vers", &["-productVersion"])
    } else {
        output("cmd", &["/C", "ver"])
    };
    version.unwrap_or_else(|| "unknown".into())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Steam {
    #[default]
    Closed,
    /// It downloads, updates itself or is about to open: it does not take the controller yet.
    Starting,
    Running,
}

impl Steam {
    pub fn word(self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::Starting => "starting",
            Self::Running => "running",
        }
    }

    /// Steam's updater has the same process name as Steam itself. The difference is the second program that
    /// draws Steam's windows, the sign-in one too: the updater does not have it.
    fn of<'a>(processes: impl Iterator<Item = &'a str>) -> Self {
        let (mut steam, mut windows) = (false, false);
        for name in processes.map(str::to_lowercase) {
            steam |= matches!(name.as_str(), "steam" | "steam.exe" | "steam_osx");
            windows |= name.starts_with("steamwebhelper") || name.starts_with("steam helper");
        }
        match (steam, windows) {
            (false, _) => Self::Closed,
            (true, false) => Self::Starting,
            (true, true) => Self::Running,
        }
    }
}

/// Whether Steam started this program, as one of its games. Only then, and only while the window is in front,
/// does Steam's gamepad send what is pressed.
pub fn steam_started_us() -> bool {
    std::env::var_os("SteamGameId").is_some() || std::env::var_os("SteamClientLaunch").is_some()
}

pub fn steam() -> Steam {
    let list = if cfg!(target_os = "linux") {
        let all = std::fs::read_dir("/proc").into_iter().flatten().flatten();
        Some(all.filter_map(|process| std::fs::read_to_string(process.path().join("comm")).ok()).collect())
    } else if cfg!(target_os = "macos") {
        output("ps", &["-axco", "comm"])
    } else {
        output("tasklist", &["/NH", "/FO", "CSV"])
    };
    // Windows writes each line as "steam.exe","1234",...
    let list: String = list.unwrap_or_default();
    Steam::of(
        list.lines().map(|line| line.strip_prefix('"').and_then(|line| line.split('"').next()).unwrap_or(line).trim()),
    )
}

/// Show the file in the system's file manager. If it does not open, the path is on the screen anyway.
pub fn show(file: &Path) {
    start(file_manager(file));
}

/// Open the page in the person's browser, when they click. The program itself connects to nothing.
pub fn browse(page: &str) {
    let mut command = Command::new(if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    });
    command.arg(page);
    start(command);
}

fn start(mut command: Command) {
    let _ = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

/// The program has no console of its own, but `--list` and `check` are asked for in one.
pub fn use_console() {
    #[cfg(windows)]
    // SAFETY: it takes no pointers, and without a console to join it only returns an error.
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
    }
}

#[cfg(windows)]
fn file_manager(file: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    let mut command = Command::new("explorer");
    // Explorer has its own rules for quotes, so the usual ones do not fit.
    command.raw_arg(format!("/select,\"{}\"", file.display()));
    command
}

#[cfg(target_os = "macos")]
fn file_manager(file: &Path) -> Command {
    let mut command = Command::new("open");
    command.arg("-R").arg(file);
    command
}

#[cfg(not(any(windows, target_os = "macos")))]
fn file_manager(file: &Path) -> Command {
    let mut command = Command::new("xdg-open");
    command.arg(file.parent().unwrap_or(file));
    command
}

/// Valve's devices in the system's own list, to compare before and during the recording: on Linux the
/// kernel takes its gamepad away while the controller is read directly.
#[cfg(target_os = "linux")]
pub fn inputs() -> Vec<Value> {
    let mut list = linux::parse(&std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default());
    for one in list.iter_mut().filter(|one| linux::is_twin(one)) {
        // Without this a gamepad that may not be read would look like one that sends nothing.
        one["readable"] = linux::events(one).iter().all(|node| std::fs::File::open(node).is_ok()).into();
    }
    list
}

#[cfg(not(target_os = "linux"))]
pub fn inputs() -> Vec<Value> {
    Vec::new()
}

/// Listen to the gamepad Steam makes for games. The real controller is not opened this way: for the 2015
/// model that alone would turn its mouse off.
#[cfg(target_os = "linux")]
pub fn listen_to_twin(to: &Sender<Event>, stop: &Arc<AtomicBool>) {
    linux::listen(to, stop);
}

#[cfg(windows)]
pub fn listen_to_twin(to: &Sender<Event>, stop: &Arc<AtomicBool>) {
    windows::listen(to.clone(), stop.clone());
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn listen_to_twin(_: &Sender<Event>, _: &Arc<AtomicBool>) {}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs::File;
    use std::io::Read;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::Sender;
    use std::thread;
    use std::time::Instant;

    use serde_json::{Value, json};

    use crate::devices::Event;
    use crate::model::STEAM_TWIN;

    /// Only the numbers, the name and the handlers. The list also has serial numbers and addresses
    /// (`U:`, `P:`), and those are not read.
    pub fn parse(list: &str) -> Vec<Value> {
        list.split("\n\n")
            .filter_map(|block| {
                let numbers = block.lines().find(|line| line.starts_with("I:"))?;
                let number = |key: &str| numbers.split_whitespace().find_map(|word| word.strip_prefix(key));
                if number("Vendor=")? != "28de" {
                    return None;
                }
                let after = |key: &str| block.lines().find_map(|line| line.strip_prefix(key)).unwrap_or("");
                Some(json!({
                    "product": number("Product=")?,
                    "bus": number("Bus=")?,
                    "name": after("N: Name=").trim_matches('"'),
                    "handlers": after("H: Handlers=").split_whitespace().collect::<Vec<_>>(),
                }))
            })
            .collect()
    }

    pub fn is_twin(one: &Value) -> bool {
        one["product"] == format!("{STEAM_TWIN:04x}").as_str()
    }

    /// The files its presses are read from.
    pub fn events(one: &Value) -> Vec<String> {
        let handlers = one["handlers"].as_array().into_iter().flatten().filter_map(Value::as_str);
        handlers.filter(|name| name.starts_with("event")).map(|name| format!("/dev/input/{name}")).collect()
    }

    pub fn listen(to: &Sender<Event>, stop: &Arc<AtomicBool>) {
        for one in super::inputs().iter().filter(|one| is_twin(one)) {
            for node in events(one) {
                if let Ok(file) = File::open(node) {
                    let (to, stop) = (to.clone(), stop.clone());
                    // Nobody waits for this thread: a read ends only when something is pressed.
                    thread::spawn(move || read(file, &to, &stop));
                }
            }
        }
    }

    fn read(mut file: File, to: &Sender<Event>, stop: &AtomicBool) {
        // struct input_event: two machine words of time, then type, code and value.
        const TIME: usize = 2 * size_of::<usize>();
        let mut event = [0; TIME + 8];
        while file.read_exact(&mut event).is_ok() && !stop.load(Ordering::Relaxed) {
            let at = Instant::now();
            let kind = u16::from_ne_bytes([event[TIME], event[TIME + 1]]);
            let code = u16::from_ne_bytes([event[TIME + 2], event[TIME + 3]]);
            let value = i32::from_ne_bytes([event[TIME + 4], event[TIME + 5], event[TIME + 6], event[TIME + 7]]);
            // 1 is a button, 3 is an axis.
            if matches!(kind, 1 | 3)
                && to.send(Event::Twin { at, value: json!({"kind": kind, "code": code, "value": value}) }).is_err()
            {
                break;
            }
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn only_valve_and_no_address() {
            let list = "I: Bus=0003 Vendor=28de Product=11ff Version=0001\nN: Name=\"Microsoft X-Box 360 pad 0\"\n\
                        P: Phys=secret-place\nU: Uniq=secret-serial\nH: Handlers=event21 js0 \n\n\
                        I: Bus=0011 Vendor=0001 Product=0001 Version=ab41\nN: Name=\"AT keyboard\"\nH: Handlers=kbd event3 \n";
            let found = super::parse(list);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0]["handlers"][0], "event21");
            assert!(super::is_twin(&found[0]));
            assert_eq!(super::events(&found[0]), ["/dev/input/event21"]);
            assert!(!format!("{found:?}").contains("secret"));
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::Sender;
    use std::thread;
    use std::time::{Duration, Instant};

    use serde_json::json;
    use windows_sys::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};

    use crate::devices::Event;

    /// XInput has no events, so all four places are asked once a millisecond, the empty ones once a second.
    pub fn listen(to: Sender<Event>, stop: Arc<AtomicBool>) {
        thread::spawn(move || {
            let mut last = [None; 4];
            let mut ask_again = [Instant::now(); 4];
            while !stop.load(Ordering::Relaxed) {
                for slot in 0..4_usize {
                    if Instant::now() < ask_again[slot] {
                        continue;
                    }
                    let mut state = XINPUT_STATE::default();
                    // SAFETY: `state` is a valid XINPUT_STATE for the whole call.
                    let answer = unsafe { XInputGetState(slot as u32, &raw mut state) };
                    let at = Instant::now();
                    if answer != 0 {
                        last[slot] = None;
                        ask_again[slot] = at + Duration::from_secs(1);
                        continue;
                    }
                    if last[slot] == Some(state.dwPacketNumber) {
                        continue;
                    }
                    last[slot] = Some(state.dwPacketNumber);
                    let pad = state.Gamepad;
                    let value = json!({
                        "slot": slot, "buttons": pad.wButtons,
                        "axes": [pad.bLeftTrigger as i32, pad.bRightTrigger as i32, pad.sThumbLX as i32,
                                 pad.sThumbLY as i32, pad.sThumbRX as i32, pad.sThumbRY as i32],
                    });
                    if to.send(Event::Twin { at, value }).is_err() {
                        return;
                    }
                }
                thread::sleep(Duration::from_millis(1));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::Steam;

    #[test]
    fn the_updater_is_not_steam_yet() {
        let of = |names: &[&str]| Steam::of(names.iter().copied());
        assert_eq!(of(&["bash", "steam-controlle", "steamcmd"]), Steam::Closed);
        assert_eq!(of(&["steam.sh", "steam", "steam"]), Steam::Starting);
        assert_eq!(of(&["steam", "steamwebhelper", "steamwebhelper"]), Steam::Running);
        assert_eq!(of(&["steam_osx", "Steam Helper"]), Steam::Running);
        assert_eq!(of(&["steam.exe", "steamservice.exe"]), Steam::Starting);
        assert_eq!(of(&["steam.exe", "steamwebhelper.exe"]), Steam::Running);
    }
}
