//! A running focus session:

use crate::access::Reader;
use crate::look;
use rutova_core::search::clips::program_name;
use rutova_core::search::focus::{long_text, site, time_text, Blocked, Plan, Rooms, Session, Step};
use rutova_core::search::tiles::{short_name, Area};
use rutova_core::{Error, Json, Result};
use rutova_draw::{Canvas, Rect};
use rutova_win::fileio::{read_json, remove_file, write_json};
use rutova_win::strings::{from_buffer, to_wide};
use rutova_win::OwnedHandle;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{w, Interface, BOOL, BSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::{FILETIME, HWND, LPARAM, LRESULT, POINT, RECT, SYSTEMTIME, WPARAM};
use windows::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWINDOWATTRIBUTE,
    DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetDC, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MonitorFromWindow, ReleaseDC,
    ValidateRect, HDC, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, PAINTSTRUCT,
};
use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_SYNC};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime;
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationElement, IUIAutomationValuePattern, SetWinEventHook,
    TreeScope_Children, UIA_AutomationIdPropertyId, UIA_ClassNamePropertyId, UIA_ControlTypePropertyId,
    UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_ValuePatternId, UnhookWinEvent, HWINEVENTHOOK,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, ReleaseCapture, SendInput, SetCapture, TrackMouseEvent, INPUT, INPUT_0,
    INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, TME_LEAVE,
    TRACKMOUSEEVENT, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LEFT, VK_LWIN, VK_MENU, VK_RETURN, VK_RIGHT,
    VK_RWIN, VK_SHIFT, VK_SPACE, VK_T, VK_TAB,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumChildWindows, GetAncestor, GetClassNameW, GetClientRect,
    GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowLongW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, KillTimer, LoadCursorW, PostMessageW,
    RegisterClassW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    ShowWindowAsync, EVENT_OBJECT_FOCUS, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE, EVENT_SYSTEM_FOREGROUND,
    GA_ROOT, GA_ROOTOWNER, GWLP_USERDATA, GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST, IDC_ARROW, MA_NOACTIVATE,
    SWP_NOACTIVATE, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOWNOACTIVATE, WINDOW_EX_STYLE, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_ENDSESSION, WM_ERASEBKGND, WM_GETOBJECT, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_PAINT, WM_POWERBROADCAST, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_EX_APPWINDOW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const CLASS: PCWSTR = w!("RutovaFocus");
const SESSION_FILE: &str = "search-focus-session.json";
const BAR_FILE: &str = "search-focus-bar.json";

const SEEN: u32 = WM_APP + 1;
const ANSWERS: u32 = WM_APP + 2;
const SAY: u32 = WM_APP + 3;
const MOUSE_LEFT: u32 = 0x02A3;
const GOES_TO_SLEEP: usize = 4;

const TICK: usize = 1;
const LOOK: usize = 2;
const READ: usize = 3;

const SAVE_EVERY: Duration = Duration::from_secs(60);
const CALM: Duration = Duration::from_millis(1_000);

pub enum Told {
    Changed,
    Edit,
    Failed(String),
}

// ---- Clocks ----

/// Milliseconds the PC was awake.
fn awake_ms() -> i64 {
    let mut time = 0u64;
    let _ = unsafe { QueryUnbiasedInterruptTime(&mut time) };
    (time / 10_000) as i64
}

fn awake() -> i64 {
    awake_ms() / 1_000
}

fn date() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64)
}

/// The time of day in `seconds` from now, as the user's Windows writes it.
fn time_of_day(seconds: i64) -> String {
    let time = (date() + seconds.max(0) + 11_644_473_600) as u64 * 10_000_000;
    let time = FILETIME { dwLowDateTime: time as u32, dwHighDateTime: (time >> 32) as u32 };
    let (mut world, mut here) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let mut text = [0u16; 40];
    unsafe {
        let _ = FileTimeToSystemTime(&time, &mut world);
        let _ = SystemTimeToTzSpecificLocalTime(None, &world, &mut here);
        GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(&here), PCWSTR::null(), Some(&mut text));
    }
    from_buffer(&text)
}

// ---- Which windows are left alone ----

const UNTOUCHED: [&str; 45] = [
    "searchhost.exe",
    "searchapp.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "shellhost.exe",
    "textinputhost.exe",
    "peopleexperiencehost.exe",
    "sihost.exe",
    "dwm.exe",
    "ctfmon.exe",
    "pickerhost.exe",
    "openwith.exe",
    "werfault.exe",
    "gamebar.exe",
    "taskmgr.exe",
    "lockapp.exe",
    "logonui.exe",
    "winlogon.exe",
    "csrss.exe",
    "consent.exe",
    "credentialuibroker.exe",
    "credwiz.exe",
    "useraccountbroker.exe",
    "useraccountcontrolsettings.exe",
    "microsoft.aad.brokerplugin.exe",
    "sechealthui.exe",
    "securityhealthhost.exe",
    "securityhealthsystray.exe",
    "smartscreen.exe",
    "msmpeng.exe",
    "narrator.exe",
    "nvda.exe",
    "nvda_uiaccess.exe",
    "nvda_noui.exe",
    "nvda_slave.exe",
    "jfw.exe",
    "fusion.exe",
    "zt.exe",
    "supernova.exe",
    "osk.exe",
    "tabtip.exe",
    "magnify.exe",
    "voiceaccess.exe",
    "livecaptions.exe",
    "atbroker.exe",
];

const FRAME_HOST: &str = "applicationframehost.exe";
const UNTOUCHED_STORE: [&str; 4] = [
    "microsoft.sechealthui_",
    "microsoft.windows.sechealthui_",
    "microsoft.aad.brokerplugin_",
    "microsoft.accountscontrol_",
];

const BROWSERS: [&str; 8] = [
    "chrome.exe",
    "msedge.exe",
    "brave.exe",
    "firefox.exe",
    "opera.exe",
    "opera_gx.exe",
    "vivaldi.exe",
    "arc.exe",
];

fn file_name(program: &str) -> String {
    program.rsplit('\\').next().unwrap_or(program).to_lowercase()
}

/// A program Windows does not name may be one of its security windows.
fn may_touch(program: &str, class: &str) -> bool {
    let name = file_name(program);
    let shell = [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "Windows.UI.Core.CoreWindow",
        "#32768",
        "Credential Dialog Xaml Host",
    ];
    !name.is_empty()
        && !name.starts_with("rutova")
        && !UNTOUCHED.contains(&name.as_str())
        && !shell.contains(&class)
        && (name != "explorer.exe" || ["CabinetWClass", "ExploreWClass"].contains(&class))
}

/// The app in front.
struct App {
    names: Vec<String>,
    title: String,
    browser: bool,
    tool: bool,
}

fn handle(window: isize) -> HWND {
    HWND(window as *mut c_void)
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

fn is_ours(window: HWND) -> bool {
    process_of(window) == unsafe { GetCurrentProcessId() }
}

fn open_process(process: u32) -> Option<OwnedHandle> {
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) }.ok().and_then(OwnedHandle::new)
}

fn program_of(process: u32) -> Option<String> {
    let mut path = vec![0u16; 4096];
    let mut length = path.len() as u32;
    let process = open_process(process)?;
    unsafe { QueryFullProcessImageNameW(process.get(), PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length) }
        .ok()?;
    Some(String::from_utf16_lossy(&path[..length as usize]))
}

fn store_id(process: u32) -> Option<String> {
    let process = open_process(process)?;
    let mut name = [0u16; 260];
    let mut length = name.len() as u32;
    let status = unsafe { GetApplicationUserModelId(process.get(), &mut length, Some(PWSTR(name.as_mut_ptr()))) };
    status.is_ok().then(|| from_buffer(&name)).filter(|name| !name.is_empty())
}

/// A web page that was installed as an app has only this id of its own.
fn window_id(window: HWND) -> Option<String> {
    let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(window) }.ok()?;
    let value = unsafe { store.GetValue(&PKEY_AppUserModel_ID) }.ok()?;
    Some(value.to_string()).filter(|id| !id.is_empty())
}

fn class_of(window: HWND) -> String {
    let mut name = [0u16; 128];
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..length.max(0) as usize])
}

unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    (*(list.0 as *mut Vec<HWND>)).push(window);
    BOOL(1)
}

/// "Discord" for its program, as the file itself says.
fn described(program: &str) -> Option<String> {
    let path = to_wide(program);
    let path = PCWSTR(path.as_ptr());
    unsafe {
        let size = GetFileVersionInfoSizeW(path, None);
        if size == 0 || size > 1 << 20 {
            return None;
        }
        let mut data = vec![0u64; size as usize / 8 + 1];
        GetFileVersionInfoW(path, None, size, data.as_mut_ptr().cast()).ok()?;
        let ask = |what: &str| {
            let what = to_wide(what);
            let (mut place, mut length) = (std::ptr::null_mut::<c_void>(), 0u32);
            let found = VerQueryValueW(data.as_ptr().cast(), PCWSTR(what.as_ptr()), &mut place, &mut length);
            (found.as_bool() && !place.is_null() && length > 0).then_some((place, length as usize))
        };
        let (place, length) = ask("\\VarFileInfo\\Translation")?;
        if length < 4 {
            return None;
        }
        let language = std::slice::from_raw_parts(place.cast::<u16>(), 2);
        let what = format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", language[0], language[1]);
        let (place, length) = ask(&what)?;
        let text = from_buffer(std::slice::from_raw_parts(place.cast::<u16>(), length));
        Some(text.trim().chars().take(60).collect::<String>()).filter(|text| !text.is_empty())
    }
}

