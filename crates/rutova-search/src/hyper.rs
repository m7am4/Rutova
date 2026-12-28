//! The hyper key on this PC.

use rutova_core::search::keys::{Event, HyperSettings, Keys, Press};
use rutova_win::OwnedHandle;
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId, OpenProcess, OpenProcessToken,
    SetThreadPriority, PROCESS_QUERY_LIMITED_INFORMATION, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, KillTimer,
    PeekMessageW, PostThreadMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, EVENT_SYSTEM_DESKTOPSWITCH,
    EVENT_SYSTEM_FOREGROUND, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, MSG, PM_NOREMOVE,
    WH_KEYBOARD_LL, WINEVENT_OUTOFCONTEXT, WM_QUIT, WM_TIMER,
};

pub(crate) const MARK: usize = 0x5255_544F;
#[cfg(test)]
const TEST_MARK: usize = 0x5255_5454;

const WATCH_MS: u32 = 200;
const TRIES: u32 = 10;
const RENEW: Duration = Duration::from_secs(60);

pub(crate) fn is_down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(i32::from(key)) < 0 }
}

fn input(press: Press, mark: usize) -> INPUT {
    let key = VIRTUAL_KEY(press.key);
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if matches!(press.key, 0xA3 | 0xA5 | 0x5B | 0x5C) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if press.up {
        flags |= KEYEVENTF_KEYUP;
    }
    let scan = unsafe { MapVirtualKeyW(u32::from(press.key), MAPVK_VK_TO_VSC) } as u16;
    let ki = KEYBDINPUT { wVk: key, wScan: scan, dwFlags: flags, dwExtraInfo: mark, ..Default::default() };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

/// False when Windows did not take them all.
pub(crate) fn send(presses: &[Press], mark: usize) -> bool {
    if presses.is_empty() {
        return true;
    }
    let keys: Vec<INPUT> = presses.iter().map(|press| input(*press, mark)).collect();
    let taken = unsafe { SendInput(&keys, size_of::<INPUT>() as i32) };
    taken as usize == keys.len()
}

fn is_admin(process: HANDLE) -> Option<bool> {
    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.ok()?;
    let token = OwnedHandle::new(token)?;
    let (mut about, mut size) = (TOKEN_ELEVATION::default(), size_of::<TOKEN_ELEVATION>() as u32);
    let place = &mut about as *mut TOKEN_ELEVATION as *mut c_void;
    unsafe { GetTokenInformation(token.get(), TokenElevation, Some(place), size, &mut size) }.ok()?;
    Some(about.TokenIsElevated != 0)
}

/// While a program with more rights is in front, Windows shows us no keys and takes none.
fn front_is_out_of_reach() -> bool {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process)) };
    if process == 0 || process == unsafe { GetCurrentProcessId() } {
        return false;
    }
    if is_admin(unsafe { GetCurrentProcess() }) == Some(true) {
        return false;
    }
    let open = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) };
    let open = open.ok().and_then(OwnedHandle::new);
    open.and_then(|open| is_admin(open.get())).unwrap_or(true)
}

struct State {
    keys: Keys,
    hook: HHOOK,
    since: Instant,
    timer: usize,
    owed: Vec<Press>,
    tries: u32,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn hook() -> Option<HHOOK> {
    hook_with(on_key)
}

pub(crate) fn hook_with(on_key: unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT) -> Option<HHOOK> {
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(module.into()), 0).ok()
    }
}

impl State {
    fn watch(&mut self) {
        if self.timer == 0 {
            self.timer = unsafe { SetTimer(None, 0, WATCH_MS, None) };
        }
    }

    fn renew(&mut self) {
        if let Some(new) = hook() {
            let _ = unsafe { UnhookWindowsHookEx(self.hook) };
            self.hook = new;
        }
        self.since = Instant::now();
    }

    /// Forgets all keys.
    fn reset(&mut self) {
        let ups = self.keys.reset().into_iter().filter(|press| press.up);
        self.owed.extend(ups);
        self.tries = TRIES;
    }

    /// Keys to send again now.
    fn owed(&mut self) -> Vec<Press> {
        if self.owed.is_empty() || front_is_out_of_reach() {
            return Vec::new();
        }
        self.owed.clone()
    }
}

/// Runs with the state, unless the hook interrupted something that has it.
fn with<T>(job: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|state| state.try_borrow_mut().ok()?.as_mut().map(job))
}

