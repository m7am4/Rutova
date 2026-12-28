//! Auto quit on this PC:

use crate::apps::{app_item, Com};
use rutova_core::search::idle::{Clock, Seen};
use rutova_win::strings::from_buffer;
use rutova_win::OwnedHandle;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use windows::core::{Interface, BOOL, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Media::Audio::{
    eCapture, eRender, AudioSessionStateActive, EDataFlow, IAudioSessionControl2, IAudioSessionManager2,
    IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::Shell::IShellItem2;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumChildWindows, EnumWindows, GetAncestor, GetClassNameW, GetForegroundWindow, GetMessageW,
    GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, KillTimer, PeekMessageW,
    PostMessageW, PostThreadMessageW, SetTimer, EVENT_SYSTEM_FOREGROUND, GA_ROOT, GWL_EXSTYLE, GW_OWNER, MSG,
    PM_NOREMOVE, WINEVENT_OUTOFCONTEXT, WM_APP, WM_CLOSE, WM_QUIT, WM_TIMER, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

const NEW_RULES: u32 = WM_APP + 1;
const NEW_FRONT: u32 = WM_APP + 2;

// ---- Which program an app is ----

#[derive(Debug, Clone, PartialEq)]
enum Target {
    Store(String),
    Program(String),
    Below(String),
}

fn file_name(program: &str) -> &str {
    program.rsplit('\\').next().unwrap_or(program)
}

/// Programs that run many different things:
fn is_shared(program: &str) -> bool {
    let name = file_name(program);
    let name = name.strip_suffix(".exe").unwrap_or(name);
    matches!(name, "java" | "javaw" | "node" | "electron" | "pwsh" | "bash" | "mintty" | "wscript" | "steam")
        || name.starts_with("python")
}

fn is_ours_or_windows(program: &str) -> bool {
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase() + "\\";
    program.starts_with(&windows) || file_name(program).starts_with("rutova")
}

fn target_of(name: &str, path: Option<&str>) -> Option<Target> {
    let Some(path) = path else {
        return name.contains('!').then(|| Target::Store(name.to_lowercase()));
    };
    let path = path.to_lowercase();
    if !path.ends_with(".exe") || is_shared(&path) || is_ours_or_windows(&path) {
        return None;
    }
    match path.strip_suffix("\\update.exe") {
        Some(folder) => Some(Target::Below(format!("{folder}\\"))),
        None => Some(Target::Program(path)),
    }
}

/// Whether this app can be told apart from others, so that it alone is closed.
pub fn can_quit(id: &str, path: Option<&str>) -> bool {
    id.strip_prefix("app:").is_some_and(|name| target_of(name, path).is_some())
}

impl Target {
    fn is(&self, about: &About) -> bool {
        if about.program.is_empty() || is_ours_or_windows(&about.program) {
            return false;
        }
        match self {
            Self::Store(name) => about.store.as_ref() == Some(name),
            Self::Program(path) => about.program == *path,
            Self::Below(folder) => about.program.starts_with(folder.as_str()),
        }
    }
}

/// `id` is "app:" and the name in Windows' own list of apps.
fn find(id: &str) -> Option<Target> {
    let name = id.strip_prefix("app:")?;
    let path = app_item(name).ok().and_then(|item| unsafe {
        let text = item.cast::<IShellItem2>().ok()?.GetString(&PKEY_Link_TargetParsingPath).ok()?;
        let path = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const c_void));
        path.filter(|path| !path.is_empty())
    });
    let itself = (name.get(1..3) == Some(":\\")).then(|| name.to_string());
    target_of(name, path.or(itself).as_deref())
}

// ---- What is open ----

/// A process:
#[derive(Debug, Clone, Default, PartialEq)]
struct About {
    program: String,
    store: Option<String>,
}

fn about(process: u32) -> About {
    let open = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) };
    let Some(open) = open.ok().and_then(OwnedHandle::new) else { return About::default() };
    let (mut path, mut name) = (vec![0u16; 4096], [0u16; 260]);
    let (mut long, mut short) = (path.len() as u32, name.len() as u32);
    unsafe {
        if QueryFullProcessImageNameW(open.get(), PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut long).is_err() {
            return About::default();
        }
        let store = GetApplicationUserModelId(open.get(), &mut short, Some(PWSTR(name.as_mut_ptr()))).is_ok();
        About {
            program: String::from_utf16_lossy(&path[..long as usize]).to_lowercase(),
            store: store.then(|| from_buffer(&name).to_lowercase()),
        }
    }
}

