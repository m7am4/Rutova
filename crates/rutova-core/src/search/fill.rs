//! Fills in placeholders such as `{date}` in snippet texts and quicklinks.

use std::borrow::Cow;
use std::collections::HashSet;

const MAX_BYTES: usize = 1 << 20;
const MAX_WORK: usize = 16 * MAX_BYTES;
const MAX_ARGUMENTS: usize = 3;
const MAX_ATTRIBUTES: usize = 3;
const MAX_MODIFIERS: usize = 16;
const DAY: i64 = 86_400;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = [
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Argument {
    pub name: String,
    pub default: Option<String>,
    pub options: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stamp {
    Date,
    Time,
    DateTime,
    Day,
}

/// What the placeholders need to know about the PC.
pub trait World {
    /// Local time as seconds since 1970 with the local offset already added.
    fn local_seconds(&self) -> i64;
    /// Date/time the way Windows writes it for this user or the given locale ("fr-FR"); None = unknown locale.
    fn written(&self, what: Stamp, local_seconds: i64, locale: Option<&str>) -> Option<String>;
    /// 0 = newest copied text.
    fn copied(&self, back: usize) -> Option<String>;
    fn uuid(&self) -> String;
    fn snippet(&self, name: &str) -> Option<String>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    Snippet,
    WebLink,
    Path,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filled {
    pub text: String,
    pub cursor: Option<usize>,
}

/// Distinct arguments in order, at most 3; including those of nested snippets.
pub fn arguments(template: &str, world: &dyn World) -> Vec<Argument> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for part in split(template) {
        match part {
            Part::Known(Placeholder { what: What::Argument(argument), .. }) => note(&mut found, argument),
            Part::Known(Placeholder { what: What::Snippet(name), .. }) if seen.insert(name) => {
                for inner in split(&world.snippet(name).unwrap_or_default()) {
                    if let Part::Known(Placeholder { what: What::Argument(argument), .. }) = inner {
                        note(&mut found, argument);
                    }
                }
            }
            _ => {}
        }
        if found.len() == MAX_ARGUMENTS {
            break;
        }
    }
    found
}

fn note(found: &mut Vec<Argument>, argument: Argument) {
    if found.len() < MAX_ARGUMENTS && found.iter().all(|known| known.name != argument.name) {
        found.push(argument);
    }
}

pub fn fill(template: &str, values: &[(String, String)], world: &dyn World, kind: Use) -> Filled {
    let parts = split(template);
    let mut pieces = parts.iter().filter(|part| !matches!(part, Part::Text(text) if text.trim().is_empty()));
    let alone = matches!((pieces.next(), pieces.next()), (Some(Part::Known(_)), None));
    let mut filler = Filler {
        world,
        values,
        arguments: arguments(template, world),
        now: world.local_seconds(),
        work: 0,
    };
    let place = Place {
        nested: false,
        cursor: kind == Use::Snippet,
        encode: kind == Use::WebLink && !alone,
    };
    let mut filled = filler.run(parts, place);
    if kind != Use::Snippet {
        filled.cursor = None;
    }
    filled
}

#[derive(Clone, Copy)]
struct Place {
    nested: bool,
    cursor: bool,
    encode: bool,
}

struct Filler<'a> {
    world: &'a dyn World,
    values: &'a [(String, String)],
    arguments: Vec<Argument>,
    now: i64,
    work: usize,
}

impl Filler<'_> {
    fn run(&mut self, parts: Vec<Part>, place: Place) -> Filled {
        let mut out = plain(String::new());
        for part in parts {
            let (text, cursor) = match part {
                Part::Text(text) => (Cow::Borrowed(text), None),
                Part::Known(placeholder) => match self.value(&placeholder.what, place) {
                    Some(value) => {
                        let value = self.changed(value, &placeholder.modifiers, place.encode);
                        (Cow::Owned(value.text), value.cursor)
                    }
                    None => (Cow::Borrowed(placeholder.typed), None),
                },
            };
            out.cursor = out.cursor.or(cursor.map(|at| out.text.len() + at));
            out.text.push_str(&text);
            if out.text.len() > MAX_BYTES || self.work > MAX_WORK {
                break;
            }
        }
        cut(&mut out);
        out
    }

    /// None when the placeholder has to stay as it was typed.
    fn value(&mut self, what: &What, place: Place) -> Option<Filled> {
        Some(match what {
            What::Clipboard(back) => plain(self.world.copied(*back).unwrap_or_default()),
            What::Cursor => {
                return place.cursor.then(|| Filled { text: String::new(), cursor: Some(0) });
            }
            What::Moment { stamp, style, offset } => {
                let seconds = moved(self.now, offset)?;
                plain(match style {
                    Style::Windows(locale) => self.world.written(*stamp, seconds, *locale)?,
                    Style::Pattern(pattern) => formatted(pattern, seconds)?,
                })
            }
            What::Uuid => plain(self.world.uuid()),
            What::Snippet(_) if place.nested => return None,
            What::Snippet(name) => {
                let source = self.world.snippet(name)?;
                self.work += source.len();
                self.run(split(&source), Place { nested: true, cursor: true, encode: false })
            }
            What::Argument(argument) => {
                let known = self.arguments.iter().find(|known| known.name == argument.name)?;
                let given = self.values.iter().find(|(name, _)| *name == known.name);
                let given = given.map(|(_, value)| value).filter(|value| !value.is_empty());
                plain(given.or(known.default.as_ref()).cloned().unwrap_or_default())
            }
        })
    }

    fn changed(&mut self, mut value: Filled, modifiers: &[Modifier], encode: bool) -> Filled {
        self.work += value.text.len() * (1 + modifiers.len());
        cut(&mut value);
        for modifier in modifiers {
            modifier.apply(&mut value);
        }
        if encode && !modifiers.iter().any(|m| matches!(m, Modifier::Raw | Modifier::PercentEncode)) {
            Modifier::PercentEncode.apply(&mut value);
        }
        value
    }
}

