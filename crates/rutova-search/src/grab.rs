//! Takes a shortcut that another program or Windows already has.

use crate::hyper::{hook_with, is_down, send};
use rutova_core::radial::{TriggerBinding, TriggerKind};
use rutova_core::search::keys::Press;
use std::cell::RefCell;
use std::sync::mpsc::sync_channel;
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW, SetTimer, UnhookWindowsHookEx,
    HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_UP, MSG, PM_NOREMOVE, WM_QUIT, WM_TIMER,
};

/// Stands in for the real key:
pub const STAND_IN: u16 = 0x98;
const MARK: usize = 0x5255_5447;
const RENEW_MS: u32 = 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Wanted {
    key: u32,
    held: [bool; 4],
}

struct State {
    wanted: Wanted,
    down: bool,
    hook: HHOOK,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn held_now() -> [bool; 4] {
    [is_down(0x11), is_down(0x12), is_down(0x10), is_down(0x5B) || is_down(0x5C)]
}

/// Whether the key stays here, and whether the shortcut was pressed.
fn event(wanted: Wanted, down: &mut bool, key: u32, up: bool, held: impl FnOnce() -> [bool; 4]) -> (bool, bool) {
    if key != wanted.key {
        return (false, false);
    }
    if up || *down {
        let ours = *down;
        *down &= !up;
        return (ours, false);
    }
    *down = held() == wanted.held;
    (*down, *down)
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let seen = &*(l.0 as *const KBDLLHOOKSTRUCT);
        let up = seen.flags.contains(LLKHF_UP);
        let (keep, pressed) = STATE.with(|state| match state.try_borrow_mut() {
            Ok(mut state) => {
                state.as_mut().map_or((false, false), |s| event(s.wanted, &mut s.down, seen.vkCode, up, held_now))
            }
            Err(_) => (false, false),
        });
        if pressed {
            send(&[false, true].map(|up| Press { key: STAND_IN, up }), MARK);
        }
        if keep {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, w, l)
}

fn listen(wanted: Wanted, ready: impl FnOnce(Option<u32>)) {
    let mut message = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let Some(hook) = hook_with(on_key) else { return ready(None) };
        STATE.with(|state| *state.borrow_mut() = Some(State { wanted, down: false, hook }));
        SetTimer(None, 0, RENEW_MS, None);
        ready(Some(GetCurrentThreadId()));
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            if message.message == WM_TIMER && message.hwnd.is_invalid() {
                STATE.with(|state| {
                    if let (Some(state), Some(new)) = (state.borrow_mut().as_mut(), hook_with(on_key)) {
                        let _ = UnhookWindowsHookEx(std::mem::replace(&mut state.hook, new));
                    }
                });
            } else {
                DispatchMessageW(&message);
            }
        }
        if let Some(state) = STATE.with(|state| state.borrow_mut().take()) {
            let _ = UnhookWindowsHookEx(state.hook);
        }
    }
}

/// Holds the shortcut for as long as this lives.
pub struct Grab {
    thread: u32,
    listener: Option<JoinHandle<()>>,
}

impl Grab {
    pub fn start(keys: &TriggerBinding) -> Option<Self> {
        let TriggerKind::Key(key) = keys.kind else { return None };
        let wanted = Wanted { key, held: [keys.ctrl, keys.alt, keys.shift, keys.win] };
        let (ready, receive) = sync_channel(1);
        let job = move || {
            listen(wanted, |thread| {
                let _ = ready.send(thread);
            })
        };
        let listener = std::thread::Builder::new().name("rutova-shortcut".into()).spawn(job).ok()?;
        match receive.recv() {
            Ok(Some(thread)) => Some(Self { thread, listener: Some(listener) }),
            _ => {
                let _ = listener.join();
                None
            }
        }
    }
}

impl Drop for Grab {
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

    #[test]
    fn only_the_whole_shortcut_is_taken() {
        let wanted = Wanted { key: 0x20, held: [false, false, false, true] };
        let mut down = false;
        let mut press = |key, up, held| event(wanted, &mut down, key, up, || held);
        let win = [false, false, false, true];
        assert_eq!(press(0x20, false, [false; 4]), (false, false));
        assert_eq!(press(0x20, true, [false; 4]), (false, false));
        assert_eq!(press(0x41, false, win), (false, false));
        assert_eq!(press(0x20, false, [true, false, false, true]), (false, false));
        assert_eq!(press(0x20, false, win), (true, true));
        assert_eq!(press(0x20, false, win), (true, false));
        assert_eq!(press(0x20, true, [false; 4]), (true, false));
        assert_eq!(press(0x20, true, win), (false, false));
    }
}