/// None for a window that is never touched.
fn app_of(window: HWND) -> Option<App> {
    if window.is_invalid() || is_ours(window) || !unsafe { IsWindowVisible(window) }.as_bool() {
        return None;
    }
    let mut cloaked = 0u32;
    let known = unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut c_void, 4) };
    if known.is_ok() && cloaked != 0 {
        return None;
    }
    let process = process_of(window);
    let program = program_of(process)?;
    if !may_touch(&program, &class_of(window)) {
        return None;
    }
    let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32;
    let tool = style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 && style & WS_EX_APPWINDOW.0 == 0;
    let name = file_name(&program);
    if name == FRAME_HOST {
        let mut children: Vec<HWND> = Vec::new();
        unsafe {
            let _ = EnumChildWindows(Some(window), Some(collect), LPARAM(&mut children as *mut Vec<HWND> as isize));
        }
        let inside = children.into_iter().map(process_of).find(|inside| *inside != 0 && *inside != process)?;
        let id = store_id(inside)?;
        if UNTOUCHED_STORE.iter().any(|untouched| id.to_lowercase().starts_with(untouched)) {
            return None;
        }
        let mut title = [0u16; 60];
        unsafe { GetWindowTextW(window, &mut title) };
        let title = Some(from_buffer(&title)).filter(|title| !title.trim().is_empty());
        return Some(App { title: title.unwrap_or_else(|| short_name(&id)), names: vec![id], browser: false, tool });
    }
    let title = described(&program).unwrap_or_else(|| program_name(&program));
    let browser = BROWSERS.contains(&name.as_str());
    let names = [Some(program), store_id(process), window_id(window)].into_iter().flatten().collect();
    Some(App { names, title, browser, tool })
}

/// A dialog stands for the window it belongs to, when both are of one app.
fn whole(window: HWND) -> HWND {
    let (root, owner) = unsafe { (GetAncestor(window, GA_ROOT), GetAncestor(window, GA_ROOTOWNER)) };
    let owner_is_seen = !owner.is_invalid() && unsafe { IsWindowVisible(owner) }.as_bool();
    if owner_is_seen && process_of(owner) == process_of(window) {
        owner
    } else if root.is_invalid() {
        window
    } else {
        root
    }
}

// ---- The helper thread: it may wait for other apps, the panel may not ----

enum Job {
    Look { serial: u64, window: isize },
    Read { serial: u64, window: isize },
    Minimise { serial: u64, window: isize },
    Restore { window: isize },
    NewTab { window: isize },
}

#[derive(Clone, PartialEq)]
enum Page {
    Site(String, i32),
    NoSite,
    Typing,
    Unknown,
}

#[derive(Clone, Copy, PartialEq)]
enum Minimised {
    Yes,
    Refused,
    Left,
}

enum Answer {
    App { serial: u64, window: isize, app: Option<App> },
    Page { serial: u64, window: isize, page: Page },
    Minimised { serial: u64, window: isize, how: Minimised },
}

struct AddressBars {
    automation: Option<IUIAutomation2>,
    known: Option<(isize, IUIAutomationElement)>,
}

impl AddressBars {
    const ASK_MS: u32 = 300;
    const FIND: Duration = Duration::from_millis(1_500);
    const MOST: usize = 400;

    fn automation(&mut self) -> Option<IUIAutomation2> {
        if self.automation.is_none() {
            let made = unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) };
            let made: IUIAutomation2 = made.and_then(|one| one.cast()).ok()?;
            unsafe {
                made.SetConnectionTimeout(Self::ASK_MS).ok()?;
                made.SetTransactionTimeout(Self::ASK_MS).ok()?;
            }
            self.automation = Some(made);
        }
        self.automation.clone()
    }

    /// Goes through the browser's own controls.
    fn find(&mut self, window: isize) -> windows::core::Result<Option<IUIAutomationElement>> {
        let Some(automation) = self.automation() else { return Ok(None) };
        let until = Instant::now() + Self::FIND;
        let vivaldi = program_of(process_of(handle(window))).is_some_and(|program| file_name(&program) == "vivaldi.exe");
        let text = |text: windows::core::Result<BSTR>| text.unwrap_or_default().to_string().to_lowercase();
        unsafe {
            let wanted = automation.CreateCacheRequest()?;
            for property in [UIA_ControlTypePropertyId, UIA_ClassNamePropertyId, UIA_AutomationIdPropertyId] {
                wanted.AddProperty(property)?;
            }
            let all = automation.ControlViewCondition()?;
            let mut waiting = VecDeque::from([(automation.ElementFromHandle(handle(window))?, 0)]);
            let (mut seen, mut maybe) = (0, None);
            while let Some((parent, pages)) = waiting.pop_front() {
                if Instant::now() > until || seen > Self::MOST {
                    break;
                }
                let Ok(children) = parent.FindAllBuildCache(TreeScope_Children, &all, &wanted) else { continue };
                for at in 0..children.Length()? {
                    let child = children.GetElement(at)?;
                    seen += 1;
                    let kind = child.CachedControlType()?;
                    let (class, id) = (text(child.CachedClassName()), text(child.CachedAutomationId()));
                    if kind == UIA_EditControlTypeId {
                        if class.contains("omnibox") || class.contains("url") || id.contains("url") {
                            return Ok(Some(child));
                        }
                        if maybe.is_none() && pages == 0 && !class.contains("find") {
                            maybe = Some(child);
                        }
                        continue;
                    }
                    let is_page = kind == UIA_DocumentControlTypeId;
                    if !is_page || (vivaldi && pages == 0) {
                        waiting.push_back((child, pages + usize::from(is_page)));
                    }
                }
            }
            Ok(maybe)
        }
    }

    fn ask(bar: &IUIAutomationElement) -> windows::core::Result<Page> {
        unsafe {
            if bar.CurrentHasKeyboardFocus()?.as_bool() {
                return Ok(Page::Typing);
            }
            let value: IUIAutomationValuePattern = bar.GetCurrentPatternAs(UIA_ValuePatternId)?;
            let Some(site) = site(&value.CurrentValue()?.to_string()) else { return Ok(Page::NoSite) };
            Ok(Page::Site(site, bar.CurrentBoundingRectangle()?.bottom))
        }
    }

    fn page(&mut self, window: isize) -> Page {
        if let Some((known, bar)) = &self.known {
            if *known == window {
                if let Ok(page) = Self::ask(bar) {
                    return page;
                }
            }
        }
        self.known = self.find(window).ok().flatten().map(|bar| (window, bar));
        self.known.as_ref().and_then(|(_, bar)| Self::ask(bar).ok()).unwrap_or(Page::Unknown)
    }
}