fn plain(text: String) -> Filled {
    Filled { text, cursor: None }
}

/// Keeps a text within the limit.
fn cut(filled: &mut Filled) {
    if filled.text.len() > MAX_BYTES {
        let mut end = MAX_BYTES;
        while !filled.text.is_char_boundary(end) {
            end -= 1;
        }
        filled.text.truncate(end);
    }
    filled.cursor = filled.cursor.map(|at| at.min(filled.text.len()));
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Modifier {
    Uppercase,
    Lowercase,
    Trim,
    PercentEncode,
    JsonStringify,
    Raw,
}

impl Modifier {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "uppercase" => Modifier::Uppercase,
            "lowercase" => Modifier::Lowercase,
            "trim" => Modifier::Trim,
            "percent-encode" => Modifier::PercentEncode,
            "json-stringify" => Modifier::JsonStringify,
            "raw" => Modifier::Raw,
            _ => return None,
        })
    }

    /// The cursor of a nested snippet stays between the same letters.
    fn apply(self, value: &mut Filled) {
        let text = &value.text;
        let before = value.cursor.map(|at| &text[..at]);
        let (new, cursor) = match self {
            Modifier::Uppercase => (text.to_uppercase(), before.map(|b| b.to_uppercase().len())),
            Modifier::Lowercase => (text.to_lowercase(), before.map(|b| b.to_lowercase().len())),
            Modifier::Trim => {
                let trimmed = text.trim();
                let gone = text.len() - text.trim_start().len();
                (trimmed.to_string(), before.map(|b| b.len().saturating_sub(gone).min(trimmed.len())))
            }
            Modifier::PercentEncode => (percent_encoded(text), before.map(|b| percent_encoded(b).len())),
            Modifier::JsonStringify => {
                (format!("\"{}\"", json_escaped(text)), before.map(|b| 1 + json_escaped(b).len()))
            }
            Modifier::Raw => return,
        };
        *value = Filled { text: new, cursor };
        cut(value);
    }
}

fn percent_encoded(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[usize::from(byte >> 4)] as char);
            out.push(HEX[usize::from(byte & 15)] as char);
        }
    }
    out
}

fn json_escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

enum Part<'a> {
    Text(&'a str),
    Known(Placeholder<'a>),
}

struct Placeholder<'a> {
    typed: &'a str,
    what: What<'a>,
    modifiers: Vec<Modifier>,
}

