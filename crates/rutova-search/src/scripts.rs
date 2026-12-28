//! Script commands:

use rutova_core::search::scripts::{
    clean, ending, error_line, hidden, last_line, quoted, read, refused, template, Kind, Script, MOST_OUTPUT,
};
use rutova_core::{Error, Result};
use rutova_win::strings::to_wide;
use rutova_win::OwnedHandle;
use std::collections::BTreeMap;
use std::ffi::{c_void, OsString};
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0};
use windows::Win32::Globalization::{GetOEMCP, MultiByteToWideChar, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
use windows::Win32::Security::{
    GetTokenInformation, TokenElevationType, TokenElevationTypeFull, TOKEN_ELEVATION_TYPE, TOKEN_QUERY,
};
use windows::Win32::Storage::FileSystem::{
    ReadFile, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
    FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_SYSTEM,
};
use windows::Win32::System::JobObjects::{CreateJobObjectW, TerminateJobObject};
use windows::Win32::System::Pipes::{CreatePipe, PeekNamedPipe};
use windows::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetCurrentProcess, GetExitCodeProcess, InitializeProcThreadAttributeList,
    OpenProcessToken, UpdateProcThreadAttribute, WaitForSingleObject, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT,
    EXTENDED_STARTUPINFO_PRESENT, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_JOB_LIST, STARTF_FORCEOFFFEEDBACK, STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

// ---- Finding ----

const MOST_SCRIPTS: usize = 500;
const MOST_ENTRIES: usize = 20_000;
const MOST_DEEP: usize = 8;
const HEAD: u64 = 8 * 1024;

fn has(attributes: u32, what: u32) -> bool {
    attributes & what != 0
}

/// Opening it would fetch it from the internet.
fn in_cloud(attributes: u32) -> bool {
    let marks = FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    has(attributes, marks.0)
}

/// The first few KB as text.
fn head(path: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    File::open(path).ok()?.take(HEAD).read_to_end(&mut bytes).ok()?;
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect();
        return Some(String::from_utf16_lossy(&units));
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The script commands in a folder and the folders below, by title.
pub fn list(folder: &str) -> Vec<Script> {
    let mut scripts = Vec::new();
    let mut left = MOST_ENTRIES;
    let mut todo = vec![(PathBuf::from(folder), 0)];
    'all: while let Some((folder, deep)) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            left -= 1;
            if left == 0 || scripts.len() >= MOST_SCRIPTS {
                break 'all;
            }
            let Ok(about) = entry.metadata() else { continue };
            let attributes = about.file_attributes();
            if about.is_symlink() || in_cloud(attributes) {
                continue;
            }
            let (name, path) = (entry.file_name(), entry.path());
            let (Some(name), Some(text)) = (name.to_str(), path.to_str()) else { continue };
            if about.is_dir() {
                let hidden = has(attributes, FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0);
                if deep < MOST_DEEP && !hidden && !name.starts_with('.') && name != "node_modules" {
                    todo.push((path, deep + 1));
                }
            } else if Kind::of(name).is_some() && name.contains('.') {
                scripts.extend(head(&path).and_then(|start| read(text, &start)));
            }
        }
    }
    scripts.sort_by_cached_key(|script| (script.title.to_lowercase(), script.path.clone()));
    scripts
}

// ---- Programs that run them ----

/// Folders where programs are looked for.
fn program_folders() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).filter(|folder| folder.is_absolute()).collect()
}

fn known_folder(name: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_default()
}

fn windows_folder() -> PathBuf {
    let folder = known_folder("SystemRoot");
    if folder.is_absolute() {
        folder
    } else {
        PathBuf::from("C:\\Windows")
    }
}

/// Store programs are links that cannot be opened, so only their name is looked at.
fn is_there(path: &Path) -> bool {
    path.is_absolute() && path.symlink_metadata().is_ok_and(|about| !about.is_dir())
}

fn in_store_links(path: &Path) -> bool {
    path.parent().is_some_and(|folder| folder.ends_with("Microsoft\\WindowsApps"))
}

/// Windows has a "python.exe" that only opens the Store.
fn is_empty_stand_in(path: &Path) -> bool {
    in_store_links(path)
        && !path.parent().and_then(|folder| std::fs::read_dir(folder).ok()).is_some_and(|entries| {
            entries.flatten().any(|entry| entry.file_name().to_string_lossy().starts_with("PythonSoftwareFoundation."))
        })
}

fn first(names: &[&str], more: &[PathBuf], fits: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let folders = program_folders();
    names
        .iter()
        .flat_map(|name| folders.iter().map(move |folder| folder.join(name)))
        .chain(more.iter().cloned())
        .find(|path| is_there(path) && fits(path))
}

/// The script itself asks for the new PowerShell.
fn wants_new_powershell(start: &str) -> bool {
    start.lines().enumerate().any(|(at, line)| {
        let line = line.trim_start_matches('\u{feff}').trim().to_ascii_lowercase();
        (at == 0 && line.starts_with("#!") && line.contains("pwsh"))
            || line.strip_prefix("#requires").is_some_and(|rest| {
                let version = rest.split_once("-version").map_or("", |(_, rest)| rest.trim_start());
                version.starts_with(['6', '7', '8', '9']) || rest.contains("core")
            })
    })
}