fn wait_until(limit: Duration, done: impl Fn() -> bool) -> bool {
    let until = Instant::now() + limit;
    while !done() {
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

fn minimise(window: isize) -> Minimised {
    let window = handle(window);
    if whole(unsafe { GetForegroundWindow() }) != window {
        return Minimised::Left;
    }
    let small = || unsafe { IsIconic(window) }.as_bool();
    let asked = unsafe { ShowWindowAsync(window, SW_MINIMIZE) }.as_bool();
    if asked && wait_until(Duration::from_millis(600), small) {
        Minimised::Yes
    } else {
        Minimised::Refused
    }
}

/// Windows lets only the program of the last input put a window in front, so an empty one is made.
fn to_front(window: HWND) {
    let nothing = INPUT { r#type: INPUT_MOUSE, ..Default::default() };
    unsafe {
        SendInput(&[nothing], size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(window);
    }
}

/// A window that is still small cannot be in front, so one after the other.
fn restore(window: isize) {
    let window = handle(window);
    let _ = unsafe { ShowWindowAsync(window, SW_RESTORE) };
    if wait_until(Duration::from_millis(800), || !unsafe { IsIconic(window) }.as_bool()) {
        to_front(window);
    }
}

fn key(key: VIRTUAL_KEY, up: bool) -> INPUT {
    let scan = unsafe { MapVirtualKeyW(key.0 as u32, MAPVK_VK_TO_VSC) } as u16;
    let flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    let ki = KEYBDINPUT { wVk: key, wScan: scan, dwFlags: flags, ..Default::default() };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

/// The way out of a blocked page that loses nothing:
fn new_tab(window: isize) {
    let in_the_way = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN, VK_RETURN, VK_ESCAPE, VK_SPACE];
    let ready = || {
        handle(window) == unsafe { GetForegroundWindow() }
            && !in_the_way.iter().any(|key| unsafe { GetAsyncKeyState(key.0 as i32) < 0 })
    };
    if !wait_until(Duration::from_millis(800), ready) {
        return;
    }
    let keys = [key(VK_LCONTROL, false), key(VK_T, false), key(VK_T, true), key(VK_LCONTROL, true)];
    let sent = unsafe { SendInput(&keys, size_of::<INPUT>() as i32) } as usize;
    if sent > 0 && sent < keys.len() {
        unsafe { SendInput(&keys[2..], size_of::<INPUT>() as i32) };
    }
}

fn helper(hub: isize, newest: Arc<AtomicU64>, jobs: Receiver<Job>, answers: Sender<Answer>) {
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let mut bars = AddressBars { automation: None, known: None };
    let mut waiting = VecDeque::new();
    while let Ok(job) = jobs.recv() {
        waiting.push_back(job);
        while let Some(job) = waiting.pop_front() {
            waiting.extend(jobs.try_iter());
            let again = waiting.iter().any(|later| match (&job, later) {
                (Job::Look { .. }, Job::Look { .. }) => true,
                (Job::Read { window, .. }, Job::Read { window: other, .. }) => window == other,
                _ => false,
            });
            let wanted = |serial: u64| !again && serial == newest.load(SeqCst);
            let answer = match job {
                Job::Look { serial, window } if wanted(serial) => {
                    Answer::App { serial, window, app: app_of(handle(window)) }
                }
                Job::Read { serial, window } if wanted(serial) => {
                    Answer::Page { serial, window, page: bars.page(window) }
                }
                Job::Minimise { serial, window } if wanted(serial) => {
                    Answer::Minimised { serial, window, how: minimise(window) }
                }
                Job::Restore { window } => {
                    restore(window);
                    continue;
                }
                Job::NewTab { window } => {
                    new_tab(window);
                    continue;
                }
                _ => continue,
            };
            if answers.send(answer).is_ok() {
                let _ = unsafe { PostMessageW(Some(handle(hub)), ANSWERS, WPARAM(0), LPARAM(0)) };
            }
        }
    }
    drop(bars);
    if com {
        unsafe { CoUninitialize() };
    }
}

// ---- Hooks ----

thread_local! {
    static HUB: Cell<isize> = const { Cell::new(0) };
}

struct Hook(HWINEVENTHOOK);

impl Hook {
    fn new(first: u32, last: u32, process: u32) -> Option<Self> {
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let hook = unsafe { SetWinEventHook(first, last, None, Some(on_event), process, 0, flags) };
        (!hook.is_invalid()).then_some(Self(hook))
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}

unsafe extern "system" fn on_event(
    _: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if event != EVENT_OBJECT_FOCUS && (object != 0 || child != 0) {
        return;
    }
    let hub = HUB.get();
    if hub != 0 {
        let _ = PostMessageW(Some(handle(hub)), SEEN, WPARAM(event as usize), LPARAM(window.0 as isize));
    }
}

// ---- How it looks ----

const BAR_H: f32 = 48.0;
const BUTTON: f32 = 36.0;
const WORDS: [&str; 3] = ["Pause", "Finish", "Change"];

#[derive(Default)]
struct BarView {
    time: String,
    goal: String,
    paused: bool,
    hot: Option<usize>,
    pressed: Option<usize>,
}

struct BarPlan {
    size: (f32, f32),
    time: Rect,
    goal: Rect,
    buttons: [Rect; 3],
}

impl BarView {
    fn words(&self) -> &str {
        match self.hot {
            Some(0) if self.paused => "Go on",
            Some(at) => WORDS[at],
            None if self.paused => "Paused",
            None if self.goal.is_empty() => "Focus",
            None => &self.goal,
        }
    }

    /// The same for every second of a minute, so the bar does not wobble.
    fn plan(&self, c: &mut Canvas) -> BarPlan {
        let wide: String = self.time.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
        let time = c.text_width(&wide, 20.0, true).ceil() + 2.0;
        let goal = if self.goal.is_empty() { 0.0 } else { c.text_width(&self.goal, 14.0, false).ceil() + 2.0 };
        let time = Rect::new(18.0, 0.0, time, BAR_H);
        let goal = Rect::new(time.right() + 12.0, 0.0, goal.clamp(58.0, 240.0), BAR_H);
        let left = goal.right() + 10.0;
        let button = |at: usize| Rect::new(left + at as f32 * (BUTTON + 2.0), (BAR_H - BUTTON) / 2.0, BUTTON, BUTTON);
        let buttons = [button(0), button(1), button(2)];
        BarPlan { size: (buttons[2].right() + 6.0, BAR_H), time, goal, buttons }
    }

    fn draw(&self, c: &mut Canvas) {
        let (plan, colors) = (self.plan(c), look::now());
        c.fill(Rect::new(0.0, 0.0, plan.size.0 + 1.0, plan.size.1 + 1.0), colors.ground, 0.0);
        c.label(&self.time, plan.time, 20.0, if self.paused { colors.soft } else { colors.text }, true, false);
        c.label(self.words(), Rect::new(plan.goal.x, 13.0, plan.goal.w, 23.0), 14.0, colors.soft, false, false);
        let pause = if self.paused { '\u{E768}' } else { '\u{E769}' };
        for (at, (rect, sign)) in plan.buttons.into_iter().zip([pause, '\u{E73E}', '\u{E712}']).enumerate() {
            if self.hot == Some(at) {
                let strength = if self.pressed == Some(at) { 0.16 } else { 0.09 };
                c.fill_rgba(rect, colors.shine, strength, 6.0);
            }
            c.symbol(sign, rect, 16.0, colors.text);
        }
    }
}

const GO_BACK: usize = 0;
const SNOOZE: usize = 1;
const CARD: (f32, f32) = (440.0, 218.0);

#[derive(Default)]
struct BoxView {
    name: String,
    until: String,
    goal: String,
    snooze: u32,
    picked: usize,
    ring: bool,
    hot: Option<usize>,
    pressed: Option<usize>,
}

impl BoxView {
    fn label(&self, button: usize) -> String {
        if button == GO_BACK { "Go Back".into() } else { format!("Snooze {} min", self.snooze) }
    }

    fn spoken(&self) -> String {
        format!("{} {}. {}", self.name, self.until, self.label(self.picked))
    }

    /// The part in the middle where everything stands.
    fn middle(&self, size: (f32, f32)) -> Rect {
        let h = if self.goal.is_empty() { CARD.1 - 30.0 } else { CARD.1 };
        Rect::new(((size.0 - CARD.0) / 2.0).round(), ((size.1 - h) / 2.0).round(), CARD.0, h)
    }

    fn buttons(&self, size: (f32, f32)) -> [Rect; 2] {
        let middle = self.middle(size);
        let button = |at: f32| Rect::new(middle.x + 28.0 + at * 198.0, middle.bottom() - 72.0, 186.0, 44.0);
        [button(0.0), button(1.0)]
    }

    fn draw(&self, c: &mut Canvas, size: (f32, f32)) {
        let (colors, middle) = (look::now(), self.middle(size));
        c.fill(Rect::new(0.0, 0.0, size.0 + 1.0, size.1 + 1.0), colors.ground, 0.0);
        let line = |y: f32, h: f32| Rect::new(middle.x + 28.0, middle.y + y, middle.w - 56.0, h);
        c.label(&self.name, line(26.0, 36.0), 24.0, colors.text, true, true);
        c.label(&self.until, line(64.0, 26.0), 16.0, colors.soft, false, true);
        if !self.goal.is_empty() {
            c.label(&self.goal, line(98.0, 24.0), 15.0, colors.text, false, true);
        }
        for (at, rect) in self.buttons(size).into_iter().enumerate() {
            let (ground, ink) =
                if at == GO_BACK { (colors.main, colors.on_main) } else { (colors.button, colors.text) };
            c.fill(rect, ground, 8.0);
            if self.hot == Some(at) {
                let strength = if self.pressed == Some(at) { 0.2 } else { 0.1 };
                c.fill_rgba(rect, if at == GO_BACK { colors.on_main } else { colors.shine }, strength, 8.0);
            }
            if self.ring && self.picked == at {
                c.border(Rect::new(rect.x - 4.0, rect.y - 4.0, rect.w + 8.0, rect.h + 8.0), colors.text, 2.0, 11.0);
            }
            c.label(&self.label(at), rect, 15.0, ink, true, true);
        }
    }
}

// ---- Places ----

fn area(r: RECT) -> Area {
    Area::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

fn pixels(units: f32, dpi: u32) -> i32 {
    (units * dpi as f32 / 96.0).ceil() as i32
}

/// The display itself, its free part, and its scale.
fn display(monitor: HMONITOR) -> (Area, Area, u32) {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(monitor, &mut info) };
    (area(info.rcMonitor), area(info.rcWork), rutova_win::dpi::dpi_for_monitor(monitor).unwrap_or(96))
}

fn nearest(x: i32, y: i32) -> HMONITOR {
    unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) }
}

fn display_of(window: HWND) -> (Area, Area, u32) {
    display(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) })
}

/// Without the unseen edge that Windows adds.
fn seen_place(window: HWND) -> Option<Area> {
    let mut seen = RECT::default();
    let place = &mut seen as *mut RECT as *mut c_void;
    unsafe {
        if DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, place, size_of::<RECT>() as u32).is_err() {
            GetWindowRect(window, &mut seen).ok()?;
        }
    }
    Some(area(seen)).filter(|seen| seen.w > 0 && seen.h > 0)
}

/// The page part of a browser window:
fn cover(window: Area, work: Area, top: i32, dpi: u32) -> Area {
    let top = if top > 0 && top < window.h / 3 {
        top + pixels(6.0, dpi)
    } else {
        pixels(88.0, dpi).min(window.h / 3)
    };
    let (left, above) = (window.x.max(work.x), (window.y + top).max(work.y));
    let (w, h) = (window.right().min(work.right()) - left, window.bottom().min(work.bottom()) - above);
    Area::new(left, above, w.max(pixels(CARD.0, dpi)), h.max(pixels(CARD.1, dpi))).inside(work)
}

fn covers_a_display(window: HWND, on: Area) -> bool {
    if window.is_invalid() || is_ours(window) {
        return false;
    }
    let bounds = RECT { left: on.x, top: on.y, right: on.right(), bottom: on.bottom() };
    let seen = rutova_win::desktop::observe_foreground(window, bounds, unsafe { GetCurrentProcessId() });
    let title_bar = unsafe { GetWindowLongW(window, GWL_STYLE) } as u32 & WS_CAPTION.0 == WS_CAPTION.0;
    let only_big = seen.zoomed && title_bar && seen.monitor == seen.work;
    seen.valid && seen.fullscreen && !only_big && area(seen.monitor) == on
}

// ---- Windows of our own ----

struct Window {
    window: HWND,
    canvas: Canvas,
    dpi: u32,
}

