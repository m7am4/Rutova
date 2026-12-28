//! Auto quit:

use std::collections::BTreeMap;

/// What is known of an open app now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Seen {
    pub front: bool,
    pub sound: bool,
    pub microphone: bool,
    pub asks: bool,
    pub closable: bool,
}

#[derive(Debug, Clone, Copy)]
struct App {
    used: u64,
    asked: bool,
}

#[derive(Debug, Default)]
pub struct Clock {
    rules: BTreeMap<String, u32>,
    apps: BTreeMap<String, App>,
}

impl Clock {
    pub fn change(&mut self, rules: BTreeMap<String, u32>) {
        self.rules = rules.into_iter().filter(|(_, minutes)| *minutes > 0).collect();
        self.apps.retain(|id, _| self.rules.contains_key(id));
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// The app is or was in front at this moment.
    pub fn used(&mut self, id: &str, now: u64) {
        if self.rules.contains_key(id) {
            self.apps.insert(id.to_string(), App { used: now, asked: false });
        }
    }

    /// Takes the apps with a rule that are open now.
    pub fn look(&mut self, open: &BTreeMap<String, Seen>, now: u64) -> Vec<String> {
        self.apps.retain(|id, _| open.contains_key(id));
        let mut quit = Vec::new();
        for (id, seen) in open {
            let Some(minutes) = self.rules.get(id) else { continue };
            let app = self.apps.entry(id.clone()).or_insert(App { used: now, asked: false });
            if seen.front || seen.sound || seen.microphone {
                *app = App { used: now, asked: false };
                continue;
            }
            let rests = now.saturating_sub(app.used) >= u64::from(*minutes) * 60;
            if rests && !app.asked && !seen.asks && seen.closable {
                app.asked = true;
                quit.push(id.clone());
            }
        }
        quit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REST: Seen = Seen { front: false, sound: false, microphone: false, asks: false, closable: true };

    fn clock(rules: &[(&str, u32)]) -> Clock {
        let mut clock = Clock::default();
        clock.change(rules.iter().map(|(id, minutes)| (id.to_string(), *minutes)).collect());
        clock
    }

    fn open(apps: &[(&str, Seen)]) -> BTreeMap<String, Seen> {
        apps.iter().map(|(id, seen)| (id.to_string(), *seen)).collect()
    }

    #[test]
    fn an_unused_app_is_closed_once() {
        let mut clock = clock(&[("a", 5), ("b", 15), ("off", 0)]);
        let all = open(&[("a", REST), ("b", REST), ("off", REST), ("other", REST)]);
        assert!(clock.look(&all, 1_000).is_empty());
        assert!(clock.look(&all, 1_299).is_empty());
        assert_eq!(clock.look(&all, 1_300), ["a"]);
        assert!(clock.look(&all, 1_800).is_empty());
        assert_eq!(clock.look(&all, 1_900), ["b"]);
        clock.used("a", 2_000);
        assert!(clock.look(&all, 2_299).is_empty());
        assert_eq!(clock.look(&all, 2_300), ["a"]);
    }

    #[test]
    fn use_and_sound_start_the_time_again() {
        for busy in [
            Seen { front: true, ..REST },
            Seen { sound: true, ..REST },
            Seen { microphone: true, ..REST },
        ] {
            let mut clock = clock(&[("a", 5)]);
            clock.look(&open(&[("a", REST)]), 0);
            assert!(clock.look(&open(&[("a", busy)]), 1_000).is_empty());
            assert!(clock.look(&open(&[("a", REST)]), 1_299).is_empty());
            assert_eq!(clock.look(&open(&[("a", REST)]), 1_300), ["a"]);
        }
    }

    #[test]
    fn a_question_or_no_window_only_waits() {
        for wait in [Seen { asks: true, ..REST }, Seen { closable: false, ..REST }] {
            let mut clock = clock(&[("a", 5)]);
            clock.look(&open(&[("a", REST)]), 0);
            assert!(clock.look(&open(&[("a", wait)]), 400).is_empty());
            assert_eq!(clock.look(&open(&[("a", REST)]), 430), ["a"]);
            assert!(clock.look(&open(&[("a", Seen { asks: true, ..REST })]), 900).is_empty());
            assert!(clock.look(&open(&[("a", REST)]), 9_000).is_empty());
        }
    }

    #[test]
    fn opened_again_and_new_rules() {
        let mut clock = clock(&[("a", 5)]);
        clock.look(&open(&[("a", REST)]), 0);
        clock.look(&open(&[]), 200);
        assert!(clock.look(&open(&[("a", REST)]), 400).is_empty());
        assert_eq!(clock.look(&open(&[("a", REST)]), 700), ["a"]);
        clock.used("a", 800);
        clock.change(BTreeMap::from([("a".into(), 1)]));
        assert_eq!(clock.look(&open(&[("a", REST)]), 860), ["a"]);
        clock.change(BTreeMap::new());
        assert!(clock.is_empty() && clock.apps.is_empty());
        clock.used("a", 900);
        assert!(clock.look(&open(&[("a", REST)]), 99_999).is_empty() && clock.apps.is_empty());
        clock.change(BTreeMap::from([("a".into(), 1)]));
        clock.used("a", 1_000);
        assert!(clock.look(&open(&[("a", REST)]), 10).is_empty());
    }
}
