//! Finds files by name, and opens, copies and recycles them.

use crate::apps::{self, Com};
use crate::clipboard::{self, Copied};
use crate::run;
use rutova_core::search::files::{join, never, pick, typed_path, FileIndex, FileKind, Found, Ignore, Spot, Typed, NO_PARENT};
use rutova_core::{Error, Result};
use rutova_win::imaging::Still;
use rutova_win::strings::to_wide;
use rutova_win::{Event, OwnedHandle};
use std::collections::{HashMap, VecDeque};
use std::io::{self, BufWriter, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{implement, Interface, Ref, HRESULT, PCWSTR};
use windows::Win32::Foundation::{ERROR_NO_MORE_FILES, E_ABORT, FILETIME, HANDLE, SIZE, WAIT_OBJECT_0};
use windows::Win32::Globalization::{MultiByteToWideChar, CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
    GetDriveTypeW, GetFileAttributesExW, GetFileExInfoStandard, GetLogicalDrives, GetVolumeNameForVolumeMountPointW,
    ReadDirectoryChangesW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_OFFLINE,
    FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_ATTRIBUTE_SYSTEM, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED,
    FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FIND_FIRST_EX_LARGE_FETCH, OPEN_EXISTING, WIN32_FILE_ATTRIBUTE_DATA,
    WIN32_FIND_DATAW,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Memory::{GetProcessHeap, HeapCompact, HeapOptimizeResources, HeapSetInformation, HEAP_FLAGS};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, WaitForMultipleObjects, INFINITE, THREAD_MODE_BACKGROUND_BEGIN,
    THREAD_MODE_BACKGROUND_END, THREAD_PRIORITY_BELOW_NORMAL,
};
use windows::Win32::System::IO::{CancelIoEx, CancelSynchronousIo, DeviceIoControl, GetOverlappedResult, OVERLAPPED};
use windows::Win32::UI::Shell::{
    FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
    FOLDERID_Screenshots, IShellItemImageFactory, SHGetKnownFolderPath, SHOpenWithDialog, ShellExecuteExW, KF_FLAG_DEFAULT,
    FOFX_ADDUNDORECORD, FOFX_EARLYFAILURE,
    FOFX_RECYCLEONDELETE, FOFX_SHOWELEVATIONPROMPT, FOF_ALLOWUNDO, FOF_NO_UI, OAIF_ALLOW_REGISTRATION, OAIF_EXEC,
    OPENASINFO, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SIIGBF_THUMBNAILONLY,
    TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY, SW_SHOWNORMAL};

/// The folders whose names are kept, and what the owner left out of them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scope {
    pub roots: Vec<PathBuf>,
    pub left_out: Vec<String>,
}

pub struct Question {
    pub serial: u64,
    pub text: String,
    pub kind: FileKind,
}

pub enum Answer {
    Files { serial: u64, list: Vec<Found>, complete: bool },
    Preview { path: String, facts: Facts, look: Look },
}

pub enum Look {
    None,
    Text(String),
    Picture(Still),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Facts {
    pub size: Option<u64>,
    pub made: i64,
    pub changed: i64,
}

#[derive(Clone, Copy)]
struct Times {
    first: Duration,
    rest: Duration,
    again: Duration,
}

const TIMES: Times = Times { first: Duration::from_secs(60), rest: Duration::from_secs(90), again: Duration::from_secs(120) };
const MOST_CHANGED: usize = 1_500;
const OLD_LIST: i64 = 86_400;
const ANSWER_AGAIN: Duration = Duration::from_millis(300);

// ---- Shared between the threads ----

#[derive(Default)]
struct Inbox {
    question: Option<Question>,
    rest: bool,
    scope: Option<Scope>,
    parts: VecDeque<(u64, FileIndex)>,
    listed: Option<(u64, bool)>,
    changed: bool,
}

impl Inbox {
    fn is_empty(&self) -> bool {
        self.question.is_none()
            && !self.rest
            && self.scope.is_none()
            && self.parts.is_empty()
            && self.listed.is_none()
            && !self.changed
    }
}

/// Folders that changed since the list was read.
#[derive(Default)]
struct Changes {
    folders: HashMap<String, bool>,
    lost: bool,
    ignore: Option<Ignore>,
}

impl Changes {
    fn add(&mut self, folder: String, deep: bool) {
        if self.lost {
            return;
        }
        *self.folders.entry(folder).or_default() |= deep;
        if self.folders.len() > MOST_CHANGED {
            self.lose();
        }
    }

    fn lose(&mut self) {
        self.lost = true;
        self.folders = HashMap::new();
    }
}

/// The newest job of a kind, and how many threads work on that kind.
struct Desk<T> {
    next: Option<T>,
    busy: usize,
}

impl<T> Default for Desk<T> {
    fn default() -> Self {
        Self { next: None, busy: 0 }
    }
}

struct LookJob {
    path: String,
    size: u32,
    mine: u64,
}

struct ListJob {
    typed: Typed,
    question: Question,
    mine: u64,
}

struct Shared {
    look_desk: Mutex<Desk<LookJob>>,
    list_desk: Mutex<Desk<ListJob>>,
    inbox: Mutex<Inbox>,
    wake: Condvar,
    stop: AtomicBool,
    asked: AtomicU64,
    looks: AtomicU64,
    active: AtomicBool,
    unwatched: AtomicBool,
    changes: Mutex<Changes>,
    answer: Mutex<Box<dyn Fn(Answer) + Send>>,
    turn: Mutex<usize>,
    turn_free: Condvar,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

/// A thread that failed must not take the others with it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|broken| broken.into_inner())
}

impl Shared {
    fn stopped(&self) -> bool {
        self.stop.load(SeqCst)
    }

    fn tell(&self, change: impl FnOnce(&mut Inbox)) {
        change(&mut lock(&self.inbox));
        self.wake.notify_all();
    }

    /// Hands an answer over when it is still wanted.
    fn say(&self, answer: Answer, wanted: impl Fn() -> bool) {
        let say = lock(&self.answer);
        if !self.stopped() && wanted() {
            say(answer);
        }
    }

    /// Work that may hang gets another thread each time, up to a limit.
    fn hand<T: Send + 'static>(self: &Arc<Self>, desk: fn(&Shared) -> &Mutex<Desk<T>>, job: T, work: fn(&Shared, T)) {
        const MOST: usize = 8;
        {
            let mut desk = lock(desk(self));
            desk.next = Some(job);
            if desk.busy >= MOST {
                return;
            }
            desk.busy += 1;
        }
        let started = self.spawn(move |shared| loop {
            let job = {
                let mut desk = lock(desk(shared));
                let job = desk.next.take();
                if job.is_none() {
                    desk.busy -= 1;
                }
                job
            };
            match job {
                Some(job) => work(shared, job),
                None => return,
            }
        });
        if !started {
            lock(desk(self)).busy -= 1;
        }
    }

    fn spawn(self: &Arc<Self>, job: impl FnOnce(&Arc<Shared>) + Send + 'static) -> bool {
        let mut threads = lock(&self.threads);
        threads.retain(|thread| !thread.is_finished());
        if self.stopped() {
            return false;
        }
        let shared = self.clone();
        let thread = std::thread::Builder::new().name("files".into()).spawn(move || job(&shared));
        thread.map(|thread| threads.push(thread)).is_ok()
    }
}

// ---- The finder ----

pub struct Finder {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl Finder {
    /// `folder` is where the list is kept.
    pub fn start(folder: PathBuf, scope: Scope, answer: impl Fn(Answer) + Send + 'static) -> Self {
        Self::start_with(folder, scope, TIMES, answer)
    }

    fn start_with(folder: PathBuf, scope: Scope, times: Times, answer: impl Fn(Answer) + Send + 'static) -> Self {
        let shared = Arc::new(Shared {
            look_desk: Mutex::default(),
            list_desk: Mutex::default(),
            inbox: Mutex::default(),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
            asked: AtomicU64::new(0),
            looks: AtomicU64::new(0),
            active: AtomicBool::new(false),
            unwatched: AtomicBool::new(false),
            changes: Mutex::default(),
            answer: Mutex::new(Box::new(answer)),
            turn: Mutex::new(0),
            turn_free: Condvar::new(),
            threads: Mutex::default(),
        });
        let worker = Worker::new(shared.clone(), folder, scope, times);
        let worker = std::thread::Builder::new().name("finder".into()).spawn(move || worker.run()).ok();
        Self { shared, worker }
    }

    /// The newest question wins.
    pub fn ask(&self, question: Question) {
        self.shared.asked.fetch_add(1, SeqCst);
        self.shared.tell(|inbox| {
            inbox.rest = false;
            inbox.question = Some(question);
        });
    }

    /// Facts and a picture or the first lines of a file, at most `size` pixels wide and high.
    pub fn look(&self, path: String, size: u32) {
        let mine = self.shared.looks.fetch_add(1, SeqCst) + 1;
        self.shared.turn_free.notify_all();
        self.shared.hand(|shared| &shared.look_desk, LookJob { path, size, mine }, look_thread);
    }

    /// The page was left:
    pub fn rest(&self) {
        self.shared.asked.fetch_add(1, SeqCst);
        self.shared.looks.fetch_add(1, SeqCst);
        self.shared.tell(|inbox| {
            inbox.question = None;
            inbox.rest = true;
        });
    }

