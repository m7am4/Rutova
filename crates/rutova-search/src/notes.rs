//! Notes:

use crate::access::Reader;
use crate::{look, run};
use rutova_core::search::edit::LineEdit;
use rutova_core::search::notes::{self, file_name, title, Kind, Line, Note, Pad, Span};
use rutova_core::{Error, Json, Result};
use rutova_draw::{Canvas, Rect};
use rutova_win::fileio::{publish_file, write_json};
use rutova_win::strings::to_wide;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{ErrorKind, Read, Write};
use std::ops::Range;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CLOAK, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetDC, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MonitorFromRect, ReleaseDC,
    ScreenToClient, HDC, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
};
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Input::Ime::{
    ImmGetCompositionStringW, ImmGetContext, ImmNotifyIME, ImmReleaseContext, ImmSetCandidateWindow, CANDIDATEFORM,
    CFS_CANDIDATEPOS, CPS_COMPLETE, GCS_COMPSTR, GCS_RESULTSTR, NI_COMPOSITIONSTR,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetDoubleClickTime, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE,
    TRACKMOUSEEVENT, VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Told {
    Changed,
    Failed(String),
}

// ----- Files -----

const KEPT_DAYS: u64 = 30;
const MOST_NOTES: usize = 5_000;
const MOST_FILE: u64 = 16 * 1024 * 1024;

type Stamp = (u64, u64);

fn stamp(path: &Path) -> Option<Stamp> {
    std::fs::metadata(path).ok().map(|facts| (facts.last_write_time(), facts.file_size()))
}

fn hashed(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

struct Loaded {
    text: String,
    crlf: bool,
    stamp: Stamp,
}

/// The text of a file, or nothing when it is no text.
fn decode(bytes: &[u8]) -> Option<String> {
    let wide = |from: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|pair| from([pair[0], pair[1]])).collect();
        String::from_utf16(&units).ok()
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => std::str::from_utf8(rest).ok().map(String::from),
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes),
        _ => std::str::from_utf8(bytes).ok().map(String::from),
    }
}

fn read(path: &Path) -> Result<Loaded> {
    let failed = |_| Error::new("This note could not be opened.");
    let mut file = std::fs::File::open(path).map_err(failed)?;
    let facts = file.metadata().map_err(failed)?;
    if facts.file_size() > MOST_FILE {
        return Err(Error::new("This note is too long."));
    }
    let mut bytes = Vec::with_capacity(facts.file_size() as usize);
    file.read_to_end(&mut bytes).map_err(failed)?;
    let text = decode(&bytes).ok_or_else(|| Error::new("This file is not a text."))?;
    let crlf = text.contains("\r\n");
    let text = if text.contains('\r') { text.replace("\r\n", "\n").replace('\r', "\n") } else { text };
    Ok(Loaded { text, crlf, stamp: (facts.last_write_time(), facts.file_size()) })
}

/// Moves a file and never replaces another one.
fn move_new(from: &Path, to: &Path) -> std::io::Result<bool> {
    let (from, to) = (to_wide(&from.to_string_lossy()), to_wide(&to.to_string_lossy()));
    match unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), MOVEFILE_WRITE_THROUGH) } {
        Ok(()) => Ok(true),
        Err(_) => match std::io::Error::last_os_error() {
            error if error.kind() == ErrorKind::AlreadyExists => Ok(false),
            error => Err(error),
        },
    }
}

/// Writes the text into a file beside `path`, for it to take the name when it is complete.
fn pending(path: &Path, text: &str) -> std::io::Result<PathBuf> {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{}.{}.pending", std::process::id(), NUMBER.fetch_add(1, Relaxed)));
    let name = PathBuf::from(name);
    let written = std::fs::File::create(&name).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        file.sync_all()
    });
    if let Err(error) = written {
        let _ = std::fs::remove_file(&name);
        return Err(error);
    }
    Ok(name)
}

/// Every name to try for a new file:
fn names(stem: &str) -> impl Iterator<Item = String> + '_ {
    std::iter::once(format!("{stem}.md")).chain((2..10_000).map(move |number| format!("{stem} {number}.md")))
}

/// Writes a new file and never replaces another one.
fn write_new(folder: &Path, stem: &str, text: &str) -> Result<String> {
    let failed = |_| Error::new("The note could not be saved.");
    std::fs::create_dir_all(folder).map_err(failed)?;
    let mut ready = None;
    for name in names(stem) {
        let path = folder.join(&name);
        if path.exists() {
            continue;
        }
        let from = match ready.take() {
            Some(from) => from,
            None => pending(&path, text).map_err(failed)?,
        };
        match move_new(&from, &path) {
            Ok(true) => return Ok(name),
            Ok(false) => ready = Some(from),
            Err(error) => {
                let _ = std::fs::remove_file(&from);
                return Err(failed(error));
            }
        }
    }
    Err(Error::new("The note could not be saved."))
}

/// Moves a file into a folder under a free name.
fn move_into(from: &Path, folder: &Path, stem: &str) -> Option<String> {
    std::fs::create_dir_all(folder).ok()?;
    for name in names(stem) {
        let to = folder.join(&name);
        if !to.exists() && move_new(from, &to).ok()? {
            return Some(name);
        }
    }
    None
}

/// The name of a file without ".md".
fn stem(file: &str) -> &str {
    file.rsplit_once('.').map_or(file, |parts| parts.0)
}

fn is_note(file: &str) -> bool {
    file.len() > 3 && file.get(file.len() - 3..).is_some_and(|end| end.eq_ignore_ascii_case(".md"))
}

#[derive(Debug, Clone, PartialEq)]
struct Entry {
    id: u64,
    file: String,
    ours: bool,
    pinned: bool,
    stamp: Stamp,
    title: String,
}

/// Where the window was left.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    corner: Option<(i32, i32)>,
    w: f32,
    h: Option<f32>,
}

impl Default for Place {
    fn default() -> Self {
        Self { corner: None, w: WIDE, h: None }
    }
}

struct Files {
    folder: PathBuf,
    loaded: bool,
    keeps: bool,
    entries: Vec<Entry>,
    next: u64,
    last: u64,
    place: Place,
    zoom: f32,
    downloads: Option<PathBuf>,
}

/// A note while it is open.
struct Doc {
    id: u64,
    pad: Pad,
    crlf: bool,
    stamp: Option<Stamp>,
    hash: u64,
    dirty: Option<Instant>,
}

impl Files {
    fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            loaded: false,
            keeps: true,
            entries: Vec::new(),
            next: 1,
            last: 0,
            place: Place::default(),
            zoom: 1.0,
            downloads: None,
        }
    }

    fn index(&self) -> PathBuf {
        self.folder.join("notes.json")
    }

    fn bin(&self) -> PathBuf {
        self.folder.join("deleted")
    }

    /// Reads the list once, and looks each time which files are there.
    fn ready(&mut self) -> Result<()> {
        if !self.loaded {
            self.loaded = true;
            match std::fs::read(self.index()) {
                Ok(bytes) => {
                    let known = decode(&bytes).and_then(|text| Json::parse(&text).ok()).filter(Json::is_object);
                    match known {
                        Some(value) => self.take(&value),
                        None => {
                            let _ = std::fs::rename(self.index(), self.folder.join("notes.bad.json"));
                        }
                    }
                }
                Err(error) => self.keeps = error.kind() == ErrorKind::NotFound,
            }
            self.empty_bin();
        }
        self.refresh()
    }

    fn take(&mut self, value: &Json) {
        let number = |value: &Json, key: &str| value.num_field(key).filter(|n| n.is_finite() && n.abs() < 1e12);
        for one in value.array_field("notes").into_iter().flatten().take(MOST_NOTES) {
            let (Some(id), Some(file)) = (number(one, "id").filter(|id| *id >= 1.0), one.str_field("file")) else {
                continue;
            };
            let id = id as u64;
            let known = |entry: &Entry| entry.id == id || entry.file.to_lowercase() == file.to_lowercase();
            if !is_note(file) || file.contains(['/', '\\', ':']) || self.entries.iter().any(known) {
                continue;
            }
            self.entries.push(Entry {
                id,
                file: file.into(),
                ours: one.bool_field("ours") == Some(true),
                pinned: one.bool_field("pinned") == Some(true),
                stamp: (0, 0),
                title: String::new(),
            });
        }
        let highest = self.entries.iter().map(|entry| entry.id).max().unwrap_or(0);
        self.next = (number(value, "next").unwrap_or(1.0).max(1.0) as u64).max(highest + 1);
        self.last = number(value, "last").unwrap_or(0.0).max(0.0) as u64;
        self.zoom = number(value, "zoom").map_or(1.0, |zoom| zoom as f32).clamp(ZOOM.0, ZOOM.1);
        if let Some(window) = value.get("window") {
            let corner = number(window, "x").zip(number(window, "y")).map(|(x, y)| (x as i32, y as i32));
            let w = number(window, "w").map_or(WIDE, |w| w as f32).clamp(LEAST.0, 4_000.0);
            let h = number(window, "h").map(|h| (h as f32).clamp(LEAST.1, 4_000.0));
            self.place = Place { corner, w, h };
        }
    }

    fn save_index(&self) -> bool {
        if !self.keeps || std::fs::create_dir_all(&self.folder).is_err() {
            return false;
        }
        let mut value = Json::object();
        let mut list = Json::array();
        for entry in &self.entries {
            let mut one = Json::object();
            one.set("id", entry.id).set("file", entry.file.as_str());
            one.set("ours", entry.ours).set("pinned", entry.pinned);
            list.push(one);
        }
        let mut window = Json::object();
        if let Some((x, y)) = self.place.corner {
            window.set("x", x).set("y", y);
        }
        window.set("w", f64::from(self.place.w));
        if let Some(h) = self.place.h {
            window.set("h", f64::from(h));
        }
        value.set("notes", list).set("next", self.next).set("last", self.last);
        value.set("window", window).set("zoom", f64::from(self.zoom));
        write_json(&self.index(), &value).is_ok()
    }

    /// Takes in files that are new or changed, and forgets those that are gone.
    fn refresh(&mut self) -> Result<()> {
        let list = match std::fs::read_dir(&self.folder) {
            Ok(list) => list,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                self.entries.clear();
                return Ok(());
            }
            Err(_) => return Err(Error::new("The notes could not be read.")),
        };
        let mut there: HashMap<String, (String, Stamp)> = HashMap::new();
        for file in list {
            let file = file.map_err(|_| Error::new("The notes could not be read."))?;
            let (Ok(name), Ok(facts)) = (file.file_name().into_string(), file.metadata()) else {
                continue;
            };
            if is_note(&name) && facts.is_file() && there.len() < MOST_NOTES {
                there.insert(name.to_lowercase(), (name, (facts.last_write_time(), facts.file_size())));
            }
        }
        let folder = self.folder.clone();
        self.entries.retain_mut(|entry| {
            let Some((name, now)) = there.remove(&entry.file.to_lowercase()) else {
                return false;
            };
            entry.file = name;
            if entry.stamp != now {
                match read(&folder.join(&entry.file)) {
                    Ok(loaded) => (entry.title, entry.stamp) = (title(&loaded.text), loaded.stamp),
                    Err(_) if entry.title.is_empty() => entry.title = stem(&entry.file).into(),
                    Err(_) => {}
                }
            }
            true
        });
        let mut new: Vec<(String, Stamp)> = there.into_values().collect();
        new.sort_by(|a, b| (a.1 .0, &a.0).cmp(&(b.1 .0, &b.0)));
        for (file, _) in new {
            if let Ok(loaded) = read(&folder.join(&file)) {
                let (title, stamp) = (title(&loaded.text), loaded.stamp);
                self.entries.push(Entry { id: self.next, file, ours: false, pinned: false, stamp, title });
                self.next += 1;
            }
        }
        Ok(())
    }

    fn at(&self, id: u64) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id == id)
    }

    fn path(&self, at: usize) -> PathBuf {
        self.folder.join(&self.entries[at].file)
    }

    /// Pinned notes in their order, then the newest.
    fn sorted(&self) -> Vec<&Entry> {
        let mut list: Vec<&Entry> = self.entries.iter().collect();
        list.sort_by_key(|entry| (!entry.pinned, if entry.pinned { 0 } else { u64::MAX - entry.stamp.0 }));
        list
    }

    /// All notes with their texts.
    fn texts(&self) -> Vec<Note> {
        let note = |entry: &Entry| Note {
            id: format!("note:{}", entry.id),
            text: read(&self.folder.join(&entry.file)).map_or_else(|_| entry.title.clone(), |loaded| loaded.text),
            changed: rutova_core::time::filetime_to_unix_ms(entry.stamp.0) as i64,
            pinned: entry.pinned,
        };
        self.sorted().into_iter().map(note).collect()
    }

    fn blank(&mut self) -> Doc {
        self.next += 1;
        Doc { id: self.next - 1, pad: Pad::default(), crlf: false, stamp: None, hash: 0, dirty: None }
    }

    fn open(&self, id: u64) -> Result<Doc> {
        let at = self.at(id).ok_or_else(|| Error::new("This note is no longer there."))?;
        let loaded = read(&self.path(at))?;
        let hash = hashed(&loaded.text);
        Ok(Doc { id, pad: Pad::new(&loaded.text), crlf: loaded.crlf, stamp: Some(loaded.stamp), hash, dirty: None })
    }

    fn written(doc: &Doc) -> Cow<'_, str> {
        if doc.crlf { doc.pad.text().replace('\n', "\r\n").into() } else { doc.pad.text().into() }
    }

    /// The note is in this file now.
    fn kept(&mut self, doc: &mut Doc, file: String, ours: bool) {
        let stamp = stamp(&self.folder.join(&file)).unwrap_or_default();
        let title = title(doc.pad.text());
        match self.at(doc.id) {
            Some(at) => {
                let entry = &mut self.entries[at];
                (entry.file, entry.stamp, entry.title, entry.ours) = (file, stamp, title, ours);
            }
            None => self.entries.push(Entry { id: doc.id, file, ours, pinned: false, stamp, title }),
        }
        doc.stamp = Some(stamp);
        doc.hash = hashed(doc.pad.text());
        doc.dirty = None;
    }

    /// Saves the open note.
    fn keep(&mut self, doc: &mut Doc) -> Result<()> {
        let failed = || Error::new("The note could not be saved.");
        let text = Self::written(doc).into_owned();
        let Some(at) = self.at(doc.id) else {
            if text.trim().is_empty() {
                doc.dirty = None;
                return Ok(());
            }
            let file = write_new(&self.folder, &file_name(&text), &text)?;
            self.kept(doc, file, true);
            self.last = doc.id;
            self.save_index();
            return Ok(());
        };
        let path = self.path(at);
        let now = stamp(&path);
        if now.is_some() && now != doc.stamp {
            let other = read(&path);
            let same = other.is_ok_and(|other| hashed(&other.text) == doc.hash || other.text == doc.pad.text());
            if !same {
                let free = names(stem(&self.entries[at].file)).find(|name| !self.folder.join(name).exists());
                let copy = self.folder.join(free.ok_or_else(failed)?);
                std::fs::copy(&path, &copy).map_err(|_| failed())?;
            }
        }
        std::fs::create_dir_all(&self.folder).map_err(|_| failed())?;
        if text.trim().is_empty() {
            if let Ok(old) = read(&path).map(|old| old.text).as_deref().map(str::trim) {
                if old.chars().count() > 20 {
                    write_new(&self.bin(), &file_name(old), old)?;
                }
            }
        }
        let from = pending(&path, &text).map_err(|_| failed())?;
        if publish_file(&from, &path).is_err() {
            let _ = std::fs::remove_file(&from);
            return Err(failed());
        }
        let entry = &self.entries[at];
        let (file, ours) = (entry.file.clone(), entry.ours);
        self.kept(doc, file, ours);
        Ok(())
    }

    /// When its own file cannot be written, the text goes into another one.
    fn rescue(&mut self, doc: &mut Doc) -> Result<PathBuf> {
        let text = Self::written(doc).into_owned();
        let stem = file_name(&text);
        if let Ok(file) = write_new(&self.folder, &stem, &text) {
            let path = self.folder.join(&file);
            self.kept(doc, file, true);
            self.save_index();
            return Ok(path);
        }
        let beside = self.folder.parent().map(Path::to_path_buf);
        for folder in beside.into_iter().chain([std::env::temp_dir()]) {
            if let Ok(file) = write_new(&folder, &format!("Unsaved note {stem}"), &text) {
                doc.dirty = None;
                return Ok(folder.join(file));
            }
        }
        Err(Error::new("The note could not be saved."))
    }

    /// The note is put away:
    fn leave(&mut self, doc: &Doc) {
        let Some(at) = self.at(doc.id).filter(|at| self.entries[*at].ours) else {
            return;
        };
        let path = self.path(at);
        if stamp(&path) != doc.stamp {
            return;
        }
        if doc.pad.text().trim().is_empty() {
            if std::fs::remove_file(&path).is_ok() {
                self.entries.remove(at);
                self.save_index();
            }
            return;
        }
        let wanted = file_name(doc.pad.text());
        let now = stem(&self.entries[at].file);
        let short = now.rsplit_once(' ').filter(|parts| parts.1.bytes().all(|b| b.is_ascii_digit())).map(|parts| parts.0);
        if now == wanted || short == Some(wanted.as_str()) {
            return;
        }
        if let Some(name) = move_into(&path, &self.folder, &wanted) {
            self.entries[at].file = name;
            self.save_index();
        }
    }

    /// Moves a note to the deleted ones.
    fn delete(&mut self, id: u64) -> Result<()> {
        let failed = || Error::new("The note could not be deleted.");
        let at = self.at(id).ok_or_else(|| Error::new("This note is no longer there."))?;
        let path = self.path(at);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .and_then(|file| file.set_modified(SystemTime::now()))
            .map_err(|_| failed())?;
        move_into(&path, &self.bin(), stem(&self.entries[at].file)).ok_or_else(failed)?;
        self.entries.remove(at);
        self.save_index();
        Ok(())
    }

    /// File and title of the deleted notes, the last one first.
    fn deleted(&self) -> Vec<(String, String)> {
        let mut list: Vec<(u64, String, String)> = std::fs::read_dir(self.bin())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|file| {
                let name = file.file_name().into_string().ok().filter(|name| is_note(name))?;
                let loaded = read(&file.path()).ok()?;
                Some((loaded.stamp.0, name, title(&loaded.text)))
            })
            .collect();
        list.sort_by(|a, b| b.cmp(a));
        list.into_iter().map(|(_, file, title)| (file, title)).collect()
    }

    fn restore(&mut self, file: &str) -> Result<u64> {
        let from = self.bin().join(file);
        move_into(&from, &self.folder, stem(file)).ok_or_else(|| Error::new("The note could not be brought back."))
            .and_then(|name| {
                self.refresh()?;
                let entry = self.entries.iter_mut().find(|entry| entry.file == name);
                let entry = entry.ok_or_else(|| Error::new("The note could not be brought back."))?;
                entry.ours = true;
                Ok(entry.id)
            })
            .inspect(|_| {
                self.save_index();
            })
    }

    /// Notes that were deleted long ago go for good.
    fn empty_bin(&self) {
        let long = Duration::from_secs(KEPT_DAYS * 24 * 60 * 60);
        for file in std::fs::read_dir(self.bin()).into_iter().flatten().flatten() {
            let old = file.metadata().and_then(|facts| facts.modified()).is_ok_and(|time| {
                SystemTime::now().duration_since(time).is_ok_and(|age| age > long)
            });
            if old && file.file_name().to_str().is_some_and(is_note) {
                let _ = std::fs::remove_file(file.path());
            }
        }
    }

    fn export(&self, text: &str) -> Result<()> {
        let folder = self.downloads.clone().or_else(downloads).ok_or_else(|| Error::new("There is no Downloads folder."))?;
        write_new(&folder, &file_name(text), text).map(|_| ()).map_err(|_| Error::new("The file could not be saved."))
    }
}

