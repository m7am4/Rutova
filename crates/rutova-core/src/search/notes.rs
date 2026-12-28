//! Notes:

use super::edit::LineEdit;
use std::ops::Range;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Note {
    pub id: String,
    pub text: String,
    pub changed: i64,
    pub pinned: bool,
}

pub const NO_TITLE: &str = "New Note";
const MOST_TITLE: usize = 80;

/// How a piece of a line looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    Plain,
    Bold,
    Italic,
    Both,
    Struck,
    Code,
    Link,
    Mark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Text,
    Heading(u8),
    Bullet,
    Number,
    Check(bool),
    Quote,
    Code,
    Fence,
}

/// One line of a note.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    pub indent: usize,
    pub start: usize,
    pub spans: Vec<(Range<usize>, Span)>,
    pub links: Vec<(Range<usize>, Range<usize>)>,
}

impl Line {
    pub fn list(&self) -> bool {
        matches!(self.kind, Kind::Bullet | Kind::Number | Kind::Check(_))
    }

    /// The address under this place.
    pub fn address(&self, at: usize) -> Option<Range<usize>> {
        self.links.iter().find(|link| link.0.contains(&at)).map(|link| link.1.clone())
    }
}

/// Reads the sign at the start of a line:
fn sign(text: &str) -> (Kind, usize, usize) {
    let indent = text.bytes().take_while(|b| matches!(b, b' ' | b'\t')).count();
    let rest = &text[indent..];
    let bytes = rest.as_bytes();
    if rest.starts_with("```") {
        return (Kind::Fence, indent, indent);
    }
    let hashes = bytes.iter().take_while(|b| **b == b'#').count();
    if (1..=6).contains(&hashes) && bytes.get(hashes) == Some(&b' ') {
        return (Kind::Heading(hashes as u8), indent, indent + hashes + 1);
    }
    if matches!(bytes.first(), Some(b'-' | b'*' | b'+')) && bytes.get(1) == Some(&b' ') {
        let done = match bytes.get(2..5) {
            Some(b"[ ]") => Some(false),
            Some(b"[x]" | b"[X]") => Some(true),
            _ => None,
        };
        return match (done, bytes.get(5)) {
            (Some(done), None) => (Kind::Check(done), indent, indent + 5),
            (Some(done), Some(b' ')) => (Kind::Check(done), indent, indent + 6),
            _ => (Kind::Bullet, indent, indent + 2),
        };
    }
    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if (1..=9).contains(&digits) && matches!(bytes.get(digits), Some(b'.' | b')')) && bytes.get(digits + 1) == Some(&b' ') {
        return (Kind::Number, indent, indent + digits + 2);
    }
    if bytes.first() == Some(&b'>') {
        return (Kind::Quote, indent, indent + 1 + usize::from(bytes.get(1) == Some(&b' ')));
    }
    (Kind::Text, 0, 0)
}

/// `code`:
pub fn line(text: &str, code: bool) -> Line {
    let (kind, indent, start) = sign(text);
    if code || kind == Kind::Fence {
        let fence = kind == Kind::Fence;
        let look = if fence { Span::Mark } else { Span::Code };
        let spans = if text.is_empty() { Vec::new() } else { vec![(0..text.len(), look)] };
        return Line { kind: if fence { Kind::Fence } else { Kind::Code }, spans, ..Line::default() };
    }
    let mut line = Line { kind, indent, start, ..Line::default() };
    Words { text, line: &mut line }.read(start..text.len(), false, false);
    line
}

struct Words<'a> {
    text: &'a str,
    line: &'a mut Line,
}

fn letter(byte: Option<&u8>) -> bool {
    byte.is_some_and(|b| b.is_ascii_alphanumeric() || *b >= 0x80)
}

fn space(byte: Option<&u8>) -> bool {
    byte.is_none_or(|b| b.is_ascii_whitespace())
}