    pub fn change(&self, scope: Scope) {
        self.shared.asked.fetch_add(1, SeqCst);
        self.shared.tell(|inbox| inbox.scope = Some(scope));
    }
}

fn cancel(thread: &JoinHandle<()>) {
    let _ = unsafe { CancelSynchronousIo(HANDLE(thread.as_raw_handle())) };
}

impl Drop for Finder {
    fn drop(&mut self) {
        self.shared.stop.store(true, SeqCst);
        drop(lock(&self.shared.inbox));
        self.shared.wake.notify_all();
        self.shared.turn_free.notify_all();
        if let Some(worker) = self.worker.take() {
            while !worker.is_finished() {
                cancel(&worker);
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let threads = std::mem::take(&mut *lock(&self.shared.threads));
        let until = Instant::now() + Duration::from_millis(150);
        while Instant::now() < until && threads.iter().any(|thread| !thread.is_finished()) {
            threads.iter().filter(|thread| !thread.is_finished()).for_each(cancel);
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

// ---- Reading folders ----

/// A path as Windows takes it at any length and with any name.
fn long(path: &str) -> String {
    if path.starts_with("\\\\?\\") {
        path.to_string()
    } else if let Some(share) = path.strip_prefix("\\\\") {
        format!("\\\\?\\UNC\\{share}")
    } else {
        format!("\\\\?\\{path}")
    }
}

fn unix(time: FILETIME) -> i64 {
    let ticks = u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    (ticks / 10_000_000) as i64 - 11_644_473_600
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64)
}

fn has(attributes: u32, what: FILE_FLAGS_AND_ATTRIBUTES) -> bool {
    attributes & what.0 != 0
}

fn is_hidden(attributes: u32) -> bool {
    has(attributes, FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM)
}

/// Opening it would fetch it from the internet.
fn in_cloud(attributes: u32) -> bool {
    has(attributes, FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
}

struct Entry {
    name: String,
    folder: bool,
    hidden: bool,
    closed: bool,
    cloud: bool,
    size: u64,
    changed: i64,
}

impl Entry {
    fn new(data: &WIN32_FIND_DATAW) -> Option<Self> {
        const NAME_SURROGATE: u32 = 0x2000_0000;
        let name = rutova_win::strings::wide_slice(&data.cFileName);
        if name == [u16::from(b'.')] || name == [u16::from(b'.'); 2] || name.is_empty() {
            return None;
        }
        let attributes = data.dwFileAttributes;
        let link = has(attributes, FILE_ATTRIBUTE_REPARSE_POINT) && data.dwReserved0 & NAME_SURROGATE != 0;
        let (name, broken) = match String::from_utf16(name) {
            Ok(name) => (name, false),
            Err(_) => (String::from_utf16_lossy(name), true),
        };
        Some(Self {
            name,
            folder: has(attributes, FILE_ATTRIBUTE_DIRECTORY),
            hidden: is_hidden(attributes),
            closed: link || broken || in_cloud(attributes),
            cloud: in_cloud(attributes),
            size: u64::from(data.nFileSizeHigh) << 32 | u64::from(data.nFileSizeLow),
            changed: unix(data.ftLastWriteTime),
        })
    }
}

#[derive(Debug, PartialEq)]
enum Unread {
    Stopped,
    Gone,
    Closed,
}

fn read_folder(path: &str, stop: &dyn Fn() -> bool) -> std::result::Result<Vec<Entry>, Unread> {
    struct Search(HANDLE);
    impl Drop for Search {
        fn drop(&mut self) {
            let _ = unsafe { FindClose(self.0) };
        }
    }
    if path.contains('\0') {
        return Err(Unread::Gone);
    }
    let wide = to_wide(&join(&long(path), "*"));
    let mut data = WIN32_FIND_DATAW::default();
    let first = unsafe {
        FindFirstFileExW(
            PCWSTR(wide.as_ptr()),
            FindExInfoBasic,
            &mut data as *mut WIN32_FIND_DATAW as *mut _,
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    let search = match first.map_err(|error| rutova_win::error::error_win32(&error)) {
        Ok(handle) => Search(handle),
        Err(2) if path.ends_with('\\') => return Ok(Vec::new()),
        Err(2 | 3 | 267) => return Err(Unread::Gone),
        Err(_) => return Err(Unread::Closed),
    };
    let mut list = Vec::new();
    loop {
        list.extend(Entry::new(&data));
        if stop() {
            return Err(Unread::Stopped);
        }
        if let Err(error) = unsafe { FindNextFileW(search.0, &mut data) } {
            return if error.code() == ERROR_NO_MORE_FILES.to_hresult() { Ok(list) } else { Err(Unread::Closed) };
        }
    }
}

fn attributes(path: &str) -> Option<WIN32_FILE_ATTRIBUTE_DATA> {
    if path.contains('\0') {
        return None;
    }
    let wide = to_wide(&long(path));
    let mut data = WIN32_FILE_ATTRIBUTE_DATA::default();
    let to = &mut data as *mut WIN32_FILE_ATTRIBUTE_DATA as *mut _;
    unsafe { GetFileAttributesExW(PCWSTR(wide.as_ptr()), GetFileExInfoStandard, to) }.ok()?;
    Some(data)
}

/// The start of a file, unless it is only in the cloud.
fn first_bytes(path: &str, most: u64) -> Option<Vec<u8>> {
    let about = attributes(path)?.dwFileAttributes;
    if has(about, FILE_ATTRIBUTE_DIRECTORY) || in_cloud(about) {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(long(path)).ok()?.take(most).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

const TAG: &str = "CACHEDIR.TAG";

/// Programs such as cargo mark folders that can be made again.
fn is_cache(folder: &str) -> bool {
    const SIGN: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";
    first_bytes(&join(folder, TAG), SIGN.len() as u64).is_some_and(|bytes| bytes == SIGN)
}

fn with_gitignore(ignore: Ignore, folder: &str) -> Ignore {
    match first_bytes(&join(folder, ".gitignore"), 256 << 10) {
        Some(bytes) => ignore.below(folder, &String::from_utf8_lossy(&bytes)),
        None => ignore,
    }
}

fn root_name(root: &Path) -> String {
    let name = root.to_string_lossy().replace('/', "\\");
    let short = name.trim_end_matches('\\');
    if short.ends_with(':') { format!("{short}\\") } else { short.to_string() }
}

fn above(folder: &str) -> Option<String> {
    let (up, _) = folder.trim_end_matches('\\').rsplit_once('\\')?;
    Some(if up.ends_with(':') { format!("{up}\\") } else { up.to_string() })
}

fn root_names(scope: &Scope) -> Vec<String> {
    scope.roots.iter().map(|root| root_name(root)).filter(|root| !root.is_empty()).collect()
}

fn home() -> Option<String> {
    std::env::var("USERPROFILE").ok().filter(|home| !home.is_empty()).map(|home| root_name(Path::new(&home)))
}

/// What is always left out, and what the owner left out.
fn base_ignore(scope: &Scope) -> Ignore {
    let mut paths = scope.left_out.clone();
    paths.extend(home().map(|home| join(&home, "AppData")));
    paths.extend(std::env::var("SystemRoot").ok());
    for drive in root_names(scope).iter().filter(|root| root.ends_with('\\')) {
        paths.extend(["Windows", "ProgramData", "Recovery", "PerfLogs"].map(|name| join(drive, name)));
    }
    Ignore::new(paths)
}

/// Tells which rules hold in a folder, and remembers them.
struct Judge {
    base: Ignore,
    roots: Vec<String>,
    known: HashMap<String, Option<Ignore>>,
}

impl Judge {
    fn new(base: Ignore, roots: Vec<String>) -> Self {
        Self { base, roots, known: HashMap::new() }
    }

    /// None when the folder is left out.
    fn rules(&mut self, folder: &str) -> Option<Ignore> {
        if let Some(known) = self.known.get(folder) {
            return known.clone();
        }
        let verdict = if self.roots.iter().any(|root| root.eq_ignore_ascii_case(folder)) {
            Some(with_gitignore(self.base.clone(), folder))
        } else {
            let up = self.rules(&above(folder)?)?;
            if up.leaves_out(folder, true) {
                None
            } else {
                let Some(about) = attributes(folder) else {
                    return Some(up);
                };
                let shown = !is_hidden(about.dwFileAttributes) && !is_cache(folder);
                shown.then(|| with_gitignore(up, folder))
            }
        };
        if self.known.len() >= 1_000 {
            self.known.clear();
        }
        self.known.insert(folder.to_string(), verdict.clone());
        verdict
    }
}

/// A folder that is not in the list yet.
struct New {
    parent: u32,
    name: String,
    path: String,
    changed: i64,
    ignore: Ignore,
}

enum Visit {
    New(New),
    Again(Spot),
}

fn has_file(list: &[Entry], name: &str) -> bool {
    list.iter().any(|entry| !entry.folder && entry.name.eq_ignore_ascii_case(name))
}

/// Puts a folder and its files into the list.
fn visit_new(new: New, index: &mut FileIndex, more: &mut Vec<New>, stop: &dyn Fn() -> bool) -> bool {
    let root = new.parent == NO_PARENT;
    let list = match read_folder(&new.path, stop) {
        Ok(list) => list,
        Err(Unread::Stopped) => return false,
        Err(Unread::Gone) if !root => return true,
        Err(_) => Vec::new(),
    };
    if !root && has_file(&list, TAG) && is_cache(&new.path) {
        return true;
    }
    let Some(at) = index.add(new.parent, &new.name, true, new.changed) else {
        return true;
    };
    let git = has_file(&list, ".gitignore");
    let ignore = if git { with_gitignore(new.ignore, &new.path) } else { new.ignore };
    for entry in list {
        put(entry, at, &new.path, &ignore, index, more);
    }
    true
}

fn put(entry: Entry, parent: u32, folder: &str, ignore: &Ignore, index: &mut FileIndex, more: &mut Vec<New>) {
    if entry.hidden || never(&entry.name) {
        return;
    }
    let path = join(folder, &entry.name);
    if ignore.leaves_out(&path, entry.folder) {
        return;
    }
    if entry.folder && !entry.closed {
        more.push(New { parent, name: entry.name, path, changed: entry.changed, ignore: ignore.clone() });
    } else {
        index.add(parent, &entry.name, entry.folder, entry.changed);
    }
}

/// Compares a folder with what the list says.
fn visit_again(
    spot: Spot,
    index: &mut FileIndex,
    judge: &mut Judge,
    more: &mut Vec<New>,
    stop: &dyn Fn() -> bool,
) -> Option<bool> {
    let root = judge.roots.iter().any(|root| root.eq_ignore_ascii_case(&spot.path));
    let list = match read_folder(&spot.path, stop) {
        Ok(list) => list,
        Err(Unread::Stopped) => return None,
        Err(Unread::Gone) if !root => {
            index.remove(spot.at);
            return Some(true);
        }
        Err(_) => return Some(false),
    };
    let Some(ignore) = judge.rules(&spot.path) else {
        index.remove(spot.at);
        return Some(true);
    };
    let mut changed = spot.deep;
    let mut old: HashMap<String, u32> = HashMap::new();
    for at in spot.inside {
        if spot.deep {
            index.remove(at);
        } else {
            old.insert(index.name(at).to_string(), at);
        }
    }
    for entry in list {
        let known = old.get(&entry.name).copied().filter(|at| index.is_folder(*at) == entry.folder);
        match known {
            Some(at) if !entry.hidden && !ignore.leaves_out(&join(&spot.path, &entry.name), entry.folder) => {
                old.remove(&entry.name);
                changed |= index.touch(at, entry.changed);
            }
            _ => {
                let before = (index.len(), more.len());
                put(entry, spot.at, &spot.path, &ignore, index, more);
                changed |= before != (index.len(), more.len());
            }
        }
    }
    changed |= !old.is_empty();
    old.into_values().for_each(|at| index.remove(at));
    Some(changed)
}

// ---- Listing everything ----

struct Lister {
    run: u64,
    stop: Arc<AtomicBool>,
    hurry: Arc<AtomicBool>,
}

fn list_all(shared: &Shared, run: u64, scope: &Scope, stop: &AtomicBool, hurry: &AtomicBool) {
    let priority = |level| unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), level);
    };
    let halt = || stop.load(SeqCst) || shared.stopped();
    let mut quiet = !hurry.load(SeqCst);
    priority(if quiet { THREAD_MODE_BACKGROUND_BEGIN } else { THREAD_PRIORITY_BELOW_NORMAL });
    let ignore = base_ignore(scope);
    let mut todo: Vec<New> = root_names(scope)
        .into_iter()
        .rev()
        .map(|root| New { parent: NO_PARENT, name: root.clone(), path: root, changed: 0, ignore: ignore.clone() })
        .collect();
    let mut part = FileIndex::default();
    let mut sent = Instant::now();
    while let Some(next) = todo.pop() {
        if quiet && hurry.load(SeqCst) {
            quiet = false;
            priority(THREAD_MODE_BACKGROUND_END);
            priority(THREAD_PRIORITY_BELOW_NORMAL);
        }
        if halt() || !visit_new(next, &mut part, &mut todo, &halt) {
            return;
        }
        if part.len() >= 8_192 || (sent.elapsed() > Duration::from_millis(200) && !part.is_empty()) {
            let next = FileIndex::part(part.next());
            let full = std::mem::replace(&mut part, next);
            shared.tell(|inbox| inbox.parts.push_back((run, full)));
            sent = Instant::now();
        }
    }
    shared.tell(|inbox| {
        inbox.parts.push_back((run, part));
        inbox.listed = Some((run, true));
    });
}

// ---- Hearing about changes ----

struct Watched {
    root: String,
    folder: OwnedHandle,
    event: Event,
    state: Box<OVERLAPPED>,
    buffer: Box<[u32]>,
    open: bool,
}

const WATCH_BYTES: usize = 256 << 10;

// Only one thread at a time has it, and the event may be waited for on any
unsafe impl Send for Watched {}

impl Watched {
    fn new(root: &str) -> Option<Self> {
        let wide = to_wide(&long(root));
        let folder = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                None,
            )
        };
        let mut new = Self {
            root: root.to_string(),
            folder: OwnedHandle::new(folder.ok()?)?,
            event: Event::new(true, false).ok()?,
            state: Box::default(),
            buffer: vec![0u32; WATCH_BYTES / 4].into_boxed_slice(),
            open: false,
        };
        new.listen().then_some(new)
    }

    fn listen(&mut self) -> bool {
        self.event.reset();
        *self.state = OVERLAPPED { hEvent: self.event.get(), ..Default::default() };
        self.open = unsafe {
            ReadDirectoryChangesW(
                self.folder.get(),
                self.buffer.as_mut_ptr() as *mut _,
                WATCH_BYTES as u32,
                true,
                FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME,
                None,
                Some(&mut *self.state),
                None,
            )
        }
        .is_ok();
        self.open
    }

    /// The bytes that came, or None when changes were lost.
    fn take(&mut self) -> Option<&[u8]> {
        let mut size = 0;
        self.open = false;
        unsafe { GetOverlappedResult(self.folder.get(), &*self.state, &mut size, false) }.ok()?;
        let size = (size as usize).min(WATCH_BYTES);
        let bytes = unsafe { std::slice::from_raw_parts(self.buffer.as_ptr() as *const u8, size) };
        (size > 0).then_some(bytes)
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        if self.open {
            let mut size = 0;
            unsafe {
                let _ = CancelIoEx(self.folder.get(), Some(&*self.state));
                let _ = GetOverlappedResult(self.folder.get(), &*self.state, &mut size, true);
            }
        }
    }
}

/// The names in a block from ReadDirectoryChangesW.
fn each_name(bytes: &[u8], mut take: impl FnMut(&[u16])) {
    let mut at = 0;
    let mut name = Vec::new();
    let number = |at: usize| Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?) as usize);
    while let (Some(next), Some(length)) = (number(at), number(at + 8)) {
        let Some(letters) = bytes.get(at + 12..at + 12 + length) else {
            return;
        };
        name.clear();
        name.extend(letters.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])));
        take(&name);
        if next == 0 {
            return;
        }
        at += next;
    }
}

