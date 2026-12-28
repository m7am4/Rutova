//! Calendar files (iCalendar, RFC 5545):

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

const DAY: i64 = 86_400;
const FIRST_DAY: i64 = -25_567;
const END_DAY: i64 = 84_006;
const MOST_NOTES: usize = 2_000;
const MOST_LINE: usize = 300;
const MOST_REPEATED_DAYS: i64 = 400;
const MOST_WORK: usize = 10_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub title: String,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub place: String,
    pub notes: String,
    pub link: String,
    pub call: bool,
    pub calendar: usize,
}

pub type Offset<'a> = &'a dyn Fn(i64) -> i32;

// Dates

/// (year, month 1..=12, day) from days since 1970.
pub fn date_of(days: i64) -> (i32, u32, u32) {
    let days = days.clamp(-500_000_000, 500_000_000) + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let part = (5 * of_year + 2) / 153;
    let month = if part < 10 { part + 3 } else { part - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    (year as i32, month as u32, (of_year - (153 * part + 2) / 5 + 1) as u32)
}

/// Days since 1970 of a date.
pub fn days_of(year: i32, month: u32, day: u32) -> i64 {
    let month = i64::from(month.clamp(1, 12));
    let year = i64::from(year) - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + i64::from(day) - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

/// 0 = Sunday ..
fn weekday(day: i64) -> i64 {
    (day + 4).rem_euclid(7)
}

fn month_length(year: i32, month: u32) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Weeks of a month:
pub fn month_grid(year: i32, month: u32, first: u32) -> [[i64; 7]; 6] {
    let day = days_of(year, month, 1);
    let start = day - (weekday(day) - i64::from(first % 7)).rem_euclid(7);
    std::array::from_fn(|row| std::array::from_fn(|column| start + (row * 7 + column) as i64))
}

/// Groups sorted events by local day:
pub fn by_day(events: &[Event], from: i64, to: i64, offset: Offset) -> Vec<(i64, Vec<usize>)> {
    let from = from.clamp(FIRST_DAY * DAY, END_DAY * DAY);
    let to = to.clamp(FIRST_DAY * DAY, END_DAY * DAY);
    if from >= to {
        return Vec::new();
    }
    let day = |time: i64| (time + i64::from(offset(time)) * 60).div_euclid(DAY);
    let mut days: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for (at, event) in events.iter().enumerate() {
        if event.start >= to || (event.end <= from && event.start < from) {
            continue;
        }
        let begin = event.start.max(from);
        let last = event.end.min(to).saturating_sub(1).max(begin);
        for day in day(begin)..=day(last) {
            days.entry(day).or_default().push(at);
        }
    }
    days.into_iter().collect()
}

// Video calls

/// First video call address in the texts, only https.
pub fn call_link(texts: &[&str]) -> Option<String> {
    texts.iter().find_map(|text| {
        let mut rest = *text;
        while let Some(at) = rest.find("://") {
            let secure = at >= 5 && rest.as_bytes()[at - 5..at].eq_ignore_ascii_case(b"https");
            let after = &rest[at + 3..];
            let end = after.find(|c: char| c.is_whitespace() || c.is_control() || "<>\"\\`{}|^".contains(c)).unwrap_or(after.len());
            if secure && end <= MOST_NOTES {
                let address = after[..end].replace("&amp;", "&");
                let address = address.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '\'', '*']);
                if is_call(address) {
                    return Some(format!("https://{address}"));
                }
                if let Some(inner) = wrapped(address).filter(|inner| is_call(inner)) {
                    return Some(format!("https://{inner}"));
                }
            }
            rest = &after[end..];
        }
        None
    })
}

/// Host and the rest of an address without its https://
fn host_of(address: &str) -> (String, &str) {
    let end = address.find(['/', '?', '#']).unwrap_or(address.len());
    let host = &address[..end];
    let host = host.split_once(':').map_or(host, |parts| parts.0);
    (host.to_ascii_lowercase(), &address[end..])
}

fn is_call(address: &str) -> bool {
    let (host, path) = host_of(address);
    let fair = host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    if !fair || path.len() < 2 || address[..address.len() - path.len()].contains('@') {
        return false;
    }
    let under = |name: &str| host.strip_suffix(name).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'));
    let path = path.to_ascii_lowercase();
    if under("zoom.us") || under("zoom.com") || under("zoomgov.com") {
        return !path.starts_with("/u/") && !host.starts_with("support.") && !host.starts_with("explore.");
    }
    if under("teams.microsoft.com") || under("teams.live.com") || under("teams.microsoft.us") {
        return !path.starts_with("/meetingoptions");
    }
    under("meet.google.com")
        || (under("webex.com") && !host.starts_with("help."))
        || under("whereby.com")
        || under("meet.jit.si")
        || host.split('.').any(|part| part == "jitsi")
}

/// The address inside one that Outlook or Google wrapped, without its https://
fn wrapped(address: &str) -> Option<String> {
    let (host, path) = host_of(address);
    let key = match host.as_str() {
        "www.google.com" if path.starts_with("/url?") => "q=",
        host if host.ends_with(".safelinks.protection.outlook.com") => "url=",
        _ => return None,
    };
    let value = path.split_once('?')?.1.split('&').find_map(|part| part.strip_prefix(key))?;
    let mut bytes = Vec::with_capacity(value.len());
    let mut left = value.bytes();
    while let Some(byte) = left.next() {
        if byte == b'%' {
            let high = char::from(left.next()?).to_digit(16)?;
            let low = char::from(left.next()?).to_digit(16)?;
            bytes.push((high * 16 + low) as u8);
        } else {
            bytes.push(byte);
        }
    }
    let inner = String::from_utf8(bytes).ok()?;
    let fine = !inner.chars().any(|c| c.is_whitespace() || c.is_control() || "<>\"\\".contains(c));
    inner.strip_prefix("https://").filter(|_| fine).map(str::to_string)
}

// Lines and texts

/// Lines with the folded ones put together again.
struct Lines<'a>(&'a str);

impl<'a> Lines<'a> {
    fn cut(&mut self) -> &'a str {
        let (line, rest) = self.0.split_once('\n').unwrap_or((self.0, ""));
        self.0 = rest;
        line.strip_suffix('\r').unwrap_or(line)
    }
}

impl<'a> Iterator for Lines<'a> {
    type Item = Cow<'a, str>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.0.is_empty() {
            return None;
        }
        let mut line = Cow::Borrowed(self.cut());
        while self.0.starts_with([' ', '\t']) {
            let more = self.cut();
            line.to_mut().push_str(&more[1..]);
        }
        Some(line)
    }
}

/// `NAME;PARAM=x;PARAM="y":value`
struct Line<'a> {
    name: String,
    params: &'a str,
    value: &'a str,
}

/// Where a sign is outside of quotes.
fn outside_quotes(text: &str, sign: u8) -> Option<usize> {
    let mut quoted = false;
    text.bytes().position(|byte| {
        quoted ^= byte == b'"';
        byte == sign && !quoted
    })
}

impl<'a> Line<'a> {
    fn new(line: &'a str) -> Option<Self> {
        let colon = outside_quotes(line, b':').or_else(|| line.find(':'))?;
        let head = &line[..colon];
        let (name, params) = head.split_once(';').unwrap_or((head, ""));
        Some(Self { name: name.trim().to_ascii_uppercase(), params, value: &line[colon + 1..] })
    }

    fn param(&self, name: &str) -> Option<&'a str> {
        let mut rest = self.params;
        while !rest.is_empty() {
            let end = outside_quotes(rest, b';').unwrap_or(rest.len());
            if let Some((key, value)) = rest[..end].split_once('=') {
                if key.trim().eq_ignore_ascii_case(name) {
                    return Some(value.trim().trim_matches('"').trim());
                }
            }
            rest = rest.get(end + 1..).unwrap_or("");
        }
        None
    }
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        if letter != '\\' {
            out.push(letter);
            continue;
        }
        match letters.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(sign @ ('\\' | ',' | ';' | ':' | '"')) => out.push(sign),
            Some(other) => out.extend(['\\', other]),
            None => out.push('\\'),
        }
    }
    out
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|word| !word.is_empty())
}

fn one_line(text: &str) -> String {
    let mut out = String::new();
    for word in words(text) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
        if out.len() > MOST_LINE * 4 {
            break;
        }
    }
    out.chars().take(MOST_LINE).collect()
}

/// Letter and length of an entity such as `&amp;` at the start of a text.
fn entity(text: &str) -> Option<(char, usize)> {
    let end = text.bytes().take(12).position(|byte| byte == b';')?;
    let letter = match text.get(1..end)? {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        code => {
            let code = code.strip_prefix('#')?;
            let number = match code.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => code.parse(),
            };
            char::from_u32(number.ok()?)?
        }
    };
    Some((letter, end + 1))
}

/// Name of the HTML tag that a text starts with, in small letters.
fn tag_name(text: &str) -> Option<String> {
    let inside = text.strip_prefix('<')?;
    if inside.starts_with('!') {
        return Some("!".into());
    }
    let inside = inside.strip_prefix('/').unwrap_or(inside);
    let end = inside.bytes().take(20).position(|b| !(b.is_ascii_alphanumeric() || b == b'-' || b == b':'))?;
    let name = &inside[..end];
    let closed = matches!(inside.as_bytes()[end], b'>' | b'/' | b' ' | b'\t' | b'\n');
    let fine = closed && name.starts_with(|c: char| c.is_ascii_alphabetic()) && !name.ends_with(':');
    fine.then(|| name.to_ascii_lowercase())
}