impl Words<'_> {
    fn add(&mut self, range: Range<usize>, look: Span) {
        if !range.is_empty() {
            self.line.spans.push((range, look));
        }
    }

    /// Where `mark` closes, or nothing.
    fn closes(&self, mark: &str, from: usize, end: usize) -> Option<usize> {
        let bytes = self.text.as_bytes();
        let sign = mark.as_bytes()[0];
        let mut at = from;
        while at < end {
            if bytes[at] != sign {
                at += 1;
                continue;
            }
            let run = bytes[at..end].iter().take_while(|b| **b == sign).count();
            let fits = match mark.len() {
                1 if sign == b'`' => true,
                1 => run == 1 || run == 3,
                wanted => run >= wanted,
            };
            let inside = sign == b'`' || !space(bytes.get(at - 1));
            let word = sign != b'_' || !letter(bytes[..end].get(at + run));
            if at > from && fits && inside && word {
                return Some(if sign == b'`' { at } else { at + run - mark.len() });
            }
            at += run;
        }
        None
    }

    fn read(&mut self, range: Range<usize>, bold: bool, italic: bool) {
        let text = self.text;
        let bytes = text.as_bytes();
        let base = match (bold, italic) {
            (true, true) => Span::Both,
            (true, false) => Span::Bold,
            (false, true) => Span::Italic,
            _ => Span::Plain,
        };
        let end = range.end;
        let (mut at, mut plain) = (range.start, range.start);
        let mut never: Vec<&str> = Vec::new();
        while at < end {
            let here = bytes[at];
            if here == b'\\' && bytes.get(at + 1).is_some_and(u8::is_ascii_punctuation) {
                at += 2;
                continue;
            }
            if matches!(here, b'*' | b'_' | b'`' | b'~') {
                let run = bytes[at..end].iter().take_while(|b| **b == here).count();
                let mark = match (here, run) {
                    (b'`', _) => "`",
                    (b'~', 2) => "~~",
                    (b'*', 1) if !italic => "*",
                    (b'*', 2) if !bold => "**",
                    (b'*', 3) if !bold && !italic => "***",
                    (b'_', 1) if !italic => "_",
                    (b'_', 2) if !bold => "__",
                    _ => "",
                };
                let inside = at + mark.len();
                let opens = !mark.is_empty()
                    && !never.contains(&mark)
                    && (here == b'`' || !space(bytes[..end].get(inside)))
                    && (here != b'_' || at == 0 || !letter(bytes.get(at - 1)));
                if opens {
                    if let Some(close) = self.closes(mark, inside, end) {
                        self.add(plain..at, base);
                        self.add(at..inside, Span::Mark);
                        match mark {
                            "`" => self.add(inside..close, Span::Code),
                            "~~" => self.add(inside..close, Span::Struck),
                            "***" => self.read(inside..close, true, true),
                            "**" | "__" => self.read(inside..close, true, italic),
                            _ => self.read(inside..close, bold, true),
                        }
                        at = close + mark.len();
                        self.add(close..at, Span::Mark);
                        plain = at;
                        continue;
                    }
                    never.push(mark);
                }
                at += if here == b'`' { 1 } else { run };
                continue;
            }
            if here == b'[' {
                if let Some((shown, address)) = named_link(&text[..end], at) {
                    self.add(plain..at, base);
                    self.add(at..shown.start, Span::Mark);
                    self.add(shown.clone(), Span::Link);
                    at = address.end + 1;
                    self.add(shown.end..at, Span::Mark);
                    self.line.links.push((shown, address));
                    plain = at;
                    continue;
                }
            }
            if here == b'h' && (at == 0 || !letter(bytes.get(at - 1))) {
                let long = web(&text[at..end]);
                if long > 0 {
                    self.add(plain..at, base);
                    self.add(at..at + long, Span::Link);
                    self.line.links.push((at..at + long, at..at + long));
                    at += long;
                    plain = at;
                    continue;
                }
            }
            at += 1;
        }
        self.add(plain..end, base);
    }
}

/// `[shown](address)`:
fn named_link(text: &str, at: usize) -> Option<(Range<usize>, Range<usize>)> {
    let shown = at + 1;
    let close = shown + text[shown..].find(['[', ']'])?;
    if close == shown || !text[close..].starts_with("](") {
        return None;
    }
    let from = close + 2;
    if !text[from..].starts_with("http") {
        return None;
    }
    let end = from + text[from..].find(|c: char| c == ')' || c.is_whitespace())?;
    let whole = text[end..].starts_with(')') && web(&text[from..end]) > 0;
    whole.then_some((shown..close, from..end))
}

/// Length of the web address at the start of the text.
fn web(text: &str) -> usize {
    let Some(start) = ["https://", "http://"].iter().find(|start| text.starts_with(**start)) else {
        return 0;
    };
    let end = text.find(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '`')).unwrap_or(text.len());
    let mut address = &text[..end];
    while let Some(last) = address.chars().last() {
        let open = last == ')' && address.matches('(').count() >= address.matches(')').count();
        if open || !matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '\'' | '*' | '_') {
            break;
        }
        address = &address[..address.len() - last.len_utf8()];
    }
    if address.len() > start.len() { address.len() } else { 0 }
}

/// The first line with words in it, without marks.
pub fn title(text: &str) -> String {
    for one in text.lines().take(200) {
        let cut = one.char_indices().nth(MOST_TITLE * 4).map_or(one.len(), |cut| cut.0);
        let line = line(&one[..cut], false);
        let words: String =
            line.spans.iter().filter(|span| span.1 != Span::Mark).map(|span| &one[span.0.clone()]).collect();
        let words: String = words.split_whitespace().collect::<Vec<_>>().join(" ");
        if !words.is_empty() {
            return words.chars().take(MOST_TITLE).collect::<String>().trim_end().to_string();
        }
    }
    NO_TITLE.to_string()
}