fn program(kind: Kind, start: &str) -> Result<PathBuf> {
    let (programs, local) = (known_folder("ProgramFiles"), known_folder("LOCALAPPDATA"));
    let (found, missing) = match kind {
        Kind::PowerShell if wants_new_powershell(start) => (
            first(&["pwsh.exe"], &[programs.join("PowerShell\\7\\pwsh.exe")], |_| true),
            "This script needs PowerShell 7, which is not installed.",
        ),
        Kind::PowerShell => (
            Some(windows_folder().join("System32\\WindowsPowerShell\\v1.0\\powershell.exe")).filter(|path| is_there(path)),
            "Windows PowerShell was not found.",
        ),
        Kind::Batch => (
            Some(windows_folder().join("System32\\cmd.exe")).filter(|path| is_there(path)),
            "The Windows command program was not found.",
        ),
        Kind::Python => (
            first(&["py.exe"], &[local.join("Programs\\Python\\Launcher\\py.exe"), windows_folder().join("py.exe")], |_| true)
                .or_else(|| first(&["python.exe", "python3.exe"], &[], |path| !is_empty_stand_in(path))),
            "Python is not installed. This script needs it.",
        ),
        Kind::Node => (
            first(&["node.exe"], &[programs.join("nodejs\\node.exe")], |_| true),
            "Node.js is not installed. This script needs it.",
        ),
        Kind::Bash => {
            let git = first(&["git.exe"], &[], |path| !in_store_links(path));
            let beside = git.iter().flat_map(|git| git.ancestors().skip(2).take(2)).map(|top| top.join("bin\\bash.exe"));
            let usual = [programs.join("Git\\bin\\bash.exe"), local.join("Programs\\Git\\bin\\bash.exe")];
            (usual.into_iter().chain(beside).find(|path| is_there(path)), "Git Bash is not installed. This script needs it.")
        }
    };
    found.ok_or_else(|| Error::new(missing))
}

// ---- Starting ----

const BASH_LINE: &str = "set -- \"$RUTOVA_SCRIPT\"; i=1; \
while [ \"$i\" -le \"$RUTOVA_COUNT\" ]; do v=\"RUTOVA_VALUE_$i\"; set -- \"$@\" \"${!v}\"; unset \"$v\"; i=$((i+1)); done; \
unset RUTOVA_SCRIPT RUTOVA_COUNT i v; exec \"$BASH\" \"$@\"";

struct Start {
    program: PathBuf,
    line: String,
    more: Vec<(&'static str, String)>,
}

fn plan(kind: Kind, program: PathBuf, path: &str, values: &[String], utf8: bool) -> Start {
    let mut line = quoted(&program.to_string_lossy());
    let mut more = Vec::new();
    let mut add = |words: &[String]| {
        for word in words {
            line.push(' ');
            line.push_str(word);
        }
    };
    let arguments: Vec<String> = values.iter().map(|value| quoted(value)).collect();
    match kind {
        Kind::PowerShell => {
            add(&["-NoLogo -NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File".into(), quoted(path)]);
            add(&arguments);
        }
        Kind::Batch => {
            more.push(("RUTOVA_SCRIPT", path.to_string()));
            let mut inner = String::new();
            if utf8 {
                let pages = windows_folder().join("System32\\chcp.com");
                inner = format!("\"{}\" 65001 >nul & ", pages.to_string_lossy());
            }
            inner.push_str("\"%RUTOVA_SCRIPT%\"");
            for value in values {
                inner.push_str(&format!(" \"{value}\""));
            }
            add(&[format!("/d /e:on /v:off /s /c \"{inner}\"")]);
        }
        Kind::Python => {
            more.push(("PYTHONIOENCODING", "utf-8".into()));
            more.push(("PYTHONUNBUFFERED", "1".into()));
            add(&[quoted(path)]);
            add(&arguments);
        }
        Kind::Node => {
            add(&[quoted(path)]);
            add(&arguments);
        }
        Kind::Bash => {
            more.push(("RUTOVA_SCRIPT", path.replace('\\', "/")));
            more.push(("RUTOVA_COUNT", values.len().to_string()));
            for (name, value) in ["RUTOVA_VALUE_1", "RUTOVA_VALUE_2", "RUTOVA_VALUE_3"].iter().zip(values) {
                more.push((name, value.clone()));
            }
            add(&["-c".into(), quoted(BASH_LINE)]);
        }
    }
    Start { program, line, more }
}

/// All variables of ours with some more, as Windows wants them.
fn surroundings(more: &[(&'static str, String)]) -> Vec<u16> {
    let mut all: BTreeMap<String, (OsString, OsString)> =
        std::env::vars_os().map(|(name, value)| (name.to_string_lossy().to_uppercase(), (name, value))).collect();
    for (name, value) in more {
        all.insert(name.to_string(), (name.into(), value.into()));
    }
    let mut block = Vec::new();
    for (name, value) in all.values() {
        block.extend(name.encode_wide().chain([u16::from(b'=')]).chain(value.encode_wide()).chain([0]));
    }
    block.push(0);
    block
}

/// Started with "Run as administrator".
fn has_full_rights() -> bool {
    let mut token = HANDLE::default();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.is_err() {
        return false;
    }
    let Some(token) = OwnedHandle::new(token) else { return false };
    let (mut kind, mut size) = (TOKEN_ELEVATION_TYPE::default(), size_of::<TOKEN_ELEVATION_TYPE>() as u32);
    let place = &mut kind as *mut TOKEN_ELEVATION_TYPE as *mut c_void;
    let known = unsafe { GetTokenInformation(token.get(), TokenElevationType, Some(place), size, &mut size) }.is_ok();
    known && kind == TokenElevationTypeFull
}

/// `~`, `%NAME%` and paths from the script's own folder.
fn run_folder(script: &Script) -> Result<PathBuf> {
    let own = Path::new(&script.path).parent().unwrap_or(Path::new(""));
    let folder = match script.folder.as_deref() {
        None => own.to_path_buf(),
        Some(written) => {
            let mut folder = String::new();
            let mut parts = written.split('%');
            folder.push_str(parts.next().unwrap_or_default());
            while let Some(name) = parts.next() {
                match (std::env::var(name), parts.next()) {
                    (Ok(value), Some(rest)) => folder.push_str(&(value + rest)),
                    (_, rest) => folder.push_str(&format!("%{name}{}", rest.map(|r| format!("%{r}")).unwrap_or_default())),
                }
            }
            match folder.strip_prefix('~').filter(|rest| rest.is_empty() || rest.starts_with(['/', '\\'])) {
                Some(rest) => known_folder("USERPROFILE").join(rest.trim_start_matches(['/', '\\'])),
                None => own.join(folder),
            }
        }
    };
    if folder.is_absolute() && folder.is_dir() {
        Ok(folder)
    } else {
        Err(Error::new("The folder this script runs in is not there."))
    }
}

struct Attributes(Vec<usize>);

impl Attributes {
    fn new(count: u32) -> Option<Self> {
        let mut size = 0;
        unsafe {
            let _ = InitializeProcThreadAttributeList(None, count, None, &mut size);
            let mut list = Self(vec![0; size.div_ceil(size_of::<usize>())]);
            InitializeProcThreadAttributeList(Some(list.get()), count, None, &mut size).ok()?;
            Some(list)
        }
    }

    fn get(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.0.as_mut_ptr() as *mut c_void)
    }

    /// `handles` must live as long as this.
    fn set(&mut self, what: u32, handles: &[HANDLE]) -> Option<()> {
        let place = handles.as_ptr() as *const c_void;
        unsafe { UpdateProcThreadAttribute(self.get(), 0, what as usize, Some(place), size_of_val(handles), None, None) }.ok()
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.get()) };
    }
}