/// Notes without HTML, tidy and not too long.
fn plain_notes(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    let (mut tag_ends, mut comment_ends, mut style_ends) = (true, true, true);
    while let Some(at) = rest.find(['<', '&']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if out.len() > MOST_NOTES * 20 {
            rest = "";
            break;
        }
        if rest.starts_with('&') {
            let (letter, length) = entity(rest).unwrap_or(('&', 1));
            out.push(letter);
            rest = &rest[length..];
            continue;
        }
        let mut end = None;
        if let Some(name) = tag_name(rest) {
            if rest.starts_with("<!--") && comment_ends {
                end = rest.find("-->").map(|at| at + 3);
                comment_ends = end.is_some();
            } else if matches!(name.as_str(), "style" | "script") && !rest.starts_with("</") && style_ends {
                end = ["</style>", "</script>", "</STYLE>", "</SCRIPT>"].iter().filter_map(|close| rest.find(close)).min();
                style_ends = end.is_some();
            }
            if end.is_none() && tag_ends {
                end = rest.find('>').map(|at| at + 1);
                tag_ends = end.is_some();
            }
            let breaks = matches!(name.as_str(), "br" | "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "ul" | "ol" | "hr" | "table");
            if end.is_some() && breaks && (name == "br" || !out.ends_with('\n')) {
                out.push('\n');
            }
        }
        if end.is_none() {
            out.push('<');
        }
        rest = &rest[end.unwrap_or(1)..];
    }
    out.push_str(rest);

    let mut tidy = String::new();
    let mut blank = false;
    for line in out.lines() {
        let before = tidy.len();
        for word in words(line) {
            tidy.push_str(match (before, blank) {
                _ if tidy.len() > before => " ",
                (0, _) => "",
                (_, true) => "\n\n",
                _ => "\n",
            });
            tidy.push_str(word);
        }
        blank = tidy.len() == before;
        if tidy.len() > MOST_NOTES * 4 {
            break;
        }
    }
    let cut: String = tidy.chars().take(MOST_NOTES).collect();
    cut.trim_end().to_string()
}

// Times

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Zone {
    Utc,
    #[default]
    Pc,
    Named(usize),
}

/// A date or a time as it is written:
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct When {
    wall: i64,
    zone: Zone,
    date: bool,
}

impl When {
    fn day(self) -> i64 {
        self.wall.div_euclid(DAY)
    }
}

fn number(digits: &[u8]) -> Option<i64> {
    let fine = !digits.is_empty() && digits.len() <= 9 && digits.iter().all(u8::is_ascii_digit);
    fine.then(|| digits.iter().fold(0, |sum, digit| sum * 10 + i64::from(digit - b'0')))
}

/// `20261228` or `20261228T093000`, with Z for UTC.
fn read_time(text: &str) -> Option<When> {
    let bytes = text.trim().as_bytes();
    let part = |from: usize, to: usize| bytes.get(from..to).and_then(number);
    let (year, month, day) = (part(0, 4)?, part(4, 6)?, part(6, 8)?);
    if year < 1 || !(1..=12).contains(&month) || day < 1 || day > month_length(year as i32, month as u32) {
        return None;
    }
    let midnight = days_of(year as i32, month as u32, day as u32) * DAY;
    if bytes.len() == 8 {
        return Some(When { wall: midnight, zone: Zone::Pc, date: true });
    }
    if !matches!(bytes[8], b'T' | b't') {
        return None;
    }
    let utc = matches!(bytes.last(), Some(b'Z' | b'z'));
    let (hour, minute) = (part(9, 11)?, part(11, 13)?);
    let second = match bytes.len() - usize::from(utc) {
        13 => 0,
        15 => part(13, 15)?,
        _ => return None,
    };
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let zone = if utc { Zone::Utc } else { Zone::Pc };
    Some(When { wall: midnight + hour * 3_600 + minute * 60 + second.min(59), zone, date: false })
}

/// `P1DT2H` as (days, seconds).
fn read_duration(text: &str) -> Option<(i64, i64)> {
    let text = text.trim().to_ascii_uppercase();
    let back = text.starts_with('-');
    let body = text.trim_start_matches(['+', '-']).strip_prefix('P')?;
    let (mut days, mut seconds, mut count) = (0_i64, 0_i64, 0_i64);
    for byte in body.bytes() {
        let (day, second) = match byte {
            b'0'..=b'9' => {
                count = (count * 10 + i64::from(byte - b'0')).min(1_000_000_000);
                continue;
            }
            b'T' => (0, 0),
            b'W' => (7, 0),
            b'D' => (1, 0),
            b'H' => (0, 3_600),
            b'M' => (0, 60),
            b'S' => (0, 1),
            _ => return None,
        };
        days = (days + count * day).min(END_DAY - FIRST_DAY);
        seconds = (seconds + count * second).min((END_DAY - FIRST_DAY) * DAY);
        count = 0;
    }
    Some(if back { (0, 0) } else { (days, seconds) })
}

/// `+0530` or `-080000` in seconds.
fn read_offset(text: &str) -> Option<i64> {
    let text = text.trim();
    let back = text.starts_with('-');
    let digits: Vec<u8> = text.trim_start_matches(['+', '-']).bytes().filter(|byte| *byte != b':').collect();
    if !matches!(digits.len(), 2 | 4 | 6) {
        return None;
    }
    let part = |from: usize| digits.get(from..from + 2).map_or(Some(0), number);
    let seconds = part(0)? * 3_600 + part(2)? * 60 + part(4)?;
    (seconds <= DAY).then_some(if back { -seconds } else { seconds })
}

// Repeating

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Every {
    Day,
    Week,
    Month,
    Year,
}

#[derive(Debug, Clone)]
struct Rule {
    every: Every,
    interval: i64,
    count: Option<i64>,
    until: Option<When>,
    days: Vec<(i64, i64)>,
    month_days: Vec<i64>,
    months: u16,
    places: Vec<i64>,
    week_start: i64,
    last_day: i64,
}

fn read_weekday(text: &str) -> Option<i64> {
    ["SU", "MO", "TU", "WE", "TH", "FR", "SA"].iter().position(|day| day.eq_ignore_ascii_case(text)).map(|at| at as i64)
}

/// A list of numbers from 1 to `most`, or counted from the end with a minus.
fn read_numbers(text: &str, most: i64) -> Option<Vec<i64>> {
    let mut list = Vec::new();
    for part in text.split(',').map(str::trim) {
        let digits = part.trim_start_matches(['+', '-']);
        let size = number(digits.as_bytes()).filter(|size| (1..=most).contains(size))?;
        list.push(if part.starts_with('-') { -size } else { size });
    }
    list.sort_unstable();
    list.dedup();
    Some(list)
}

impl Rule {
    /// None for a rule that is broken or of a kind that is not known here.
    fn parse(text: &str) -> Option<Self> {
        let mut every = None;
        let mut rule = Rule {
            every: Every::Day,
            interval: 1,
            count: None,
            until: None,
            days: Vec::new(),
            month_days: Vec::new(),
            months: 0,
            places: Vec::new(),
            week_start: 1,
            last_day: END_DAY - 1,
        };
        let size = |text: &str| {
            let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
            digits.then(|| text.parse::<i64>().unwrap_or(i64::MAX).clamp(1, 1_000_000))
        };
        for part in text.trim().split(';').filter(|part| !part.trim().is_empty()) {
            let (key, value) = part.split_once('=')?;
            let value = value.trim();
            match key.trim().to_ascii_uppercase().as_str() {
                "FREQ" => {
                    every = Some(match value.to_ascii_uppercase().as_str() {
                        "DAILY" => Every::Day,
                        "WEEKLY" => Every::Week,
                        "MONTHLY" => Every::Month,
                        "YEARLY" => Every::Year,
                        _ => return None,
                    });
                }
                "INTERVAL" => rule.interval = size(value)?,
                "COUNT" => rule.count = Some(size(value)?),
                "UNTIL" => rule.until = Some(read_time(value)?),
                "WKST" => rule.week_start = read_weekday(value)?,
                "BYDAY" => {
                    for day in value.split(',').map(str::trim) {
                        let at = day.len().checked_sub(2).filter(|at| day.is_char_boundary(*at))?;
                        let (which, day) = day.split_at(at);
                        let which = if which.is_empty() { 0 } else { *read_numbers(which, 53)?.first()? };
                        rule.days.push((which, read_weekday(day)?));
                    }
                    rule.days.sort_unstable();
                    rule.days.dedup();
                }
                "BYMONTHDAY" => rule.month_days = read_numbers(value, 31)?,
                "BYSETPOS" => rule.places = read_numbers(value, 366)?,
                "BYMONTH" => {
                    for month in read_numbers(value, 12)? {
                        rule.months |= 1 << month.unsigned_abs();
                    }
                }
                "BYHOUR" | "BYMINUTE" | "BYSECOND" if !value.contains(',') => {}
                key if key.starts_with("BY") => return None,
                _ => {}
            }
        }
        rule.every = every?;
        Some(rule)
    }

    fn month_fits(&self, month: u32) -> bool {
        self.months == 0 || self.months & (1 << month) != 0
    }

    /// The chosen weekdays of a month or a year.
    fn weekdays_in(&self, first: i64, length: i64, out: &mut Vec<i64>) {
        for (which, day) in &self.days {
            let head = first + (day - weekday(first)).rem_euclid(7);
            let last = first + length - 1;
            let tail = last - (weekday(last) - day).rem_euclid(7);
            match which {
                0 => out.extend((head..=last).step_by(7)),
                1.. => out.extend(Some(head + (which - 1) * 7).filter(|day| *day <= last)),
                _ => out.extend(Some(tail + (which + 1) * 7).filter(|day| *day >= first)),
            }
        }
    }

    fn days_in_month(&self, year: i32, month: u32, usual: i64, out: &mut Vec<i64>) {
        let first = days_of(year, month, 1);
        let length = month_length(year, month);
        if self.month_days.is_empty() {
            if !self.days.is_empty() {
                self.weekdays_in(first, length, out);
            } else if usual <= length {
                out.push(first + usual - 1);
            }
            return;
        }
        let mut allowed = Vec::new();
        self.weekdays_in(first, length, &mut allowed);
        for day in &self.month_days {
            let day = if *day > 0 { *day } else { length + day + 1 };
            let at = first + day - 1;
            if (1..=length).contains(&day) && (self.days.is_empty() || allowed.contains(&at)) {
                out.push(at);
            }
        }
    }

    /// Fills in the days of the period that is `step` steps after the one of the start.
    fn period(&self, start: i64, step: i64, out: &mut Vec<i64>) -> i64 {
        out.clear();
        let (year, month, day) = date_of(start);
        let steps = step * self.interval;
        let first = match self.every {
            Every::Day => {
                let at = start + steps;
                let (year, month, day) = date_of(at);
                let back = i64::from(day) - month_length(year, month) - 1;
                let fits = self.month_fits(month)
                    && (self.days.is_empty() || self.days.iter().any(|(_, day)| *day == weekday(at)))
                    && (self.month_days.is_empty() || self.month_days.iter().any(|n| *n == i64::from(day) || *n == back));
                out.extend(fits.then_some(at));
                at
            }
            Every::Week => {
                let first = start - (weekday(start) - self.week_start).rem_euclid(7) + steps * 7;
                let mut add = |day: i64| out.push(first + (day - self.week_start).rem_euclid(7));
                if self.days.is_empty() {
                    add(weekday(start));
                } else {
                    self.days.iter().for_each(|(_, day)| add(*day));
                }
                out.retain(|day| self.month_fits(date_of(*day).1));
                first
            }
            Every::Month => {
                let months = i64::from(year) * 12 + i64::from(month) - 1 + steps;
                let (year, month) = (months.div_euclid(12) as i32, months.rem_euclid(12) as u32 + 1);
                if self.month_fits(month) {
                    self.days_in_month(year, month, day.into(), out);
                }
                days_of(year, month, 1)
            }
            Every::Year => {
                let year = (i64::from(year) + steps) as i32;
                let first = days_of(year, 1, 1);
                if self.months != 0 || !self.month_days.is_empty() {
                    for month in (1..=12).filter(|month| self.month_fits(*month)) {
                        self.days_in_month(year, month, day.into(), out);
                    }
                } else if self.days.is_empty() {
                    self.days_in_month(year, month, day.into(), out);
                } else {
                    self.weekdays_in(first, days_of(year + 1, 1, 1) - first, out);
                }
                first
            }
        };
        out.sort_unstable();
        out.dedup();
        if !self.places.is_empty() {
            let length = out.len() as i64;
            let chosen = |at: i64| self.places.iter().any(|place| *place == at + 1 || *place == at - length);
            let mut at = -1;
            out.retain(|_| {
                at += 1;
                chosen(at)
            });
        }
        first
    }

    /// Shows the days after the start from `low` to `high`, in order, until `see` says false or the work is used up.
    fn walk(&self, start: i64, low: i64, high: i64, work: &mut usize, see: &mut dyn FnMut(i64) -> bool) {
        let (high, low) = (high.min(self.last_day), low.max(start + 1));
        let gone = match self.every {
            Every::Day => low - start,
            Every::Week => (low - start + (weekday(start) - self.week_start).rem_euclid(7)).div_euclid(7),
            Every::Month | Every::Year => {
                let ((year, month, _), (low_year, low_month, _)) = (date_of(start), date_of(low));
                let years = i64::from(low_year) - i64::from(year);
                if self.every == Every::Year { years } else { years * 12 + i64::from(low_month) - i64::from(month) }
            }
        };
        let mut step = gone.div_euclid(self.interval).max(0);
        let mut days = Vec::new();
        while self.period(start, step, &mut days) <= high {
            for day in days.iter().filter(|day| (low..=high).contains(*day)) {
                if !see(*day) {
                    return;
                }
            }
            *work = work.saturating_sub(days.len() + 1);
            if *work == 0 {
                return;
            }
            step += 1;
        }
    }

    /// Turns the count into a last day, so that nobody has to count again.
    fn settle(&mut self, start: i64, work: &mut usize) {
        let Some(count) = self.count else { return };
        let plain = self.days.is_empty() && self.month_days.is_empty() && self.months == 0 && self.places.is_empty();
        if plain && matches!(self.every, Every::Day | Every::Week) {
            let step = if self.every == Every::Day { 1 } else { 7 };
            self.last_day = self.last_day.min(start + (count - 1) * self.interval * step);
            return;
        }
        let mut left = count - 1;
        let mut last = start;
        if left > 0 {
            self.walk(start, start, END_DAY, work, &mut |day| {
                left -= 1;
                last = day;
                left > 0
            });
        }
        if left == 0 || *work == 0 {
            self.last_day = self.last_day.min(last);
        }
    }

    /// May something at this time still happen?
    fn before_end(&self, wall: i64, utc: i64, all_day: bool) -> bool {
        let Some(until) = self.until else { return true };
        if until.date || all_day {
            wall.div_euclid(DAY) <= until.day()
        } else if until.zone == Zone::Utc {
            utc <= until.wall
        } else {
            wall <= until.wall
        }
    }
}

// Time zones

/// When the clocks of a place change:
#[derive(Debug, Clone, Default)]
struct Changes {
    before: i64,
    list: Vec<(i64, i64)>,
}

impl Changes {
    fn at(&self, utc: i64) -> i64 {
        match self.list.partition_point(|change| change.0 <= utc) {
            0 => self.before,
            after => self.list[after - 1].1,
        }
    }
}

/// UTC of a time on the wall.
fn to_utc(wall: i64, offset: impl Fn(i64) -> i64) -> i64 {
    let before = offset(wall - DAY);
    let after = offset(wall + DAY);
    let first = wall - before;
    if before == after || offset(first) == before {
        return first;
    }
    let second = wall - after;
    if offset(second) == after {
        second
    } else {
        first
    }
}

struct Clock<'a> {
    zones: &'a [Option<Changes>],
    pc: Offset<'a>,
}