/// Pinned notes first, then the best ones, then the newest.
pub fn search(notes: &[Note], words: &str) -> Vec<usize> {
    let words = words.trim();
    let small: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    let score = |note: &Note| {
        if small.is_empty() {
            return Some(0);
        }
        if let Some(score) = super::fuzzy(words, &title(&note.text)) {
            return Some(score + 1_000);
        }
        let text = note.text.to_lowercase();
        small.iter().all(|word| text.contains(word.as_str())).then_some(0)
    };
    let mut found: Vec<(usize, i32)> =
        notes.iter().enumerate().filter_map(|(at, note)| Some((at, score(note)?))).collect();
    found.sort_by_key(|(at, score)| (!notes[*at].pinned, -score, -notes[*at].changed));
    found.into_iter().map(|found| found.0).collect()
}

/// A name for the note's file that Windows takes, without its ending.
pub fn file_name(text: &str) -> String {
    let hidden = |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let name: String = title(text)
        .chars()
        .filter(|c| !c.is_control() && !hidden(*c))
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { ' ' } else { c })
        .collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = name.chars().take(60).collect();
    let name = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if name.is_empty() {
        return "Note".into();
    }
    let first = name.split('.').next().unwrap_or(name).trim_end().to_uppercase();
    let numbered = |start: &str| {
        first.strip_prefix(start).is_some_and(|rest| {
            rest.chars().count() == 1 && rest.chars().all(|c| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³'))
        })
    };
    let device = matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || numbered("COM")
        || numbered("LPT");
    if device { format!("Note {name}") } else { name.to_string() }
}

// ----- The text while it is edited -----

pub const MOST_BYTES: usize = 4 * 1024 * 1024;
const MOST_STEPS: usize = 2_000;
const MOST_UNDO: usize = 16 * 1024 * 1024;
const NEAR: usize = 64;

#[derive(Debug, Clone)]
struct Change {
    at: usize,
    out: String,
    into: String,
    caret: usize,
    anchor: usize,
}

/// What the last change was, so that the next one may belong to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Flow {
    #[default]
    None,
    Typing,
    Erasing,
}

/// A long text with a caret.
#[derive(Debug, Clone, Default)]
pub struct Pad {
    text: String,
    caret: usize,
    anchor: usize,
    past: Vec<Change>,
    future: Vec<Change>,
    kept: usize,
    flow: Flow,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Space,
    Break,
    Word,
    Sign,
}

fn sort(c: char) -> Sort {
    match c {
        '\n' => Sort::Break,
        c if c.is_whitespace() => Sort::Space,
        c if c.is_ascii() && !c.is_ascii_alphanumeric() && c != '_' && c != '\'' => Sort::Sign,
        _ => Sort::Word,
    }
}

/// A few letters as one line that knows whole letters.
fn near(text: &str) -> LineEdit {
    let plain = |c: char| match c {
        c if c.is_control() && c.len_utf8() == 1 => ' ',
        c if c.is_control() => '\u{a0}',
        c => c,
    };
    let mut line = LineEdit::long(NEAR + 1);
    line.set(&text.chars().map(plain).collect::<String>());
    line
}

