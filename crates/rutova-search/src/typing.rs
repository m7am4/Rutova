//! Types into the app in front, and notices when a snippet keyword was typed.
#![allow(dead_code)]

use rutova_core::{Error, Result};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Globalization::{NormalizationC, NormalizeString};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation, IUIAutomation2, SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, MapVirtualKeyW, SendInput, ToUnicodeEx, INPUT, INPUT_0,
    INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT,
    VK_LWIN, VK_MENU, VK_NUMLOCK, VK_RCONTROL, VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SCROLL, VK_SHIFT, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetMessageW,
    GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic, IsWindow, PeekMessageW, PostThreadMessageW,
    SetForegroundWindow, SetWindowsHookExW, ShowWindowAsync, UnhookWindowsHookEx, ES_PASSWORD,
    EVENT_SYSTEM_FOREGROUND, GUITHREADINFO, GWL_STYLE, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG,
    PM_NOREMOVE, SW_RESTORE, WH_KEYBOARD_LL, WH_MOUSE_LL, WINEVENT_OUTOFCONTEXT, WM_APP, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_XBUTTONDOWN,
};

// ---- Typing ----

const WAIT: Duration = Duration::from_millis(400);

fn is_down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(key.0 as i32) < 0 }
}

/// Keys that would turn our typing into something else.
fn keys_in_the_way() -> bool {
    [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN, VK_RETURN].into_iter().any(is_down)
}