impl Window {
    fn new(me: &Weak<RefCell<Inner>>, more: WINDOW_EX_STYLE) -> Result<Self> {
        let failed = |_| Error::new("The focus window could not be made");
        let module = unsafe { GetModuleHandleW(None) }.map_err(failed)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: module.into(),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        let window = unsafe {
            RegisterClassW(&class);
            let style = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | more;
            let name = w!("Focus");
            CreateWindowExW(style, CLASS, name, WS_POPUP, 0, 0, 10, 10, None, None, Some(module.into()), None)
        }
        .map_err(failed)?;
        unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, me.as_ptr() as isize) };
        let one = Self { window, canvas: Canvas::new(), dpi: 96 };
        one.recolor();
        Ok(one)
    }

    fn set<T>(&self, attribute: DWMWINDOWATTRIBUTE, value: T) {
        let _ = unsafe {
            DwmSetWindowAttribute(self.window, attribute, &value as *const T as _, size_of::<T>() as u32)
        };
    }

    fn corners(&self, how: DWM_WINDOW_CORNER_PREFERENCE) {
        self.set(DWMWA_WINDOW_CORNER_PREFERENCE, how);
    }

    fn recolor(&self) {
        let edge = look::now().edge;
        self.set(DWMWA_BORDER_COLOR, (edge & 0xFF) << 16 | (edge & 0xFF00) | (edge >> 16 & 0xFF));
        self.redraw(None);
    }

    fn redraw(&self, part: Option<Rect>) {
        let scale = self.dpi as f32 / 96.0;
        let part = part.map(|r| RECT {
            left: (r.x * scale).floor() as i32,
            top: (r.y * scale).floor() as i32,
            right: (r.right() * scale).ceil() as i32,
            bottom: (r.bottom() * scale).ceil() as i32,
        });
        let _ = unsafe { InvalidateRect(Some(self.window), part.as_ref().map(|part| part as *const RECT), false) };
    }

    fn put(&mut self, place: Area, dpi: u32) {
        let new = self.place().is_none_or(|old| (old.w, old.h) != (place.w, place.h)) || self.dpi != dpi;
        self.dpi = dpi;
        let (at, flags) = (Some(HWND_TOPMOST), SWP_NOACTIVATE);
        let _ = unsafe { SetWindowPos(self.window, at, place.x, place.y, place.w, place.h, flags) };
        if new {
            self.redraw(None);
        }
    }

    fn place(&self) -> Option<Area> {
        let mut at = RECT::default();
        unsafe { GetWindowRect(self.window, &mut at) }.ok().map(|_| area(at))
    }

    fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.window) }.as_bool()
    }

    fn call(&self, name: &str) {
        let name = to_wide(name);
        let _ = unsafe { SetWindowTextW(self.window, PCWSTR(name.as_ptr())) };
    }

    /// In units.
    fn size(&self) -> (f32, f32) {
        let mut area = RECT::default();
        let _ = unsafe { GetClientRect(self.window, &mut area) };
        (area.right as f32 * 96.0 / self.dpi as f32, area.bottom as f32 * 96.0 / self.dpi as f32)
    }

    fn point(&self, l: LPARAM) -> (f32, f32) {
        let part = |bits: isize| f32::from(bits as u16 as i16) * 96.0 / self.dpi as f32;
        (part(l.0), part(l.0 >> 16))
    }

    fn paint(&mut self, dc: HDC, part: RECT, draw: impl Fn(&mut Canvas)) {
        let mut all = RECT::default();
        if unsafe { GetClientRect(self.window, &mut all) }.is_err() {
            return;
        }
        for _ in 0..2 {
            if self.canvas.begin((all.right, all.bottom), part, self.dpi) {
                self.canvas.clip_pixels(part);
                draw(&mut self.canvas);
                self.canvas.unclip();
                if self.canvas.end() && self.canvas.show(dc, part) {
                    return;
                }
            }
        }
    }

    /// Shows it with its picture already there.
    fn show(&mut self, draw: impl Fn(&mut Canvas)) {
        let mut all = RECT::default();
        unsafe {
            let _ = ShowWindow(self.window, SW_SHOWNOACTIVATE);
            let _ = GetClientRect(self.window, &mut all);
            let dc = GetDC(Some(self.window));
            self.paint(dc, all, draw);
            ReleaseDC(Some(self.window), dc);
            let _ = ValidateRect(Some(self.window), None);
        }
    }

    fn hide(&mut self) {
        let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
        self.canvas.release_render_target();
    }

    /// Asks Windows to tell when the mouse goes away.
    fn track(&self) {
        let mut wish = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: self.window,
            dwHoverTime: 0,
        };
        let _ = unsafe { TrackMouseEvent(&mut wish) };
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.window);
        }
    }
}

// ---- The session with its windows ----

struct Shown {
    window: isize,
    what: Blocked,
    top: Option<i32>,
    small: bool,
    since: Instant,
    came_back: bool,
    left: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct Watched {
    window: isize,
    moves: bool,
    focus: bool,
}

/// All that exists only during a session.
struct Live {
    front: Option<Hook>,
    watching: Vec<Hook>,
    bar: Window,
    cover: Window,
    bar_view: BarView,
    box_view: BoxView,
    reader: Reader,
    shown: Option<Shown>,
    closing: Option<(isize, Blocked, String)>,
    watched: Option<Watched>,
    tries: u32,
    good: isize,
    drag: Option<(i32, i32)>,
    saved: Instant,
    jobs: Sender<Job>,
    answers: Receiver<Answer>,
    newest: Arc<AtomicU64>,
}

struct Inner {
    me: Weak<RefCell<Inner>>,
    folder: PathBuf,
    tell: Rc<dyn Fn(Told)>,
    said: Vec<Told>,
    session: Option<Session>,
    live: Option<Live>,
    snooze: u32,
    sound: bool,
    bar_at: Option<(i32, i32)>,
    save_failed: bool,
}

impl Live {
    fn new(me: &Weak<RefCell<Inner>>) -> Result<Self> {
        let bar = Window::new(me, WS_EX_NOACTIVATE)?;
        let cover = Window::new(me, WINDOW_EX_STYLE(0))?;
        bar.corners(DWMWCP_ROUND);
        let (jobs, waiting) = channel();
        let (found, answers) = channel();
        let newest = Arc::new(AtomicU64::new(0));
        let (hub, serial) = (bar.window.0 as isize, newest.clone());
        std::thread::Builder::new()
            .name("rutova-focus".into())
            .stack_size(512 * 1024)
            .spawn(move || helper(hub, serial, waiting, found))
            .map_err(|_| Error::new("The focus session could not be started"))?;
        HUB.set(hub);
        let reader = Reader::new(cover.window);
        Ok(Self {
            front: None,
            watching: Vec::new(),
            bar,
            cover,
            bar_view: BarView::default(),
            box_view: BoxView::default(),
            reader,
            shown: None,
            closing: None,
            watched: None,
            tries: 0,
            good: 0,
            drag: None,
            saved: Instant::now(),
            jobs,
            answers,
            newest,
        })
    }

    fn timer(&self, id: usize, ms: u32) {
        unsafe { SetTimer(Some(self.bar.window), id, ms, None) };
    }

    fn no_timer(&self, id: usize) {
        let _ = unsafe { KillTimer(Some(self.bar.window), id) };
    }

    fn unwatch(&mut self) {
        self.watching.clear();
        self.watched = None;
        self.tries = 0;
        self.no_timer(READ);
    }

    /// Hears when the title of the browser changes, which every new page does.
    fn watch(&mut self, window: isize, focus: bool) {
        let wanted = Watched { window, moves: self.shown.is_some(), focus };
        if self.watched == Some(wanted) {
            return;
        }
        self.watched = Some(wanted);
        self.watching.clear();
        let process = process_of(handle(window));
        let first = if wanted.moves { EVENT_OBJECT_LOCATIONCHANGE } else { EVENT_OBJECT_NAMECHANGE };
        self.watching.extend(Hook::new(first, EVENT_OBJECT_NAMECHANGE, process));
        if focus {
            self.watching.extend(Hook::new(EVENT_OBJECT_FOCUS, EVENT_OBJECT_FOCUS, process));
        }
    }

    fn watches(&self, window: isize) -> bool {
        self.watched.is_some_and(|watched| watched.window == window)
    }

    fn read(&self) {
        if let Some(watched) = self.watched {
            let _ = self.jobs.send(Job::Read { serial: self.newest.load(SeqCst), window: watched.window });
        }
    }

    /// Asks what is in front now.
    fn look(&mut self) {
        self.no_timer(LOOK);
        let front = unsafe { GetForegroundWindow() };
        if self.closing.is_some() || front.is_invalid() || front == self.cover.window {
            return;
        }
        if is_ours(front) {
            return self.hide_box();
        }
        let window = whole(front).0 as isize;
        if !self.watches(window) {
            self.unwatch();
        }
        let serial = self.newest.fetch_add(1, SeqCst) + 1;
        let _ = self.jobs.send(Job::Look { serial, window });
    }

    /// The box of an app has just come.
    fn calm(&self) -> bool {
        self.shown.as_ref().is_some_and(|shown| shown.top.is_none() && shown.since.elapsed() < CALM)
    }

    fn user_left(&mut self) {
        if let Some(shown) = &mut self.shown {
            shown.left = true;
        }
    }

    /// For another window that is fine.
    fn leave_box(&mut self) {
        if self.shown.as_ref().is_some_and(|shown| shown.top.is_some() || shown.left) {
            self.hide_box();
        }
    }

    fn hide_box(&mut self) {
        if self.shown.take().is_some() {
            self.cover.hide();
            self.reader.forget();
        }
    }

    fn put_box(&mut self) {
        let Some(shown) = &self.shown else { return };
        let window = handle(shown.window);
        let (_, work, dpi) = display_of(window);
        let place = match shown.top {
            Some(top) => {
                let Some(seen) = seen_place(window) else { return };
                cover(seen, work, top, dpi)
            }
            None => {
                let middle = self.box_view.middle((0.0, 0.0));
                let (w, h) = (pixels(middle.w, dpi).min(work.w), pixels(middle.h, dpi).min(work.h));
                Area::new(work.x + (work.w - w) / 2, work.y + (work.h - h) / 2, w, h)
            }
        };
        self.cover.put(place, dpi);
        if let Some(at) = self.bar.place().filter(|_| self.bar.visible()) {
            let dpi = self.bar.dpi;
            self.bar.put(at, dpi);
        }
    }

    fn show_box(&mut self, shown: Shown, view: BoxView) {
        let old = self.shown.as_mut().filter(|old| old.window == shown.window && old.what == shown.what);
        if let Some(old) = old {
            old.top = shown.top;
            return self.put_box();
        }
        self.cover.corners(if shown.top.is_some() { DWMWCP_DONOTROUND } else { DWMWCP_ROUND });
        self.cover.call(&format!("{} {}", view.name, view.until));
        (self.shown, self.box_view) = (Some(shown), view);
        self.put_box();
        let (view, size) = (&self.box_view, self.cover.size());
        self.cover.show(|c| view.draw(c, size));
        self.take_keys();
        self.reader.update("", self.box_view.spoken());
    }