enum What<'a> {
    Clipboard(usize),
    Cursor,
    Moment { stamp: Stamp, style: Style<'a>, offset: Vec<(i64, char)> },
    Uuid,
    Snippet(&'a str),
    Argument(Argument),
}

enum Style<'a> {
    Windows(Option<&'a str>),
    Pattern(&'a str),
}

fn split(template: &str) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    let mut text_from = 0;
    let mut at = 0;
    while let Some(found) = template[at..].find('{') {
        let open = at + found;
        if let Some(placeholder) = read(&template[open..]) {
            if text_from < open {
                parts.push(Part::Text(&template[text_from..open]));
            }
            at = open + placeholder.typed.len();
            text_from = at;
            parts.push(Part::Known(placeholder));
        } else {
            at = open + 1;
        }
    }
    if text_from < template.len() {
        parts.push(Part::Text(&template[text_from..]));
    }
    parts
}

/// Reads the placeholder at the start of `text`, or gives None when it is just text.
fn read(text: &str) -> Option<Placeholder<'_>> {
    let (name, mut rest) = word(text.strip_prefix('{')?)?;
    if !matches!(
        name,
        "clipboard" | "cursor" | "date" | "time" | "datetime" | "day" | "uuid" | "snippet" | "argument"
    ) {
        return None;
    }

    let mut attributes = Attributes::default();
    loop {
        let next = rest.trim_start();
        if next.starts_with(['|', '}']) {
            rest = next;
            break;
        }
        if next.len() == rest.len() || attributes.0.len() == MAX_ATTRIBUTES {
            return None;
        }
        let (key, after) = word(next)?;
        let (value, after) = attribute_value(after.strip_prefix('=')?)?;
        if attributes.0.iter().any(|(known, _)| *known == key) {
            return None;
        }
        attributes.0.push((key, value));
        rest = after;
    }

    let mut modifiers = Vec::new();
    while let Some(after) = rest.strip_prefix('|') {
        let (modifier, after) = word(after.trim_start())?;
        if modifiers.len() == MAX_MODIFIERS {
            return None;
        }
        modifiers.push(Modifier::named(modifier)?);
        rest = after.trim_start();
    }
    let rest = rest.strip_prefix('}')?;

    let what = meaning(name, &mut attributes)?;
    let extra = !attributes.0.is_empty() || (matches!(what, What::Cursor) && !modifiers.is_empty());
    (!extra).then(|| Placeholder {
        typed: &text[..text.len() - rest.len()],
        what,
        modifiers,
    })
}

/// Small letters and dashes at the start, and what follows them.
fn word(text: &str) -> Option<(&str, &str)> {
    let end = text.find(|c: char| !c.is_ascii_lowercase() && c != '-').unwrap_or(text.len());
    (end > 0).then(|| text.split_at(end))
}

fn attribute_value(text: &str) -> Option<(&str, &str)> {
    if let Some(quoted) = text.strip_prefix('"') {
        return quoted.split_once('"');
    }
    let end = text.find(|c: char| c.is_whitespace() || "{}|\"".contains(c))?;
    (end > 0).then(|| text.split_at(end))
}

#[derive(Default)]
struct Attributes<'a>(Vec<(&'a str, &'a str)>);

impl<'a> Attributes<'a> {
    fn take(&mut self, key: &str) -> Option<&'a str> {
        let index = self.0.iter().position(|(known, _)| *known == key)?;
        Some(self.0.remove(index).1)
    }
}

/// Takes the attributes it knows; any that are left over make it unknown text.
fn meaning<'a>(name: &str, attributes: &mut Attributes<'a>) -> Option<What<'a>> {
    let stamp = match name {
        "clipboard" => {
            let back = match attributes.take("offset") {
                None => 0,
                Some(digits) if is_number(digits) => digits.parse().unwrap_or(usize::MAX),
                Some(_) => return None,
            };
            return Some(What::Clipboard(back));
        }
        "cursor" => return Some(What::Cursor),
        "uuid" => return Some(What::Uuid),
        "snippet" => return attributes.take("name").map(What::Snippet),
        "argument" => {
            let options: Vec<String> = attributes
                .take("options")
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|option| !option.is_empty())
                .map(String::from)
                .collect();
            let default = attributes
                .take("default")
                .map(String::from)
                .filter(|default| options.is_empty() || options.contains(default));
            let name = attributes.take("name").unwrap_or_default().to_string();
            return Some(What::Argument(Argument { name, default, options }));
        }
        "date" => Stamp::Date,
        "time" => Stamp::Time,
        "datetime" => Stamp::DateTime,
        "day" => Stamp::Day,
        _ => return None,
    };
    let offset = match attributes.take("offset") {
        Some(text) => steps(text)?,
        None => Vec::new(),
    };
    let style = match (attributes.take("format"), attributes.take("locale")) {
        (Some(_), Some(_)) | (Some(""), _) | (_, Some("")) => return None,
        (Some(pattern), None) => Style::Pattern(pattern),
        (None, locale) => Style::Windows(locale),
    };
    Some(What::Moment { stamp, style, offset })
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// "+2y -3d" as numbers with their units.
fn steps(text: &str) -> Option<Vec<(i64, char)>> {
    let steps: Option<Vec<_>> = text
        .split_whitespace()
        .map(|step| {
            let unit = step.chars().last().filter(|unit| "yMdhm".contains(*unit))?;
            let number = &step[..step.len() - 1];
            let digits = number.strip_prefix(['+', '-'])?;
            is_number(digits).then_some(())?;
            Some((number.parse().ok()?, unit))
        })
        .collect();
    steps.filter(|steps| !steps.is_empty())
}