fn wait_for_keys(until: Instant) -> Result<()> {
    while keys_in_the_way() {
        if Instant::now() >= until {
            return Err(Error::new("Let go of the keys and try again."));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

/// Brings the app back, and waits until it can take keys.
fn ready(front: HWND) -> Result<()> {
    let until = Instant::now() + WAIT;
    let is_front = || unsafe { GetForegroundWindow() } == front;
    if front.is_invalid() || !unsafe { IsWindow(Some(front)) }.as_bool() {
        return Err(Error::new("The app is no longer there."));
    }
    if !is_front() {
        unsafe {
            if IsIconic(front).as_bool() {
                let _ = ShowWindowAsync(front, SW_RESTORE);
            }
            let _ = SetForegroundWindow(front);
        }
    }
    loop {
        while !is_front() {
            if Instant::now() >= until {
                return Err(Error::new("The app did not come back to the front."));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        wait_for_keys(until)?;
        if is_front() {
            return Ok(());
        }
    }
}

fn input(key: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    let ki = KEYBDINPUT { wVk: key, wScan: scan, dwFlags: flags, ..Default::default() };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

/// A key going down (or up).
fn key(key: VIRTUAL_KEY, up: bool) -> INPUT {
    let scan = unsafe { MapVirtualKeyW(key.0 as u32, MAPVK_VK_TO_VSC) } as u16;
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if key == VK_LEFT {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    input(key, scan, flags)
}

fn send(keys: &[INPUT]) -> Result<()> {
    if keys.is_empty() || unsafe { SendInput(keys, size_of::<INPUT>() as i32) } as usize == keys.len() {
        Ok(())
    } else {
        Err(Error::new("Windows did not take the keys."))
    }
}

/// Presses a key in `front`.
fn press_often(front: HWND, which: VIRTUAL_KEY, times: usize, typed: Option<&Typed>) -> Result<bool> {
    wait_for_keys(Instant::now() + WAIT)?;
    if unsafe { GetForegroundWindow() } != front || typed.is_some_and(Typed::is_old) {
        return Ok(false);
    }
    let keys: Vec<INPUT> = (0..times).flat_map(|_| [key(which, false), key(which, true)]).collect();
    send(&keys).map(|()| true)
}

/// Pastes the clipboard into the app that was in front.
pub fn paste(front: HWND) -> Result<()> {
    let keys = [key(VK_CONTROL, false), key(VK_V, false), key(VK_V, true), key(VK_CONTROL, true)];
    ready(front)?;
    send(&keys).inspect_err(|_| {
        let _ = send(&keys[2..]);
    })
}

/// Down and up for every UTF-16 unit, so both halves of an emoji come in order.
fn letter_keys(text: &str) -> Vec<INPUT> {
    let one = |unit, up| input(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE | up);
    text.encode_utf16().flat_map(|unit| [one(unit, KEYBD_EVENT_FLAGS(0)), one(unit, KEYEVENTF_KEYUP)]).collect()
}

/// Types something short, such as one emoji, without the clipboard.
pub fn write(front: HWND, text: &str) -> Result<()> {
    ready(front)?;
    send(&letter_keys(text))
}

/// Takes a keyword back.
pub fn erase(typed: &Typed) -> Result<bool> {
    press_often(HWND(typed.front as _), VK_BACK, typed.keyword.chars().count(), Some(typed))
}

pub fn step_left(front: HWND, times: usize) -> Result<bool> {
    press_often(front, VK_LEFT, times, None)
}

/// A keyword that was just typed.
pub struct Typed {
    pub keyword: String,
    pub front: isize,
    now: Arc<AtomicU64>,
    presses: u64,
}

impl Typed {
    /// Another key or click came since.
    fn is_old(&self) -> bool {
        self.now.load(Ordering::SeqCst) != self.presses
    }
}

// ---- Matching ----

/// The last typed letters, compared with the keywords.
pub struct Letters {
    keywords: Vec<Vec<char>>,
    typed: VecDeque<char>,
    most: usize,
    cut: bool,
}

impl Letters {
    pub fn new(keywords: Vec<String>) -> Self {
        let mut keywords: Vec<Vec<char>> =
            keywords.iter().map(|word| word.chars().collect()).filter(|word: &Vec<char>| !word.is_empty()).collect();
        keywords.sort_by_key(|word| std::cmp::Reverse(word.len()));
        let most = keywords.first().map_or(0, |word| word.len() + 1);
        Self { keywords, typed: VecDeque::with_capacity(most + 1), most, cut: false }
    }

    /// Adds a letter.
    pub fn letter(&mut self, c: char) -> Option<String> {
        if self.most == 0 {
            return None;
        }
        self.typed.push_back(c);
        if self.typed.len() > self.most {
            self.typed.pop_front();
            self.cut = true;
        }
        let found = self.keywords.iter().find(|word| self.ends_with(word))?.iter().collect();
        self.reset();
        Some(found)
    }

    fn ends_with(&self, word: &[char]) -> bool {
        let Some(start) = self.typed.len().checked_sub(word.len()) else { return false };
        if !self.typed.iter().skip(start).eq(word) {
            return false;
        }
        let inside_a_word = match start.checked_sub(1) {
            Some(before) => self.typed[before].is_alphanumeric(),
            None => self.cut,
        };
        !(word[0].is_alphanumeric() && inside_a_word)
    }

    pub fn back(&mut self) {
        self.typed.pop_back();
    }

    pub fn reset(&mut self) {
        self.typed.iter_mut().for_each(|c| *c = '\0');
        self.typed.clear();
        self.cut = false;
    }
}

// ---- From keys to letters ----

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Held {
    shift: bool,
    ctrl: bool,
    alt: bool,
    win: bool,
    caps: bool,
}

#[derive(Debug, PartialEq)]
enum Meaning {
    Nothing,
    Forget,
    Back,
    Letter,
}

/// What a key means before the keyboard layout is asked.
fn meaning(key: VIRTUAL_KEY, held: Held) -> Meaning {
    match key {
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_RMENU | VK_CAPITAL
        | VK_NUMLOCK | VK_SCROLL => Meaning::Nothing,
        VK_LWIN | VK_RWIN | VK_LMENU | VK_MENU => Meaning::Forget,
        _ if held.win || held.ctrl != held.alt => Meaning::Forget,
        VK_BACK if held.ctrl => Meaning::Forget,
        VK_BACK => Meaning::Back,
        _ => Meaning::Letter,
    }
}

#[derive(Debug, PartialEq)]
enum Written {
    Letters(String),
    Accent(char),
    Other,
}

fn written(count: i32, units: &[u16]) -> Written {
    let text = String::from_utf16_lossy(&units[..(count.unsigned_abs() as usize).min(units.len())]);
    match text.chars().next() {
        Some(accent) if count < 0 => Written::Accent(accent),
        Some(_) if count > 0 && !text.chars().any(char::is_control) => Written::Letters(text),
        _ => Written::Other,
    }
}

/// Asks the layout of the app in front, without touching its accent that may be waiting.
fn ask_layout(key: VIRTUAL_KEY, scan: u32, held: Held, front: HWND) -> Written {
    const LEAVE_KEYBOARD_ALONE: u32 = 4;
    let mut state = [0u8; 256];
    for (which, down) in [(VK_SHIFT, held.shift), (VK_CONTROL, held.ctrl), (VK_MENU, held.alt)] {
        state[which.0 as usize] = if down { 0x80 } else { 0 };
    }
    state[VK_CAPITAL.0 as usize] = held.caps as u8;
    let mut units = [0u16; 8];
    let count = unsafe {
        let mut layout = GetKeyboardLayout(GetWindowThreadProcessId(front, None));
        if layout.is_invalid() {
            layout = GetKeyboardLayout(0);
        }
        ToUnicodeEx(key.0 as u32, scan, &state, &mut units, LEAVE_KEYBOARD_ALONE, Some(layout))
    };
    written(count, &units)
}

/// What an accent key and the letter after it write together.
fn with_accent(accent: char, letter: char) -> String {
    if letter == ' ' {
        return accent.to_string();
    }
    let apart = format!("{accent}{letter}");
    let mark = match accent {
        '`' => '\u{300}',
        '´' | '\'' => '\u{301}',
        '^' => '\u{302}',
        '~' => '\u{303}',
        '¨' | '"' => '\u{308}',
        '°' => '\u{30A}',
        'ˇ' => '\u{30C}',
        '¸' => '\u{327}',
        _ => return apart,
    };
    let units: Vec<u16> = [letter, mark].iter().collect::<String>().encode_utf16().collect();
    let mut joined = [0u16; 16];
    let length = unsafe { NormalizeString(NormalizationC, &units, Some(&mut joined)) };
    let joined = String::from_utf16_lossy(&joined[..length.clamp(0, 16) as usize]);
    if joined.chars().count() == 1 {
        joined
    } else {
        apart
    }
}

// ---- Watching ----

enum Event {
    Key { key: VIRTUAL_KEY, scan: u32, held: Held },
    Forget,
}

const NEWS: u32 = WM_APP + 1;
const MOST_WAITING: usize = 256;

thread_local! {
    static WAITING: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
}

fn note(event: Event) {
    WAITING.with(|waiting| {
        let Ok(mut waiting) = waiting.try_borrow_mut() else { return };
        if waiting.len() >= MOST_WAITING {
            waiting.clear();
            waiting.push_back(Event::Forget);
        }
        waiting.push_back(event);
    });
    let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), NEWS, WPARAM(0), LPARAM(0)) };
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        let seen = &*(l.0 as *const KBDLLHOOKSTRUCT);
        if !seen.flags.contains(LLKHF_INJECTED) {
            let held = Held {
                shift: is_down(VK_SHIFT),
                ctrl: is_down(VK_CONTROL),
                alt: is_down(VK_MENU),
                win: is_down(VK_LWIN) || is_down(VK_RWIN),
                caps: GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0,
            };
            note(Event::Key { key: VIRTUAL_KEY(seen.vkCode as u16), scan: seen.scanCode, held });
        }
    }
    CallNextHookEx(None, code, w, l)
}

unsafe extern "system" fn on_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let pressed = matches!(w.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN);
    if code == HC_ACTION as i32 && pressed {
        note(Event::Forget);
    }
    CallNextHookEx(None, code, w, l)
}

unsafe extern "system" fn on_other_window(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    note(Event::Forget);
}

struct Hooks {
    keys: HHOOK,
    mouse: HHOOK,
    windows: HWINEVENTHOOK,
}

impl Hooks {
    fn new() -> Option<Self> {
        unsafe {
            let module = GetModuleHandleW(None).ok()?;
            let keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(module.into()), 0).ok()?;
            let Ok(mouse) = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), Some(module.into()), 0) else {
                let _ = UnhookWindowsHookEx(keys);
                return None;
            };
            let front = EVENT_SYSTEM_FOREGROUND;
            let windows = SetWinEventHook(front, front, None, Some(on_other_window), 0, 0, WINEVENT_OUTOFCONTEXT);
            Some(Self { keys, mouse, windows })
        }
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWindowsHookEx(self.keys);
            let _ = UnhookWindowsHookEx(self.mouse);
            if !self.windows.is_invalid() {
                let _ = UnhookWinEvent(self.windows);
            }
        }
    }
}

