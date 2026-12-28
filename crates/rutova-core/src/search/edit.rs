//! One line of text with a caret, as in any Windows text box.

const MOST_LETTERS: usize = 500;
const MOST_STEPS: usize = 100;
const MOST_UNDO: usize = 1024 * 1024;
const NEAR: usize = 64;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Moment {
    text: String,
    caret: usize,
}

/// Places are counted in bytes and always lie between whole letters.
#[derive(Debug, Clone, Default)]
pub struct LineEdit {
    text: String,
    caret: usize,
    anchor: usize,
    past: Vec<Moment>,
    typing: bool,
    many: bool,
    most: Option<usize>,
}

/// Letters that belong to the one before them:
fn joins(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}' | '\u{64b}'..='\u{652}' | '\u{200d}' | '\u{20e3}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{e0020}'..='\u{e007f}')
}

fn flag(c: char) -> bool {
    matches!(c, '\u{1f1e6}'..='\u{1f1ff}')
}

impl LineEdit {
    /// A box for a text of many lines.
    pub fn area() -> Self {
        Self { many: true, most: Some(super::shelf::MOST_TEXT), ..Self::default() }
    }

    /// One line with room for `most` letters.
    pub fn long(most: usize) -> Self {
        Self { most: Some(most), ..Self::default() }
    }

    pub fn many(&self) -> bool {
        self.many
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    pub fn selection(&self) -> std::ops::Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub fn selected(&self) -> &str {
        &self.text[self.selection()]
    }

    pub fn set(&mut self, text: &str) {
        *self = Self { many: self.many, most: self.most, ..Self::default() };
        self.insert(text);
        self.past.clear();
        self.typing = false;
    }

    fn remember(&mut self) {
        self.past.push(Moment { text: self.text.clone(), caret: self.caret });
        let mut size: usize = self.past.iter().map(|moment| moment.text.len()).sum();
        while self.past.len() > MOST_STEPS || (size > MOST_UNDO && self.past.len() > 1) {
            size -= self.past.remove(0).text.len();
        }
    }

    fn cut_range(&mut self, range: std::ops::Range<usize>) {
        self.caret = range.start;
        self.anchor = range.start;
        self.text.replace_range(range, "");
    }

    /// Puts `text` in the place of the selection.
    pub fn insert(&mut self, text: &str) {
        let clean: String = if self.many {
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            text.chars().filter(|c| matches!(c, '\n' | '\t') || !c.is_control()).collect()
        } else {
            let plain = |c| if matches!(c, '\r' | '\n' | '\t') { ' ' } else { c };
            text.chars().map(plain).filter(|c| !c.is_control()).collect()
        };
        let most = self.most.unwrap_or(MOST_LETTERS);
        let gone = self.selected().chars().count();
        let room = most.saturating_sub(self.text.chars().count() - gone);
        let clean: String = clean.chars().take(room).collect();
        if clean.is_empty() {
            return;
        }
        let one = clean.chars().count() == 1 && self.selection().is_empty();
        if !(one && self.typing) {
            self.remember();
        }
        self.cut_range(self.selection());
        self.text.insert_str(self.caret, &clean);
        self.caret += clean.len();
        self.anchor = self.caret;
        self.typing = one && !clean.starts_with(' ');
    }

    fn before(&self, at: usize) -> usize {
        let mut letters: Vec<(usize, char)> = self.text[..at].char_indices().rev().take(NEAR).collect();
        letters.reverse();
        let mut i = letters.len();
        while i > 0 {
            i -= 1;
            let (place, c) = letters[i];
            let after_joiner = i > 0 && letters[i - 1].1 == '\u{200d}';
            if joins(c) || after_joiner {
                continue;
            }
            if flag(c) {
                let run = letters[..=i].iter().rev().take_while(|l| flag(l.1)).count();
                if run % 2 == 0 {
                    return letters[i - 1].0;
                }
            }
            return place;
        }
        letters.first().map_or(0, |letter| letter.0)
    }

    fn after(&self, at: usize) -> usize {
        let mut letters = self.text[at..].char_indices();
        let Some((_, first)) = letters.next() else {
            return at;
        };
        let mut last = first;
        let mut pair = flag(first);
        for (place, c) in letters {
            let second = pair && flag(c);
            pair = false;
            if !(joins(c) || last == '\u{200d}' || second) {
                return at + place;
            }
            last = c;
        }
        self.text.len()
    }

    fn word_before(&self, at: usize) -> usize {
        let trimmed = self.text[..at].trim_end();
        trimmed.char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(i, c)| i + c.len_utf8())
    }

    fn word_after(&self, at: usize) -> usize {
        let rest = &self.text[at..];
        let word = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let gap = rest[word..].find(|c: char| !c.is_whitespace()).unwrap_or(rest.len() - word);
        at + word + gap
    }

    pub fn backspace(&mut self, word: bool) {
        let mut range = self.selection();
        if range.is_empty() {
            range.start = if word { self.word_before(self.caret) } else { self.before(self.caret) };
        }
        self.remove(range);
    }