impl Clock<'_> {
    fn utc(&self, wall: i64, zone: Zone) -> i64 {
        let named = match zone {
            Zone::Utc => return wall,
            Zone::Pc => None,
            Zone::Named(at) => self.zones.get(at).and_then(Option::as_ref),
        };
        match named {
            Some(changes) => to_utc(wall, |utc| changes.at(utc)),
            None => to_utc(wall, |utc| i64::from((self.pc)(utc).clamp(-1_440, 1_440)) * 60),
        }
    }
}

/// A STANDARD or DAYLIGHT part of a time zone.
#[derive(Default)]
struct Season {
    start: Option<When>,
    from: Option<i64>,
    to: Option<i64>,
    rules: Vec<Rule>,
    dates: Vec<i64>,
}

fn changes_of(seasons: Vec<Season>, work: &mut usize) -> Option<Changes> {
    let mut list = Vec::new();
    let mut first: Option<(i64, i64)> = None;
    for season in seasons {
        let (Some(start), Some(to)) = (season.start, season.to) else { continue };
        let from = season.from.unwrap_or(to);
        let time = start.wall.rem_euclid(DAY);
        let begin = start.wall - from;
        if first.is_none_or(|first| begin < first.0) {
            first = Some((begin, from));
        }
        list.push((begin, to));
        list.extend(season.dates.iter().map(|wall| (wall - from, to)));
        for mut rule in season.rules {
            rule.settle(start.day(), work);
            rule.walk(start.day(), FIRST_DAY, END_DAY, work, &mut |day| {
                let wall = day * DAY + time;
                let goes_on = rule.before_end(wall, wall - from, false);
                if goes_on {
                    list.push((wall - from, to));
                }
                goes_on
            });
        }
    }
    list.sort_by_key(|change| change.0);
    first.map(|first| Changes { before: first.1, list })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Summer {
    No,
    Us,
    Eu,
    Australia,
    NewZealand,
    Egypt,
    Israel,
    Lebanon,
    Chile,
}

use Summer::{Australia, Chile, Egypt, Eu, Israel, Lebanon, NewZealand, No, Us};

#[rustfmt::skip]
const ZONES: &[(&str, i32, Summer)] = &[
    ("UTC|GMT|Z|Etc/UTC|Etc/GMT|Etc/UCT|Etc/Zulu|Coordinated Universal Time|Africa/Abidjan|Africa/Accra|Africa/Dakar|Atlantic/Reykjavik|Greenwich Standard Time", 0, No),
    ("Europe/London|Europe/Dublin|Europe/Lisbon|Atlantic/Canary|Atlantic/Madeira|Europe/Belfast|GB|WET|GMT Standard Time", 0, Eu),
    ("Europe/Paris|Europe/Berlin|Europe/Madrid|Europe/Rome|Europe/Amsterdam|Europe/Brussels|Europe/Vienna|Europe/Zurich|Europe/Stockholm|Europe/Oslo|Europe/Copenhagen|Europe/Prague|Europe/Warsaw|Europe/Budapest|Europe/Belgrade|Europe/Zagreb|Europe/Ljubljana|Europe/Bratislava|Europe/Sarajevo|Europe/Skopje|Europe/Tirane|Europe/Luxembourg|Europe/Monaco|Europe/Malta|Europe/Andorra|Europe/Vaduz|Europe/San_Marino|Europe/Vatican|Europe/Podgorica|Europe/Busingen|Europe/Gibraltar|Arctic/Longyearbyen|Africa/Ceuta|CET|MET|W. Europe Standard Time|Romance Standard Time|Central Europe Standard Time|Central European Standard Time", 60, Eu),
    ("Europe/Athens|Europe/Helsinki|Europe/Kiev|Europe/Kyiv|Europe/Bucharest|Europe/Sofia|Europe/Riga|Europe/Tallinn|Europe/Vilnius|Europe/Mariehamn|Asia/Nicosia|EET|GTB Standard Time|FLE Standard Time|E. Europe Standard Time", 120, Eu),
    ("Africa/Lagos|Africa/Algiers|Africa/Tunis|Africa/Casablanca|Africa/Kinshasa|Africa/Luanda|W. Central Africa Standard Time|Morocco Standard Time", 60, No),
    ("Africa/Johannesburg|Africa/Harare|Africa/Tripoli|Africa/Khartoum|Africa/Maputo|Africa/Lusaka|Africa/Kigali|Europe/Kaliningrad|South Africa Standard Time|Libya Standard Time|Sudan Standard Time|Kaliningrad Standard Time", 120, No),
    ("Africa/Cairo|Egypt|Egypt Standard Time", 120, Egypt),
    ("Asia/Jerusalem|Asia/Tel_Aviv|Israel|Israel Standard Time", 120, Israel),
    ("Asia/Beirut|Middle East Standard Time", 120, Lebanon),
    ("Asia/Riyadh|Asia/Kuwait|Asia/Qatar|Asia/Bahrain|Asia/Baghdad|Asia/Aden|Asia/Amman|Asia/Damascus|Europe/Istanbul|Asia/Istanbul|Turkey|Europe/Moscow|Europe/Minsk|Africa/Nairobi|Africa/Addis_Ababa|Africa/Mogadishu|Africa/Djibouti|Africa/Kampala|Arab Standard Time|Arabic Standard Time|Jordan Standard Time|Syria Standard Time|Turkey Standard Time|Russian Standard Time|Belarus Standard Time|E. Africa Standard Time", 180, No),
    ("Asia/Tehran|Iran|Iran Standard Time", 210, No),
    ("Asia/Dubai|Asia/Muscat|Asia/Baku|Asia/Tbilisi|Asia/Yerevan|Europe/Samara|Indian/Mauritius|Arabian Standard Time|Azerbaijan Standard Time|Georgian Standard Time|Caucasus Standard Time|Mauritius Standard Time|Russia Time Zone 3", 240, No),
    ("Asia/Kabul|Afghanistan Standard Time", 270, No),
    ("Asia/Karachi|Asia/Tashkent|Asia/Yekaterinburg|Asia/Almaty|Indian/Maldives|Pakistan Standard Time|West Asia Standard Time|Ekaterinburg Standard Time|Central Asia Standard Time", 300, No),
    ("Asia/Kolkata|Asia/Calcutta|Asia/Colombo|India Standard Time|Sri Lanka Standard Time", 330, No),
    ("Asia/Kathmandu|Asia/Katmandu|Nepal Standard Time", 345, No),
    ("Asia/Dhaka|Asia/Omsk|Asia/Bishkek|Bangladesh Standard Time|Omsk Standard Time", 360, No),
    ("Asia/Yangon|Asia/Rangoon|Myanmar Standard Time", 390, No),
    ("Asia/Bangkok|Asia/Jakarta|Asia/Ho_Chi_Minh|Asia/Saigon|Asia/Phnom_Penh|Asia/Novosibirsk|Asia/Krasnoyarsk|SE Asia Standard Time|N. Central Asia Standard Time|North Asia Standard Time", 420, No),
    ("Asia/Kuala_Lumpur|Asia/Singapore|Singapore|Asia/Shanghai|Asia/Chongqing|Asia/Hong_Kong|Hongkong|PRC|Asia/Macau|Asia/Taipei|Asia/Manila|Asia/Makassar|Asia/Brunei|Asia/Irkutsk|Asia/Ulaanbaatar|Australia/Perth|Singapore Standard Time|China Standard Time|Taipei Standard Time|North Asia East Standard Time|Ulaanbaatar Standard Time|W. Australia Standard Time", 480, No),
    ("Asia/Tokyo|Japan|Asia/Seoul|ROK|Asia/Pyongyang|Asia/Yakutsk|Tokyo Standard Time|Korea Standard Time|Yakutsk Standard Time", 540, No),
    ("Australia/Darwin|AUS Central Standard Time", 570, No),
    ("Australia/Adelaide|Cen. Australia Standard Time", 570, Australia),
    ("Australia/Brisbane|Pacific/Guam|Pacific/Port_Moresby|Asia/Vladivostok|E. Australia Standard Time|West Pacific Standard Time|Vladivostok Standard Time", 600, No),
    ("Australia/Sydney|Australia/Melbourne|Australia/Canberra|Australia/Hobart|Australia/ACT|Australia/NSW|Australia/Victoria|AUS Eastern Standard Time|Tasmania Standard Time", 600, Australia),
    ("Pacific/Auckland|Antarctica/McMurdo|NZ|New Zealand Standard Time", 720, NewZealand),
    ("Pacific/Fiji|Fiji Standard Time", 720, No),
    ("Pacific/Honolulu|US/Hawaii|HST|Hawaiian Standard Time", -600, No),
    ("America/Anchorage|America/Juneau|US/Alaska|Alaskan Standard Time", -540, Us),
    ("America/Los_Angeles|America/Vancouver|America/Tijuana|US/Pacific|Canada/Pacific|PST8PDT|Pacific Standard Time|Pacific Standard Time (Mexico)|Pacific Time (US & Canada)|Pacific Time", -480, Us),
    ("America/Denver|America/Edmonton|America/Boise|US/Mountain|Canada/Mountain|MST7MDT|Mountain Standard Time|Mountain Time (US & Canada)|Mountain Time", -420, Us),
    ("America/Phoenix|US/Arizona|MST|America/Hermosillo|America/Whitehorse|US Mountain Standard Time|Yukon Standard Time|Arizona", -420, No),
    ("America/Chicago|America/Winnipeg|America/Menominee|US/Central|Canada/Central|CST6CDT|Central Standard Time|Central Time (US & Canada)|Central Time", -360, Us),
    ("America/Mexico_City|America/Monterrey|America/Guatemala|America/Costa_Rica|America/El_Salvador|America/Tegucigalpa|America/Managua|America/Regina|America/Chihuahua|Central Standard Time (Mexico)|Central America Standard Time|Canada Central Standard Time", -360, No),
    ("America/New_York|America/Toronto|America/Detroit|America/Montreal|America/Indiana/Indianapolis|America/Indianapolis|America/Kentucky/Louisville|America/Nassau|US/Eastern|US/Michigan|Canada/Eastern|EST5EDT|Eastern Standard Time|US Eastern Standard Time|Eastern Time (US & Canada)|Eastern Time", -300, Us),
    ("America/Bogota|America/Lima|America/Panama|America/Jamaica|America/Cancun|America/Guayaquil|EST|SA Pacific Standard Time|Eastern Standard Time (Mexico)", -300, No),
    ("America/Halifax|America/Moncton|Atlantic/Bermuda|Canada/Atlantic|Atlantic Standard Time|Atlantic Time (Canada)", -240, Us),
    ("America/Port_of_Spain|America/Puerto_Rico|America/Santo_Domingo|America/Barbados|America/Martinique|America/Curacao|America/Caracas|America/La_Paz|America/Manaus|America/Guyana|SA Western Standard Time|Venezuela Standard Time|Central Brazilian Standard Time", -240, No),
    ("America/Santiago|Pacific SA Standard Time", -240, Chile),
    ("America/St_Johns|Canada/Newfoundland|Newfoundland Standard Time", -210, Us),
    ("America/Sao_Paulo|America/Bahia|America/Fortaleza|America/Recife|America/Argentina/Buenos_Aires|America/Buenos_Aires|America/Montevideo|America/Asuncion|E. South America Standard Time|Argentina Standard Time|Montevideo Standard Time|SA Eastern Standard Time|Bahia Standard Time|Paraguay Standard Time", -180, No),
    ("Atlantic/Azores|Azores Standard Time", -60, Eu),
    ("Atlantic/Cape_Verde|Cape Verde Standard Time", -60, No),
];

/// A weekday of a month:
fn nth_weekday(year: i32, month: u32, day: i64, which: i64) -> i64 {
    let first = days_of(year, month, 1);
    if which > 0 {
        return first + (day - weekday(first)).rem_euclid(7) + (which - 1) * 7;
    }
    let last = first + month_length(year, month) - 1;
    last - (weekday(last) - day).rem_euclid(7)
}

/// The rules of today, also for the past.
fn usual_changes(winter: i64, summer: Summer) -> Changes {
    let mut list = Vec::new();
    for year in 1970..2200 {
        let day = |month, day, which| nth_weekday(year, month, day, which) * DAY;
        let local = winter + 3_600;
        let (start, end) = match summer {
            No => break,
            Egypt if year < 2023 => continue,
            Us => (day(3, 0, 2) + 7_200 - winter, day(11, 0, 1) + 7_200 - local),
            Eu => (day(3, 0, -1) + 3_600, day(10, 0, -1) + 3_600),
            Australia => (day(10, 0, 1) + 7_200 - winter, day(4, 0, 1) + 10_800 - local),
            NewZealand => (day(9, 0, -1) + 7_200 - winter, day(4, 0, 1) + 10_800 - local),
            Egypt => (day(4, 5, -1) - winter, day(10, 4, -1) + DAY - local),
            Israel => (day(3, 0, -1) - 2 * DAY + 7_200 - winter, day(10, 0, -1) + 7_200 - local),
            Lebanon => (day(3, 0, -1) - winter, day(10, 0, -1) - local),
            Chile => {
                let sunday = |month| {
                    let second = days_of(year, month, 2);
                    (second + (-weekday(second)).rem_euclid(7)) * DAY
                };
                (sunday(9) + 4 * 3_600, sunday(4) + 3 * 3_600)
            }
        };
        list.extend([(start, local), (end, winter)]);
    }
    list.sort_unstable();
    Changes { before: winter, list }
}

/// A zone by its name alone.
fn known_zone(name: &str) -> Option<Changes> {
    let find = |fits: &dyn Fn(&str) -> bool| ZONES.iter().find(|zone| zone.0.split('|').any(fits));
    let name = name.trim();
    let mut tail = name.trim_start_matches('/');
    for _ in 0..8 {
        if let Some(zone) = find(&|known| known.eq_ignore_ascii_case(tail)) {
            return Some(usual_changes(i64::from(zone.1) * 60, zone.2));
        }
        tail = tail.split_once('/').map_or("", |parts| parts.1);
    }
    let small = name.to_ascii_lowercase();
    if let Some(hours) = small.strip_prefix("etc/gmt") {
        let hours = number(hours.trim_start_matches(['+', '-']).as_bytes()).filter(|hours| *hours <= 14)?;
        let before = if small.contains('+') { -hours } else { hours } * 3_600;
        return Some(Changes { before, list: Vec::new() });
    }
    let (offset, places) = match small.strip_prefix('(') {
        Some(rest) => rest.split_once(')')?,
        None => (small.as_str(), ""),
    };
    let offset = offset.strip_prefix("utc").or_else(|| offset.strip_prefix("gmt"))?;
    let before = if offset.is_empty() { 0 } else { read_offset(offset)? };
    let city = |place: &str| {
        let place = place.trim().replace(' ', "_");
        find(&|known| known.contains('/') && known.rsplit('/').next().is_some_and(|city| city.eq_ignore_ascii_case(&place)))
    };
    let summer = find(&|known| known.eq_ignore_ascii_case(places.trim()))
        .into_iter()
        .chain(places.split(',').take(12).filter_map(city))
        .find(|zone| i64::from(zone.1) * 60 == before)
        .map_or(No, |zone| zone.2);
    Some(usual_changes(before, summer))
}

// The file

#[derive(Debug, Clone, Copy)]
enum Length {
    Days(i64),
    Until(When),
    Span {
        days: i64,
        seconds: i64,
    },
}

#[derive(Debug, Clone, Default)]
struct Series {
    rules: Vec<Rule>,
    more: Vec<When>,
    skip: Vec<Mark>,
}

/// How one occurrence of an event is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Mark {
    Day(i64),
    Wall(i64),
    Utc(i64),
}

