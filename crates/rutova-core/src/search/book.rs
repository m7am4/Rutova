//! What the search bar remembers.

use crate::{Error, Json, Result};
use std::collections::{BTreeMap, BTreeSet};

pub const ENGINES: [(&str, &str); 4] = [
    ("google", "Google"),
    ("bing", "Bing"),
    ("duckduckgo", "DuckDuckGo"),
    ("brave", "Brave"),
];
pub const DEFAULT_SHORTCUT: &str = "Alt+Space";
const HALF_LIFE_DAYS: f64 = 10.0;
const MOST_ENTRIES: usize = 5_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchSettings {
    pub enabled: bool,
    pub shortcut: String,
    pub win_key: bool,
    pub large: bool,
    pub compact: bool,
    pub engine: String,
    pub clipboard: bool,
    pub keep_days: u32,
    pub files: String,
    pub gap: u32,
    pub theme: String,
    pub hyper: String,
    pub hyper_shift: bool,
    pub hyper_tap: String,
    pub scripts: String,
    pub snooze: u32,
    pub focus_sound: bool,
    pub online: bool,
}

pub const KEEP: [(u32, &str); 4] = [(7, "1 week"), (30, "1 month"), (90, "3 months"), (365, "1 year")];

pub const FILES: [(&str, &str); 3] = [("off", "Off"), ("mine", "My folder"), ("whole", "Whole PC")];
pub const GAPS: [(u32, &str); 4] = [(0, "None"), (6, "Small"), (12, "Medium"), (20, "Large")];

pub const HYPERS: [(&str, &str); 17] = [
    ("off", "Off"),
    ("CapsLock", "Caps Lock"),
    ("RightCtrl", "Right Ctrl"),
    ("RightAlt", "Right Alt"),
    ("RightShift", "Right Shift"),
    ("F1", "F1"),
    ("F2", "F2"),
    ("F3", "F3"),
    ("F4", "F4"),
    ("F5", "F5"),
    ("F6", "F6"),
    ("F7", "F7"),
    ("F8", "F8"),
    ("F9", "F9"),
    ("F10", "F10"),
    ("F11", "F11"),
    ("F12", "F12"),
];
pub const QUITS: [(u32, &str); 6] =
    [(5, "5 minutes"), (15, "15 minutes"), (30, "30 minutes"), (60, "1 hour"), (120, "2 hours"), (240, "4 hours")];
pub const TAPS: [(&str, &str); 3] = [("nothing", "Does nothing"), ("itself", "Works as usual"), ("escape", "Presses Esc")];
pub const SNOOZES: [(u32, &str); 4] = [(1, "1 minute"), (3, "3 minutes"), (5, "5 minutes"), (10, "10 minutes")];

pub const THEMES: [(&str, &str); 7] = [
    ("windows", "Same as Windows"),
    ("dark", "Dark"),
    ("black", "Black"),
    ("light", "Light"),
    ("paper", "Paper"),
    ("forest", "Forest"),
    ("plum", "Plum"),
];

impl Default for SearchSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            shortcut: DEFAULT_SHORTCUT.into(),
            win_key: true,
            large: false,
            compact: false,
            engine: "google".into(),
            clipboard: true,
            keep_days: 90,
            files: "mine".into(),
            gap: 0,
            theme: "dark".into(),
            hyper: "off".into(),
            hyper_shift: false,
            hyper_tap: "nothing".into(),
            scripts: String::new(),
            snooze: 3,
            focus_sound: true,
            online: true,
        }
    }
}