    pub fn delete(&mut self, word: bool) {
        let mut range = self.selection();
        if range.is_empty() {
            range.end = if word { self.word_after(self.caret) } else { self.after(self.caret) };
        }
        self.remove(range);
    }

    fn remove(&mut self, range: std::ops::Range<usize>) {
        if !range.is_empty() {
            self.remember();
            self.cut_range(range);
        }
        self.typing = false;
    }

    fn go(&mut self, to: usize, select: bool) {
        self.caret = to;
        if !select {
            self.anchor = to;
        }
        self.typing = false;
    }

    pub fn left(&mut self, word: bool, select: bool) {
        let range = self.selection();
        let to = if !select && !range.is_empty() {
            range.start
        } else if word {
            self.word_before(self.caret)
        } else {
            self.before(self.caret)
        };
        self.go(to, select);
    }

    pub fn right(&mut self, word: bool, select: bool) {
        let range = self.selection();
        let to = if !select && !range.is_empty() {
            range.end
        } else if word {
            self.word_after(self.caret)
        } else {
            self.after(self.caret)
        };
        self.go(to, select);
    }

    pub fn home(&mut self, select: bool) {
        self.go(0, select);
    }

    pub fn end(&mut self, select: bool) {
        self.go(self.text.len(), select);
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.text.len();
        self.typing = false;
    }

    /// Puts the caret at a place found with the mouse.
    pub fn click(&mut self, at: usize, select: bool) {
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        self.go(at, select);
    }

    pub fn undo(&mut self) {
        if let Some(moment) = self.past.pop() {
            self.text = moment.text;
            self.caret = moment.caret;
            self.anchor = moment.caret;
        }
        self.typing = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(text: &str) -> LineEdit {
        let mut line = LineEdit::default();
        line.set(text);
        line
    }

    #[test]
    fn the_caret_steps_over_whole_letters() {
        for letter in ["a", "é", "e\u{301}", "👍🏽", "👨‍👩‍👧", "🇲🇾", "بَ", "❤️"] {
            let mut line = with(&format!("x{letter}y"));
            line.left(false, false);
            line.left(false, false);
            assert_eq!(line.caret(), 1, "{letter}");
            line.right(false, false);
            assert_eq!(line.caret(), 1 + letter.len(), "{letter}");
            line.backspace(false);
            assert_eq!(line.text(), "xy", "{letter}");
            line.undo();
            line.home(false);
            line.right(false, false);
            line.delete(false);
            assert_eq!(line.text(), "xy", "{letter}");
        }
    }

    #[test]
    fn words_go_at_once() {
        let mut line = with("visual studio  code");
        line.backspace(true);
        assert_eq!(line.text(), "visual studio  ");
        line.backspace(true);
        assert_eq!(line.text(), "visual ");
        line.undo();
        line.home(false);
        line.right(true, true);
        assert_eq!(line.selected(), "visual ");
        line.insert("my");
        assert_eq!(line.text(), "mystudio  ");
        line.home(false);
        line.delete(true);
        assert_eq!(line.text(), "");
    }

    #[test]
    fn typing_is_undone_word_by_word() {
        let mut line = LineEdit::default();
        "ab cd".chars().for_each(|c| line.insert(&c.to_string()));
        line.undo();
        assert_eq!(line.text(), "ab ");
        line.undo();
        line.undo();
        line.undo();
        assert_eq!(line.text(), "");
    }

    #[test]
    fn a_long_text_is_edited_quickly() {
        let mut area = LineEdit::area();
        area.set(&"some words\n".repeat(9_000));
        area.home(false);
        let start = std::time::Instant::now();
        for _ in 0..50 {
            area.right(false, false);
            area.insert("a");
            area.delete(false);
        }
        assert!(start.elapsed().as_millis() < 1_500, "{:?}", start.elapsed());
        let kept: usize = area.past.iter().map(|moment| moment.text.len()).sum();
        assert!(kept <= MOST_UNDO);
        let mut link = LineEdit::long(4_000);
        link.set(&"x".repeat(5_000));
        assert_eq!(link.text().len(), 4_000);
    }

    #[test]
    fn an_area_keeps_its_lines() {
        let mut area = LineEdit::area();
        area.set("a\r\nb\u{7}\tc\rd");
        assert_eq!(area.text(), "a\nb\tc\nd");
        area.insert(&"x".repeat(2_000));
        assert_eq!(area.text().len(), 2_007);
    }

    #[test]
    fn pasted_text_stays_on_one_short_line() {
        let mut line = with("a\r\nb\u{7}c");
        assert_eq!(line.text(), "a  bc");
        line.select_all();
        line.insert(&"ع".repeat(9_000));
        assert_eq!(line.text().chars().count(), 500);
        line.insert("x");
        assert_eq!(line.text().chars().count(), 500);
        line.click(1, false);
        assert_eq!(line.caret(), 0);
    }
}
