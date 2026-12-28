//! The Windows key:

use super::keys::{Event, Press, MASK};

pub const HOLD_MS: u32 = 350;
pub const SEARCH: u16 = 0x97;

const REPEAT_MS: u32 = 1_200;
const LEFT_WIN: u16 = 0x5B;
const RIGHT_WIN: u16 = 0x5C;
const L: u16 = 0x4C;
const ESC: u16 = 0x1B;

/// What a tap does now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tap {
    Search,
    Windows,
    CloseStart,
}

/// `front` is the program in front, and `apps_shown` whether Start shows its apps.
pub fn tap(front: &str, apps_shown: impl FnOnce() -> bool) -> Tap {
    match front.rsplit('\\').next().unwrap_or(front).to_lowercase().as_str() {
        "startmenuexperiencehost.exe" => Tap::Windows,
        "searchhost.exe" if apps_shown() => Tap::Windows,
        "searchhost.exe" => Tap::CloseStart,
        _ => Tap::Search,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    pub swallow: bool,
    pub send: Vec<Press>,
    pub wait: bool,
    pub lock: bool,
}

#[derive(Debug, Clone, Copy)]
struct Held {
    key: u16,
    since: u32,
    heard: u32,
    used: bool,
    opened: bool,
}

#[derive(Debug, Default)]
pub struct WinKey {
    held: Option<Held>,
}

impl WinKey {
    /// Not to be asked about keys of our own.
    pub fn event(&mut self, event: Event, is_down: impl Fn(u16) -> bool, tap: impl FnOnce() -> Tap) -> Answer {
        let is_win = matches!(event.key, LEFT_WIN | RIGHT_WIN);
        if event.injected {
            if !is_win && !event.up {
                self.used();
            }
            return Answer::default();
        }
        if !event.up && self.held.is_some_and(|held| !held.used && event.time.wrapping_sub(held.heard) > REPEAT_MS) {
            self.held = None;
        }
        if !is_win {
            return if event.up { Answer::default() } else { self.other(event.key) };
        }
        let up = Press { key: event.key, up: true };
        match (self.held, event.up) {
            (None, true) => Answer::default(),
            (Some(held), _) if held.key != event.key => {
                self.used();
                Answer::default()
            }
            (Some(held), false) if !held.used => {
                self.held = Some(Held { heard: event.time, ..held });
                Answer { swallow: held.opened, ..Default::default() }
            }
            (_, false) => {
                let used = [0x10, 0x11, 0x12].into_iter().any(is_down);
                self.held = Some(Held { key: event.key, since: event.time, heard: event.time, used, opened: false });
                Answer { wait: !used, ..Default::default() }
            }
            (Some(held), true) => {
                self.held = None;
                if held.opened {
                    return Answer { swallow: true, ..Default::default() };
                }
                let quick = !held.used && event.time.wrapping_sub(held.since) < HOLD_MS;
                if !quick || !is_down(event.key) {
                    return Answer::default();
                }
                let press = |key| [false, true].map(|up| Press { key, up }).to_vec();
                let send = match tap() {
                    Tap::Windows => return Answer::default(),
                    Tap::Search => [press(SEARCH), vec![up]].concat(),
                    Tap::CloseStart => [press(MASK), vec![up], press(ESC)].concat(),
                };
                Answer { swallow: true, send, ..Default::default() }
            }
        }
    }

    fn used(&mut self) {
        if let Some(held) = &mut self.held {
            held.used = true;
        }
    }

    fn other(&mut self, key: u16) -> Answer {
        let Some(held) = &mut self.held else {
            return Answer::default();
        };
        held.used = true;
        if !std::mem::take(&mut held.opened) {
            return Answer::default();
        }
        if key == L {
            return Answer { swallow: true, lock: true, ..Default::default() };
        }
        let send = [held.key, key].map(|key| Press { key, up: false }).to_vec();
        Answer { swallow: true, send, ..Default::default() }
    }

    /// Its time is over.
    pub fn hold(&mut self, is_down: impl Fn(u16) -> bool) -> Vec<Press> {
        if self.held.is_some_and(|held| !held.used && !held.opened && !is_down(held.key)) {
            self.held = None;
        }
        match &mut self.held {
            Some(held) if !held.used && !held.opened => {
                held.opened = true;
                vec![Press { key: held.key, up: true }]
            }
            _ => Vec::new(),
        }
    }

    /// The screen was locked, or the hook is new.
    pub fn reset(&mut self) {
        self.held = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: u16 = 0x45;

    fn event(key: u16, up: bool, time: u32) -> Event {
        Event { key, scan: 0, up, time, injected: false }
    }

    fn ask(win: &mut WinKey, key: u16, up: bool, time: u32) -> Answer {
        win.event(event(key, up, time), |key| key == LEFT_WIN || key == RIGHT_WIN, || Tap::Search)
    }

    fn sent(answer: &[Press]) -> Vec<(u16, bool)> {
        answer.iter().map(|press| (press.key, press.up)).collect()
    }

    #[test]
    fn a_tap_searches_and_keeps_start_closed() {
        for key in [LEFT_WIN, RIGHT_WIN] {
            let mut win = WinKey::default();
            assert_eq!(ask(&mut win, key, false, 100), Answer { wait: true, ..Default::default() });
            let answer = ask(&mut win, key, true, 200);
            assert!(answer.swallow);
            assert_eq!(sent(&answer.send), [(SEARCH, false), (SEARCH, true), (key, true)]);
        }
    }

    #[test]
    fn a_tap_closes_start_and_the_next_one_searches() {
        let host = r"C:\Windows\SystemApps\X\SearchHost.exe";
        assert_eq!(tap(host, || true), Tap::Windows);
        assert_eq!(tap(host, || false), Tap::CloseStart);
        assert_eq!(tap(r"C:\X\StartMenuExperienceHost.exe", || false), Tap::Windows);
        assert_eq!(tap(r"C:\X\brave.exe", || true), Tap::Search);
        assert_eq!(tap("", || true), Tap::Search);
        let mut win = WinKey::default();
        ask(&mut win, LEFT_WIN, false, 0);
        win.hold(|_| true);
        ask(&mut win, LEFT_WIN, true, 600);
        ask(&mut win, LEFT_WIN, false, 1000);
        let answer = win.event(event(LEFT_WIN, true, 1100), |_| true, || tap(host, || true));
        assert_eq!(answer, Answer::default());
        ask(&mut win, LEFT_WIN, false, 2000);
        let answer = win.event(event(LEFT_WIN, true, 2100), |_| true, || tap(host, || false));
        assert!(answer.swallow);
        let keys = [(MASK, false), (MASK, true), (LEFT_WIN, true), (ESC, false), (ESC, true)];
        assert_eq!(sent(&answer.send), keys);
        ask(&mut win, LEFT_WIN, false, 3000);
        assert_eq!(ask(&mut win, LEFT_WIN, true, 3100).send[0].key, SEARCH);
    }

    #[test]
    fn holding_opens_start_once() {
        let mut win = WinKey::default();
        ask(&mut win, LEFT_WIN, false, 0);
        assert!(!ask(&mut win, LEFT_WIN, false, 300).swallow);
        assert_eq!(sent(&win.hold(|_| true)), [(LEFT_WIN, true)]);
        assert!(win.hold(|_| true).is_empty());
        assert!(ask(&mut win, LEFT_WIN, false, 400).swallow);
        let end = ask(&mut win, LEFT_WIN, true, 900);
        assert!(end.swallow && end.send.is_empty());
        assert!(ask(&mut win, LEFT_WIN, false, 1000).wait);
    }

    #[test]
    fn a_late_timer_leaves_start_to_windows() {
        let mut win = WinKey::default();
        ask(&mut win, LEFT_WIN, false, u32::MAX - 100);
        assert_eq!(ask(&mut win, LEFT_WIN, true, HOLD_MS), Answer::default());
    }

    #[test]
    fn combinations_stay_what_they_are() {
        let mut win = WinKey::default();
        ask(&mut win, LEFT_WIN, false, 0);
        for (key, up) in [(E, false), (E, true)] {
            assert_eq!(ask(&mut win, key, up, 50), Answer::default());
        }
        assert!(win.hold(|_| true).is_empty());
        assert_eq!(ask(&mut win, LEFT_WIN, true, 90), Answer::default());
        let mut win = WinKey::default();
        assert!(!win.event(event(LEFT_WIN, false, 0), |key| key == 0x10, || Tap::Search).wait);
        assert_eq!(ask(&mut win, LEFT_WIN, true, 50), Answer::default());
    }

    #[test]
    fn a_slow_combination_still_works_after_start_opened() {
        let mut win = WinKey::default();
        ask(&mut win, LEFT_WIN, false, 0);
        win.hold(|_| true);
        let answer = ask(&mut win, E, false, 800);
        assert!(answer.swallow);
        assert_eq!(sent(&answer.send), [(LEFT_WIN, false), (E, false)]);
        assert_eq!(ask(&mut win, LEFT_WIN, true, 900), Answer::default());
    }

    #[test]
    fn a_lost_end_does_not_break_the_next_tap() {
        let mut win = WinKey::default();
        ask(&mut win, LEFT_WIN, false, 0);
        ask(&mut win, 0x4C, false, 50);
        assert!(ask(&mut win, LEFT_WIN, false, 9000).wait);
        assert!(ask(&mut win, LEFT_WIN, true, 9100).swallow);
    }

    #[test]
    fn an_end_nobody_saw_never_catches_later_letters() {
        let mut win = WinKey::default();
        ask(&mut win, LEFT_WIN, false, 0);
        win.hold(|_| true);
        ask(&mut win, LEFT_WIN, false, 500);
        assert_eq!(ask(&mut win, E, false, 60_000), Answer::default());
        assert!(ask(&mut win, LEFT_WIN, false, 60_500).wait);
        let mut win = WinKey::default();
        ask(&mut win, LEFT_WIN, false, 0);
        assert!(win.hold(|_| false).is_empty());
        assert!(ask(&mut win, RIGHT_WIN, false, 900).wait);
        assert!(ask(&mut win, RIGHT_WIN, true, 950).swallow);
    }

    #[test]
    fn a_slow_lock_still_locks() {
        let mut win = WinKey::default();
        ask(&mut win, LEFT_WIN, false, 0);
        win.hold(|_| true);
        let answer = ask(&mut win, L, false, 700);
        assert!(answer.swallow && answer.lock && answer.send.is_empty());
        let mut win = WinKey::default();
        ask(&mut win, LEFT_WIN, false, 0);
        assert_eq!(ask(&mut win, L, false, 90), Answer::default());
    }

    #[test]
    fn a_combination_of_another_program_is_no_tap() {
        let mut win = WinKey::default();
        ask(&mut win, LEFT_WIN, false, 0);
        let sent = Event { injected: true, ..event(E, false, 40) };
        assert_eq!(win.event(sent, |_| true, || Tap::Search), Answer::default());
        assert!(win.hold(|_| true).is_empty());
        assert_eq!(ask(&mut win, LEFT_WIN, true, 90), Answer::default());
    }

    #[test]
    fn it_leaves_alone_what_is_not_for_it() {
        let mut win = WinKey::default();
        ask(&mut win, LEFT_WIN, false, 0);
        assert_eq!(win.event(event(LEFT_WIN, true, 50), |_| true, || Tap::Windows), Answer::default());
        ask(&mut win, LEFT_WIN, false, 100);
        assert!(win.hold(|_| false).is_empty());
        assert_eq!(win.event(event(LEFT_WIN, true, 150), |_| false, || Tap::Search), Answer::default());
        let sent = Event { injected: true, ..event(LEFT_WIN, false, 0) };
        assert_eq!(win.event(sent, |_| true, || Tap::Search), Answer::default());
    }
}
