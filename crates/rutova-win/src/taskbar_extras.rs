//! Clock seconds and closing apps with the middle mouse button on the taskbar.

use crate::{to_wide, OwnedHandle};
use std::ffi::c_void;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;
use windows::core::{BOOL, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, PROPERTYKEY, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD,
};
use windows::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{CUIAutomation8, IUIAutomation, IUIAutomationElement};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEINPUT,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, EnumWindows, GetAncestor, GetClassNameW, GetMessageW, GetWindow, GetWindowLongPtrW,
    GetWindowThreadProcessId, IsWindowVisible, PeekMessageW, PostMessageW, PostThreadMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, WindowFromPoint, GA_ROOT, GWL_EXSTYLE, GW_OWNER, MSG, MSLLHOOKSTRUCT,
    PM_NOREMOVE, SC_CLOSE, WH_MOUSE_LL, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_QUIT, WM_SYSCOMMAND, WS_EX_APPWINDOW,
    WS_EX_TOOLWINDOW,
};

// Clock seconds

const EXPLORER: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced";
const SECONDS: &str = "ShowSecondsInSystemClock";

pub fn clock_shows_seconds() -> bool {
    let (key, name) = (to_wide(EXPLORER), to_wide(SECONDS));
    let (mut value, mut size) = (0u32, 4u32);
    let place = Some(&mut value as *mut u32 as *mut c_void);
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            place,
            Some(&mut size),
        )
    };
    read.is_ok() && value != 0
}

/// Windows has this switch itself; Explorer notices the change at once.
pub fn show_clock_seconds(on: bool) {
    if clock_shows_seconds() == on {
        return;
    }
    let (key, name) = (to_wide(EXPLORER), to_wide(SECONDS));
    let value = u32::from(on);
    unsafe {
        let _ = RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            REG_DWORD.0,
            Some(&value as *const u32 as *const c_void),
            4,
        );
    }
}

// The apps behind taskbar buttons

const APP_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

#[derive(Debug, Default, Clone)]
struct Opened {
    id: Option<String>,
    store: Option<String>,
    program: String,
    class: String,
}

/// `button` is what Windows calls the button: an app id, or the place of its program.
fn belongs(button: &str, name: &str, window: &Opened) -> bool {
    let same = |id: &Option<String>| id.as_ref().is_some_and(|id| id.eq_ignore_ascii_case(button));
    if window.id.is_some() {
        return same(&window.id);
    }
    if same(&window.store) {
        return true;
    }
    if button.eq_ignore_ascii_case("Microsoft.Windows.Explorer") {
        return window.class == "CabinetWClass";
    }
    let (button, program) = (button.to_lowercase(), window.program.to_lowercase());
    if button.ends_with(".exe") {
        // Windows writes known folders as {GUID}\rest.
        let rest = button.split_once('}').map_or(button.as_str(), |(_, rest)| rest);
        return !program.is_empty() && program.ends_with(rest);
    }
    let file = program.rsplit('\\').next().unwrap_or_default().trim_end_matches(".exe").to_string();
    let name = name.to_lowercase();
    file.len() > 2 && (name == file || name.starts_with(&format!("{file} - ")) || button.rsplit('.').next() == Some(&file))
}