/// Sending runs the hook in between, so the state must be free meanwhile.
fn settle() {
    let owed = with(State::owed).unwrap_or_default();
    if !owed.is_empty() && send(&owed, MARK) && !owed.iter().any(|press| is_down(press.key)) {
        with(|state| state.owed.clear());
    }
    with(|state| {
        if !state.owed.is_empty() {
            state.watch();
        }
    });
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let seen = &*(l.0 as *const KBDLLHOOKSTRUCT);
        let injected = seen.flags.contains(LLKHF_INJECTED);
        #[cfg(test)]
        let injected = injected && seen.dwExtraInfo != TEST_MARK;
        if !injected {
            let event = Event {
                key: seen.vkCode as u16,
                scan: seen.scanCode,
                up: seen.flags.contains(LLKHF_UP),
                time: seen.time,
                injected,
            };
            let answer = with(|state| {
                let answer = state.keys.event(event, is_down);
                if state.keys.holds() {
                    state.watch();
                }
                answer
            });
            if let Some(answer) = answer {
                send(&answer.send, MARK);
                if answer.swallow {
                    return LRESULT(1);
                }
            }
        }
    }
    CallNextHookEx(None, code, w, l)
}

unsafe extern "system" fn on_change(_: HWINEVENTHOOK, event: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    let other_desktop = event == EVENT_SYSTEM_DESKTOPSWITCH;
    with(|state| {
        if other_desktop || (state.keys.is_busy() && front_is_out_of_reach()) {
            state.reset();
        }
        if other_desktop || (!state.keys.is_busy() && state.since.elapsed() > RENEW) {
            state.renew();
        }
    });
    settle();
}

/// Runs only while keys of ours are down, or should be up.
fn on_timer() {
    if let Some(ups) = with(|state| state.keys.check(is_down)) {
        send(&ups, MARK);
    }
    settle();
    with(|state| {
        state.tries = state.tries.saturating_sub(1);
        if !state.keys.holds() && (state.owed.is_empty() || state.tries == 0) {
            let _ = unsafe { KillTimer(None, state.timer) };
            state.timer = 0;
        }
    });
}

fn listen(keys: Keys, ready: impl FnOnce(Option<u32>)) {
    let mut message = MSG::default();
    let changes = unsafe {
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let Some(hook) = hook() else { return ready(None) };
        let state = State { keys, hook, since: Instant::now(), timer: 0, owed: Vec::new(), tries: 0 };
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
        if let Some(mut state) = state {
            let _ = UnhookWindowsHookEx(state.hook);
            if state.timer != 0 {
                let _ = KillTimer(None, state.timer);
            }
            state.reset();
            send(&state.owed, MARK);
        }
    }
}

static LISTENING: AtomicBool = AtomicBool::new(false);

/// Held by the one hyper key there may be.
struct Only;

impl Only {
    fn new() -> Option<Self> {
        (!LISTENING.swap(true, Ordering::SeqCst)).then_some(Self)
    }
}

impl Drop for Only {
    fn drop(&mut self) {
        LISTENING.store(false, Ordering::SeqCst);
    }
}

/// The hyper key, for as long as this lives.
pub struct Hyper {
    thread: u32,
    listener: Option<JoinHandle<()>>,
}

impl Hyper {
    /// None when it is off, or Windows does not give a hook.
    pub fn start(settings: HyperSettings) -> Option<Self> {
        Self::with(Keys::new(&settings)?)
    }

    fn with(keys: Keys) -> Option<Self> {
        let only = Only::new()?;
        let (send, receive) = sync_channel(1);
        let listener = std::thread::Builder::new()
            .name("rutova-hyper".into())
            .spawn(move || {
                let _only = only;
                listen(keys, |thread| {
                    let _ = send.send(thread);
                });
            })
            .ok()?;
        let Ok(Some(thread)) = receive.recv() else {
            let _ = listener.join();
            return None;
        };
        Some(Self { thread, listener: Some(listener) })
    }
}

impl Drop for Hyper {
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
    use rutova_core::search::keys::Tap;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{PM_REMOVE, WM_HOTKEY};

    const F20: u16 = 0x83;
    const F21: u16 = 0x84;
    const MODIFIERS: [u16; 8] = [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C];