    fn take_keys(&self) {
        to_front(self.cover.window);
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        HUB.set(0);
        self.newest.fetch_add(1, SeqCst);
    }
}

impl Inner {
    fn session_file(&self) -> PathBuf {
        self.folder.join(SESSION_FILE)
    }

    fn load(&mut self) {
        let path = self.session_file();
        if !path.exists() {
            return;
        }
        match read_json(&path, 512 * 1024).and_then(|value| Session::parse(&value, awake(), date())) {
            Ok(Some(session)) => {
                if let Err(error) = self.open(session) {
                    self.said.push(Told::Failed(error.to_string()));
                }
            }
            Ok(None) => {
                remove_file(&path);
            }
            Err(_) => {
                let _ = std::fs::rename(&path, self.folder.join("search-focus-session.bad.json"));
            }
        }
    }

    fn save(&mut self) {
        let Some(session) = &self.session else { return };
        let value = session.json(awake(), date());
        if let Some(live) = &mut self.live {
            live.saved = Instant::now();
        }
        let failed = write_json(&self.session_file(), &value).is_err();
        if failed && !self.save_failed {
            self.said.push(Told::Failed("The focus session could not be saved".into()));
        }
        self.save_failed = failed;
    }

    fn open(&mut self, session: Session) -> Result<()> {
        if self.live.is_none() {
            self.live = Some(Live::new(&self.me)?);
        }
        self.session = Some(session);
        self.again();
        Ok(())
    }

    /// Ends it and lets go of everything.
    fn close(&mut self) {
        self.live = None;
        self.session = None;
        remove_file(&self.session_file());
    }

    /// Call after a start, a change, a pause or the end of one.
    fn again(&mut self) {
        let Some((session, live)) = self.session.as_ref().zip(self.live.as_mut()) else { return };
        live.newest.fetch_add(1, SeqCst);
        live.closing = None;
        live.unwatch();
        live.hide_box();
        if session.paused() {
            live.no_timer(LOOK);
            live.front = None;
        } else {
            if live.front.is_none() {
                live.front = Hook::new(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, 0);
                if live.front.is_none() {
                    self.said.push(Told::Failed("Windows does not say which app is in front".into()));
                }
            }
            live.look();
        }
        self.refresh_bar(true);
        self.tick_later();
    }

    /// Right after the next full second.
    fn tick_later(&self) {
        if let Some(live) = &self.live {
            live.timer(TICK, (1_000 - awake_ms().rem_euclid(1_000)) as u32 + 15);
        }
    }

    fn tick(&mut self) {
        let Some((session, live)) = self.session.as_mut().zip(self.live.as_mut()) else { return };
        let was_paused = session.paused();
        match session.step(awake()) {
            Step::Over => {
                self.close();
                if self.sound {
                    let _ = std::thread::Builder::new().stack_size(256 * 1024).spawn(|| unsafe {
                        let _ = PlaySoundW(w!("Notification.Reminder"), None, SND_ALIAS | SND_SYNC);
                    });
                }
                self.said.push(Told::Changed);
                return;
            }
            Step::Again if was_paused => {
                self.again();
                self.save();
                self.said.push(Told::Changed);
                return;
            }
            Step::Again => live.look(),
            Step::Nothing => {}
        }
        let gone = |window: HWND| unsafe {
            !IsWindow(Some(window)).as_bool() || !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool()
        };
        if live.shown.as_ref().is_some_and(|shown| shown.top.is_some() && gone(handle(shown.window))) {
            live.hide_box();
            live.look();
        }
        let save = live.saved.elapsed() >= SAVE_EVERY;
        self.refresh_bar(false);
        if save {
            self.save();
        }
        self.tick_later();
    }

    // ----- The bar -----

    fn refresh_bar(&mut self, all: bool) {
        let Some((session, live)) = self.session.as_ref().zip(self.live.as_mut()) else { return };
        let now = awake();
        let time = match session.plan.minutes {
            Some(_) => time_text(session.left(now)),
            None => long_text(session.used(now)),
        };
        let resized = all || time.len() != live.bar_view.time.len();
        let changed = time != live.bar_view.time;
        live.bar_view.time = time;
        if resized {
            live.bar_view.goal = session.plan.goal.clone();
            live.bar_view.paused = session.paused();
            let state = if session.paused() { "paused" } else { "on" };
            live.bar.call(format!("Focus {state} {}", session.plan.goal).trim());
            self.place_bar();
        } else if changed && live.bar.visible() {
            let time = live.bar_view.plan(&mut live.bar.canvas).time;
            live.bar.redraw(Some(time));
        }
        let Some(live) = &mut self.live else { return };
        let on = display_of(live.bar.window).0;
        let hidden = rutova_win::desktop::exclusive_d3d_fullscreen_active()
            || covers_a_display(unsafe { GetForegroundWindow() }, on);
        if hidden && live.bar.visible() && live.drag.is_none() {
            live.bar.hide();
        } else if !hidden && !live.bar.visible() {
            let view = &live.bar_view;
            live.bar.show(|c| view.draw(c));
        }
    }