struct Started {
    process: OwnedHandle,
    job: OwnedHandle,
    output: OwnedHandle,
}

fn launch(start: &Start, folder: &Path) -> Result<Started> {
    let failed = || Error::new("Windows could not start this script.");
    let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
    unsafe { CreatePipe(&mut read, &mut write, None, 256 * 1024) }.map_err(|_| failed())?;
    let output = OwnedHandle::new(read).ok_or_else(failed)?;
    let write = OwnedHandle::new(write).ok_or_else(failed)?;
    let nothing = File::open("NUL").map_err(|_| failed())?;
    let job = unsafe { CreateJobObjectW(None, None) }.ok().and_then(OwnedHandle::new).ok_or_else(failed)?;

    let (given, jobs) = ([HANDLE(nothing.as_raw_handle()), write.get()], [job.get()]);
    for handle in given {
        unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }.map_err(|_| failed())?;
    }
    let mut attributes = Attributes::new(2).ok_or_else(failed)?;
    attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &given).ok_or_else(failed)?;
    attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs).ok_or_else(failed)?;
    let mut about = STARTUPINFOEXW { lpAttributeList: attributes.get(), ..Default::default() };
    about.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    about.StartupInfo.dwFlags = STARTF_USESTDHANDLES | STARTF_FORCEOFFFEEDBACK;
    about.StartupInfo.hStdInput = given[0];
    about.StartupInfo.hStdOutput = given[1];
    about.StartupInfo.hStdError = given[1];

    let program = to_wide(&start.program.to_string_lossy());
    let mut line = to_wide(&start.line);
    if line.len() > 32_000 {
        return Err(Error::new("This is too much text for a script."));
    }
    let (block, folder) = (surroundings(&start.more), to_wide(&folder.to_string_lossy()));
    let mut made = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(
            PCWSTR(program.as_ptr()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
            Some(block.as_ptr() as *const c_void),
            PCWSTR(folder.as_ptr()),
            &about.StartupInfo,
            &mut made,
        )
    }
    .map_err(|error| match rutova_win::error::error_win32(&error) {
        5 | 577 | 1260 | 4551 => Error::new("Windows blocked this script."),
        206 => Error::new("This is too much text for a script."),
        _ => failed(),
    })?;
    drop(OwnedHandle::new(made.hThread));
    let process = OwnedHandle::new(made.hProcess).ok_or_else(failed)?;
    Ok(Started { process, job, output })
}

// ---- Listening ----

pub enum Heard {
    Text(String),
    Done { ok: bool, last: String },
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Runs,
    Stopped,
    Over,
}