#[derive(Debug, Clone)]
struct Entry {
    title: String,
    place: String,
    notes: String,
    link: String,
    call: bool,
    start: When,
    length: Length,
    series: Option<Box<Series>>,
}

#[derive(Debug, Clone)]
pub struct Calendar {
    name: String,
    zones: Vec<Option<Changes>>,
    entries: Vec<Entry>,
}

/// An event as it is written in the file.
#[derive(Default)]
struct Raw {
    uid: String,
    title: String,
    place: String,
    notes: String,
    html: String,
    page: String,
    calls: Vec<String>,
    class: String,
    cancelled: bool,
    whole_day: bool,
    start: Option<When>,
    end: Option<When>,
    duration: Option<(i64, i64)>,
    rules: Vec<Rule>,
    more: Vec<When>,
    skip: Vec<When>,
    instead_of: Option<When>,
    age: (i64, i64),
}

/// The names of the zones that times use.
#[derive(Default)]
struct Names(HashMap<String, usize>);

impl Names {
    fn times(&mut self, line: &Line) -> Vec<When> {
        let mut zone = None;
        let mut list = Vec::new();
        for part in line.value.split(',') {
            let start = part.split_once('/').map_or(part, |parts| parts.0);
            let Some(mut when) = read_time(start) else { continue };
            if when.zone == Zone::Pc && !when.date {
                when.zone = *zone.get_or_insert_with(|| match line.param("TZID") {
                    Some(name) if !name.is_empty() => {
                        let next = self.0.len();
                        Zone::Named(*self.0.entry(name.to_string()).or_insert(next))
                    }
                    _ => Zone::Pc,
                });
            }
            list.push(when);
        }
        list
    }

    fn time(&mut self, line: &Line) -> Option<When> {
        self.times(line).first().copied()
    }
}

/// An address that can be opened as it is.
fn page(text: &str) -> Option<String> {
    let text = text.trim();
    let small = text.get(..8).unwrap_or("").to_ascii_lowercase();
    let web = small == "https://" || small.starts_with("http://");
    let fine = text.len() <= MOST_NOTES && !text.chars().any(|c| c.is_whitespace() || c.is_control() || "<>\"".contains(c));
    (web && fine).then(|| text.to_string())
}

impl Raw {
    fn read(&mut self, line: &Line, names: &mut Names) {
        match line.name.as_str() {
            "UID" => self.uid = line.value.trim().to_string(),
            "SUMMARY" => self.title = one_line(&unescape(line.value)),
            "LOCATION" => self.place = unescape(line.value),
            "DESCRIPTION" => self.notes = unescape(line.value),
            "X-ALT-DESC" => self.html = unescape(line.value),
            "URL" => self.page = line.value.trim().to_string(),
            "CONFERENCE" | "X-GOOGLE-CONFERENCE" | "X-MICROSOFT-SKYPETEAMSMEETINGURL" | "X-MICROSOFT-ONLINEMEETINGCONFLINK" => {
                self.calls.push(unescape(line.value));
            }
            "CLASS" => self.class = line.value.trim().to_ascii_uppercase(),
            "STATUS" => self.cancelled = line.value.trim().eq_ignore_ascii_case("CANCELLED"),
            "X-MICROSOFT-CDO-ALLDAYEVENT" => self.whole_day = line.value.trim().eq_ignore_ascii_case("TRUE"),
            "SEQUENCE" => self.age.0 = number(line.value.trim().as_bytes()).unwrap_or(0),
            "LAST-MODIFIED" => self.age.1 = read_time(line.value).map_or(0, |when| when.wall),
            "DTSTART" => self.start = names.time(line),
            "DTEND" => self.end = names.time(line),
            "DURATION" => self.duration = read_duration(line.value),
            "RECURRENCE-ID" => self.instead_of = names.time(line),
            "RRULE" if self.rules.len() < 8 => self.rules.extend(Rule::parse(line.value)),
            "RDATE" => self.more.extend(names.times(line)),
            "EXDATE" => self.skip.extend(names.times(line)),
            _ => {}
        }
    }

    /// Outlook also writes whole days as times from midnight to midnight.
    fn tidy(&mut self) {
        let midnight = |when: &When| when.wall.rem_euclid(DAY) == 0 && when.zone != Zone::Utc;
        if self.whole_day && self.start.as_ref().is_some_and(midnight) && self.end.as_ref().is_none_or(midnight) {
            for when in [&mut self.start, &mut self.end].into_iter().flatten() {
                *when = When { wall: when.wall, zone: Zone::Pc, date: true };
            }
        }
    }

    fn entry(self) -> Option<Entry> {
        let start = self.start.filter(|start| (FIRST_DAY..END_DAY).contains(&start.day()))?;
        let days = |days: i64| Length::Days(days.clamp(1, END_DAY - FIRST_DAY));
        let length = match (self.end, self.duration) {
            (Some(end), _) if start.date => days((end.wall + DAY - 1).div_euclid(DAY) - start.day()),
            (Some(end), _) if end.date => Length::Until(When { zone: start.zone, ..end }),
            (Some(end), _) => Length::Until(end),
            (None, Some((whole, seconds))) if start.date => days(whole + (seconds + DAY - 1) / DAY),
            (None, Some((days, seconds))) => Length::Span { days, seconds },
            (None, None) if start.date => Length::Days(1),
            (None, None) => Length::Span { days: 0, seconds: 0 },
        };
        let texts: Vec<&str> = self.calls.iter().chain([&self.page, &self.place, &self.notes, &self.html]).map(String::as_str).collect();
        let call = call_link(&texts);
        let title = match self.title {
            title if !title.is_empty() => title,
            _ if matches!(self.class.as_str(), "" | "PRIVATE" | "CONFIDENTIAL") => "Busy".to_string(),
            _ => "No title".to_string(),
        };
        let notes = if self.notes.trim().is_empty() { &self.html } else { &self.notes };
        let repeats = !(self.rules.is_empty() && self.more.is_empty());
        Some(Entry {
            title,
            place: one_line(&self.place),
            notes: plain_notes(notes),
            call: call.is_some(),
            link: call.or_else(|| page(&self.page)).or_else(|| page(&self.place)).unwrap_or_default(),
            start,
            length,
            series: repeats.then(|| Box::new(Series { rules: self.rules, more: self.more, skip: Vec::new() })),
        })
    }
}

/// The mark of an occurrence of an event that starts at `start`, whatever zone the file names it in.
fn mark_of(when: When, start: When, clock: &Clock) -> Mark {
    if when.date || start.date {
        return Mark::Day(when.day());
    }
    let zone = if when.zone == Zone::Pc { start.zone } else { when.zone };
    match zone {
        Zone::Pc => Mark::Wall(when.wall),
        Zone::Named(at) if !clock.zones.get(at).is_some_and(Option::is_some) => Mark::Wall(when.wall),
        zone => Mark::Utc(clock.utc(when.wall, zone)),
    }
}

/// All versions of one event:
fn settle(mut events: Vec<Raw>, clock: &Clock, work: &mut usize, out: &mut Vec<Entry>) {
    events.iter_mut().for_each(Raw::tidy);
    let (changed, mut whole): (Vec<Raw>, Vec<Raw>) = events.into_iter().partition(|event| event.instead_of.is_some());
    let newest = whole.iter().map(|event| event.age).max().unwrap_or_default();
    whole.retain(|event| event.age == newest);
    if whole.iter().any(|event| event.cancelled) {
        return;
    }
    whole.sort_by_key(|event| event.start.map(|start| start.wall));
    let mut kept: Vec<Raw> = Vec::new();
    for event in whole {
        match kept.last_mut() {
            Some(last) if last.start == event.start => *last = event,
            _ => kept.push(event),
        }
    }

    let series_start = kept.iter().find_map(|event| event.start);
    let mut changed: Vec<(Mark, Raw)> = changed
        .into_iter()
        .filter_map(|event| {
            let instead_of = event.instead_of?;
            Some((mark_of(instead_of, series_start.unwrap_or(instead_of), clock), event))
        })
        .collect();
    changed.sort_by_key(|(mark, event)| (*mark, event.age));

    for mut event in kept {
        let Some(start) = event.start else { continue };
        for rule in &mut event.rules {
            rule.settle(start.day(), work);
        }
        let mut skip: Vec<Mark> = event.skip.iter().map(|when| mark_of(*when, start, clock)).collect();
        skip.extend(changed.iter().map(|(mark, _)| *mark));
        skip.sort_unstable();
        skip.dedup();
        if let Some(mut entry) = event.entry() {
            if !skip.is_empty() {
                entry.series.get_or_insert_default().skip = skip;
            }
            out.push(entry);
        }
    }

    let mut changed = changed.into_iter().peekable();
    while let Some((mark, event)) = changed.next() {
        let newer = changed.peek().is_some_and(|(next, _)| *next == mark);
        if !newer && !event.cancelled {
            out.extend(Raw { rules: Vec::new(), more: Vec::new(), ..event }.entry());
        }
    }
}