fn downloads() -> Option<PathBuf> {
    let raw = unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) }.ok()?;
    let path = unsafe { raw.to_string() }.ok().map(PathBuf::from);
    unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(raw.0 as *const c_void)) };
    path
}

// ----- Lines on the window -----

const TEXT: f32 = 15.0;
const STEP: f32 = 24.0;
const CHUNK: usize = 64;

struct Row {
    range: Range<usize>,
    y: f32,
}

/// One line of the note, cut into the rows that fit.
struct Para {
    len: usize,
    line: Line,
    code: bool,
    first: bool,
    size: f32,
    bold: bool,
    tall: f32,
    sign_x: f32,
    words_x: f32,
    from: usize,
    rows: Vec<Row>,
    height: f32,
}

struct Piece {
    range: Range<usize>,
    look: Span,
    x: f32,
    w: f32,
    tab: bool,
}

#[derive(Default)]
struct Layout {
    text: String,
    width: f32,
    zoom: f32,
    paras: Vec<Para>,
    starts: Vec<usize>,
    tops: Vec<f32>,
    height: f32,
    widths: HashMap<(u32, bool), HashMap<Box<str>, f32>>,
}

fn is_bold(look: Span) -> bool {
    matches!(look, Span::Bold | Span::Both)
}

/// Chinese, Japanese and so on:
fn breaks(c: char) -> bool {
    matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}' | '\u{20000}'..='\u{3ffff}')
}

impl Layout {
    fn wide(&mut self, c: &mut Canvas, text: &str, size: f32, bold: bool) -> f32 {
        let known = self.widths.entry((size.to_bits(), bold)).or_default();
        if let Some(wide) = known.get(text) {
            return *wide;
        }
        let wide = c.text_width(text, size, bold);
        if known.len() > 20_000 {
            known.clear();
        }
        known.insert(text.into(), wide);
        wide
    }

    /// Works out again only the lines that changed.
    fn sync(&mut self, c: &mut Canvas, text: &str, width: f32, zoom: f32) {
        let same = self.width == width && self.zoom == zoom && !self.paras.is_empty();
        if same && self.text == text {
            return;
        }
        if self.zoom != zoom {
            self.widths.clear();
        }
        let (first, last) = if same {
            let most = self.text.len().min(text.len());
            let equal = |pair: &(&u8, &u8)| pair.0 == pair.1;
            let front = self.text.as_bytes().iter().zip(text.as_bytes()).take_while(equal).count();
            let back = self.text.as_bytes().iter().rev().zip(text.as_bytes().iter().rev()).take(most - front);
            let back = back.take_while(equal).count();
            (self.para_at(front), self.para_at(self.text.len() - back))
        } else {
            (0, self.paras.len().saturating_sub(1))
        };
        (self.width, self.zoom) = (width, zoom);
        let (start, old_end) = match self.paras.get(last) {
            Some(para) => (self.starts[first], self.starts[last] + para.len),
            None => (0, 0),
        };
        let end = text.len() - (self.text.len() - old_end);
        self.text.replace_range(start..old_end, &text[start..end]);
        let mut code = first > 0 && self.after(first - 1);
        let mut fresh = Vec::new();
        for (at, part) in text[start..end].split('\n').enumerate() {
            let para = self.para(c, part, code, first + at == 0);
            code = para.code != (para.line.kind == Kind::Fence);
            fresh.push(para);
        }
        let next = first + fresh.len();
        let gone = if self.paras.is_empty() { 0..0 } else { first..last + 1 };
        self.paras.splice(gone, fresh);
        self.place();
        for at in next..self.paras.len() {
            if self.paras[at].code == code && self.paras[at].first == (at == 0) {
                break;
            }
            let part = text[self.starts[at]..self.starts[at] + self.paras[at].len].to_string();
            self.paras[at] = self.para(c, &part, code, at == 0);
            code = self.after(at);
        }
        self.place();
    }

    /// Whether the line behind this one lies in a block of code.
    fn after(&self, at: usize) -> bool {
        self.paras[at].code != (self.paras[at].line.kind == Kind::Fence)
    }

    fn place(&mut self) {
        self.starts.clear();
        self.tops.clear();
        let (mut start, mut top) = (0, 0.0);
        for para in &self.paras {
            self.starts.push(start);
            self.tops.push(top);
            start += para.len + 1;
            top += para.height;
        }
        self.height = top;
    }

    fn para_at(&self, at: usize) -> usize {
        self.starts.partition_point(|start| *start <= at).saturating_sub(1)
    }

    fn part(&self, at: usize) -> &str {
        &self.text[self.starts[at]..self.starts[at] + self.paras[at].len]
    }

    fn para(&mut self, c: &mut Canvas, text: &str, code: bool, first: bool) -> Para {
        let zoom = self.zoom;
        let mut line = notes::line(text, code);
        let title = first && line.kind == Kind::Text && text.chars().nth(80).is_none();
        let grow = match line.kind {
            Kind::Heading(1) => 1.45,
            Kind::Heading(2) => 1.25,
            Kind::Heading(3) => 1.12,
            _ if title => 1.25,
            _ => 1.0,
        };
        let bold = title || matches!(line.kind, Kind::Heading(_));
        let size = TEXT * zoom * grow;
        let tall = (STEP * zoom * if bold { grow * 0.95 } else { 1.0 }).round();
        let inside: f32 = text[..line.indent].bytes().map(|b| if b == b'\t' { 22.0 } else { 5.5 }).sum();
        let sign_x = if line.list() || line.kind == Kind::Quote { (inside * zoom).min(self.width / 2.0) } else { 0.0 };
        let words_x = sign_x
            + match line.kind {
                Kind::Bullet => 20.0 * zoom,
                Kind::Check(_) => 28.0 * zoom,
                Kind::Number => (self.wide(c, &text[line.indent..line.start], size, false)).max(22.0 * zoom),
                Kind::Quote => 14.0 * zoom,
                Kind::Code | Kind::Fence => 10.0,
                _ => 0.0,
            };
        let from = if line.list() || line.kind == Kind::Quote { line.start } else { 0 };
        if from == 0 && line.start > 0 {
            line.spans.insert(0, (0..line.start, Span::Mark));
        }
        let above = if first { 0.0 } else if bold { (9.0 * zoom).round() } else { 0.0 };
        let below = if bold { (4.0 * zoom).round() } else if line.list() { (2.0 * zoom).round() } else { 0.0 };
        let ranges = self.wrap(c, text, &line, from, size, bold, (self.width - words_x).max(60.0));
        let rows: Vec<Row> =
            ranges.into_iter().enumerate().map(|(at, range)| Row { range, y: above + at as f32 * tall }).collect();
        let height = above + rows.len() as f32 * tall + below;
        Para { len: text.len(), line, code, first, size, bold, tall, sign_x, words_x, from, rows, height }
    }

    #[allow(clippy::too_many_arguments)]
    fn wrap(&mut self, c: &mut Canvas, text: &str, line: &Line, from: usize, size: f32, bold: bool, room: f32) -> Vec<Range<usize>> {
        let mut starts = vec![from];
        let (mut x, mut word, mut last) = (0.0, 0.0, from);
        for (span, look) in &line.spans {
            let bold = bold || is_bold(*look);
            let mut at = span.start;
            while at < span.end {
                let rest = &text[at..span.end];
                let head = rest.chars().next().unwrap_or(' ');
                let alone = breaks(head);
                let long = if alone || head == '\t' {
                    head.len_utf8()
                } else {
                    let gap = head.is_whitespace();
                    let other = |(i, c): (usize, char)| i > 0 && (c.is_whitespace() != gap || c == '\t' || breaks(c));
                    let end = rest.char_indices().take(CHUNK).find(|letter| other(*letter));
                    end.or_else(|| rest.char_indices().nth(CHUNK)).map_or(rest.len(), |letter| letter.0)
                };
                let piece = &rest[..long];
                let wide = if head == '\t' { 2.4 * size } else { self.wide(c, piece, size, bold) };
                at += long;
                if head.is_whitespace() {
                    x += word + wide;
                    word = 0.0;
                    last = at;
                    continue;
                }
                if alone {
                    x += word;
                    word = 0.0;
                    last = at - long;
                }
                word += wide;
                let start = *starts.last().unwrap_or(&from);
                if x + word > room && last > start {
                    starts.push(last);
                    x = 0.0;
                }
                if x + word > room {
                    let (mut cut, mut free) = (0, room - (word - wide));
                    while cut < piece.len() {
                        let left = &piece[cut..];
                        if self.wide(c, left, size, bold) <= free {
                            break;
                        }
                        let mut end = c.caret_at(left, size, bold, free.max(0.0));
                        while end > 0 && c.caret_x(left, size, bold, end) > free {
                            end = left[..end].char_indices().next_back().map_or(0, |letter| letter.0);
                        }
                        let start = *starts.last().unwrap_or(&from);
                        if end == 0 && at - long + cut == start {
                            end = left.chars().next().map_or(left.len(), char::len_utf8);
                        }
                        cut += end;
                        if cut < piece.len() {
                            starts.push(at - long + cut);
                        }
                        free = room;
                    }
                    word = self.wide(c, &piece[cut..], size, bold);
                    last = *starts.last().unwrap_or(&from);
                }
                if alone {
                    x += word;
                    word = 0.0;
                    last = at;
                }
            }
        }
        starts.dedup();
        let ends = starts.iter().skip(1).copied().chain([text.len()]);
        starts.iter().copied().zip(ends).map(|(start, end)| start..end).collect()
    }

    /// The parts of a row that look alike, from left to right.
    fn pieces(&self, c: &mut Canvas, at: usize, row: usize) -> Vec<Piece> {
        let (para, text) = (&self.paras[at], self.part(at));
        let shown = &para.rows[row].range;
        let mut x = para.words_x;
        let mut list = Vec::new();
        for (span, look) in &para.line.spans {
            let (mut start, end) = (span.start.max(shown.start), span.end.min(shown.end));
            while start < end {
                let part = &text[start..end];
                let tab = part.starts_with('\t');
                let long = if tab { 1 } else { part.find('\t').unwrap_or(part.len()) };
                let w = if tab { 2.4 * para.size } else { c.text_width(&part[..long], para.size, para.bold || is_bold(*look)) };
                list.push(Piece { range: start..start + long, look: *look, x, w, tab });
                x += w;
                start += long;
            }
        }
        list
    }

    fn row_of(&self, at: usize, rel: usize) -> usize {
        self.paras[at].rows.partition_point(|row| row.range.start <= rel).saturating_sub(1)
    }

    /// Where in its row a place of the line lies.
    fn x_in(&self, c: &mut Canvas, at: usize, row: usize, rel: usize) -> f32 {
        let para = &self.paras[at];
        if rel < para.from {
            return if rel <= para.line.indent { para.sign_x } else { para.words_x };
        }
        let mut x = para.words_x;
        for piece in self.pieces(c, at, row) {
            if rel <= piece.range.start {
                break;
            }
            if rel >= piece.range.end {
                x = piece.x + piece.w;
                continue;
            }
            let text = &self.part(at)[piece.range.clone()];
            return piece.x + c.caret_x(text, para.size, para.bold || is_bold(piece.look), rel - piece.range.start);
        }
        x
    }

    /// Left end, top and height of the caret in front of a place.
    fn spot(&self, c: &mut Canvas, place: usize) -> (f32, f32, f32) {
        let at = self.para_at(place);
        let rel = (place - self.starts[at]).min(self.paras[at].len);
        let row = self.row_of(at, rel);
        (self.x_in(c, at, row, rel), self.tops[at] + self.paras[at].rows[row].y, self.paras[at].tall)
    }

    /// The line and the row at this height.
    fn at_height(&self, y: f32) -> (usize, usize) {
        let at = self.tops.partition_point(|top| *top <= y).saturating_sub(1);
        let inside = y - self.tops[at];
        (at, self.paras[at].rows.partition_point(|row| row.y <= inside).saturating_sub(1))
    }

    /// The last place that is still seen on this row.
    fn row_end(&self, at: usize, row: usize) -> usize {
        let para = &self.paras[at];
        let range = &para.rows[row].range;
        let cut = if row + 1 == para.rows.len() {
            range.end
        } else {
            self.part(at)[range.clone()].char_indices().next_back().map_or(range.end, |letter| range.start + letter.0)
        };
        self.starts[at] + cut
    }

    /// The place in the note under a point.
    fn place_at(&self, c: &mut Canvas, x: f32, y: f32) -> usize {
        let (at, row) = self.at_height(y.max(0.0));
        let para = &self.paras[at];
        let mut place = self.starts[at] + para.rows[row].range.start;
        for piece in self.pieces(c, at, row) {
            if x < piece.x {
                break;
            }
            let start = self.starts[at] + piece.range.start;
            place = if x >= piece.x + piece.w {
                self.starts[at] + piece.range.end
            } else if piece.tab {
                start + usize::from(x > piece.x + piece.w / 2.0)
            } else {
                let text = &self.part(at)[piece.range.clone()];
                start + c.caret_at(text, para.size, para.bold || is_bold(piece.look), x - piece.x)
            };
        }
        place.min(self.row_end(at, row))
    }

    fn check_box(&self, at: usize) -> Option<Rect> {
        let para = &self.paras[at];
        let side = (17.0 * self.zoom).round();
        let y = self.tops[at] + para.rows[0].y + (para.tall - side) / 2.0;
        matches!(para.line.kind, Kind::Check(_)).then(|| Rect::new(para.sign_x, y, side, side))
    }
}

// ----- The window -----

const WIDE: f32 = 420.0;
const LEAST: (f32, f32) = (300.0, 170.0);
const TALLEST: f32 = 640.0;
const STRIP: f32 = 42.0;
const SIDE: f32 = 22.0;
const FOOT: f32 = 20.0;
const BUTTON: f32 = 30.0;
const FIELD: f32 = 46.0;
const LIST_ROW: f32 = 38.0;
const EDGE: f32 = 6.0;
const ZOOM: (f32, f32) = (0.8, 2.0);
const AWAY: f32 = 28.0;