impl SearchSettings {
    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value.set("schema", 1);
        value.set("enabled", self.enabled);
        value.set("shortcut", self.shortcut.as_str());
        value.set("win_key", self.win_key);
        value.set("large", self.large);
        value.set("compact", self.compact);
        value.set("engine", self.engine.as_str());
        value.set("clipboard", self.clipboard);
        value.set("keep_days", f64::from(self.keep_days));
        value.set("files", self.files.as_str());
        value.set("gap", f64::from(self.gap));
        value.set("theme", self.theme.as_str());
        value.set("hyper", self.hyper.as_str());
        value.set("hyper_shift", self.hyper_shift);
        value.set("hyper_tap", self.hyper_tap.as_str());
        value.set("scripts", self.scripts.as_str());
        value.set("snooze", f64::from(self.snooze));
        value.set("focus_sound", self.focus_sound);
        value.set("online", self.online);
        value
    }

    pub fn parse(value: &Json) -> Result<Self> {
        if !value.is_object() {
            return Err(Error::new("Search settings must be an object"));
        }
        let mut out = Self::default();
        let read = |key: &str, old: bool| value.bool_field(key).unwrap_or(old);
        out.enabled = read("enabled", out.enabled);
        out.win_key = read("win_key", out.win_key);
        out.large = read("large", out.large);
        out.compact = read("compact", out.compact);
        out.clipboard = read("clipboard", out.clipboard);
        if let Some(days) = KEEP.iter().find(|days| value.num_field("keep_days") == Some(f64::from(days.0))) {
            out.keep_days = days.0;
        }
        if let Some(files) = FILES.iter().find(|files| value.str_field("files") == Some(files.0)) {
            out.files = files.0.into();
        }
        out.hyper_shift = read("hyper_shift", out.hyper_shift);
        out.focus_sound = read("focus_sound", out.focus_sound);
        out.online = read("online", out.online);
        if let Some(hyper) = HYPERS.iter().find(|hyper| value.str_field("hyper") == Some(hyper.0)) {
            out.hyper = hyper.0.into();
        }
        if let Some(tap) = TAPS.iter().find(|tap| value.str_field("hyper_tap") == Some(tap.0)) {
            out.hyper_tap = tap.0.into();
        }
        if let Some(scripts) = value.str_field("scripts").filter(|path| path.len() < 1_000) {
            out.scripts = scripts.into();
        }
        if let Some(snooze) = SNOOZES.iter().find(|snooze| value.num_field("snooze") == Some(f64::from(snooze.0))) {
            out.snooze = snooze.0;
        }
        if let Some(theme) = THEMES.iter().find(|theme| value.str_field("theme") == Some(theme.0)) {
            out.theme = theme.0.into();
        }
        if let Some(gap) = GAPS.iter().find(|gap| value.num_field("gap") == Some(f64::from(gap.0))) {
            out.gap = gap.0;
        }
        if let Some(key) = value.str_field("shortcut").and_then(crate::radial::parse_trigger_binding) {
            out.shortcut = key.canonical();
        }
        if let Some(engine) = value.str_field("engine") {
            if ENGINES.iter().any(|known| known.0 == engine) {
                out.engine = engine.into();
            }
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Used {
    pub count: f64,
    pub last: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SearchBook {
    pub aliases: BTreeMap<String, String>,
    pub hotkeys: BTreeMap<String, String>,
    pub favourites: Vec<String>,
    pub hidden: BTreeSet<String>,
    pub uses: BTreeMap<String, Used>,
    pub ignored: BTreeSet<String>,
    pub left_out: BTreeSet<String>,
    pub pins: Vec<String>,
    pub words: BTreeMap<String, String>,
    pub tone: u8,
    pub quits: BTreeMap<String, u32>,
    pub habits: BTreeMap<String, Used>,
}

impl Used {
    /// What is left of the count today.
    fn left(&self, now: i64) -> f64 {
        let days = (now - self.last).max(0) as f64 / 86_400.0;
        self.count * 0.5f64.powf(days / HALF_LIFE_DAYS)
    }
}

impl SearchBook {
    pub fn used(&mut self, id: &str, now: i64) {
        let count = self.uses.get(id).map_or(0.0, |used| used.left(now)) + 1.0;
        self.uses.insert(id.into(), Used { count, last: now });
    }

    /// Points an item gets for being used often and lately, from here or from anywhere else.
    pub fn liking(&self, id: &str, now: i64) -> f64 {
        let left: f64 = [&self.uses, &self.habits].iter().filter_map(|list| list.get(id)).map(|used| used.left(now)).sum();
        ((1.0 + left).ln() * 10.0).min(30.0)
    }

    /// Small letters, digits and spaces.
    pub fn set_alias(&mut self, id: &str, text: &str) -> Result<()> {
        let alias = text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        if alias.is_empty() {
            self.aliases.remove(id);
            return Ok(());
        }
        if alias.chars().count() > 32 {
            return Err(Error::new("An alias can have up to 32 letters"));
        }
        if !alias.chars().all(|c| c.is_alphanumeric() || c == ' ') {
            return Err(Error::new("Use only letters, digits and spaces"));
        }
        self.aliases.retain(|_, taken| *taken != alias);
        self.aliases.insert(id.into(), alias);
        Ok(())
    }

    pub fn toggle_favourite(&mut self, id: &str) {
        if self.favourites.iter().any(|f| f == id) {
            self.favourites.retain(|f| f != id);
        } else {
            self.favourites.push(id.into());
        }
    }

    pub fn move_favourite(&mut self, id: &str, down: bool) {
        let Some(at) = self.favourites.iter().position(|f| f == id) else {
            return;
        };
        let to = if down { at + 1 } else { at.wrapping_sub(1) };
        if to < self.favourites.len() {
            self.favourites.swap(at, to);
        }
    }

    /// Takes the alias and the hotkey of an item away and shows it again.
    pub fn forget(&mut self, id: &str) {
        self.aliases.remove(id);
        self.hotkeys.remove(id);
        self.hidden.remove(id);
        self.quits.remove(id);
        if let Some(program) = id.strip_prefix("ignore:") {
            self.ignored.remove(program);
        }
        if let Some(path) = id.strip_prefix("leave:") {
            self.left_out.remove(path);
        }
    }

    pub fn toggle_pin(&mut self, emoji: &str) {
        if self.pins.iter().any(|pin| pin == emoji) {
            self.pins.retain(|pin| pin != emoji);
        } else {
            self.pins.push(emoji.into());
        }
    }

    pub fn forget_history(&mut self) {
        self.uses.clear();
    }

    pub fn json(&self) -> Json {
        let words = |map: &BTreeMap<String, String>| {
            let mut out = Json::object();
            for (id, text) in map {
                out.set(id.as_str(), text.as_str());
            }
            out
        };
        let mut uses = Json::object();
        for (id, used) in &self.uses {
            let mut entry = Json::object();
            entry.set("count", used.count);
            entry.set("last", used.last);
            uses.set(id.as_str(), entry);
        }
        let mut value = Json::object();
        value.set("schema", 1);
        value.set("aliases", words(&self.aliases));
        value.set("hotkeys", words(&self.hotkeys));
        value.set(
            "favourites",
            self.favourites.iter().map(|id| Json::from(id.as_str())).collect::<Vec<_>>(),
        );
        value.set(
            "hidden",
            self.hidden.iter().map(|id| Json::from(id.as_str())).collect::<Vec<_>>(),
        );
        value.set("uses", uses);
        value.set("ignored", self.ignored.iter().map(|p| Json::from(p.as_str())).collect::<Vec<_>>());
        value.set("left_out", self.left_out.iter().map(|p| Json::from(p.as_str())).collect::<Vec<_>>());
        value.set("pins", self.pins.iter().map(|p| Json::from(p.as_str())).collect::<Vec<_>>());
        value.set("words", words(&self.words));
        value.set("tone", f64::from(self.tone));
        let mut quits = Json::object();
        for (id, minutes) in &self.quits {
            quits.set(id.as_str(), f64::from(*minutes));
        }
        value.set("quits", quits);
        value
    }

    /// Keeps every entry that makes sense and leaves the others out.
    pub fn parse(value: &Json) -> Result<Self> {
        if !value.is_object() {
            return Err(Error::new("The search book must be an object"));
        }
        let mut book = Self::default();
        for (id, text) in value.object_field("aliases").into_iter().flatten().take(MOST_ENTRIES) {
            let _ = book.set_alias(id, text.as_str().unwrap_or_default());
        }
        for (id, text) in value.object_field("hotkeys").into_iter().flatten().take(MOST_ENTRIES) {
            if let Some(key) = text.as_str().and_then(crate::radial::parse_trigger_binding) {
                book.hotkeys.insert(id.clone(), key.canonical());
            }
        }
        let list = |key: &str| {
            value
                .array_field(key)
                .into_iter()
                .flatten()
                .take(MOST_ENTRIES)
                .filter_map(|id| id.as_str().map(String::from))
                .collect::<Vec<_>>()
        };
        for id in list("favourites") {
            if !book.favourites.contains(&id) {
                book.favourites.push(id);
            }
        }
        book.hidden = list("hidden").into_iter().collect();
        book.ignored = list("ignored").into_iter().collect();
        book.left_out = list("left_out").into_iter().collect();
        for pin in list("pins") {
            if !book.pins.contains(&pin) {
                book.pins.push(pin);
            }
        }
        for (emoji, text) in value.object_field("words").into_iter().flatten().take(MOST_ENTRIES) {
            if let Some(text) = text.as_str().filter(|text| !text.is_empty()) {
                book.words.insert(emoji.clone(), text.into());
            }
        }
        book.tone = value.num_field("tone").filter(|t| (0.0..=5.0).contains(t)).unwrap_or(0.0) as u8;
        for (id, minutes) in value.object_field("quits").into_iter().flatten().take(MOST_ENTRIES) {
            if let Some(quit) = QUITS.iter().find(|quit| minutes.as_f64() == Some(f64::from(quit.0))) {
                book.quits.insert(id.clone(), quit.0);
            }
        }
        for (id, entry) in value.object_field("uses").into_iter().flatten().take(MOST_ENTRIES) {
            let count = entry.num_field("count").unwrap_or(0.0);
            let last = entry.num_field("last").unwrap_or(0.0);
            if count.is_finite() && count > 0.0 && last.is_finite() {
                let used = Used { count: count.min(1e6), last: last as i64 };
                book.uses.insert(id.clone(), used);
            }
        }
        Ok(book)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_and_bad_ones_fall_back() {
        let mut s = SearchSettings::default();
        assert_eq!((s.enabled, s.shortcut.as_str(), s.engine.as_str()), (true, "Alt+Space", "google"));
        s.win_key = false;
        s.large = true;
        s.engine = "brave".into();
        s.clipboard = false;
        s.keep_days = 7;
        s.theme = "paper".into();
        (s.hyper, s.hyper_shift, s.hyper_tap) = ("CapsLock".into(), true, "escape".into());
        (s.scripts, s.snooze, s.focus_sound) = ("C:\\My scripts".into(), 10, false);
        s.shortcut = "Ctrl+Shift+K".into();
        assert_eq!(SearchSettings::parse(&s.json()).unwrap(), s);
        let bad = Json::parse(r#"{"engine":"evil","shortcut":"??","enabled":"yes","keep_days":8}"#).unwrap();
        assert_eq!(SearchSettings::parse(&bad).unwrap(), SearchSettings::default());
        assert!(SearchSettings::parse(&Json::array()).is_err());
    }

    #[test]
    fn every_hyper_key_is_a_key() {
        assert!(HYPERS[1..].iter().all(|hyper| crate::search::keys::hyper_key(hyper.0).is_some()));
    }

    #[test]
    fn the_book_comes_back_the_same() {
        let mut book = SearchBook::default();
        book.set_alias("a", " Go  Compose ").unwrap();
        book.hotkeys.insert("a".into(), "Ctrl+Alt+K".into());
        book.toggle_favourite("a");
        book.toggle_favourite("ب");
        book.hidden.insert("x".into());
        book.used("a", 1_000);
        book.ignored.insert("chrome.exe".into());
        book.left_out.insert("C:\\Games".into());
        book.toggle_pin("😀");
        book.words.insert("😀".into(), "happy".into());
        book.tone = 3;
        book.quits.insert("app:x".into(), 30);
        assert_eq!(book.aliases["a"], "go compose");
        assert_eq!(SearchBook::parse(&Json::parse(&book.json().dump()).unwrap()).unwrap(), book);
    }

    #[test]
    fn aliases_are_plain_and_belong_to_one_item() {
        let mut book = SearchBook::default();
        assert!(book.set_alias("a", "Go Compose!").is_err());
        assert!(book.set_alias("a", &"x".repeat(33)).is_err());
        book.set_alias("a", "gc").unwrap();
        book.set_alias("b", "GC").unwrap();
        assert_eq!(book.aliases.len(), 1);
        assert_eq!(book.aliases["b"], "gc");
        book.set_alias("b", " ").unwrap();
        assert!(book.aliases.is_empty());
    }

    #[test]
    fn broken_entries_are_left_out() {
        let text = r#"{"aliases":{"a":5,"b":"ok"},"hotkeys":{"a":"nonsense"},"favourites":[1,"a","a"],"uses":{"a":{"count":-1},"b":7},"hidden":"x"}"#;
        let book = SearchBook::parse(&Json::parse(text).unwrap()).unwrap();
        assert_eq!(book.aliases.len(), 1);
        assert!(book.hotkeys.is_empty() && book.uses.is_empty() && book.hidden.is_empty());
        assert_eq!(book.favourites, ["a"]);
        assert!(SearchBook::parse(&Json::Null).is_err());
    }

    #[test]
    fn old_use_counts_less_and_less() {
        let mut book = SearchBook::default();
        book.used("a", 0);
        let (fresh, old) = (book.liking("a", 0), book.liking("a", 30 * 86_400));
        assert!(fresh > old && old > 0.0);
        assert_eq!(book.liking("a", -86_400), fresh);
        book.forget_history();
        assert_eq!(book.liking("a", 0), 0.0);
    }

    #[test]
    fn favourites_move_and_stop_at_the_ends() {
        let mut book = SearchBook::default();
        ["a", "b", "c"].iter().for_each(|id| book.toggle_favourite(id));
        book.move_favourite("a", false);
        book.move_favourite("c", true);
        assert_eq!(book.favourites, ["a", "b", "c"]);
        book.move_favourite("a", true);
        assert_eq!(book.favourites, ["b", "a", "c"]);
    }
}