/// The part of the file that is being read.
enum Part {
    None,
    Event(Box<Raw>, usize),
    Zone(String, Vec<Season>, bool),
}

impl Calendar {
    /// None when it is not a calendar.
    pub fn parse(text: &str) -> Option<Self> {
        let mut is_calendar = false;
        let mut name = String::new();
        let mut names = Names::default();
        let mut explained: HashMap<String, Changes> = HashMap::new();
        let mut groups: Vec<Vec<Raw>> = Vec::new();
        let mut group_of: HashMap<String, usize> = HashMap::new();
        let mut work = MOST_WORK;
        let mut part = Part::None;

        for line in Lines(text.trim_start_matches('\u{feff}')) {
            let Some(line) = Line::new(&line) else { continue };
            let kind = line.value.trim();
            let is = |other: &str| kind.eq_ignore_ascii_case(other);
            match (line.name.as_str(), &mut part) {
                ("BEGIN", _) if is("VCALENDAR") => {
                    is_calendar = true;
                    part = Part::None;
                }
                ("BEGIN", _) if is("VEVENT") => part = Part::Event(Box::default(), 0),
                ("BEGIN", _) if is("VTIMEZONE") => part = Part::Zone(String::new(), Vec::new(), false),
                ("END", _) if is("VEVENT") => {
                    if let Part::Event(event, _) = std::mem::replace(&mut part, Part::None) {
                        let group = match event.uid.as_str() {
                            "" => groups.len(),
                            uid => *group_of.entry(uid.to_string()).or_insert(groups.len()),
                        };
                        if group == groups.len() {
                            groups.push(Vec::new());
                        }
                        groups[group].push(*event);
                    }
                }
                ("END", _) if is("VTIMEZONE") => {
                    if let Part::Zone(id, seasons, _) = std::mem::replace(&mut part, Part::None) {
                        if let Some(changes) = changes_of(seasons, &mut work) {
                            explained.insert(id, changes);
                        }
                    }
                }
                ("BEGIN", Part::Event(_, inside)) => *inside += 1,
                ("END", Part::Event(_, inside)) => *inside = inside.saturating_sub(1),
                (_, Part::Event(event, 0)) => event.read(&line, &mut names),
                ("BEGIN", Part::Zone(_, seasons, open)) => {
                    *open = is("STANDARD") || is("DAYLIGHT");
                    if *open {
                        seasons.push(Season::default());
                    }
                }
                ("END", Part::Zone(_, _, open)) => *open = false,
                ("TZID", Part::Zone(id, _, false)) => *id = kind.trim_matches('"').trim().to_string(),
                (key, Part::Zone(_, seasons, true)) => {
                    let Some(season) = seasons.last_mut() else { continue };
                    match key {
                        "DTSTART" => season.start = read_time(kind),
                        "TZOFFSETFROM" => season.from = read_offset(kind),
                        "TZOFFSETTO" => season.to = read_offset(kind),
                        "RRULE" if season.rules.len() < 8 => season.rules.extend(Rule::parse(kind)),
                        "RDATE" => season.dates.extend(kind.split(',').filter_map(read_time).map(|when| when.wall)),
                        _ => {}
                    }
                }
                ("X-WR-CALNAME", Part::None) => name = one_line(&unescape(line.value)),
                ("NAME", Part::None) if name.is_empty() => name = one_line(&unescape(line.value)),
                _ => {}
            }
        }
        if !is_calendar {
            return None;
        }

        let mut zones = vec![None; names.0.len()];
        for (name, at) in &names.0 {
            zones[*at] = explained.get(name).cloned().or_else(|| known_zone(name));
        }
        let clock = Clock { zones: &zones, pc: &|_| 0 };
        let mut entries = Vec::new();
        for group in groups {
            settle(group, &clock, &mut work, &mut entries);
        }
        Some(Self { name, zones, entries })
    }

    /// The name that the calendar gives itself, or nothing.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Everything that touches the span from `from` to before `to`, sorted by start then title, at most `most`.
    pub fn events(&self, from: i64, to: i64, most: usize, offset: Offset) -> Vec<Event> {
        let from = from.clamp(FIRST_DAY * DAY, END_DAY * DAY);
        let to = to.clamp(FIRST_DAY * DAY, END_DAY * DAY);
        if from >= to || most == 0 {
            return Vec::new();
        }
        let clock = Clock { zones: &self.zones, pc: offset };
        let order = |a: &(i64, i64, usize), b: &(i64, i64, usize)| -> Ordering {
            let titles = || self.entries[a.2].title.cmp(&self.entries[b.2].title);
            a.0.cmp(&b.0).then_with(titles).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2))
        };
        let mut found = Vec::new();
        for (at, entry) in self.entries.iter().enumerate() {
            entry.find(from, to, most, &clock, &mut |start, end| found.push((start, end, at)));
            if found.len() / 4 > most.max(10_000) {
                found.sort_unstable_by(order);
                found.truncate(most);
            }
        }
        found.sort_unstable_by(order);
        found.truncate(most);
        let event = |(start, end, at): (i64, i64, usize)| {
            let entry = &self.entries[at];
            Event {
                title: entry.title.clone(),
                start,
                end,
                all_day: entry.start.date,
                place: entry.place.clone(),
                notes: entry.notes.clone(),
                link: entry.link.clone(),
                call: entry.call,
                calendar: 0,
            }
        };
        found.into_iter().map(event).collect()
    }
}

