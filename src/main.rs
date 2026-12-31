//! Records what a Steam Controller sends, one control after another, into one text file.
//! It only reads the controller, and it has no network code.

// On Windows a double click opens the window alone, with no black one behind it.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod check;
mod demo;
mod devices;
mod drawing;
mod finder;
mod model;
mod record;
mod recording;
mod system;

use std::fs;
use std::process::ExitCode;

use hidapi::HidApi;

const HELP: &str = "\
Records what a Steam Controller sends, so that programs can support it without owning one.
It only reads the controller, writes nothing to it, and does not use the network.

  steam-controller-recorder              open the window and record
  steam-controller-recorder --demo       see how it goes, with a made-up controller
  steam-controller-recorder --list       what controller is found, and whether Steam runs
  steam-controller-recorder check FILE   what a recording says
  steam-controller-recorder --version
";

type Failure = Box<dyn std::error::Error>;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    if !matches!(arguments[..], [] | ["--demo"]) {
        system::use_console();
    }
    let done = match arguments[..] {
        [] => {
            app::run(false);
            Ok(())
        }
        ["--demo"] => {
            app::run(true);
            Ok(())
        }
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
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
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
    println!("Steam: {}", system::steam().word());
    Ok(())
}

fn check(file: &str) -> Result<(), Failure> {
    print!("{}", check::read(&fs::read_to_string(file)?)?.say());
    Ok(())
}

#[cfg(test)]
mod tests;