/// The moment after all steps, or None when it leaves the years 1 to 9999.
fn moved(mut seconds: i64, steps: &[(i64, char)]) -> Option<i64> {
    in_range(seconds)?;
    for &(count, unit) in steps {
        seconds = match unit {
            'y' => add_months(seconds, count.checked_mul(12)?)?,
            'M' => add_months(seconds, count)?,
            'd' => seconds.checked_add(count.checked_mul(DAY)?)?,
            'h' => seconds.checked_add(count.checked_mul(3_600)?)?,
            _ => seconds.checked_add(count.checked_mul(60)?)?,
        };
        in_range(seconds)?;
    }
    Some(seconds)
}

fn in_range(seconds: i64) -> Option<()> {
    (-719_162..=2_932_896).contains(&seconds.div_euclid(DAY)).then_some(())
}

/// 31 January and one month is the last day of February.
fn add_months(seconds: i64, count: i64) -> Option<i64> {
    let (year, month, day) = date_of(seconds.div_euclid(DAY));
    let months = (year * 12 + month - 1).checked_add(count)?;
    let (year, month) = (months.div_euclid(12), months.rem_euclid(12) + 1);
    if !(1..=9999).contains(&year) {
        return None;
    }
    let last = i64::from(crate::widgets::days_in_month(year as i32, month as u32));
    Some(day_number(year, month, day.min(last)) * DAY + seconds.rem_euclid(DAY))
}

// The same sums as in calc/dates.rs, which keeps them to itself.
fn day_number(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let in_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + in_year - 719_468
}

fn date_of(day: i64) -> (i64, i64, i64) {
    let day = day + 719_468;
    let era = day.div_euclid(146_097);
    let in_era = day.rem_euclid(146_097);
    let year = (in_era - in_era / 1_460 + in_era / 36_524 - in_era / 146_096) / 365;
    let in_year = in_era - (365 * year + year / 4 - year / 100);
    let part = (5 * in_year + 2) / 153;
    let month = (part + 2) % 12 + 1;
    (era * 400 + year + i64::from(month <= 2), month, in_year - (153 * part + 2) / 5 + 1)
}