const CLASS: PCWSTR = w!("RutovaSearchNotes");
const ACTIVE: u32 = WM_APP + 1;
const SAVE: usize = 1;
const BLINK: usize = 2;
const SAID: usize = 3;
const PULL: usize = 4;
const SAVE_MS: u32 = 1_000;
const AGAIN_MS: u32 = 5_000;
const LONGEST: Duration = Duration::from_secs(10);
const NOT_SAVED: &str = "Not saved yet. Trying again.";

#[derive(Debug, Clone, PartialEq)]
enum Act {
    New,
    Find,
    Pin,
    Wrap(&'static str),
    Lines(Kind),
    Copy,
    Export,
    Zoom(f32),
    Fit,
    Deleted,
    Delete,
    Open(u64),
    Restore(String),
}

struct Choice {
    label: String,
    keys: &'static str,
    pinned: bool,
    act: Act,
}

#[derive(Clone, Copy, PartialEq)]
enum List {
    Notes,
    Actions,
    Deleted,
}

/// A list to pick from, with a box to type in.
struct Picker {
    list: List,
    line: LineEdit,
    all: Vec<Choice>,
    notes: Vec<Note>,
    shown: Vec<usize>,
    picked: usize,
    first: usize,
}

impl Picker {
    fn filter(&mut self) {
        let words = self.line.text().trim().to_string();
        self.shown = if self.list == List::Notes && !words.is_empty() {
            notes::search(&self.notes, &words)
        } else {
            let fits = |at: &usize| words.is_empty() || rutova_core::search::fuzzy(&words, &self.all[*at].label).is_some();
            (0..self.all.len()).filter(fits).collect()
        };
        (self.picked, self.first) = (0, 0);
    }

    fn hint(&self) -> &'static str {
        match self.list {
            List::Notes => "Find a note",
            List::Actions => "Actions",
            List::Deleted => "Deleted notes",
        }
    }
}

struct Question {
    text: String,
    more: &'static str,
    yes: &'static str,
    act: Act,
    on_yes: bool,
}