    #[test]
    fn nothing_starts_when_it_is_off() {
        let off = HyperSettings { key: String::new(), shift: false, tap: Tap::Nothing };
        assert!(Hyper::start(off).is_none());
        assert!(!LISTENING.load(Ordering::SeqCst));
    }

    #[test]
    fn keys_carry_the_mark() {
        let made = input(Press { key: 0x5B, up: true }, MARK);
        let key = unsafe { made.Anonymous.ki };
        assert_eq!((key.wVk.0, key.dwExtraInfo), (0x5B, MARK));
        assert!(key.dwFlags.contains(KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY) && key.wScan != 0);
        assert!(send(&[], MARK));
        println!("in front, out of reach: {}", front_is_out_of_reach());
    }

    fn press(key: u16, up: bool) {
        assert!(send(&[Press { key, up }], TEST_MARK));
        std::thread::sleep(Duration::from_millis(25));
    }

    /// Hotkeys that came to this thread since the last time.
    fn hotkeys() -> Vec<usize> {
        std::thread::sleep(Duration::from_millis(60));
        let (mut message, mut came) = (MSG::default(), Vec::new());
        while unsafe { PeekMessageW(&mut message, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) }.as_bool() {
            came.push(message.wParam.0);
        }
        came
    }

    fn nothing_is_down() {
        let down: Vec<u16> = MODIFIERS.into_iter().chain([F20, F21, 0xE8]).filter(|key| is_down(*key)).collect();
        assert!(down.is_empty(), "{down:X?}");
    }

    /// Sends F20 and F21 for a moment.
    #[test]
    #[ignore = "sends keys"]
    fn live_hyper_key() {
        nothing_is_down();
        let front = unsafe { GetForegroundWindow() };
        let all = MOD_CONTROL | MOD_ALT | MOD_WIN;
        let hotkeys_here = [(1, HOT_KEY_MODIFIERS(0), F20), (2, all, F21), (3, all | MOD_SHIFT, F21), (4, HOT_KEY_MODIFIERS(0), F21)];
        for (id, modifiers, key) in hotkeys_here {
            unsafe { RegisterHotKey(None, id, modifiers, u32::from(key)) }.unwrap();
        }

        let hyper = Hyper::with(Keys::with_key(F20, false, Tap::Itself)).unwrap();
        assert!(Hyper::with(Keys::with_key(F20, false, Tap::Itself)).is_none(), "only one at a time");
        press(F20, false);
        assert!(!is_down(F20), "it was swallowed");
        nothing_is_down();
        press(F21, false);
        assert!([0xA2, 0xA4, 0x5B, F21].into_iter().all(is_down) && !is_down(0xA0));
        press(F21, true);
        nothing_is_down();
        press(F20, true);
        assert_eq!(hotkeys(), [2]);
        press(F20, false);
        press(F20, true);
        assert_eq!(hotkeys(), [1]);
        press(F20, false);
        std::thread::sleep(Duration::from_millis(350));
        press(F20, true);
        assert_eq!(hotkeys(), [0; 0]);
        press(F20, false);
        press(F21, false);
        press(F20, true);
        assert!(!is_down(0x5B) && is_down(F21));
        press(F21, true);
        nothing_is_down();
        assert_eq!(hotkeys(), [2]);
        press(F20, false);
        press(F21, false);
        assert!(is_down(0x5B));
        drop(hyper);
        assert!(!MODIFIERS.into_iter().any(is_down));
        press(F21, true);
        nothing_is_down();
        hotkeys();

        let hyper = Hyper::with(Keys::with_key(F20, true, Tap::Nothing)).unwrap();
        press(F20, false);
        press(F21, false);
        assert!([0xA0, 0xA2, 0xA4, 0x5B].into_iter().all(is_down));
        assert!(send(&[Press { key: F21, up: true }], MARK));
        std::thread::sleep(Duration::from_millis(500));
        nothing_is_down();
        assert_eq!(hotkeys(), [3]);
        press(F20, true);
        drop(hyper);
        press(F20, false);
        press(F20, true);
        assert_eq!(hotkeys(), [1]);
        nothing_is_down();
        for (id, ..) in hotkeys_here {
            unsafe { UnregisterHotKey(None, id) }.unwrap();
        }
        assert_eq!(unsafe { GetForegroundWindow() }, front, "Start or Office opened");
    }
}