struct Shared {
    job: OwnedHandle,
    state: Mutex<State>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A script that was started.
pub struct Running(Arc<Shared>);

impl Running {
    /// `tell` runs on a thread of its own, about 10 times a second at most.
    pub fn start(script: &Script, values: &[String], tell: impl Fn(Heard) + Send + 'static) -> Result<Self> {
        let path = Path::new(&script.path);
        let kind = Kind::of(&script.path).ok_or_else(|| Error::new("Rutova cannot run this kind of file."))?;
        if !path.is_absolute() || script.path.contains('\0') || !path.is_file() {
            return Err(Error::new("This script is no longer there."));
        }
        let mut given = Vec::new();
        for (at, field) in script.fields.iter().enumerate() {
            let value = values.get(at).cloned().unwrap_or_default();
            if value.is_empty() && !field.optional {
                return Err(Error::new(format!("Fill in \"{}\" first.", field.hint)));
            }
            if let Some(why) = refused(kind, &value) {
                return Err(Error::new(why));
            }
            given.push(value);
        }
        let secrets: Vec<String> =
            script.fields.iter().zip(&given).filter(|(field, _)| field.secret).map(|(_, value)| value.clone()).collect();
        let folder = run_folder(script)?;
        let program = program(kind, &head(path).unwrap_or_default())?;
        if kind == Kind::PowerShell && folder.to_string_lossy().contains(['[', ']']) && !program.ends_with("pwsh.exe") {
            return Err(Error::new("Windows PowerShell cannot run in a folder with [ or ] in its name."));
        }
        if has_full_rights() {
            return Err(Error::new("Rutova runs as administrator now. Start it normally to run scripts."));
        }
        let utf8 = kind == Kind::Batch && std::fs::read(path).is_ok_and(|bytes| std::str::from_utf8(&bytes).is_ok());
        let Started { process, job, output } = launch(&plan(kind, program, &script.path, &given, utf8), &folder)?;

        let shared = Arc::new(Shared { job, state: Mutex::new(State::Runs) });
        let running = Self(shared.clone());
        let listener = Listener { kind, process, output, secrets, raw: Vec::new(), cut: false };
        let thread = std::thread::Builder::new().name("rutova-script".into()).spawn(move || listener.listen(shared, tell));
        if thread.is_err() {
            running.stop();
            return Err(Error::new("Windows could not start this script."));
        }
        Ok(running)
    }

    /// Ends the script and everything it started.
    pub fn stop(&self) {
        let mut state = self.0.state();
        if *state == State::Runs {
            *state = State::Stopped;
            let _ = unsafe { TerminateJobObject(self.0.job.get(), 1) };
        }
    }
}

struct Listener {
    kind: Kind,
    process: OwnedHandle,
    output: OwnedHandle,
    secrets: Vec<String>,
    raw: Vec<u8>,
    cut: bool,
}

const TELL_EVERY: Duration = Duration::from_millis(100);

impl Listener {
    fn listen(mut self, shared: Arc<Shared>, tell: impl Fn(Heard)) {
        let (mut told, mut news, mut wait) = (None::<Instant>, false, 2);
        loop {
            let ended = unsafe { WaitForSingleObject(self.process.get(), wait) } == WAIT_OBJECT_0;
            let until = Instant::now() + if ended { Duration::from_secs(1) } else { TELL_EVERY };
            let mut got = false;
            while self.take() {
                got = true;
                if Instant::now() >= until {
                    break;
                }
            }
            news |= got;
            if news && !ended && told.is_none_or(|at| at.elapsed() >= TELL_EVERY) {
                tell(Heard::Text(self.text(false)));
                (told, news) = (Some(Instant::now()), false);
            }
            if ended {
                break;
            }
            wait = if got { 2 } else { (wait * 2).min(60) };
        }
        let stopped = {
            let mut state = shared.state();
            std::mem::replace(&mut *state, State::Over) == State::Stopped
        };
        drop(shared);
        let mut code = 1;
        let _ = unsafe { GetExitCodeProcess(self.process.get(), &mut code) };
        let text = self.text(true);
        let ok = code == 0 && !stopped;
        let last = if stopped {
            "Stopped.".to_string()
        } else if ok {
            last_line(&text).to_string()
        } else {
            match error_line(self.kind, &text) {
                "" => format!("The script ended with error {}.", code as i32),
                line => hidden(line, &self.secrets).into_owned(),
            }
        };
        if news {
            tell(Heard::Text(text));
        }
        tell(Heard::Done { ok, last });
        drop(tell);
        self.raw = Vec::new();
        self.secrets.clear();
        let mut some = [0u8; 4096];
        let mut count = 0;
        while unsafe { ReadFile(self.output.get(), Some(&mut some), Some(&mut count), None) }.is_ok() {}
    }

    /// Reads what is there now, without waiting.
    fn take(&mut self) -> bool {
        let mut there = 0;
        let looked = unsafe { PeekNamedPipe(self.output.get(), None, 0, None, Some(&mut there), None) };
        if looked.is_err() || there == 0 {
            return false;
        }
        let from = self.raw.len();
        self.raw.resize(from + (there as usize).min(256 * 1024), 0);
        let mut count = 0;
        let done = unsafe { ReadFile(self.output.get(), Some(&mut self.raw[from..]), Some(&mut count), None) }.is_ok();
        self.raw.truncate(from + if done { count as usize } else { 0 });
        if self.raw.len() > 2 * MOST_OUTPUT {
            self.raw.drain(..self.raw.len() - MOST_OUTPUT);
            self.cut = true;
        }
        done
    }