/// Decides which changes matter.
struct Sieve {
    judge: Judge,
    last: (String, Vec<u16>),
}

fn same_letters(wide: &[u16], name: &str) -> bool {
    wide.len() == name.len()
        && wide.iter().zip(name.bytes()).all(|(a, b)| u8::try_from(*a).is_ok_and(|a| a.eq_ignore_ascii_case(&b)))
}

impl Sieve {
    /// The folder to read again, and whether all below it too.
    fn note(&mut self, root: &str, name: &[u16]) -> Option<(String, bool)> {
        const SLASH: u16 = b'\\' as u16;
        let cut = name.iter().rposition(|c| *c == SLASH);
        let (folder, last) = cut.map_or((&[][..], name), |cut| (&name[..cut], &name[cut + 1..]));
        let git = same_letters(last, ".gitignore");
        let deep = git || same_letters(last, TAG);
        let out = |part: &[u16]| part.first() == Some(&u16::from(b'.')) || same_letters(part, "node_modules");
        if (out(last) && !git) || folder.split(|c| *c == SLASH).any(out) {
            return None;
        }
        if !deep && self.last.1 == folder && self.last.0 == root {
            return None;
        }
        let path = if folder.is_empty() { root.to_string() } else { join(root, &String::from_utf16_lossy(folder)) };
        if git && self.judge.rules(&path).is_none() {
            return None;
        }
        if deep {
            self.judge.known.clear();
            self.last = Default::default();
        }
        if self.judge.rules(&path).is_none() {
            self.last = (root.to_string(), folder.to_vec());
            let was_in = deep && above(&path).is_some_and(|up| self.judge.rules(&up).is_some());
            return was_in.then_some((path, true));
        }
        Some((path, deep))
    }
}

struct Watcher {
    stop: Arc<Event>,
    poke: Arc<Event>,
}

impl Watcher {
    fn start(shared: &Arc<Shared>, scope: &Scope) -> Option<Self> {
        let (stop, poke) = (Arc::new(Event::new(true, false).ok()?), Arc::new(Event::new(false, false).ok()?));
        let mut roots = root_names(scope);
        roots.truncate(60);
        let watched: Vec<Watched> = roots.iter().filter_map(|root| Watched::new(root)).collect();
        shared.unwatched.store(watched.len() < root_names(scope).len(), SeqCst);
        let sieve = Sieve { judge: Judge::new(base_ignore(scope), roots), last: Default::default() };
        let (halt, poked) = (stop.clone(), poke.clone());
        shared.spawn(move |shared| watch(shared, watched, sieve, &halt, &poked)).then_some(Self { stop, poke })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.set();
    }
}

fn watch(shared: &Shared, mut watched: Vec<Watched>, mut sieve: Sieve, stop: &Event, poke: &Event) {
    loop {
        let mut handles = vec![stop.get(), poke.get()];
        handles.extend(watched.iter().map(|one| one.event.get()));
        let which = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) }.0.wrapping_sub(WAIT_OBJECT_0.0);
        if shared.stopped() || which == 0 || which as usize >= handles.len() {
            return;
        }
        if which == 1 {
            continue;
        }
        let at = which as usize - 2;
        if let Some(ignore) = lock(&shared.changes).ignore.take() {
            sieve.judge = Judge::new(ignore, std::mem::take(&mut sieve.judge.roots));
            sieve.last = Default::default();
        }
        let mut found: HashMap<String, bool> = HashMap::new();
        let one = &mut watched[at];
        let root = one.root.clone();
        let mut few = true;
        let lost = match one.take() {
            Some(bytes) => {
                few = bytes.len() < WATCH_BYTES / 16;
                each_name(bytes, |name| {
                    if let Some((folder, deep)) = sieve.note(&root, name) {
                        *found.entry(folder).or_default() |= deep;
                    }
                });
                false
            }
            None => true,
        };
        let news = lost || !found.is_empty();
        {
            let mut changes = lock(&shared.changes);
            if lost {
                changes.lose();
            }
            found.into_iter().for_each(|(folder, deep)| changes.add(folder, deep));
        }
        if news && shared.active.load(SeqCst) {
            shared.tell(|inbox| inbox.changed = true);
        }
        if few {
            let two = [stop.get(), poke.get()];
            let pause = if shared.active.load(SeqCst) { 250 } else { 1_000 };
            if unsafe { WaitForMultipleObjects(&two, false, pause) } == WAIT_OBJECT_0 {
                return;
            }
        }
        if !watched[at].listen() {
            watched.remove(at);
            shared.unwatched.store(true, SeqCst);
            lock(&shared.changes).lose();
        }
    }
}

// ---- The thread that answers ----

struct Worker {
    shared: Arc<Shared>,
    folder: PathBuf,
    scope: Scope,
    times: Times,
    index: Option<FileIndex>,
    next: Option<FileIndex>,
    lister: Option<Lister>,
    watcher: Option<Watcher>,
    runs: u64,
    listed: bool,
    listed_at: i64,
    list_ended: Option<Instant>,
    list_due: Option<Instant>,
    dirty: bool,
    no_file: bool,
    question: Option<(Question, u64)>,
    said: Option<(u64, Vec<Found>, bool)>,
    said_when: Instant,
    say_due: Option<Instant>,
    rest_due: Option<Instant>,
    wanted: HashMap<String, bool>,
    visits: Vec<Visit>,
    judge: Option<Judge>,
    changed: bool,
    meanwhile: HashMap<String, bool>,
}

fn sooner(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    [a, b].into_iter().flatten().min()
}

fn is_due(when: &mut Option<Instant>) -> bool {
    let due = when.is_some_and(|when| when <= Instant::now());
    if due {
        *when = None;
    }
    due
}

impl Worker {
    fn new(shared: Arc<Shared>, folder: PathBuf, scope: Scope, times: Times) -> Self {
        // A young list is good enough until somebody searches, which lists again.
        let young = std::fs::metadata(folder.join("files.dat"))
            .and_then(|file| file.modified())
            .is_ok_and(|when| when.elapsed().is_ok_and(|age| age.as_secs() < OLD_LIST as u64));
        Self {
            shared,
            folder,
            scope,
            times,
            index: None,
            next: None,
            lister: None,
            watcher: None,
            runs: 0,
            listed: false,
            listed_at: 0,
            list_ended: None,
            list_due: (!young).then(|| Instant::now() + times.first),
            dirty: false,
            no_file: false,
            question: None,
            said: None,
            said_when: Instant::now(),
            say_due: None,
            rest_due: None,
            wanted: HashMap::new(),
            visits: Vec::new(),
            judge: None,
            changed: false,
            meanwhile: HashMap::new(),
        }
    }

    fn run(mut self) {
        self.watcher = Watcher::start(&self.shared, &self.scope);
        while let Some(inbox) = self.wait() {
            self.work(inbox);
        }
        self.stop_lister();
    }

    /// News, or an empty inbox when something else is due.
    fn wait(&mut self) -> Option<Inbox> {
        let shared = self.shared.clone();
        let mut inbox = lock(&shared.inbox);
        loop {
            if shared.stopped() {
                return None;
            }
            if !inbox.is_empty() || self.is_reading() {
                return Some(std::mem::take(&mut inbox));
            }
            let due = sooner(sooner(self.list_due, self.rest_due), self.say_due);
            inbox = match due.map(|due| due.saturating_duration_since(Instant::now())) {
                None => shared.wake.wait(inbox).unwrap_or_else(|broken| broken.into_inner()),
                Some(Duration::ZERO) => return Some(Inbox::default()),
                Some(time) => {
                    shared.wake.wait_timeout(inbox, time).unwrap_or_else(|broken| broken.into_inner()).0
                }
            };
        }
    }

