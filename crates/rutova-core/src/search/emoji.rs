//! Every emoji and the symbols people look for, found by the words people type.

use std::collections::BTreeMap;
use std::sync::OnceLock;

const LIST: &str = include_str!("emoji.txt");
const LOOK: char = '\u{fe0f}';
const LONGEST: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    People,
    Nature,
    Food,
    Activity,
    Travel,
    Objects,
    Signs,
    Flags,
    Symbols,
}

impl Group {
    pub const ALL: [Group; 9] = [
        Group::People,
        Group::Nature,
        Group::Food,
        Group::Activity,
        Group::Travel,
        Group::Objects,
        Group::Signs,
        Group::Flags,
        Group::Symbols,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Group::People => "Smileys & People",
            Group::Nature => "Animals & Nature",
            Group::Food => "Food & Drink",
            Group::Activity => "Activity",
            Group::Travel => "Travel & Places",
            Group::Objects => "Objects",
            Group::Signs => "Emoji Symbols",
            Group::Flags => "Flags",
            Group::Symbols => "Symbols",
        }
    }
}

/// The texts point into the list inside the program, so the whole table stays small.
pub struct Emoji {
    pub text: &'static str,
    pub name: &'static str,
    pub words: &'static str,
    pub group: Group,
    pub tones: bool,
}

pub fn all() -> &'static [Emoji] {
    static ALL: OnceLock<Vec<Emoji>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut out = Vec::with_capacity(LIST.lines().count());
        let mut group = Group::People;
        for line in LIST.lines() {
            let mut parts = line.split('\t');
            let text = parts.next().unwrap_or_default();
            let Some(name) = parts.next() else {
                group = Group::ALL.into_iter().find(|g| g.title() == text).unwrap_or(group);
                continue;
            };
            let words = parts.next().unwrap_or_default();
            out.push(Emoji { text, name, words, group, tones: parts.next().is_some() });
        }
        out
    })
}

/// The place of a base emoji, one without a skin tone.
pub fn position(text: &str) -> Option<usize> {
    all().iter().position(|e| e.text == text)
}

pub const TONES: [&str; 6] = ["Default", "Light", "Medium-light", "Medium", "Medium-dark", "Dark"];

/// The emoji in a skin tone, a place in `TONES`.
pub fn with_tone(emoji: &Emoji, tone: u8) -> String {
    if !emoji.tones || !(1..=5).contains(&tone) {
        return emoji.text.to_string();
    }
    let tone = ['🏻', '🏼', '🏽', '🏾', '🏿'][tone as usize - 1];
    let mut out = String::with_capacity(emoji.text.len() + 8);
    let mut toned = false;
    for (i, c) in emoji.text.chars().enumerate() {
        if toned && c == LOOK {
            toned = false;
            continue;
        }
        out.push(c);
        toned = i == 0 || matches!(c, '👨' | '👩' | '🧑');
        if toned {
            out.push(tone);
        }
    }
    out
}

/// "U+1F468 U+200D U+1F4BB"
pub fn code(text: &str) -> String {
    text.chars().map(|c| format!("U+{:04X}", c as u32)).collect::<Vec<_>>().join(" ")
}

/// Whether `text` starts with `typed` (small letters), and whether the word also ends there.
fn begins(text: &str, typed: &str) -> Option<bool> {
    let mut letters = text.chars().flat_map(char::to_lowercase);
    let mut last = ' ';
    for c in typed.chars() {
        if letters.next() != Some(c) {
            return None;
        }
        last = c;
    }
    Some(letters.next().is_none_or(|c| c.is_whitespace() || (last.is_alphanumeric() && !c.is_alphanumeric())))
}

/// The best score of the words in `text` that start with `typed`.
fn best(text: &str, typed: &str, score: impl Fn(i32, bool) -> i32) -> Option<i32> {
    let mut found = None;
    let mut before = ' ';
    let mut word = 0;
    for (at, c) in text.char_indices() {
        if c == ' ' {
            word += 1;
        } else if before == ' ' || (c.is_alphanumeric() && !before.is_alphanumeric()) {
            if let Some(whole) = begins(&text[at..], typed) {
                found = found.max(Some(score(word, whole)));
            }
        }
        before = c;
    }
    found
}