    fn text(&self, whole: bool) -> String {
        let mut raw = &self.raw[self.raw.len().saturating_sub(MOST_OUTPUT)..];
        if self.cut || raw.len() < self.raw.len() {
            let line = raw.iter().position(|b| *b == b'\n').map(|at| at + 1).filter(|at| *at < raw.len());
            raw = &raw[line.unwrap_or_else(|| raw.iter().take_while(|b| **b & 0xC0 == 0x80).count())..];
        }
        let text = clean(&decoded(raw, whole));
        ending(&text, MOST_OUTPUT).to_string()
    }
}

/// UTF-8 line by line, and the old code page of consoles for the lines that are not.
fn decoded(raw: &[u8], whole: bool) -> String {
    let mut text = String::with_capacity(raw.len());
    for line in raw.split_inclusive(|b| *b == b'\n') {
        match std::str::from_utf8(line) {
            Ok(line) => text.push_str(line),
            Err(error) if !whole && error.error_len().is_none() => {
                text.push_str(&String::from_utf8_lossy(&line[..error.valid_up_to()]));
            }
            Err(_) => text.push_str(&from_console(line)),
        }
    }
    text
}

fn from_console(line: &[u8]) -> String {
    let mut wide = vec![0u16; line.len()];
    let length = unsafe { MultiByteToWideChar(GetOEMCP(), MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), line, Some(&mut wide)) };
    if length <= 0 {
        return String::from_utf8_lossy(line).into_owned();
    }
    String::from_utf16_lossy(&wide[..length as usize])
}

// ---- Making one ----

/// A title as the name of a file.
fn file_name(title: &str) -> String {
    let name: String = title.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).collect();
    let name = name.replace('.', " ").split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = name.chars().take(60).collect::<String>().trim().to_string();
    let small = name.to_ascii_lowercase();
    let numbered = |start: &str| small.strip_prefix(start).is_some_and(|rest| rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit());
    if name.is_empty() {
        "script".into()
    } else if ["con", "prn", "aux", "nul"].contains(&small.as_str()) || numbered("com") || numbered("lpt") {
        format!("{name} script")
    } else {
        name
    }
}