    fn work(&mut self, inbox: Inbox) {
        if let Some(scope) = inbox.scope {
            self.change(scope);
        }
        for (run, part) in inbox.parts {
            if self.lister.as_ref().is_some_and(|lister| lister.run == run) {
                let joined = self.next.as_mut().is_some_and(|next| next.join(&part));
                if joined && self.index.is_none() && self.question.is_some() && self.say_due.is_none() {
                    self.say_due = Some(self.said_when + ANSWER_AGAIN * 2);
                }
            }
        }
        if let Some((run, _)) = inbox.listed.filter(|(run, _)| self.lister.as_ref().is_some_and(|l| l.run == *run)) {
            debug_assert_eq!(run, self.runs);
            self.list_done();
        }
        if inbox.rest {
            self.question = None;
            self.said = None;
            self.say_due = None;
            self.shared.active.store(false, SeqCst);
            self.rest_due = Some(Instant::now() + self.times.rest);
        }
        if let Some(question) = inbox.question {
            self.ask(question);
        } else if inbox.changed && self.question.is_some() {
            self.take_changes();
        }
        self.visit(Duration::from_millis(30));
        if is_due(&mut self.list_due) && self.lister.is_none() && !self.listed {
            self.start_lister(self.question.is_some());
        }
        if is_due(&mut self.say_due) {
            self.answer();
        }
        if !self.is_reading() && is_due(&mut self.rest_due) {
            self.pack();
        }
    }

    fn ask(&mut self, question: Question) {
        let mine = self.shared.asked.load(SeqCst);
        let fresh = self.question.is_none();
        self.rest_due = None;
        self.said = None;
        self.shared.active.store(true, SeqCst);
        let typed = typed_path(&question.text, &home().unwrap_or_default());
        if let Some(typed) = typed {
            self.question = None;
            self.say_due = None;
            self.shared.hand(|shared| &shared.list_desk, ListJob { typed, question, mine }, folder_thread);
            return;
        }
        self.question = Some((question, mine));
        if let Some(watcher) = &self.watcher {
            watcher.poke.set();
        }
        self.load();
        if fresh {
            self.freshen();
        }
        self.take_changes();
        let blind = fresh && self.shared.unwatched.load(SeqCst);
        if self.listed && (blind || now() - self.listed_at > OLD_LIST) {
            self.listed = false;
        }
        if !self.listed {
            self.list_soon();
        }
        if self.visits.len() + self.wanted.len() <= 80 {
            self.visit(Duration::from_millis(15));
        }
        self.answer();
    }

    /// Changes inside a file are not heard.
    fn freshen(&mut self) {
        if let Some(index) = &self.index {
            let folders = index.freshest_folders(now(), 40);
            folders.into_iter().for_each(|folder| _ = self.wanted.entry(folder).or_default());
        }
    }

    fn is_reading(&self) -> bool {
        !self.visits.is_empty() || (!self.wanted.is_empty() && self.index.is_some())
    }

    fn want(&mut self, folders: HashMap<String, bool>) {
        if self.index.is_some() {
            folders.into_iter().for_each(|(folder, deep)| *self.wanted.entry(folder).or_default() |= deep);
        }
    }

    fn take_changes(&mut self) {
        let (folders, lost) = {
            let mut changes = lock(&self.shared.changes);
            if self.index.is_none() && self.lister.is_none() && !changes.lost {
                return;
            }
            (std::mem::take(&mut changes.folders), changes.lost)
        };
        if self.lister.is_some() {
            for (folder, deep) in &folders {
                *self.meanwhile.entry(folder.clone()).or_default() |= *deep;
            }
        }
        self.want(folders);
        if lost && self.lister.is_none() {
            self.listed = false;
            self.list_soon();
        }
    }

    /// Reads planned folders for a while, or until something newer comes.
    fn visit(&mut self, time: Duration) {
        if !self.is_reading() {
            return;
        }
        let started = Instant::now();
        let mine = self.shared.asked.load(SeqCst);
        let shared = self.shared.clone();
        let stop = || shared.stopped();
        let Some(index) = &mut self.index else {
            self.visits.clear();
            return;
        };
        if self.visits.is_empty() {
            self.visits.extend(index.spots(&std::mem::take(&mut self.wanted)).into_iter().map(Visit::Again));
            self.judge = None;
        }
        let judge =
            self.judge.get_or_insert_with(|| Judge::new(base_ignore(&self.scope), root_names(&self.scope)));
        let mut more = Vec::new();
        while let Some(visit) = self.visits.pop() {
            match visit {
                Visit::New(new) => {
                    if !visit_new(new, index, &mut more, &stop) {
                        return;
                    }
                    self.changed = true;
                }
                Visit::Again(spot) => match visit_again(spot, index, judge, &mut more, &stop) {
                    Some(changed) => self.changed |= changed,
                    None => return,
                },
            }
            self.visits.extend(more.drain(..).map(Visit::New));
            if started.elapsed() > time || shared.asked.load(SeqCst) != mine {
                break;
            }
        }
        if self.changed {
            index.settle();
            self.dirty = true;
            if self.question.is_some() && self.say_due.is_none() {
                self.say_due = Some(self.said_when + ANSWER_AGAIN);
            }
        }
        self.changed = false;
        if self.visits.is_empty() {
            self.judge = None;
        }
    }

    fn answer(&mut self) {
        self.say_due = None;
        let Some((question, mine)) = &self.question else {
            return;
        };
        let (shared, mine) = (self.shared.clone(), *mine);
        let complete = self.index.is_some();
        let old = || shared.stopped() || shared.asked.load(SeqCst) != mine;
        let list = match self.index.as_ref().or(self.next.as_ref()) {
            Some(index) => index.search(&question.text, question.kind, now(), &old),
            None => Some(Vec::new()),
        };
        let Some(list) = list else {
            return;
        };
        self.said_when = Instant::now();
        let serial = question.serial;
        let same = self.said.as_ref().is_some_and(|said| (said.0, said.2) == (serial, complete) && said.1 == list);
        if !same {
            self.said = Some((serial, list.clone(), complete));
            shared.say(Answer::Files { serial, list, complete }, || !old());
        }
    }

    // ---- Making the list ----

    fn list_soon(&mut self) {
        if let Some(lister) = &self.lister {
            lister.hurry.store(true, SeqCst);
            return;
        }
        match self.list_ended.map(|ended| ended + self.times.again).filter(|_| self.index.is_some()) {
            Some(when) if when > Instant::now() => self.list_due = Some(when),
            _ => self.start_lister(true),
        }
    }

    fn start_lister(&mut self, hurry: bool) {
        self.stop_lister();
        self.list_due = None;
        self.runs += 1;
        {
            let mut changes = lock(&self.shared.changes);
            changes.lost = false;
            self.meanwhile = if self.index.is_some() { changes.folders.clone() } else { std::mem::take(&mut changes.folders) };
        }
        let (run, scope) = (self.runs, self.scope.clone());
        let lister = Lister { run, stop: Arc::default(), hurry: Arc::new(AtomicBool::new(hurry)) };
        let (stop, hurry) = (lister.stop.clone(), lister.hurry.clone());
        let started = self.shared.spawn(move |shared| list_all(shared, run, &scope, &stop, &hurry));
        if started {
            self.next = Some(FileIndex::default());
            self.lister = Some(lister);
        } else {
            self.list_due = Some(Instant::now() + self.times.again);
        }
    }

    fn stop_lister(&mut self) {
        if let Some(lister) = self.lister.take() {
            lister.stop.store(true, SeqCst);
        }
        self.next = None;
    }

    fn list_done(&mut self) {
        self.lister = None;
        let Some(mut index) = self.next.take() else {
            return;
        };
        index.tidy();
        self.index = Some(index);
        self.wanted.clear();
        self.visits.clear();
        self.judge = None;
        self.listed = true;
        self.listed_at = now();
        self.list_ended = Some(Instant::now());
        self.dirty = true;
        let meanwhile = std::mem::take(&mut self.meanwhile);
        if self.question.is_some() {
            self.want(meanwhile);
            self.take_changes();
            self.answer();
        } else {
            let mut changes = lock(&self.shared.changes);
            meanwhile.into_iter().for_each(|(folder, deep)| changes.add(folder, deep));
            drop(changes);
            if !self.shared.active.load(SeqCst) && self.rest_due.is_none() {
                self.pack();
            }
        }
    }

    fn change(&mut self, scope: Scope) {
        if scope == self.scope {
            return;
        }
        let old = std::mem::replace(&mut self.scope, scope);
        let same_roots = old.roots == self.scope.roots;
        let only_more = same_roots && old.left_out.iter().all(|path| self.scope.left_out.contains(path));
        if only_more && self.index.is_none() && self.lister.is_none() {
            self.load_for(&old);
        }
        let had_lister = self.lister.is_some();
        self.stop_lister();
        self.no_file = false;
        if same_roots {
            lock(&self.shared.changes).ignore = Some(base_ignore(&self.scope));
        } else {
            *lock(&self.shared.changes) = Changes::default();
            self.watcher = Watcher::start(&self.shared, &self.scope);
            self.index = None;
            self.wanted.clear();
            self.visits.clear();
        }
        if let (true, Some(index)) = (only_more, &mut self.index) {
            let new: Vec<&String> = self.scope.left_out.iter().filter(|path| !old.left_out.contains(path)).collect();
            for path in new {
                let path = root_name(Path::new(path));
                let Some(up) = above(&path) else { continue };
                let name = path.rsplit('\\').next().unwrap_or_default().to_lowercase();
                for spot in index.spots(&HashMap::from([(up, false)])) {
                    let gone: Vec<u32> =
                        spot.inside.into_iter().filter(|at| index.name(*at).to_lowercase() == name).collect();
                    gone.into_iter().for_each(|at| index.remove(at));
                }
            }
            index.settle();
            self.dirty = true;
            if self.question.is_none() && self.rest_due.is_none() && !self.shared.active.load(SeqCst) {
                self.rest_due = Some(Instant::now());
            }
        } else {
            self.listed = false;
        }
        if had_lister || !self.listed {
            if self.question.is_some() {
                self.start_lister(true);
            } else {
                self.list_due = Some(Instant::now() + self.times.first.min(Duration::from_secs(5)));
            }
        }
        if let Some((_, mine)) = &mut self.question {
            *mine = self.shared.asked.load(SeqCst);
            self.said = None;
            self.answer();
        }
    }

    // ---- The file ----

    fn file(&self) -> PathBuf {
        self.folder.join("files.dat")
    }

    fn load(&mut self) {
        let scope = self.scope.clone();
        self.load_for(&scope);
    }

    fn load_for(&mut self, scope: &Scope) {
        if self.index.is_some() || self.no_file {
            return;
        }
        let file = self.file();
        self.no_file = true;
        let Ok(bytes) = std::fs::read(&file) else {
            return;
        };
        match FileIndex::read(&bytes, mark(scope)) {
            Some((index, when)) => {
                self.index = Some(index);
                self.listed_at = when;
                self.no_file = false;
            }
            None => {
                let _ = std::fs::remove_file(&file);
            }
        }
    }

