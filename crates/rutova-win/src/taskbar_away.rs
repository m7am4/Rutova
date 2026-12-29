//! Hides the Windows taskbar while the top bar is there, and brings it back however Rutova ends.

use crate::taskbar::enum_taskbars;
use crate::{fileio, paths};
use rutova_core::Json;
use std::path::PathBuf;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, ShowWindow, SW_HIDE, SW_SHOWNA};

/// While this file is there, the taskbar is away and must come back.
fn note() -> Option<PathBuf> {
    paths::data_directory().ok().map(|folder| folder.join("taskbar-away.json"))
}

fn hides_itself() -> bool {
    let mut data = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, ..Default::default() };
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) as u32 & ABS_AUTOHIDE != 0 }
}

fn set_hides_itself(on: bool) {
    let mut data = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        lParam: LPARAM(if on { ABS_AUTOHIDE as isize } else { 0 }),
        ..Default::default()
    };
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) };
}

fn show_all(on: bool) {
    for bar in enum_taskbars(true) {
        if unsafe { IsWindowVisible(bar.hwnd) }.as_bool() != on {
            unsafe {
                let _ = ShowWindow(bar.hwnd, if on { SW_SHOWNA } else { SW_HIDE });
            }
        }
    }
}

pub fn is_taskbar(window: HWND) -> bool {
    enum_taskbars(true).iter().any(|bar| bar.hwnd == window)
}

/// Hides it, and hides it again when Windows has shown it.
pub fn send_away() {
    let Some(note) = note() else { return };
    if !note.is_file() {
        let own = hides_itself();
        let mut saved = Json::object();
        saved.set("hides_itself", own);
        // Without the note nothing could bring it back after a crash.
        if fileio::write_json(&note, &saved).is_err() {
            return;
        }
        if !own {
            set_hides_itself(true);
        }
    }
    show_all(false);
}

/// Safe to call at any time: it does nothing when the taskbar is not away.
pub fn bring_back() {
    let Some(note) = note().filter(|note| note.is_file()) else { return };
    let own = fileio::read_json(&note, fileio::MESSAGE_LIMIT).ok().and_then(|saved| saved.bool_field("hides_itself"));
    show_all(true);
    if own == Some(false) {
        set_hides_itself(false);
    }
    let _ = std::fs::remove_file(note);
}