impl Entry {
    /// Start and end of each occurrence that touches the span.
    fn find(&self, from: i64, to: i64, most: usize, clock: &Clock, see: &mut dyn FnMut(i64, i64)) {
        let start = self.start;
        let mut long = match self.length {
            Length::Days(days) => days,
            Length::Until(end) => (end.wall - start.wall).max(0) / DAY + 2,
            Length::Span { days, seconds } => days + seconds / DAY + 1,
        };
        if self.series.is_some() {
            long = long.min(MOST_REPEATED_DAYS);
        }
        let (low, high) = (from.div_euclid(DAY) - long - 2, to.div_euclid(DAY) + 2);
        let more = self.series.as_ref().map_or(&[][..], |series| &series.more);
        if (start.day() > high && more.is_empty()) || (start.day() < low && self.series.is_none()) {
            return;
        }
        let exact = match self.length {
            Length::Until(end) => (clock.utc(end.wall, end.zone) - clock.utc(start.wall, start.zone)).max(0),
            _ => 0,
        };
        let end_of = |begin: i64, when: When| match self.length {
            Length::Days(days) => clock.utc((when.day() + days) * DAY, Zone::Pc),
            Length::Until(_) => begin + exact,
            Length::Span { days: 0, seconds } => begin + seconds,
            Length::Span { days, seconds } => clock.utc(when.wall + days * DAY, when.zone) + seconds,
        };
        let touches = |begin: i64, end: i64| begin < to && (end > from || begin >= from);

        let Some(series) = &self.series else {
            let begin = clock.utc(start.wall, start.zone);
            let end = end_of(begin, start);
            if touches(begin, end) {
                see(begin, end);
            }
            return;
        };

        let mut found: Vec<(i64, i64)> = Vec::new();
        let mut add = |when: When, begin: i64| {
            let marks = [Mark::Day(when.day()), Mark::Wall(when.wall), Mark::Utc(begin)];
            let end = end_of(begin, when).min(begin + MOST_REPEATED_DAYS * DAY);
            let good = touches(begin, end) && !marks.iter().any(|mark| series.skip.binary_search(mark).is_ok());
            if good {
                found.push((begin, end));
            }
            good
        };
        if (low..=high).contains(&start.day()) {
            add(start, clock.utc(start.wall, start.zone));
        }
        let time = start.wall.rem_euclid(DAY);
        for more in &series.more {
            let when = match (start.date, more.date) {
                (false, true) => When { wall: more.wall + time, ..start },
                (true, false) => When { wall: more.day() * DAY, ..start },
                _ => *more,
            };
            if (low..=high).contains(&when.day()) {
                add(when, clock.utc(when.wall, when.zone));
            }
        }
        for rule in &series.rules {
            let high = rule.until.map_or(high, |until| high.min(until.day() + 2));
            let mut left = most;
            let mut free = usize::MAX;
            rule.walk(start.day(), low, high, &mut free, &mut |day| {
                let when = When { wall: day * DAY + time, ..start };
                let begin = clock.utc(when.wall, when.zone);
                if !rule.before_end(when.wall, begin, start.date) {
                    return false;
                }
                left -= usize::from(add(when, begin));
                left > 0
            });
        }
        found.sort_unstable();
        found.dedup_by_key(|times| times.0);
        found.into_iter().for_each(|(start, end)| see(start, end));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UTC: Offset = &|_| 0;
    const NEW_YORK: &str = "BEGIN:VTIMEZONE\r\nTZID:America/New_York\r\nBEGIN:DAYLIGHT\r\nDTSTART:19670430T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=4;BYDAY=-1SU;UNTIL=19730429T070000Z\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\nEND:DAYLIGHT\r\nBEGIN:STANDARD\r\nDTSTART:19671029T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU;UNTIL=20061029T060000Z\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\nDTSTART:19870405T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=4;BYDAY=1SU;UNTIL=20060402T070000Z\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\nEND:DAYLIGHT\r\nBEGIN:DAYLIGHT\r\nDTSTART:20070311T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\nEND:DAYLIGHT\r\nBEGIN:STANDARD\r\nDTSTART:20071104T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n";

    /// A calendar of events written as lines with | between them.
    fn file(events: &[&str]) -> Calendar {
        let mut text = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{NEW_YORK}");
        for event in events {
            text += &format!("BEGIN:VEVENT\r\n{}\r\nEND:VEVENT\r\n", event.replace('|', "\r\n"));
        }
        Calendar::parse(&(text + "END:VCALENDAR\r\n")).unwrap()
    }

    fn time(text: &str) -> i64 {
        read_time(text).unwrap().wall
    }

    /// `2026-01-05 09:00` of a UTC moment.
    fn shown(utc: i64) -> String {
        let (year, month, day) = date_of(utc.div_euclid(DAY));
        let minutes = utc.rem_euclid(DAY) / 60;
        format!("{year}-{month:02}-{day:02} {:02}:{:02}", minutes / 60, minutes % 60)
    }

    fn all(calendar: &Calendar) -> Vec<Event> {
        calendar.events(i64::MIN, i64::MAX, 1_000, UTC)
    }

    fn starts(calendar: &Calendar) -> Vec<String> {
        all(calendar).iter().map(|event| shown(event.start)).collect()
    }

    /// Dates of an event at 9 in the morning in New York, as `1997:
    fn dates(start: &str, rule: &str, most: usize) -> String {
        let calendar = file(&[&format!("UID:1|DTSTART;TZID=America/New_York:{start}T090000|{rule}")]);
        let zone = calendar.zones[0].clone().unwrap();
        let mut out = String::new();
        let mut last = 0;
        for event in calendar.events(i64::MIN, i64::MAX, most, UTC) {
            let local = event.start + zone.at(event.start);
            assert_eq!(local.rem_euclid(DAY), 9 * 3_600, "always 9 on the wall");
            let (year, month, day) = date_of(local.div_euclid(DAY));
            if year != last {
                out += &format!("{}{year}:", if last == 0 { "" } else { " " });
                last = year;
            }
            out += &format!(" {month}/{day}");
        }
        out
    }

    #[test]
    fn dates_go_both_ways() {
        assert_eq!((days_of(1970, 1, 1), date_of(0)), (0, (1970, 1, 1)));
        assert_eq!((FIRST_DAY, END_DAY), (days_of(1900, 1, 1), days_of(2200, 1, 1)));
        let mut before = date_of(FIRST_DAY - 1);
        for day in FIRST_DAY..END_DAY {
            let date = date_of(day);
            assert_eq!(days_of(date.0, date.1, date.2), day);
            assert!(date > before);
            before = date;
        }
        assert_eq!(weekday(days_of(2026, 12, 28)), 1, "a Monday");
        date_of(i64::MAX);
        date_of(i64::MIN);
        days_of(i32::MAX, 0, u32::MAX);
        days_of(i32::MIN, 99, 0);
    }

    #[test]
    fn a_month_has_six_weeks_that_start_on_the_chosen_day() {
        let grid = month_grid(2026, 12, 1);
        assert_eq!((date_of(grid[0][0]), date_of(grid[5][6])), ((2026, 11, 30), (2027, 1, 10)));
        assert_eq!(date_of(month_grid(2026, 12, 0)[0][0]), (2026, 11, 29));
        assert_eq!(date_of(month_grid(2026, 2, 0)[0][0]), (2026, 2, 1), "a month that starts on the first day");
        assert_eq!(weekday(month_grid(2026, 8, 6)[3][0]), 6);
    }

    #[test]
    fn the_examples_of_the_rfc_come_out_right() {
        let check = |start: &str, rule: &str, most: usize, want: &str| assert_eq!(dates(start, rule, most), want, "{rule}");
        check("19970902", "RRULE:FREQ=DAILY;COUNT=10", 99, "1997: 9/2 9/3 9/4 9/5 9/6 9/7 9/8 9/9 9/10 9/11");
        check("19970902", "RRULE:FREQ=DAILY;INTERVAL=10;COUNT=5", 99, "1997: 9/2 9/12 9/22 10/2 10/12");
        check(
            "19970901",
            "RRULE:FREQ=WEEKLY;INTERVAL=2;UNTIL=19971224T000000Z;WKST=SU;BYDAY=MO,WE,FR",
            99,
            "1997: 9/1 9/3 9/5 9/15 9/17 9/19 9/29 10/1 10/3 10/13 10/15 10/17 10/27 10/29 10/31 11/10 11/12 11/14 11/24 11/26 11/28 12/8 12/10 12/12 12/22",
        );
        check("19970902", "RRULE:FREQ=WEEKLY;INTERVAL=2;COUNT=8;WKST=SU;BYDAY=TU,TH", 99, "1997: 9/2 9/4 9/16 9/18 9/30 10/2 10/14 10/16");
        check("19970905", "RRULE:FREQ=MONTHLY;COUNT=10;BYDAY=1FR", 99, "1997: 9/5 10/3 11/7 12/5 1998: 1/2 2/6 3/6 4/3 5/1 6/5");
        check("19970905", "RRULE:FREQ=MONTHLY;UNTIL=19971224T000000Z;BYDAY=1FR", 99, "1997: 9/5 10/3 11/7 12/5");
        check(
            "19970907",
            "RRULE:FREQ=MONTHLY;INTERVAL=2;COUNT=10;BYDAY=1SU,-1SU",
            99,
            "1997: 9/7 9/28 11/2 11/30 1998: 1/4 1/25 3/1 3/29 5/3 5/31",
        );
        check("19970922", "RRULE:FREQ=MONTHLY;COUNT=6;BYDAY=-2MO", 99, "1997: 9/22 10/20 11/17 12/22 1998: 1/19 2/16");
        check("19970928", "RRULE:FREQ=MONTHLY;BYMONTHDAY=-3", 6, "1997: 9/28 10/29 11/28 12/29 1998: 1/29 2/26");
        check("19970902", "RRULE:FREQ=MONTHLY;COUNT=10;BYMONTHDAY=2,15", 99, "1997: 9/2 9/15 10/2 10/15 11/2 11/15 12/2 12/15 1998: 1/2 1/15");
        check("19970930", "RRULE:FREQ=MONTHLY;COUNT=10;BYMONTHDAY=1,-1", 99, "1997: 9/30 10/1 10/31 11/1 11/30 12/1 12/31 1998: 1/1 1/31 2/1");
        check("19970610", "RRULE:FREQ=YEARLY;COUNT=6;BYMONTH=6,7", 99, "1997: 6/10 7/10 1998: 6/10 7/10 1999: 6/10 7/10");
        check("19970519", "RRULE:FREQ=YEARLY;BYDAY=20MO", 3, "1997: 5/19 1998: 5/18 1999: 5/17");
        check("19970313", "RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=TH", 7, "1997: 3/13 3/20 3/27 1998: 3/5 3/12 3/19 3/26");
        check(
            "19970902",
            "EXDATE;TZID=America/New_York:19970902T090000|RRULE:FREQ=MONTHLY;BYDAY=FR;BYMONTHDAY=13",
            5,
            "1998: 2/13 3/13 11/13 1999: 8/13 2000: 10/13",
        );
        check("19970913", "RRULE:FREQ=MONTHLY;BYDAY=SA;BYMONTHDAY=7,8,9,10,11,12,13", 5, "1997: 9/13 10/11 11/8 12/13 1998: 1/10");
        check(
            "19961105",
            "RRULE:FREQ=YEARLY;INTERVAL=4;BYMONTH=11;BYDAY=TU;BYMONTHDAY=2,3,4,5,6,7,8",
            3,
            "1996: 11/5 2000: 11/7 2004: 11/2",
        );
        check("19970904", "RRULE:FREQ=MONTHLY;COUNT=3;BYDAY=TU,WE,TH;BYSETPOS=3", 99, "1997: 9/4 10/7 11/6");
        check("19970929", "RRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-2", 7, "1997: 9/29 10/30 11/27 12/30 1998: 1/29 2/26 3/30");
        check("19970930", "RRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1", 7, "1997: 9/30 10/31 11/28 12/31 1998: 1/30 2/27 3/31");
        check("19970805", "RRULE:FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=MO", 99, "1997: 8/5 8/10 8/19 8/24");
        check("19970805", "RRULE:FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=SU", 99, "1997: 8/5 8/17 8/19 8/31");
        check("20070115", "RRULE:FREQ=MONTHLY;BYMONTHDAY=15,30;COUNT=5", 99, "2007: 1/15 1/30 2/15 3/15 3/30");
        let daily = file(&["UID:1|DTSTART;TZID=America/New_York:19970902T090000|RRULE:FREQ=DAILY;UNTIL=19971224T000000Z"]);
        assert_eq!((all(&daily).len(), starts(&daily).pop().unwrap()), (113, "1997-12-23 14:00".into()));
        for rule in ["FREQ=YEARLY;BYDAY=SU,MO,TU,WE,TH,FR,SA", "FREQ=DAILY"] {
            let january = format!("UID:1|DTSTART;TZID=America/New_York:19980101T090000|RRULE:{rule};UNTIL=20000131T140000Z;BYMONTH=1");
            assert_eq!(all(&file(&[&january])).len(), 93, "{rule}");
        }
    }

    #[test]
    fn days_that_a_month_does_not_have_are_left_out() {
        assert_eq!(dates("20260131", "RRULE:FREQ=MONTHLY;COUNT=4", 9), "2026: 1/31 3/31 5/31 7/31");
        assert_eq!(dates("20240229", "RRULE:FREQ=YEARLY", 3), "2024: 2/29 2028: 2/29 2032: 2/29");
        assert_eq!(dates("20260109", "RRULE:FREQ=MONTHLY;BYDAY=5FR", 4), "2026: 1/9 1/30 5/29 7/31", "the start always counts");
        assert_eq!(dates("20260105", "RRULE:FREQ=DAILY;INTERVAL=0;COUNT=2", 9), "2026: 1/5 1/6");
        assert_eq!(dates("20260105", "RRULE:FREQ=WEEKLY;UNTIL=20260119", 9), "2026: 1/5 1/12 1/19", "the last day is in it");
        assert_eq!(dates("20260105", "RRULE:FREQ=HOURLY", 9), "2026: 1/5");
        assert_eq!(dates("20260105", "RRULE:FREQ=YEARLY;BYWEEKNO=20", 9), "2026: 1/5");
        assert_eq!(dates("20260105", "RRULE:FREQ=WEEKLY;BYHOUR=9;BYMINUTE=0;COUNT=2", 9), "2026: 1/5 1/12");
    }

    #[test]
    fn a_window_far_from_the_start_shows_the_same_days() {
        let rules = [
            "FREQ=DAILY;INTERVAL=3",
            "FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR;COUNT=4000",
            "FREQ=WEEKLY;INTERVAL=3;BYDAY=SU,WE;WKST=WE",
            "FREQ=WEEKLY;COUNT=700",
            "FREQ=MONTHLY;INTERVAL=5;BYDAY=-1FR,2TU",
            "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=1,-1",
            "FREQ=YEARLY;INTERVAL=2;BYMONTH=1,12;BYMONTHDAY=1,-1",
            "FREQ=YEARLY;BYDAY=-1MO,10SA",
        ];
        for rule in rules {
            let calendar = file(&[&format!("UID:1|DTSTART;TZID=America/New_York:20110112T233000|DURATION:PT2H|RRULE:{rule}")]);
            let every = calendar.events(i64::MIN, i64::MAX, usize::MAX, UTC);
            assert!(every.len() > 20, "{rule}");
            for month in 0..80 {
                let from = time("20101201T000000") + month * 91 * DAY + 4_321;
                let to = from + 42 * DAY;
                let want: Vec<_> = every.iter().filter(|event| event.start < to && event.end > from).cloned().collect();
                assert_eq!(calendar.events(from, to, 1_000, UTC), want, "{rule} {}", shown(from));
            }
        }
    }

    #[test]
    fn a_meeting_keeps_its_time_on_the_wall_when_the_clocks_change() {
        let calendar = file(&["UID:1|DTSTART;TZID=\"America/New_York\":20260306T090000|DTEND;TZID=America/New_York:20260306T100000|RRULE:FREQ=DAILY;COUNT=4"]);
        assert_eq!(starts(&calendar), ["2026-03-06 14:00", "2026-03-07 14:00", "2026-03-08 13:00", "2026-03-09 13:00"]);
        assert!(all(&calendar).iter().all(|event| event.end - event.start == 3_600));
        let zone = known_zone("America/New_York").unwrap();
        let pc = |utc: i64| (zone.at(utc) / 60) as i32;
        let calendar = file(&["UID:1|DTSTART:20260306T090000|DTEND:20260306T100000|RRULE:FREQ=DAILY;COUNT=4"]);
        let times: Vec<_> = calendar.events(0, i64::MAX, 9, &pc).iter().map(|event| shown(event.start)).collect();
        assert_eq!(times, ["2026-03-06 14:00", "2026-03-07 14:00", "2026-03-08 13:00", "2026-03-09 13:00"]);
    }

    #[test]
    fn times_that_are_missing_or_come_twice_have_one_answer() {
        let one = |time: &str| starts(&file(&[&format!("DTSTART;TZID=America/New_York:{time}")])).remove(0);
        assert_eq!(one("20071104T013000"), "2007-11-04 05:30", "the first of the two");
        assert_eq!(one("20070311T023000"), "2007-03-11 07:30", "as if the clocks had not changed yet");
        assert_eq!(one("20070311T030000"), "2007-03-11 07:00");
        assert_eq!(one("20071104T020000"), "2007-11-04 07:00");
        assert_eq!(one("19980715T120000"), "1998-07-15 16:00");
        assert_eq!(one("20060401T120000"), "2006-04-01 17:00", "the older rule");
    }

    #[test]
    fn zones_of_exchange_start_in_1601() {
        let text = "BEGIN:VCALENDAR\nBEGIN:VTIMEZONE\nTZID:Our Office\nBEGIN:STANDARD\nDTSTART:16010101T030000\nTZOFFSETFROM:+0200\nTZOFFSETTO:+0100\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10\nEND:STANDARD\nBEGIN:DAYLIGHT\nDTSTART:16010101T020000\nTZOFFSETFROM:+0100\nTZOFFSETTO:+0200\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3\nEND:DAYLIGHT\nEND:VTIMEZONE\nBEGIN:VTIMEZONE\nTZID:Flat\nBEGIN:STANDARD\nDTSTART:16010101T000000\nTZOFFSETFROM:+0300\nTZOFFSETTO:+0300\nEND:STANDARD\nEND:VTIMEZONE\nBEGIN:VEVENT\nDTSTART;TZID=Our Office:20260115T100000\nEND:VEVENT\nBEGIN:VEVENT\nDTSTART;TZID=Our Office:20260715T100000\nEND:VEVENT\nBEGIN:VEVENT\nDTSTART;TZID=Flat:20260715T100000\nEND:VEVENT\nEND:VCALENDAR";
        assert_eq!(starts(&Calendar::parse(text).unwrap()), ["2026-01-15 09:00", "2026-07-15 07:00", "2026-07-15 08:00"].map(String::from).to_vec());
    }

    #[test]
    fn zones_without_an_explanation_are_known_by_name() {
        let hours = |name: &str| {
            let zone = known_zone(name).unwrap();
            (zone.at(time("20260115T120000")) / 60, zone.at(time("20260715T120000")) / 60)
        };
        assert_eq!(hours("Europe/Berlin"), (60, 120));
        assert_eq!(hours("W. Europe Standard Time"), (60, 120));
        assert_eq!(hours("/example.com/20240101_1/Europe/London"), (0, 60));
        assert_eq!(hours("eastern standard time"), (-300, -240));
        assert_eq!(hours("Asia/Kuala_Lumpur"), (480, 480));
        assert_eq!(hours("Africa/Cairo"), (120, 180));
        assert_eq!(hours("Asia/Jerusalem"), (120, 180));
        assert_eq!(hours("Asia/Beirut"), (120, 180));
        assert_eq!(hours("Australia/Sydney"), (660, 600));
        assert_eq!(hours("Pacific/Auckland"), (780, 720));
        assert_eq!(hours("America/Santiago"), (-180, -240));
        assert_eq!(hours("Etc/GMT+3"), (-180, -180));
        assert_eq!(hours("(UTC+03:00) Kuwait, Riyadh"), (180, 180));
        assert_eq!(hours("(UTC+01:00) Amsterdam, Berlin, Bern, Rome"), (60, 120));
        assert_eq!(hours("(UTC-05:00) Eastern Time (US & Canada)"), (-300, -240));
        assert_eq!(hours("GMT+0530"), (330, 330));
        assert!(known_zone("Our own zone").is_none() && known_zone("").is_none() && known_zone("(é").is_none());
        let berlin = known_zone("Europe/Berlin").unwrap();
        let change = time("20260329T010000");
        assert_eq!((berlin.at(change - 1), berlin.at(change)), (3_600, 7_200));
        let sydney = known_zone("Australia/Sydney").unwrap();
        let change = time("20260404T160000");
        assert_eq!((sydney.at(change - 1), sydney.at(change)), (39_600, 36_000));
        let calendar = file(&["DTSTART;TZID=Our own zone:20260105T090000"]);
        assert_eq!(calendar.events(0, i64::MAX, 9, &|_| 480)[0].start, time("20260105T010000"));
    }

    #[test]
    fn whole_days_are_days_of_the_pc() {
        let calendar = file(&[
            "SUMMARY:One|DTSTART;VALUE=DATE:20260105",
            "SUMMARY:Three|DTSTART;VALUE=DATE:20260110|DTEND;VALUE=DATE:20260113",
            "SUMMARY:Week|DTSTART;VALUE=DATE:20260120|DURATION:P1W",
            "SUMMARY:Same|DTSTART;VALUE=DATE:20260130|DTEND;VALUE=DATE:20260130",
            "SUMMARY:Outlook|DTSTART;TZID=Asia/Riyadh:20260203T000000|DTEND;TZID=Asia/Riyadh:20260204T000000|X-MICROSOFT-CDO-ALLDAYEVENT:TRUE",
        ]);
        let events = calendar.events(0, i64::MAX, 9, &|_| 480);
        let seen: Vec<_> = events.iter().map(|event| (event.title.as_str(), (event.end - event.start) / DAY, event.all_day)).collect();
        assert_eq!(seen, [("One", 1, true), ("Three", 3, true), ("Week", 7, true), ("Same", 1, true), ("Outlook", 1, true)]);
        assert!(events.iter().all(|event| (event.start + 8 * 3_600) % DAY == 0));
        let birthday = file(&["DTSTART;VALUE=DATE:19900704|RRULE:FREQ=YEARLY|EXDATE;VALUE=DATE:20270704"]);
        let events = birthday.events(time("20260101T000000"), time("20290101T000000"), 9, &|_| -300);
        assert_eq!(events.iter().map(|event| shown(event.start)).collect::<Vec<_>>(), ["2026-07-04 05:00", "2028-07-04 05:00"]);
        let until = file(&["DTSTART;VALUE=DATE:20260105|RRULE:FREQ=DAILY;UNTIL=20260107"]);
        assert_eq!(all(&until).len(), 3);
    }

    #[test]
    fn ends_and_lengths_are_understood() {
        let length = |lines: &str| {
            let event = all(&file(&[lines])).remove(0);
            event.end - event.start
        };
        assert_eq!(length("DTSTART:20260105T090000Z|DURATION:PT1H30M"), 5_400);
        assert_eq!(length("DTSTART:20260105T090000Z|DURATION:P1DT2H"), DAY + 7_200);
        assert_eq!(length("DTSTART:20260105T090000Z"), 0);
        assert_eq!(length("DTSTART:20260105T090000Z|DURATION:-PT1H"), 0);
        assert_eq!(length("DTSTART:20260105T090000Z|DTEND:20260105T080000Z"), 0);
        assert_eq!(length("DTSTART;TZID=America/New_York:20260307T090000|DURATION:P1D"), DAY - 3_600, "a day on the wall");
        assert_eq!(length("DTSTART;TZID=America/New_York:20260307T090000|DURATION:PT24H"), DAY);
        assert_eq!(length("DTSTART;TZID=Asia/Riyadh:20260105T090000|DTEND;TZID=Europe/London:20260105T130000"), 7 * 3_600, "a flight");
    }

    #[test]
    fn a_span_shows_what_touches_it() {
        let calendar = file(&[
            "SUMMARY:Before|DTSTART:20260105T080000Z|DTEND:20260105T090000Z",
            "SUMMARY:Into|DTSTART:20260105T083000Z|DTEND:20260105T093000Z",
            "SUMMARY:Moment|DTSTART:20260105T090000Z",
            "SUMMARY:After|DTSTART:20260105T100000Z|DTEND:20260105T110000Z",
            "SUMMARY:Long|DTSTART:20250105T100000Z|DTEND:20270105T110000Z",
        ]);
        let (from, to) = (time("20260105T090000"), time("20260105T100000"));
        let titles = |most| calendar.events(from, to, most, UTC).into_iter().map(|event| event.title).collect::<Vec<_>>();
        assert_eq!(titles(9), ["Long", "Into", "Moment"]);
        assert_eq!(titles(2), ["Long", "Into"]);
        assert!(titles(0).is_empty() && calendar.events(to, from, 9, UTC).is_empty());
        let same = file(&["SUMMARY:B|DTSTART:20260105T080000Z", "SUMMARY:A|DTSTART:20260105T080000Z"]);
        assert_eq!(all(&same)[0].title, "A");
    }

    #[test]
    fn one_day_of_a_series_can_be_left_out_moved_or_cancelled() {
        let series = "UID:a|SUMMARY:Standup|DTSTART;TZID=America/New_York:20260105T090000|RRULE:FREQ=DAILY;COUNT=6";
        let left_out = format!("{series}|EXDATE;TZID=America/New_York:20260106T090000,20260107T090000|EXDATE:20260108T140000Z|EXDATE;VALUE=DATE:20260109");
        assert_eq!(starts(&file(&[&left_out])), ["2026-01-05 14:00", "2026-01-10 14:00"]);

        let moved = "UID:a|SUMMARY:Late standup|RECURRENCE-ID;TZID=America/New_York:20260106T090000|DTSTART;TZID=America/New_York:20260106T150000";
        let older = "UID:a|SUMMARY:Old|SEQUENCE:1|RECURRENCE-ID:20260107T140000Z|DTSTART:20260107T180000Z";
        let newer = "UID:a|SUMMARY:New|SEQUENCE:2|RECURRENCE-ID:20260107T140000Z|DTSTART:20260107T190000Z";
        let cancelled = "UID:a|STATUS:CANCELLED|RECURRENCE-ID:20260108T140000Z|DTSTART:20260108T140000Z";
        for events in [[series, moved, older, newer, cancelled], [cancelled, newer, older, moved, series]] {
            let seen: Vec<_> = all(&file(&events)).iter().map(|event| format!("{} {}", shown(event.start), event.title)).collect();
            let want = ["05 14:00 Standup", "06 20:00 Late standup", "07 19:00 New", "09 14:00 Standup", "10 14:00 Standup"];
            assert_eq!(seen, want.map(|text| format!("2026-01-{text}")));
        }
        assert_eq!(all(&file(&[moved])).len(), 1, "its series is not in the file");
    }

    #[test]
    fn floating_and_whole_day_series_can_be_changed_too() {
        let calendar = file(&[
            "UID:a|SUMMARY:Gym|DTSTART:20260105T180000|RRULE:FREQ=DAILY;COUNT=4|EXDATE:20260106T180000",
            "UID:a|SUMMARY:Gym late|RECURRENCE-ID:20260107T180000|DTSTART:20260107T200000",
            "UID:b|SUMMARY:Trip|DTSTART;VALUE=DATE:20260201|RRULE:FREQ=DAILY;COUNT=3",
            "UID:b|SUMMARY:Rest|RECURRENCE-ID;VALUE=DATE:20260202|DTSTART;VALUE=DATE:20260205",
        ]);
        let events = calendar.events(0, i64::MAX, 99, &|_| 180);
        let seen: Vec<_> = events.iter().map(|event| format!("{} {}", shown(event.start + 10_800), event.title)).collect();
        assert_eq!(
            seen,
            ["2026-01-05 18:00 Gym", "2026-01-07 20:00 Gym late", "2026-01-08 18:00 Gym", "2026-02-01 00:00 Trip", "2026-02-03 00:00 Trip", "2026-02-05 00:00 Rest"]
        );
    }

    #[test]
    fn the_newest_version_of_an_event_counts() {
        let calendar = file(&[
            "UID:a|SEQUENCE:3|SUMMARY:New|DTSTART:20260105T100000Z",
            "UID:a|SEQUENCE:2|SUMMARY:Old|DTSTART:20260105T080000Z",
            "UID:b|SEQUENCE:0|SUMMARY:Gone|DTSTART:20260106T080000Z|RRULE:FREQ=DAILY",
            "UID:b|SEQUENCE:1|STATUS:CANCELLED|DTSTART:20260106T080000Z",
            "SUMMARY:No id|DTSTART:20260107T080000Z",
            "SUMMARY:No id either|DTSTART:20260107T080000Z",
            "UID:c|SUMMARY:Off|STATUS:CANCELLED|DTSTART:20260107T080000Z",
        ]);
        assert_eq!(all(&calendar).iter().map(|event| event.title.as_str()).collect::<Vec<_>>(), ["New", "No id", "No id either"]);
    }

    #[test]
    fn extra_dates_join_the_rule_once() {
        let calendar = file(&["UID:1|DTSTART:20260105T090000Z|DTEND:20260105T100000Z|RRULE:FREQ=WEEKLY;COUNT=2|RDATE:20260112T090000Z,20260114T120000Z|RDATE;VALUE=PERIOD:20260103T090000Z/PT1H"]);
        assert_eq!(starts(&calendar), ["2026-01-03 09:00", "2026-01-05 09:00", "2026-01-12 09:00", "2026-01-14 12:00"]);
    }

    #[test]
    fn texts_are_unfolded_and_clean() {
        let text = "\u{feff}BEGIN:VCALENDAR\r\nX-WR-CALNAME:Robin\\, work\r\nBEGIN:VEVENT\r\nSUMMARY;LANGUAGE=en:Plan\\; talk \r\n about\r\n\tthe caf\u{e9}\r\nLOCATION:Room 4\\nFloor 2\r\nATTENDEE;CN=\"Lee: Sam; X\":mailto:sam@example.com\r\nDTSTART:20260105T090000Z\r\nDESCRIPTION:<html><style>p{}</style><p>Hello&nbsp;<b>all</b></p><br>\\n\\n\\nBring 2 &lt; 3 pens\\nPath C:\\\\new a < b <https://example.com/x>\r\nBEGIN:VALARM\r\nDESCRIPTION:Reminder\r\nSUMMARY:Alarm\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        for text in [text.to_string(), text.replace("\r\n", "\n")] {
            let calendar = Calendar::parse(&text).unwrap();
            assert_eq!(calendar.name(), "Robin, work");
            let event = all(&calendar).remove(0);
            assert_eq!(event.title, "Plan; talk aboutthe caf\u{e9}");
            assert_eq!(event.place, "Room 4 Floor 2");
            assert_eq!(event.notes, "Hello all\n\nBring 2 < 3 pens\nPath C:\\new a < b <https://example.com/x>");
        }
        let long = file(&[&format!("DTSTART:20260105T090000Z|DESCRIPTION:{}", "\u{e9} ".repeat(5_000))]);
        assert!(all(&long)[0].notes.chars().count() <= 2_000);
    }