struct Match {
    keyword: String,
    front: isize,
    presses: u64,
    at: Instant,
}

/// Turns what the hooks saw into matches.
struct Listener {
    letters: Letters,
    accent: Option<char>,
    front: HWND,
    front_is_ours: bool,
    presses: Arc<AtomicU64>,
    matches: Sender<Match>,
}

impl Listener {
    fn forget(&mut self) {
        self.letters.reset();
        self.accent = None;
    }

    fn event(&mut self, event: Event) {
        let Event::Key { key, scan, held } = event else {
            self.presses.fetch_add(1, Ordering::SeqCst);
            return self.forget();
        };
        let what = meaning(key, held);
        if what == Meaning::Nothing {
            return;
        }
        let presses = self.presses.fetch_add(1, Ordering::SeqCst) + 1;
        let front = unsafe { GetForegroundWindow() };
        if front != self.front {
            self.forget();
            self.front = front;
            let mut process = 0;
            unsafe { GetWindowThreadProcessId(front, Some(&mut process)) };
            self.front_is_ours = process == unsafe { GetCurrentProcessId() };
        }
        if self.front_is_ours || front.is_invalid() {
            return;
        }
        let text = match what {
            Meaning::Letter => match ask_layout(key, scan, held, front) {
                Written::Letters(text) => match (self.accent.take(), text.chars().next()) {
                    (Some(accent), Some(first)) => with_accent(accent, first) + &text[first.len_utf8()..],
                    _ => text,
                },
                Written::Accent(accent) => match self.accent.take() {
                    Some(before) => format!("{before}{accent}"),
                    None => {
                        self.accent = Some(accent);
                        return;
                    }
                },
                Written::Other => return self.forget(),
            },
            Meaning::Back => {
                if self.accent.take().is_none() {
                    self.letters.back();
                }
                return;
            }
            _ => return self.forget(),
        };
        for c in text.chars() {
            if let Some(keyword) = self.letters.letter(c) {
                let _ = self.matches.send(Match { keyword, front: front.0 as isize, presses, at: Instant::now() });
            }
        }
    }
}