    /// Where the user put it, or bottom right on the main display.
    fn place_bar(&mut self) {
        let Some(live) = self.live.as_mut().filter(|live| live.drag.is_none()) else { return };
        let units = live.bar_view.plan(&mut live.bar.canvas).size;
        let monitor = match self.bar_at {
            Some((x, y)) => nearest(x, y),
            None => unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) },
        };
        let (_, work, dpi) = display(monitor);
        let (w, h, gap) = (pixels(units.0, dpi), pixels(units.1, dpi), pixels(16.0, dpi));
        let (x, y) = self.bar_at.unwrap_or((work.right() - w - gap, work.bottom() - h - gap));
        live.bar.put(Area::new(x, y, w, h).inside(work), dpi);
        live.bar.redraw(None);
    }

    fn drag_bar(&mut self) {
        let Some(live) = &mut self.live else { return };
        let Some((mut x, mut y)) = live.drag else { return };
        let mut mouse = POINT::default();
        if unsafe { GetCursorPos(&mut mouse) }.is_err() {
            return;
        }
        let dpi = display(nearest(mouse.x, mouse.y)).2;
        if dpi != live.bar.dpi {
            let scaled = |part: i32| (i64::from(part) * i64::from(dpi) / i64::from(live.bar.dpi)) as i32;
            (x, y) = (scaled(x), scaled(y));
            live.drag = Some((x, y));
        }
        let units = live.bar_view.plan(&mut live.bar.canvas).size;
        live.bar.put(Area::new(mouse.x - x, mouse.y - y, pixels(units.0, dpi), pixels(units.1, dpi)), dpi);
    }

    fn drop_bar(&mut self) {
        let Some(live) = &mut self.live else { return };
        if live.drag.take().is_none() {
            return;
        }
        if let Some(at) = live.bar.place() {
            let at = at.inside(display(nearest(at.x + at.w / 2, at.y + at.h / 2)).1);
            self.bar_at = Some((at.x, at.y));
            let mut value = Json::object();
            value.set("x", at.x);
            value.set("y", at.y);
            let _ = write_json(&self.folder.join(BAR_FILE), &value);
        }
        self.place_bar();
    }

    fn load_bar(&mut self) {
        let Ok(value) = read_json(&self.folder.join(BAR_FILE), 4_096) else { return };
        let part = |key: &str| value.num_field(key).filter(|n| n.abs() < 100_000.0).map(|n| n as i32);
        self.bar_at = part("x").zip(part("y"));
    }

    fn bar_button(&mut self, button: usize) {
        match button {
            0 if self.session.as_ref().is_some_and(Session::paused) => self.resume(),
            0 => self.pause(None),
            1 => self.close(),
            _ => return self.said.push(Told::Edit),
        }
        self.said.push(Told::Changed);
    }

    fn pause(&mut self, minutes: Option<u32>) {
        if let Some(session) = &mut self.session {
            session.pause(minutes, awake());
            self.again();
            self.save();
        }
    }

    fn resume(&mut self) {
        if let Some(session) = self.session.as_mut().filter(|session| session.paused()) {
            session.resume(awake());
            self.again();
            self.save();
        }
    }

    // ----- What is in front -----

    fn seen(&mut self, event: u32, window: isize) {
        let Some(live) = &mut self.live else { return };
        if self.session.as_ref().is_none_or(Session::paused) {
            return;
        }
        match event {
            EVENT_SYSTEM_FOREGROUND => {
                if live.calm() {
                    let shown = live.shown.as_mut().filter(|shown| !shown.came_back);
                    if let Some(shown) = shown {
                        shown.came_back = true;
                        live.take_keys();
                    }
                    live.timer(LOOK, CALM.as_millis() as u32);
                } else {
                    live.user_left();
                    live.look();
                }
                self.refresh_bar(false);
            }
            EVENT_OBJECT_LOCATIONCHANGE => {
                if live.shown.as_ref().is_some_and(|shown| shown.top.is_some() && shown.window == window) {
                    if unsafe { IsIconic(handle(window)) }.as_bool() { live.hide_box() } else { live.put_box() }
                }
            }
            EVENT_OBJECT_NAMECHANGE if live.watches(window) => {
                live.tries = 0;
                live.timer(READ, 150);
            }
            EVENT_OBJECT_FOCUS if live.watched.is_some() => live.timer(READ, 150),
            _ => {}
        }
    }

    fn answers(&mut self) {
        while let Some(answer) = self.live.as_ref().and_then(|live| live.answers.try_recv().ok()) {
            let newest = self.live.as_ref().map_or(0, |live| live.newest.load(SeqCst));
            match answer {
                Answer::App { serial, window, app } if serial == newest => self.app_known(window, app),
                Answer::Page { serial, window, page } if serial == newest => self.page_known(window, page),
                Answer::Minimised { serial, window, how } if serial == newest => self.minimised(window, how),
                _ => {}
            }
        }
    }

    fn app_known(&mut self, window: isize, app: Option<App>) {
        let Some((session, live)) = self.session.as_ref().zip(self.live.as_mut()) else { return };
        let Some(app) = app.filter(|app| !(session.plan.allow && app.tool)) else { return live.leave_box() };
        if let Some(what) = session.blocks_app(&app.names, app.browser, awake()) {
            live.unwatch();
            live.closing = Some((window, what, app.title));
            let _ = live.jobs.send(Job::Minimise { serial: live.newest.load(SeqCst), window });
            return;
        }
        if live.shown.as_ref().is_some_and(|shown| shown.window != window || shown.top.is_none()) {
            live.leave_box();
        }
        if app.browser && session.has_sites() {
            if !live.watches(window) {
                live.watch(window, false);
            }
            live.read();
        } else {
            live.good = window;
        }
    }

    fn view(&self, name: String) -> BoxView {
        let session = self.session.as_ref();
        let left = session.filter(|session| session.plan.minutes.is_some()).map(|session| session.left(awake()));
        let until = match left {
            Some(left) => format!("is blocked until {}", time_of_day(left)),
            None => "is blocked until you finish".into(),
        };
        let goal = session.map(|session| session.plan.goal.clone()).unwrap_or_default();
        BoxView { name, until, goal, snooze: self.snooze, ..Default::default() }
    }

    fn minimised(&mut self, window: isize, how: Minimised) {
        let Some(live) = &mut self.live else { return };
        let Some((_, what, title)) = live.closing.take().filter(|closing| closing.0 == window) else { return };
        if how == Minimised::Left {
            return live.look();
        }
        live.hide_box();
        let small = how == Minimised::Yes;
        let shown = Shown { window, what, top: None, small, since: Instant::now(), came_back: false, left: false };
        let view = self.view(title);
        let Some(live) = &mut self.live else { return };
        live.show_box(shown, view);
        live.timer(LOOK, CALM.as_millis() as u32);
    }

    fn page_known(&mut self, window: isize, page: Page) {
        let Some((session, live)) = self.session.as_ref().zip(self.live.as_mut()) else { return };
        if !live.watches(window) {
            return;
        }
        let what = match &page {
            Page::Site(site, _) => session.blocks_site(site, awake()),
            _ => None,
        };
        match page {
            Page::Site(_, bottom) if what.is_some() => {
                live.tries = 0;
                let front = unsafe { GetForegroundWindow() };
                if whole(front).0 as isize != window && front != live.cover.window {
                    return live.look();
                }
                let Some(what) = what else { return };
                let (Blocked::Site(name) | Blocked::App(name)) = &what;
                let top = Some(seen_place(handle(window)).map_or(0, |seen| bottom - seen.y));
                let view = self.view(name.clone());
                let shown = Shown { window, what, top, small: false, since: Instant::now(), came_back: false, left: false };
                let Some(live) = &mut self.live else { return };
                live.show_box(shown, view);
                live.watch(window, false);
            }
            Page::Site(..) | Page::NoSite => {
                live.tries = 0;
                live.good = window;
                live.hide_box();
                live.watch(window, false);
            }
            Page::Typing => {
                live.watch(window, true);
                if live.tries < 3 {
                    live.tries += 1;
                    live.timer(READ, 500 << live.tries);
                }
            }
            Page::Unknown if live.tries < 2 => {
                live.tries += 1;
                live.timer(READ, 500);
            }
            Page::Unknown => live.hide_box(),
        }
    }

    // ----- The box -----

    fn box_button(&mut self, button: usize) {
        let Some((session, live)) = self.session.as_mut().zip(self.live.as_mut()) else { return };
        let Some(shown) = live.shown.take() else { return };
        let window = handle(shown.window);
        if button == SNOOZE {
            session.snooze(shown.what, self.snooze, awake());
        }
        let front = |window: HWND| unsafe {
            let _ = SetForegroundWindow(window);
        };
        if shown.top.is_some() {
            front(window);
            if button == GO_BACK {
                let _ = live.jobs.send(Job::NewTab { window: shown.window });
            }
        } else if button == SNOOZE {
            if shown.small {
                let _ = live.jobs.send(Job::Restore { window: shown.window });
            } else {
                front(window);
            }
        } else {
            let good = handle(live.good);
            let there = unsafe { IsWindowVisible(good).as_bool() && !IsIconic(good).as_bool() };
            if there && live.good != shown.window {
                front(good);
            }
        }
        live.cover.hide();
        live.reader.forget();
        live.timer(LOOK, if shown.top.is_some() && button == GO_BACK { 1_200 } else { 300 });
    }

    /// True when the key was for the box.
    fn box_key(&mut self, key: VIRTUAL_KEY, up: bool, repeated: bool) -> bool {
        let Some(live) = self.live.as_mut().filter(|live| live.shown.is_some()) else { return false };
        let view = &mut live.box_view;
        match key {
            VK_TAB | VK_LEFT | VK_RIGHT if !up => {
                (view.picked, view.ring) = (1 - view.picked, true);
                live.cover.redraw(None);
                live.reader.update("", live.box_view.spoken());
            }
            VK_RETURN | VK_SPACE | VK_ESCAPE if !up => {
                if !repeated {
                    view.pressed = Some(if key == VK_ESCAPE { GO_BACK } else { view.picked });
                }
            }
            VK_RETURN | VK_SPACE | VK_ESCAPE => {
                if let Some(button) = view.pressed.take() {
                    self.box_button(button);
                }
            }
            _ => return false,
        }
        true
    }

    // ----- Messages -----

    fn mouse(&mut self, window: HWND, message: u32, l: LPARAM) {
        let Some(live) = &mut self.live else { return };
        let bar = window == live.bar.window;
        if bar && live.drag.is_some() {
            match message {
                WM_MOUSEMOVE => self.drag_bar(),
                WM_LBUTTONUP | WM_CAPTURECHANGED => {
                    self.drop_bar();
                    let _ = unsafe { ReleaseCapture() };
                }
                _ => {}
            }
            return;
        }
        if !bar && live.shown.is_none() {
            return;
        }
        let own = if bar { &live.bar } else { &live.cover };
        let ((x, y), size, scale) = (own.point(l), own.size(), own.dpi as f32 / 96.0);
        let buttons = if bar {
            live.bar_view.plan(&mut live.bar.canvas).buttons.to_vec()
        } else {
            live.box_view.buttons(size).to_vec()
        };
        let on = buttons.iter().position(|rect| rect.contains(x, y)).filter(|_| message != MOUSE_LEFT);
        let (hot, pressed) = if bar {
            (&mut live.bar_view.hot, &mut live.bar_view.pressed)
        } else {
            (&mut live.box_view.hot, &mut live.box_view.pressed)
        };
        let before = (*hot, *pressed);
        *hot = on;
        let mut clicked = None;
        match message {
            WM_LBUTTONDOWN => *pressed = on,
            WM_LBUTTONUP => clicked = pressed.take().filter(|pressed| on == Some(*pressed)),
            MOUSE_LEFT => *pressed = None,
            _ => {}
        }
        let changed = before != (*hot, *pressed);
        let own = if bar { &live.bar } else { &live.cover };
        if on.is_some() {
            own.track();
        }
        if changed {
            own.redraw(None);
        }
        if bar && message == WM_LBUTTONDOWN && on.is_none() {
            live.drag = Some(((x * scale) as i32, (y * scale) as i32));
            unsafe { SetCapture(live.bar.window) };
        }
        match clicked {
            Some(button) if bar => self.bar_button(button),
            Some(button) => self.box_button(button),
            None => {}
        }
    }

    fn paint(&mut self, window: HWND) {
        let Some(live) = &mut self.live else { return };
        let mut paint = PAINTSTRUCT::default();
        let dc = unsafe { BeginPaint(window, &mut paint) };
        if window == live.bar.window {
            let view = &live.bar_view;
            live.bar.paint(dc, paint.rcPaint, |c| view.draw(c));
        } else {
            let (view, size) = (&live.box_view, live.cover.size());
            live.cover.paint(dc, paint.rcPaint, |c| view.draw(c, size));
        }
        let _ = unsafe { EndPaint(window, &paint) };
    }

    /// None:
    fn message(&mut self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let live = self.live.as_mut()?;
        let bar = window == live.bar.window;
        match message {
            WM_PAINT => self.paint(window),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_MOUSEACTIVATE if bar => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_CAPTURECHANGED | MOUSE_LEFT => {
                self.mouse(window, message, l);
            }
            WM_KEYDOWN | WM_KEYUP if !bar => {
                let repeated = l.0 >> 30 & 1 == 1;
                if !self.box_key(VIRTUAL_KEY(w.0 as u16), message == WM_KEYUP, repeated) {
                    return None;
                }
            }
            WM_CLOSE if bar => {}
            WM_CLOSE => self.box_button(GO_BACK),
            WM_ACTIVATE if !bar => {
                live.box_view.pressed = None;
                if w.0 & 0xFFFF == 0 && live.shown.is_some() && !live.calm() {
                    live.user_left();
                    live.timer(LOOK, 100);
                }
                return None;
            }
            WM_GETOBJECT if !bar => return Some(live.reader.object(window, w, l)),
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED if bar => self.place_bar(),
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => live.put_box(),
            WM_ENDSESSION if bar => self.save(),
            WM_POWERBROADCAST if bar && w.0 == GOES_TO_SLEEP => {
                self.save();
                return Some(LRESULT(1));
            }
            WM_TIMER if bar && w.0 == TICK => self.tick(),
            WM_TIMER if bar && w.0 == LOOK => {
                live.no_timer(LOOK);
                if self.session.as_ref().is_some_and(|session| !session.paused()) {
                    live.look();
                }
            }
            WM_TIMER if bar && w.0 == READ => {
                live.no_timer(READ);
                live.read();
            }
            SEEN if bar => self.seen(w.0 as u32, l.0),
            ANSWERS if bar => self.answers(),
            SAY if bar => {}
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let place = GetWindowLongPtrW(window, GWLP_USERDATA) as *const RefCell<Inner>;
    if place.is_null() {
        return DefWindowProcW(window, message, w, l);
    }
    Rc::increment_strong_count(place);
    let inner = Rc::from_raw(place);
    let result = match inner.try_borrow_mut() {
        Ok(mut held) => {
            let result = held.message(window, message, w, l);
            let (said, tell) = (std::mem::take(&mut held.said), held.tell.clone());
            drop(held);
            said.into_iter().for_each(|news| tell(news));
            result
        }
        Err(_) if message == WM_PAINT => Some(LRESULT(0)),
        Err(_) => None,
    };
    drop(inner);
    result.unwrap_or_else(|| DefWindowProcW(window, message, w, l))
}

/// The running session, its bar and its box.
pub struct Guard {
    inner: Rc<RefCell<Inner>>,
    plan: Option<Plan>,
}

impl Guard {
    /// Goes on with a session that was running.
    pub fn new(folder: PathBuf, tell: impl Fn(Told) + 'static) -> Self {
        let tell: Rc<dyn Fn(Told)> = Rc::new(tell);
        let inner = Rc::new_cyclic(|me| {
            RefCell::new(Inner {
                me: me.clone(),
                folder,
                tell,
                said: Vec::new(),
                session: None,
                live: None,
                snooze: 5,
                sound: true,
                bar_at: None,
                save_failed: false,
            })
        });
        let mut guard = Self { inner, plan: None };
        guard.with(|inner| {
            inner.load_bar();
            inner.load();
        });
        guard
    }

    fn with<R>(&mut self, work: impl FnOnce(&mut Inner) -> R) -> R {
        let mut inner = self.inner.borrow_mut();
        let result = work(&mut inner);
        self.plan = inner.session.as_ref().map(|session| session.plan.clone());
        if let Some(live) = inner.live.as_ref().filter(|_| !inner.said.is_empty()) {
            let _ = unsafe { PostMessageW(Some(live.bar.window), SAY, WPARAM(0), LPARAM(0)) };
        }
        result
    }

    /// Ends a session that is already running.
    pub fn start(&mut self, plan: Plan, rooms: &Rooms) -> Result<()> {
        self.with(|inner| {
            inner.open(Session::new(plan, rooms, awake())?)?;
            inner.save();
            Ok(())
        })
    }

    pub fn change(&mut self, plan: Plan, rooms: &Rooms) -> Result<()> {
        self.with(|inner| {
            let session = inner.session.as_mut().ok_or_else(|| Error::new("No focus session is running"))?;
            session.change(plan, rooms, awake())?;
            inner.again();
            inner.save();
            Ok(())
        })
    }

    /// Without minutes it waits for `resume`.
    pub fn pause(&mut self, minutes: Option<u32>) {
        self.with(|inner| inner.pause(minutes));
    }

    pub fn resume(&mut self) {
        self.with(Inner::resume);
    }

    pub fn finish(&mut self) {
        self.with(Inner::close);
    }

    /// None when nothing runs.
    pub fn plan(&self) -> Option<&Plan> {
        self.plan.as_ref().filter(|_| self.inner.borrow().session.is_some())
    }

    pub fn paused(&self) -> bool {
        self.inner.borrow().session.as_ref().is_some_and(Session::paused)
    }

    pub fn options(&mut self, snooze: u32, sound: bool) {
        self.with(|inner| {
            (inner.snooze, inner.sound) = (snooze.clamp(1, 60), sound);
            if let Some(live) = inner.live.as_mut().filter(|live| live.shown.is_some()) {
                live.box_view.snooze = inner.snooze;
                live.cover.redraw(None);
            }
        });
    }

    /// Call after the colours changed.
    pub fn recolor(&mut self) {
        self.with(|inner| {
            if let Some(live) = &inner.live {
                live.bar.recolor();
                live.cover.recolor();
            }
        });
    }
}

impl Drop for Guard {
    /// The session file stays, so it goes on later.
    fn drop(&mut self) {
        if let Ok(mut inner) = self.inner.try_borrow_mut() {
            inner.save();
            inner.live = None;
            inner.session = None;
        }
    }
}

/// Draws a window of the session into a PNG file, without showing anything.
pub fn picture(kind: &str, file: &str, scale: u32) -> Result<()> {
    let mut canvas = Canvas::new();
    let dpi = 96 * scale.clamp(50, 400) / 100;
    let bar = BarView { time: "24:59".into(), goal: "Finish the report".into(), ..Default::default() };
    let card = BoxView {
        name: "Discord".into(),
        until: format!("is blocked until {}", time_of_day(1_500)),
        goal: "Finish the report".into(),
        snooze: 5,
        ..Default::default()
    };
    let page = |view: BoxView| {
        let middle = view.middle((0.0, 0.0));
        (view, (middle.w, middle.h))
    };
    let (bar, (card, size)) = match kind {
        "focus-bar" => (Some(bar), page(card)),
        "focus-bar-paused" => (Some(BarView { paused: true, goal: String::new(), ..bar }), page(card)),
        "focus-bar-hot" => (Some(BarView { hot: Some(1), time: "1:05:09".into(), ..bar }), page(card)),
        "focus-box" => (None, page(card)),
        "focus-box-keys" => (None, page(BoxView { ring: true, picked: SNOOZE, goal: String::new(), ..card })),
        "focus-site" => (None, (BoxView { name: "youtube.com".into(), hot: Some(GO_BACK), ..card }, (900.0, 520.0))),
        _ => return Err(Error::new("There is no such picture")),
    };
    let size = bar.as_ref().map_or(size, |bar| bar.plan(&mut canvas).size);
    let (w, h) = (pixels(size.0, dpi), pixels(size.1, dpi));
    let failed = || Error::new("The picture could not be drawn");
    if !canvas.begin((w, h), RECT { left: 0, top: 0, right: w, bottom: h }, dpi) {
        return Err(failed());
    }
    match &bar {
        Some(bar) => bar.draw(&mut canvas),
        None => card.draw(&mut canvas, size),
    }
    if !canvas.end() {
        return Err(failed());
    }
    let mut pixels = canvas.pixels().ok_or_else(failed)?;
    pixels.chunks_exact_mut(4).for_each(|pixel| pixel[3] = 255);
    let (w, h) = (w as u32, h as u32);
    rutova_win::imaging::save_png_from_bgra(&pixels, w, h, Path::new(file), w, h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rutova_core::search::focus::Group;
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, FindWindowW, PeekMessageW, SendMessageW, TranslateMessage, MSG, PM_REMOVE, WS_CHILD,
        WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    /// A folder of its own, gone after the test.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("rutova-focus-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn session(&self) -> PathBuf {
            self.0.join(SESSION_FILE)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn pump(limit: Duration, done: impl Fn() -> bool) -> bool {
        let until = Instant::now() + limit;
        loop {
            let mut message = MSG::default();
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            if done() {
                return true;
            }
            if Instant::now() > until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn windows_that_are_never_touched() {
        for (program, class) in [
            ("", "Any"),
            ("C:\\Windows\\explorer.exe", "Progman"),
            ("C:\\Windows\\explorer.exe", "Shell_TrayWnd"),
            ("C:\\Windows\\explorer.exe", "XamlExplorerHostIslandWindow"),
            ("C:\\Windows\\System32\\Taskmgr.exe", "TaskManagerWindow"),
            ("C:\\Windows\\System32\\consent.exe", "Any"),
            ("C:\\Windows\\System32\\LogonUI.exe", "Any"),
            ("C:\\Windows\\System32\\Narrator.exe", "Any"),
            ("C:\\Program Files\\NVDA\\nvda.exe", "Any"),
            ("C:\\Windows\\System32\\osk.exe", "OSKMainClass"),
            ("C:\\Any\\RutovaSearch.exe", "Any"),
            ("C:\\Any\\Rutova.exe", "RutovaControl"),
            ("C:\\Any\\game.exe", "Windows.UI.Core.CoreWindow"),
        ] {
            assert!(!may_touch(program, class), "{program} {class}");
        }
        assert!(may_touch("C:\\Windows\\explorer.exe", "CabinetWClass") && may_touch("C:\\steam.exe", "SDL_app"));
        let small = |list: &[&str]| list.iter().all(|name| *name == name.to_lowercase());
        assert!(small(&UNTOUCHED) && small(&BROWSERS) && small(&UNTOUCHED_STORE));
    }

    #[test]
    fn the_box_covers_only_the_page() {
        let work = Area::new(0, 0, 1920, 1040);
        assert_eq!(cover(Area::new(100, 50, 1000, 800), work, 80, 96), Area::new(100, 136, 1000, 714));
        assert_eq!(cover(Area::new(100, 50, 1000, 800), work, -5, 96).y, 138);
        assert_eq!(cover(Area::new(100, 50, 1000, 800), work, 790, 96).y, 138);
        for window in [Area::new(-8, -8, 1936, 1056), Area::new(1900, 1030, 900, 700), Area::new(5, 5, 60, 40)] {
            let place = cover(window, work, 80, 96);
            assert_eq!(place.inside(work), place);
            assert!(place.w >= 440 && place.h >= 218);
        }
    }

    #[test]
    fn views_fit() {
        let mut c = Canvas::new();
        let long = BarView { time: "24:00:00".into(), goal: "word ".repeat(60), ..Default::default() };
        assert!(long.plan(&mut c).size.0 < 520.0);
        let width = |time: &str| BarView { time: time.into(), ..Default::default() }.plan(&mut c).size.0;
        let mut width = width;
        assert_eq!(width("11:11"), width("08:48"));
        for word in ["Pause", "Finish", "Change", "Go on", "Paused", "Focus"] {
            assert!(c.text_width(word, 14.0, false) < 58.0, "{word}");
        }
        assert!(c.text_width("Snooze 10 min", 15.0, true) < 170.0);
        assert!(!time_of_day(60).is_empty());
    }

    /// Paused, so it looks at no window at all.
    #[test]
    fn a_paused_session_goes_on_later() {
        let folder = Folder::new("paused");
        let mut rooms = Rooms::default();
        let id = rooms
            .save_group(Group { name: "T".into(), apps: vec!["no-such-app.exe".into()], ..Default::default() })
            .unwrap();
        let plan = Plan { goal: "Test".into(), minutes: Some(25), allow: false, groups: vec![id] };
        let session = Session::new(plan.clone(), &rooms, 0).map(|mut one| {
            one.pause(None, 0);
            one
        });
        write_json(&folder.session(), &session.unwrap().json(0, date())).unwrap();

        let mut guard = Guard::new(folder.0.clone(), |_| {});
        assert_eq!((guard.plan(), guard.paused()), (Some(&plan), true));
        let bar = guard.inner.borrow().live.as_ref().unwrap().bar.window;
        assert!(guard.change(Plan { groups: Vec::new(), ..plan.clone() }, &rooms).is_err());
        assert_eq!(guard.plan(), Some(&plan));
        drop(guard);
        assert!(!unsafe { IsWindow(Some(bar)) }.as_bool() && folder.session().exists());

        let mut guard = Guard::new(folder.0.clone(), |_| {});
        assert!(guard.paused());
        guard.finish();
        assert!(guard.plan().is_none() && !guard.paused() && !folder.session().exists());
        assert!(Guard::new(folder.0.clone(), |_| {}).plan().is_none());
    }

    #[test]
    fn a_damaged_file_is_put_aside() {
        let folder = Folder::new("damaged");
        std::fs::write(folder.session(), "{\"plan\":").unwrap();
        std::fs::write(folder.0.join(BAR_FILE), "[]").unwrap();
        assert!(Guard::new(folder.0.clone(), |_| {}).plan().is_none());
        assert!(!folder.session().exists() && folder.0.join("search-focus-session.bad.json").exists());
    }

    /// With RUTOVA_FOCUS_PICTURES set to a folder, the pictures stay there to be looked at.
    #[test]
    fn pictures_are_drawn() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let own = Folder::new("pictures");
        let folder = std::env::var_os("RUTOVA_FOCUS_PICTURES").map_or(own.0.clone(), PathBuf::from);
        for (theme, scale) in [("dark", 100), ("light", 100), ("dark", 175), ("light", 175)] {
            look::choose(theme, || false);
            for kind in ["focus-bar", "focus-bar-paused", "focus-bar-hot", "focus-box", "focus-box-keys", "focus-site"] {
                let file = folder.join(format!("{kind}-{theme}-{scale}.png"));
                picture(kind, &file.to_string_lossy(), scale).unwrap();
                assert!(std::fs::metadata(&file).unwrap().len() > 500, "{kind}");
            }
        }
        look::choose("dark", || false);
        assert!(picture("other", &folder.join("x.png").to_string_lossy(), 100).is_err());
    }

    const TEST_CLASS: PCWSTR = w!("RutovaFocusTestApp");

    unsafe extern "system" fn plain(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        DefWindowProcW(window, message, w, l)
    }

    /// The app that the next test blocks.
    #[test]
    #[ignore]
    fn the_test_app() {
        if std::env::var_os("RUTOVA_FOCUS_TEST_APP").is_none() {
            return;
        }
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: TEST_CLASS, ..Default::default() };
            RegisterClassW(&class);
            let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
            let name = w!("Focus test");
            let window =
                CreateWindowExW(WINDOW_EX_STYLE(0), TEST_CLASS, name, style, 200, 200, 500, 300, None, None, None, None);
            let nothing = INPUT { r#type: INPUT_MOUSE, ..Default::default() };
            SendInput(&[nothing], size_of::<INPUT>() as i32);
            let _ = SetForegroundWindow(window.unwrap());
        }
        pump(Duration::from_secs(40), || false);
    }

    struct Child(std::process::Child);

    impl Drop for Child {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// Shows windows for a few seconds.
    #[test]
    #[ignore]
    fn blocks_a_window_of_its_own() {
        let folder = Folder::new("live");
        let program = folder.0.join("focus-test-app.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let mut rooms = Rooms::default();
        let id = rooms
            .save_group(Group { name: "T".into(), apps: vec!["focus-test-app.exe".into()], ..Default::default() })
            .unwrap();
        let plan = Plan { goal: "Test".into(), minutes: Some(25), allow: false, groups: vec![id] };
        let news = Rc::new(Cell::new(0));
        let heard = news.clone();
        let mut guard = Guard::new(folder.0.clone(), move |_| heard.set(heard.get() + 1));
        guard.options(3, false);
        guard.start(plan.clone(), &rooms).unwrap();

        let args = ["focus::tests::the_test_app", "--exact", "--ignored"];
        let mut start = std::process::Command::new(&program);
        let _child = Child(start.args(args).env("RUTOVA_FOCUS_TEST_APP", "1").spawn().unwrap());
        let find = || unsafe { FindWindowW(TEST_CLASS, None) }.unwrap_or_default();
        assert!(pump(Duration::from_secs(10), || !find().is_invalid()), "the test app did not start");
        let app = find();
        let inner = guard.inner.clone();
        let boxed = || inner.borrow().live.as_ref().is_some_and(|live| live.shown.is_some());
        let small = || unsafe { IsIconic(app) }.as_bool();
        assert!(pump(Duration::from_secs(4), || boxed() && small()), "it was not blocked");
        assert!(!pump(Duration::from_millis(1_600), || !boxed()), "the box went away");
        let cover = inner.borrow().live.as_ref().unwrap().cover.window;
        println!("the box has the keys: {}", unsafe { GetForegroundWindow() } == cover);
        assert_eq!(inner.borrow().live.as_ref().unwrap().box_view.snooze, 3);

        let press = |key: VIRTUAL_KEY| unsafe {
            SendMessageW(cover, WM_KEYDOWN, Some(WPARAM(key.0 as usize)), Some(LPARAM(1)));
            SendMessageW(cover, WM_KEYUP, Some(WPARAM(key.0 as usize)), Some(LPARAM(1)));
        };
        press(VK_TAB);
        press(VK_RETURN);
        assert!(!boxed());
        let front = || app == unsafe { GetForegroundWindow() };
        assert!(pump(Duration::from_secs(2), || !small() && front()), "a snooze did not bring it back");
        assert!(!pump(Duration::from_millis(1_500), || boxed() || small()), "a snooze did not hold");

        assert!(front(), "another window came in front");
        guard.change(Plan { goal: "Other".into(), ..plan }, &rooms).unwrap();
        assert!(pump(Duration::from_secs(4), || boxed() && small()), "it was not blocked again");
        press(VK_ESCAPE);
        assert!(!boxed() && small());

        guard.pause(None);
        unsafe {
            let _ = ShowWindowAsync(app, SW_RESTORE);
        }
        assert!(!pump(Duration::from_millis(1_200), boxed), "a pause did not hold");
        assert!(!small());
        assert_eq!(news.get(), 0);

        let bar = inner.borrow().live.as_ref().unwrap().bar.window;
        drop(guard);
        assert!(!unsafe { IsWindow(Some(bar)) }.as_bool() && !unsafe { IsWindow(Some(cover)) }.as_bool());
        assert!(folder.session().exists());
        assert!(unsafe { IsWindow(Some(app)) }.as_bool());
    }

    /// It looks at the app in front, but its rule matches nothing.
    #[test]
    #[ignore]
    fn it_ends_once_and_says_so() {
        let folder = Folder::new("end");
        let text = format!(
            r#"{{"schema":1,"saved":{},"plan":{{"minutes":25}},"apps":["focus-no-such-app.exe"],"left":2}}"#,
            date()
        );
        std::fs::write(folder.session(), text).unwrap();
        let news = Rc::new(RefCell::new(Vec::new()));
        let heard = news.clone();
        let mut guard = Guard::new(folder.0.clone(), move |told| heard.borrow_mut().push(matches!(told, Told::Changed)));
        guard.options(5, false);
        assert!(guard.plan().is_some());
        assert!(pump(Duration::from_secs(5), || guard.plan().is_none()), "it did not end");
        assert!(!pump(Duration::from_millis(1_500), || false));
        assert_eq!(*news.borrow(), [true]);
        assert!(!folder.session().exists());
    }

    /// A window with one text box stands for the browser.
    #[test]
    #[ignore]
    fn reads_the_site_from_a_window_of_its_own() {
        let (found, window) = channel();
        std::thread::spawn(move || unsafe {
            let class = w!("RutovaFocusTestBar");
            let new = WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: class, ..Default::default() };
            RegisterClassW(&new);
            let name = w!("Focus test");
            let none = WINDOW_EX_STYLE(0);
            let top = CreateWindowExW(WS_EX_NOACTIVATE, class, name, WS_POPUP, 50, 50, 500, 60, None, None, None, None);
            let top = top.unwrap();
            let style = WS_CHILD | WS_VISIBLE;
            let address = w!("https://www.YouTube.com/watch?v=1");
            let bar = CreateWindowExW(none, w!("Edit"), address, style, 5, 5, 400, 25, Some(top), None, None, None);
            let _ = ShowWindow(top, SW_SHOWNOACTIVATE);
            found.send((top.0 as isize, bar.unwrap().0 as isize)).unwrap();
            pump(Duration::from_secs(5), || false);
        });
        let (top, bar) = window.recv().unwrap();
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut bars = AddressBars { automation: None, known: None };
        let mut at = RECT::default();
        unsafe { GetWindowRect(handle(bar), &mut at) }.unwrap();
        for _ in 0..2 {
            assert!(bars.page(top) == Page::Site("youtube.com".into(), at.bottom));
        }
        unsafe { SetWindowTextW(handle(bar), w!("what is youtube.com")) }.unwrap();
        assert!(bars.page(top) == Page::NoSite);
        assert!(bars.page(0x7FFF_FFF0) == Page::Unknown);
    }
}