    #[test]
    fn events_without_a_title_say_so() {
        let calendar = file(&["DTSTART:20260105T090000Z|CLASS:PRIVATE", "DTSTART:20260106T090000Z|CLASS:PUBLIC|SUMMARY:", "DTSTART:20260107T090000Z"]);
        assert_eq!(all(&calendar).iter().map(|event| event.title.as_str()).collect::<Vec<_>>(), ["Busy", "No title", "Busy"]);
    }

    #[test]
    fn a_call_is_found_wherever_it_stands() {
        let call = |text: &str| call_link(&["nothing", text]).unwrap_or_default();
        assert_eq!(call("Join: https://us02web.zoom.us/j/123?pwd=a.b."), "https://us02web.zoom.us/j/123?pwd=a.b");
        assert_eq!(call("(HTTPS://meet.google.com/abc-defg-hij)"), "https://meet.google.com/abc-defg-hij");
        assert_eq!(call("<https://teams.microsoft.com/l/meetup-join/19%3a/0?context=%7b>"), "https://teams.microsoft.com/l/meetup-join/19%3a/0?context=%7b");
        assert_eq!(call("<a href=\"https://teams.live.com/meet/9?p=x&amp;q=1\">Join</a>"), "https://teams.live.com/meet/9?p=x&q=1");
        assert_eq!(call("https://example.webex.com/meet/sam"), "https://example.webex.com/meet/sam");
        assert_eq!(call("https://whereby.com/room https://zoom.us/j/1"), "https://whereby.com/room");
        assert_eq!(call("https://meet.jit.si/Room"), "https://meet.jit.si/Room");
        assert_eq!(call("https://jitsi.example.org/Room"), "https://jitsi.example.org/Room");
        assert_eq!(call("https://www.google.com/url?q=https://zoom.us/j/5&sa=D"), "https://zoom.us/j/5");
        assert_eq!(call("https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fzoom.us%2Fj%2F7&data=x"), "https://zoom.us/j/7");
        for no in [
            "http://zoom.us/j/1",
            "https://zoom.us",
            "https://zoom.us.example.com/j/1",
            "https://notzoom.us/j/1",
            "https://zoom.us@example.com/j/1",
            "https://example.com/?zoom.us/j/1",
            "https://support.zoom.us/hc",
            "https://teams.microsoft.com/meetingOptions/?x",
            "\u{e9}\u{e9}://zoom.us/j/1",
            "https://",
            "://",
        ] {
            assert_eq!(call(no), "", "{no}");
        }
    }