    fn save(&mut self) -> io::Result<()> {
        /// Gives up in the middle when the finder is dropped.
        struct Careful<'a>(std::fs::File, &'a Shared);
        impl Write for Careful<'_> {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if self.1.stopped() {
                    return Err(io::ErrorKind::Other.into());
                }
                self.0.write(bytes)
            }
            fn flush(&mut self) -> io::Result<()> {
                self.0.flush()
            }
        }
        let Some(index) = &mut self.index else {
            return Ok(());
        };
        index.tidy();
        std::fs::create_dir_all(&self.folder)?;
        let new = self.folder.join("files.new");
        let write = || {
            let mut out = BufWriter::with_capacity(256 << 10, Careful(std::fs::File::create(&new)?, &self.shared));
            index.write(mark(&self.scope), self.listed_at, &mut out)?;
            out.flush()?;
            drop(out);
            if self.shared.stopped() {
                return Err(io::ErrorKind::Other.into());
            }
            std::fs::rename(&new, self.folder.join("files.dat"))
        };
        let done = write();
        if done.is_err() {
            let _ = std::fs::remove_file(&new);
        }
        done
    }

    /// Writes the list down and gives its memory back.
    fn pack(&mut self) {
        if self.lister.is_none() && self.index.is_some() && self.dirty {
            match self.save() {
                Ok(()) => {
                    self.dirty = false;
                    self.no_file = false;
                }
                Err(_) => self.listed = false,
            }
        }
        self.dirty = false;
        self.index = None;
        self.said = None;
        self.wanted = HashMap::new();
        self.visits = Vec::new();
        self.judge = None;
        unsafe {
            if let Ok(heap) = GetProcessHeap() {
                HeapCompact(heap, HEAP_FLAGS(0));
            }
            let how = [1u32, 0];
            let _ = HeapSetInformation(None, HeapOptimizeResources, Some(how.as_ptr() as *const _), size_of_val(&how));
        }
    }
}

/// Another number for other folders, so that a list is never used for the wrong ones.
fn mark(scope: &Scope) -> u64 {
    let mut left_out: Vec<String> = scope.left_out.iter().map(|path| path.to_lowercase()).collect();
    left_out.sort();
    let roots = root_names(scope).into_iter().map(|root| root.to_lowercase());
    let all: Vec<String> = roots.chain([String::new()]).chain(left_out).collect();
    all.join("\n").bytes().fold(0xcbf2_9ce4_8422_2325, |sum, byte| (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3))
}

fn folder_thread(shared: &Shared, job: ListJob) {
    let ListJob { typed, question, mine } = job;
    let old = || shared.stopped() || shared.asked.load(SeqCst) != mine;
    let list = match &typed {
        Typed::Unready => Vec::new(),
        Typed::Folder { folder, rest } => {
            let entries = match read_folder(folder, &old) {
                Ok(entries) => entries,
                Err(Unread::Stopped) => return,
                Err(_) => Vec::new(),
            };
            let found = |entry: Entry| {
                let path = join(folder, &entry.name);
                (Found { path, folder: entry.folder, changed: entry.changed }, entry.hidden)
            };
            pick(entries.into_iter().map(found).collect(), rest, question.kind)
        }
    };
    shared.say(Answer::Files { serial: question.serial, list, complete: true }, || !old());
}

// ---- Previews ----

fn look_thread(shared: &Shared, job: LookJob) {
    let LookJob { path, size, mine } = job;
    let old = || shared.stopped() || shared.looks.load(SeqCst) != mine;
    let until = Instant::now() + Duration::from_millis(300);
    let mut turn = lock(&shared.turn);
    while *turn > 0 && !old() {
        let time = until.saturating_duration_since(Instant::now());
        if time.is_zero() {
            break;
        }
        turn = shared.turn_free.wait_timeout(turn, time).unwrap_or_else(|broken| broken.into_inner()).0;
    }
    if old() {
        return;
    }
    *turn += 1;
    drop(turn);
    struct Turn<'a>(&'a Shared);
    impl Drop for Turn<'_> {
        fn drop(&mut self) {
            *lock(&self.0.turn) -= 1;
            self.0.turn_free.notify_all();
        }
    }
    let turn = Turn(shared);
    let preview = preview(&path, size, &old);
    drop(turn);
    if let Some((facts, look)) = preview {
        shared.say(Answer::Preview { path, facts, look }, || !old());
    }
}

/// None when something newer is wanted.
pub fn preview(path: &str, size: u32, old: &dyn Fn() -> bool) -> Option<(Facts, Look)> {
    const MOST_IMAGE: u64 = 100 << 20;
    const MOST_TEXT: u64 = 4096;
    let Some(about) = attributes(path) else {
        return Some((Facts::default(), Look::None));
    };
    let cloud = in_cloud(about.dwFileAttributes);
    let mut facts = Facts { size: None, made: unix(about.ftCreationTime), changed: unix(about.ftLastWriteTime) };
    if has(about.dwFileAttributes, FILE_ATTRIBUTE_DIRECTORY) {
        if !cloud {
            match read_folder(path, old) {
                Ok(list) => facts.size = Some(list.iter().filter(|entry| !entry.hidden).count() as u64),
                Err(Unread::Stopped) => return None,
                Err(_) => {}
            }
        }
        return Some((facts, Look::None));
    }
    let bytes = u64::from(about.nFileSizeHigh) << 32 | u64::from(about.nFileSizeLow);
    facts.size = Some(bytes);
    if cloud || bytes == 0 {
        return Some((facts, Look::None));
    }
    if old() {
        return None;
    }
    let ending = path.rsplit(['.', '\\']).next().unwrap_or_default().to_ascii_lowercase();
    let size = size.clamp(16, 1024);
    let _com = Com::new();
    if ["png", "jpg", "jpeg", "jfif", "gif", "webp", "bmp", "ico"].contains(&ending.as_str()) {
        if bytes > MOST_IMAGE {
            return Some((facts, Look::None));
        }
        let still = rutova_win::imaging::read_still(Path::new(&long(path)), size, size).ok();
        let still = still.or_else(|| if old() { None } else { thumbnail(path, size) });
        return Some((facts, still.map_or(Look::None, Look::Picture)));
    }
    let kind = FileKind::of(path, false);
    let film = kind == FileKind::Videos || ending == "pdf";
    if film || kind == FileKind::Images {
        if let Some(still) = thumbnail(path, size) {
            return Some((facts, Look::Picture(still)));
        }
        if film {
            return Some((facts, Look::None));
        }
    }
    let text = first_bytes(path, MOST_TEXT).and_then(|start| text_of(&start));
    Some((facts, text.map_or(Look::None, Look::Text)))
}

/// The picture that Explorer shows.
fn thumbnail(path: &str, size: u32) -> Option<Still> {
    let maker: IShellItemImageFactory = apps::parse(path).ok()?.cast().ok()?;
    let side = SIZE { cx: size as i32, cy: size as i32 };
    let bitmap = apps::Bitmap(unsafe { maker.GetImage(side, SIIGBF_THUMBNAILONLY) }.ok()?);
    apps::to_still(&bitmap)
}

/// The start of a file as text.
fn text_of(bytes: &[u8]) -> Option<String> {
    let wide = |rest: &[u8], order: fn([u8; 2]) -> u16| {
        let mut units: Vec<u16> = rest.chunks_exact(2).map(|two| order([two[0], two[1]])).collect();
        if units.last().is_some_and(|unit| (0xd800..0xdc00).contains(unit)) {
            units.pop();
        }
        String::from_utf16_lossy(&units)
    };
    let text = if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        wide(rest, u16::from_le_bytes)
    } else if let Some(rest) = bytes.strip_prefix(&[0xfe, 0xff]) {
        wide(rest, u16::from_be_bytes)
    } else {
        let rest = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        if rest.contains(&0) {
            return None;
        }
        match std::str::from_utf8(rest) {
            Ok(text) => text.to_string(),
            Err(error) if error.error_len().is_none() => {
                String::from_utf8_lossy(&rest[..error.valid_up_to()]).to_string()
            }
            Err(_) => old_text(rest)?,
        }
    };
    let strange = text.chars().filter(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\u{c}' | '\u{1b}')).count();
    (!text.trim().is_empty() && strange * 50 <= text.chars().count()).then_some(text)
}

/// Text in the code page of this Windows.
fn old_text(bytes: &[u8]) -> Option<String> {
    let flags = MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
    let mut wide = vec![0u16; bytes.len()];
    let length = unsafe { MultiByteToWideChar(CP_ACP, flags, bytes, Some(&mut wide)) };
    (length > 0).then(|| String::from_utf16_lossy(&wide[..length as usize]))
}

// ---- Which folders ----

/// Is this drive inside the PC?
fn is_built_in(letter: char) -> bool {
    const QUERY_PROPERTY: u32 = 0x2d_1400;
    const OUTSIDE: [u32; 4] = [4, 7, 12, 13];
    const DRIVE_FIXED: u32 = 3;
    let root = to_wide(&format!("{letter}:\\"));
    if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != DRIVE_FIXED {
        return false;
    }
    let name = to_wide(&format!("\\\\.\\{letter}:"));
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
    let drive = unsafe {
        CreateFileW(PCWSTR(name.as_ptr()), 0, share, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)
    };
    let Some(drive) = drive.ok().and_then(OwnedHandle::new) else {
        return true;
    };
    let question = [0u32; 3];
    let mut about = [0u32; 256];
    let mut size = 0;
    let done = unsafe {
        DeviceIoControl(
            drive.get(),
            QUERY_PROPERTY,
            Some(question.as_ptr() as *const _),
            size_of_val(&question) as u32,
            Some(about.as_mut_ptr() as *mut _),
            size_of_val(&about) as u32,
            Some(&mut size),
            None,
        )
    };
    done.is_err() || size < 32 || !OUTSIDE.contains(&about[7])
}

/// All built-in drives, or the owner's folder when there are none.
pub fn scope(left_out: &[String]) -> Scope {
    let mut roots: Vec<PathBuf> = Vec::new();
    let drives = unsafe { GetLogicalDrives() };
    let letters = (0..26u8).filter(|at| drives & 1 << at != 0).map(|at| char::from(b'A' + at));
    roots.extend(letters.filter(|letter| is_built_in(*letter)).map(|letter| PathBuf::from(format!("{letter}:\\"))));
    if roots.is_empty() {
        roots.extend(home().map(PathBuf::from));
    }
    Scope { roots, left_out: left_out.to_vec() }
}

/// Pictures in Windows' own folder for screenshots and one level below it, newest first.
pub fn screenshots() -> Vec<Found> {
    const MOST: usize = 5_000;
    let Ok(folder) = (unsafe { SHGetKnownFolderPath(&FOLDERID_Screenshots, KF_FLAG_DEFAULT, None) }) else {
        return Vec::new();
    };
    let folder = crate::apps::owned_text(folder);
    let mut waiting = vec![(folder, false)];
    let mut list = Vec::new();
    while let Some((folder, below)) = waiting.pop() {
        for entry in read_folder(&folder, &|| false).unwrap_or_default() {
            let path = join(&folder, &entry.name);
            if entry.folder {
                if !below && !entry.hidden && !entry.closed {
                    waiting.push((path, true));
                }
            } else if !entry.hidden && FileKind::of(&path, false) == FileKind::Images {
                list.push(Found { path, folder: false, changed: entry.changed });
            }
        }
    }
    list.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| b.path.cmp(&a.path)));
    list.truncate(MOST);
    list
}

// ---- What can be done with a file ----

const GONE: &str = "This file is no longer there.";