enum Front {
    Pick(Picker),
    Ask(Question),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Spot {
    New,
    Find,
    Actions,
    Close,
    Row(usize),
    No,
    Yes,
    Text,
    Bar,
    Strip,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Drag {
    #[default]
    None,
    Text,
    Bar(f32),
}

#[derive(Clone, Copy, Default)]
struct Mods {
    ctrl: bool,
    shift: bool,
    alt: bool,
}

fn down(key: VIRTUAL_KEY) -> bool {
    let state = unsafe { GetKeyState(key.0 as i32) };
    state < 0
}

impl Mods {
    fn now() -> Self {
        Self { ctrl: down(VK_CONTROL), shift: down(VK_SHIFT), alt: down(VK_MENU) }
    }
}

struct Inner {
    files: Files,
    window: HWND,
    shown: bool,
    doc: Option<Doc>,
    canvas: Canvas,
    layout: Layout,
    size: (i32, i32),
    dpi: u32,
    work: RECT,
    scroll: f32,
    caret_on: bool,
    active: bool,
    composing: String,
    goal: Option<f32>,
    front: Option<Front>,
    drag: Drag,
    hover: Option<Spot>,
    high: Option<u16>,
    said: Option<String>,
    failing: bool,
    double: Option<(Instant, usize)>,
    sizing: (i32, i32),
    reader: Option<Reader>,
    told: Vec<Told>,
}

impl Inner {
    fn new(files: Files) -> Self {
        Self {
            files,
            window: HWND::default(),
            shown: false,
            doc: None,
            canvas: Canvas::new(),
            layout: Layout::default(),
            size: (0, 0),
            dpi: 96,
            work: RECT { left: 0, top: 0, right: 1920, bottom: 1040 },
            scroll: 0.0,
            caret_on: true,
            active: false,
            composing: String::new(),
            goal: None,
            front: None,
            drag: Drag::None,
            hover: None,
            high: None,
            said: None,
            failing: false,
            double: None,
            sizing: (0, 0),
            reader: None,
            told: Vec::new(),
        }
    }

    fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    fn units(&self) -> (f32, f32) {
        (self.size.0 as f32 / self.scale(), self.size.1 as f32 / self.scale())
    }

    fn timer(&self, id: usize, time: Option<u32>) {
        if self.window.is_invalid() {
            return;
        }
        unsafe {
            match time {
                Some(time) => {
                    SetTimer(Some(self.window), id, time, None);
                }
                None => {
                    let _ = KillTimer(Some(self.window), id);
                }
            }
        }
    }

    fn redraw(&self) {
        if !self.window.is_invalid() {
            let _ = unsafe { InvalidateRect(Some(self.window), None, false) };
        }
    }

    // ----- Notes -----

    fn failed(&mut self, why: &str) {
        self.told.push(Told::Failed(why.into()));
    }

    fn say(&mut self, text: &str) {
        self.said = Some(text.into());
        self.timer(SAID, Some(2_500));
        self.redraw();
    }

    fn ready(&mut self) {
        if let Err(error) = self.files.ready() {
            self.failed(error.message());
        }
    }

    /// Saves what was typed.
    fn save(&mut self) -> bool {
        self.timer(SAVE, None);
        let Some(doc) = self.doc.as_mut().filter(|doc| doc.dirty.is_some()) else {
            return true;
        };
        match self.files.keep(doc) {
            Ok(()) => {
                if std::mem::take(&mut self.failing) {
                    self.redraw();
                }
                self.told.push(Told::Changed);
                true
            }
            Err(error) => {
                if !std::mem::replace(&mut self.failing, true) {
                    self.failed(error.message());
                    self.redraw();
                }
                self.timer(SAVE, Some(AGAIN_MS));
                false
            }
        }
    }

    /// Puts the open note away.
    fn put_down(&mut self) -> bool {
        if !self.save() {
            let Some(doc) = &mut self.doc else {
                return false;
            };
            match self.files.rescue(doc) {
                Ok(path) => {
                    let text = format!("The note was saved as {}", path.display());
                    self.failed(&text);
                    self.failing = false;
                    self.timer(SAVE, None);
                }
                Err(_) => return false,
            }
        }
        if let Some(doc) = self.doc.take() {
            self.files.leave(&doc);
        }
        self.composing.clear();
        true
    }

    fn show_doc(&mut self, doc: Doc) {
        self.files.last = doc.id;
        self.doc = Some(doc);
        self.front = None;
        self.goal = None;
        self.scroll = 0.0;
        self.drag = Drag::None;
        self.changed();
        let (area, high) = (self.area(), self.layout.height);
        if let Some(doc) = self.doc.as_mut().filter(|_| high <= area.h) {
            let end = doc.pad.text().len();
            doc.pad.go(end, false);
        }
        self.changed();
    }

    fn open_note(&mut self, id: Option<u64>) {
        self.ready();
        let newest = || self.files.sorted().iter().max_by_key(|entry| entry.stamp.0).map(|entry| entry.id);
        let id = id.or_else(|| self.files.at(self.files.last).map(|_| self.files.last)).or_else(newest);
        let Some(id) = id else {
            return self.new_note();
        };
        if self.doc.as_ref().is_some_and(|doc| doc.id == id) {
            self.look_again();
            self.front = None;
            return self.changed();
        }
        match self.files.open(id) {
            Ok(doc) => {
                if self.put_down() {
                    self.show_doc(doc);
                }
            }
            Err(error) => {
                if self.doc.is_none() {
                    let doc = self.files.blank();
                    self.show_doc(doc);
                }
                self.say(error.message());
            }
        }
    }

    fn new_note(&mut self) {
        self.ready();
        if self.doc.as_ref().is_some_and(|doc| doc.pad.text().is_empty() && self.files.at(doc.id).is_none()) {
            self.front = None;
            return self.changed();
        }
        if self.put_down() {
            let doc = self.files.blank();
            self.show_doc(doc);
        }
    }

    /// Reads the file again when another program changed it and nothing was typed here.
    fn look_again(&mut self) {
        let Some(doc) = self.doc.as_mut().filter(|doc| doc.dirty.is_none()) else {
            return;
        };
        let Some(at) = self.files.at(doc.id) else {
            return;
        };
        let path = self.files.path(at);
        let now = stamp(&path);
        if now.is_none() || now == doc.stamp {
            return;
        }
        let Ok(loaded) = read(&path) else {
            return;
        };
        let hash = hashed(&loaded.text);
        if hash != doc.hash {
            let caret = doc.pad.caret();
            doc.pad = Pad::new(&loaded.text);
            doc.pad.go(caret, false);
        }
        (doc.crlf, doc.stamp, doc.hash) = (loaded.crlf, Some(loaded.stamp), hash);
        self.files.entries[at].stamp = loaded.stamp;
        self.files.entries[at].title = title(&loaded.text);
        self.told.push(Told::Changed);
        self.changed();
    }

    fn delete(&mut self, id: u64) -> Result<()> {
        self.ready();
        let open = self.doc.as_ref().is_some_and(|doc| doc.id == id);
        if open && !self.save() {
            return Err(Error::new("The note could not be deleted."));
        }
        let unsaved = open && self.files.at(id).is_none();
        if !unsaved {
            self.files.delete(id)?;
        }
        if open {
            self.doc = None;
            if self.shown {
                self.files.last = 0;
                self.open_note(None);
            }
        }
        self.told.push(Told::Changed);
        Ok(())
    }

    // ----- What was typed -----

    /// Works out everything again after the text, the caret or the size changed.
    fn changed(&mut self) {
        self.caret_on = true;
        if self.active {
            self.timer(BLINK, blink_time());
        }
        let before = self.size;
        self.arrange();
        self.follow();
        self.speak();
        self.redraw();
        if self.size != before && !self.window.is_invalid() {
            self.paint_now();
        }
    }

    fn edited(&mut self) {
        let mut wait = SAVE_MS;
        if let Some(doc) = &mut self.doc {
            let since = *doc.dirty.get_or_insert_with(Instant::now);
            if since.elapsed() > LONGEST && !self.failing {
                wait = 0;
            }
        }
        if wait == 0 {
            self.save();
        } else if !self.failing {
            self.timer(SAVE, Some(wait));
        }
        self.goal = None;
        self.changed();
    }

    fn edit(&mut self, change: impl FnOnce(&mut Pad)) {
        let Some(doc) = &mut self.doc else {
            return;
        };
        let before = hashed(doc.pad.text());
        change(&mut doc.pad);
        if hashed(doc.pad.text()) == before {
            self.goal = None;
            self.changed();
        } else {
            self.edited();
        }
    }

    fn write(&mut self, text: &str) {
        match &mut self.front {
            Some(Front::Pick(picker)) => {
                picker.line.insert(text);
                picker.filter();
                self.redraw();
            }
            Some(Front::Ask(_)) => {}
            None => {
                let mut fits = true;
                self.edit(|pad| fits = pad.insert(text));
                if !fits {
                    self.say("This note is full.");
                }
            }
        }
    }

    fn letter(&mut self, unit: u16) {
        let text = match (self.high.take(), unit) {
            (_, 0xD800..=0xDBFF) => {
                self.high = Some(unit);
                return;
            }
            (Some(high), 0xDC00..=0xDFFF) => String::from_utf16_lossy(&[high, unit]),
            _ => String::from_utf16_lossy(&[unit]),
        };
        let mods = Mods::now();
        if !text.chars().all(char::is_control) && (!mods.ctrl || mods.alt) {
            self.write(&text);
        }
    }

    /// Letters from an input method, such as Chinese or Japanese.
    fn composition(&mut self, flags: u32) {
        let context = unsafe { ImmGetContext(self.window) };
        if context.is_invalid() {
            return;
        }
        let read = |what| {
            let bytes = unsafe { ImmGetCompositionStringW(context, what, None, 0) };
            let mut units = vec![0u16; (bytes.max(0) as usize) / 2];
            if !units.is_empty() {
                unsafe { ImmGetCompositionStringW(context, what, Some(units.as_mut_ptr() as _), bytes as u32) };
            }
            String::from_utf16_lossy(&units)
        };
        if flags & GCS_RESULTSTR.0 != 0 {
            let text = read(GCS_RESULTSTR);
            self.composing.clear();
            self.write(&text);
        }
        if flags & GCS_COMPSTR.0 != 0 {
            self.compose(read(GCS_COMPSTR));
        }
        let (x, y) = self.caret_low();
        let form = CANDIDATEFORM {
            dwIndex: 0,
            dwStyle: CFS_CANDIDATEPOS,
            ptCurrentPos: POINT { x: (x * self.scale()) as i32, y: (y * self.scale()) as i32 },
            rcArea: RECT::default(),
        };
        unsafe {
            let _ = ImmSetCandidateWindow(context, &form);
            let _ = ImmReleaseContext(self.window, context);
        }
    }

    fn compose(&mut self, text: String) {
        if self.front.is_none() && !text.is_empty() && self.doc.as_ref().is_some_and(|doc| !doc.pad.selection().is_empty()) {
            self.edit(|pad| pad.delete(false));
        }
        self.composing = text;
        self.changed();
    }

    /// Under the caret, where the list of an input method goes.
    fn caret_low(&mut self) -> (f32, f32) {
        if self.front.is_some() {
            return (SIDE, STRIP + FIELD);
        }
        let caret = self.caret();
        let (x, y, tall) = self.layout.spot(&mut self.canvas, caret);
        let area = self.area();
        (area.x + x, area.y + y + tall - self.scroll)
    }

    /// The caret in the shown text, behind letters that are not finished.
    fn caret(&self) -> usize {
        self.doc.as_ref().map_or(0, |doc| doc.pad.caret()) + if self.front.is_none() { self.composing.len() } else { 0 }
    }

    fn command(&mut self, vk: u32, mods: Mods) -> Option<Act> {
        let command = mods.ctrl && !mods.alt;
        Some(match vk {
            _ if !command => return None,
            0x4E => Act::New,
            0x50 if mods.shift => Act::Pin,
            0x50 => Act::Find,
            0x42 => Act::Wrap("**"),
            0x49 => Act::Wrap("*"),
            0x45 => Act::Wrap("`"),
            0x58 if mods.shift => Act::Wrap("~~"),
            0x43 if mods.shift => Act::Copy,
            0x31 if mods.shift => Act::Lines(Kind::Heading(1)),
            0x37 if mods.shift => Act::Lines(Kind::Number),
            0x38 if mods.shift => Act::Lines(Kind::Bullet),
            0x39 if mods.shift => Act::Lines(Kind::Check(false)),
            0xBB | 0x6B => Act::Zoom(0.1),
            0xBD | 0x6D => Act::Zoom(-0.1),
            0x30 | 0x60 => Act::Zoom(0.0),
            _ => return None,
        })
    }

    /// False when the key means nothing here.
    fn press(&mut self, vk: u32, mods: Mods) -> bool {
        let command = mods.ctrl && !mods.alt;
        if vk == 0x4B && command {
            if matches!(&self.front, Some(Front::Pick(picker)) if picker.list == List::Actions) {
                self.front = None;
                self.changed();
            } else {
                self.open_actions();
            }
            return true;
        }
        if self.front.is_some() {
            return self.press_front(vk, mods);
        }
        if let Some(act) = self.command(vk, mods) {
            self.run(act);
            return true;
        }
        let (word, select) = (mods.ctrl, mods.shift);
        let code = self.in_code();
        match vk {
            0x1B => self.hide(),
            0x0D if mods.ctrl => {
                let ticked = self.doc.as_mut().is_some_and(|doc| doc.pad.toggle_check(doc.pad.caret()));
                if ticked {
                    self.edited();
                } else {
                    self.edit(|pad| pad.mark_lines(Kind::Check(false)));
                }
            }
            0x0D if mods.shift => self.edit(|pad| {
                pad.insert("\n");
            }),
            0x0D => self.edit(|pad| pad.enter(code)),
            0x09 if mods.ctrl => {}
            0x09 => self.edit(|pad| pad.tab(select)),
            0x08 if mods.alt => {}
            0x08 => self.edit(|pad| pad.backspace(word)),
            0x2E if mods.shift && !mods.ctrl => self.cut(),
            0x2E => self.edit(|pad| pad.delete(word)),
            0x2D if mods.shift => self.paste(),
            0x2D if mods.ctrl => self.copy_picked(),
            0x25 => self.edit(|pad| pad.left(word, select)),
            0x27 => self.edit(|pad| pad.right(word, select)),
            0x26 => self.up_down(-1.0, select),
            0x28 => self.up_down(1.0, select),
            0x21 => self.up_down(-self.page(), select),
            0x22 => self.up_down(self.page(), select),
            0x24 | 0x23 => self.home_end(vk == 0x23, mods),
            0x41 if command => self.edit(Pad::select_all),
            0x5A if command && mods.shift => self.edit(Pad::redo),
            0x5A if command => self.edit(Pad::undo),
            0x59 if command => self.edit(Pad::redo),
            0x43 if command => self.copy_picked(),
            0x58 if command => self.cut(),
            0x56 if command => self.paste(),
            0x53 if command => {
                self.save();
            }
            _ => return false,
        }
        true
    }

    fn in_code(&self) -> bool {
        let caret = self.caret();
        !self.layout.paras.is_empty() && self.layout.paras[self.layout.para_at(caret)].code
    }

    /// Rows on one page.
    fn page(&self) -> f32 {
        (self.area().h / (STEP * self.files.zoom) - 1.0).max(1.0).floor()
    }

    fn up_down(&mut self, rows: f32, select: bool) {
        let caret = self.caret();
        let (x, y, tall) = self.layout.spot(&mut self.canvas, caret);
        let goal = *self.goal.get_or_insert(x);
        let to = if rows.abs() > 1.0 {
            y + tall / 2.0 + rows * STEP * self.files.zoom
        } else {
            let (at, row) = self.layout.at_height(y + 1.0);
            let next = if rows < 0.0 {
                if row > 0 { Some((at, row - 1)) } else { at.checked_sub(1).map(|at| (at, self.layout.paras[at].rows.len() - 1)) }
            } else if row + 1 < self.layout.paras[at].rows.len() {
                Some((at, row + 1))
            } else {
                Some((at + 1, 0)).filter(|next| next.0 < self.layout.paras.len())
            };
            match next {
                Some((at, row)) => self.layout.tops[at] + self.layout.paras[at].rows[row].y + 1.0,
                None => rows * f32::MAX,
            }
        };
        let place = if to < 0.0 {
            0
        } else if to >= self.layout.height {
            self.layout.text.len()
        } else {
            self.layout.place_at(&mut self.canvas, goal, to)
        };
        if let Some(doc) = &mut self.doc {
            doc.pad.go(place, select);
        }
        self.changed();
    }

    fn home_end(&mut self, end: bool, mods: Mods) {
        let caret = self.caret();
        let at = self.layout.para_at(caret);
        let start = self.layout.starts[at];
        let row = self.layout.row_of(at, caret - start);
        let place = match (end, mods.ctrl) {
            (true, true) => self.layout.text.len(),
            (false, true) => 0,
            (true, false) => self.layout.row_end(at, row),
            (false, false) => {
                let first = start + self.layout.paras[at].rows[row].range.start;
                if row == 0 && caret == first { start } else { first }
            }
        };
        self.edit(|pad| pad.go(place, mods.shift));
    }

    fn copy_picked(&mut self) {
        let text = self.doc.as_ref().map(|doc| doc.pad.selected().replace('\n', "\r\n")).unwrap_or_default();
        if !text.is_empty() {
            if let Err(error) = run::copy_text(&text) {
                self.say(error.message());
            }
        }
    }

    fn cut(&mut self) {
        let text = self.doc.as_ref().map(|doc| doc.pad.selected().replace('\n', "\r\n")).unwrap_or_default();
        if text.is_empty() {
            return;
        }
        match run::copy_text(&text) {
            Ok(()) => self.edit(|pad| pad.delete(false)),
            Err(error) => self.say(error.message()),
        }
    }

    fn paste(&mut self) {
        if let Some(text) = clipboard_text(self.window) {
            self.write(&text);
        }
    }

    // ----- Lists and questions -----

    fn open_list(&mut self, list: List, all: Vec<Choice>, notes: Vec<Note>) {
        let mut picker = Picker { list, line: LineEdit::default(), all, notes, shown: Vec::new(), picked: 0, first: 0 };
        picker.filter();
        self.front = Some(Front::Pick(picker));
        self.hover = None;
        self.changed();
    }

    fn open_find(&mut self) {
        self.save();
        self.ready();
        let notes = self.files.texts();
        let choice = |note: &Note| Choice {
            label: title(&note.text),
            keys: "",
            pinned: note.pinned,
            act: Act::Open(number(&note.id).unwrap_or(0)),
        };
        self.open_list(List::Notes, notes.iter().map(choice).collect(), notes);
    }

    fn open_actions(&mut self) {
        let pinned = self.doc.as_ref().and_then(|doc| self.files.at(doc.id)).is_some_and(|at| self.files.entries[at].pinned);
        let mut list = vec![
            ("New Note", "Ctrl N", Act::New),
            ("Find Note", "Ctrl P", Act::Find),
            (if pinned { "Unpin Note" } else { "Pin Note" }, "Ctrl Shift P", Act::Pin),
            ("Copy Note", "Ctrl Shift C", Act::Copy),
            ("Heading", "Ctrl Shift 1", Act::Lines(Kind::Heading(1))),
            ("Small Heading", "", Act::Lines(Kind::Heading(2))),
            ("Bold", "Ctrl B", Act::Wrap("**")),
            ("Italic", "Ctrl I", Act::Wrap("*")),
            ("Strike Through", "Ctrl Shift X", Act::Wrap("~~")),
            ("Code", "Ctrl E", Act::Wrap("`")),
            ("Check Box", "Ctrl Shift 9", Act::Lines(Kind::Check(false))),
            ("List", "Ctrl Shift 8", Act::Lines(Kind::Bullet)),
            ("Numbered List", "Ctrl Shift 7", Act::Lines(Kind::Number)),
            ("Quote", "", Act::Lines(Kind::Quote)),
            ("Larger Text", "Ctrl +", Act::Zoom(0.1)),
            ("Smaller Text", "Ctrl -", Act::Zoom(-0.1)),
        ];
        if self.files.place.h.is_some() {
            list.push(("Fit Window to Text", "", Act::Fit));
        }
        list.push(("Export as a File", "", Act::Export));
        list.push(("Deleted Notes", "", Act::Deleted));
        list.push(("Delete Note", "", Act::Delete));
        let choice = |(label, keys, act): (&str, &'static str, Act)| Choice { label: label.into(), keys, pinned: false, act };
        self.open_list(List::Actions, list.into_iter().map(choice).collect(), Vec::new());
    }

    fn run(&mut self, act: Act) {
        self.front = None;
        match act {
            Act::New => self.new_note(),
            Act::Find => self.open_find(),
            Act::Pin => {
                self.save();
                let at = self.doc.as_ref().and_then(|doc| self.files.at(doc.id));
                if let Some(at) = at {
                    self.files.entries[at].pinned ^= true;
                    let entry = self.files.entries.remove(at);
                    self.files.entries.push(entry);
                    self.files.save_index();
                    self.told.push(Told::Changed);
                }
                self.changed();
            }
            Act::Wrap(mark) => self.edit(|pad| pad.wrap(mark)),
            Act::Lines(kind) => self.edit(|pad| pad.mark_lines(kind)),
            Act::Copy => {
                let text = self.doc.as_ref().map(|doc| doc.pad.text().replace('\n', "\r\n")).unwrap_or_default();
                self.changed();
                if !text.is_empty() {
                    let done = run::copy_text(&text);
                    self.say(done.as_ref().map_or_else(|error| error.message(), |()| "Copied"));
                }
            }
            Act::Export => {
                let name = file_name(self.doc.as_ref().map_or("", |doc| doc.pad.text()));
                let text = format!("Save \u{201c}{}.md\u{201d} in Downloads?", short(&name));
                self.ask(text, "", "Save", Act::Export);
            }
            Act::Zoom(by) => {
                let zoom = if by == 0.0 { 1.0 } else { ((self.files.zoom + by) * 10.0).round() / 10.0 };
                self.files.zoom = zoom.clamp(ZOOM.0, ZOOM.1);
                self.files.save_index();
                self.changed();
            }
            Act::Fit => {
                self.files.place.h = None;
                self.files.save_index();
                self.changed();
            }
            Act::Deleted => {
                self.ready();
                let choice = |(file, title)| Choice { label: title, keys: "", pinned: false, act: Act::Restore(file) };
                let list = self.files.deleted().into_iter().map(choice).collect();
                self.open_list(List::Deleted, list, Vec::new());
            }
            Act::Delete => {
                let name = title(self.doc.as_ref().map_or("", |doc| doc.pad.text()));
                self.ask(format!("Delete \u{201c}{}\u{201d}?", short(&name)), "You can bring it back for 30 days.", "Delete", Act::Delete);
            }
            Act::Open(id) => self.open_note(Some(id)),
            Act::Restore(file) => match self.files.restore(&file) {
                Ok(id) => {
                    self.told.push(Told::Changed);
                    self.open_note(Some(id));
                }
                Err(error) => {
                    self.changed();
                    self.say(error.message());
                }
            },
        }
    }

    fn ask(&mut self, text: String, more: &'static str, yes: &'static str, act: Act) {
        self.front = Some(Front::Ask(Question { text, more, yes, act, on_yes: false }));
        self.hover = None;
        self.changed();
    }

    fn answer(&mut self, yes: bool) {
        let Some(Front::Ask(question)) = self.front.take() else {
            return;
        };
        self.changed();
        if !yes {
            return;
        }
        let Some(doc) = &self.doc else {
            return;
        };
        let done = match question.act {
            Act::Delete => {
                let id = doc.id;
                self.delete(id).map(|()| "Deleted")
            }
            _ => self.files.export(&Files::written(doc)).map(|()| "Saved in Downloads"),
        };
        match done {
            Ok(text) => self.say(text),
            Err(error) => self.say(error.message()),
        }
    }

    fn press_front(&mut self, vk: u32, mods: Mods) -> bool {
        let rows = self.list_rows();
        match &mut self.front {
            Some(Front::Ask(question)) => match vk {
                0x1B => self.answer(false),
                0x0D => {
                    let yes = question.on_yes;
                    self.answer(yes);
                }
                0x09 | 0x25 | 0x27 => {
                    question.on_yes ^= true;
                    self.redraw();
                }
                _ => return false,
            },
            Some(Front::Pick(picker)) => {
                let many = picker.shown.len();
                let (word, select) = (mods.ctrl, mods.shift);
                let command = mods.ctrl && !mods.alt;
                let before = picker.line.text().to_string();
                match vk {
                    0x1B => {
                        self.front = None;
                        self.changed();
                        return true;
                    }
                    0x0D => {
                        let act = picker.shown.get(picker.picked).map(|at| picker.all[*at].act.clone());
                        if let Some(act) = act {
                            self.run(act);
                        }
                        return true;
                    }
                    0x26 if many > 0 => picker.picked = (picker.picked + many - 1) % many,
                    0x28 if many > 0 => picker.picked = (picker.picked + 1) % many,
                    0x21 => picker.picked = picker.picked.saturating_sub(rows),
                    0x22 => picker.picked = (picker.picked + rows).min(many.saturating_sub(1)),
                    0x25 => picker.line.left(word, select),
                    0x27 => picker.line.right(word, select),
                    0x24 => picker.line.home(select),
                    0x23 => picker.line.end(select),
                    0x08 => picker.line.backspace(word),
                    0x2E => picker.line.delete(word),
                    0x41 if command => picker.line.select_all(),
                    0x5A if command => picker.line.undo(),
                    0x43 if command && !picker.line.selected().is_empty() => {
                        let _ = run::copy_text(picker.line.selected());
                    }
                    0x56 if command => {
                        self.paste();
                        return true;
                    }
                    0x50 if command && picker.list == List::Notes => {
                        self.front = None;
                        self.changed();
                        return true;
                    }
                    0x4E if command => {
                        self.run(Act::New);
                        return true;
                    }
                    _ => return false,
                }
                if picker.line.text() != before {
                    picker.filter();
                }
                if picker.picked < picker.first {
                    picker.first = picker.picked;
                }
                picker.first = picker.first.max((picker.picked + 1).saturating_sub(rows));
                self.speak();
                self.redraw();
            }
            None => return false,
        }
        true
    }

    // ----- Places -----

    /// Where the text is.
    fn area(&self) -> Rect {
        let (w, h) = self.units();
        Rect::new(SIDE, STRIP + 2.0, w - 2.0 * SIDE, (h - STRIP - 2.0 - FOOT / 2.0).max(10.0))
    }

    /// The text as it is shown, with letters that are not finished.
    fn text(&self) -> Cow<'_, str> {
        let Some(doc) = &self.doc else {
            return "".into();
        };
        if self.composing.is_empty() || self.front.is_some() {
            return doc.pad.text().into();
        }
        let mut text = doc.pad.text().to_string();
        text.insert_str(doc.pad.caret(), &self.composing);
        text.into()
    }

    fn sync(&mut self) {
        let mut layout = std::mem::take(&mut self.layout);
        let width = self.area().w;
        let mut canvas = std::mem::take(&mut self.canvas);
        layout.sync(&mut canvas, &self.text(), width, self.files.zoom);
        (self.layout, self.canvas) = (layout, canvas);
    }

    fn wanted_height(&self) -> f32 {
        let room = (self.work.bottom - self.work.top) as f32 / self.scale();
        let text = self.layout.height + STRIP + 2.0 + FOOT;
        let high = self.files.place.h.unwrap_or_else(|| text.ceil().max(LEAST.1).min(TALLEST).min(room * 0.7));
        let least = match &self.front {
            Some(Front::Pick(_)) => 400.0,
            Some(Front::Ask(_)) => 230.0,
            None => LEAST.1,
        };
        high.max(least).min(room)
    }

    /// Makes the window as high as it wants to be, always fully on its screen.
    fn arrange(&mut self) {
        let scale = self.scale();
        let wide = ((self.files.place.w * scale).round() as i32).min(self.work.right - self.work.left);
        if self.drag == Drag::None || self.size.0 == 0 {
            self.size.0 = wide;
        }
        self.sync();
        let high = (self.wanted_height() * scale).round() as i32;
        if self.window.is_invalid() {
            self.size.1 = high;
            return;
        }
        let place = on_screen(self.files.place.corner, (wide, high), self.work, (AWAY * scale) as i32);
        let mut now = RECT::default();
        let _ = unsafe { GetWindowRect(self.window, &mut now) };
        if now != place {
            let flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOCOPYBITS;
            let _ = unsafe { SetWindowPos(self.window, None, place.left, place.top, wide, high, flags) };
        }
        self.size = (wide, high);
    }

    fn most_scroll(&self) -> f32 {
        (self.layout.height - self.area().h).max(0.0)
    }

    /// Scrolls so that the caret can be seen.
    fn follow(&mut self) {
        let caret = self.caret();
        if self.doc.is_some() && !self.layout.paras.is_empty() {
            let (_, y, tall) = self.layout.spot(&mut self.canvas, caret);
            let area = self.area();
            self.scroll = self.scroll.min(y - 4.0).max(y + tall + 4.0 - area.h);
        }
        self.scroll = self.scroll.clamp(0.0, self.most_scroll());
    }

    fn buttons(&self) -> [(Spot, char, Rect); 4] {
        let w = self.units().0;
        let place = |back: f32| Rect::new(w - 8.0 - back * (BUTTON + 2.0), (STRIP - BUTTON) / 2.0, BUTTON, BUTTON);
        [
            (Spot::New, '\u{E710}', place(4.0)),
            (Spot::Find, '\u{E721}', place(3.0)),
            (Spot::Actions, '\u{E712}', place(2.0)),
            (Spot::Close, '\u{E711}', place(1.0)),
        ]
    }

    fn bar(&self) -> Option<Rect> {
        let most = self.most_scroll();
        if most < 1.0 || self.front.is_some() {
            return None;
        }
        let area = self.area();
        let tall = (area.h * area.h / self.layout.height).max(30.0);
        Some(Rect::new(self.units().0 - 9.0, area.y + (area.h - tall) * self.scroll / most, 4.0, tall))
    }

    fn list_rows(&self) -> usize {
        ((self.units().1 - STRIP - FIELD - 16.0) / LIST_ROW).max(1.0) as usize
    }

    fn list_row(&self, place: usize) -> Rect {
        Rect::new(8.0, STRIP + FIELD + 8.0 + place as f32 * LIST_ROW, self.units().0 - 16.0, LIST_ROW)
    }

    /// The box with a question, and its two buttons.
    fn question(&self) -> (Rect, Rect, Rect) {
        let (w, h) = self.units();
        let wide = (w - 40.0).min(360.0);
        let front = Rect::new((w - wide) / 2.0, STRIP + (h - STRIP - 158.0).max(0.0) / 2.0 - 4.0, wide, 158.0);
        let half = (wide - 32.0 - 10.0) / 2.0;
        let no = Rect::new(front.x + 16.0, front.bottom() - 52.0, half, 36.0);
        (front, no, Rect::new(no.right() + 10.0, no.y, half, 36.0))
    }

    fn hit(&self, x: f32, y: f32) -> Option<Spot> {
        let (w, h) = self.units();
        if !Rect::new(0.0, 0.0, w, h).contains(x, y) {
            return None;
        }
        if let Some(button) = self.buttons().iter().find(|button| button.2.contains(x, y)) {
            return Some(button.0);
        }
        if y < STRIP {
            return Some(Spot::Strip);
        }
        match &self.front {
            Some(Front::Ask(_)) => {
                let (_, no, yes) = self.question();
                [(no, Spot::No), (yes, Spot::Yes)].iter().find(|spot| spot.0.contains(x, y)).map(|spot| spot.1)
            }
            Some(Front::Pick(picker)) => {
                let rows = self.list_rows().min(picker.shown.len() - picker.first.min(picker.shown.len()));
                (0..rows).find(|row| self.list_row(*row).contains(x, y)).map(|row| Spot::Row(picker.first + row))
            }
            None if self.bar().is_some() && x > w - 14.0 => Some(Spot::Bar),
            None => Some(Spot::Text),
        }
    }

    // ----- Mouse -----

    fn text_place(&mut self, x: f32, y: f32) -> usize {
        let area = self.area();
        self.layout.place_at(&mut self.canvas, x - area.x, y - area.y + self.scroll)
    }

    /// The address of the link under a point.
    fn link_at(&mut self, x: f32, y: f32) -> Option<String> {
        let area = self.area();
        let (x, y) = (x - area.x, y - area.y + self.scroll);
        if y < 0.0 || y >= self.layout.height {
            return None;
        }
        let (at, row) = self.layout.at_height(y);
        let pieces = self.layout.pieces(&mut self.canvas, at, row);
        let piece = pieces.iter().find(|piece| piece.look == Span::Link && x >= piece.x && x < piece.x + piece.w)?;
        let range = self.layout.paras[at].line.address(piece.range.start)?;
        Some(self.layout.part(at)[range].to_string())
    }

    fn check_at(&self, x: f32, y: f32) -> Option<usize> {
        let area = self.area();
        let (x, y) = (x - area.x, y - area.y + self.scroll);
        if y < 0.0 || y >= self.layout.height {
            return None;
        }
        let at = self.layout.at_height(y).0;
        let b = self.layout.check_box(at)?;
        Rect::new(b.x - 5.0, b.y - 5.0, b.w + 10.0, b.h + 10.0).contains(x, y).then(|| self.layout.starts[at])
    }

    fn click(&mut self, x: f32, y: f32, mods: Mods, double: bool) {
        match self.hit(x, y) {
            Some(Spot::New) => self.run(Act::New),
            Some(Spot::Find) => match &self.front {
                Some(Front::Pick(picker)) if picker.list == List::Notes => {
                    self.front = None;
                    self.changed();
                }
                _ => self.run(Act::Find),
            },
            Some(Spot::Actions) => {
                self.press(0x4B, Mods { ctrl: true, ..Mods::default() });
            }
            Some(Spot::Close) => self.hide(),
            Some(Spot::Row(at)) => {
                if let Some(Front::Pick(picker)) = &mut self.front {
                    picker.picked = at;
                }
                self.press_front(0x0D, Mods::default());
            }
            Some(Spot::No) => self.answer(false),
            Some(Spot::Yes) => self.answer(true),
            Some(Spot::Bar) => {
                if let Some(bar) = self.bar() {
                    let held = if y >= bar.y && y < bar.bottom() { y - bar.y } else { bar.h / 2.0 };
                    self.start(Drag::Bar(held));
                    self.dragged(x, y);
                }
            }
            Some(Spot::Text) => self.click_text(x, y, mods, double),
            _ => {}
        }
    }

    fn click_text(&mut self, x: f32, y: f32, mods: Mods, double: bool) {
        if mods.ctrl && !mods.alt {
            if let Some(address) = self.link_at(x, y) {
                if let Err(error) = run::open_address(&address) {
                    self.say(error.message());
                }
                return;
            }
        }
        if let Some(line) = self.check_at(x, y) {
            if let Some(doc) = &mut self.doc {
                doc.pad.toggle_check(line);
            }
            return self.edited();
        }
        let place = self.text_place(x, y);
        let time = Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }));
        let third = self.double.take().is_some_and(|(at, before)| at.elapsed() < time && before == place);
        let Some(doc) = &mut self.doc else {
            return;
        };
        if third {
            let line = doc.pad.line_at(place);
            doc.pad.pick(line);
        } else if double {
            let word = doc.pad.word_at(place);
            doc.pad.pick(word);
            self.double = Some((Instant::now(), place));
        } else {
            doc.pad.go(place, mods.shift);
            self.start(Drag::Text);
        }
        self.goal = None;
        self.changed();
    }

    fn start(&mut self, drag: Drag) {
        self.drag = drag;
        if !self.window.is_invalid() {
            unsafe { SetCapture(self.window) };
        }
    }

    fn let_go(&mut self) {
        if self.drag != Drag::None {
            self.drag = Drag::None;
            self.timer(PULL, None);
            let _ = unsafe { ReleaseCapture() };
        }
    }

    fn dragged(&mut self, x: f32, y: f32) {
        let area = self.area();
        match self.drag {
            Drag::Text => {
                let over = (y - area.bottom()).max(0.0) + (y - area.y).min(0.0);
                if over != 0.0 {
                    self.scroll = (self.scroll + over.clamp(-24.0, 24.0)).clamp(0.0, self.most_scroll());
                }
                self.timer(PULL, (over != 0.0).then_some(30));
                let place = self.text_place(x, y.clamp(area.y, area.bottom() - 1.0));
                if let Some(doc) = &mut self.doc {
                    doc.pad.go(place, true);
                }
                self.redraw();
            }
            Drag::Bar(held) => {
                if let Some(bar) = self.bar() {
                    let part = (y - held - area.y) / (area.h - bar.h).max(1.0);
                    self.scroll = (part * self.most_scroll()).clamp(0.0, self.most_scroll());
                    self.redraw();
                }
            }
            Drag::None => {}
        }
    }

    fn moved(&mut self, x: f32, y: f32) {
        if self.drag != Drag::None {
            return self.dragged(x, y);
        }
        let hover = self.hit(x, y).filter(|spot| !matches!(spot, Spot::Text | Spot::Strip));
        if let (Some(Spot::Row(at)), Some(Front::Pick(picker))) = (hover, &mut self.front) {
            if hover != self.hover {
                picker.picked = at;
            }
        }
        if self.hover != hover {
            self.hover = hover;
            self.redraw();
        }
    }

    fn wheel(&mut self, notches: f32) {
        let rows = self.list_rows();
        match &mut self.front {
            None => self.scroll = (self.scroll - notches * 3.0 * STEP).clamp(0.0, self.most_scroll()),
            Some(Front::Pick(picker)) => {
                let most = picker.shown.len().saturating_sub(rows);
                let by = (notches.abs() * 2.0).ceil() as usize;
                picker.first = if notches > 0.0 { picker.first.saturating_sub(by) } else { (picker.first + by).min(most) };
                picker.picked = picker.picked.clamp(picker.first, picker.first + rows - 1).min(picker.shown.len().saturating_sub(1));
            }
            Some(Front::Ask(_)) => {}
        }
        self.redraw();
    }

    // ----- Drawing -----

    /// Tells screen readers the line with the caret, or what is picked.
    fn speak(&mut self) {
        let Some(reader) = &mut self.reader else {
            return;
        };
        let (text, picked) = match &self.front {
            Some(Front::Pick(picker)) => {
                let label = picker.shown.get(picker.picked).map(|at| picker.all[*at].label.clone());
                (picker.line.text(), label.unwrap_or_default())
            }
            Some(Front::Ask(question)) => ("", question.text.clone()),
            None => (self.doc.as_ref().map_or("", |doc| doc.pad.text()), String::new()),
        };
        reader.update(text, picked);
    }

    fn draw(&mut self, part: Rect) {
        let mut c = std::mem::take(&mut self.canvas);
        let look = look::now();
        let (w, h) = self.units();
        c.clip(part);
        c.fill(Rect::new(0.0, 0.0, w, h), look.ground, 0.0);
        match &self.front {
            Some(Front::Pick(picker)) => self.draw_list(&mut c, picker),
            _ => self.draw_text(&mut c, part),
        }
        if part.y < STRIP {
            self.draw_strip(&mut c);
        }
        if let Some(Front::Ask(question)) = &self.front {
            c.fill_rgba(Rect::new(0.0, 0.0, w, h), 0, 0.28, 0.0);
            self.draw_question(&mut c, question);
        }
        c.unclip();
        self.canvas = c;
    }

    fn draw_strip(&self, c: &mut Canvas) {
        let look = look::now();
        let mut left = 16.0;
        let entry = self.doc.as_ref().and_then(|doc| self.files.at(doc.id)).map(|at| &self.files.entries[at]);
        if entry.is_some_and(|entry| entry.pinned) {
            c.symbol('\u{E718}', Rect::new(left - 3.0, 0.0, 18.0, STRIP), 12.0, look.faint);
            left += 20.0;
        }
        let buttons = self.buttons();
        let shown = match &self.said {
            Some(said) => Some((said.clone(), look.text)),
            None if self.failing => Some((NOT_SAVED.into(), look.warn)),
            None if self.scroll > 6.0 && self.front.is_none() => {
                Some((title(self.doc.as_ref().map_or("", |doc| doc.pad.text())), look.soft))
            }
            None => None,
        };
        if let Some((name, color)) = shown {
            let room = Rect::new(left, 0.0, buttons[0].2.x - 12.0 - left, STRIP);
            c.clip(room);
            c.label(&name, Rect::new(room.x, (STRIP - 22.0) / 2.0, room.w, 22.0), 13.0, color, true, false);
            c.unclip();
        }
        for (spot, sign, place) in buttons {
            let on = match &self.front {
                Some(Front::Pick(picker)) => match picker.list {
                    List::Notes => spot == Spot::Find,
                    _ => spot == Spot::Actions,
                },
                _ => false,
            };
            let hover = self.hover == Some(spot);
            if hover || on {
                c.fill(place, look.line, 8.0);
            }
            let size = if spot == Spot::Close { 11.0 } else { 14.0 };
            c.symbol(sign, place, size, if hover || on { look.text } else { look.soft });
        }
    }

    fn draw_text(&self, c: &mut Canvas, part: Rect) {
        let look = look::now();
        let area = self.area();
        let Some(doc) = self.doc.as_ref().filter(|_| !self.layout.paras.is_empty()) else {
            return;
        };
        c.clip(Rect::new(0.0, area.y, self.units().0, area.h + FOOT / 2.0));
        let top = area.y - self.scroll;
        let picked = if self.composing.is_empty() { doc.pad.selection() } else { 0..0 };
        let (from, to) = (part.y.max(area.y) - top, part.bottom().min(area.bottom() + FOOT) - top);
        let first = if from <= to { self.layout.at_height(from.max(0.0)).0 } else { self.layout.paras.len() };
        for at in first..self.layout.paras.len() {
            if self.layout.tops[at] > to {
                break;
            }
            self.draw_para(c, at, (area.x, top), (from, to), &picked);
        }
        if self.layout.text.is_empty() {
            let size = self.layout.paras[0].size;
            c.label(notes::NO_TITLE, Rect::new(area.x, top, area.w, self.layout.paras[0].tall), size, look.faint, true, false);
        }
        if self.caret_on && self.active && self.front.is_none() {
            let caret = self.caret_rect(c);
            c.fill(caret, look.text, 0.0);
        }
        c.unclip();
        if let Some(bar) = self.bar() {
            let held = matches!(self.drag, Drag::Bar(_)) || self.hover == Some(Spot::Bar);
            c.fill(bar, if held { look.faint } else { look.edge }, 2.0);
        }
    }

    fn caret_rect(&self, c: &mut Canvas) -> Rect {
        let area = self.area();
        let (x, y, tall) = self.layout.spot(c, self.caret());
        let inside = (tall * 0.12).round();
        Rect::new(area.x + x.min(area.w + 6.0) - 0.5, area.y + y - self.scroll + inside, 1.6, tall - 2.0 * inside)
    }

    fn draw_para(&self, c: &mut Canvas, at: usize, (left, top): (f32, f32), seen: (f32, f32), picked: &Range<usize>) {
        let look = look::now();
        let layout = &self.layout;
        let (para, text, start) = (&layout.paras[at], layout.part(at), layout.starts[at]);
        let y0 = top + layout.tops[at];
        let zoom = layout.zoom;
        let kind = para.line.kind;
        let done = kind == Kind::Check(true);
        let first = y0 + para.rows[0].y;
        match kind {
            Kind::Bullet => c.dot(left + para.sign_x + 7.0 * zoom, first + para.tall / 2.0 + 1.0, 2.6 * zoom, look.soft),
            Kind::Number => {
                let sign = &text[para.line.indent..para.line.start];
                c.label(sign, Rect::new(left + para.sign_x, first, para.words_x - para.sign_x + 12.0, para.tall), para.size, look.soft, false, false);
            }
            Kind::Quote => c.fill(Rect::new(left + para.sign_x, y0, 3.0, para.height), look.edge, 1.5),
            Kind::Code | Kind::Fence => {
                c.fill(Rect::new(left - 4.0, y0, layout.width + 8.0, para.height), look.raised, 0.0);
            }
            Kind::Check(done) => {
                if let Some(b) = layout.check_box(at) {
                    let b = Rect::new(left + b.x, top + b.y, b.w, b.h);
                    if done {
                        c.fill(b, look.soft, 5.0);
                        c.symbol('\u{E73E}', b, b.h * 0.7, look.ground);
                    } else {
                        c.border(b, look.faint, 1.5, 5.0);
                    }
                }
            }
            _ => {}
        }
        for (index, row) in para.rows.iter().enumerate() {
            let y = y0 + row.y;
            if y + para.tall < top + seen.0 || y > top + seen.1 {
                continue;
            }
            let pieces = layout.pieces(c, at, index);
            for piece in pieces.iter().filter(|piece| piece.look == Span::Code && kind != Kind::Code) {
                c.fill(Rect::new(left + piece.x - 2.0, y + 2.0, piece.w + 4.0, para.tall - 4.0), look.line, 4.0);
            }
            let whole = start + row.range.start..start + row.range.end;
            let last = index + 1 == para.rows.len();
            let (a, b) = (picked.start.max(if index == 0 { start } else { whole.start }), picked.end.min(whole.end));
            let line_break = last && picked.start <= whole.end && picked.end > whole.end;
            if a < b || line_break {
                let from = layout.x_in(c, at, index, a.min(whole.end) - start);
                let to = if b == whole.end {
                    pieces.last().map_or(para.words_x, |piece| piece.x + piece.w)
                } else {
                    layout.x_in(c, at, index, b.max(a) - start)
                };
                let (from, to) = (from.min(to), from.max(to) + if line_break { 6.0 } else { 0.0 });
                c.fill_rgba(Rect::new(left + from, y, to - from, para.tall), look.shine, if look.light { 0.14 } else { 0.22 }, 3.0);
            }
            for piece in pieces.iter().filter(|piece| !piece.tab) {
                let part = &text[piece.range.clone()];
                let color = match piece.look {
                    Span::Mark => look.faint,
                    _ if done || piece.look == Span::Struck || kind == Kind::Quote => look.soft,
                    _ => look.text,
                };
                let place = Rect::new(left + piece.x, y, piece.w + 40.0, para.tall);
                let bold = para.bold || is_bold(piece.look);
                if matches!(piece.look, Span::Italic | Span::Both) {
                    slanted(c, part, place, para.size, color, bold, self.scale());
                } else {
                    c.label(part, place, para.size, color, bold, false);
                }
                let wide = c.text_width(part.trim_end(), para.size, bold);
                if piece.look == Span::Struck || done && !part.trim().is_empty() {
                    let middle = y + para.tall * 0.54;
                    c.line(place.x, middle, place.x + wide, middle, color, 1.0);
                }
                if piece.look == Span::Link {
                    let low = y + para.tall * 0.5 + para.size * 0.58;
                    c.line(place.x, low, place.x + wide, low, look.faint, 1.0);
                }
            }
            if index == layout.row_of(at, (self.caret().max(start) - start).min(para.len)) && !self.composing.is_empty() {
                let end = self.caret();
                if (start..=start + para.len).contains(&end) {
                    let from = layout.x_in(c, at, index, (end - self.composing.len()).max(whole.start) - start);
                    let to = layout.x_in(c, at, index, end - start);
                    let low = y + para.tall - 3.0;
                    c.line(left + from, low, left + to, low, look.text, 1.0);
                }
            }
        }
    }

    fn draw_list(&self, c: &mut Canvas, picker: &Picker) {
        let look = look::now();
        let (w, h) = self.units();
        let field = Rect::new(SIDE, STRIP, w - 2.0 * SIDE, FIELD - 4.0);
        field_box(c, &picker.line, field, 16.0, picker.hint(), self.caret_on && self.active, &self.composing);
        c.fill(Rect::new(0.0, STRIP + FIELD, w, 1.0), look.line, 0.0);
        let rows = self.list_rows();
        if picker.shown.is_empty() {
            c.label("Nothing found", Rect::new(0.0, STRIP + FIELD, w, h - STRIP - FIELD), 14.0, look.soft, false, true);
        }
        for (place, at) in picker.shown.iter().enumerate().skip(picker.first).take(rows) {
            let choice = &picker.all[*at];
            let rect = self.list_row(place - picker.first);
            if place == picker.picked {
                c.fill(rect, look.line, 8.0);
            }
            let mut end = rect.right() - 12.0;
            if !choice.keys.is_empty() {
                let wide = c.text_width(choice.keys, 12.0, false) + 2.0;
                c.label(choice.keys, Rect::new(end - wide, rect.y, wide + 8.0, rect.h), 12.0, look.soft, false, false);
                end -= wide + 10.0;
            }
            if choice.pinned {
                c.symbol('\u{E718}', Rect::new(end - 14.0, rect.y, 16.0, rect.h), 12.0, look.soft);
                end -= 24.0;
            }
            let name = Rect::new(rect.x + 14.0, rect.y + 7.0, end - rect.x - 14.0, 24.0);
            c.label(&choice.label, name, 14.0, look.text, false, false);
        }
        if picker.shown.len() > rows {
            let room = h - STRIP - FIELD - 16.0;
            let tall = (room * rows as f32 / picker.shown.len() as f32).max(24.0);
            let part = picker.first as f32 / (picker.shown.len() - rows) as f32;
            c.fill(Rect::new(w - 5.0, STRIP + FIELD + 8.0 + (room - tall) * part, 3.0, tall), look.edge, 1.5);
        }
    }

    fn draw_question(&self, c: &mut Canvas, question: &Question) {
        let look = look::now();
        let (front, no, yes) = self.question();
        c.fill(front, look.front, 12.0);
        c.border(front, look.edge, 1.0, 12.0);
        let text = Rect::new(front.x + 16.0, front.y + 14.0, front.w - 32.0, if question.more.is_empty() { 74.0 } else { 52.0 });
        c.label(&question.text, text, 15.0, look.text, true, true);
        if !question.more.is_empty() {
            c.label(question.more, Rect::new(text.x, text.bottom() + 2.0, text.w, 22.0), 13.0, look.soft, false, true);
        }
        for (name, place, picked, spot) in [("No", no, !question.on_yes, Spot::No), (question.yes, yes, question.on_yes, Spot::Yes)] {
            let (ground, ink) = if picked { (look.main, look.on_main) } else { (look.button, look.text) };
            c.fill(place, ground, 8.0);
            if self.hover == Some(spot) && !picked {
                c.border(place, look.soft, 1.0, 8.0);
            }
            c.label(name, place, 14.0, ink, true, true);
        }
    }

    fn paint(&mut self, dc: HDC, area: RECT) {
        let whole = RECT { left: 0, top: 0, right: self.size.0, bottom: self.size.1 };
        for area in [area, whole] {
            self.canvas.see_through(true);
            if self.canvas.begin(self.size, area, self.dpi) {
                self.draw(self.part(area));
                if self.canvas.end() && self.canvas.show(dc, area) {
                    return;
                }
            }
        }
    }

    fn part(&self, area: RECT) -> Rect {
        let scale = self.scale();
        let (x, y) = (area.left as f32 / scale, area.top as f32 / scale);
        Rect::new(x, y, (area.right - area.left) as f32 / scale, (area.bottom - area.top) as f32 / scale)
    }

    fn paint_now(&mut self) {
        let dc = unsafe { GetDC(Some(self.window)) };
        self.paint(dc, RECT { left: 0, top: 0, right: self.size.0, bottom: self.size.1 });
        unsafe {
            ReleaseDC(Some(self.window), dc);
        }
    }

    // ----- Opening and closing -----

    fn set<T>(&self, attribute: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE, value: T) {
        let _ = unsafe {
            DwmSetWindowAttribute(self.window, attribute, &value as *const T as *const c_void, size_of::<T>() as u32)
        };
    }

    fn recolor(&mut self) {
        if self.window.is_invalid() {
            return;
        }
        let look = look::now();
        let edge = ((look.edge & 0xFF) << 16) | (look.edge & 0xFF00) | (look.edge >> 16);
        self.set(DWMWA_USE_IMMERSIVE_DARK_MODE, BOOL::from(!look.light));
        self.set(DWMWA_BORDER_COLOR, edge);
        self.redraw();
    }

    /// Learns the screen for this place.
    fn find_screen(&mut self) {
        let monitor = match self.files.place.corner {
            Some((x, y)) => {
                let wide = (self.files.place.w * self.scale()) as i32;
                let place = RECT { left: x, top: y, right: x + wide, bottom: y + 200 };
                unsafe { MonitorFromRect(&place, MONITOR_DEFAULTTONEAREST) }
            }
            None => {
                let mut mouse = POINT::default();
                let _ = unsafe { GetCursorPos(&mut mouse) };
                unsafe { MonitorFromPoint(mouse, MONITOR_DEFAULTTONEAREST) }
            }
        };
        self.use_screen(monitor);
    }

    fn use_screen(&mut self, monitor: HMONITOR) {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            self.work = info.rcWork;
            self.dpi = rutova_win::dpi::dpi_for_monitor(monitor).unwrap_or(96);
        }
    }

    /// Makes the window when there is none.
    fn show(&mut self, shared: &Rc<Shared>, activate: bool) -> Result<()> {
        self.shown = true;
        if self.window.is_invalid() {
            let failed = |_| Error::new("The notes window could not be made.");
            let module = unsafe { GetModuleHandleW(None) }.map_err(failed)?;
            let class = WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(procedure),
                hInstance: module.into(),
                hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            unsafe { RegisterClassW(&class) };
            self.find_screen();
            let made = unsafe {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                    CLASS,
                    w!("Notes"),
                    WS_POPUP | WS_THICKFRAME,
                    0,
                    0,
                    10,
                    10,
                    None,
                    None,
                    Some(module.into()),
                    None,
                )
            };
            self.window = made.map_err(failed)?;
            self.set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
            self.set(DWMWA_CLOAK, BOOL::from(true));
            unsafe {
                SetWindowLongPtrW(self.window, GWLP_USERDATA, Rc::as_ptr(shared) as isize);
                let _ = SetWindowPos(self.window, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
            self.reader = Some(Reader::new(self.window));
            self.recolor();
        }
        self.active = activate;
        self.changed();
        unsafe {
            let _ = ShowWindow(self.window, SW_SHOWNOACTIVATE);
            self.paint_now();
            self.set(DWMWA_CLOAK, BOOL::from(false));
            if activate {
                let _ = SetForegroundWindow(self.window);
                let _ = SetFocus(Some(self.window));
            }
        }
        Ok(())
    }

    /// Saves and closes.
    fn hide(&mut self) {
        let used = self.doc.is_some();
        if !self.put_down() {
            self.front = None;
            self.said = None;
            self.redraw();
            return;
        }
        if used {
            self.files.save_index();
        }
        self.destroy();
    }

    fn destroy(&mut self) {
        self.shown = false;
        self.active = false;
        self.reader = None;
        if !self.window.is_invalid() {
            let window = std::mem::take(&mut self.window);
            unsafe {
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                let _ = DestroyWindow(window);
            }
        }
        self.canvas = Canvas::new();
        self.layout = Layout::default();
        (self.front, self.said, self.goal, self.hover, self.double) = (None, None, None, None, None);
        (self.drag, self.size) = (Drag::None, (0, 0));
    }

    fn message(&mut self, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let point = || ((l.0 & 0xFFFF) as u16 as i16 as i32, ((l.0 >> 16) & 0xFFFF) as u16 as i16 as i32);
        let scale = self.scale();
        let units = |(x, y): (i32, i32)| (x as f32 / scale, y as f32 / scale);
        match message {
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = unsafe { BeginPaint(self.window, &mut paint) };
                self.paint(dc, paint.rcPaint);
                let _ = unsafe { EndPaint(self.window, &paint) };
            }
            WM_ACTIVATE | ACTIVE => {
                let active = w.0 & 0xFFFF != WA_INACTIVE as usize;
                if active {
                    self.look_again();
                } else {
                    self.let_go();
                    self.save();
                }
                self.active = active;
                self.caret_on = active;
                self.timer(BLINK, blink_time().filter(|_| active));
                self.redraw();
                return None;
            }
            WM_KEYDOWN => {
                let held = l.0 & (1 << 30) != 0;
                if w.0 == 0x0D && held && self.front.is_some() {
                    return Some(LRESULT(0));
                }
                if !self.press(w.0 as u32, Mods::now()) {
                    return None;
                }
            }
            WM_SYSCHAR => {}
            WM_SYSCOMMAND if w.0 & 0xFFF0 == SC_KEYMENU as usize => {}
            WM_CHAR => self.letter(w.0 as u16),
            WM_IME_STARTCOMPOSITION => {}
            WM_IME_COMPOSITION => self.composition(l.0 as u32),
            WM_IME_ENDCOMPOSITION => {
                self.composing.clear();
                self.changed();
            }
            WM_IME_SETCONTEXT => {
                let kept = l.0 & !0x8000_0000;
                return Some(unsafe { DefWindowProcW(self.window, message, w, LPARAM(kept)) });
            }
            WM_NCHITTEST => {
                let mut at = POINT { x: point().0, y: point().1 };
                let _ = unsafe { ScreenToClient(self.window, &mut at) };
                return Some(LRESULT(self.edge(at.x, at.y) as isize));
            }
            WM_NCLBUTTONDBLCLK if w.0 == HTCAPTION as usize => self.run(Act::Fit),
            WM_NCRBUTTONDOWN | WM_NCRBUTTONUP | WM_CONTEXTMENU => {}
            WM_NCMOUSEMOVE | WM_MOUSELEAVE => {
                if self.hover.take().is_some() {
                    self.redraw();
                }
                return None;
            }
            WM_MOUSEMOVE => {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.window,
                    dwHoverTime: 0,
                };
                let _ = unsafe { TrackMouseEvent(&mut track) };
                let (x, y) = units(point());
                self.moved(x, y);
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let (x, y) = units(point());
                self.click(x, y, Mods::now(), message == WM_LBUTTONDBLCLK);
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => self.let_go(),
            WM_RBUTTONUP => self.open_actions(),
            WM_MOUSEWHEEL => {
                let notches = ((w.0 >> 16) & 0xFFFF) as u16 as i16 as f32 / 120.0;
                if w.0 & 0x0008 != 0 {
                    self.run(Act::Zoom(if notches > 0.0 { 0.1 } else { -0.1 }));
                } else {
                    self.wheel(notches);
                }
            }
            WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize => {
                let mut at = POINT::default();
                let _ = unsafe { GetCursorPos(&mut at) };
                let _ = unsafe { ScreenToClient(self.window, &mut at) };
                let (x, y) = units((at.x, at.y));
                let shape = match self.hit(x, y) {
                    Some(Spot::Text) if self.check_at(x, y).is_some() => IDC_HAND,
                    Some(Spot::Text) if down(VK_CONTROL) && self.link_at(x, y).is_some() => IDC_HAND,
                    Some(Spot::Text) => IDC_IBEAM,
                    _ => IDC_ARROW,
                };
                unsafe { SetCursor(LoadCursorW(None, shape).ok()) };
                return Some(LRESULT(1));
            }
            WM_TIMER => match w.0 {
                SAVE => {
                    self.save();
                }
                BLINK => {
                    self.caret_on = !self.caret_on;
                    self.redraw_caret();
                }
                SAID => {
                    self.timer(SAID, None);
                    self.said = None;
                    self.redraw();
                }
                PULL => {
                    let mut at = POINT::default();
                    let known = unsafe { GetCursorPos(&mut at).is_ok() && ScreenToClient(self.window, &mut at).as_bool() };
                    if known && self.drag != Drag::None {
                        let (x, y) = units((at.x, at.y));
                        self.dragged(x, y);
                    }
                }
                _ => {}
            },
            WM_ENTERSIZEMOVE => self.sizing = self.size,
            WM_SIZE => {
                let size = ((l.0 & 0xFFFF) as i32, ((l.0 >> 16) & 0xFFFF) as i32);
                if size != self.size && size.0 > 0 && size.1 > 0 {
                    self.size = size;
                    self.sync();
                    self.scroll = self.scroll.clamp(0.0, self.most_scroll());
                    self.paint_now();
                }
            }
            WM_EXITSIZEMOVE => self.placed(),
            WM_DPICHANGED => {
                self.dpi = (w.0 & 0xFFFF) as u32;
                if let Some(place) = unsafe { (l.0 as *const RECT).as_ref() } {
                    self.files.place.corner = Some((place.left, place.top));
                    self.use_screen(unsafe { MonitorFromRect(place, MONITOR_DEFAULTTONEAREST) });
                    self.dpi = (w.0 & 0xFFFF) as u32;
                    self.sizing = (0, 0);
                    self.changed();
                }
            }
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                self.find_screen();
                self.changed();
                return None;
            }
            WM_QUERYENDSESSION => {
                self.save();
                return Some(LRESULT(1));
            }
            WM_GETOBJECT if l.0 as i32 == windows::Win32::UI::Accessibility::UiaRootObjectId => {
                return self.reader.as_ref().map(|reader| reader.object(self.window, w, l));
            }
            WM_CLOSE => self.hide(),
            _ => return None,
        }
        Some(LRESULT(0))
    }

    /// Which part of the frame lies here:
    fn edge(&self, x: i32, y: i32) -> u32 {
        let near = (EDGE * self.scale()) as i32;
        let (left, right) = (x < near, x >= self.size.0 - near);
        let (top, bottom) = (y < near, y >= self.size.1 - near);
        match (left, right, top, bottom) {
            (true, _, true, _) => HTTOPLEFT,
            (_, true, true, _) => HTTOPRIGHT,
            (true, _, _, true) => HTBOTTOMLEFT,
            (_, true, _, true) => HTBOTTOMRIGHT,
            (true, ..) => HTLEFT,
            (_, true, ..) => HTRIGHT,
            (_, _, true, _) => HTTOP,
            (.., true) => HTBOTTOM,
            _ => match self.hit(x as f32 / self.scale(), y as f32 / self.scale()) {
                Some(Spot::Strip) => HTCAPTION,
                _ => HTCLIENT,
            },
        }
    }

    /// The user moved the window or changed its size.
    fn placed(&mut self) {
        let mut now = RECT::default();
        if unsafe { GetWindowRect(self.window, &mut now) }.is_err() {
            return;
        }
        let units = self.units();
        self.files.place.corner = Some((now.left, now.top));
        if self.sizing != (0, 0) && self.sizing.0 != self.size.0 {
            self.files.place.w = units.0.max(LEAST.0);
        }
        if self.sizing != (0, 0) && self.sizing.1 != self.size.1 && self.front.is_none() {
            self.files.place.h = Some(units.1.max(LEAST.1));
        }
        self.use_screen(unsafe { MonitorFromRect(&now, MONITOR_DEFAULTTONEAREST) });
        self.files.save_index();
        self.changed();
    }

    /// Only the caret is drawn again when it blinks.
    fn redraw_caret(&mut self) {
        if self.front.is_some() || self.layout.paras.is_empty() {
            return self.redraw();
        }
        let mut c = std::mem::take(&mut self.canvas);
        let r = self.caret_rect(&mut c);
        self.canvas = c;
        let scale = self.scale();
        let part = RECT {
            left: ((r.x - 2.0) * scale) as i32,
            top: ((r.y - 2.0) * scale) as i32,
            right: ((r.right() + 2.0) * scale).ceil() as i32,
            bottom: ((r.bottom() + 2.0) * scale).ceil() as i32,
        };
        let _ = unsafe { InvalidateRect(Some(self.window), Some(&part), false) };
    }
}