fn text(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

fn class_of(window: HWND) -> String {
    let mut name = [0u16; 128];
    unsafe { GetClassNameW(window, &mut name) };
    text(&name)
}

fn opened(window: HWND) -> Opened {
    let mut out = Opened { class: class_of(window), ..Default::default() };
    unsafe {
        out.id = SHGetPropertyStoreForWindow::<IPropertyStore>(window)
            .and_then(|store| store.GetValue(&APP_ID))
            .map(|value| value.to_string())
            .ok()
            .filter(|id| !id.is_empty());
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        let open = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok().and_then(OwnedHandle::new);
        if let Some(open) = open {
            let (mut path, mut length) = ([0u16; 1024], 1024u32);
            if QueryFullProcessImageNameW(open.get(), PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length).is_ok() {
                out.program = text(&path);
            }
            let (mut name, mut length) = ([0u16; 260], 260u32);
            if GetApplicationUserModelId(open.get(), &mut length, Some(PWSTR(name.as_mut_ptr()))).is_ok() {
                out.store = Some(text(&name)).filter(|id| !id.is_empty());
            }
        }
    }
    out
}

/// Windows that have a taskbar button, front one first.
fn on_taskbar() -> Vec<HWND> {
    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        let owned = GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.0.is_null());
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut c_void, 4);
        let shown = IsWindowVisible(window).as_bool() && cloaked == 0;
        if shown && (style & WS_EX_APPWINDOW.0 != 0 || (!owned && style & WS_EX_TOOLWINDOW.0 == 0)) {
            (*(list.0 as *mut Vec<HWND>)).push(window);
        }
        BOOL(1)
    }
    let mut list = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut list as *mut Vec<HWND> as isize));
    }
    list
}

/// App id and name of the taskbar button at a place.
fn button_at(automation: &IUIAutomation, at: POINT) -> Option<(String, String)> {
    unsafe {
        let mut element: IUIAutomationElement = automation.ElementFromPoint(at).ok()?;
        let walker = automation.ControlViewWalker().ok()?;
        for _ in 0..5 {
            let id = element.CurrentAutomationId().map(|id| id.to_string()).unwrap_or_default();
            if let Some(app) = id.strip_prefix("Appid: ") {
                let name = element.CurrentName().map(|name| name.to_string()).unwrap_or_default();
                return Some((app.trim().to_string(), name));
            }
            element = walker.GetParentElement(&element).ok()?;
        }
        None
    }
}

/// Closes the front window of the app at a place. False if nothing there is open.
fn close_at(automation: &IUIAutomation, at: POINT) -> bool {
    let Some((app, name)) = button_at(automation, at) else { return false };
    let Some(window) = on_taskbar().into_iter().find(|window| belongs(&app, &name, &opened(*window))) else {
        return false;
    };
    unsafe { PostMessageW(Some(window), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)) }.is_ok()
}

// The middle mouse button

/// Marks our own clicks, so they are not answered twice.
const MARK: usize = 0x5255_544D;

thread_local! {
    static CLICKS: std::cell::RefCell<Option<Sender<POINT>>> = const { std::cell::RefCell::new(None) };
    static HELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn over_taskbar(at: POINT) -> bool {
    let root = unsafe { GetAncestor(WindowFromPoint(at), GA_ROOT) };
    matches!(class_of(root).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

unsafe extern "system" fn on_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let message = w.0 as u32;
    if code >= 0 && matches!(message, WM_MBUTTONDOWN | WM_MBUTTONUP) {
        let seen = &*(l.0 as *const MSLLHOOKSTRUCT);
        if seen.dwExtraInfo != MARK {
            if message == WM_MBUTTONDOWN && over_taskbar(seen.pt) {
                HELD.set(true);
                return LRESULT(1);
            }
            if message == WM_MBUTTONUP && HELD.replace(false) {
                let at = seen.pt;
                CLICKS.with_borrow(|clicks| clicks.as_ref().map(|clicks| clicks.send(at)));
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, w, l)
}

/// Gives a click back to Windows when there was nothing to close.
fn click_again() {
    let input = |flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, dwExtraInfo: MARK, ..Default::default() } },
    };
    let both = [input(MOUSEEVENTF_MIDDLEDOWN), input(MOUSEEVENTF_MIDDLEUP)];
    unsafe { SendInput(&both, std::mem::size_of::<INPUT>() as i32) };
}

fn answer_clicks(clicks: &Receiver<POINT>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if let Ok(automation) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) {
            while let Ok(at) = clicks.recv() {
                if !close_at(&automation, at) {
                    click_again();
                }
            }
        }
        CoUninitialize();
    }
}

/// Watches the middle button while it is switched on; nothing runs otherwise.
#[derive(Default)]
pub struct MiddleClose {
    running: Option<(u32, std::thread::JoinHandle<()>)>,
}