/// Opens it as a double click in Explorer does.
pub fn open(path: &str) -> Result<()> {
    let path = path.to_string();
    run::briefly(move || {
        attributes(&path).ok_or_else(|| Error::new(GONE))?;
        let _com = Com::new();
        let file = to_wide(&path);
        let folder = above(&path).map(|folder| to_wide(&folder));
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
            lpFile: PCWSTR(file.as_ptr()),
            lpDirectory: folder.as_ref().map_or(PCWSTR::null(), |folder| PCWSTR(folder.as_ptr())),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let done = unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            ShellExecuteExW(&mut info)
        };
        match done.map_err(|error| rutova_win::error::error_win32(&error)) {
            Ok(()) | Err(1223) => Ok(()),
            Err(1155) => ask_program(&path),
            Err(2 | 3) => Err(Error::new(GONE)),
            Err(5 | 225 | 577 | 1260 | 4551) => Err(Error::new("Windows blocked this file.")),
            Err(_) => Err(Error::new("Windows could not open this file.")),
        }
    })
}

/// Shows Windows' own "Open with" window.
pub fn open_with(path: &str) -> Result<()> {
    let path = path.to_string();
    run::briefly(move || {
        let about = attributes(&path).ok_or_else(|| Error::new(GONE))?;
        if has(about.dwFileAttributes, FILE_ATTRIBUTE_DIRECTORY) {
            return Err(Error::new("A folder opens only in Explorer."));
        }
        let _com = Com::new();
        ask_program(&path)
    })
}

fn ask_program(path: &str) -> Result<()> {
    let file = to_wide(path);
    let info = OPENASINFO {
        pcszFile: PCWSTR(file.as_ptr()),
        pcszClass: PCWSTR::null(),
        oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC,
    };
    let done = unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        SHOpenWithDialog(None, &info)
    };
    match done.map_err(|error| rutova_win::error::error_win32(&error)) {
        Ok(()) | Err(1223) => Ok(()),
        Err(_) => Err(Error::new("Windows did not show the list of programs.")),
    }
}

/// Puts the file itself on the clipboard, as Ctrl+C in Explorer does.
pub fn copy_file(path: &str) -> Result<()> {
    attributes(path).ok_or_else(|| Error::new(GONE))?;
    clipboard::put(&Copied::Files(vec![path.to_string()]), false)
}

const NO_BIN: &str = "This cannot go to the Recycle Bin, so it was not deleted.";

/// The full path when it may be recycled, and where that really is when a folder above is a link.
fn may_recycle(path: &str) -> Result<(String, String)> {
    const WINDOWS: &str = "Windows needs this folder. It was not deleted.";
    let bytes = path.as_bytes();
    let local = bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/');
    if !local || path.contains('\0') {
        return Err(Error::new(NO_BIN));
    }
    let full = std::path::absolute(path).map_err(|_| Error::new(GONE))?;
    let full = root_name(&full);
    if full != root_name(Path::new(path)) {
        return Err(Error::new("The name of this file is not usual. Delete it in Explorer."));
    }
    let (Some(up), Some(name)) = (above(&full), full.rsplit('\\').next().filter(|name| !name.is_empty())) else {
        return Err(Error::new("A whole drive cannot be deleted."));
    };
    let real = std::fs::canonicalize(long(&up)).map_err(|_| Error::new(GONE))?;
    let real = real.to_string_lossy().trim_start_matches("\\\\?\\").to_string();
    if real.as_bytes().get(1) != Some(&b':') {
        return Err(Error::new(NO_BIN));
    }
    let real = join(&root_name(Path::new(&real)), name);
    let named = |name: &str| std::env::var(name).ok().map(|path| root_name(Path::new(&path)).to_lowercase());
    let below = |path: &str, folder: &str| path == folder || path.starts_with(&join(folder, ""));
    for path in [full.to_lowercase(), real.to_lowercase()] {
        if home().is_some_and(|home| below(&home.to_lowercase(), &path)) {
            return Err(Error::new("Your own folder cannot be deleted."));
        }
        if named("SystemRoot").is_some_and(|windows| below(&path, &windows) || below(&windows, &path)) {
            return Err(Error::new(WINDOWS));
        }
        let own = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData", "PUBLIC"];
        let top = path.get(3..).unwrap_or_default();
        let top = top.split('\\').next().unwrap_or_default();
        if own.iter().any(|name| named(name).as_deref() == Some(path.as_str()))
            || ["$recycle.bin", "system volume information", "recovery", "boot", "efi"].contains(&top)
        {
            return Err(Error::new(WINDOWS));
        }
    }
    Ok((full, real))
}

/// All bytes in a file or folder.
fn whole_size(path: &str) -> Option<u64> {
    let about = attributes(path)?;
    if in_cloud(about.dwFileAttributes) {
        return None;
    }
    if !has(about.dwFileAttributes, FILE_ATTRIBUTE_DIRECTORY) {
        return Some(u64::from(about.nFileSizeHigh) << 32 | u64::from(about.nFileSizeLow));
    }
    if has(about.dwFileAttributes, FILE_ATTRIBUTE_REPARSE_POINT) {
        return Some(0);
    }
    let started = Instant::now();
    let late = || started.elapsed() > Duration::from_secs(10);
    let (mut size, mut todo) = (0, vec![path.to_string()]);
    while let Some(folder) = todo.pop() {
        for entry in read_folder(&folder, &late).ok()? {
            if entry.cloud {
                return None;
            }
            if entry.folder && !entry.closed {
                todo.push(join(&folder, &entry.name));
            }
            size += entry.size;
        }
    }
    Some(size)
}

/// How much the Recycle Bin of a drive takes, in MB.
fn bin_room(path: &str) -> Option<u64> {
    let mut volume = [0u16; 64];
    let root = to_wide(&path[..3]);
    unsafe { GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut volume) }.ok()?;
    let volume = rutova_win::strings::from_buffer(&volume);
    let volume = &volume[volume.find('{')?..=volume.find('}')?];
    let key = format!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\BitBucket\\Volume\\{volume}");
    let number = |name| run::read_number(HKEY_CURRENT_USER, &key, name);
    if number("NukeOnDelete").is_some_and(|off| off != 0) {
        return None;
    }
    Some(number("MaxCapacity").map_or(u64::MAX, u64::from))
}

/// Stops the moment Windows wants to delete for good.
#[implement(IFileOperationProgressSink)]
struct OnlyRecycle(Arc<AtomicBool>);

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for OnlyRecycle_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> windows::core::Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            self.0.store(true, SeqCst);
            return Err(E_ABORT.into());
        }
        Ok(())
    }
    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Moves a file or folder to the Recycle Bin.
