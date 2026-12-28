//! The clipboard history:

use super::commands::web_address;
use crate::{Error, Json, Result};

pub const MOST_CLIPS: usize = 1_000;
pub const MOST_IMAGE_BYTES: u64 = 200 * 1024 * 1024;
const MOST_TEXT_BYTES: usize = 6 * 1024 * 1024;
const SEARCHED: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipKind {
    Text,
    Image,
    Files,
    Link,
    Color,
}

impl ClipKind {
    pub const ALL: [ClipKind; 5] = [Self::Text, Self::Image, Self::Files, Self::Link, Self::Color];

    pub fn title(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Image => "Image",
            Self::Files => "Files",
            Self::Link => "Link",
            Self::Color => "Colour",
        }
    }

    /// What a copied text is.
    pub fn of(text: &str) -> Self {
        if color(text).is_some() {
            Self::Color
        } else if web_address(text).is_some() {
            Self::Link
        } else {
            Self::Text
        }
    }
}

/// `#1d1d1d`, `#fff` or `rgb(1, 2, 3)` as a number.
pub fn color(text: &str) -> Option<u32> {
    let text = text.trim();
    if let Some(digits) = text.strip_prefix('#') {
        if !matches!(digits.len(), 3 | 6) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let whole: String =
            if digits.len() == 3 { digits.chars().flat_map(|c| [c, c]).collect() } else { digits.into() };
        return u32::from_str_radix(&whole, 16).ok();
    }
    if text.len() > 24 {
        return None;
    }
    let inner = text.to_ascii_lowercase();
    let inner = inner.strip_prefix("rgb(")?.strip_suffix(')')?;
    let parts: Vec<u8> = inner.split(',').map(|part| part.trim().parse().ok()).collect::<Option<_>>()?;
    match parts[..] {
        [r, g, b] => Some(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clip {
    pub id: u64,
    pub kind: ClipKind,
    pub text: String,
    pub html: Option<String>,
    pub program: String,
    pub first: i64,
    pub last: i64,
    pub times: u32,
    pub pinned: bool,
    pub mark: u64,
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
}

impl Clip {
    pub fn text(text: String, html: Option<String>, program: String, now: i64) -> Self {
        Self {
            id: 0,
            kind: ClipKind::of(&text),
            text,
            html,
            program,
            first: now,
            last: now,
            times: 1,
            pinned: false,
            mark: 0,
            bytes: 0,
            width: 0,
            height: 0,
        }
    }

    pub fn files(paths: &[String], program: String, now: i64) -> Self {
        Self { kind: ClipKind::Files, ..Self::text(paths.join("\n"), None, program, now) }
    }

    pub fn image(png: &[u8], width: u32, height: u32, program: String, now: i64) -> Self {
        let mark = png.iter().fold(0xcbf2_9ce4_8422_2325u64, |sum, byte| (sum ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3));
        Self {
            kind: ClipKind::Image,
            mark: mark >> 12,
            bytes: png.len() as u64,
            width,
            height,
            ..Self::text(String::new(), None, program, now)
        }
    }

    /// One line for the list.
    pub fn title(&self) -> String {
        match self.kind {
            ClipKind::Image => format!("Image ({} x {})", self.width, self.height),
            ClipKind::Files => {
                let mut names = self.text.lines().map(file_name);
                let first = names.next().unwrap_or_default().to_string();
                match names.count() {
                    0 => first,
                    more => format!("{first} and {more} more"),
                }
            }
            _ => {
                let line = self.text.lines().find(|line| !line.trim().is_empty()).unwrap_or_default();
                line.trim().chars().map(|c| if c.is_control() { ' ' } else { c }).take(120).collect()
            }
        }
    }

    /// "Chrome" for the path of chrome.exe.
    pub fn source(&self) -> String {
        program_name(&self.program)
    }

    fn same(&self, other: &Self) -> bool {
        self.kind == other.kind && self.mark == other.mark && self.bytes == other.bytes && self.text == other.text
    }

    fn weight(&self) -> usize {
        self.text.len() + self.html.as_ref().map_or(0, String::len)
    }
}

pub fn file_name(path: &str) -> &str {
    path.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(path)
}

pub fn program_name(path: &str) -> String {
    let name = file_name(path);
    let name = if name.to_ascii_lowercase().ends_with(".exe") { &name[..name.len() - 4] } else { name };
    let mut letters = name.chars();
    letters.next().map_or(String::new(), |first| first.to_uppercase().chain(letters).collect())
}

/// The newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Clips {
    pub list: Vec<Clip>,
    next: u64,
}

impl Clips {
    /// Puts a copy on top.
    pub fn add(&mut self, mut clip: Clip) -> u64 {
        if let Some(at) = self.list.iter().position(|old| old.same(&clip)) {
            let old = self.list.remove(at);
            clip = Clip {
                id: old.id,
                first: old.first,
                times: old.times.saturating_add(1),
                pinned: old.pinned,
                html: clip.html,
                ..clip
            };
        } else {
            self.next += 1;
            clip.id = self.next;
        }
        let id = clip.id;
        self.list.insert(0, clip);
        id
    }

    pub fn get(&self, id: u64) -> Option<&Clip> {
        self.list.iter().find(|clip| clip.id == id)
    }

    pub fn remove(&mut self, id: u64) {
        self.list.retain(|clip| clip.id != id);
    }

    pub fn toggle_pin(&mut self, id: u64) {
        if let Some(clip) = self.list.iter_mut().find(|clip| clip.id == id) {
            clip.pinned = !clip.pinned;
        }
    }

    /// Lets go of what is too old or too much.
    pub fn trim(&mut self, now: i64, days: u32) -> bool {
        let before = self.list.len();
        let oldest = now - i64::from(days) * 86_400;
        let (mut texts, mut images, mut count) = (0usize, 0u64, 0usize);
        self.list.retain(|clip| {
            if clip.pinned {
                return true;
            }
            let fits = clip.last >= oldest
                && count < MOST_CLIPS
                && texts + clip.weight() <= MOST_TEXT_BYTES
                && images + clip.bytes <= MOST_IMAGE_BYTES;
            if fits {
                texts += clip.weight();
                images += clip.bytes;
                count += 1;
            }
            fits
        });
        self.list.len() != before
    }

    /// The text that was copied `back` texts ago.
    pub fn copied(&self, back: usize) -> Option<&str> {
        self.list
            .iter()
            .filter(|clip| !matches!(clip.kind, ClipKind::Image | ClipKind::Files))
            .nth(back)
            .map(|clip| clip.text.as_str())
    }

    /// Places of the entries that have every typed word, pinned ones first.
    pub fn find(&self, query: &str, kind: Option<ClipKind>) -> Vec<usize> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let fits = |clip: &Clip| {
            if kind.is_some_and(|kind| clip.kind != kind) {
                return false;
            }
            if words.is_empty() {
                return true;
            }
            let mut text: String = clip.text.chars().take(SEARCHED).flat_map(char::to_lowercase).collect();
            for more in [clip.title(), clip.source(), clip.kind.title().to_string()] {
                text.push('\n');
                text.push_str(&more.to_lowercase());
            }
            words.iter().all(|word| text.contains(word.as_str()))
        };
        let hits: Vec<usize> = (0..self.list.len()).filter(|at| fits(&self.list[*at])).collect();
        let (pinned, others): (Vec<usize>, Vec<usize>) = hits.into_iter().partition(|at| self.list[*at].pinned);
        pinned.into_iter().chain(others).collect()
    }

    pub fn json(&self) -> Json {
        let list = self.list.iter().map(|clip| {
            let mut entry = Json::object();
            let kind = ClipKind::ALL.iter().position(|kind| *kind == clip.kind).unwrap_or(0);
            entry.set("id", clip.id as f64);
            entry.set("kind", kind as f64);
            entry.set("text", clip.text.as_str());
            if let Some(html) = &clip.html {
                entry.set("html", html.as_str());
            }
            entry.set("program", clip.program.as_str());
            entry.set("first", clip.first);
            entry.set("last", clip.last);
            entry.set("times", f64::from(clip.times));
            entry.set("pinned", clip.pinned);
            if clip.kind == ClipKind::Image {
                entry.set("mark", clip.mark as f64);
                entry.set("bytes", clip.bytes as f64);
                entry.set("width", f64::from(clip.width));
                entry.set("height", f64::from(clip.height));
            }
            entry
        });
        let mut value = Json::object();
        value.set("schema", 1);
        value.set("clips", list.collect::<Vec<_>>());
        value
    }

    pub fn parse(value: &Json) -> Result<Self> {
        let list = value.array_field("clips").ok_or_else(|| Error::new("The clipboard history is not readable"))?;
        let mut out = Self::default();
        for entry in list.iter().take(MOST_CLIPS * 4) {
            let number = |key: &str| entry.num_field(key).filter(|n| n.is_finite() && *n >= 0.0).unwrap_or(0.0);
            let text = entry.str_field("text").unwrap_or_default().to_string();
            let Some(kind) = ClipKind::ALL.get(number("kind") as usize).copied() else {
                continue;
            };
            let id = number("id") as u64;
            if id == 0 || (text.is_empty() && kind != ClipKind::Image) || out.get(id).is_some() {
                continue;
            }
            out.next = out.next.max(id);
            out.list.push(Clip {
                id,
                kind,
                text,
                html: entry.str_field("html").map(String::from),
                program: entry.str_field("program").unwrap_or_default().into(),
                first: number("first") as i64,
                last: number("last") as i64,
                times: (number("times") as u32).max(1),
                pinned: entry.bool_field("pinned").unwrap_or(false),
                mark: number("mark") as u64,
                bytes: number("bytes") as u64,
                width: number("width") as u32,
                height: number("height") as u32,
            });
        }
        Ok(out)
    }
}

/// Heading for something copied at `then`.
pub fn age(then: i64, now: i64) -> &'static str {
    match now.div_euclid(86_400) - then.div_euclid(86_400) {
        i64::MIN..=0 => "Today",
        1 => "Yesterday",
        2..=6 => "Last 7 Days",
        7..=29 => "Last 30 Days",
        _ => "Older",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str, now: i64) -> Clip {
        Clip::text(text.into(), None, "C:\\Apps\\chrome.exe".into(), now)
    }

    #[test]
    fn kinds_are_told_apart() {
        for (sample, kind) in [
            ("hello", ClipKind::Text),
            ("#1d1d1d", ClipKind::Color),
            (" #FFF ", ClipKind::Color),
            ("rgb(1, 2, 3)", ClipKind::Color),
            ("#12", ClipKind::Text),
            ("rgb(1,2,300)", ClipKind::Text),
            ("https://github.com/a", ClipKind::Link),
            ("see https://github.com", ClipKind::Text),
        ] {
            assert_eq!(ClipKind::of(sample), kind, "{sample}");
        }
        assert_eq!(color("#0af"), Some(0x00AAFF));
        assert_eq!(color("#é1"), None);
    }

    #[test]
    fn the_same_copy_moves_up_and_keeps_its_pin() {
        let mut clips = Clips::default();
        let a = clips.add(text("a", 1));
        clips.add(text("b", 2));
        clips.toggle_pin(a);
        assert_eq!(clips.add(text("a", 3)), a);
        assert_eq!(clips.list.len(), 2);
        let top = &clips.list[0];
        assert_eq!((top.text.as_str(), top.first, top.last, top.times, top.pinned), ("a", 1, 3, 2, true));
        assert_eq!((clips.copied(0), clips.copied(1), clips.copied(2)), (Some("a"), Some("b"), None));
    }

    #[test]
    fn old_and_too_many_entries_go_but_pinned_ones_stay() {
        let mut clips = Clips::default();
        let kept = clips.add(text("pinned", 0));
        clips.toggle_pin(kept);
        for i in 0..MOST_CLIPS + 5 {
            clips.add(text(&format!("n{i}"), 1_000));
        }
        assert!(clips.trim(1_000, 7));
        assert_eq!(clips.list.len(), MOST_CLIPS + 1);
        assert!(!clips.trim(1_000, 7));
        assert!(clips.trim(8 * 86_400 + 1_000, 7));
        assert_eq!(clips.list.len(), 1);
        let big = |mark: &str| text(&mark.repeat(4 * 1024 * 1024), 9);
        clips.add(big("x"));
        clips.add(big("y"));
        clips.trim(9, 7);
        assert_eq!(clips.list.len(), 2, "the older big one went");
        assert!(clips.list[0].text.starts_with('y'));
        let mut clips = Clips::default();
        clips.add(text("small", 9));
        for n in 0..3u8 {
            clips.add(Clip { bytes: MOST_IMAGE_BYTES / 2, ..Clip::image(&[n], 1, 1, String::new(), 9) });
        }
        clips.trim(9, 7);
        let kinds: Vec<_> = clips.list.iter().map(|clip| clip.kind).collect();
        assert_eq!(kinds, [ClipKind::Image, ClipKind::Image, ClipKind::Text]);
    }

    #[test]
    fn words_find_text_app_and_type() {
        let mut clips = Clips::default();
        clips.add(text("Meeting NOTES for Monday", 1));
        clips.add(Clip::image(&[1, 2, 3], 640, 480, "C:\\snip.exe".into(), 2));
        clips.add(Clip::files(&["C:\\a\\One.txt".into(), "C:\\Two.txt".into()], String::new(), 3));
        assert_eq!(clips.find("notes monday", None), [2]);
        assert_eq!(clips.find("chrome", None), [2]);
        assert_eq!(clips.find("640", None), [1]);
        assert_eq!(clips.find("", Some(ClipKind::Files)), [0]);
        assert!(clips.find("zzz", None).is_empty());
        clips.toggle_pin(clips.list[2].id);
        assert_eq!(clips.find("", None), [2, 0, 1]);
        assert_eq!(clips.list[0].title(), "One.txt and 1 more");
        assert_eq!(clips.list[1].source(), "Snip");
    }

    #[test]
    fn the_history_comes_back_and_broken_entries_do_not() {
        let mut clips = Clips::default();
        clips.add(Clip { html: Some("<b>a</b>".into()), ..text("a\r\n\"ب\"", 5) });
        clips.add(Clip::image(&[9; 50], 4, 3, "x".into(), 6));
        let again = Clips::parse(&Json::parse(&clips.json().dump()).unwrap()).unwrap();
        assert_eq!(again, clips);
        let odd = r#"{"clips":[5,{"id":1},{"id":2,"text":"ok","times":-3},{"id":2,"text":"twice"},{"id":3,"kind":77,"text":"x"}]}"#;
        let odd = Clips::parse(&Json::parse(odd).unwrap()).unwrap();
        assert_eq!((odd.list.len(), odd.list[0].times), (1, 1));
        assert!(Clips::parse(&Json::object()).is_err());
    }

    #[test]
    fn days_have_names() {
        let day = 86_400;
        assert_eq!(age(day * 10, day * 10 + 50), "Today");
        assert_eq!(age(day * 10 - 1, day * 10), "Yesterday");
        assert_eq!(age(day * 4, day * 10), "Last 7 Days");
        assert_eq!(age(day * 4, day * 20), "Last 30 Days");
        assert_eq!(age(0, day * 90), "Older");
        assert_eq!(age(day * 11, day * 10), "Today", "a clock that was set back");
    }

    #[test]
    fn a_full_history_is_searched_quickly() {
        let mut clips = Clips::default();
        for i in 0..MOST_CLIPS {
            clips.add(text(&format!("{i} {}", "some words here ".repeat(60)), 1));
        }
        let start = std::time::Instant::now();
        assert_eq!(clips.find("777 words", None).len(), 1);
        let limit = if cfg!(debug_assertions) { 600 } else { 40 };
        assert!(start.elapsed().as_millis() < limit, "{:?}", start.elapsed());
    }
}