/// Each process is asked once per look.
#[derive(Default)]
struct Processes(HashMap<u32, About>);

impl Processes {
    fn get(&mut self, process: u32) -> &About {
        self.0.entry(process).or_insert_with(|| about(process))
    }
}

unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    (*(list.0 as *mut Vec<HWND>)).push(window);
    BOOL(1)
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

/// The process behind a window.
fn real_process(window: HWND, processes: &mut Processes) -> u32 {
    let process = process_of(window);
    if file_name(&processes.get(process).program) != "applicationframehost.exe" {
        return process;
    }
    let mut children: Vec<HWND> = Vec::new();
    let list = LPARAM(&mut children as *mut Vec<HWND> as isize);
    let _ = unsafe { EnumChildWindows(Some(window), Some(collect), list) };
    children.into_iter().map(process_of).find(|one| *one != 0 && *one != process).unwrap_or(0)
}

fn class_of(window: HWND) -> String {
    let mut name = [0u16; 256];
    unsafe { GetClassNameW(window, &mut name) };
    from_buffer(&name)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Role {
    Main,
    Question,
    Other,
}

/// What a window looks like, to decide its role.
#[derive(Debug, Clone, Copy, Default)]
struct Look {
    owned: bool,
    enabled: bool,
    dialog: bool,
    tool: bool,
    passive: bool,
}

fn role(look: Look) -> Role {
    match look {
        Look { passive: true, .. } => Role::Other,
        Look { dialog: true, .. } => Role::Question,
        Look { owned: true, enabled, .. } => if enabled { Role::Question } else { Role::Other },
        Look { tool: true, .. } => Role::Other,
        Look { enabled: false, .. } => Role::Question,
        _ => Role::Main,
    }
}

fn role_of(window: HWND) -> Role {
    unsafe {
        let (mut cloaked, mut place) = (0u32, RECT::default());
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut c_void, 4);
        let _ = GetWindowRect(window, &mut place);
        if !IsWindowVisible(window).as_bool() || cloaked != 0 || place.right <= place.left || place.bottom <= place.top {
            return Role::Other;
        }
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        let on_taskbar = style & WS_EX_APPWINDOW.0 != 0;
        role(Look {
            owned: GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid()),
            enabled: IsWindowEnabled(window).as_bool(),
            dialog: class_of(window) == "#32770",
            tool: style & WS_EX_TOOLWINDOW.0 != 0,
            passive: style & (WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0) != 0 && !on_taskbar,
        })
    }
}

/// Processes with sound on their way in one direction, and those that started them.
fn heard(way: EDataFlow, parents: &mut Option<HashMap<u32, u32>>) -> Option<BTreeSet<u32>> {
    let mut found = BTreeSet::new();
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let devices = all.EnumAudioEndpoints(way, DEVICE_STATE_ACTIVE).ok()?;
        for at in 0..devices.GetCount().ok()? {
            let Ok(device) = devices.Item(at) else { continue };
            let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { continue };
            let Ok(sessions) = manager.GetSessionEnumerator() else { continue };
            for at in 0..sessions.GetCount().unwrap_or(0) {
                let Ok(session) = sessions.GetSession(at) else { continue };
                if session.GetState() != Ok(AudioSessionStateActive) {
                    continue;
                }
                let process = session.cast::<IAudioSessionControl2>().and_then(|more| more.GetProcessId());
                let mut process = process.unwrap_or(0);
                for _ in 0..8 {
                    if process == 0 || !found.insert(process) {
                        break;
                    }
                    process = parents.get_or_insert_with(started_by).get(&process).copied().unwrap_or(0);
                }
            }
        }
    }
    Some(found)
}

/// Each process and the one that started it.
fn started_by() -> HashMap<u32, u32> {
    let mut all = HashMap::new();
    let list = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    let Some(list) = list.ok().and_then(OwnedHandle::new) else { return all };
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut more = unsafe { Process32FirstW(list.get(), &mut entry) }.is_ok();
    while more {
        all.insert(entry.th32ProcessID, entry.th32ParentProcessID);
        more = unsafe { Process32NextW(list.get(), &mut entry) }.is_ok();
    }
    all
}

// ---- The thread ----

/// How often it looks, and how fast its clock runs.
#[derive(Clone, Copy)]
struct Pace {
    look_ms: u32,
    speed: u64,
}

