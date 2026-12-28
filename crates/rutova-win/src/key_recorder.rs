//! Reads the next shortcut, also one that belongs to Windows or another program.

use std::cell::RefCell;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION, HHOOK,
    KBDLLHOOKSTRUCT, LLKHF_UP, WH_KEYBOARD_LL,
};

struct Recorder {
    hook: HHOOK,
    window: HWND,
    message: u32,
    on: bool,
    down: Vec<u32>,
}

thread_local! {
    static RECORDER: RefCell<Option<Recorder>> = const { RefCell::new(None) };
}

/// Ctrl, Alt, Shift and Win as the lowest four bits.
fn held(down: &[u32]) -> u32 {
    let any = |keys: [u32; 3]| u32::from(down.iter().any(|key| keys.contains(key)));
    any([0x11, 0xA2, 0xA3]) | any([0x12, 0xA4, 0xA5]) << 1 | any([0x10, 0xA0, 0xA1]) << 2 | any([0x5B, 0x5C, 0x5C]) << 3
}

pub fn modifiers(bits: usize) -> (bool, bool, bool, bool) {
    (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0)
}

impl Recorder {
    /// Whether the key stays here, and what to report.
    fn event(&mut self, key: u32, up: bool, in_front: bool) -> (bool, Option<u32>) {
        if up {
            let ours = self.down.iter().position(|one| *one == key);
            ours.map(|at| self.down.remove(at));
            return (ours.is_some(), None);
        }
        if self.down.contains(&key) {
            return (true, None);
        }
        if !self.on || !in_front {
            return (false, None);
        }
        let bits = held(&self.down);
        self.down.push(key);
        (true, Some(bits))
    }
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let seen = &*(l.0 as *const KBDLLHOOKSTRUCT);
        let up = seen.flags.contains(LLKHF_UP);
        let keep = RECORDER.with(|place| {
            let Ok(mut place) = place.try_borrow_mut() else { return false };
            let Some(recorder) = place.as_mut() else { return false };
            let (keep, report) = recorder.event(seen.vkCode, up, GetForegroundWindow() == recorder.window);
            if let Some(bits) = report {
                let _ = PostMessageW(
                    Some(recorder.window),
                    recorder.message,
                    WPARAM(seen.vkCode as usize),
                    LPARAM(bits as isize),
                );
            }
            if !recorder.on && recorder.down.is_empty() {
                let _ = UnhookWindowsHookEx(recorder.hook);
                *place = None;
            }
            keep
        });
        if keep {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, w, l)
}

/// Every key pressed in `window` comes as `message`: the key, and what is held with it.
pub fn start(window: HWND, message: u32) -> bool {
    RECORDER.with(|place| {
        let mut place = place.borrow_mut();
        if let Some(recorder) = place.as_mut() {
            recorder.on = true;
            return true;
        }
        let hook = unsafe {
            GetModuleHandleW(None)
                .and_then(|module| SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(module.into()), 0))
        };
        *place = hook.ok().map(|hook| Recorder { hook, window, message, on: true, down: Vec::new() });
        place.is_some()
    })
}

/// Keys that are still down are followed until they are let go.
pub fn stop() {
    RECORDER.with(|place| {
        let mut place = place.borrow_mut();
        if let Some(recorder) = place.as_mut() {
            recorder.on = false;
            if recorder.down.is_empty() {
                let _ = unsafe { UnhookWindowsHookEx(recorder.hook) };
                *place = None;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_is_reported_once_and_nothing_else_sees_it() {
        let mut recorder =
            Recorder { hook: HHOOK::default(), window: HWND::default(), message: 0, on: true, down: Vec::new() };
        assert_eq!(recorder.event(0x5B, false, true), (true, Some(0)));
        assert_eq!(recorder.event(0xA0, false, true), (true, Some(8)));
        assert_eq!(recorder.event(0x20, false, true), (true, Some(12)));
        assert_eq!(recorder.event(0x20, false, true), (true, None));
        recorder.on = false;
        assert_eq!(recorder.event(0x41, false, true), (false, None));
        for key in [0x20, 0xA0, 0x5B] {
            assert_eq!(recorder.event(key, true, true), (true, None));
        }
        assert_eq!(recorder.event(0x41, true, true), (false, None));
        assert!(recorder.down.is_empty());
        recorder.on = true;
        assert_eq!(recorder.event(0x41, false, false), (false, None));
        assert_eq!(modifiers(12), (false, false, true, true));
    }
}