impl MiddleClose {
    pub fn set(&mut self, on: bool) {
        if on == self.running.is_some() {
            return;
        }
        if !on {
            self.stop();
            return;
        }
        let (ready, started) = std::sync::mpsc::sync_channel(1);
        let thread = std::thread::Builder::new().name("rutova-middle-click".into()).spawn(move || unsafe {
            let mut message = MSG::default();
            let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
            let (send, clicks) = std::sync::mpsc::channel();
            CLICKS.set(Some(send));
            let worker = std::thread::spawn(move || answer_clicks(&clicks));
            let module = GetModuleHandleW(None).ok().map(Into::into);
            let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), module, 0);
            let _ = ready.send(hook.is_ok().then(|| GetCurrentThreadId()));
            if let Ok(hook) = hook {
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
                let _ = UnhookWindowsHookEx(hook);
            }
            CLICKS.set(None);
            let _ = worker.join();
        });
        if let (Ok(thread), Ok(Some(id))) = (thread, started.recv_timeout(Duration::from_secs(2))) {
            self.running = Some((id, thread));
        }
    }

    fn stop(&mut self) {
        if let Some((id, thread)) = self.running.take() {
            unsafe {
                let _ = PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            let _ = thread.join();
        }
    }
}

impl Drop for MiddleClose {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: Option<&str>, store: Option<&str>, program: &str, class: &str) -> Opened {
        Opened { id: id.map(Into::into), store: store.map(Into::into), program: program.into(), class: class.into() }
    }

    #[test]
    fn a_button_finds_its_own_windows_only() {
        let chrome = window(Some("Chrome"), None, r"C:\Program Files\Google\Chrome\Application\chrome.exe", "Chrome_WidgetWin_1");
        let mail = window(Some("Chrome._crx_mail"), None, &chrome.program, &chrome.class);
        assert!(belongs("Chrome", "Google Chrome - 1 running window", &chrome));
        assert!(!belongs("Chrome", "Google Chrome - 1 running window", &mail));
        let store = "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App";
        let notepad = window(None, Some(store), r"C:\Program Files\WindowsApps\Notepad.exe", "Notepad");
        assert!(belongs(store, "Notepad", &notepad));
        let paint = window(None, None, r"C:\Program Files\Tool\tool.exe", "Tool");
        assert!(belongs(r"{6D809377-6AF0-444B-8957-A3773F02200E}\Tool\tool.exe", "", &paint));
        assert!(belongs(r"C:\Program Files\Tool\tool.exe", "", &paint));
        assert!(!belongs(r"C:\Program Files\Other\tool.exe", "", &paint));
        let discord = window(None, None, r"C:\Users\x\AppData\Local\Discord\app-1\Discord.exe", "Chrome_WidgetWin_1");
        assert!(belongs("com.squirrel.Discord.Discord", "Discord - 1 running window", &discord));
        assert!(!belongs("Spotify.Music", "Spotify", &discord));
        let folder = window(None, None, r"C:\Windows\explorer.exe", "CabinetWClass");
        let desktop = window(None, None, r"C:\Windows\explorer.exe", "Progman");
        assert!(belongs("Microsoft.Windows.Explorer", "File Explorer", &folder));
        assert!(!belongs("Microsoft.Windows.Explorer", "File Explorer", &desktop));
        assert!(!belongs("Other.App", "", &window(None, None, "", "")));
    }

    #[test]
    fn the_middle_button_watch_starts_and_stops() {
        let mut watch = MiddleClose::default();
        watch.set(true);
        assert!(watch.running.is_some());
        watch.set(false);
        assert!(watch.running.is_none());
    }

    /// RUTOVA_CLOSE_AT=x,y closes the app whose button is there.
    #[test]
    #[ignore = "closes an app"]
    fn live_close_at() {
        let place = std::env::var("RUTOVA_CLOSE_AT").unwrap();
        let (x, y) = place.split_once(',').unwrap();
        let at = POINT { x: x.parse().unwrap(), y: y.parse().unwrap() };
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let automation: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).unwrap();
            println!("{:?}", button_at(&automation, at));
            assert!(close_at(&automation, at));
        }
    }
}