impl Pad {
    pub fn new(text: &str) -> Self {
        Self { text: text.replace("\r\n", "\n").replace('\r', "\n"), ..Self::default() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    pub fn selection(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub fn selected(&self) -> &str {
        &self.text[self.selection()]
    }

    /// The line around a place, without its line break.
    pub fn line_at(&self, at: usize) -> Range<usize> {
        let start = self.text[..at].rfind('\n').map_or(0, |found| found + 1);
        let end = self.text[at..].find('\n').map_or(self.text.len(), |found| at + found);
        start..end
    }

    fn put(&mut self, range: Range<usize>, into: &str, flow: Flow) {
        if range.is_empty() && into.is_empty() {
            return;
        }
        let out = self.text[range.clone()].to_string();
        let (caret, anchor) = (self.caret, self.anchor);
        self.text.replace_range(range.clone(), into);
        self.caret = range.start + into.len();
        self.anchor = self.caret;
        for gone in self.future.drain(..) {
            self.kept -= gone.out.len() + gone.into.len();
        }
        self.kept += out.len() + into.len();
        let joined = match self.past.last_mut() {
            Some(last) if flow == Flow::Typing && self.flow == flow && last.at + last.into.len() == range.start && out.is_empty() => {
                last.into.push_str(into);
                true
            }
            Some(last) if flow == Flow::Erasing && self.flow == flow && last.at == range.end && last.out.len() < 40 => {
                last.out.insert_str(0, &out);
                last.at = range.start;
                true
            }
            _ => false,
        };
        if !joined {
            self.past.push(Change { at: range.start, out, into: into.to_string(), caret, anchor });
        }
        while self.past.len() > MOST_STEPS || (self.kept > MOST_UNDO && self.past.len() > 1) {
            let gone = self.past.remove(0);
            self.kept -= gone.out.len() + gone.into.len();
        }
        self.flow = flow;
    }

    /// Puts `text` in the place of the selection.
    pub fn insert(&mut self, text: &str) -> bool {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let clean: String = text.chars().filter(|c| matches!(c, '\n' | '\t') || !c.is_control()).collect();
        if self.text.len() - self.selected().len() + clean.len() > MOST_BYTES {
            return false;
        }
        if clean.is_empty() {
            return true;
        }
        let one = clean.chars().count() == 1 && self.selection().is_empty();
        self.put(self.selection(), &clean, if one { Flow::Typing } else { Flow::None });
        if clean.ends_with(char::is_whitespace) {
            self.flow = Flow::None;
        }
        true
    }

    pub fn undo(&mut self) {
        self.flow = Flow::None;
        let Some(change) = self.past.pop() else {
            return;
        };
        self.text.replace_range(change.at..change.at + change.into.len(), &change.out);
        self.caret = change.caret;
        self.anchor = change.anchor;
        self.future.push(change);
    }

    pub fn redo(&mut self) {
        self.flow = Flow::None;
        let Some(change) = self.future.pop() else {
            return;
        };
        self.text.replace_range(change.at..change.at + change.out.len(), &change.into);
        self.caret = change.at + change.into.len();
        self.anchor = self.caret;
        self.past.push(change);
    }

    fn before(&self, at: usize) -> usize {
        let start = self.text[..at].char_indices().rev().take(NEAR).last().map_or(at, |letter| letter.0);
        let mut line = near(&self.text[start..at]);
        line.left(false, false);
        start + line.caret()
    }

    fn after(&self, at: usize) -> usize {
        let end = self.text[at..].char_indices().nth(NEAR).map_or(self.text.len(), |letter| at + letter.0);
        let mut line = near(&self.text[at..end]);
        line.home(false);
        line.right(false, false);
        at + line.caret()
    }

    fn word_before(&self, at: usize) -> usize {
        let mut letters = self.text[..at].char_indices().rev().peekable();
        if letters.peek().is_some_and(|letter| letter.1 == '\n') {
            return at - 1;
        }
        let mut place = at;
        while let Some((start, _)) = letters.next_if(|letter| sort(letter.1) == Sort::Space) {
            place = start;
        }
        let Some(kind) = letters.peek().map(|letter| sort(letter.1)).filter(|kind| *kind != Sort::Break) else {
            return place;
        };
        while let Some((start, _)) = letters.next_if(|letter| sort(letter.1) == kind) {
            place = start;
        }
        place
    }

    fn word_after(&self, at: usize) -> usize {
        let mut letters = self.text[at..].char_indices().map(|(i, c)| (at + i, c)).peekable();
        let Some(kind) = letters.peek().map(|letter| sort(letter.1)) else {
            return at;
        };
        if kind == Sort::Break {
            return at + 1;
        }
        while letters.next_if(|letter| sort(letter.1) == kind).is_some() {}
        while letters.next_if(|letter| sort(letter.1) == Sort::Space).is_some() {}
        letters.peek().map_or(self.text.len(), |letter| letter.0)
    }

    /// The word a double click picks.
    pub fn word_at(&self, at: usize) -> Range<usize> {
        let line = self.line_at(at);
        let from = if at == line.end && at > line.start { self.before(at) } else { at };
        let Some(kind) = self.text[from..line.end].chars().next().map(sort) else {
            return at..at;
        };
        let same = |c: char| sort(c) == kind;
        let start = self.text[line.start..from].char_indices().rev().take_while(|letter| same(letter.1)).last();
        let long = self.text[from..line.end].find(|c| !same(c)).unwrap_or(line.end - from);
        start.map_or(from, |letter| line.start + letter.0)..from + long
    }

    pub fn pick(&mut self, range: Range<usize>) {
        self.anchor = range.start;
        self.caret = range.end;
        self.flow = Flow::None;
    }

    pub fn select_all(&mut self) {
        self.pick(0..self.text.len());
    }

    pub fn go(&mut self, to: usize, select: bool) {
        let mut to = to.min(self.text.len());
        while !self.text.is_char_boundary(to) {
            to -= 1;
        }
        self.caret = to;
        if !select {
            self.anchor = to;
        }
        self.flow = Flow::None;
    }

    /// A check box counts as one letter:
    fn past_box(&self, to: usize, forward: bool) -> usize {
        let line = self.line_at(to);
        let (kind, indent, start) = sign(&self.text[line.clone()]);
        let inside = line.start + indent + 1..line.start + start;
        if !matches!(kind, Kind::Check(_)) || !inside.contains(&to) {
            to
        } else if forward {
            inside.end
        } else {
            line.start + indent
        }
    }

    pub fn left(&mut self, word: bool, select: bool) {
        let range = self.selection();
        let to = if !select && !range.is_empty() && !word {
            range.start
        } else if word {
            self.word_before(self.caret)
        } else {
            self.before(self.caret)
        };
        self.go(self.past_box(to, false), select);
    }

    pub fn right(&mut self, word: bool, select: bool) {
        let range = self.selection();
        let to = if !select && !range.is_empty() && !word {
            range.end
        } else if word {
            self.word_after(self.caret)
        } else {
            self.after(self.caret)
        };
        self.go(self.past_box(to, true), select);
    }

    pub fn backspace(&mut self, word: bool) {
        let mut range = self.selection();
        let mut flow = Flow::None;
        if range.is_empty() {
            let line = self.line_at(self.caret);
            let (kind, indent, start) = sign(&self.text[line.clone()]);
            range.start = if start > indent && kind != Kind::Quote && self.caret == line.start + start {
                line.start + indent
            } else if word {
                self.word_before(self.caret)
            } else {
                flow = Flow::Erasing;
                self.before(self.caret)
            };
        }
        self.put(range, "", flow);
    }

    pub fn delete(&mut self, word: bool) {
        let mut range = self.selection();
        if range.is_empty() {
            range.end = if word { self.word_after(self.caret) } else { self.after(self.caret) };
        }
        self.put(range, "", Flow::None);
    }

    /// A new line.
    pub fn enter(&mut self, code: bool) {
        let line = self.line_at(self.caret);
        let text = &self.text[line.clone()];
        let (kind, indent, start) = sign(text);
        let list = matches!(kind, Kind::Bullet | Kind::Number | Kind::Check(_));
        if code || !list || !self.selection().is_empty() || self.caret < line.start + start {
            let spaces = text.bytes().take_while(|b| matches!(b, b' ' | b'\t')).count().min(self.caret - line.start);
            let spaces = if code { text[..spaces].to_string() } else { String::new() };
            self.insert(&format!("\n{spaces}"));
            return;
        }
        if text[start..].trim().is_empty() {
            self.put(line, "", Flow::None);
            return;
        }
        let before = &text[indent..start];
        let next = match kind {
            Kind::Check(_) => format!("{} [ ] ", &before[..1]),
            Kind::Number => {
                let digits = before.bytes().take_while(u8::is_ascii_digit).count();
                let number = before[..digits].parse::<u32>().unwrap_or(0) + 1;
                format!("{number}{}", &before[digits..])
            }
            _ => before.to_string(),
        };
        let next = format!("\n{}{next}", &text[..indent]);
        self.insert(&next);
    }

    /// Changes every line the selection touches in one step, and keeps the selection on them.
    fn lines(&mut self, change: impl Fn(&str) -> String) {
        let picked = self.selection();
        let last = if !picked.is_empty() && self.text[..picked.end].ends_with('\n') { picked.end - 1 } else { picked.end };
        let whole = self.line_at(picked.start).start..self.line_at(last).end;
        let old = &self.text[whole.clone()];
        let new = old.split('\n').map(change).collect::<Vec<_>>().join("\n");
        if new == old {
            return;
        }
        let tail = (self.text[..whole.end].len() - self.caret.min(whole.end), picked.is_empty());
        self.put(whole.clone(), &new, Flow::None);
        let end = whole.start + new.len();
        if tail.1 {
            let line = self.line_at(end);
            let (_, _, start) = sign(&self.text[line.clone()]);
            self.go(end.saturating_sub(tail.0).max(line.start + start).min(end), false);
        } else {
            self.anchor = whole.start;
            self.caret = end;
        }
    }

    /// Tab:
    pub fn tab(&mut self, back: bool) {
        let line = self.line_at(self.caret);
        let list = line_is_list(&self.text[line]);
        if back {
            self.lines(|line| match line.strip_prefix('\t') {
                Some(rest) => rest.to_string(),
                None => line[line.bytes().take(4).take_while(|b| *b == b' ').count()..].to_string(),
            });
        } else if list || self.selected().contains('\n') {
            self.lines(|line| if line.is_empty() { String::new() } else { format!("\t{line}") });
        } else {
            self.insert("\t");
        }
    }

    /// Ticks the check box in the line at `at`, or takes the tick away.
    pub fn toggle_check(&mut self, at: usize) -> bool {
        let line = self.line_at(at.min(self.text.len()));
        let (Kind::Check(done), indent, _) = sign(&self.text[line.clone()]) else {
            return false;
        };
        let (caret, anchor) = (self.caret, self.anchor);
        let place = line.start + indent + 3;
        self.put(place..place + 1, if done { " " } else { "x" }, Flow::None);
        (self.caret, self.anchor) = (caret, anchor);
        true
    }

    /// Makes the touched lines headings, points and so on, or plain again.
    pub fn mark_lines(&mut self, wanted: Kind) {
        let picked = self.selection();
        let whole = self.line_at(picked.start).start..self.line_at(picked.end).end;
        let same = |kind: Kind| kind == wanted || matches!((kind, wanted), (Kind::Check(_), Kind::Check(_)));
        let many = self.text[whole.clone()].contains('\n');
        let blank = |line: &str| many && line.trim().is_empty();
        let all = self.text[whole].split('\n').filter(|line| !blank(line)).all(|line| same(sign(line).0));
        let number = std::cell::Cell::new(0);
        self.lines(|line| {
            if blank(line) {
                return line.to_string();
            }
            let (_, indent, start) = sign(line);
            let indent = if start == 0 { line.len() - line.trim_start_matches([' ', '\t']).len() } else { indent };
            let words = &line[start.max(indent)..];
            if all {
                return format!("{}{words}", &line[..indent]);
            }
            number.set(number.get() + 1);
            let new = match wanted {
                Kind::Heading(level) => format!("{} ", "#".repeat(level as usize)),
                Kind::Bullet => "- ".into(),
                Kind::Number => format!("{}. ", number.get()),
                Kind::Check(_) => "- [ ] ".into(),
                Kind::Quote => "> ".into(),
                _ => String::new(),
            };
            format!("{}{new}{words}", &line[..indent])
        });
    }

    /// Puts marks such as `**` around the selection or the word at the caret, or takes them away.
    pub fn wrap(&mut self, mark: &str) {
        let mut range = self.selection();
        if range.is_empty() {
            let word = self.word_at(self.caret);
            if self.text[word.clone()].chars().next().is_some_and(|c| sort(c) == Sort::Word) {
                range = word;
            }
        }
        let picked = &self.text[range.clone()];
        let (front, back) = (picked.len() - picked.trim_start().len(), picked.len() - picked.trim_end().len());
        if front < picked.len() {
            range = range.start + front..range.end - back;
        }
        let long = mark.len();
        let picked = self.text[range.clone()].to_string();
        let sign = mark.as_bytes()[0];
        let outside = |bytes: &mut dyn Iterator<Item = u8>| bytes.take_while(|b| *b == sign).count();
        let left = outside(&mut self.text[..range.start].bytes().rev());
        let right = outside(&mut self.text[range.end..].bytes());
        let around = left.min(right);
        let has = if long == 1 { around % 2 == 1 } else { around >= long };
        if has {
            self.put(range.start - long..range.end + long, &picked, Flow::None);
            self.pick(range.start - long..range.end - long);
        } else if picked.contains('\n') {
            let each = |line: &str| {
                let words = line.trim();
                if words.is_empty() { line.to_string() } else { line.replacen(words, &format!("{mark}{words}{mark}"), 1) }
            };
            let new = picked.split('\n').map(each).collect::<Vec<_>>().join("\n");
            self.put(range.clone(), &new, Flow::None);
            self.pick(range.start..range.start + new.len());
        } else {
            self.put(range.clone(), &format!("{mark}{picked}{mark}"), Flow::None);
            self.pick(range.start + long..range.end + long);
        }
    }
}

fn line_is_list(text: &str) -> bool {
    matches!(sign(text).0, Kind::Bullet | Kind::Number | Kind::Check(_))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pieces of a line with their looks, short.
    fn looks(text: &str) -> String {
        let line = line(text, false);
        let mut at = line.start;
        let mut out = String::new();
        for (range, look) in &line.spans {
            assert_eq!(range.start, at, "{text}");
            at = range.end;
            let sign = match look {
                Span::Plain => 'p',
                Span::Bold => 'b',
                Span::Italic => 'i',
                Span::Both => 'x',
                Span::Struck => 's',
                Span::Code => 'c',
                Span::Link => 'l',
                Span::Mark => 'm',
            };
            out += &format!("{sign}({})", &text[range.clone()]);
        }
        assert_eq!(at, text.len(), "{text}");
        out
    }

    #[test]
    fn markdown_is_read() {
        assert_eq!(looks("a **b** c"), "p(a )m(**)b(b)m(**)p( c)");
        assert_eq!(looks("*a* _b_"), "m(*)i(a)m(*)p( )m(_)i(b)m(_)");
        assert_eq!(looks("**a *b* c**"), "m(**)b(a )m(*)x(b)m(*)b( c)m(**)");
        assert_eq!(looks("**a *b***"), "m(**)b(a )m(*)x(b)m(*)m(**)");
        assert_eq!(looks("***a***"), "m(***)x(a)m(***)");
        assert_eq!(looks("`x*y*` ~~no~~"), "m(`)c(x*y*)m(`)p( )m(~~)s(no)m(~~)");
        for plain in ["2 * 3 * 4", "snake_case_name", "a ** b", "**", "*", "``", "\\*a\\*", "[a](b)", "http://", "[x]"] {
            assert_eq!(looks(plain), format!("p({plain})"));
        }
        assert_eq!(looks("see https://a.b/c_d_(e), ok"), "p(see )l(https://a.b/c_d_(e))p(, ok)");
        assert_eq!(looks("[Site](https://a.b)!"), "m([)l(Site)m(](https://a.b))p(!)");
        let text = "[Site](https://a.b)";
        assert_eq!(&text[line(text, false).address(2).unwrap()], "https://a.b");
        assert_eq!(line(text, false).address(12), None);
        assert_eq!(looks("ä *ö* 😀"), "p(ä )m(*)i(ö)m(*)p( 😀)");
    }

    #[test]
    fn lines_have_their_kind() {
        let kind = |text: &str| {
            let line = line(text, false);
            (line.kind, line.indent, line.start)
        };
        assert_eq!(kind("## Hi"), (Kind::Heading(2), 0, 3));
        assert_eq!(kind("#Hi").0, Kind::Text);
        assert_eq!(kind("- a"), (Kind::Bullet, 0, 2));
        assert_eq!(kind("-a").0, Kind::Text);
        assert_eq!(kind("\t- [ ] a"), (Kind::Check(false), 1, 7));
        assert_eq!(kind("* [x] a"), (Kind::Check(true), 0, 6));
        assert_eq!(kind("- [ ]"), (Kind::Check(false), 0, 5));
        assert_eq!(kind("- [ ]a").0, Kind::Bullet);
        assert_eq!(kind("12. a"), (Kind::Number, 0, 4));
        assert_eq!(kind("> a"), (Kind::Quote, 0, 2));
        assert_eq!(kind("```rust").0, Kind::Fence);
        assert_eq!(line("- a *b*", true).kind, Kind::Code);
        assert_eq!(line("- a *b*", true).spans, vec![(0..7, Span::Code)]);
    }

    #[test]
    fn a_long_line_is_read_quickly() {
        for piece in ["*a ", "**", "[", "_a", "`a``", "[a](http://b ", "h", "~~a", "*a **b "] {
            let text = piece.repeat(100_000 / piece.len());
            let start = std::time::Instant::now();
            line(&text, false);
            assert!(start.elapsed().as_millis() < 1_000, "{piece} {:?}", start.elapsed());
        }
    }

    #[test]
    fn the_first_line_is_the_name() {
        for (text, name) in [
            ("", "New Note"),
            ("\n  \n", "New Note"),
            ("# Shopping\n- milk", "Shopping"),
            ("- [ ] **Call** the [bank](https://b.c)", "Call the bank"),
            ("\n\nLate", "Late"),
        ] {
            assert_eq!(title(text), name);
        }
        assert_eq!(title(&"ä".repeat(500)).chars().count(), 80);
    }

    #[test]
    fn file_names_are_safe() {
        for (text, name) in [
            ("a/b\\c: d?", "a b c d"),
            ("..\\..\\x", "x"),
            ("con", "Note con"),
            ("Aux.txt", "Note Aux.txt"),
            ("COM1", "Note COM1"),
            ("lpt²", "Note lpt²"),
            ("Common", "Common"),
            ("...", "Note"),
            ("", "New Note"),
            ("end. ", "end"),
            ("a\u{202e}b", "ab"),
            ("Einkauf 😀", "Einkauf 😀"),
        ] {
            assert_eq!(file_name(text), name);
        }
        let long = file_name(&"word ".repeat(40));
        assert!(long.chars().count() <= 60 && !long.ends_with(' '));
    }

    #[test]
    fn notes_are_found() {
        let note = |text: &str, changed, pinned| Note { id: String::new(), text: text.into(), changed, pinned };
        let notes = [
            note("Ideas\nbuy milk", 1, false),
            note("Milk\nfresh", 2, false),
            note("Plan\nmilk and bread", 3, false),
            note("Old\nmilk", 0, true),
            note("Trip", 9, false),
        ];
        assert_eq!(search(&notes, "MILK"), [3, 1, 2, 0]);
        assert_eq!(search(&notes, "bread milk"), [2]);
        assert_eq!(search(&notes, " "), [3, 4, 2, 1, 0]);
        assert!(search(&notes, "zebra").is_empty());
    }

    /// `|` is the caret.
    fn pad(text: &str) -> Pad {
        let at = text.find('|').unwrap();
        let mut pad = Pad::new(&text.replacen('|', "", 1));
        pad.go(at, false);
        pad
    }

    fn seen(pad: &Pad) -> String {
        let mut text = pad.text().to_string();
        text.insert(pad.caret(), '|');
        text
    }

    #[test]
    fn enter_goes_on_with_a_list() {
        for (before, after) in [
            ("- a|", "- a\n- |"),
            ("- a\n- |", "- a\n|"),
            ("\t* a|b", "\t* a\n\t* |b"),
            ("9. a|", "9. a\n10. |"),
            ("- [x] a|", "- [x] a\n- [ ] |"),
            ("- [ ] |", "|"),
            ("|- a", "\n|- a"),
            ("a|", "a\n|"),
        ] {
            let mut one = pad(before);
            one.enter(false);
            assert_eq!(seen(&one), after);
            one.undo();
            assert_eq!(seen(&one), before);
        }
        let mut code = pad("\t- a|");
        code.enter(true);
        assert_eq!(seen(&code), "\t- a\n\t|");
    }

    #[test]
    fn tab_moves_lists() {
        let mut one = pad("- a|");
        one.tab(false);
        assert_eq!(seen(&one), "\t- a|");
        one.tab(true);
        one.tab(true);
        assert_eq!(seen(&one), "- a|");
        let mut plain = pad("a|b");
        plain.tab(false);
        assert_eq!(seen(&plain), "a\t|b");
        let mut many = pad("a\n\n    b|");
        many.select_all();
        many.tab(false);
        assert_eq!(many.text(), "\ta\n\n\t    b");
        many.tab(true);
        many.tab(true);
        assert_eq!(many.text(), "a\n\nb");
        assert_eq!(many.selected(), "a\n\nb");
        (0..3).for_each(|_| many.undo());
        assert_eq!(many.text(), "a\n\n    b");
        let mut start = pad("|- a");
        start.tab(false);
        assert_eq!(seen(&start), "\t- |a");
    }

    #[test]
    fn check_boxes_can_be_ticked() {
        let mut one = pad("x|\n- [ ] a");
        assert!(one.toggle_check(4) && !one.toggle_check(0));
        assert_eq!(seen(&one), "x|\n- [x] a");
        one.toggle_check(9);
        assert_eq!(seen(&one), "x|\n- [ ] a");
        one.undo();
        one.undo();
        assert_eq!(seen(&one), "x|\n- [ ] a");
        let mut one = pad("- [ ] |a");
        one.left(false, false);
        assert_eq!(one.caret(), 0);
        one.right(false, false);
        assert_eq!(one.caret(), 6);
        one.backspace(false);
        assert_eq!(seen(&one), "|a");
    }

    #[test]
    fn marks_go_on_and_off() {
        for mark in ["**", "*", "`", "~~"] {
            let mut one = pad("a wo|rd b");
            one.wrap(mark);
            assert_eq!(one.text(), format!("a {mark}word{mark} b"));
            assert_eq!(one.selected(), "word");
            one.wrap(mark);
            assert_eq!(one.text(), "a word b");
        }
        let mut both = pad("wo|rd");
        both.wrap("**");
        both.wrap("*");
        assert_eq!(both.text(), "***word***");
        both.wrap("**");
        assert_eq!(both.text(), "*word*");
        let mut empty = pad("a |");
        empty.wrap("**");
        assert_eq!(seen(&empty), "a **|**");
        let mut lines = pad("a\n\nb |");
        lines.select_all();
        lines.wrap("**");
        assert_eq!(lines.text(), "**a**\n\n**b** ");
        let mut one = pad("a\n\nb|");
        one.select_all();
        one.mark_lines(Kind::Number);
        assert_eq!(one.text(), "1. a\n\n2. b");
        one.mark_lines(Kind::Check(false));
        assert_eq!(one.text(), "- [ ] a\n\n- [ ] b");
        one.mark_lines(Kind::Check(false));
        assert_eq!(one.text(), "a\n\nb");
        let mut head = pad("|");
        head.mark_lines(Kind::Heading(1));
        assert_eq!(seen(&head), "# |");
        let mut head = pad("ab|c");
        head.mark_lines(Kind::Heading(1));
        assert_eq!(seen(&head), "# ab|c");
    }

    #[test]
    fn letters_and_words_are_whole() {
        for letter in ["a", "é", "e\u{301}", "👍🏽", "👨‍👩‍👧", "🇲🇾", "بَ", "\n", "\t", "\u{1}"] {
            let mut one = Pad::new(&format!("x{letter}y"));
            one.go(1, false);
            one.right(false, false);
            assert_eq!(one.caret(), 1 + letter.len(), "{letter:?}");
            one.left(false, false);
            assert_eq!(one.caret(), 1);
            one.delete(false);
            assert_eq!(one.text(), "xy");
            one.undo();
            one.redo();
            assert_eq!(one.text(), "xy");
        }
        let mut one = pad("say (hello world)|\nnext");
        for wanted in [16, 11, 5, 4, 0, 0] {
            one.left(true, false);
            assert_eq!(one.caret(), wanted);
        }
        for wanted in [4, 5, 11, 16, 17, 18, 22] {
            one.right(true, false);
            assert_eq!(one.caret(), wanted);
        }
        assert_eq!(&one.text()[one.word_at(7)], "hello");
        assert_eq!(&one.text()[one.word_at(22)], "next");
        assert_eq!(Pad::new("a\n\nb").word_at(2), 2..2);
    }

    #[test]
    fn undo_and_redo_go_word_by_word() {
        let mut one = Pad::default();
        "ab cd".chars().for_each(|c| assert!(one.insert(&c.to_string())));
        one.undo();
        assert_eq!(one.text(), "ab ");
        one.redo();
        assert_eq!(seen(&one), "ab cd|");
        one.backspace(false);
        one.backspace(false);
        one.undo();
        assert_eq!(one.text(), "ab cd");
        one.undo();
        one.insert("x");
        one.redo();
        assert_eq!(one.text(), "ab x");
        one.select_all();
        one.insert("y");
        one.undo();
        assert_eq!(one.selected(), "ab x");
        (0..9).for_each(|_| one.undo());
        assert_eq!((one.text(), one.kept > 0), ("", true));
    }

    #[test]
    fn a_long_note_is_edited_quickly() {
        let mut one = Pad::new(&"some words\n".repeat(20_000));
        one.go(110_000, false);
        let start = std::time::Instant::now();
        for _ in 0..200 {
            one.insert("a");
            one.right(false, false);
            one.backspace(false);
            one.right(true, false);
        }
        assert!(start.elapsed().as_millis() < 1_000, "{:?}", start.elapsed());
        assert!(!one.insert(&"x".repeat(MOST_BYTES)));
        assert_eq!(one.text().len(), 220_000 - 200 + one.text().matches('a').count());
    }
}