/// Where the window goes:
fn on_screen(corner: Option<(i32, i32)>, size: (i32, i32), work: RECT, away: i32) -> RECT {
    let (x, y) = corner.unwrap_or((work.right - size.0 - away, work.top + away));
    let left = x.min(work.right - size.0).max(work.left);
    let top = y.min(work.bottom - size.1).max(work.top);
    RECT { left, top, right: left + size.0, bottom: top + size.1 }
}

fn short(name: &str) -> String {
    if name.chars().count() <= 40 {
        return name.into();
    }
    name.chars().take(38).collect::<String>().trim_end().to_string() + "\u{2026}"
}

fn number(id: &str) -> Option<u64> {
    id.strip_prefix("note:")?.parse().ok()
}

/// Leaning letters:
fn slanted(c: &mut Canvas, text: &str, place: Rect, size: f32, rgb: u32, bold: bool, scale: f32) {
    let step = 1.0 / scale;
    let (top, bottom) = ((place.y * scale).round(), (place.bottom() * scale).round());
    let base = place.y + place.h * 0.5 + size * 0.36;
    for row in 0..(bottom - top) as i32 {
        let y = (top + row as f32) * step;
        let shift = (base - y) * 0.2;
        c.offset(shift, 0.0);
        c.clip(Rect::new(place.x - size - shift, y, place.w + 2.0 * size, step));
        c.label(text, place, size, rgb, bold, false);
        c.unclip();
    }
    c.offset(0.0, 0.0);
}

