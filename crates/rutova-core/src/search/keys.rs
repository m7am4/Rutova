//! The hyper key:

/// Which key, and what it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HyperSettings {
    pub key: String,
    pub shift: bool,
    pub tap: Tap,
}

/// What a short press does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tap {
    Nothing,
    Itself,
    Escape,
}

pub const HYPER_KEYS: [&str; 16] = [
    "CapsLock", "RightCtrl", "RightAlt", "RightShift", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10",
    "F11", "F12",
];

const ESCAPE: u16 = 0x1B;
const LEFT_SHIFT: u16 = 0xA0;
const RIGHT_SHIFT: u16 = 0xA1;
const LEFT_CTRL: u16 = 0xA2;
const RIGHT_CTRL: u16 = 0xA3;
const LEFT_ALT: u16 = 0xA4;
const RIGHT_ALT: u16 = 0xA5;
const LEFT_WIN: u16 = 0x5B;
const RIGHT_WIN: u16 = 0x5C;
pub const MASK: u16 = 0xE8;
const ALTGR_CTRL: u32 = 0x21D;

const TAP_MS: u32 = 300;
const REPEAT_MS: u32 = 1_200;

/// Windows' number for a name from `HYPER_KEYS`, in any case of letters.
pub fn hyper_key(name: &str) -> Option<u16> {
    let name = HYPER_KEYS.iter().find(|one| one.eq_ignore_ascii_case(name.trim()))?;
    Some(match *name {
        "CapsLock" => 0x14,
        "RightCtrl" => RIGHT_CTRL,
        "RightAlt" => RIGHT_ALT,
        "RightShift" => RIGHT_SHIFT,
        f => 0x6F + f[1..].parse::<u16>().ok()?,
    })
}

/// What the keyboard hook saw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub key: u16,
    pub scan: u32,
    pub up: bool,
    pub time: u32,
    pub injected: bool,
}

/// One key to send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Press {
    pub key: u16,
    pub up: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    pub swallow: bool,
    pub send: Vec<Press>,
}

fn down(key: u16) -> Press {
    Press { key, up: false }
}

fn up(key: u16) -> Press {
    Press { key, up: true }
}

fn is_modifier(key: u16) -> bool {
    matches!(key, 0x10..=0x12 | LEFT_WIN | RIGHT_WIN | LEFT_SHIFT..=RIGHT_ALT)
}

type Heard = Vec<(u16, u32)>;

fn is_fresh(heard: &Heard, key: u16, time: u32) -> bool {
    heard.iter().any(|(one, at)| *one == key && time.wrapping_sub(*at) <= REPEAT_MS)
}

fn hear(heard: &mut Heard, key: u16, time: u32) {
    match heard.iter_mut().find(|(one, _)| *one == key) {
        Some(one) => one.1 = time,
        None => heard.push((key, time)),
    }
}

fn forget(heard: &mut Heard, key: u16) {
    heard.retain(|(one, _)| *one != key);
}

#[derive(Debug)]
pub struct Keys {
    key: u16,
    shift: bool,
    tap: Tap,
    held: Option<(u32, u32)>,
    used: bool,
    repeats: bool,
    last: bool,
    plain: Heard,
    with: Heard,
    ours: Vec<u16>,
}

impl Keys {
    /// None when it is off.
    pub fn new(settings: &HyperSettings) -> Option<Self> {
        Some(Self::with_key(hyper_key(&settings.key)?, settings.shift, settings.tap))
    }

    /// With any key of Windows, for tests that must not touch a real one.
    pub fn with_key(key: u16, shift: bool, tap: Tap) -> Self {
        let (plain, with, ours) = (Vec::with_capacity(16), Vec::with_capacity(16), Vec::with_capacity(4));
        Self { key, shift, tap, held: None, used: false, repeats: false, last: false, plain, with, ours }
    }

    /// Something is held, by the user or by us.
    pub fn is_busy(&self) -> bool {
        self.held.is_some() || !self.ours.is_empty()
    }

