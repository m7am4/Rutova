#![windows_subsystem = "windows"]
//! Rutova's search bar:

mod access;
mod apps;
mod boards;
mod cards;
mod clipboard;
mod clock;
mod deliver;
mod finder;
mod focus;
mod grab;
mod habits;
mod hyper;
mod idle;
mod notes;
mod online;
mod scripts;
#[allow(dead_code)]
mod look;
mod pages;
mod picture;
mod run;
mod state;
mod store;
mod tiles;
mod tools;
mod typing;
mod vault;
mod view;
mod window;
mod winkey;
mod words;

use rutova_core::{Error, Result};
use store::Store;
use windows::core::w;
use windows::Win32::Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateMutexW, OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};

fn start(args: &[String]) -> Result<()> {
    let after = |name: &str| args.iter().position(|arg| arg == name).map(|at| &args[at + 1..]);
    if let Some(rest) = after("--picture") {
        return picture::save(rest);
    }
    let store = Store::new(rutova_win::paths::data_directory()?);
    if let Some(home) = std::env::var_os("USERPROFILE") {
        let _ = std::env::set_current_dir(home);
    }
    if let Some(rest) = after("--measure") {
        let mut panel = window::Panel::create(store)?;
        let [first, again, list] = panel.measure();
        let file = rest.first().ok_or_else(|| Error::new("--measure needs a file"))?;
        return std::fs::write(file, format!("first picture {first:.1} ms, later {again:.1} ms, new list {list:.2} ms\n"))
            .map_err(|_| Error::new("cannot write the file"));
    }
    let owner = after("--owner").and_then(|rest| rest.first()).and_then(|pid| pid.parse::<u32>().ok());
    let owner = match owner {
        Some(pid) => match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
            Ok(handle) => Some(handle),
            Err(_) => return Ok(()),
        },
        None => None,
    };
    let one = unsafe { CreateMutexW(None, false, w!("Local\\RutovaSearchPanel")) }
        .map_err(|_| Error::new("mutex"))?;
    let turn = unsafe { WaitForSingleObject(one, 3_000) };
    if turn != WAIT_OBJECT_0 && turn != WAIT_ABANDONED {
        return Ok(());
    }
    let mut panel = window::Panel::create(store)?;
    panel.start_listening();
    panel.stay(owner);
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args_os().skip(1).map(|arg| arg.to_string_lossy().to_string()).collect();
    let code = if start(&args).is_ok() { 0 } else { 2 };
    rutova_win::exit_process(code);
}