const PACE: Pace = Pace { look_ms: 30_000, speed: 1 };

type Tell = Arc<Mutex<Box<dyn Fn(String) + Send>>>;

struct Worker {
    clock: Clock,
    targets: Vec<(String, Target)>,
    front: Vec<String>,
    pace: Pace,
    timer: usize,
    stop: Arc<AtomicBool>,
    tell: Tell,
}

impl Worker {
    /// Seconds in which the PC was awake:
    fn now(&self) -> u64 {
        let mut ticks = 0;
        let _ = unsafe { QueryUnbiasedInterruptTime(&mut ticks) };
        ticks * self.pace.speed / 10_000_000
    }

    fn change(&mut self, rules: BTreeMap<String, u32>) {
        self.targets.retain(|(id, _)| rules.contains_key(id));
        for id in rules.keys() {
            if !self.targets.iter().any(|(known, _)| known == id) {
                self.targets.extend(find(id).map(|target| (id.clone(), target)));
            }
        }
        self.clock.change(rules);
    }

    fn ids(&self, about: &About) -> Vec<String> {
        self.targets.iter().filter(|(_, target)| target.is(about)).map(|(id, _)| id.clone()).collect()
    }

    fn front_ids(&self, processes: &mut Processes) -> Vec<String> {
        let front = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) };
        if front.is_invalid() {
            return Vec::new();
        }
        let process = real_process(front, processes);
        self.ids(processes.get(process))
    }

    /// Another window came to the front:
    fn new_front(&mut self) {
        let now = self.now();
        let front = self.front_ids(&mut Processes::default());
        let last = std::mem::replace(&mut self.front, front);
        for id in last.iter().chain(&self.front) {
            self.clock.used(id, now);
        }
        if !self.front.is_empty() {
            self.keep_looking(true);
        }
    }

    fn keep_looking(&mut self, on: bool) {
        if on && self.timer == 0 {
            self.timer = unsafe { SetTimer(None, 0, self.pace.look_ms, None) };
        } else if !on && self.timer != 0 {
            let _ = unsafe { KillTimer(None, self.timer) };
            self.timer = 0;
        }
    }

    fn look(&mut self) {
        let mut processes = Processes::default();
        let own = unsafe { GetCurrentProcessId() };
        let mut windows: Vec<HWND> = Vec::new();
        let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut windows as *mut Vec<HWND> as isize)) };
        let mut open: BTreeMap<String, Seen> = BTreeMap::new();
        let mut mains: BTreeMap<String, Vec<(HWND, u32)>> = BTreeMap::new();
        for window in windows {
            if !unsafe { IsWindowVisible(window) }.as_bool() || process_of(window) == own {
                continue;
            }
            let process = real_process(window, &mut processes);
            let ids = self.ids(processes.get(process));
            if ids.is_empty() {
                continue;
            }
            let role = role_of(window);
            for id in ids {
                match role {
                    Role::Main => {
                        open.entry(id.clone()).or_default().closable = true;
                        mains.entry(id).or_default().push((window, process_of(window)));
                    }
                    Role::Question => open.entry(id).or_default().asks = true,
                    Role::Other => {}
                }
            }
        }
        self.keep_looking(!open.is_empty());
        if !open.is_empty() {
            let mut parents = None;
            let (Some(sound), Some(microphone)) = (heard(eRender, &mut parents), heard(eCapture, &mut parents)) else {
                return;
            };
            for id in self.front_ids(&mut processes) {
                open.entry(id).or_default().front = true;
            }
            for (list, is_sound) in [(sound, true), (microphone, false)] {
                for process in list {
                    for id in self.ids(processes.get(process)) {
                        if let Some(seen) = open.get_mut(&id) {
                            *(if is_sound { &mut seen.sound } else { &mut seen.microphone }) = true;
                        }
                    }
                }
            }
        }
        let now = self.now();
        for id in self.clock.look(&open, now) {
            self.quit(&id, mains.get(&id).map_or(&[], Vec::as_slice));
        }
    }

    fn quit(&self, id: &str, windows: &[(HWND, u32)]) {
        if self.stop.load(Ordering::SeqCst) || self.front_ids(&mut Processes::default()).iter().any(|one| one == id) {
            return;
        }
        let mut asked = false;
        for (window, process) in windows {
            if process_of(*window) == *process && role_of(*window) == Role::Main {
                asked |= unsafe { PostMessageW(Some(*window), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok();
            }
        }
        if asked {
            self.tell.lock().unwrap_or_else(PoisonError::into_inner)(id.to_string());
        }
    }
}

unsafe extern "system" fn on_front(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    let _ = PostThreadMessageW(GetCurrentThreadId(), NEW_FRONT, WPARAM(0), LPARAM(0));
}

fn work(mut worker: Worker, rules: Receiver<BTreeMap<String, u32>>, ready: impl FnOnce(u32)) {
    let mut message = MSG::default();
    let _com = Com::new();
    let front = unsafe {
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        let event = EVENT_SYSTEM_FOREGROUND;
        SetWinEventHook(event, event, None, Some(on_front), 0, 0, WINEVENT_OUTOFCONTEXT)
    };
    ready(unsafe { GetCurrentThreadId() });
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 && !worker.stop.load(Ordering::SeqCst) {
        match message.message {
            NEW_RULES if message.hwnd.is_invalid() => {
                if let Some(rules) = rules.try_iter().last() {
                    worker.change(rules);
                    worker.new_front();
                    worker.look();
                }
            }
            NEW_FRONT if message.hwnd.is_invalid() => worker.new_front(),
            WM_TIMER if message.hwnd.is_invalid() => worker.look(),
            _ => {
                unsafe { DispatchMessageW(&message) };
            }
        }
    }
    worker.keep_looking(false);
    if !front.is_invalid() {
        let _ = unsafe { UnhookWinEvent(front) };
    }
}

struct Thread {
    id: u32,
    rules: Sender<BTreeMap<String, u32>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Thread {
    /// Does not wait:
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

/// Quits apps that were not used for a while, for as long as this lives.
pub struct Idle {
    thread: Mutex<Option<Thread>>,
    tell: Tell,
    pace: Pace,
}

impl Idle {
    /// Ids as in `apps.rs`, with minutes.
    pub fn start(rules: BTreeMap<String, u32>, tell: impl Fn(String) + Send + 'static) -> Self {
        Self::with(PACE, rules, tell)
    }

    fn with(pace: Pace, rules: BTreeMap<String, u32>, tell: impl Fn(String) + Send + 'static) -> Self {
        let idle = Self { thread: Mutex::new(None), tell: Arc::new(Mutex::new(Box::new(tell))), pace };
        idle.change(rules);
        idle
    }

    /// Takes the place of all rules.
    pub fn change(&self, mut rules: BTreeMap<String, u32>) {
        rules.retain(|_, minutes| *minutes > 0);
        let mut thread = self.thread.lock().unwrap_or_else(PoisonError::into_inner);
        if rules.is_empty() {
            *thread = None;
            return;
        }
        if thread.is_none() {
            *thread = self.new_thread();
        }
        if let Some(thread) = &*thread {
            let _ = thread.rules.send(rules);
            let _ = unsafe { PostThreadMessageW(thread.id, NEW_RULES, WPARAM(0), LPARAM(0)) };
        }
    }

    fn new_thread(&self) -> Option<Thread> {
        let (send, ready) = sync_channel(1);
        let (rules, new_rules) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (stop_too, tell, pace) = (stop.clone(), self.tell.clone(), self.pace);
        std::thread::Builder::new()
            .name("rutova-idle".into())
            .spawn(move || {
                let (clock, targets, front) = (Clock::default(), Vec::new(), Vec::new());
                let worker = Worker { clock, targets, front, pace, timer: 0, stop: stop_too, tell };
                work(worker, new_rules, |id| {
                    let _ = send.send(id);
                });
            })
            .ok()?;
        Some(Thread { id: ready.recv().ok()?, rules, stop })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command};
    use std::time::{Duration, Instant};
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{COLORREF, LRESULT};
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_LOOP, SND_MEMORY, SND_NODEFAULT};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, PostQuitMessage, RegisterClassW, SetLayeredWindowAttributes,
        ShowWindow, LWA_ALPHA, SW_SHOWNOACTIVATE, WM_DESTROY, WNDCLASSW, WS_EX_LAYERED, WS_OVERLAPPEDWINDOW, WS_POPUP,
    };

    #[test]
    fn apps_become_programs() {
        let program = |path: &str| target_of("x", Some(path));
        assert_eq!(program("C:\\Apps\\One.exe"), Some(Target::Program("c:\\apps\\one.exe".into())));
        assert_eq!(program("C:\\D\\Update.exe"), Some(Target::Below("c:\\d\\".into())));
        assert_eq!(target_of("A.B_1234567890123!App", None), Some(Target::Store("a.b_1234567890123!app".into())));
        let windows = std::env::var("SystemRoot").unwrap();
        for never in [
            "C:\\Apps\\Rutova.exe",
            "C:\\Apps\\RutovaSearch.exe",
            "C:\\P\\python3.13.exe",
            "C:\\J\\bin\\javaw.exe",
            "C:\\Apps\\page.html",
            &format!("{windows}\\explorer.exe"),
        ] {
            assert_eq!(program(never), None, "{never}");
        }
        assert_eq!(target_of("Microsoft.Windows.Explorer", None), None);
        assert_eq!(find("app:C:\\Apps\\One.exe"), program("C:\\Apps\\One.exe"));
        assert_eq!((find("C:\\Apps\\One.exe"), find("app:"), find("app:é!")), (None, None, Some(Target::Store("é!".into()))));
    }

    #[test]
    fn targets_find_their_processes() {
        let is = |program: &str, store: Option<&str>| About { program: program.into(), store: store.map(String::from) };
        let below = Target::Below("c:\\d\\".into());
        assert!(below.is(&is("c:\\d\\app-1.0\\d.exe", None)) && !below.is(&is("c:\\d2\\d.exe", None)));
        let store = Target::Store("a!b".into());
        assert!(store.is(&is("c:\\x.exe", Some("a!b"))) && !store.is(&is("c:\\x.exe", None)));
        let windows = std::env::var("SystemRoot").unwrap().to_lowercase();
        assert!(!store.is(&is(&format!("{windows}\\settings.exe"), Some("a!b"))));
        assert!(!below.is(&About::default()));
    }

    #[test]
    fn windows_have_roles() {
        let main = Look { enabled: true, ..Look::default() };
        assert_eq!(role(main), Role::Main);
        assert_eq!(role(Look { enabled: false, ..main }), Role::Question);
        assert_eq!(role(Look { owned: true, ..main }), Role::Question);
        assert_eq!(role(Look { dialog: true, ..main }), Role::Question);
        assert_eq!(role(Look { tool: true, ..main }), Role::Other);
        assert_eq!(role(Look { owned: true, passive: true, ..main }), Role::Other);
        assert_eq!(role(Look { owned: true, enabled: false, ..main }), Role::Other);
    }

    #[test]
    fn processes_are_known() {
        let own = unsafe { GetCurrentProcessId() };
        assert!(about(own).program.ends_with(".exe") && about(own).store.is_none());
        assert!(started_by().get(&own).is_some_and(|parent| *parent != 0));
        let _com = Com::new();
        println!("sound {:?}, microphone {:?}", heard(eRender, &mut None), heard(eCapture, &mut None));
    }

    #[test]
    fn no_rules_need_no_thread() {
        let idle = Idle::start(BTreeMap::from([("app:x".into(), 0)]), |_| {});
        assert!(idle.thread.lock().unwrap().is_none());
        idle.change(BTreeMap::from([("app:C:\\nothing here\\x.exe".into(), 5)]));
        let stop = idle.thread.lock().unwrap().as_ref().unwrap().stop.clone();
        idle.change(BTreeMap::new());
        assert!(idle.thread.lock().unwrap().is_none() && stop.load(Ordering::SeqCst));
    }

    // ---- With windows of an own program ----

    const LOG: &str = "IDLE_TEST_LOG";
    const MODE: &str = "IDLE_TEST_MODE";

    fn mode() -> String {
        std::env::var(MODE).unwrap_or_default()
    }

    unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match message {
            WM_CLOSE => {
                let log = std::env::var(LOG).unwrap();
                let before = std::fs::read_to_string(&log).unwrap_or_default();
                let _ = std::fs::write(&log, before + "x");
                if mode() == "stubborn" {
                    return LRESULT(0);
                }
                let _ = DestroyWindow(window);
                LRESULT(0)
            }
            WM_DESTROY if GetWindow(window, GW_OWNER).is_err() => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(window, message, w, l),
        }
    }

    /// A tenth of a second of silence.
    fn silence() -> Vec<u8> {
        let mut wave = b"RIFF\x44\x03\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\x20\x03\0\0".to_vec();
        wave.resize(wave.len() + 800, 0x80);
        wave
    }

    /// Not a test:
    #[test]
    #[ignore = "only for live_auto_quit"]
    fn small_app() {
        if std::env::var(LOG).is_err() {
            return;
        }
        let (ends, wave) = (Instant::now() + Duration::from_secs(25), silence());
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(procedure), lpszClassName: w!("IdleTest"), ..Default::default() };
            RegisterClassW(&class);
            let make = |style, owner: Option<HWND>, side| {
                let more = WS_EX_LAYERED | WS_EX_APPWINDOW;
                let window =
                    CreateWindowExW(more, w!("IdleTest"), w!("Idle test"), style, 100, 100, side, side, owner, None, None, None)
                        .unwrap();
                SetLayeredWindowAttributes(window, COLORREF(0), 1, LWA_ALPHA).unwrap();
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                window
            };
            let main = make(WS_OVERLAPPEDWINDOW, None, 200);
            let question = (mode() == "asks").then(|| make(WS_POPUP, Some(main), 50));
            if mode() == "sound" {
                let what = SND_MEMORY | SND_LOOP | SND_ASYNC | SND_NODEFAULT;
                assert!(PlaySoundW(PCWSTR(wave.as_ptr() as *const u16), None, what).as_bool());
            }
            let quiet = Instant::now() + Duration::from_secs(5);
            let mut over = false;
            SetTimer(None, 0, 100, None);
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 && Instant::now() < ends {
                DispatchMessageW(&message);
                if !over && Instant::now() > quiet {
                    over = true;
                    let _ = question.map(|window| DestroyWindow(window));
                    let _ = PlaySoundW(None, None, Default::default());
                }
            }
        }
    }

    struct SmallApp {
        child: Child,
        program: PathBuf,
        log: PathBuf,
    }

    impl SmallApp {
        fn new(folder: &Path, mode: &str) -> Self {
            let (program, log) = (folder.join(format!("idle {mode}.exe")), folder.join(format!("{mode}.txt")));
            std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
            let child = Command::new(&program)
                .args(["--ignored", "--exact", "idle::tests::small_app"])
                .env(MODE, mode)
                .env(LOG, &log)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            Self { child, program, log }
        }

        fn id(&self) -> String {
            format!("app:{}", self.program.display())
        }

        fn asked(&self) -> usize {
            std::fs::read_to_string(&self.log).map_or(0, |log| log.len())
        }

        fn is_open(&mut self) -> bool {
            self.child.try_wait().unwrap().is_none()
        }
    }

    impl Drop for SmallApp {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    #[test]
    #[ignore = "opens windows for 15 seconds"]
    fn live_auto_quit() {
        let folder = std::env::temp_dir().join(format!("idle test {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut plain = SmallApp::new(&folder, "plain");
        let mut free = SmallApp::new(&folder, "free");
        let mut stubborn = SmallApp::new(&folder, "stubborn");
        let mut asks = SmallApp::new(&folder, "asks");
        let mut sound = SmallApp::new(&folder, "sound");
        std::thread::sleep(Duration::from_millis(800));
        let rules = [&plain, &stubborn, &asks, &sound].map(|app| (app.id(), 1)).into_iter().collect();
        let (send, told) = channel();
        let idle = Idle::with(Pace { look_ms: 200, speed: 30 }, rules, move |id| {
            let _ = send.send(id);
        });
        std::thread::sleep(Duration::from_millis(1_000));
        assert!(plain.is_open() && plain.asked() == 0, "too early");
        std::thread::sleep(Duration::from_millis(2_200));
        assert_eq!((plain.is_open(), plain.asked()), (false, 1));
        assert_eq!((stubborn.is_open(), stubborn.asked()), (true, 1));
        assert_eq!((asks.is_open(), asks.asked()), (true, 0));
        assert_eq!((sound.is_open(), sound.asked()), (true, 0));
        std::thread::sleep(Duration::from_millis(7_000));
        assert_eq!((asks.is_open(), asks.asked()), (false, 1));
        assert_eq!((sound.is_open(), sound.asked()), (false, 1));
        assert_eq!((stubborn.is_open(), stubborn.asked()), (true, 1), "asked once only");
        assert_eq!((free.is_open(), free.asked()), (true, 0), "it has no rule");
        let mut ids: Vec<String> = told.try_iter().collect();
        ids.sort();
        let mut expected = [&plain, &stubborn, &asks, &sound].map(SmallApp::id);
        expected.sort();
        assert_eq!(ids, expected);
        drop(idle);
        drop((plain, free, stubborn, asks, sound));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