/// A line to type in, with caret and selection.
fn field_box(c: &mut Canvas, line: &LineEdit, rect: Rect, size: f32, hint: &str, caret: bool, composing: &str) {
    let look = look::now();
    let mut text = line.text().to_string();
    let range = line.selection();
    let mut at = line.caret();
    if !composing.is_empty() {
        text.replace_range(range.clone(), composing);
        at = range.start + composing.len();
    }
    let x = c.caret_x(&text, size, false, at);
    let shift = (x - rect.w + 4.0).max(0.0);
    let tall = size * 1.5;
    let y = rect.y + (rect.h - tall) / 2.0;
    c.clip(Rect::new(rect.x - 1.0, rect.y, rect.w + 2.0, rect.h));
    let words = Rect::new(rect.x - shift, y, 1.0, tall);
    if text.is_empty() {
        c.label(hint, Rect { w: rect.w, ..words }, size, look.faint, false, false);
    } else {
        if composing.is_empty() && !range.is_empty() {
            let from = c.caret_x(&text, size, false, range.start);
            let to = c.caret_x(&text, size, false, range.end);
            let picked = Rect::new(rect.x + from.min(to) - shift, y, (to - from).abs(), tall);
            c.fill_rgba(picked, look.shine, if look.light { 0.14 } else { 0.22 }, 3.0);
        }
        let wide = c.text_width(&text, size, false) + 40.0;
        c.label(&text, Rect { w: wide, ..words }, size, look.text, false, false);
    }
    if caret {
        c.fill(Rect::new(rect.x + x - shift, y, 1.6, tall), look.text, 0.0);
    }
    c.unclip();
}