/// Writes a moment in a pattern such as "yyyy-MM-dd".
fn formatted(pattern: &str, seconds: i64) -> Option<String> {
    let day = seconds.div_euclid(DAY);
    let (year, month, date) = date_of(day);
    let clock = seconds.rem_euclid(DAY);
    let (hour, minute, second) = (clock / 3_600, clock / 60 % 60, clock % 60);
    let weekday = WEEKDAYS[day.rem_euclid(7) as usize];
    let month_name = MONTHS[month as usize - 1];

    let mut out = String::new();
    let mut quoted = false;
    let mut letters = pattern.chars().peekable();
    while let Some(letter) = letters.next() {
        if letter == '\'' {
            if letters.next_if_eq(&'\'').is_some() {
                out.push('\'');
            } else {
                quoted = !quoted;
            }
            continue;
        }
        if quoted || !letter.is_ascii_alphabetic() {
            out.push(letter);
            continue;
        }
        let mut count = 1;
        while letters.next_if_eq(&letter).is_some() {
            count += 1;
        }
        let (number, width) = match (letter, count) {
            ('y', 2) => (year % 100, 2),
            ('y', 1 | 4) => (year, count),
            ('M', 1 | 2) => (month, count),
            ('d', 1 | 2) => (date, count),
            ('H', 1 | 2) => (hour, count),
            ('h', 1 | 2) => ((hour + 11) % 12 + 1, count),
            ('m', 1 | 2) => (minute, count),
            ('s', 1 | 2) => (second, count),
            ('S', 1..=3) => (0, count),
            ('M' | 'E' | 'a', _) => {
                out.push_str(match (letter, count) {
                    ('M', 3) => &month_name[..3],
                    ('M', 4) => month_name,
                    ('E', 1..=3) => &weekday[..3],
                    ('E', 4) => weekday,
                    ('a', 1) if hour < 12 => "AM",
                    ('a', 1) => "PM",
                    _ => return None,
                });
                continue;
            }
            _ => return None,
        };
        out.push_str(&format!("{number:0width$}"));
    }
    (!quoted).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::time::Instant;

    const NOW: i64 = 1_801_404_309;

    struct Fake {
        now: i64,
        copies: Vec<String>,
        snippets: Vec<(String, String)>,
        ids: Cell<u32>,
    }

    impl World for Fake {
        fn local_seconds(&self) -> i64 {
            self.now
        }
        fn written(&self, what: Stamp, seconds: i64, locale: Option<&str>) -> Option<String> {
            match locale {
                None => Some(format!("{what:?} {}", formatted("yyyy-MM-dd HH:mm", seconds)?)),
                Some("fr-FR") => Some(format!("{what:?} {}", formatted("dd/MM/yyyy", seconds)?)),
                Some(_) => None,
            }
        }
        fn copied(&self, back: usize) -> Option<String> {
            self.copies.get(back).cloned()
        }
        fn uuid(&self) -> String {
            self.ids.set(self.ids.get() + 1);
            format!("id-{}", self.ids.get())
        }
        fn snippet(&self, name: &str) -> Option<String> {
            self.snippets.iter().find(|(known, _)| known == name).map(|(_, text)| text.clone())
        }
    }

    fn world(copies: &[&str], snippets: &[(&str, &str)]) -> Fake {
        Fake {
            now: NOW,
            copies: copies.iter().map(|c| c.to_string()).collect(),
            snippets: snippets.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
            ids: Cell::new(0),
        }
    }

    fn values(values: &[(&str, &str)]) -> Vec<(String, String)> {
        values.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect()
    }

    fn text(template: &str) -> String {
        fill(template, &[], &world(&["new copy", "old copy"], &[]), Use::Snippet).text
    }

    fn link(template: &str, copy: &str) -> String {
        fill(template, &[], &world(&[copy], &[]), Use::WebLink).text
    }

    fn at(now: i64, template: &str) -> String {
        fill(template, &[], &Fake { now, ..world(&[], &[]) }, Use::Snippet).text
    }

    fn stays(template: &str) {
        assert_eq!(text(template), template);
    }

    #[test]
    fn copied_text_is_filled_in() {
        assert_eq!(text("a {clipboard} b"), "a new copy b");
        assert_eq!(text("{clipboard offset=1}{clipboard offset=\"0\"}"), "old copynew copy");
        assert_eq!(text("[{clipboard offset=2}]"), "[]");
        assert_eq!(text("[{clipboard offset=99999999999999999999999999}]"), "[]");
        for bad in ["{clipboard offset=-1}", "{clipboard offset=x}", "{clipboard offset=}", "{clipboard offset=\"\"}"] {
            stays(bad);
        }
    }

    #[test]
    fn the_first_cursor_counts() {
        let filled = fill("é{cursor}b{cursor}{clipboard}", &[], &world(&["x"], &[]), Use::Snippet);
        assert_eq!(filled, Filled { text: "ébx".into(), cursor: Some(2) });
        assert_eq!(fill("none", &[], &world(&[], &[]), Use::Snippet).cursor, None);
        stays("{cursor | trim}");
        stays("{cursor name=\"a\"}");
    }

    #[test]
    fn links_and_paths_have_no_cursor() {
        for kind in [Use::WebLink, Use::Path] {
            let filled = fill("a{cursor}b", &[], &world(&[], &[]), kind);
            assert_eq!(filled, plain("a{cursor}b".into()));
            let filled = fill("a{snippet name=\"s\"}", &[], &world(&[], &[("s", "b{cursor}c")]), kind);
            assert_eq!(filled, plain("abc".into()));
        }
    }

    #[test]
    fn dates_are_written_as_windows_does() {
        assert_eq!(text("{date}|{time}"), "Date 2027-01-31 14:05|Time 2027-01-31 14:05");
        assert_eq!(text("{datetime}|{day}"), "DateTime 2027-01-31 14:05|Day 2027-01-31 14:05");
        assert_eq!(text("{date locale=\"fr-FR\"}"), "Date 31/01/2027");
        assert_eq!(text("{day offset=+1d locale=fr-FR}"), "Day 01/02/2027");
        stays("{date locale=\"xx-YY\"}");
        stays("{date locale=\"\"}");
        stays("{date locale=\"fr-FR\" format=\"yyyy\"}");
    }

    #[test]
    fn own_date_patterns_work() {
        assert_eq!(text("{date format=\"yyyy-MM-dd HH:mm:ss.SSS\"}"), "2027-01-31 14:05:09.000");
        assert_eq!(text("{date format=\"MMM d, h:mm a\"}"), "Jan 31, 2:05 PM");
        assert_eq!(text("{time format=\"EEEE EEE E MMMM M yy y H m s hh\"}"), "Sunday Sun Sun January 1 27 2027 14 5 9 02");
        assert_eq!(text("{date format=yyyy'T'HH}"), "2027T14");
        assert_eq!(text("{date format=\"h 'o''clock' ''yy 'été {date}'\"}"), "2 o'clock '27 été {date}");
        assert_eq!(text("{date format=\"yyyy年M月d日\"}"), "2027年1月31日");
        for bad in ["yyyy Q", "yyyyy", "yyy", "MMMMM", "ddd", "aa", "SSSS", "'open", ""] {
            stays(&format!("{{date format=\"{bad}\"}}"));
        }
    }

    #[test]
    fn midnight_and_noon_are_twelve() {
        let midnight = NOW - NOW.rem_euclid(DAY);
        assert_eq!(at(midnight, "{time format=\"h a H\"}"), "12 AM 0");
        assert_eq!(at(midnight + DAY / 2, "{time format=\"h a\"}"), "12 PM");
        assert_eq!(at(-1, "{time format=\"EEE yyyy-MM-dd HH:mm:ss\"}"), "Wed 1969-12-31 23:59:59");
    }

    #[test]
    fn offsets_move_the_date() {
        let day = |offset: &str| text(&format!("{{date offset=\"{offset}\" format=\"yyyy-MM-dd HH:mm\"}}"));
        assert_eq!(day("+1d"), "2027-02-01 14:05");
        assert_eq!(day("+2y +5M -3d +3h +30m"), "2029-06-27 17:35");
        assert_eq!(day("+1M"), "2027-02-28 14:05");
        assert_eq!(day("+13M"), "2028-02-29 14:05");
        assert_eq!(day("-2M"), "2026-11-30 14:05");
        assert_eq!(day("+1m"), "2027-01-31 14:06");
        assert_eq!(day("-15h"), "2027-01-30 23:05");
        assert_eq!(text("{date offset=-3d format=dd}"), "28");
        let leap_day = day_number(2028, 2, 29) * DAY;
        assert_eq!(at(leap_day, "{date offset=+1y format=yyyy-MM-dd}"), "2029-02-28");
    }

    #[test]
    fn wrong_or_huge_offsets_stay_as_typed() {
        for bad in ["+ 2d", "2d", "+d", "+2", "+2D", "+2w", "+2é", "++2d", "+2d+3d", "", " "] {
            stays(&format!("{{date offset=\"{bad}\"}}"));
        }
        for unit in ["y", "M", "d", "h", "m"] {
            for number in ["9223372036854775807", "99999999999999999999999", "1000000000000"] {
                stays(&format!("{{date offset=\"+{number}{unit}\"}}"));
                stays(&format!("{{date offset=\"-{number}{unit}\"}}"));
            }
        }
        stays("{date offset=\"-9223372036854775808y\"}");
        stays("{date offset=+7973y}");
        assert_eq!(text("{date offset=+7972y format=yyyy}"), "9999");
        for now in [i64::MIN, i64::MAX] {
            assert_eq!(at(now, "{date}{day format=E}"), "{date}{day format=E}");
        }
    }

    #[test]
    fn dates_turn_into_day_counts_and_back() {
        for day in (-719_162..=2_932_896).step_by(97) {
            let (year, month, date) = date_of(day);
            assert_eq!(day_number(year, month, date), day);
        }
        assert_eq!(date_of(-719_162), (1, 1, 1));
        assert_eq!(date_of(2_932_896), (9999, 12, 31));
    }

    #[test]
    fn every_uuid_is_new() {
        assert_eq!(text("{uuid} {uuid}"), "id-1 id-2");
        stays("{uuid format=\"x\"}");
    }

    #[test]
    fn snippets_can_hold_one_more_level() {
        let world = world(
            &["copy"],
            &[("Sig", "Bye, {clipboard}{cursor}!"), ("Outer", "<{snippet name=\"Sig\"}>"), ("Me", "{snippet name=\"Me\"}")],
        );
        let fill = |template: &str| fill(template, &[], &world, Use::Snippet);
        assert_eq!(fill("Hi. {snippet name=\"Sig\"}"), Filled { text: "Hi. Bye, copy!".into(), cursor: Some(13) });
        assert_eq!(fill("{cursor}{snippet name=\"Sig\"}").cursor, Some(0));
        assert_eq!(fill("{snippet name=\"Outer\"}").text, "<{snippet name=\"Sig\"}>");
        assert_eq!(fill("{snippet name=Me}").text, "{snippet name=\"Me\"}");
        for unknown in ["{snippet name=\"Gone\"}", "{snippet}", "{snippet name=\"Sig\" x=\"y\"}"] {
            assert_eq!(fill(unknown).text, unknown);
        }
    }

    #[test]
    fn a_nested_cursor_follows_the_modifiers() {
        let world = world(&[], &[("s", "  ß\"{cursor}é ")]);
        let split = |modifier: &str| {
            let filled = fill(&format!("a{{snippet name=\"s\" | {modifier}}}"), &[], &world, Use::Snippet);
            let (before, after) = filled.text.split_at(filled.cursor.unwrap());
            format!("{before}^{after}")
        };
        assert_eq!(split("uppercase"), "a  SS\"^É ");
        assert_eq!(split("trim"), "aß\"^é");
        assert_eq!(split("percent-encode"), "a%20%20%C3%9F%22^%C3%A9%20");
        assert_eq!(split("json-stringify"), "a\"  ß\\\"^é \"");
    }

    #[test]
    fn arguments_are_listed_once_and_in_order() {
        let world = world(&[], &[("s", "{argument name=\"inner\"}{argument name=\"tone\"}")]);
        let found = arguments(
            "{argument} {argument name=\"tone\" default=\"kind\"} {argument} {snippet name=\"s\"} {argument name=\"late\"}",
            &world,
        );
        let make = |name: &str, default: Option<&str>| Argument {
            name: name.into(),
            default: default.map(String::from),
            options: vec![],
        };
        assert_eq!(found, [make("", None), make("tone", Some("kind")), make("inner", None)]);
        assert!(arguments("{argument foo=\"x\"} {date}", &world).is_empty());
    }

    #[test]
    fn options_win_over_a_strange_default() {
        let world = world(&[], &[]);
        let found = arguments("{argument options=\"a, b c,,\" default=\"b c\"}{argument name=\"n\" default=\"z\" options=\"a\"}", &world);
        assert_eq!(found[0].options, ["a", "b c"]);
        assert_eq!(found[0].default.as_deref(), Some("b c"));
        assert_eq!(found[1].default, None);
    }

    #[test]
    fn argument_values_are_filled_in() {
        let given = values(&[("", "one"), ("tone", "two"), ("blank", "")]);
        let fill = |template: &str| fill(template, &given, &world(&[], &[("s", "{argument name=tone}")]), Use::Snippet).text;
        assert_eq!(fill("{argument} {argument name=\"tone\"} {argument}"), "one two one");
        assert_eq!(fill("{snippet name=s}"), "two");
        assert_eq!(fill("{argument name=\"x\" default=\"d\"}{argument name=\"x\"}[{argument name=\"y\"}]"), "dd[]");
        assert_eq!(fill("{argument name=\"blank\" default=\"d\"}"), "d");
    }

    #[test]
    fn a_fourth_argument_stays_as_typed() {
        let given = values(&[("a", "1"), ("b", "2"), ("c", "3"), ("d", "4")]);
        let template = "{argument name=a}{argument name=b}{argument name=c}{argument name=d}{argument name=a}";
        assert_eq!(fill(template, &given, &world(&[], &[]), Use::WebLink).text, "123{argument name=d}1");
    }

    #[test]
    fn modifiers_run_in_order() {
        let changed = |template: &str| fill(template, &[], &world(&["  Hé \"q\"\n"], &[]), Use::Snippet).text;
        assert_eq!(changed("{clipboard | trim | uppercase}"), "HÉ \"Q\"");
        assert_eq!(changed("{clipboard|trim|lowercase|percent-encode}"), "h%C3%A9%20%22q%22");
        assert_eq!(changed("{clipboard | json-stringify}"), "\"  Hé \\\"q\\\"\\n\"");
        assert_eq!(changed("{clipboard | percent-encode | lowercase | trim}"), "%20%20h%c3%a9%20%22q%22%0a");
        assert_eq!(changed("{clipboard offset=0 | raw}"), "  Hé \"q\"\n");
        assert_eq!(json_escaped("\\\u{1}\u{8}\u{c}\r\t"), "\\\\\\u0001\\b\\f\\r\\t");
        for bad in ["{clipboard | }", "{clipboard | shout}", "{clipboard || trim}", "{clipboard | trim", "{clipboard | TRIM}"] {
            assert_eq!(changed(bad), bad);
        }
    }

    #[test]
    fn values_in_web_links_are_encoded_once() {
        assert_eq!(link("https://a.b/?q={clipboard}&x= y", "a b&ü/~-._"), "https://a.b/?q=a%20b%26%C3%BC%2F~-._&x= y");
        assert_eq!(link("q={clipboard | percent-encode}", "a b"), "q=a%20b");
        assert_eq!(link("q={clipboard | raw}", "a b"), "q=a b");
        assert_eq!(link("q={clipboard | uppercase}", "a b"), "q=A%20B");
        assert_eq!(link("{clipboard}{clipboard}", "a/"), "a%2Fa%2F");
        let world = world(&["a b"], &[("s", "x {clipboard}")]);
        assert_eq!(fill("q={snippet name=s}", &[], &world, Use::WebLink).text, "q=x%20a%20b");
        assert_eq!(fill("C:\\{clipboard}", &[], &world, Use::Path).text, "C:\\a b");
    }

    #[test]
    fn a_link_that_is_only_a_placeholder_is_not_encoded() {
        assert_eq!(link("{clipboard}", "https://a.b/c d"), "https://a.b/c d");
        assert_eq!(link(" {clipboard | trim}", " https://a.b "), " https://a.b");
        assert_eq!(link("{clipboard | percent-encode}", "a b"), "a%20b");
    }

    #[test]
    fn code_and_unknown_words_stay_as_typed() {
        for same in [
            "",
            "{",
            "}{",
            "{}",
            "{foo}",
            "{Date}",
            "{ date }",
            "{date",
            "{date format=\"yyyy",
            "{dates}",
            "{date foo=\"x\"}",
            "{date offset=\"+1d\" offset=\"+1d\"}",
            "{date offset =\"+1d\"}",
            "{argument name=\"a\"default=\"b\"}",
            "{\"a\":1, \"b\":{\"c\":[]}}",
            "a { color: red; } @media { b { top: 0 } }",
            "fn main() { let {date, time} = x; }",
            "🎉{é}{",
        ] {
            stays(same);
        }
        assert_eq!(text("{\"a\":\"{clipboard}\"}"), "{\"a\":\"new copy\"}");
        assert_eq!(text("{{clipboard}}"), "{new copy}");
        assert_eq!(text("{date {clipboard}"), "{date new copy");
        assert_eq!(text("{clipboard }"), "new copy");
    }

    #[test]
    fn filled_in_text_is_never_read_again() {
        let world = world(&["{uuid} {argument}"], &[]);
        assert_eq!(fill("{clipboard}", &[], &world, Use::Snippet).text, "{uuid} {argument}");
        assert!(arguments("{clipboard}", &world).is_empty());
        let given = values(&[("", "{clipboard}")]);
        assert_eq!(fill("{argument}", &given, &world, Use::Snippet).text, "{clipboard}");
    }

    #[test]
    fn the_result_is_never_over_one_megabyte() {
        let world = world(&[&"é".repeat(400_000), &"\"".repeat(1000)], &[("s", &"{clipboard}".repeat(9))]);
        for template in ["x{clipboard}{clipboard}{cursor}", "x{snippet name=s}{snippet name=s}{cursor}"] {
            let filled = fill(template, &[], &world, Use::Snippet);
            assert_eq!(filled.text.len(), MAX_BYTES - 1);
            assert_eq!(filled.cursor, None);
        }
        let chain = format!("{{clipboard offset=1{}}}", "|json-stringify".repeat(MAX_MODIFIERS));
        assert_eq!(fill(&chain, &[], &world, Use::Snippet).text.len(), MAX_BYTES);
        let too_many = format!("{{clipboard{}}}", "|trim".repeat(MAX_MODIFIERS + 1));
        assert_eq!(fill(&too_many, &[], &world, Use::Snippet).text, too_many);
    }

    #[test]
    fn huge_texts_are_quick() {
        let world = world(&[&" ".repeat(MAX_BYTES)], &[("s", &"{clipboard offset=1}".repeat(50_000))]);
        let limit = if cfg!(debug_assertions) { 30_000 } else { 2_000 };
        for piece in [
            "{",
            "{date ",
            "{argument name=",
            "{argument name=\"",
            "{argument name=\" default=\"",
            "{date    ",
            "{clipboard|trim",
            "{clipboard | trim}",
            "{snippet name=s}",
            "{argument}",
        ] {
            let template = piece.repeat(MAX_BYTES / piece.len());
            let start = Instant::now();
            arguments(&template, &world);
            fill(&template, &[], &world, Use::Snippet);
            assert!(start.elapsed().as_millis() < limit, "{piece} took {:?}", start.elapsed());
        }
        let braces = "{".repeat(MAX_BYTES);
        assert_eq!(fill(&braces, &[], &world, Use::WebLink).text, braces);
    }
}
