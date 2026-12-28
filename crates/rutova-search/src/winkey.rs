//! Listens to the Windows key.

use crate::hyper::{hook_with, is_down, send, MARK};
use rutova_core::search::keys::Event;
use rutova_core::search::winkey::{tap, Tap, WinKey, HOLD_MS};
use std::cell::RefCell;
use std::sync::mpsc::sync_channel;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, FindWindowExW, GetForegroundWindow, GetMessageW, KillTimer, PeekMessageW, PostThreadMessageW,
    SetTimer, UnhookWindowsHookEx, EVENT_SYSTEM_DESKTOPSWITCH, EVENT_SYSTEM_FOREGROUND, HC_ACTION, HHOOK,
    KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, MSG, PM_NOREMOVE, WINEVENT_OUTOFCONTEXT, WM_QUIT, WM_TIMER,
};

#[cfg(test)]
const TEST_MARK: usize = 0x5255_5457;
const RENEW: Duration = Duration::from_secs(60);

struct State {
    keys: WinKey,
    hook: HHOOK,
    since: Instant,
    timer: usize,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<T>(job: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|state| state.try_borrow_mut().ok()?.as_mut().map(job))
}

/// Whether Start shows its apps.
fn start_shows_apps() -> bool {
    let mut last = None;
    for _ in 0..64 {
        let next = unsafe { FindWindowExW(None, last, w!("Windows.UI.Core.CoreWindow"), None) };
        let Ok(window) = next else { return false };
        let program = crate::run::program_behind(window).unwrap_or_default().to_lowercase();
        if program.ends_with("\\startmenuexperiencehost.exe") {
            return !crate::run::is_cloaked(window);
        }
        last = Some(window);
    }
    false
}

fn what_a_tap_does() -> Tap {
    let front = unsafe { GetForegroundWindow() };
    if crate::window::full_screen_in_front(front) {
        return Tap::Windows;
    }
    tap(&crate::run::program_behind(front).unwrap_or_default(), start_shows_apps)
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let seen = &*(l.0 as *const KBDLLHOOKSTRUCT);
        let injected = seen.flags.contains(LLKHF_INJECTED);
        #[cfg(test)]
        let injected = injected && seen.dwExtraInfo != TEST_MARK;
        if injected && seen.dwExtraInfo == MARK {
            return CallNextHookEx(None, code, w, l);
        }
        let event = Event {
            key: seen.vkCode as u16,
            scan: seen.scanCode,
            up: seen.flags.contains(LLKHF_UP),
            time: seen.time,
            injected,
        };
        let answer = with(|state| {
            let answer = state.keys.event(event, is_down, what_a_tap_does);
            if answer.wait {
                state.timer = SetTimer(None, state.timer, HOLD_MS, None);
            }
            answer
        });
        if let Some(answer) = answer {
            if answer.lock {
                let _ = LockWorkStation();
            }
            if send(&answer.send, MARK) && answer.swallow {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, w, l)
}

unsafe extern "system" fn on_change(_: HWINEVENTHOOK, event: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    with(|state| {
        let other_desktop = event == EVENT_SYSTEM_DESKTOPSWITCH;
        if other_desktop {
            state.keys.reset();
        }
        if other_desktop || state.since.elapsed() > RENEW {
            if let Some(new) = hook_with(on_key) {
                let _ = UnhookWindowsHookEx(state.hook);
                state.hook = new;
            }
            state.since = Instant::now();
        }
    });
}

fn on_timer() {
    let game = crate::window::full_screen_in_front(unsafe { GetForegroundWindow() });
    let keys = with(|state| {
        let _ = unsafe { KillTimer(None, state.timer) };
        state.timer = 0;
        if game { Vec::new() } else { state.keys.hold(is_down) }
    });
    send(&keys.unwrap_or_default(), MARK);
}

fn listen(ready: impl FnOnce(Option<u32>)) {
    let mut message = MSG::default();
    let changes = unsafe {
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let Some(hook) = hook_with(on_key) else { return ready(None) };
        let state = State { keys: WinKey::default(), hook, since: Instant::now(), timer: 0 };
        STATE.with(|place| *place.borrow_mut() = Some(state));
        [EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_DESKTOPSWITCH]
            .map(|event| SetWinEventHook(event, event, None, Some(on_change), 0, 0, WINEVENT_OUTOFCONTEXT))
    };
    ready(Some(unsafe { GetCurrentThreadId() }));
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        if message.message == WM_TIMER && message.hwnd.is_invalid() {
            on_timer();
        } else {
            unsafe { DispatchMessageW(&message) };
        }
    }
    let state = STATE.with(|place| place.borrow_mut().take());
    unsafe {
        for change in changes.into_iter().filter(|change| !change.is_invalid()) {
            let _ = UnhookWinEvent(change);
        }
        if let Some(state) = state {
            let _ = UnhookWindowsHookEx(state.hook);
            if state.timer != 0 {
                let _ = KillTimer(None, state.timer);
            }
        }
    }
}