/// Is the focus in a password box?
fn in_password_box(front: HWND, automation: Option<&IUIAutomation2>) -> bool {
    let mut facts = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe {
        let thread = GetWindowThreadProcessId(front, None);
        if GetGUIThreadInfo(thread, &mut facts).is_ok() && !facts.hwndFocus.is_invalid() {
            let mut class = [0u16; 128];
            let length = GetClassNameW(facts.hwndFocus, &mut class).max(0) as usize;
            let is_text_box = String::from_utf16_lossy(&class[..length]).to_lowercase().contains("edit");
            if is_text_box && GetWindowLongPtrW(facts.hwndFocus, GWL_STYLE) & ES_PASSWORD as isize != 0 {
                return true;
            }
        }
        let Some(automation) = automation else {
            return true;
        };
        let ask = || automation.GetFocusedElement().and_then(|element| element.CurrentIsPassword());
        ask().or_else(|_| ask()).map_or(true, |password| password.as_bool())
    }
}

/// Asks about the password box and tells the owner.
fn tell(matches: Receiver<Match>, presses: Arc<AtomicU64>, found: impl Fn(Typed)) {
    const ASK_MS: u32 = 200;
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let automation = unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }
        .and_then(|automation| automation.cast::<IUIAutomation2>())
        .ok();
    if let Some(automation) = &automation {
        unsafe {
            let _ = automation.SetConnectionTimeout(ASK_MS);
            let _ = automation.SetTransactionTimeout(ASK_MS);
        }
    }
    for one in matches {
        std::thread::sleep(Duration::from_millis(15));
        let front = HWND(one.front as _);
        if in_password_box(front, automation.as_ref()) {
            continue;
        }
        let still_there = unsafe { GetForegroundWindow() } == front
            && presses.load(Ordering::SeqCst) == one.presses
            && one.at.elapsed() < Duration::from_secs(1);
        if still_there {
            found(Typed { keyword: one.keyword, front: one.front, now: presses.clone(), presses: one.presses });
        }
    }
    drop(automation);
    if com {
        unsafe { CoUninitialize() };
    }
}

static WATCHING: AtomicBool = AtomicBool::new(false);

/// Held by the one watcher there may be.
struct Only;

impl Only {
    fn new() -> Option<Self> {
        (!WATCHING.swap(true, Ordering::SeqCst)).then_some(Self)
    }
}

impl Drop for Only {
    fn drop(&mut self) {
        WATCHING.store(false, Ordering::SeqCst);
    }
}

fn watch(mut listener: Listener, changes: Receiver<Vec<String>>, ready: impl FnOnce(Option<u32>)) {
    let mut message = MSG::default();
    let hooks = unsafe {
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        Hooks::new()
    };
    ready(hooks.as_ref().map(|_| unsafe { GetCurrentThreadId() }));
    if hooks.is_none() {
        return;
    }
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        unsafe { DispatchMessageW(&message) };
        if let Some(keywords) = changes.try_iter().last() {
            listener.forget();
            listener.letters = Letters::new(keywords);
        }
        while let Some(event) = WAITING.with(|waiting| waiting.borrow_mut().pop_front()) {
            listener.event(event);
        }
    }
}