/// Nothing when the user wants a caret that does not blink.
fn blink_time() -> Option<u32> {
    Some(unsafe { GetCaretBlinkTime() }).filter(|time| *time != 0 && *time != u32::MAX)
}

fn clipboard_text(window: HWND) -> Option<String> {
    const UNICODE_TEXT: u32 = 13;
    unsafe {
        IsClipboardFormatAvailable(UNICODE_TEXT).ok()?;
        let start = Instant::now();
        while OpenClipboard(Some(window)).is_err() {
            if start.elapsed() > Duration::from_millis(150) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let text = GetClipboardData(UNICODE_TEXT).ok().and_then(|data| {
            let memory = HGLOBAL(data.0);
            let start = GlobalLock(memory) as *const u16;
            if start.is_null() {
                return None;
            }
            let units = std::slice::from_raw_parts(start, GlobalSize(memory) / 2);
            let end = units.iter().position(|unit| *unit == 0).unwrap_or(units.len());
            let text = String::from_utf16_lossy(&units[..end]);
            let _ = GlobalUnlock(memory);
            Some(text)
        });
        let _ = CloseClipboard();
        text
    }
}

/// Letters that an input method has not finished are taken as they are before the caret moves.
fn finish_letters(window: HWND) {
    unsafe {
        let context = ImmGetContext(window);
        if !context.is_invalid() {
            if ImmGetCompositionStringW(context, GCS_COMPSTR, None, 0) > 0 {
                let _ = ImmNotifyIME(context, NI_COMPOSITIONSTR, CPS_COMPLETE, 0);
            }
            let _ = ImmReleaseContext(window, context);
        }
    }
}

// ----- What the panel uses -----

struct Shared {
    inner: RefCell<Inner>,
    tell: Box<dyn Fn(Told)>,
}

impl Shared {
    /// News go out only when nothing here is in use any more, so the listener may ask for the notes.
    fn tell(&self) {
        let told = match self.inner.try_borrow_mut() {
            Ok(mut inner) => std::mem::take(&mut inner.told),
            Err(_) => return,
        };
        let mut changed = false;
        for news in told {
            if matches!(news, Told::Changed) && std::mem::replace(&mut changed, true) {
                continue;
            }
            (self.tell)(news);
        }
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_NCCALCSIZE if w.0 != 0 => return LRESULT(0),
        WM_ERASEBKGND => return LRESULT(1),
        WM_NCACTIVATE => return DefWindowProcW(window, message, w, LPARAM(-1)),
        WM_GETMINMAXINFO => {
            if let Some(info) = (l.0 as *mut MINMAXINFO).as_mut() {
                let scale = rutova_win::dpi::dpi_for_window(window) as f32 / 96.0;
                info.ptMinTrackSize = POINT { x: (LEAST.0 * scale) as i32, y: (LEAST.1 * scale) as i32 };
            }
            return LRESULT(0);
        }
        _ => {}
    }
    let shared = GetWindowLongPtrW(window, GWLP_USERDATA) as *const Shared;
    if shared.is_null() {
        return DefWindowProcW(window, message, w, l);
    }
    Rc::increment_strong_count(shared);
    let shared = Rc::from_raw(shared);
    if matches!(message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
        finish_letters(window);
    }
    let answer = match shared.inner.try_borrow_mut() {
        Ok(mut inner) => inner.message(message, w, l),
        Err(_) => {
            if message == WM_ACTIVATE {
                let _ = PostMessageW(Some(window), ACTIVE, w, l);
            }
            None
        }
    };
    shared.tell();
    answer.unwrap_or_else(|| DefWindowProcW(window, message, w, l))
}

/// The notes in `<folder>\notes` and their window.
pub struct Notes {
    shared: Rc<Shared>,
}

impl Notes {
    /// Makes no window and reads no files.
    pub fn new(folder: PathBuf, tell: impl Fn(Told) + 'static) -> Self {
        let inner = RefCell::new(Inner::new(Files::new(folder.join("notes"))));
        Self { shared: Rc::new(Shared { inner, tell: Box::new(tell) }) }
    }

    fn with<T>(&mut self, work: impl FnOnce(&mut Inner) -> T) -> T {
        let done = work(&mut self.shared.inner.borrow_mut());
        self.shared.tell();
        done
    }

    fn show(&mut self, open: impl FnOnce(&mut Inner)) {
        let shared = self.shared.clone();
        self.with(|inner| {
            open(inner);
            if let Err(error) = inner.show(&shared, true) {
                inner.failed(error.message());
                inner.hide();
            }
        });
    }

    pub fn toggle(&mut self) {
        if self.shared.inner.borrow().shown {
            self.close();
        } else {
            self.open(None);
        }
    }

    /// Opens a note, or the last one.
    pub fn open(&mut self, id: Option<&str>) {
        let id = id.and_then(number);
        self.show(|inner| inner.open_note(id));
    }

    pub fn create(&mut self) {
        self.show(Inner::new_note);
    }

    /// Id, title and pin of every note:
    pub fn list(&mut self) -> Vec<(String, String, bool)> {
        self.with(|inner| {
            inner.ready();
            inner.files.sorted().iter().map(|entry| (format!("note:{}", entry.id), entry.title.clone(), entry.pinned)).collect()
        })
    }

    pub fn delete(&mut self, id: &str) -> Result<()> {
        let id = number(id).ok_or_else(|| Error::new("This note is no longer there."))?;
        self.with(|inner| inner.delete(id))
    }

    /// The theme changed.
    pub fn recolor(&mut self) {
        self.with(Inner::recolor);
    }

    /// Saves and closes.
    pub fn close(&mut self) {
        self.with(Inner::hide);
    }
}

impl Drop for Notes {
    fn drop(&mut self) {
        self.with(|inner| {
            inner.hide();
            inner.destroy();
        });
    }
}

// ----- Pictures and tests -----

/// Draws the window into a file, to check how it looks.
pub fn picture(kind: &str, file: &Path, scale: u32) -> Result<()> {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let folder = std::env::temp_dir().join(format!("rutova-notes-picture-{}-{}", std::process::id(), NUMBER.fetch_add(1, Relaxed)));
    let done = draw_picture(kind, file, scale, &folder);
    let _ = std::fs::remove_dir_all(&folder);
    done
}

const SAMPLE: &str = "Trip to Penang\n\n## Pack\n- [x] Passport and tickets\n- [ ] Camera and the *small* charger\n- [ ] Rain jacket\n\n## Plan\nThe train leaves at **8:15**, platform 4. Bring breakfast, because the shop opens late.\n\n1. Walk through George Town\n2. Food at `Gurney Drive`\n\t- laksa 🍜\n\t- ~~durian~~\n\nMap: https://example.com/penang\n> Call the hotel first.";

fn draw_picture(kind: &str, file: &Path, scale: u32, folder: &Path) -> Result<()> {
    let mut inner = Inner::new(Files::new(folder.join("notes")));
    inner.dpi = 96 * scale.clamp(50, 400) / 100;
    inner.work = RECT { left: 0, top: 0, right: 8_000, bottom: 8_000 };
    inner.active = true;
    for text in ["Shopping\n- milk", "Ideas for the garden", "Books to read", "Meeting on Tuesday"] {
        inner.new_note();
        inner.write(text);
        inner.save();
    }
    inner.run(Act::Pin);
    inner.new_note();
    let none = Mods::default();
    match kind {
        "empty" => {}
        "long" => {
            inner.write(&format!("{SAMPLE}\n\n{SAMPLE}\n\n{SAMPLE}"));
            inner.run(Act::Pin);
        }
        "code" => inner.write("# Heading one\n### Heading three\nSome ***both*** and [a link](https://example.com).\n\n```rust\nfn main() {\n\tprintln!(\"Hello\");\n}\n```\n\nمرحبا بالعالم and 你好世界，今天天气很好，我们去公园散步吧，然后一起吃晚饭。\nAveryveryverylongwordwithoutanyspacesthatdoesnotfitintothewindowatall"),
        _ => inner.write(SAMPLE),
    }
    match kind {
        "selection" => {
            inner.edit(|pad| pad.go(30, false));
            (0..7).for_each(|_| {
                inner.press(0x28, Mods { shift: true, ..none });
            });
        }
        "large" => (0..4).for_each(|_| inner.run(Act::Zoom(0.1))),
        "find" => inner.run(Act::Find),
        "actions" => inner.open_actions(),
        "delete" => inner.run(Act::Delete),
        "export" => inner.run(Act::Export),
        "said" => inner.say("Copied"),
        "failed" => inner.failing = true,
        "composing" => inner.compose("にほん".into()),
        _ => {}
    }
    let (w, h) = inner.size;
    let area = RECT { left: 0, top: 0, right: w, bottom: h };
    inner.canvas.see_through(true);
    if !inner.canvas.begin((w, h), area, inner.dpi) {
        return Err(Error::new("cannot draw"));
    }
    inner.draw(inner.part(area));
    inner.canvas.end();
    let _ = unsafe {
        windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED)
    };
    let pixels = inner.canvas.pixels().ok_or_else(|| Error::new("no picture"))?;
    rutova_win::imaging::save_png_from_bgra(&pixels, w as u32, h as u32, file, w as u32, h as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            static NUMBER: AtomicU32 = AtomicU32::new(0);
            let name = format!("rutova-notes-test-{}-{}", std::process::id(), NUMBER.fetch_add(1, Relaxed));
            let folder = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn inner(&self) -> Inner {
            let mut files = Files::new(self.0.join("notes"));
            files.downloads = Some(self.0.join("Downloads"));
            Inner::new(files)
        }

        fn write(&self, name: &str, bytes: &[u8]) {
            let path = self.0.join("notes").join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }

        fn read(&self, name: &str) -> String {
            String::from_utf8(std::fs::read(self.0.join("notes").join(name)).unwrap()).unwrap()
        }

        /// The names in a folder below the notes.
        fn names(&self, below: &str) -> Vec<String> {
            let list = std::fs::read_dir(self.0.join("notes").join(below)).into_iter().flatten().flatten();
            let mut names: Vec<String> = list.map(|file| file.file_name().into_string().unwrap()).collect();
            names.retain(|name| name != "deleted" && !name.ends_with(".json"));
            names.sort();
            names
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };
    const CTRL: Mods = Mods { ctrl: true, ..NONE };
    const SHIFT: Mods = Mods { shift: true, ..NONE };

    fn text(inner: &Inner) -> &str {
        inner.doc.as_ref().unwrap().pad.text()
    }

    fn failures(inner: &mut Inner) -> usize {
        std::mem::take(&mut inner.told).iter().filter(|told| matches!(told, Told::Failed(_))).count()
    }

    #[test]
    fn a_new_note_costs_nothing_until_it_has_words() {
        let folder = Folder::new();
        let mut notes = Notes::new(folder.0.clone(), |_| {});
        assert!(notes.list().is_empty());
        assert!(!folder.0.join("notes").exists());
        let mut inner = folder.inner();
        inner.open_note(None);
        inner.hide();
        assert!(folder.names("").is_empty());
        inner.new_note();
        inner.write("Plan: a/b?\nwords");
        inner.hide();
        assert_eq!(folder.names(""), ["Plan a b.md"]);
        assert_eq!(folder.read("Plan a b.md"), "Plan: a/b?\nwords");
        let mut notes = Notes::new(folder.0.clone(), |_| {});
        assert_eq!(notes.list(), [("note:2".to_string(), "Plan: a/b?".to_string(), false)]);
    }

    #[test]
    fn the_file_follows_the_name_only_when_it_is_ours() {
        let folder = Folder::new();
        folder.write("Mine.md", b"One\r\ntwo");
        let mut inner = folder.inner();
        inner.open_note(None);
        assert_eq!(text(&inner), "One\ntwo");
        inner.write("!");
        inner.hide();
        assert_eq!(folder.read("Mine.md"), "One\r\ntwo!");
        inner.new_note();
        inner.write("First");
        assert!(inner.save());
        inner.write(" name");
        inner.hide();
        assert_eq!(folder.names(""), ["First name.md", "Mine.md"]);
        inner.new_note();
        inner.write("mine");
        inner.hide();
        assert_eq!(folder.names(""), ["First name.md", "Mine.md", "mine 2.md"]);
        let mut again = folder.inner();
        again.open_note(None);
        assert_eq!(text(&again), "mine");
        again.hide();
        assert_eq!(folder.names(""), ["First name.md", "Mine.md", "mine 2.md"]);
    }

    #[test]
    fn a_damaged_list_loses_no_notes() {
        let folder = Folder::new();
        folder.write("A.md", b"A");
        folder.write("B.md", "\u{feff}B".as_bytes());
        folder.write("C.md", &[0xFF, 0xFE, b'C', 0, b'!', 0]);
        folder.write("Not text.md", &[0xFF, 0x00, 0x80, 0x81]);
        folder.write("notes.json", b"{ broken");
        let mut inner = folder.inner();
        inner.ready();
        let mut titles: Vec<String> = inner.files.entries.iter().map(|entry| entry.title.clone()).collect();
        titles.sort();
        assert_eq!(titles, ["A", "B", "C!"]);
        assert_eq!(folder.read("notes.bad.json"), "{ broken");
        assert_eq!(folder.names("").len(), 4);
        for text in [
            r#"{"notes":[{"id":1,"file":"..\\x.md"},{"id":-4,"file":"A.md"},{"id":2,"file":"A.md"},{"id":2,"file":"B.md"},7],"next":1,"zoom":900,"window":{"x":1e300,"y":3,"w":-5,"h":"a"}}"#,
            "[]",
            "",
        ] {
            folder.write("notes.json", text.as_bytes());
            let mut inner = folder.inner();
            inner.ready();
            assert_eq!(inner.files.entries.len(), 3);
            let mut ids: Vec<u64> = inner.files.entries.iter().map(|entry| entry.id).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), 3);
            assert!(inner.files.next > ids[2]);
            assert!(inner.files.zoom <= ZOOM.1 && inner.files.place.w >= LEAST.0);
        }
    }

    #[test]
    fn changes_from_outside_are_read_and_never_overwritten() {
        let folder = Folder::new();
        let mut inner = folder.inner();
        inner.new_note();
        inner.write("Shared");
        inner.save();
        folder.write("Shared.md", b"Shared\nfrom outside");
        inner.look_again();
        assert_eq!(text(&inner), "Shared\nfrom outside");
        inner.press(0x23, CTRL);
        inner.write(" and here");
        folder.write("Shared.md", b"Shared\nsomething else");
        inner.look_again();
        assert!(inner.save());
        assert_eq!(folder.read("Shared.md"), "Shared\nfrom outside and here");
        assert_eq!(folder.read("Shared 2.md"), "Shared\nsomething else");
        std::fs::remove_file(folder.0.join("notes").join("Shared.md")).unwrap();
        inner.ready();
        inner.write("!");
        assert!(inner.save());
        assert_eq!(folder.read("Shared.md"), "Shared\nfrom outside and here!");
    }

    #[test]
    fn a_failed_save_is_told_once_and_keeps_the_text() {
        let folder = Folder::new();
        let mut inner = folder.inner();
        inner.new_note();
        inner.write("Safe");
        inner.save();
        let path = folder.0.join("notes").join("Safe.md");
        use std::os::windows::fs::OpenOptionsExt;
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        inner.write(" text");
        assert!(!inner.save());
        assert!(!inner.save());
        assert_eq!(failures(&mut inner), 1);
        assert_eq!(folder.names(""), ["Safe.md"]);
        drop(held);
        assert!(inner.save());
        assert!(!inner.failing);
        assert_eq!(folder.read("Safe.md"), "Safe text");
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        inner.write(" more");
        inner.hide();
        assert!(inner.doc.is_none());
        assert_eq!(failures(&mut inner), 2);
        assert_eq!(folder.read("Safe text more.md"), "Safe text more");
        drop(held);
        assert_eq!(folder.read("Safe.md"), "Safe text");
    }

    #[test]
    fn no_folder_no_loss() {
        let folder = Folder::new();
        std::fs::write(folder.0.join("notes"), b"x").unwrap();
        let mut inner = folder.inner();
        inner.new_note();
        inner.write("Still here");
        assert!(!inner.save());
        assert_eq!(text(&inner), "Still here");
        inner.hide();
        assert_eq!(std::fs::read_to_string(folder.0.join("Unsaved note Still here.md")).unwrap(), "Still here");
        assert_eq!(std::fs::read(folder.0.join("notes")).unwrap(), b"x");
    }

    #[test]
    fn deleted_notes_come_back_for_a_month() {
        let folder = Folder::new();
        let mut inner = folder.inner();
        inner.new_note();
        inner.write("Old plan");
        inner.run(Act::Delete);
        inner.press(0x0D, NONE);
        assert_eq!(text(&inner), "Old plan");
        inner.run(Act::Delete);
        inner.press(0x27, NONE);
        inner.press(0x0D, NONE);
        assert_eq!(folder.names("deleted"), ["Old plan.md"]);
        assert!(folder.names("").is_empty());
        inner.run(Act::Deleted);
        inner.press(0x0D, NONE);
        assert_eq!(text(&inner), "Old plan");
        assert_eq!(folder.names(""), ["Old plan.md"]);
        inner.hide();

        let days = |days: u64| SystemTime::now() - Duration::from_secs(days * 86_400);
        for (name, age) in [("Gone.md", 31), ("Kept.md", 29), ("Other.txt", 90)] {
            folder.write(&format!("deleted/{name}"), b"x");
            let file = std::fs::OpenOptions::new().write(true).open(folder.0.join("notes/deleted").join(name)).unwrap();
            file.set_modified(days(age)).unwrap();
        }
        let file = std::fs::OpenOptions::new().write(true).open(folder.0.join("notes/Old plan.md")).unwrap();
        file.set_modified(days(400)).unwrap();
        drop(file);
        let mut notes = Notes::new(folder.0.clone(), |_| {});
        let id = notes.list()[0].0.clone();
        notes.delete(&id).unwrap();
        assert!(notes.delete(&id).is_err());
        drop(notes);
        folder.inner().ready();
        assert_eq!(folder.names("deleted"), ["Kept.md", "Old plan.md", "Other.txt"]);
    }

    #[test]
    fn an_emptied_note_can_be_brought_back() {
        let folder = Folder::new();
        let mut inner = folder.inner();
        inner.new_note();
        inner.write("A long text that took some work to write");
        inner.save();
        inner.press(0x41, CTRL);
        inner.press(0x2E, NONE);
        inner.hide();
        assert!(folder.names("").is_empty());
        assert_eq!(folder.names("deleted").len(), 1);
    }

    #[test]
    fn pins_place_and_size_are_kept() {
        let folder = Folder::new();
        let mut inner = folder.inner();
        for name in ["One", "Two", "Three"] {
            inner.new_note();
            inner.write(name);
            inner.save();
            if name != "Two" {
                inner.press(0x50, Mods { shift: true, ..CTRL });
            }
        }
        inner.press(0xBB, CTRL);
        inner.files.place = Place { corner: Some((-300, 40)), w: 500.0, h: Some(333.0) };
        inner.hide();
        let mut inner = folder.inner();
        inner.open_note(None);
        assert_eq!(text(&inner), "Three");
        let titles: Vec<&str> = inner.files.sorted().iter().map(|entry| entry.title.as_str()).collect();
        assert_eq!(titles, ["One", "Three", "Two"]);
        assert_eq!(inner.files.zoom, 1.1);
        assert_eq!(inner.files.place, Place { corner: Some((-300, 40)), w: 500.0, h: Some(333.0) });
    }

    #[test]
    fn notes_are_found_by_what_is_in_them() {
        let folder = Folder::new();
        let mut inner = folder.inner();
        for text in ["Food\nrice and beans", "Work\ncall the office"] {
            inner.new_note();
            inner.write(text);
        }
        inner.press(0x50, CTRL);
        inner.write("beans");
        inner.press(0x0D, NONE);
        assert_eq!(text(&inner), "Food\nrice and beans");
        inner.press(0x50, CTRL);
        inner.write("nowhere");
        inner.press(0x0D, NONE);
        assert!(inner.front.is_some());
        inner.press(0x1B, NONE);
        assert!(inner.front.is_none() && inner.doc.is_some());
    }

    #[test]
    fn a_note_can_be_exported() {
        let folder = Folder::new();
        let mut inner = folder.inner();
        inner.new_note();
        inner.write("Report");
        for _ in 0..2 {
            inner.run(Act::Export);
            inner.answer(true);
        }
        inner.run(Act::Export);
        inner.answer(false);
        let mut names: Vec<_> = std::fs::read_dir(folder.0.join("Downloads")).unwrap().flatten().map(|file| file.file_name()).collect();
        names.sort();
        assert_eq!(names, ["Report 2.md", "Report.md"]);
    }

    /// Every row covers its line without gaps, and every place is found again where it is drawn.
    #[test]
    fn rows_and_places_fit_together() {
        let folder = Folder::new();
        let mut inner = folder.inner();
        inner.new_note();
        inner.write(&format!(
            "{SAMPLE}\n\t\tdeep\ttabs\n# Big **heading** that goes on for more than one row, surely\n{}\n{}\n\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467} x",
            "longword".repeat(30),
            "\u{4f60}\u{597d}".repeat(60)
        ));
        let width = inner.area().w;
        let mut c = std::mem::take(&mut inner.canvas);
        let layout = &inner.layout;
        for (at, para) in layout.paras.iter().enumerate() {
            assert_eq!(para.rows[0].range.start, para.from);
            assert_eq!(para.rows.last().unwrap().range.end, para.len);
            for (index, row) in para.rows.iter().enumerate() {
                if index > 0 {
                    assert_eq!(para.rows[index - 1].range.end, row.range.start);
                    assert!(!row.range.is_empty());
                }
                let text = &layout.part(at)[row.range.clone()];
                let seen = row.range.start + text.trim_end().len();
                let right = layout.x_in(&mut c, at, index, seen);
                assert!(right <= width + 1.0, "{right} in {text:?}");
                let y = layout.tops[at] + row.y + para.tall / 2.0;
                for (place, _) in text.char_indices() {
                    let x = layout.x_in(&mut c, at, index, row.range.start + place);
                    let found = layout.place_at(&mut c, x + 0.1, y);
                    let back = layout.x_in(&mut c, at, index, found - layout.starts[at]);
                    assert!((back - x).abs() < 0.6, "{text:?} {place}: {x} {back}");
                }
            }
        }
    }

    #[test]
    fn up_and_down_keep_their_column() {
        let folder = Folder::new();
        let mut inner = folder.inner();
        inner.new_note();
        inner.write("a longer first line\nx\n- [ ] another long line");
        inner.edit(|pad| pad.go(10, false));
        inner.press(0x28, NONE);
        assert_eq!(inner.caret(), 21);
        inner.press(0x28, NONE);
        let third = inner.caret();
        assert!(third > 29 && third < 45, "{third}");
        inner.press(0x26, NONE);
        inner.press(0x26, SHIFT);
        assert_eq!(inner.caret(), 10);
        assert_eq!(inner.doc.as_ref().unwrap().pad.selected(), "irst line\nx");
        inner.press(0x28, NONE);
        inner.press(0x22, NONE);
        assert_eq!(inner.caret(), text(&inner).len());
        inner.press(0x21, NONE);
        assert_eq!(inner.caret(), 0);
    }

    #[test]
    fn the_mouse_picks_words_and_ticks_boxes() {
        let folder = Folder::new();
        let mut inner = folder.inner();
        inner.new_note();
        inner.write("Title\nsome words here\n- [ ] milk\nhttps://example.com");
        let area = inner.area();
        let spot = |inner: &mut Inner, place| {
            let (x, y, tall) = inner.layout.spot(&mut inner.canvas, place);
            (area.x + x + 2.0, area.y + y + tall / 2.0)
        };
        let (x, y) = spot(&mut inner, 13);
        inner.click(x, y, NONE, false);
        inner.let_go();
        inner.click(x, y, NONE, true);
        assert_eq!(inner.doc.as_ref().unwrap().pad.selected(), "words");
        inner.click(x, y, NONE, false);
        assert_eq!(inner.doc.as_ref().unwrap().pad.selected().trim_end(), "some words here");
        inner.click(x, y, NONE, false);
        let (x, y) = spot(&mut inner, 24);
        inner.dragged(x, y);
        inner.let_go();
        assert!(!inner.doc.as_ref().unwrap().pad.selected().is_empty());
        let b = inner.layout.check_box(2).unwrap();
        inner.click(area.x + b.x + 5.0, area.y + b.y + 5.0, NONE, false);
        assert!(text(&inner).contains("- [x] milk"));
        let (x, y) = spot(&mut inner, 40);
        assert_eq!(inner.link_at(x, y).as_deref(), Some("https://example.com"));
        assert_eq!(inner.link_at(area.x + 1.0, area.y + 3.0), None);
    }

    /// Changing a line gives the same rows as making everything anew.
    #[test]
    fn small_changes_give_the_same_rows() {
        let mut c = Canvas::new();
        let mut layout = Layout::default();
        let mut text = String::from(SAMPLE);
        layout.sync(&mut c, &text, 370.0, 1.0);
        let parts = ["\n", "```\n", "# ", "x", "- [ ] y\n", " many words in one go ", "\u{e9}", "```"];
        let mut seed = 7usize;
        for step in 0..400 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7FFF_FFFF;
            let mut at = seed % (text.len() + 1);
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            if step % 3 == 0 {
                let mut end = (at + seed % 23).min(text.len());
                while !text.is_char_boundary(end) {
                    end += 1;
                }
                text.replace_range(at..end, "");
            } else {
                text.insert_str(at, parts[seed / 7 % parts.len()]);
            }
            layout.sync(&mut c, &text, 370.0, 1.0);
            let mut fresh = Layout::default();
            fresh.sync(&mut c, &text, 370.0, 1.0);
            assert_eq!(layout.text, text);
            assert_eq!(layout.starts, fresh.starts, "{text:?}");
            assert_eq!(layout.tops, fresh.tops, "{text:?}");
            let states = |layout: &Layout| layout.paras.iter().map(|para| (para.code, para.line.clone())).collect::<Vec<_>>();
            assert_eq!(states(&layout), states(&fresh));
        }
    }

    #[test]
    fn a_long_note_stays_quick() {
        let folder = Folder::new();
        let mut inner = folder.inner();
        inner.new_note();
        let line = "- [ ] some **words** to fill the line and one more thing to do\n";
        let start = Instant::now();
        inner.write(&line.repeat(100_000 / line.len()));
        let first = start.elapsed();
        inner.edit(|pad| pad.go(50_000, false));
        let start = Instant::now();
        for _ in 0..100 {
            inner.write("a");
        }
        let typing = start.elapsed() / 100;
        inner.new_note();
        let start = Instant::now();
        inner.write(&"words and ".repeat(10_000));
        for _ in 0..5 {
            inner.write("a");
        }
        let single = start.elapsed();
        println!("first {first:?}, a letter {typing:?}, one line {single:?}");
        assert!(first.as_millis() < 5_000 && typing.as_millis() < 60 && single.as_millis() < 10_000);
    }

    #[test]
    fn letters_in_the_making_are_only_shown() {
        let folder = Folder::new();
        let mut inner = folder.inner();
        inner.new_note();
        inner.write("ab");
        inner.press(0x25, NONE);
        inner.compose("\u{306b}\u{307b}".into());
        assert_eq!((text(&inner), inner.text().as_ref()), ("ab", "a\u{306b}\u{307b}b"));
        assert_eq!(inner.caret(), 7);
        inner.compose(String::new());
        inner.letter(0xD83D);
        inner.letter(0xDE00);
        assert_eq!(text(&inner), "a\u{1F600}b");
    }

    #[test]
    fn the_window_is_always_on_a_screen() {
        let work = RECT { left: 0, top: 0, right: 1000, bottom: 700 };
        let place = |corner, size| {
            let place = on_screen(corner, size, work, 20);
            (place.left, place.top, place.right, place.bottom)
        };
        assert_eq!(place(None, (400, 200)), (580, 20, 980, 220));
        assert_eq!(place(Some((-5_000, 9_000)), (400, 200)), (0, 500, 400, 700));
        assert_eq!(place(Some((10, 10)), (2_000, 200)).0, 0);
    }

    /// Set RUTOVA_NOTES_PICTURES to a folder.
    #[test]
    #[ignore = "writes pictures to look at"]
    fn pictures() {
        let Some(folder) = std::env::var_os("RUTOVA_NOTES_PICTURES").map(PathBuf::from) else {
            return;
        };
        for theme in ["dark", "light"] {
            look::choose(theme, || false);
            for kind in ["note", "empty", "long", "code", "selection", "large", "find", "actions", "delete", "export", "said", "failed", "composing"] {
                picture(kind, &folder.join(format!("{theme} {kind}.png")), 150).unwrap();
            }
            for scale in [100, 200] {
                picture("note", &folder.join(format!("{theme} note {scale}.png")), scale).unwrap();
            }
        }
    }

    fn pump(time: u64) {
        let start = Instant::now();
        let mut message = MSG::default();
        while start.elapsed() < Duration::from_millis(time) {
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    /// Our own window on the real screen, without the keyboard and with messages sent only to it.
    #[test]
    #[ignore = "shows a window for a moment"]
    fn a_real_window() {
        let folder = Folder::new();
        let news = Rc::new(RefCell::new(0));
        let heard = news.clone();
        let mut notes = Notes::new(folder.0.clone(), move |_| *heard.borrow_mut() += 1);
        let shared = notes.shared.clone();
        notes.with(|inner| {
            inner.new_note();
            inner.show(&shared, false).unwrap();
        });
        pump(100);
        let window = shared.inner.borrow().window;
        let place = || {
            let mut place = RECT::default();
            unsafe { GetWindowRect(window, &mut place) }.unwrap();
            place
        };
        let send = |message, w, l| unsafe { SendMessageW(window, message, Some(WPARAM(w)), Some(LPARAM(l))) };
        assert!(unsafe { IsWindowVisible(window) }.as_bool());
        let first = place();
        for unit in "Live note\r- [ ] one".encode_utf16() {
            match unit {
                13 => send(WM_KEYDOWN, 0x0D, 1),
                unit => send(WM_CHAR, unit as usize, 1),
            };
        }
        for _ in 0..12 {
            send(WM_KEYDOWN, 0x0D, 1);
            send(WM_CHAR, 0x78, 1);
        }
        pump(100);
        let grown = place();
        assert!(grown.bottom > first.bottom, "the window grows");
        assert_eq!((grown.left, grown.top, grown.right), (first.left, first.top, first.right));
        assert!(folder.names("").is_empty());
        pump(1_500);
        assert_eq!(folder.names(""), ["Live note.md"]);
        assert!(*news.borrow() > 0);
        notes.recolor();
        let at = |x: i32, y: i32| ((y as u16 as isize) << 16) | x as u16 as isize;
        assert_eq!(send(WM_NCHITTEST, 0, at(grown.left + 60, grown.top + 20)).0, HTCAPTION as isize);
        assert_eq!(send(WM_NCHITTEST, 0, at(grown.left + 60, grown.top + 200)).0, HTCLIENT as isize);
        assert_eq!(send(WM_NCHITTEST, 0, at(grown.left + 1, grown.top + 200)).0, HTLEFT as isize);
        send(WM_ENTERSIZEMOVE, 0, 0);
        unsafe { SetWindowPos(window, None, grown.left - 50, grown.top, grown.right - grown.left + 50, 500, SWP_NOACTIVATE | SWP_NOZORDER) }.unwrap();
        send(WM_EXITSIZEMOVE, 0, 0);
        pump(50);
        let mine = place();
        assert_eq!((mine.left, mine.bottom - mine.top), (grown.left - 50, 500));
        notes.close();
        assert!(!unsafe { IsWindow(Some(window)) }.as_bool());
        assert!(shared.inner.borrow().layout.paras.is_empty());
        notes.with(|inner| {
            inner.open_note(None);
            inner.show(&shared, false).unwrap();
        });
        let window = shared.inner.borrow().window;
        let mut again = RECT::default();
        unsafe { GetWindowRect(window, &mut again) }.unwrap();
        assert_eq!(again, mine);
        unsafe { SendMessageW(window, WM_KEYDOWN, Some(WPARAM(0x1B)), Some(LPARAM(1))) };
        assert!(!shared.inner.borrow().shown);
        assert!(!unsafe { IsWindow(Some(window)) }.as_bool());
        notes.with(|inner| {
            inner.new_note();
            inner.show(&shared, false).unwrap();
            inner.write("Dropped");
        });
        drop(notes);
        assert_eq!(folder.names(""), ["Dropped.md", "Live note.md"]);
    }
}