    /// Keys of ours are down, so `check` has to be asked now and then.
    pub fn holds(&self) -> bool {
        !self.ours.is_empty()
    }

    /// `is_down` says what Windows believes about a key now.
    pub fn event(&mut self, event: Event, is_down: impl Fn(u16) -> bool) -> Answer {
        if event.injected {
            return Answer::default();
        }
        if event.key == self.key {
            let known = event.up && is_down(self.key);
            return self.hyper(event, known);
        }
        if self.key == RIGHT_ALT && event.key == LEFT_CTRL && event.scan == ALTGR_CTRL {
            return Answer { swallow: true, send: Vec::new() };
        }
        let last = std::mem::replace(&mut self.last, false);
        if event.up {
            return self.other_up(event.key);
        }
        if let Some((_, heard)) = self.held {
            if last && self.repeats && event.time.wrapping_sub(heard) > REPEAT_MS {
                self.held = None;
                let mut send = self.let_go();
                let answer = self.other_down(event, is_down);
                send.extend(answer.send);
                return Answer { send, ..answer };
            }
        }
        self.other_down(event, is_down)
    }

    fn hyper(&mut self, event: Event, known: bool) -> Answer {
        let mut answer = Answer { swallow: !known, send: Vec::new() };
        match (event.up, self.held) {
            (false, None) => {
                self.held = Some((event.time, event.time));
                (self.used, self.last) = (false, true);
            }
            (false, Some((since, heard))) => {
                if self.last {
                    let new = self.repeats && event.time.wrapping_sub(heard) > REPEAT_MS;
                    self.repeats = true;
                    self.held = Some((if new { event.time } else { since }, event.time));
                    self.used &= !new;
                } else {
                    self.held = Some((since, event.time));
                }
                self.last = true;
            }
            (true, None) => answer.swallow = false,
            (true, Some((since, _))) => {
                answer.send = self.let_go();
                if !self.used && !known && event.time.wrapping_sub(since) <= TAP_MS {
                    match self.tap {
                        Tap::Nothing => {}
                        Tap::Itself => answer.send.extend([down(self.key), up(self.key)]),
                        Tap::Escape => answer.send.extend([down(ESCAPE), up(ESCAPE)]),
                    }
                }
                self.held = None;
                self.last = false;
            }
        }
        answer
    }

    fn other_up(&mut self, key: u16) -> Answer {
        forget(&mut self.plain, key);
        forget(&mut self.with, key);
        self.ours.retain(|one| *one != key);
        let send = if self.with.is_empty() { self.let_go() } else { Vec::new() };
        Answer { swallow: false, send }
    }

    fn other_down(&mut self, event: Event, is_down: impl Fn(u16) -> bool) -> Answer {
        let Event { key, time, .. } = event;
        if is_modifier(key) {
            self.used = true;
            return Answer::default();
        }
        if is_fresh(&self.plain, key, time) {
            hear(&mut self.plain, key, time);
            return Answer::default();
        }
        if self.held.is_none() {
            if is_fresh(&self.with, key, time) {
                hear(&mut self.with, key, time);
                return Answer { swallow: true, send: Vec::new() };
            }
            forget(&mut self.with, key);
            hear(&mut self.plain, key, time);
            return Answer::default();
        }
        self.used = true;
        forget(&mut self.plain, key);
        hear(&mut self.with, key, time);
        Answer { swallow: false, send: self.press(is_down) }
    }

    /// Sends what is not down yet.
    fn press(&mut self, is_down: impl Fn(u16) -> bool) -> Vec<Press> {
        let groups = [
            (true, [LEFT_CTRL, RIGHT_CTRL]),
            (true, [LEFT_ALT, RIGHT_ALT]),
            (self.shift, [LEFT_SHIFT, RIGHT_SHIFT]),
            (true, [LEFT_WIN, RIGHT_WIN]),
        ];
        let mut send = Vec::new();
        for (wanted, sides) in groups {
            if wanted && !self.ours.contains(&sides[0]) && !sides.into_iter().any(&is_down) {
                self.ours.push(sides[0]);
                send.push(down(sides[0]));
            }
        }
        if !send.is_empty() {
            send.extend([down(MASK), up(MASK)]);
        }
        send
    }