/// Watches typed keys for snippet keywords.
pub struct Watcher {
    thread: u32,
    changes: Sender<Vec<String>>,
    presses: Arc<AtomicU64>,
    hooks: Option<JoinHandle<()>>,
    teller: Option<JoinHandle<()>>,
}

impl Watcher {
    /// `found` runs on a thread of its own.
    pub fn start(keywords: Vec<String>, found: impl Fn(Typed) + Send + 'static) -> Option<Self> {
        let only = Only::new()?;
        let presses = Arc::new(AtomicU64::new(0));
        let (matches, matched) = channel();
        let (changes, changed) = channel();
        let (send, receive) = sync_channel(1);
        let (seen, counted) = (presses.clone(), presses.clone());
        let hooks = std::thread::Builder::new()
            .name("rutova-keywords".into())
            .spawn(move || {
                let _only = only;
                let listener = Listener {
                    letters: Letters::new(keywords),
                    accent: None,
                    front: HWND::default(),
                    front_is_ours: false,
                    presses: seen,
                    matches,
                };
                watch(listener, changed, |thread| {
                    let _ = send.send(thread);
                });
            })
            .ok()?;
        let Ok(Some(thread)) = receive.recv() else {
            let _ = hooks.join();
            return None;
        };
        let teller =
            std::thread::Builder::new().name("rutova-found".into()).spawn(move || tell(matched, counted, found));
        let watcher = Self { thread, changes, presses, hooks: Some(hooks), teller: teller.ok() };
        watcher.teller.is_some().then_some(watcher)
    }