    #[test]
    fn the_link_is_the_call_or_the_page() {
        let link = |lines: &str| {
            let event = all(&file(&[&format!("DTSTART:20260105T090000Z|{lines}")])).remove(0);
            (event.link, event.call)
        };
        assert_eq!(link("URL:https://example.com/e/1|DESCRIPTION:https://zoom.us/j/1"), ("https://zoom.us/j/1".into(), true));
        assert_eq!(link("X-GOOGLE-CONFERENCE:https://meet.google.com/a-b|LOCATION:https://zoom.us/j/1"), ("https://meet.google.com/a-b".into(), true));
        assert_eq!(link("URL;VALUE=URI:https://example.com/e/1"), ("https://example.com/e/1".into(), false));
        assert_eq!(link("LOCATION:https://example.com/room"), ("https://example.com/room".into(), false));
        assert_eq!(link("URL:file:///C:/x.exe|LOCATION:Room 1"), (String::new(), false));
    }

    #[test]
    fn long_events_are_on_each_of_their_days() {
        let calendar = file(&[
            "SUMMARY:Night|DTSTART:20260105T200000Z|DTEND:20260106T020000Z",
            "SUMMARY:Trip|DTSTART;VALUE=DATE:20260104|DTEND;VALUE=DATE:20260107",
            "SUMMARY:Moment|DTSTART:20260106T210000Z",
        ]);
        let pc: Offset = &|_| 180;
        let (from, to) = (time("20260104T210000"), time("20260106T210000"));
        let events = calendar.events(from, to, 9, pc);
        assert_eq!(events.iter().map(|event| event.title.as_str()).collect::<Vec<_>>(), ["Trip", "Night"]);
        let monday = days_of(2026, 1, 5);
        assert_eq!(by_day(&events, from, to, pc), [(monday, vec![0, 1]), (monday + 1, vec![0, 1])]);
        let moment = calendar.events(to, to + DAY, 9, pc);
        assert_eq!(by_day(&moment, to, to + DAY, pc), [(monday + 2, vec![0])]);
        assert!(by_day(&events, to, from, pc).is_empty());
    }

    #[test]
    fn what_is_not_a_calendar_is_refused() {
        assert!(Calendar::parse("").is_none());
        assert!(Calendar::parse("<html><body>Sign in</body></html>").is_none());
        let empty = Calendar::parse("BEGIN:VCALENDAR\nEND:VCALENDAR").unwrap();
        assert!(all(&empty).is_empty() && empty.name().is_empty());
        let odd = file(&["SUMMARY:No start", "DTSTART:20261301T090000Z", "DTSTART:18000101T090000Z", "DTSTART:22500101T090000Z", "SUMMARY:Good|DTSTART:20260105T090000Z"]);
        assert_eq!(all(&odd).len(), 1);
    }

    const SAMPLE: &str = "UID:s|SEQUENCE:1|SUMMARY:Weekly \u{e9}\u{4f60}\\, plan|DTSTART;TZID=America/New_York:20260105T090000|DTEND;TZID=America/New_York:20260105T100000|RRULE:FREQ=MONTHLY;INTERVAL=2;COUNT=30;BYDAY=1MO,-1FR;BYMONTH=1,3,5;BYSETPOS=1,-1;WKST=SU|EXDATE:20260302T140000Z|RDATE;VALUE=DATE:20260401|DESCRIPTION:<p>Hi &amp; <b>bye</b> https://zoom.us/j/1</p>|LOCATION:Room\\n1|URL:https://example.com|DURATION:P1DT2H3M";

    #[test]
    fn mangled_files_never_break_it() {
        let base = format!("BEGIN:VCALENDAR\r\n{NEW_YORK}BEGIN:VEVENT\r\n{}\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID:20260302T140000Z\r\nDTSTART:20260303T140000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:19000101\r\nRRULE:FREQ=YEARLY;UNTIL=20991231T000000Z;BYMONTHDAY=-1\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n", SAMPLE.replace('|', "\r\n"));
        let bits = [
            "99999999999999999999", "-", "0", "\u{e9}", "\u{1f600}", "\"", ";", ":", ",", "=", "\r\n ", "\n", "\\", "<", "&#x110000;", "&", "%", "https://", "FREQ=DAILY", "FREQ=YEARLY", "INTERVAL=1000000", "COUNT=999999999", "BYDAY=-53SU", "BYMONTHDAY=31", "BYMONTH=2", "UNTIL=99991231", "21991231T235959Z", "00010101", "+9999", "-2400", "P999999999W", "BEGIN:VEVENT", "END:VEVENT", "END:STANDARD", "BEGIN:VTIMEZONE", "T", "Z",
        ];
        let mut seed = 0x2545_F491_4F6C_DD1D_u64;
        let mut next = |most: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % most.max(1) as u64) as usize
        };
        let letters: Vec<char> = base.chars().collect();
        for round in 0..4_000 {
            let mut text = letters.clone();
            for _ in 0..1 + next(8) {
                let at = next(text.len());
                let end = (at + next(12)).min(text.len());
                match next(4) {
                    0 => drop(text.drain(at..end)),
                    1 => drop(text.splice(at..at, bits[next(bits.len())].chars())),
                    2 => drop(text.splice(at..end, bits[next(bits.len())].chars())),
                    _ => {
                        let piece = text[at..end].to_vec();
                        let to = next(text.len());
                        drop(text.splice(to..to, piece));
                    }
                }
            }
            if round % 50 == 0 {
                text.truncate(next(text.len()));
            }
            let text: String = text.into_iter().collect();
            if let Some(calendar) = Calendar::parse(&text) {
                let pc: Offset = &|utc| if utc % 2 == 0 { i32::MAX } else { i32::MIN };
                let events = calendar.events(i64::MIN, i64::MAX, 50, pc);
                assert!(events.len() <= 50 && events.iter().all(|event| event.start <= event.end));
                by_day(&events, time("20260101T000000"), time("20260301T000000"), pc);
            }
        }
    }

    #[test]
    fn a_big_file_is_quick() {
        let mut text = format!("BEGIN:VCALENDAR\r\n{NEW_YORK}");
        let notes = "Some notes about this meeting. ".repeat(10);
        for i in 0..10_000_i64 {
            let (year, month, day) = date_of(days_of(2011, 1, 1) + i % 5_800);
            let rule = match i % 20 {
                0 => "RRULE:FREQ=DAILY\r\n",
                1 => "RRULE:FREQ=WEEKLY;COUNT=500;BYDAY=MO,WE\r\n",
                2 => "RRULE:FREQ=MONTHLY;BYDAY=1FR\r\n",
                3 => "RRULE:FREQ=YEARLY\r\n",
                _ => "",
            };
            text += &format!("BEGIN:VEVENT\r\nUID:{i}@example.com\r\nSUMMARY:Meeting {i}\r\nDTSTART;TZID=America/New_York:{year}{month:02}{day:02}T090000\r\nDTEND;TZID=America/New_York:{year}{month:02}{day:02}T100000\r\n{rule}DESCRIPTION:{notes}\r\nEND:VEVENT\r\n");
        }
        text += "END:VCALENDAR\r\n";
        let slow = cfg!(debug_assertions);
        let begin = std::time::Instant::now();
        let calendar = Calendar::parse(&text).unwrap();
        let parsing = begin.elapsed();
        let from = time("20261201T000000");
        let begin = std::time::Instant::now();
        let found = calendar.events(from, from + 42 * DAY, 500, UTC).len();
        let finding = begin.elapsed();
        println!("{} KB, read in {parsing:?}, searched in {finding:?}", text.len() / 1_024);
        assert_eq!(found, 500);
        assert!(parsing.as_millis() < if slow { 6_000 } else { 500 }, "{parsing:?}");
        assert!(finding.as_millis() < if slow { 1_500 } else { 60 }, "{finding:?}");
    }

    #[test]
    fn a_nasty_file_does_not_hang_it() {
        let begin = std::time::Instant::now();
        let mut text = "BEGIN:VCALENDAR\n".to_string();
        for i in 0..3_000 {
            text += &format!("BEGIN:VEVENT\nUID:{i}\nDTSTART:19000101T000000Z\nDTEND:21991231T000000Z\nRRULE:FREQ=DAILY;BYDAY=MO;BYMONTH=2;BYMONTHDAY=30;COUNT=1000000\nEND:VEVENT\n");
        }
        text += "BEGIN:VEVENT\nDTSTART:20260105T090000Z\nDESCRIPTION:";
        text += &"<!--<style <a ".repeat(100_000);
        text += &"&".repeat(100_000);
        text += "\nEND:VEVENT\nEND:VCALENDAR";
        let calendar = Calendar::parse(&text).unwrap();
        calendar.events(time("20260101T000000"), time("20260301T000000"), 100, UTC);
        let limit = if cfg!(debug_assertions) { 20 } else { 3 };
        assert!(begin.elapsed().as_secs() < limit, "{:?}", begin.elapsed());
    }
}