/// Writes a starting script and gives its path.
pub fn create(folder: &str, title: &str, kind: &str) -> Result<String> {
    let kind = kind.trim_start_matches('.').to_ascii_lowercase();
    let which = Kind::of(&kind).filter(|_| kind.bytes().all(|b| b.is_ascii_alphanumeric()));
    let which = which.ok_or_else(|| Error::new("Rutova cannot make this kind of script."))?;
    let folder = Path::new(folder);
    if !folder.is_absolute() || !folder.is_dir() {
        return Err(Error::new("The scripts folder is not there."));
    }
    let (name, text) = (file_name(title), template(title, &kind));
    let mark = if which == Kind::PowerShell { "\u{feff}" } else { "" };
    for number in 1..1_000 {
        let name = if number == 1 { format!("{name}.{kind}") } else { format!("{name} {number}.{kind}") };
        let path = folder.join(name);
        match File::create_new(&path) {
            Ok(mut file) => {
                if file.write_all(mark.as_bytes()).and_then(|()| file.write_all(text.as_bytes())).is_err() {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    break;
                }
                return Ok(path.to_string_lossy().into_owned());
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(_) => break,
        }
    }
    Err(Error::new("The script could not be written."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rutova_core::search::scripts::{Field, Mode};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc::{channel, Receiver};

    /// An own folder with a hard name, gone at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            static NUMBER: AtomicU32 = AtomicU32::new(0);
            let number = NUMBER.fetch_add(1, Ordering::SeqCst);
            let name = format!("rutova scripts & (1) %TEMP% 'x' ^ $b é {} {number}", std::process::id());
            let path = std::env::temp_dir().join(name);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn write(&self, name: &str, text: impl AsRef<[u8]>) -> String {
            let path = self.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path.to_string_lossy().into_owned()
        }

        fn script(&self, name: &str, text: impl AsRef<[u8]>, fields: usize) -> Script {
            let field = Field { hint: "Field".into(), optional: true, secret: true, choices: vec![] };
            Script {
                path: self.write(name, text),
                title: name.into(),
                words: String::new(),
                package: String::new(),
                mode: Mode::Full,
                asks: false,
                fields: vec![field; fields],
                folder: None,
            }
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn begin(script: &Script, values: &[&str]) -> (Running, Receiver<Heard>) {
        let (send, heard) = channel();
        let values: Vec<String> = values.iter().map(|value| value.to_string()).collect();
        let tell = move |heard| {
            let _ = send.send(heard);
        };
        (Running::start(script, &values, tell).unwrap(), heard)
    }

    fn wait(heard: &Receiver<Heard>) -> (String, bool, String, usize) {
        let (mut all, mut times) = (String::new(), 0);
        loop {
            match heard.recv_timeout(Duration::from_secs(40)).expect("the script did not end") {
                Heard::Text(text) => (all, times) = (text, times + 1),
                Heard::Done { ok, last } => return (all, ok, last, times),
            }
        }
    }

    fn run(script: &Script, values: &[&str]) -> (String, bool, String) {
        let (running, heard) = begin(script, values);
        let (text, ok, last, _) = wait(&heard);
        running.stop();
        (text, ok, last)
    }

    fn error(script: &Script, values: &[&str]) -> String {
        let values: Vec<String> = values.iter().map(|value| value.to_string()).collect();
        Running::start(script, &values, |_| {}).err().expect("it started").message().to_string()
    }

    fn installed(kind: Kind) -> bool {
        let there = program(kind, "").is_ok();
        if !there {
            println!("not on this PC: {kind:?}");
        }
        there
    }

    const NASTY: [&str; 16] = [
        "",
        "a b",
        "\"; echo HACKED; \"",
        "'; echo HACKED; '",
        "$(echo HACKED)",
        "`echo HACKED`",
        "& echo HACKED",
        "| echo HACKED > x",
        "%PATH% !PATH! $env:PATH $HOME",
        "C:\\folder\\",
        "a\\\"b\\\\\"",
        "* ? [a-z] ~ {1,2}",
        "@file #x ;x",
        "ünï 🎉 مرحبا",
        "\\\\server\\x \\n \\\\",
        "\"\"\"",
    ];

    /// Every text as its letters in hex, so nothing on the way back can change it.
    fn hex(text: &str) -> String {
        text.bytes().map(|b| format!("{b:02x}")).collect()
    }

    fn arrive_unchanged(kind: Kind, name: &str, text: &str) {
        if !installed(kind) {
            return;
        }
        let folder = Folder::new();
        let script = folder.script(name, text, 3);
        for values in NASTY.chunks(3) {
            let mut values = values.to_vec();
            values.resize(3, "z");
            let (out, ok, _) = run(&script, &values);
            let expected: Vec<String> = values.iter().map(|value| format!("<{}>", hex(value))).collect();
            assert_eq!((out.split_whitespace().collect::<Vec<_>>(), ok), (expected.iter().map(String::as_str).collect(), true));
        }
    }

    #[test]
    fn python_gets_values_as_they_are() {
        arrive_unchanged(Kind::Python, "a.py", "import sys\nfor a in sys.argv[1:]: print('<' + a.encode().hex() + '>')\n");
    }

    #[test]
    fn node_gets_values_as_they_are() {
        let text = "for (const a of process.argv.slice(2)) console.log('<' + Buffer.from(a).toString('hex') + '>');\n";
        arrive_unchanged(Kind::Node, "a.js", text);
    }

    #[test]
    fn bash_gets_values_as_they_are() {
        let text = "for a in \"$@\"; do echo \"<$(printf %s \"$a\" | od -An -v -tx1 | tr -d ' \\n')>\"; done\nenv | grep RUTOVA_\ntrue\n";
        arrive_unchanged(Kind::Bash, "a.sh", text);
    }

    #[test]
    fn powershell_gets_values_as_they_are() {
        let line = "'<' + (([Text.Encoding]::UTF8.GetBytes($a) | % { $_.ToString('x2') }) -join '') + '>'";
        arrive_unchanged(Kind::PowerShell, "a.ps1", &format!("foreach ($a in $args) {{ {line} }}\n"));
        arrive_unchanged(Kind::PowerShell, "b.ps1", &format!("param($x, $y, $z)\nforeach ($a in $x, $y, $z) {{ {line} }}\n"));
    }

    #[test]
    fn batch_files_get_safe_values_only() {
        let folder = Folder::new();
        let script = folder.script("a.bat", "@echo off\r\necho [%~1]\r\necho [%~2]\r\nif \"%~3\"==\"\" echo empty\r\ncd\r\necho \"%~f0\"\r\n", 3);
        let (out, ok, last) = run(&script, &["it's a, b;c=d ~*? \\", "ünï 🎉", ""]);
        let own = folder.0.to_string_lossy();
        assert_eq!(out, format!("[it's a, b;c=d ~*? \\]\n[ünï 🎉]\nempty\n{own}\n\"{}\"\n", script.path));
        assert!(ok && last == format!("\"{}\"", script.path));
        for value in NASTY.iter().filter(|value| value.contains(['"', '%', '&', '|', '(', '>'])) {
            let message = error(&script, &["ok", value]);
            assert!(message.starts_with("Batch files cannot take") && !message.contains("HACKED"), "{message}");
        }
    }

    #[test]
    fn old_code_pages_are_read() {
        let folder = Folder::new();
        let (out, ok, _) = run(&folder.script("a.cmd", b"@echo off\r\necho a\x82b\r\n", 0), &[]);
        assert!(ok && out.starts_with('a') && out.ends_with("b\n") && out.chars().count() == 4, "{out:?}");
        assert_eq!(decoded("é🎉".as_bytes(), true), "é🎉");
        let cut = &"aé".as_bytes()[..2];
        assert_eq!(decoded(cut, false), "a");
        assert_eq!(decoded(b"a\n\x82\nz", false).lines().count(), 3);
    }

    #[test]
    fn failures_say_why_without_secrets() {
        let folder = Folder::new();
        let script = folder.script("a.cmd", "@exit /b 7\r\n", 0);
        assert_eq!(run(&script, &[]), (String::new(), false, "The script ended with error 7.".into()));
        let script = folder.script("b.ps1", "Write-Output 'hi'\nthrow \"no way, $($args[0])\"\n", 1);
        let (out, ok, last) = run(&script, &["my secret"]);
        assert!(out.starts_with("hi\n") && !ok, "{out}");
        assert_eq!(last, "no way, •••");
        let started = Instant::now();
        let (out, _, _) = run(&folder.script("c.ps1", "$x = Read-Host 'name'\n", 0), &[]);
        assert!(!out.is_empty() && started.elapsed() < Duration::from_secs(30));
        if installed(Kind::Python) {
            let (_, ok, last) = run(&folder.script("d.py", "input()\n", 0), &[]);
            assert!(!ok && last.starts_with("EOFError"), "{last}");
        }
    }

    #[test]
    fn colours_go_and_the_text_grows() {
        if !installed(Kind::Python) {
            return;
        }
        let folder = Folder::new();
        let text = "import time\nfor i in range(30):\n    print(f'\\x1b[3{i % 8}mline {i}\\x1b[0m é')\n    time.sleep(0.03)\n";
        let (_running, heard) = begin(&folder.script("a.py", text, 0), &[]);
        let started = Instant::now();
        let (out, ok, last, times) = wait(&heard);
        assert!(ok && out.lines().count() == 30 && !out.contains('\u{1b}'), "{out}");
        assert_eq!(last, "line 29 é");
        let most = started.elapsed().as_millis() as usize / 100 + 2;
        assert!((3..=most).contains(&times), "{times} of {most}");
    }

    #[test]
    fn only_the_end_of_much_text_is_kept() {
        if !installed(Kind::Python) {
            return;
        }
        let folder = Folder::new();
        let text = "import sys\nfor i in range(400000): sys.stdout.write(f'{i:07} é\\n')\nprint('end')\n";
        let (out, ok, last) = run(&folder.script("a.py", text, 0), &[]);
        assert!(ok && last == "end" && out.len() <= MOST_OUTPUT && out.len() > MOST_OUTPUT - 100_000, "{}", out.len());
        assert!(out.lines().next().unwrap().ends_with(" é") && out.lines().next().unwrap().chars().count() == 9);
        let (out, _, _) = run(&folder.script("b.py", "print('é' * 1500000, end='')", 0), &[]);
        assert!(out.len() <= MOST_OUTPUT && out.chars().all(|c| c == 'é'));
    }

    #[test]
    fn stopping_ends_all_it_started() {
        let folder = Folder::new();
        let file = folder.0.join("ticks");
        let text = "Start-Process -NoNewWindow powershell -ArgumentList '-NoProfile','-Command',\"foreach (`$i in 1..600) { Add-Content ticks x; Start-Sleep -Milliseconds 50 }\"\n\
            Write-Output started\nStart-Sleep 60\n";
        let (running, heard) = begin(&folder.script("a.ps1", text, 0), &[]);
        let until = Instant::now() + Duration::from_secs(30);
        while !file.exists() {
            assert!(Instant::now() < until, "nothing was written");
            std::thread::sleep(Duration::from_millis(50));
        }
        running.stop();
        let (_, ok, last, _) = wait(&heard);
        assert_eq!((ok, last.as_str()), (false, "Stopped."));
        std::thread::sleep(Duration::from_millis(200));
        let size = std::fs::metadata(&file).unwrap().len();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(std::fs::metadata(&file).unwrap().len(), size);
        running.stop();
    }

    #[test]
    fn dropping_lets_it_run_on_and_the_end_comes_early_enough() {
        let folder = Folder::new();
        let text = "Start-Sleep -Milliseconds 700\nSet-Content done yes\n";
        let (running, heard) = begin(&folder.script("a.ps1", text, 0), &[]);
        drop(running);
        assert!(wait(&heard).1 && folder.0.join("done").exists());
        let text = "Start-Process -NoNewWindow powershell -ArgumentList '-NoProfile','-Command',\"Start-Sleep 4; 'x' * 9; Set-Content late yes\"\n";
        let started = Instant::now();
        let (running, heard) = begin(&folder.script("b.ps1", text, 0), &[]);
        assert!(wait(&heard).1 && !folder.0.join("late").exists(), "{:?}", started.elapsed());
        running.stop();
        let until = Instant::now() + Duration::from_secs(20);
        while !folder.0.join("late").exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(folder.0.join("late").exists());
        std::thread::sleep(Duration::from_millis(300));
    }

    #[test]
    fn it_runs_in_the_wanted_folder() {
        let folder = Folder::new();
        std::fs::create_dir(folder.0.join("sub")).unwrap();
        let mut script = folder.script("a.bat", "@cd\r\n", 0);
        for (written, wanted) in [
            (None, folder.0.clone()),
            (Some("sub"), folder.0.join("sub")),
            (Some("./sub/.."), folder.0.clone()),
            (Some("~"), known_folder("USERPROFILE")),
            (Some("%SystemRoot%\\System32"), windows_folder().join("System32")),
        ] {
            script.folder = written.map(String::from);
            let (out, _, _) = run(&script, &[]);
            assert_eq!(out.trim().to_lowercase(), wanted.to_string_lossy().to_lowercase(), "{written:?}");
        }
        std::fs::create_dir(folder.0.join("[1]")).unwrap();
        script.folder = Some("[1]".into());
        assert!(run(&script, &[]).0.ends_with("\\[1]\n"));
        let mut shell = folder.script("b.ps1", "'x'\n", 0);
        shell.folder = Some("[1]".into());
        assert!(error(&shell, &[]).starts_with("Windows PowerShell cannot run in a folder"));
        for missing in ["nothing", "%NOT_THERE_1%", "~x", "a\0b"] {
            script.folder = Some(missing.into());
            assert_eq!(error(&script, &[]), "The folder this script runs in is not there.", "{missing}");
        }
    }

    #[test]
    fn what_cannot_start_says_so() {
        let folder = Folder::new();
        let mut script = folder.script("a.bat", "", 1);
        script.fields[0].optional = false;
        assert_eq!(error(&script, &[]), "Fill in \"Field\" first.");
        script.fields.clear();
        script.path.push_str(".gone.bat");
        assert_eq!(error(&script, &[]), "This script is no longer there.");
        script.path = "a.txt".into();
        assert_eq!(error(&script, &[]), "Rutova cannot run this kind of file.");
        let long = "x".repeat(40_000);
        assert_eq!(error(&folder.script("b.ps1", "", 1), &[&long]), "This is too much text for a script.");
    }

    #[test]
    fn the_list_holds_scripts_only() {
        let folder = Folder::new();
        let good = |title: &str| format!("# @rutova.title {title}\n");
        folder.write("b.py", good("Beta"));
        folder.write("deep/er/a.ps1", format!("\u{feff}{}", good("alpha")));
        let wide: Vec<u8> = [0xFF, 0xFE].into_iter().chain(good("Wide").encode_utf16().flat_map(u16::to_le_bytes)).collect();
        folder.write("w.ps1", wide);
        folder.write("late.py", " ".repeat(9_000) + "\n" + &good("Too late"));
        folder.write("x.template.py", good("No"));
        folder.write("notes.txt", good("No"));
        folder.write("py", good("No"));
        folder.write(".git/hook.py", good("No"));
        folder.write("node_modules/m/a.js", "// @rutova.title No\n");
        folder.write("bytes.py", [b'#', 0xFF, 0, 0xC3]);
        let link = folder.0.join("round");
        let made = std::process::Command::new("cmd").arg("/c").arg("mklink").arg("/J").arg(&link).arg(&folder.0).output();
        println!("link: {}", made.is_ok_and(|made| made.status.success()));
        let titles: Vec<String> = list(&folder.0.to_string_lossy()).into_iter().map(|script| script.title).collect();
        assert_eq!(titles, ["alpha", "Beta", "Wide"]);
        let _ = std::fs::remove_dir(&link);
        assert!(list("C:\\nothing here").is_empty() && list("").is_empty());
        for number in 0..510 {
            folder.write(&format!("many/{number}.sh"), good("x"));
        }
        assert_eq!(list(&folder.0.to_string_lossy()).len(), MOST_SCRIPTS);
    }

    #[test]
    fn new_scripts_work_at_once() {
        let folder = Folder::new();
        let own = folder.0.to_string_lossy().into_owned();
        for (ending, kind) in
            [("ps1", Kind::PowerShell), ("bat", Kind::Batch), ("py", Kind::Python), ("js", Kind::Node), ("sh", Kind::Bash)]
        {
            let path = create(&own, "My: é? \"%TEMP%\"", ending).unwrap();
            let script = list(&own).into_iter().find(|script| script.path == path).unwrap();
            assert_eq!(script.title, "My: é? \"%TEMP%\"");
            if installed(kind) {
                let (out, ok, last) = run(&script, &[]);
                assert_eq!((out.as_str(), ok, last.as_str()), ("Hello from Rutova\n", true, "Hello from Rutova"), "{ending}");
            }
        }
        assert!(create(&own, "Twice", ".PY").unwrap().ends_with("\\Twice.py"));
        assert!(create(&own, "Twice", "py").unwrap().ends_with("\\Twice 2.py"));
        assert!(create(&own, "a.template", "py").unwrap().ends_with("\\a template.py"));
        for (folder, kind) in [(own.as_str(), "exe"), (&own, "x/../a.py"), (&own, ""), ("C:\\nothing here", "py"), ("", "py")] {
            assert!(create(folder, "x", kind).is_err(), "{kind}");
        }
    }

    #[test]
    fn titles_become_file_names() {
        for (title, name) in [("a/b:c", "a b c"), ("..", "script"), ("CON", "CON script"), ("com1", "com1 script"), ("  x.  ", "x")] {
            assert_eq!(file_name(title), name);
        }
        assert!(file_name(&"é".repeat(400)).chars().count() <= 60);
    }

    #[test]
    fn the_right_powershell_is_picked() {
        for new in ["#!/usr/bin/env pwsh\n", "\u{feff}#Requires -Version 7.2\n", "# x\n#requires -PSEdition Core\n"] {
            assert!(wants_new_powershell(new), "{new}");
        }
        for old in ["", "#Requires -Version 5.1", "Write-Output pwsh\n", "#Requires -RunAsAdministrator"] {
            assert!(!wants_new_powershell(old), "{old}");
        }
        assert!(is_empty_stand_in(Path::new("C:\\nothing\\Microsoft\\WindowsApps\\python.exe")));
        assert!(!is_empty_stand_in(Path::new("C:\\Python\\python.exe")));
    }
}