    /// Everything of ours comes up.
    fn let_go(&mut self) -> Vec<Press> {
        if self.ours.is_empty() {
            return Vec::new();
        }
        let ours = std::mem::take(&mut self.ours);
        [down(MASK), up(MASK)].into_iter().chain(ours.into_iter().rev().map(up)).collect()
    }

    /// To be asked while `holds`:
    pub fn check(&mut self, is_down: impl Fn(u16) -> bool) -> Vec<Press> {
        if self.with.iter().any(|(key, _)| is_down(*key)) {
            return Vec::new();
        }
        self.with.clear();
        self.let_go()
    }

    /// Lets go of everything and starts anew:
    pub fn reset(&mut self) -> Vec<Press> {
        let send = self.let_go();
        self.held = None;
        (self.used, self.last) = (false, false);
        self.plain.clear();
        self.with.clear();
        send
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    const CAPS: u16 = 0x14;
    const X: u16 = 0x58;
    const Y: u16 = 0x59;

    /// A PC with keyboards:
    struct Pc {
        keys: Keys,
        time: u32,
        down: BTreeSet<u16>,
        caps_light: bool,
        seen: Vec<String>,
        blind: bool,
        pressed: Vec<(u16, Vec<u16>)>,
    }

    fn pc(key: &str, shift: bool, tap: Tap) -> Pc {
        let keys = Keys::new(&HyperSettings { key: key.into(), shift, tap }).unwrap();
        Pc {
            keys,
            time: u32::MAX - 700,
            down: BTreeSet::new(),
            caps_light: false,
            seen: Vec::new(),
            blind: false,
            pressed: Vec::new(),
        }
    }

    impl Pc {
        fn apply(&mut self, press: Press) {
            if press.up {
                self.down.remove(&press.key);
            } else {
                if press.key == CAPS && !self.down.contains(&CAPS) {
                    self.caps_light = !self.caps_light;
                }
                if !is_modifier(press.key) {
                    let mods = self.down.iter().copied().filter(|key| is_modifier(*key)).collect();
                    self.pressed.push((press.key, mods));
                }
                self.down.insert(press.key);
            }
            self.seen.push(format!("{}{:X}", if press.up { "-" } else { "+" }, press.key));
        }

        fn send(&mut self, send: Vec<Press>) {
            for press in send {
                let back = Event { key: press.key, scan: 0, up: press.up, time: self.time, injected: true };
                assert_eq!(self.keys.event(back, |_| false), Answer::default());
                self.apply(press);
            }
        }

        fn event(&mut self, key: u16, up: bool, scan: u32) {
            let press = Press { key, up };
            if self.blind {
                return self.apply(press);
            }
            let event = Event { key, scan, up, time: self.time, injected: false };
            let down = self.down.clone();
            let answer = self.keys.event(event, |key| down.contains(&key));
            self.send(answer.send);
            if !answer.swallow {
                self.apply(press);
            }
        }

        fn press(&mut self, key: u16) -> &mut Self {
            self.event(key, false, 0);
            self
        }

        fn release(&mut self, key: u16) -> &mut Self {
            self.event(key, true, 0);
            self
        }

        fn wait(&mut self, ms: u32) -> &mut Self {
            self.time = self.time.wrapping_add(ms);
            self
        }

        fn check(&mut self) {
            let down = self.down.clone();
            let send = self.keys.check(|key| down.contains(&key));
            self.send(send);
        }

        fn reset(&mut self) {
            let send = self.keys.reset();
            self.send(send);
        }

        fn seen(&mut self) -> String {
            std::mem::take(&mut self.seen).join(" ")
        }

        fn quiet(&mut self) {
            assert!(self.down.is_empty(), "still down: {:X?}", self.down);
            assert!(!self.keys.holds());
            assert_eq!(self.seen(), "");
        }
    }

    #[test]
    fn names_give_keys() {
        assert_eq!(hyper_key("capslock "), Some(0x14));
        assert_eq!(hyper_key("RightAlt"), Some(0xA5));
        assert_eq!((hyper_key("F1"), hyper_key("F12")), (Some(0x70), Some(0x7B)));
        assert!(HYPER_KEYS.iter().all(|name| hyper_key(name).is_some()));
        for off in ["", "A", "F13", "Enter", "LeftCtrl", "F"] {
            assert!(Keys::new(&HyperSettings { key: off.into(), shift: false, tap: Tap::Nothing }).is_none(), "{off}");
        }
    }

    #[test]
    fn a_tap_does_what_was_chosen() {
        for (tap, out, light) in [(Tap::Nothing, "", false), (Tap::Itself, "+14 -14", true), (Tap::Escape, "+1B -1B", false)] {
            let mut pc = pc("CapsLock", false, tap);
            pc.press(CAPS).wait(80).release(CAPS);
            assert_eq!((pc.seen().as_str(), pc.caps_light), (out, light));
            pc.quiet();
        }
    }

    #[test]
    fn a_long_press_alone_does_nothing() {
        let mut pc = pc("CapsLock", true, Tap::Itself);
        pc.press(CAPS).wait(500);
        for _ in 0..50 {
            pc.press(CAPS).wait(30);
        }
        pc.release(CAPS);
        pc.quiet();
        assert!(!pc.caps_light);
    }

    #[test]
    fn with_a_key_it_is_ctrl_alt_and_win() {
        let mut one = pc("CapsLock", false, Tap::Escape);
        one.press(CAPS).wait(20).press(X).wait(20).release(X).wait(20).release(CAPS);
        assert_eq!(one.seen(), "+A2 +A4 +5B +E8 -E8 +58 +E8 -E8 -5B -A4 -A2 -58");
        one.quiet();
        let mut two = pc("F5", true, Tap::Itself);
        two.press(0x74).press(X).release(X).press(Y).release(Y).release(0x74);
        assert!(two.pressed.contains(&(X, vec![0x5B, 0xA0, 0xA2, 0xA4])));
        assert!(two.pressed.contains(&(Y, vec![0x5B, 0xA0, 0xA2, 0xA4])));
        two.seen.clear();
        two.quiet();
    }

    #[test]
    fn any_order_of_letting_go_is_fine() {
        let mut pc = pc("CapsLock", false, Tap::Itself);
        pc.press(CAPS).press(X).release(CAPS);
        assert_eq!(pc.down, BTreeSet::from([X]));
        pc.seen.clear();
        for _ in 0..5 {
            pc.wait(33).press(X);
        }
        assert_eq!(pc.seen(), "");
        pc.release(X);
        assert_eq!(pc.seen(), "-58");
        pc.quiet();
        pc.wait(10).press(X).release(X);
        assert_eq!(pc.seen(), "+58 -58");
        assert!(!pc.caps_light);
    }

    #[test]
    fn two_keys_with_it() {
        let mut pc = pc("CapsLock", false, Tap::Nothing);
        pc.press(CAPS).press(X).press(Y).release(X);
        assert!(pc.down.contains(&LEFT_WIN));
        pc.release(Y);
        assert!(pc.down.is_empty());
        pc.release(CAPS);
        pc.seen.clear();
        pc.quiet();
    }

    #[test]
    fn repeats_keep_their_meaning() {
        let mut pc = pc("CapsLock", false, Tap::Nothing);
        pc.press(X).wait(20).press(CAPS).wait(20).press(X);
        assert_eq!(pc.pressed.last(), Some(&(X, vec![])));
        pc.release(X).wait(20).press(X).wait(500);
        assert_eq!(pc.pressed.last(), Some(&(X, vec![0x5B, 0xA2, 0xA4])));
        let before = pc.seen.len();
        pc.press(X).wait(30).press(X);
        assert_eq!(pc.seen[before..], ["+58", "+58"]);
        pc.release(X).release(CAPS);
        pc.seen.clear();
        pc.quiet();
    }

    #[test]
    fn keys_the_user_holds_stay_theirs() {
        let mut pc = pc("CapsLock", true, Tap::Escape);
        pc.press(RIGHT_CTRL).press(LEFT_SHIFT).press(CAPS).press(X);
        assert_eq!(pc.pressed.last(), Some(&(X, vec![0x5B, 0xA0, 0xA3, 0xA4])));
        pc.release(X).release(CAPS);
        assert_eq!(pc.down, BTreeSet::from([RIGHT_CTRL, LEFT_SHIFT]));
        pc.release(RIGHT_CTRL).release(LEFT_SHIFT);
        pc.seen.clear();
        pc.quiet();
        pc.press(CAPS).press(LEFT_ALT).release(LEFT_ALT).release(CAPS);
        assert_eq!(pc.seen(), "+A4 -A4");
        pc.press(CAPS).press(X).press(LEFT_CTRL).release(LEFT_CTRL).press(X);
        assert!(pc.down.contains(&LEFT_CTRL));
        pc.release(CAPS).release(X);
        pc.seen.clear();
        pc.quiet();
    }

    #[test]
    fn right_alt_loses_the_ctrl_windows_adds() {
        let mut one = pc("RightAlt", false, Tap::Nothing);
        one.event(LEFT_CTRL, false, ALTGR_CTRL);
        one.press(RIGHT_ALT).press(X);
        assert_eq!(one.pressed.last(), Some(&(X, vec![0x5B, 0xA2, 0xA4])));
        one.release(X);
        one.event(LEFT_CTRL, true, ALTGR_CTRL);
        one.release(RIGHT_ALT);
        one.seen.clear();
        one.quiet();
        let mut other = pc("CapsLock", false, Tap::Nothing);
        other.event(LEFT_CTRL, false, ALTGR_CTRL);
        other.press(RIGHT_ALT).press(0x51);
        assert_eq!(other.pressed.last(), Some(&(0x51, vec![0xA2, 0xA5])));
    }

    #[test]
    fn sent_keys_mean_nothing() {
        let mut pc = pc("CapsLock", false, Tap::Itself);
        for up in [false, true] {
            let sent = Event { key: CAPS, scan: 0, up, time: 0, injected: true };
            assert_eq!(pc.keys.event(sent, |_| false), Answer::default());
        }
        assert!(!pc.keys.is_busy());
        pc.press(CAPS);
        let sent = Event { key: X, scan: 0, up: false, time: 0, injected: true };
        assert_eq!(pc.keys.event(sent, |_| false), Answer::default());
    }

    #[test]
    fn a_lost_hook_leaves_nothing_down() {
        let mut pc = pc("CapsLock", true, Tap::Itself);
        pc.press(CAPS).press(X);
        pc.reset();
        assert_eq!(pc.down, BTreeSet::from([X]));
        pc.blind = true;
        pc.release(X).release(CAPS);
        pc.blind = false;
        pc.seen.clear();
        pc.quiet();
        pc.wait(5_000).press(X).release(X);
        assert_eq!(pc.seen(), "+58 -58");

        pc.press(CAPS).press(X);
        pc.blind = true;
        pc.check();
        assert!(pc.down.contains(&LEFT_WIN), "still in use");
        pc.release(X).release(CAPS);
        pc.check();
        pc.seen.clear();
        pc.quiet();
    }

    #[test]
    fn a_missed_release_is_noticed() {
        let mut pc = pc("CapsLock", false, Tap::Itself);
        pc.press(CAPS).wait(400).press(CAPS).wait(30).press(CAPS);
        pc.blind = true;
        pc.release(CAPS).wait(3_000);
        pc.blind = false;
        pc.seen.clear();
        pc.press(X).release(X);
        assert_eq!(pc.seen(), "+58 -58");
        pc.press(CAPS).wait(400).press(CAPS);
        pc.blind = true;
        pc.release(CAPS).wait(3_000);
        pc.blind = false;
        pc.seen.clear();
        pc.press(CAPS).wait(50).release(CAPS);
        assert_eq!(pc.seen(), "+14 -14");
        pc.quiet();
    }

    #[test]
    fn a_keyboard_that_does_not_repeat_may_wait() {
        let mut pc = pc("CapsLock", false, Tap::Nothing);
        pc.press(CAPS).wait(10_000).press(X);
        assert_eq!(pc.pressed.last(), Some(&(X, vec![0x5B, 0xA2, 0xA4])));
        pc.release(X).release(CAPS);
        pc.seen.clear();
        pc.quiet();
    }

    #[test]
    fn a_press_from_before_the_hook_ends_normally() {
        let mut pc = pc("RightCtrl", false, Tap::Escape);
        pc.blind = true;
        pc.press(RIGHT_CTRL);
        pc.blind = false;
        pc.release(RIGHT_CTRL);
        assert_eq!(pc.seen(), "+A3 -A3");
        pc.quiet();
        pc.blind = true;
        pc.press(RIGHT_CTRL);
        pc.blind = false;
        pc.wait(30).press(RIGHT_CTRL).wait(30).release(RIGHT_CTRL);
        assert_eq!(pc.seen(), "+A3 -A3");
        pc.quiet();
    }

    /// Small random numbers that are the same in every run.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: u32) -> u32 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((self.0 >> 33) % u64::from(sides)) as u32
        }
    }

    #[test]
    fn no_key_ever_stays_down() {
        let taps = [Tap::Nothing, Tap::Itself, Tap::Escape];
        let names = ["CapsLock", "RightCtrl", "RightAlt", "RightShift", "F5"];
        for seed in 0..6_000u32 {
            let mut dice = Dice(u64::from(seed) * 7_919 + 1);
            let name = names[seed as usize % names.len()];
            let hyper = hyper_key(name).unwrap();
            let mut pc = pc(name, seed % 2 == 0, taps[seed as usize / 5 % 3]);
            let all = [hyper, X, Y, 0x09, LEFT_CTRL, RIGHT_CTRL, LEFT_ALT, LEFT_SHIFT, RIGHT_SHIFT, LEFT_WIN, CAPS];
            let mut fingers = [BTreeSet::new(), BTreeSet::new()];
            for _ in 0..60 {
                pc.wait([5, 40, 200, 600, 1_500][dice.roll(5) as usize]);
                let board = dice.roll(2) as usize;
                let key = all[dice.roll(all.len() as u32) as usize];
                match dice.roll(12) {
                    0 => {
                        pc.blind = !pc.blind;
                        if dice.roll(2) == 0 {
                            pc.reset();
                        }
                    }
                    1 => pc.check(),
                    2 => pc.reset(),
                    3..=7 => {
                        fingers[board].insert(key);
                        pc.press(key);
                    }
                    _ => {
                        if fingers[board].remove(&key) {
                            pc.release(key);
                        }
                    }
                }
                assert!(!pc.keys.holds() || !pc.keys.with.is_empty());
            }
            for board in 0..2 {
                for key in std::mem::take(&mut fingers[board]) {
                    pc.release(key);
                }
            }
            pc.check();
            assert!(pc.down.is_empty(), "seed {seed} {name}: {:X?}", pc.down);
            assert!(!pc.keys.holds());
        }
    }

    #[test]
    fn the_caps_light_only_follows_taps() {
        for seed in 0..2_000u32 {
            let mut dice = Dice(u64::from(seed) + 99);
            let mut pc = pc("CapsLock", false, if seed % 2 == 0 { Tap::Nothing } else { Tap::Escape });
            let mut held = BTreeMap::new();
            for _ in 0..80 {
                let key = [CAPS, X, LEFT_SHIFT, LEFT_CTRL][dice.roll(4) as usize];
                pc.wait(dice.roll(700));
                if held.remove(&key).is_some() {
                    pc.release(key);
                } else {
                    held.insert(key, ());
                    pc.press(key);
                }
            }
            assert!(!pc.caps_light, "seed {seed}");
        }
    }
}