/// Taps and holds of the Windows key, for as long as this lives.
pub struct Listener {
    thread: u32,
    listener: Option<JoinHandle<()>>,
}

impl Listener {
    /// None when Windows does not give a hook.
    pub fn start() -> Option<Self> {
        let (ready, receive) = sync_channel(1);
        let job = move || {
            listen(|thread| {
                let _ = ready.send(thread);
            })
        };
        let listener = std::thread::Builder::new().name("rutova-winkey".into()).spawn(job).ok()?;
        match receive.recv() {
            Ok(Some(thread)) => Some(Self { thread, listener: Some(listener) }),
            _ => {
                let _ = listener.join();
                None
            }
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        if let Some(listener) = self.listener.take() {
            while !listener.is_finished()
                && unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) }.is_err()
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            let _ = listener.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rutova_core::search::keys::Press;
    use rutova_core::search::winkey::SEARCH;
    use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT, MOD_WIN};
    use windows::Win32::UI::WindowsAndMessaging::{PM_REMOVE, WM_HOTKEY};

    /// Opens Start twice, once with a letter typed into it, and closes it with a tap.
    #[test]
    #[ignore = "sends keys"]
    fn live_tap_closes_start() {
        let front = unsafe { GetForegroundWindow() };
        assert!(!is_down(0x5B) && !crate::window::full_screen_in_front(front));
        assert_eq!(what_a_tap_does(), Tap::Search);
        let listener = Listener::start().unwrap();
        let press = |key, mark| {
            for up in [false, true] {
                send(&[Press { key, up }], mark);
                std::thread::sleep(Duration::from_millis(60));
            }
            std::thread::sleep(Duration::from_millis(900));
        };
        let mut seen = Vec::new();
        for typed in [false, true] {
            press(0x5B, MARK);
            if typed {
                press(0x43, MARK);
            }
            let asked = Instant::now();
            seen.push(what_a_tap_does());
            println!("asked in {:?}", asked.elapsed());
            press(0x5B, TEST_MARK);
            seen.push(what_a_tap_does());
        }
        drop(listener);
        assert_eq!(seen, [Tap::Windows, Tap::Search, Tap::CloseStart, Tap::Search]);
        assert_eq!(unsafe { GetForegroundWindow() }, front);
    }

    /// Taps the Windows key twice.
    #[test]
    #[ignore = "sends keys"]
    fn live_windows_key_tap() {
        let front = unsafe { GetForegroundWindow() };
        assert!(!is_down(0x5B) && !crate::window::full_screen_in_front(front));
        unsafe { RegisterHotKey(None, 1, MOD_WIN | MOD_NOREPEAT, u32::from(SEARCH)) }.unwrap();
        let listener = Listener::start().unwrap();
        let mut came = 0;
        for _ in 0..2 {
            for up in [false, true] {
                send(&[Press { key: 0x5B, up }], TEST_MARK);
                std::thread::sleep(Duration::from_millis(60));
            }
            let mut message = MSG::default();
            while unsafe { PeekMessageW(&mut message, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) }.as_bool() {
                came += 1;
            }
        }
        drop(listener);
        std::thread::sleep(Duration::from_millis(400));
        unsafe { UnregisterHotKey(None, 1) }.unwrap();
        assert_eq!(came, 2);
        assert!(!is_down(0x5B) && !is_down(SEARCH));
        assert_eq!(unsafe { GetForegroundWindow() }, front, "Start opened");
    }
}