    pub fn change(&self, keywords: Vec<String>) {
        if self.changes.send(keywords).is_ok() {
            let _ = unsafe { PostThreadMessageW(self.thread, NEWS, WPARAM(0), LPARAM(0)) };
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.presses.fetch_add(1, Ordering::SeqCst);
        if let Some(hooks) = self.hooks.take() {
            while !hooks.is_finished()
                && unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) }.is_err()
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            let _ = hooks.join();
        }
        if let Some(teller) = self.teller.take() {
            if teller.thread().id() != std::thread::current().id() {
                let _ = teller.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letters(keywords: &[&str]) -> Letters {
        Letters::new(keywords.iter().map(|word| word.to_string()).collect())
    }

    /// Types it all.
    fn typed(letters: &mut Letters, text: &str) -> Vec<String> {
        let mut found = Vec::new();
        for c in text.chars() {
            match c {
                '<' => letters.back(),
                '|' => letters.reset(),
                c => found.extend(letters.letter(c)),
            }
        }
        found
    }

    #[test]
    fn a_keyword_is_found_with_its_last_letter() {
        let mut one = letters(&[";mail"]);
        assert_eq!(typed(&mut one, "hi ;mai"), [""; 0]);
        assert_eq!(one.letter('l').as_deref(), Some(";mail"));
        assert_eq!(typed(&mut one, "l;mail ;mail"), [";mail", ";mail"]);
    }

    #[test]
    fn capital_letters_count() {
        assert_eq!(typed(&mut letters(&["Sig"]), "sig SIG Sig"), ["Sig"]);
    }

    #[test]
    fn a_word_keyword_is_not_found_inside_a_word() {
        let mut one = letters(&["sig"]);
        assert_eq!(typed(&mut one, "design 1sig äsig"), [""; 0]);
        assert_eq!(typed(&mut one, " sig"), ["sig"]);
        assert_eq!(typed(&mut one, "|sig"), ["sig"]);
        assert_eq!(typed(&mut one, "(sig"), ["sig"]);
        assert_eq!(typed(&mut letters(&["@@"]), "me@@"), ["@@"]);
    }

    #[test]
    fn the_longest_keyword_wins() {
        assert_eq!(typed(&mut letters(&["!r", "!!r", "r"]), "!!r"), ["!!r"]);
        assert_eq!(typed(&mut letters(&[";a", ";ab"]), ";ab"), [";a"]);
    }

    #[test]
    fn backspace_takes_back_one_letter() {
        assert_eq!(typed(&mut letters(&["sig"]), "sih<g"), ["sig"]);
        assert_eq!(typed(&mut letters(&["sig"]), "<<sig"), ["sig"]);
        assert_eq!(typed(&mut letters(&["sig"]), "sig<"), ["sig"]);
    }

    #[test]
    fn letters_that_were_let_go_still_count_as_a_word() {
        assert_eq!(typed(&mut letters(&["sig"]), "hello<<<<sig"), [""; 0]);
        assert_eq!(typed(&mut letters(&["sig"]), "hello<<<< sig"), ["sig"]);
        assert_eq!(typed(&mut letters(&["sig"]), "hello|sig"), ["sig"]);
    }

    #[test]
    fn forgetting_breaks_a_keyword() {
        assert_eq!(typed(&mut letters(&["sig"]), "si|g"), [""; 0]);
    }

    #[test]
    fn no_more_letters_are_held_than_needed() {
        let mut one = letters(&["abc", "", "xy"]);
        typed(&mut one, &"some long private text ".repeat(20));
        assert_eq!(one.typed.len(), 4);
        for keywords in [&[][..], &[""][..]] {
            let mut none = letters(keywords);
            assert_eq!(typed(&mut none, "anything<|x"), [""; 0]);
            assert!(none.typed.is_empty());
        }
    }

    #[test]
    fn shortcuts_forget_and_altgr_types() {
        let none = Held::default();
        let (ctrl, alt) = (Held { ctrl: true, ..none }, Held { alt: true, ..none });
        let (altgr, win) = (Held { ctrl: true, alt: true, ..none }, Held { win: true, ..none });
        let a = VIRTUAL_KEY(0x41);
        assert_eq!(meaning(a, none), Meaning::Letter);
        assert_eq!(meaning(a, Held { shift: true, caps: true, ..none }), Meaning::Letter);
        assert_eq!(meaning(a, altgr), Meaning::Letter);
        for held in [ctrl, alt, win] {
            assert_eq!(meaning(a, held), Meaning::Forget);
            assert_eq!(meaning(VK_BACK, held), Meaning::Forget);
        }
        assert_eq!(meaning(VK_BACK, none), Meaning::Back);
        for key in [VK_LSHIFT, VK_LCONTROL, VK_RMENU, VK_CAPITAL] {
            assert_eq!(meaning(key, altgr), Meaning::Nothing);
        }
        for key in [VK_LWIN, VK_LMENU] {
            assert_eq!(meaning(key, none), Meaning::Forget);
        }
    }

    #[test]
    fn only_real_letters_are_letters() {
        let units = |text: &str| text.encode_utf16().chain([0; 4]).collect::<Vec<u16>>();
        assert_eq!(written(1, &units("é")), Written::Letters("é".into()));
        assert_eq!(written(2, &units("🎉")), Written::Letters("🎉".into()));
        assert_eq!(written(-1, &units("^")), Written::Accent('^'));
        assert_eq!(written(0, &units("")), Written::Other);
        for control in ["\r", "\t", "\u{1b}", "\u{8}", "\u{7f}"] {
            assert_eq!(written(1, &units(control)), Written::Other);
        }
    }

    #[test]
    fn arrows_enter_and_the_like_write_nothing() {
        for key in [0x1B, 0x09, 0x0D, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2E, 0x70] {
            assert_eq!(ask_layout(VIRTUAL_KEY(key), 0, Held::default(), HWND::default()), Written::Other, "{key}");
        }
        assert_eq!(ask_layout(VIRTUAL_KEY(0x20), 0, Held::default(), HWND::default()), Written::Letters(" ".into()));
    }

    #[test]
    fn an_accent_joins_its_letter() {
        assert_eq!(with_accent('´', 'e'), "é");
        assert_eq!(with_accent('\'', 'e'), "é");
        assert_eq!(with_accent('^', 'O'), "Ô");
        assert_eq!(with_accent('\'', ' '), "'");
        assert_eq!(with_accent('\'', 't'), "'t");
        assert_eq!(with_accent('?', 'e'), "?e");
    }

    #[test]
    fn an_emoji_is_typed_in_order() {
        let keys: Vec<(u16, bool)> = letter_keys("a🎉")
            .iter()
            .map(|key| unsafe { (key.Anonymous.ki.wScan, key.Anonymous.ki.dwFlags.contains(KEYEVENTF_KEYUP)) })
            .collect();
        let expected = [0x61, 0xD83C, 0xDF89].iter().flat_map(|unit| [(*unit, false), (*unit, true)]);
        assert_eq!(keys, expected.collect::<Vec<_>>());
    }
}