pub fn recycle(path: &str) -> Result<()> {
    const DRIVE_FIXED: u32 = 3;
    let (path, real) = may_recycle(path)?;
    attributes(&path).ok_or_else(|| Error::new(GONE))?;
    let root = to_wide(&real[..3]);
    if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != DRIVE_FIXED {
        return Err(Error::new("This drive has no Recycle Bin, so it was not deleted."));
    }
    let room = bin_room(&real);
    let room = room.ok_or_else(|| Error::new("The Recycle Bin is switched off for this drive, so it was not deleted."))?;
    let size = whole_size(&path).ok_or_else(|| Error::new("This is only in the cloud or too big to check. Delete it in Explorer."))?;
    if size >> 20 >= room {
        return Err(Error::new("This is too big for the Recycle Bin, so it was not deleted."));
    }
    let _com = Com::new();
    let failed = |_| Error::new("Windows could not move this to the Recycle Bin. It may be in use.");
    let item = apps::parse(&path).map_err(|_| Error::new(GONE))?;
    let refused = Arc::new(AtomicBool::new(false));
    let done = unsafe {
        let work: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(failed)?;
        let quiet = FOF_NO_UI | FOF_ALLOWUNDO | FOFX_EARLYFAILURE | FOFX_ADDUNDORECORD;
        work.SetOperationFlags(quiet | FOFX_RECYCLEONDELETE | FOFX_SHOWELEVATIONPROMPT).map_err(failed)?;
        let sink: IFileOperationProgressSink = OnlyRecycle(refused.clone()).into();
        work.DeleteItem(&item, &sink).map_err(failed)?;
        work.PerformOperations().and_then(|_| work.GetAnyOperationsAborted())
    };
    if refused.load(SeqCst) {
        return Err(Error::new(NO_BIN));
    }
    if done.map_err(failed)?.as_bool() {
        return Err(Error::new("This was not moved to the Recycle Bin."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStringExt;
    use std::sync::mpsc::{channel, Receiver};

    /// A folder of made-up files that goes away at the end.
    struct Tree(PathBuf);

    impl Tree {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("rutova-files-{}", std::process::id())).join(name);
            std::fs::create_dir_all(folder.join("tree")).unwrap();
            std::fs::create_dir_all(folder.join("data")).unwrap();
            Self(folder)
        }

        fn at(&self, path: &str) -> String {
            join(&self.0.join("tree").to_string_lossy(), path).trim_end_matches('\\').to_string()
        }

        fn file(&self, path: &str, bytes: impl AsRef<[u8]>) -> String {
            let file = self.at(path);
            std::fs::create_dir_all(long(&above(&file).unwrap())).unwrap();
            std::fs::write(long(&file), bytes).unwrap();
            file
        }

        fn scope(&self) -> Scope {
            Scope { roots: vec![self.0.join("tree")], left_out: Vec::new() }
        }

        fn data(&self) -> PathBuf {
            self.0.join("data")
        }

        fn list(&self) -> PathBuf {
            self.data().join("files.dat")
        }

        fn start(&self, times: Times) -> Test {
            self.start_in(self.scope(), times)
        }

        fn start_in(&self, scope: Scope, times: Times) -> Test {
            let (send, answers) = channel();
            let finder = Finder::start_with(self.data(), scope, times, move |answer| _ = send.send(answer));
            Test { finder, answers, serial: std::cell::Cell::new(0) }
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(long(&self.0.to_string_lossy()));
            let _ = std::fs::remove_dir(self.0.parent().unwrap());
        }
    }

    struct Test {
        finder: Finder,
        answers: Receiver<Answer>,
        serial: std::cell::Cell<u64>,
    }

    const AGAIN: Duration = Duration::from_millis(300);
    const LATER: Times = Times { first: Duration::from_secs(600), rest: Duration::from_secs(600), again: AGAIN };
    const SOON: Times = Times { rest: Duration::from_millis(50), ..LATER };

    impl Test {
        fn ask(&self, text: &str, kind: FileKind) {
            self.serial.set(self.serial.get() + 1);
            self.finder.ask(Question { serial: self.serial.get(), text: text.into(), kind });
        }

        /// The names in the first answer to the last question that fits.
        fn until(&self, fits: impl Fn(&[String], bool) -> bool) -> Vec<String> {
            let end = Instant::now() + Duration::from_secs(20);
            let mut last = Vec::new();
            loop {
                match self.answers.recv_timeout(end.saturating_duration_since(Instant::now())) {
                    Ok(Answer::Files { serial, list, complete }) if serial == self.serial.get() => {
                        last = list.iter().map(|one| one.path.rsplit('\\').next().unwrap().to_string()).collect();
                        last.sort();
                        if fits(&last, complete) {
                            return last;
                        }
                    }
                    Ok(_) => {}
                    Err(_) => panic!("no such answer, the last was {last:?}"),
                }
            }
        }

        fn names(&self, text: &str) -> Vec<String> {
            self.ask(text, FileKind::All);
            self.until(|_, complete| complete)
        }

        fn look(&self, path: &str) -> (Facts, Look) {
            self.finder.look(path.to_string(), 64);
            loop {
                match self.answers.recv_timeout(Duration::from_secs(20)).expect("no preview") {
                    Answer::Preview { path: of, facts, look } if of == path => return (facts, look),
                    _ => {}
                }
            }
        }
    }

    fn wait_for(what: &str, done: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn cache_tag() -> &'static [u8] {
        b"Signature: 8a477f597d28d172789f06886806bc55\n# made by a test"
    }

    #[test]
    fn lists_what_a_person_made() {
        let tree = Tree::new("lists");
        for path in ["zz one.txt", "notes\\zz two.pdf", "notes\\deep\\zz three.png", "zz folder\\other.txt"] {
            tree.file(path, "x");
        }
        for path in [".git\\zz a", "node_modules\\zz b", "build\\zz c.txt", "keep\\zz d.log", ".zz e", "built\\zz f"] {
            tree.file(path, "x");
        }
        tree.file("built\\CACHEDIR.TAG", cache_tag());
        tree.file(".gitignore", "build/\n*.log\n");
        let test = tree.start(LATER);
        assert_eq!(test.names("zz"), ["zz folder", "zz one.txt", "zz three.png", "zz two.pdf"]);
        test.ask("zz", FileKind::Folders);
        assert_eq!(test.until(|_, complete| complete), ["zz folder"]);
        assert!(test.names("built").is_empty());
        assert_eq!(test.names("notes zz"), ["zz three.png", "zz two.pdf"]);
    }

    #[test]
    fn leaves_out_hidden_files_and_the_owners_choice() {
        let tree = Tree::new("hidden");
        let hidden = tree.file("zz hidden.txt", "x");
        tree.file("zz seen.txt", "x");
        tree.file("private\\zz secret.txt", "x");
        let set = std::process::Command::new("attrib").args(["+h", &hidden]).status().unwrap();
        assert!(set.success());
        let scope = Scope { left_out: vec![tree.at("PRIVATE")], ..tree.scope() };
        assert_eq!(tree.start_in(scope, LATER).names("zz"), ["zz seen.txt"]);
    }

    #[test]
    fn survives_strange_names_and_does_not_follow_links() {
        let tree = Tree::new("strange");
        let deep = ["a folder with quite a long name"; 12].join("\\");
        tree.file(&format!("{deep}\\zz long.txt"), "x");
        tree.file("zz 😀.txt", "x");
        tree.file("ملفات\\zz تقرير.txt", "x");
        let broken: Vec<u16> = "zz ".encode_utf16().chain([0xd800, 0x41]).collect();
        let broken = PathBuf::from(tree.at("")).join(std::ffi::OsString::from_wide(&broken));
        std::fs::create_dir(&broken).unwrap();
        std::fs::write(broken.join("zz inside"), "x").unwrap();
        let link = tree.at("zz link");
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J", &link, &tree.at("")]).output().unwrap();
        assert!(made.status.success());
        let test = tree.start(LATER);
        let names = test.names("zz");
        assert_eq!(names, ["zz link", "zz long.txt", "zz تقرير.txt", "zz \u{fffd}A", "zz 😀.txt"]);
        assert_eq!(test.names("تقرير"), ["zz تقرير.txt"]);
        std::fs::remove_dir(link).unwrap();
    }

    #[test]
    fn hears_about_changes() {
        let tree = Tree::new("changes");
        let old = tree.file("work\\zz old.txt", "x");
        tree.file("work\\zz stays.txt", "x");
        let test = tree.start(LATER);
        assert_eq!(test.names("zz"), ["zz old.txt", "zz stays.txt"]);
        tree.file("fresh\\below\\zz new.txt", "x");
        std::fs::remove_file(old).unwrap();
        assert_eq!(test.until(|names, _| names.len() == 2 && names[0] == "zz new.txt"), ["zz new.txt", "zz stays.txt"]);
        test.finder.rest();
        std::fs::rename(tree.at("work"), tree.at("moved")).unwrap();
        tree.file("moved\\zz more.txt", "x");
        std::thread::sleep(Duration::from_millis(400));
        test.ask("moved zz", FileKind::All);
        assert_eq!(test.until(|names, _| names.len() == 2), ["zz more.txt", "zz stays.txt"]);
        assert!(test.names("work").is_empty());
    }

    #[test]
    fn follows_new_rules() {
        let tree = Tree::new("rules");
        tree.file("project\\out\\zz made.txt", "x");
        tree.file("project\\zz source.txt", "x");
        tree.file("cache\\zz kept.txt", "x");
        let test = tree.start(LATER);
        assert_eq!(test.names("zz").len(), 3);
        tree.file("project\\.gitignore", "out/\n");
        test.until(|names, _| names == ["zz kept.txt", "zz source.txt"]);
        tree.file("cache\\CACHEDIR.TAG", cache_tag());
        test.until(|names, _| names == ["zz source.txt"]);
        std::fs::remove_file(tree.at("project\\.gitignore")).unwrap();
        test.until(|names, _| names == ["zz made.txt", "zz source.txt"]);
    }

    #[test]
    fn a_build_makes_no_work() {
        let tree = Tree::new("build");
        tree.file("node_modules\\first", "x");
        tree.file("target\\CACHEDIR.TAG", cache_tag());
        tree.file("project\\.gitignore", "/obj\n");
        tree.file("project\\obj\\first", "x");
        tree.file("zz one", "x");
        let test = tree.start(LATER);
        assert_eq!(test.names("zz"), ["zz one"]);
        std::thread::sleep(Duration::from_millis(600));
        test.finder.rest();
        lock(&test.finder.shared.changes).folders.clear();
        for at in 0..400 {
            for folder in ["node_modules\\pack", "target\\debug\\deps", "project\\obj\\x64"] {
                tree.file(&format!("{folder}{}\\{at}", at % 20), "x");
            }
        }
        std::thread::sleep(Duration::from_millis(900));
        let changes = lock(&test.finder.shared.changes);
        assert!(!changes.lost && changes.folders.is_empty(), "{:?}", changes.folders);
    }

    #[test]
    fn many_changes_make_a_new_list() {
        let tree = Tree::new("many");
        tree.file("zz one", "x");
        let test = tree.start(LATER);
        assert_eq!(test.names("zz"), ["zz one"]);
        test.finder.rest();
        lock(&test.finder.shared.changes).lose();
        tree.file("there\\zz two", "x");
        test.ask("zz", FileKind::All);
        test.until(|names, complete| complete && names == ["zz one", "zz two"]);
        wait_for("no new list", || !lock(&test.finder.shared.changes).lost);
    }

    #[test]
    fn keeps_the_list_in_a_file() {
        let tree = Tree::new("keeps");
        tree.file("zz one", "x");
        let test = tree.start(SOON);
        test.names("zz");
        assert!(!tree.list().exists());
        test.finder.rest();
        wait_for("the list was not written", || tree.list().exists());
        drop(test);
        tree.file("zz two", "x");
        let test = tree.start(SOON);
        test.ask("zz", FileKind::All);
        let first = test.until(|_, _| true);
        assert_eq!(first[0], "zz one");
        if first.len() == 1 {
            test.until(|names, complete| complete && names.len() == 2);
        }
        drop(test);
        let left: Vec<_> = std::fs::read_dir(tree.data()).unwrap().map(|file| file.unwrap().file_name()).collect();
        assert_eq!(left, ["files.dat"]);
    }

    #[test]
    fn a_change_after_the_memory_went_back_is_found() {
        let tree = Tree::new("after");
        tree.file("work\\zz one", "x");
        let test = tree.start(SOON);
        test.names("zz");
        test.finder.rest();
        wait_for("the list was not written", || tree.list().exists());
        tree.file("work\\zz two", "x");
        std::thread::sleep(Duration::from_millis(500));
        for _ in 0..2 {
            test.ask("zz", FileKind::All);
            test.until(|names, complete| complete && names.len() == 2);
            test.finder.rest();
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    #[test]
    fn a_damaged_file_is_thrown_away() {
        let tree = Tree::new("damaged");
        tree.file("zz one", "x");
        let test = tree.start(SOON);
        test.names("zz");
        test.finder.rest();
        wait_for("the list was not written", || tree.list().exists());
        drop(test);
        let good = std::fs::read(tree.list()).unwrap();
        let mut turned = good.clone();
        *turned.last_mut().unwrap() ^= 0xff;
        for bad in [&good[..good.len() / 2], &[], b"nonsense", &turned] {
            std::fs::write(tree.list(), bad).unwrap();
            let test = tree.start(LATER);
            assert_eq!(test.names("zz"), ["zz one"]);
        }
    }

    #[test]
    fn lists_by_itself_and_gives_the_memory_back() {
        let tree = Tree::new("itself");
        tree.file("zz one", "x");
        let test = tree.start(Times { first: Duration::from_millis(50), ..SOON });
        wait_for("nothing was listed", || tree.list().exists());
        assert!(test.answers.try_recv().is_err());
        assert_eq!(test.names("zz"), ["zz one"]);
    }

    #[test]
    fn changes_the_folders() {
        let tree = Tree::new("scope");
        tree.file("one\\zz a", "x");
        tree.file("two\\zz b", "x");
        let test = tree.start(LATER);
        assert_eq!(test.names("zz"), ["zz a", "zz b"]);
        let left_out = Scope { left_out: vec![tree.at("one")], ..tree.scope() };
        test.finder.change(left_out);
        test.until(|names, _| names == ["zz b"]);
        test.finder.change(tree.scope());
        test.until(|names, complete| complete && names == ["zz a", "zz b"]);
        test.finder.change(Scope { roots: vec![tree.at("one").into()], left_out: Vec::new() });
        test.until(|names, complete| complete && names == ["zz a"]);
        tree.file("one\\zz c", "x");
        test.until(|names, _| names == ["zz a", "zz c"]);
    }

    #[test]
    fn ends_quickly_and_writes_nothing_more() {
        let tree = Tree::new("ends");
        for at in 0..3_000 {
            tree.file(&format!("{}\\zz {at}", at % 300), "x");
        }
        for wait in [0, 5, 20, 60, 200] {
            let test = tree.start(Times { first: Duration::ZERO, rest: Duration::from_millis(20), again: AGAIN });
            test.ask("zz", FileKind::All);
            test.finder.look(tree.at("1"), 64);
            test.finder.rest();
            std::thread::sleep(Duration::from_millis(wait));
            let started = Instant::now();
            drop(test);
            assert!(started.elapsed() < Duration::from_millis(200), "{:?}", started.elapsed());
            let _ = std::fs::remove_file(tree.list());
            std::thread::sleep(Duration::from_millis(60));
            assert_eq!(std::fs::read_dir(tree.data()).unwrap().count(), 0);
        }
    }

    #[test]
    fn does_not_hold_folders() {
        let tree = Tree::new("holds");
        tree.file("a\\b\\zz one", "x");
        let test = tree.start(LATER);
        test.names("zz");
        std::fs::rename(tree.at("a"), tree.at("c")).unwrap();
        std::fs::remove_dir_all(tree.at("c")).unwrap();
        std::fs::rename(tree.at(""), tree.0.join("other")).unwrap();
        std::fs::remove_dir_all(tree.0.join("other")).unwrap();
    }

    #[test]
    fn lists_a_typed_folder() {
        let tree = Tree::new("typed");
        tree.file("b.txt", "x");
        tree.file("report.txt", "x");
        tree.file("rest\\x", "x");
        tree.file("node_modules\\pack\\zz", "x");
        let test = tree.start(LATER);
        let whole = tree.at("") + "\\";
        assert_eq!(test.names(&whole), ["b.txt", "node_modules", "report.txt", "rest"]);
        assert_eq!(test.names(&whole.replace('\\', "/")).len(), 4);
        test.ask(&(whole.clone() + "re"), FileKind::All);
        assert_eq!(test.until(|_, complete| complete), ["report.txt", "rest"]);
        assert_eq!(test.names(&(whole.clone() + "node_modules\\")), ["pack"]);
        assert!(test.names(&(whole + "not there\\")).is_empty());
        assert!(test.names("\\\\server\\sha").is_empty());
    }

    fn bitmap(width: u32, height: u32) -> Vec<u8> {
        let size = width * height * 4;
        let mut file = b"BM".to_vec();
        for number in [54 + size, 0, 54, 40, width, height, 1 | 32 << 16, 0, size, 0, 0, 0, 0] {
            file.extend(number.to_le_bytes());
        }
        file.resize((54 + size) as usize, 200);
        file
    }

    #[test]
    fn looks_into_files() {
        let tree = Tree::new("looks");
        let test = tree.start(LATER);
        let text = |name: &str, bytes: &[u8]| match test.look(&tree.file(name, bytes)).1 {
            Look::Text(text) => Some(text),
            Look::None => None,
            Look::Picture(_) => panic!("a picture"),
        };
        assert_eq!(text("a.txt", "héllo 😀".as_bytes()).unwrap(), "héllo 😀");
        assert_eq!(text("b.txt", b"\xff\xfeh\0i\0").unwrap(), "hi");
        assert_eq!(text("c.txt", b"\xfe\xff\0h\0i").unwrap(), "hi");
        assert_eq!(text("d.txt", b"\xef\xbb\xbfhi").unwrap(), "hi");
        assert!(text("e.txt", b"caf\xe9 au lait").unwrap().starts_with("caf"));
        assert_eq!(text("f.txt", b"MZ\0\x01\x02"), None);
        assert_eq!(text("g.txt", b""), None);
        assert_eq!(text("broken.png", b"not a picture"), None);
        let long = "é".repeat(4_000);
        assert_eq!(text("h.txt", format!("x{long}").as_bytes()).unwrap().chars().count(), 2_048);

        let (facts, look) = test.look(&tree.file("i.bmp", bitmap(200, 100)));
        assert_eq!(facts.size, Some(80_054));
        assert!((now() - facts.made).abs() < 60 && (now() - facts.changed).abs() < 60);
        let Look::Picture(still) = look else { panic!("no picture") };
        assert_eq!((still.width, still.height), (64, 32));

        tree.file("folder\\one", "x");
        tree.file("folder\\two\\three", "x");
        assert_eq!(test.look(&tree.at("folder")).0.size, Some(2));
        assert_eq!(test.look(&tree.at("not there")).0, Facts::default());
    }

    #[test]
    fn only_the_newest_preview_comes() {
        let tree = Tree::new("newest");
        let files: Vec<String> = (0..40).map(|at| tree.file(&format!("{at}.txt"), "hello")).collect();
        let test = tree.start(LATER);
        for file in &files {
            test.finder.look(file.clone(), 64);
        }
        let last = test.look(&files[39]);
        assert!(matches!(last.1, Look::Text(_)));
    }

    #[test]
    fn a_cloud_file_is_never_opened() {
        let tree = Tree::new("cloud");
        let file = tree.file("away.txt", "hello");
        let wide = to_wide(&file);
        unsafe {
            windows::Win32::Storage::FileSystem::SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_ATTRIBUTE_OFFLINE)
        }
        .unwrap();
        let (facts, look) = tree.start(LATER).look(&file);
        assert_eq!(facts.size, Some(5));
        assert!(matches!(look, Look::None));
        assert!(first_bytes(&file, 5).is_none());
        assert!(whole_size(&file).is_none());
        for mark in [FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS] {
            assert!(in_cloud(mark.0 | FILE_ATTRIBUTE_SYSTEM.0));
        }
    }

    /// Only the check is called here, never the deleting itself.
    #[test]
    fn refuses_to_recycle_what_is_needed() {
        let home = home().unwrap();
        let windows = root_name(Path::new(&std::env::var("SystemRoot").unwrap()));
        for path in [
            "C:\\",
            "C:",
            "C:\\Users",
            "",
            "file.txt",
            "\\\\server\\share\\file.txt",
            "\\\\?\\C:\\file.txt",
            &home,
            &home.to_uppercase(),
            &windows,
            &format!("{windows}\\System32\\drivers"),
            &format!("{home}\\..\\..\\Windows"),
            &std::env::var("ProgramFiles").unwrap(),
            &std::env::var("ProgramData").unwrap(),
            "C:\\$Recycle.Bin\\x",
        ] {
            assert!(may_recycle(path).is_err(), "{path}");
        }
        let tree = Tree::new("recycle");
        let file = tree.file("one.txt", "x");
        assert_eq!(may_recycle(&file).unwrap().0, file);
        assert!(may_recycle(&(file + ".")).is_err());
        tree.file("folder\\two.txt", "four");
        assert_eq!(whole_size(&tree.at("folder")), Some(4));
        let link = tree.at("link");
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J", &link, &windows]).output().unwrap();
        assert!(made.status.success());
        let refused = may_recycle(&tree.at("link\\System32")).is_err();
        std::fs::remove_dir(link).unwrap();
        assert!(refused);
    }

    #[test]
    fn says_when_a_file_is_gone() {
        let gone = Tree::new("gone").at("not there.txt");
        for done in [open(&gone), open_with(&gone), copy_file(&gone)] {
            assert_eq!(done.unwrap_err().to_string(), GONE);
        }
    }

    #[test]
    fn chooses_the_folders() {
        let whole = scope(&["C:\\x".to_string()]);
        let home = PathBuf::from(home().unwrap());
        assert!(whole.roots.iter().any(|root| home.starts_with(root)));
        assert_eq!(whole.left_out, ["C:\\x"]);
        assert_ne!(mark(&whole), mark(&scope(&[])));
        assert_eq!(mark(&whole), mark(&scope(&["c:\\X".to_string()])));
    }

    #[test]
    fn reads_only_whole_names_from_windows() {
        let mut names = Vec::new();
        let mut block = Vec::new();
        for number in [16u32, 1, 4, u32::from_le_bytes([b'a', 0, b'b', 0]), 0, 1, 400, 0] {
            block.extend(number.to_le_bytes());
        }
        each_name(&block, |name| names.push(String::from_utf16_lossy(name)));
        assert_eq!(names, ["ab"]);
        for cut in 0..block.len() {
            each_name(&block[..cut], |_| {});
        }
    }

    /// Lists the owner's folder and prints only counts, times and memory.
    #[test]
    #[ignore]
    fn measures_the_owners_folder() {
        fn memory() -> f64 {
            use windows::Win32::System::ProcessStatus::*;
            let mut about = PROCESS_MEMORY_COUNTERS_EX::default();
            let size = size_of_val(&about) as u32;
            let to = &mut about as *mut _ as *mut PROCESS_MEMORY_COUNTERS;
            unsafe { K32GetProcessMemoryInfo(windows::Win32::System::Threading::GetCurrentProcess(), to, size) }.unwrap();
            about.PrivateUsage as f64 / 1048576.0
        }
        fn processor() -> f64 {
            let mut times = [FILETIME::default(); 4];
            let [a, b, c, d] = &mut times;
            let me = unsafe { windows::Win32::System::Threading::GetCurrentProcess() };
            unsafe { windows::Win32::System::Threading::GetProcessTimes(me, a, b, c, d) }.unwrap();
            times[2..].iter().map(|time| f64::from(time.dwLowDateTime) / 10_000.0).sum()
        }
        let tree = Tree::new("measure");
        let made_up = std::env::var("RUTOVA_MADE_UP").is_ok();
        for at in 0..if made_up { 30_000 } else { 0 } {
            tree.file(&format!("part {}\\folder {}\\a report {at}.txt", at % 30, at % 3_000), "");
        }
        let scope = if made_up { tree.scope() } else { scope(&[]) };
        println!("before: {:.1} MB", memory());
        let started = Instant::now();
        let test = tree.start_in(scope.clone(), Times { rest: Duration::from_secs(1), again: Duration::from_secs(120), ..LATER });
        std::thread::sleep(Duration::from_millis(300));
        println!("started: {:.1} MB", memory());
        let started = started + Duration::from_millis(300);
        test.ask("a", FileKind::All);
        test.until(|names, complete| {
            println!("{} names after {:?}", names.len(), started.elapsed());
            complete
        });
        println!("whole list: {:?}, {:.1} MB", started.elapsed(), memory());
        for text in ["r", "report", "report notes 12", "", "config pdf"] {
            let started = Instant::now();
            test.names(text);
            println!("{} letters: {:?}", text.len(), started.elapsed());
        }
        test.finder.rest();
        wait_for("not written", || tree.list().exists());
        std::thread::sleep(Duration::from_secs(3));
        println!("file: {:.1} MB, at rest: {:.1} MB", tree.list().metadata().unwrap().len() as f64 / 1048576.0, memory());
        let before = processor();
        std::thread::sleep(Duration::from_secs(30));
        println!("processor in 30 s of rest: {:.0} ms", processor() - before);
        for _ in 0..3 {
            let started = Instant::now();
            test.names("report");
            println!("first answer after rest: {:?}, {:.1} MB", started.elapsed(), memory());
            test.finder.rest();
            std::thread::sleep(Duration::from_secs(4));
            println!("at rest: {:.1} MB", memory());
        }
        let bytes = std::fs::read(tree.list()).unwrap();
        let started = Instant::now();
        let (index, _) = FileIndex::read(&bytes, mark(&scope)).unwrap();
        println!("read: {:?}, {} entries", started.elapsed(), index.len());
        let started = Instant::now();
        drop(test);
        println!("dropped in {:?}", started.elapsed());
    }

    /// Changes the real clipboard.
    #[test]
    #[ignore]
    fn copies_a_file() {
        let tree = Tree::new("clipboard");
        copy_file(&tree.file("one.txt", "x")).unwrap();
    }

    /// Uses the real Recycle Bin.
    #[test]
    #[ignore]
    fn recycles_a_file() {
        let tree = Tree::new("bin");
        let file = tree.file("rutova test.txt", "x");
        recycle(&file).unwrap();
        assert!(!Path::new(&file).exists());
    }
}
