//! Brings a text, picture or file into the app in front, and opens quicklinks.

use crate::apps::App;
use crate::clipboard::{self, Copied};
use crate::typing::Typed;
use crate::{run, typing};
use rutova_core::search::fill::Filled;
use rutova_core::search::shelf::{link_kind, LinkKind};
use rutova_core::{Error, Json, Result};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, FileSaveDialog, IFileDialog, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, SIGDN_FILESYSPATH,
};

const READ_TIME: Duration = Duration::from_millis(450);
const MOST_IMPORT: u64 = 16 * 1024 * 1024;

/// One after the other:
fn my_turn() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|broken| broken.into_inner())
}

pub fn paste(front: isize, what: &Copied, html: bool) -> Result<()> {
    let _turn = my_turn();
    clipboard::put(what, html)?;
    typing::paste(HWND(front as _))
}

/// Pastes a snippet and leaves the clipboard as it was.
pub fn snippet(front: isize, filled: Filled, typed: Option<Typed>) -> Result<()> {
    let _turn = my_turn();
    let steps = filled.cursor.map_or(0, |at| steps_back(&filled.text[at..]));
    if let Some(typed) = &typed {
        if !typing::erase(typed)? {
            return Ok(());
        }
    }
    let before = clipboard::keep();
    let text = Copied::Text { text: filled.text, html: None };
    let put = clipboard::put(&text, false);
    let ours = clipboard::turn();
    let front = HWND(front as _);
    let done = put.and_then(|()| typing::paste(front));
    if done.is_ok() {
        std::thread::sleep(READ_TIME);
    }
    before.put_back(ours);
    done?;
    if steps > 0 {
        typing::step_left(front, steps)?;
    }
    Ok(())
}

/// How often Left is pressed to get in front of a text.
fn steps_back(text: &str) -> usize {
    let joiner = |c: char| {
        matches!(c, '\u{200D}' | '\u{FE0F}' | '\u{0300}'..='\u{036F}' | '\u{1F3FB}'..='\u{1F3FF}' | '\r')
    };
    let mut steps = 0;
    let mut joined = false;
    for c in text.chars() {
        if !joiner(c) && !joined {
            steps += 1;
        }
        joined = c == '\u{200D}';
    }
    steps
}

pub fn open_link(link: &str, app: Option<App>) -> Result<()> {
    let kind = link_kind(link).ok_or_else(|| Error::new("This link cannot be opened."))?;
    let link = link.trim();
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let link = match (kind, link.strip_prefix('~')) {
        (LinkKind::Path, Some(rest)) => format!("{home}{}", rest.replace('/', "\\")),
        (LinkKind::Path, None) => link.replace('/', "\\"),
        (LinkKind::Web, _) => link.replace(' ', "%20"),
        _ => link.to_string(),
    };
    run::open_with(&link, app.and_then(|app| app.path).as_deref())
}

// ----- Files for import and export -----

fn picked(dialog: &IFileDialog) -> Result<Option<PathBuf>> {
    let failed = |_| Error::new("The file window did not open.");
    let kinds = [COMDLG_FILTERSPEC { pszName: w!("JSON file"), pszSpec: w!("*.json") }];
    unsafe {
        dialog.SetFileTypes(&kinds).map_err(failed)?;
        dialog.SetDefaultExtension(w!("json")).map_err(failed)?;
        if dialog.Show(None).is_err() {
            return Ok(None);
        }
        let name = dialog.GetResult().and_then(|item| item.GetDisplayName(SIGDN_FILESYSPATH)).map_err(failed)?;
        let path = name.to_string().unwrap_or_default();
        CoTaskMemFree(Some(name.0 as _));
        Ok(Some(PathBuf::from(path)))
    }
}

pub fn import() -> Result<Option<Json>> {
    let _com = crate::apps::Com::new();
    let failed = |_| Error::new("The file window did not open.");
    let dialog: IFileDialog =
        unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }.map_err(failed)?;
    unsafe { dialog.SetOptions(FOS_FORCEFILESYSTEM) }.map_err(failed)?;
    let Some(path) = picked(&dialog)? else {
        return Ok(None);
    };
    let unread = || Error::new("This file could not be read.");
    if std::fs::metadata(&path).map_or(true, |file| file.len() > MOST_IMPORT) {
        return Err(unread());
    }
    let text = std::fs::read_to_string(&path).map_err(|_| unread())?;
    Json::parse(text.trim_start_matches('\u{FEFF}')).map(Some).map_err(|_| unread())
}

pub fn export(value: &Json, links: bool) -> Result<bool> {
    let _com = crate::apps::Com::new();
    let failed = |_| Error::new("The file window did not open.");
    let dialog: IFileDialog =
        unsafe { CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER) }.map_err(failed)?;
    unsafe {
        dialog.SetOptions(FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT).map_err(failed)?;
        let name = if links { w!("Rutova Quicklinks") } else { w!("Rutova Snippets") };
        dialog.SetFileName(name).map_err(failed)?;
    }
    let Some(path) = picked(&dialog)? else {
        return Ok(false);
    };
    std::fs::write(path, value.dump()).map_err(|_| Error::new("The file could not be saved."))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_caret_goes_back_over_whole_letters() {
        for (text, steps) in [("", 0), ("abc", 3), ("a\r\nb", 3), ("e\u{301}", 1), ("👍🏽!", 2), ("👨‍👩‍👧", 1), ("❤️", 1)] {
            assert_eq!(steps_back(text), steps, "{text}");
        }
    }
}