fn fit(emoji: &Emoji, own: Option<&str>, typed: &str) -> Option<i32> {
    let own = own.and_then(|own| best(own, typed, |_, whole| if whole { 60 } else { 45 }));
    let name = best(emoji.name, typed, |word, whole| match (word, whole) {
        (0, true) => 30,
        (_, true) => 22,
        (0, false) => 18,
        (_, false) => 14,
    });
    let words = best(emoji.words, typed, |word, whole| if whole { 40 } else { 20 } - word.min(10));
    own.max(name).max(words)
}

/// Best first.
pub fn find(query: &str, own: &BTreeMap<String, String>, limit: usize) -> Vec<usize> {
    let query = query.trim();
    if query.is_empty() || query.chars().nth(LONGEST).is_some() {
        return Vec::new();
    }
    let mut query = query.to_lowercase();
    if let Some(code) = query.strip_prefix(':').and_then(|q| q.strip_suffix(':')).filter(|q| !q.is_empty()) {
        query = code.replace('_', " ");
    }
    let mut hits: Vec<(i32, usize)> = Vec::new();
    for (i, emoji) in all().iter().enumerate() {
        if emoji.text.trim_end_matches(LOOK) == query.trim_end_matches(LOOK) {
            hits.push((i32::MAX, i));
            continue;
        }
        let own = own.get(emoji.text).map(String::as_str);
        let sum: Option<i32> = query.split_whitespace().map(|typed| fit(emoji, own, typed)).sum();
        if let Some(sum) = sum {
            let exact = emoji.name.to_lowercase() == query;
            hits.push((sum + if exact { 20 } else { 0 }, i));
        }
    }
    hits.sort_by_key(|&(score, _)| std::cmp::Reverse(score));
    hits.into_iter().take(limit).map(|(_, i)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn emoji(text: &str) -> &'static Emoji {
        &all()[position(text).unwrap_or_else(|| panic!("{text} is missing"))]
    }

    fn texts(query: &str) -> Vec<&'static str> {
        find(query, &BTreeMap::new(), 20).into_iter().map(|i| all()[i].text).collect()
    }

    fn first(query: &str) -> &'static str {
        texts(query).first().copied().unwrap_or("nothing")
    }

    #[test]
    fn the_list_is_complete_and_has_no_doubles() {
        let symbols = all().iter().filter(|e| e.group == Group::Symbols).count();
        assert!(all().len() - symbols > 1700, "{}", all().len() - symbols);
        assert!(symbols >= 300, "{symbols}");
        assert_eq!(all().iter().map(|e| e.text).collect::<BTreeSet<_>>().len(), all().len());
        for text in ["🫨", "🐦‍🔥", "🙂‍↔️", "🧑‍💻", "🇹🇹", "❤️", "👁️‍🗨️", "#️⃣", "€", "—", "π", "✓"] {
            emoji(text);
        }
    }

    #[test]
    fn groups_come_one_after_the_other_and_none_is_empty() {
        let mut order: Vec<Group> = all().iter().map(|e| e.group).collect();
        order.dedup();
        assert_eq!(order, Group::ALL);
        assert_eq!(all()[0].text, "😀");
    }

    #[test]
    fn every_entry_is_clean() {
        for e in all() {
            assert!(!e.text.is_empty() && !e.name.is_empty(), "{} {}", e.text, e.name);
            assert!(![e.text, e.name, e.words].concat().chars().any(char::is_control), "{}", e.name);
            assert!(!e.name.starts_with(char::is_lowercase), "{}", e.name);
            assert_eq!(e.words, e.words.to_lowercase());
            assert!(!e.text.contains(['🏻', '🏼', '🏽', '🏾', '🏿']), "{}", e.name);
        }
    }

    #[test]
    fn names_read_like_a_sentence() {
        assert_eq!(emoji("😂").name, "Face with tears of joy");
        assert_eq!(emoji("👩‍💻").name, "Woman technologist");
        assert_eq!(emoji("🇹🇹").name, "Trinidad & Tobago flag");
        assert_eq!(emoji("—").name, "Em dash");
    }

    #[test]
    fn skin_tones_are_exact_to_the_byte() {
        let toned = |text, tone| with_tone(emoji(text), tone);
        assert_eq!(toned("👍", 0), "\u{1f44d}");
        assert_eq!(toned("👍", 1), "\u{1f44d}\u{1f3fb}");
        assert_eq!(toned("👍", 5), "\u{1f44d}\u{1f3ff}");
        assert_eq!(toned("👍", 6), "\u{1f44d}");
        assert_eq!(toned("✌️", 3), "\u{270c}\u{1f3fd}");
        assert_eq!(toned("🕵️‍♀️", 2), "\u{1f575}\u{1f3fc}\u{200d}\u{2640}\u{fe0f}");
        assert_eq!(toned("👩‍💻", 4), "\u{1f469}\u{1f3fe}\u{200d}\u{1f4bb}");
        assert_eq!(toned("🤝", 1), "\u{1f91d}\u{1f3fb}");
        assert_eq!(
            toned("👩‍❤️‍👨", 1),
            "\u{1f469}\u{1f3fb}\u{200d}\u{2764}\u{fe0f}\u{200d}\u{1f468}\u{1f3fb}"
        );
        for plain in ["😂", "👨‍👩‍👧", "❤️", "🧟", "👯"] {
            assert!(!emoji(plain).tones, "{plain}");
            assert_eq!(toned(plain, 3), plain);
        }
    }

    #[test]
    fn codes_are_written_out() {
        assert_eq!(code("👨‍💻"), "U+1F468 U+200D U+1F4BB");
        assert_eq!(code("€"), "U+20AC");
        assert_eq!(code("#"), "U+0023");
        assert_eq!(code(""), "");
    }

    #[test]
    fn the_words_people_type_find_the_right_one_first() {
        for (query, text) in [
            ("heart", "❤️"),
            ("lol", "😂"),
            ("thumb", "👍"),
            ("thumbs up", "👍"),
            (":thumbs_up:", "👍"),
            ("Euro", "€"),
            ("->", "→"),
            ("arrow", "⬆️"),
            ("fire", "🔥"),
            ("please", "🙏"),
            ("trinidad", "🇹🇹"),
            ("uk", "🇬🇧"),
            ("em dash", "—"),
            ("bullet", "•"),
            ("degree", "°"),
            ("pi", "π"),
            ("1/2", "½"),
            ("!=", "≠"),
            ("...", "…"),
            ("ok", "👌"),
            ("party", "🎉"),
            ("dog", "🐕"),
            ("lime", "🍋‍🟩"),
            ("red car", "🚗"),
            ("😂", "😂"),
            ("❤", "❤️"),
        ] {
            assert_eq!(first(query), text, "{query}");
        }
        assert!(emoji(first("smile")).name.contains("face"), "{}", first("smile"));
        assert!(texts("->").contains(&"➡️"));
        assert!(texts("arrow").contains(&"←"));
        assert!(texts("euro").contains(&"💶"));
    }

    #[test]
    fn scattered_letters_find_nothing() {
        for query in ["hrt", "fce", "rocodile", "smile zebra", "qqq"] {
            assert_eq!(texts(query), [""; 0], "{query}");
        }
        assert_eq!(find("face", &BTreeMap::new(), 3).len(), 3);
        assert!(find("face", &BTreeMap::new(), 0).is_empty());
    }

    #[test]
    fn own_words_come_first() {
        let own: BTreeMap<String, String> =
            [("🦆", "Robin fire"), ("❤️", "قلب")].map(|(k, v)| (k.to_string(), v.to_string())).into();
        let one = |query| find(query, &own, 1).first().map(|&i| all()[i].text);
        assert_eq!(one("robin"), Some("🦆"));
        assert_eq!(one("rob"), Some("🦆"));
        assert_eq!(one("fire"), Some("🦆"));
        assert_eq!(one("duck fire"), Some("🦆"));
        assert_eq!(one("قلب"), Some("❤️"));
    }

    #[test]
    fn odd_input_does_no_harm() {
        for query in ["", "   ", "\t\n", "قلب", "\0", "\u{fe0f}", "\u{200d}"] {
            assert!(texts(query).is_empty(), "{query:?}");
        }
        assert!(texts(&"a".repeat(10_000)).is_empty());
        assert!(texts(&"a ".repeat(10_000)).is_empty());
        texts(&"ا".repeat(100));
        assert_eq!(position(""), None);
        assert_eq!(position("👍🏽"), None);
    }

    /// `cargo test --release -p rutova-core search::emoji -- --ignored --nocapture`
    #[test]
    #[ignore = "only for measuring"]
    fn how_long_a_search_takes() {
        find("a", &BTreeMap::new(), 1);
        for query in ["a", "heart", "face with tears of joy", &"f ".repeat(50)] {
            let start = std::time::Instant::now();
            for _ in 0..100 {
                std::hint::black_box(find(query, &BTreeMap::new(), 100));
            }
            println!("{query}: {:?}", start.elapsed() / 100);
        }
    }
}
