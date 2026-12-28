//! Where everything is on the panel, and how it is drawn.

use crate::finder::{Facts, Look};
use crate::look;
use crate::{boards, cards};
use rutova_core::search::focus::Group;
use crate::pages::{Form, FormFor, Page, COLUMNS};
use crate::state::{Act, Layer, Recorder, Row, State, SAVE_HOTKEY};
use rutova_core::search::clips::{self, Clip, ClipKind};
use rutova_core::search::emoji;
use rutova_core::search::edit::LineEdit;
use rutova_core::search::files::{FileKind, Found};
use rutova_core::search::tiles::{target, Area};
use rutova_core::search::{Item, ItemKind};
use rutova_draw::{Canvas, Rect};
use rutova_win::imaging::Still;
use std::collections::HashMap;
use std::ops::Range;

const HEAD: f32 = 64.0;
const FOOT: f32 = 42.0;
const ROW: f32 = 38.0;
const HEADING: f32 = 30.0;
const ANSWER: f32 = 92.0;
const SEARCH_SIZE: f32 = 18.5;
const MENU_ROW: f32 = 36.0;
const MENU_ROWS: usize = 7;
const SIDE: f32 = 6.0;
const TEXT_X: f32 = 18.0;
const CELL: f32 = 60.0;
const FORM_TEXT: f32 = 13.5;
const FORM_LINE: f32 = 20.0;
const FACT: f32 = 26.0;
const PREVIEW: usize = 6_000;
const OUTPUT_LINE: f32 = 20.0;
const CARD: f32 = 62.0;
const CARD_GAP: f32 = 8.0;
const NOTE_SIGN: char = '\u{E70B}';
const FOCUS_SIGN: char = '\u{F272}';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Row(usize),
    MenuRow(usize),
    Main,
    Actions,
    Settings,
    Yes,
    No,
    Text,
    Back,
    Filter,
    Field(usize),
    Chip(usize),
    Box,
    Card(usize),
}

/// Size of the panel in units of 1/96 inch.
pub fn size(state: &State) -> (f32, f32) {
    let (width, height) = if state.settings.large { (900.0, 570.0) } else { (750.0, 475.0) };
    (width, if state.compact_now() { HEAD } else { height })
}

pub struct Plan {
    pub width: f32,
    pub height: f32,
    pub text: Rect,
    pub list: Rect,
    pub rows: Vec<(usize, Rect)>,
    pub main: Rect,
    pub actions: Rect,
    pub settings: Rect,
    pub front: Option<Rect>,
    pub front_text: Rect,
    pub menu_rows: Vec<(usize, Rect)>,
    pub yes: Rect,
    pub no: Rect,
    pub back: Rect,
    pub filter: Rect,
    pub preview: Rect,
    pub fields: Vec<Rect>,
    pub chips: Vec<Rect>,
    pub cards: Vec<Rect>,
}

#[derive(Default)]
pub struct View {
    pub canvas: Canvas,
    pub icons: HashMap<String, Still>,
    pub scroll: f32,
    pub menu_first: usize,
    pub text_shift: f32,
    pub caret: bool,
    pub composing: String,
    pub previews: HashMap<u64, Still>,
    pub file: Option<(String, Facts, Look)>,
    pub home: String,
    pub area: Lines,
    pub shown: Lines,
    pub area_first: usize,
    pub output_top: Option<usize>,
    pub output_last: usize,
    pub card: Option<usize>,
}

/// A text cut into the lines that are drawn.
#[derive(Default)]
pub struct Lines {
    text: String,
    width: f32,
    list: Vec<Range<usize>>,
}

fn row_height(row: &Row) -> f32 {
    match row {
        Row::Heading(_) | Row::Date(_) => HEADING,
        Row::Answer => ANSWER,
        _ => ROW,
    }
}

/// Every row from the top of the list, and how tall all of them are.
fn places(state: &State, width: f32) -> (Vec<Rect>, f32) {
    let mut list = Vec::with_capacity(state.rows.len());
    let mut y = if state.cards_shown() { 10.0 + CARD } else { 6.0 };
    let mut column = 0;
    let wide = (width - 2.0 * SIDE) / COLUMNS as f32;
    for row in &state.rows {
        if matches!(row, Row::Emoji(_)) {
            list.push(Rect::new(SIDE + column as f32 * wide, y, wide, CELL));
            column += 1;
            if column == COLUMNS {
                column = 0;
                y += CELL;
            }
            continue;
        }
        if column > 0 {
            column = 0;
            y += CELL;
        }
        list.push(Rect::new(SIDE, y, width - 2.0 * SIDE, row_height(row)));
        y += row_height(row);
    }
    if column > 0 {
        y += CELL;
    }
    (list, y + 6.0)
}

impl Lines {
    fn wrap(&mut self, c: &mut Canvas, text: &str, size: f32, width: f32) {
        if self.text == text && self.width == width && !self.list.is_empty() {
            return;
        }
        let (mut from, mut to, mut tail) = (0, text.len(), Vec::new());
        if self.width == width && !self.list.is_empty() {
            let same = self.text.bytes().zip(text.bytes()).take_while(|pair| pair.0 == pair.1).count();
            from = text.as_bytes()[..same].iter().rposition(|byte| *byte == b'\n').map_or(0, |at| at + 1);
            let most = self.text.len().min(text.len()) - from;
            let ends = self.text.bytes().rev().zip(text.bytes().rev()).take(most);
            let same = ends.take_while(|pair| pair.0 == pair.1).count();
            let start = text.len() - same;
            if let Some(at) = text.as_bytes()[start..].iter().position(|byte| *byte == b'\n') {
                to = start + at;
                let old = to + self.text.len() - text.len();
                let shift = |place: usize| place + text.len() - self.text.len();
                let first = self.list.partition_point(|line| line.start <= old);
                tail = self.list[first..].iter().map(|line| shift(line.start)..shift(line.end)).collect();
            }
            self.list.truncate(self.list.partition_point(|line| line.start < from));
        }
        self.text = text.into();
        self.width = width;
        let mut start = from;
        for paragraph in text[from..to].split('\n') {
            let end = start + paragraph.len();
            let mut from = start;
            loop {
                let rest = &text[from..end];
                let piece = rest.char_indices().nth((width / 2.0) as usize).map_or(rest, |cut| &rest[..cut.0]);
                if piece.len() == rest.len() && c.text_width(piece, size, false) <= width {
                    self.list.push(from..end);
                    break;
                }
                let fits = c.caret_at(piece, size, false, width - 6.0);
                let space = piece[..fits].rfind([' ', '\t']).map(|at| at + 1);
                let one = rest.chars().next().map_or(1, char::len_utf8);
                let to = from + space.unwrap_or(fits).max(one);
                self.list.push(from..to);
                from = to;
                if from >= end {
                    break;
                }
            }
            start = end + 1;
        }
        self.list.append(&mut tail);
    }

    /// The line a caret stands in.
    fn line_of(&self, caret: usize) -> usize {
        self.list.partition_point(|line| line.start <= caret).saturating_sub(1)
    }
}

impl View {
    pub fn plan(&self, state: &State) -> Plan {
        let (width, height) = size(state);
        let mut list = Rect::new(0.0, HEAD, width, (height - HEAD - FOOT).max(0.0));
        let mut preview = Rect::default();
        if state.rows.iter().any(|row| matches!(row, Row::Clip(_) | Row::File(_))) {
            list.w = (width * 0.4).round();
            preview = Rect::new(list.w, list.y, width - list.w, list.h);
        }
        if state.page == Page::Schedule {
            list.w = (width * 0.56).round();
            preview = Rect::new(list.w, list.y, width - list.w, list.h);
        }
        let (all, _) = places(state, list.w);
        let shift = list.y - self.scroll;
        let rows = all
            .into_iter()
            .map(|rect| Rect { y: rect.y + shift, ..rect })
            .enumerate()
            .filter(|(_, rect)| rect.bottom() > list.y && rect.y < list.bottom())
            .collect();
        let foot = height - FOOT;
        let back = if state.page == Page::Root { Rect::default() } else { Rect::new(12.0, 17.0, 30.0, 30.0) };
        let filter =
            if state.page.filters().is_empty() { Rect::default() } else { Rect::new(width - 182.0, 16.0, 166.0, 32.0) };
        let left = if back.w > 0.0 { back.right() + 12.0 } else { TEXT_X };
        let right = if filter.w > 0.0 { filter.x - 12.0 } else { width - 20.0 };
        let mut plan = Plan {
            width,
            height,
            text: Rect::new(left, 0.0, right - left, HEAD),
            list,
            rows,
            main: Rect::new(width - 352.0, foot + 5.0, 200.0, FOOT - 10.0),
            settings: Rect::new(8.0, foot + 6.0, 34.0, FOOT - 12.0),
            actions: Rect::new(width - 142.0, foot + 5.0, 134.0, FOOT - 10.0),
            front: None,
            front_text: Rect::default(),
            menu_rows: Vec::new(),
            yes: Rect::default(),
            no: Rect::default(),
            back,
            filter,
            preview,
            fields: Vec::new(),
            chips: Vec::new(),
            cards: Vec::new(),
        };
        if state.cards_shown() {
            let count = state.web.cards.len() as f32;
            let room = width - 2.0 * (SIDE + 2.0) - (count - 1.0) * CARD_GAP;
            for at in 0..state.web.cards.len() {
                let x = SIDE + 2.0 + at as f32 * (room / count + CARD_GAP);
                plan.cards.push(Rect::new(x, HEAD + 8.0 - self.scroll, room / count, CARD));
            }
        }
        let centre = |w: f32, h: f32| Rect::new((width - w) / 2.0, (height - h) / 2.0, w, h);
        match &state.layer {
            Some(Layer::Actions(menu)) => {
                let found = State::menu_rows(menu);
                let shown = found.len().clamp(1, MENU_ROWS);
                let tall = shown as f32 * MENU_ROW + 12.0 + 44.0;
                let front = if menu.top {
                    Rect::new(width - 256.0, HEAD - 8.0, 240.0, tall)
                } else {
                    Rect::new(width - 338.0, foot - 8.0 - tall, 330.0, tall)
                };
                for place in 0..shown.min(found.len()) {
                    plan.menu_rows.push((
                        self.menu_first + place,
                        Rect::new(front.x + 6.0, front.y + 6.0 + place as f32 * MENU_ROW, front.w - 12.0, MENU_ROW),
                    ));
                }
                plan.front_text = Rect::new(front.x + 16.0, front.bottom() - 44.0, front.w - 32.0, 44.0);
                plan.front = Some(front);
            }
            Some(Layer::Ask { .. }) => {
                let front = centre(420.0, 150.0);
                let half = (front.w - 48.0) / 2.0;
                plan.no = Rect::new(front.x + 18.0, front.bottom() - 58.0, half, 40.0);
                plan.yes = Rect::new(front.right() - 18.0 - half, front.bottom() - 58.0, half, 40.0);
                plan.front = Some(front);
            }
            Some(Layer::Alias { .. }) => {
                let front = centre(420.0, 152.0);
                plan.front_text = Rect::new(front.x + 18.0, front.y + 54.0, front.w - 36.0, 44.0);
                plan.front = Some(front);
            }
            Some(Layer::Hotkey(_)) => plan.front = Some(centre(420.0, 176.0)),
            Some(Layer::Form(form)) => plan_form(&mut plan, form),
            None => {}
        }
        plan
    }

    /// Scrolls so that the picked row is in view.
    pub fn follow(&mut self, state: &State) {
        let plan = self.plan(state);
        let (all, tall) = places(state, plan.list.w);
        if let Some(picked) = all.get(state.picked).filter(|_| plan.list.h > 0.0) {
            let first = usize::from(state.rows[0].is_heading());
            let top = if picked.y <= all.get(first).map_or(0.0, |rect| rect.y) { 0.0 } else { picked.y };
            if picked.bottom() + 6.0 - self.scroll > plan.list.h {
                self.scroll = picked.bottom() + 6.0 - plan.list.h;
            }
            if top < self.scroll {
                self.scroll = top;
            }
        }
        self.scroll = self.scroll.clamp(0.0, (tall - plan.list.h).max(0.0));
        if let Some(Layer::Actions(menu)) = &state.layer {
            let most = State::menu_rows(menu).len().saturating_sub(MENU_ROWS);
            self.menu_first = self.menu_first.min(most).min(menu.picked).max((menu.picked + 1).saturating_sub(MENU_ROWS));
        } else {
            self.menu_first = 0;
        }
        self.follow_area(state, &plan);
    }

    pub fn scroll_by(&mut self, state: &State, by: f32) {
        let list = self.plan(state).list;
        let (_, tall) = places(state, list.w);
        self.scroll = (self.scroll + by).clamp(0.0, (tall - list.h).max(0.0));
    }

    pub fn scroll_to_top(&mut self) {
        self.scroll = 0.0;
        self.text_shift = 0.0;
    }

    // ----- The box for a text of many lines -----

    /// The big text box of the form, when it has the keyboard.
    fn area_at(state: &State, plan: &Plan) -> Option<(Rect, usize)> {
        let Some(Layer::Form(form)) = &state.layer else {
            return None;
        };
        form.fields[form.at].line.many().then(|| (inner(plan.fields[form.at]), form.at))
    }

    fn follow_area(&mut self, state: &State, plan: &Plan) {
        let (Some((rect, at)), Some(Layer::Form(form))) = (Self::area_at(state, plan), &state.layer) else {
            self.area_first = 0;
            return;
        };
        let line = &form.fields[at].line;
        self.area.wrap(&mut self.canvas, line.text(), FORM_TEXT, rect.w);
        let shown = (rect.h / FORM_LINE) as usize;
        let now = self.area.line_of(line.caret());
        self.area_first = self.area_first.min(now).max((now + 1).saturating_sub(shown));
        self.area_first = self.area_first.min(self.area.list.len().saturating_sub(shown));
    }

    /// Up, down, Home and End in a text of many lines.
    pub fn move_in_area(&mut self, state: &mut State, key: crate::state::Key, select: bool) -> bool {
        use crate::state::Key;
        let plan = self.plan(state);
        let Some((rect, at)) = Self::area_at(state, &plan) else {
            return false;
        };
        let Some(Layer::Form(form)) = &mut state.layer else {
            return false;
        };
        let line = &mut form.fields[at].line;
        self.area.wrap(&mut self.canvas, line.text(), FORM_TEXT, rect.w);
        let now = self.area.line_of(line.caret());
        let here = self.area.list[now].clone();
        let end = |line: &Range<usize>, text: &str| {
            let goes_on = line.end < text.len() && !text[line.end..].starts_with('\n');
            if goes_on { text[line.clone()].char_indices().next_back().map_or(line.end, |last| line.start + last.0) } else { line.end }
        };
        let to = match key {
            Key::Home { .. } => here.start,
            Key::End { .. } => end(&here, line.text()),
            Key::Up if now == 0 => return false,
            Key::Down if now + 1 == self.area.list.len() => line.text().len(),
            _ => {
                let x = self.canvas.caret_x(&line.text()[here.clone()], FORM_TEXT, false, line.caret() - here.start);
                let next = self.area.list[if key == Key::Up { now - 1 } else { now + 1 }].clone();
                let place = next.start + self.canvas.caret_at(&line.text()[next.clone()], FORM_TEXT, false, x);
                place.min(end(&next, line.text()))
            }
        };
        line.click(to, select);
        true
    }

    pub fn hit(&self, state: &State, x: f32, y: f32) -> Option<Spot> {
        let plan = self.plan(state);
        if let Some(front) = plan.front {
            if !front.contains(x, y) {
                return None;
            }
            if plan.yes.contains(x, y) {
                return Some(Spot::Yes);
            }
            if plan.no.contains(x, y) {
                return Some(Spot::No);
            }
            if plan.front_text.contains(x, y) {
                return Some(Spot::Text);
            }
            if let Some(at) = plan.fields.iter().position(|field| field.contains(x, y)) {
                return Some(Spot::Field(at));
            }
            if let Some(at) = plan.chips.iter().position(|chip| chip.contains(x, y)) {
                return Some(Spot::Chip(at));
            }
            let row = plan.menu_rows.iter().find(|row| row.1.contains(x, y));
            return Some(row.map_or(Spot::Box, |row| Spot::MenuRow(row.0)));
        }
        if plan.back.contains(x, y) {
            return Some(Spot::Back);
        }
        if plan.filter.contains(x, y) {
            return Some(Spot::Filter);
        }
        if plan.text.contains(x, y) {
            return Some(Spot::Text);
        }
        if state.compact_now() {
            return None;
        }
        if plan.main.contains(x, y) {
            return Some(Spot::Main);
        }
        if plan.actions.contains(x, y) {
            return Some(Spot::Actions);
        }
        if plan.settings.contains(x, y) {
            return Some(Spot::Settings);
        }
        if plan.list.contains(x, y) {
            if let Some(at) = plan.cards.iter().position(|card| card.contains(x, y)) {
                return Some(Spot::Card(at));
            }
            let row = plan.rows.iter().find(|row| row.1.contains(x, y))?;
            if !state.rows[row.0].is_heading() && state.rows[row.0] != Row::Board {
                return Some(Spot::Row(row.0));
            }
        }
        None
    }

    /// Place in the focused text that a click means.
    pub fn text_place(&mut self, state: &mut State, x: f32, y: f32) -> usize {
        let plan = self.plan(state);
        if let Some((rect, at)) = Self::area_at(state, &plan) {
            let Some(Layer::Form(form)) = &state.layer else {
                return 0;
            };
            let text = form.fields[at].line.text();
            self.area.wrap(&mut self.canvas, text, FORM_TEXT, rect.w);
            let line = self.area_first as f32 + (y - rect.y) / FORM_LINE;
            let line = self.area.list[(line.max(0.0) as usize).min(self.area.list.len() - 1)].clone();
            return line.start + self.canvas.caret_at(&text[line], FORM_TEXT, false, x - rect.x);
        }
        let (left, size) = match &state.layer {
            Some(Layer::Form(form)) => {
                let (rect, line) = (inner(plan.fields[form.at]), &form.fields[form.at].line);
                let caret = self.canvas.caret_x(line.text(), FORM_TEXT, false, line.caret());
                (rect.x - (caret - rect.w + 4.0).max(0.0), FORM_TEXT)
            }
            Some(Layer::Alias { .. }) => (plan.front_text.x + 12.0, 14.0),
            Some(_) => (plan.front_text.x, 14.0),
            None => (plan.text.x - self.text_shift, SEARCH_SIZE),
        };
        let text = state.focused().map(|line| line.text().to_string()).unwrap_or_default();
        self.canvas.caret_at(&text, size, false, x - left)
    }

    /// Where the caret of the main text stands, for input methods.
    pub fn caret_spot(&mut self, state: &State) -> (f32, f32) {
        let plan = self.plan(state);
        if let Some(Layer::Form(form)) = &state.layer {
            let field = plan.fields[form.at];
            return (field.x + 12.0, field.y + 34.0);
        }
        let x = self.canvas.caret_x(state.line.text(), SEARCH_SIZE, false, state.line.caret());
        (plan.text.x + x - self.text_shift, HEAD / 2.0 + 14.0)
    }

    pub fn draw(&mut self, state: &State, now: i64) {
        let plan = self.plan(state);
        let mut c = std::mem::take(&mut self.canvas);
        c.fill(Rect::new(0.0, 0.0, plan.width, plan.height), look::now().ground, 0.0);
        let hint = state.page.hint();
        let focused = state.layer.is_none();
        if state.page == Page::Output {
            c.label(&state.output.title, plan.text, 17.0, look::now().text, true, false);
        } else {
            self.text_shift = line_box(&mut c, &state.line, plan.text, SEARCH_SIZE, hint, focused && self.caret, if focused { &self.composing } else { "" }, self.text_shift);
        }
        if plan.back.w > 0.0 {
            c.fill(plan.back, look::now().line, 8.0);
            c.symbol('\u{E72B}', plan.back, 12.0, look::now().soft);
        }
        if plan.filter.w > 0.0 {
            let f = plan.filter;
            c.border(f, look::now().edge, 1.0, 8.0);
            let name = state.page.filters().get(state.filter).copied().unwrap_or_default();
            c.label(name, Rect::new(f.x + 12.0, f.y, f.w - 40.0, f.h), 13.0, look::now().text, false, false);
            c.symbol('\u{E70D}', Rect::new(f.right() - 28.0, f.y, 20.0, f.h), 9.0, look::now().soft);
        }
        if !state.compact_now() {
            let rule = |c: &mut Canvas, y: f32| c.fill(Rect::new(0.0, y, plan.width, 1.0), look::now().line, 0.0);
            rule(&mut c, HEAD);
            c.clip(Rect::new(0.0, HEAD + 1.0, plan.list.w, plan.list.h - 1.0));
            if state.page == Page::Output {
                self.output(&mut c, state, plan.list);
            } else if cards::fills(state.page) && state.rows.first() == Some(&Row::Board) {
                if state.page == Page::Weather {
                    cards::weather(&mut c, state, plan.list, now);
                } else {
                    cards::translation(&mut c, state, plan.list);
                }
            } else {
                for (at, (card, rect)) in state.web.cards.iter().zip(&plan.cards).enumerate() {
                    cards::card(&mut c, state, *card, *rect, self.card == Some(at), now);
                }
                for (index, rect) in &plan.rows {
                    self.row(&mut c, state, *index, *rect, now);
                }
            }
            c.unclip();
            if state.rows.is_empty() {
                let empty = if state.page == Page::Clips && state.line.text().is_empty() && state.filter == 0 {
                    "What you copy shows up here"
                } else if state.page == Page::Files && !state.files_fresh() || state.page == Page::Shots && state.shots.is_none() {
                    ""
                } else if state.page == Page::Files && state.listing {
                    "Making the list of your files..."
                } else {
                    "Nothing found"
                };
                c.label(empty, plan.list, 14.0, look::now().soft, false, true);
            }
            if plan.preview.w > 0.0 {
                c.fill(Rect::new(plan.preview.x, HEAD, 1.0, plan.preview.h), look::now().line, 0.0);
                if state.page == Page::Schedule {
                    cards::month(&mut c, state, plan.preview, now);
                }
                if let Some(clip) = state.clip() {
                    self.preview(&mut c, state, clip, plan.preview, now);
                }
                if let Some(found) = state.file() {
                    self.file_preview(&mut c, state, found, plan.preview, now);
                }
            }
            rule(&mut c, plan.height - FOOT);
            self.foot(&mut c, state, &plan);
            if let Some(front) = plan.front {
                c.fill_rgba(Rect::new(0.0, 0.0, plan.width, plan.height), 0, if look::now().light { 0.16 } else { 0.28 }, 0.0);
                c.fill(front, look::now().front, 12.0);
                c.border(front, look::now().edge, 1.0, 12.0);
                self.front(&mut c, state, &plan, front, now);
            }
        }
        self.canvas = c;
    }

    fn row(&self, c: &mut Canvas, state: &State, index: usize, rect: Rect, now: i64) {
        let picked = index == state.picked;
        let row = &state.rows[index];
        if let Row::Date(day) = row {
            let name = boards::day_name(*day, state.local(now / 1000).div_euclid(86_400));
            c.label(&name, Rect::new(rect.x + 8.0, rect.y + 4.0, 300.0, rect.h - 4.0), 11.5, look::now().soft, true, false);
            return;
        }
        if let Row::Heading(name) = row {
            c.label(name, Rect::new(rect.x + 8.0, rect.y + 4.0, 300.0, rect.h - 4.0), 11.5, look::now().soft, true, false);
            return;
        }
        if let Row::Emoji(at) = row {
            let cell = Rect::new(rect.x + 3.0, rect.y + 3.0, rect.w - 6.0, rect.h - 6.0);
            c.fill(cell, if picked { look::now().line } else { look::now().raised }, 8.0);
            if picked {
                c.border(cell, look::now().soft, 1.5, 8.0);
            }
            if let Some(emoji) = emoji::all().get(*at) {
                c.label(&state.toned(emoji), cell, 25.0, look::now().text, false, true);
            }
            return;
        }
        if picked {
            c.fill(rect, look::now().line, 8.0);
        }
        if let Row::Clip(id) = row {
            if let Some(clip) = state.clips.get(*id) {
                let icon = Rect::new(rect.x + 8.0, rect.y + (rect.h - 20.0) / 2.0, 20.0, 20.0);
                match clips::color(&clip.text).filter(|_| clip.kind == ClipKind::Color) {
                    Some(rgb) => {
                        c.fill(icon, rgb, 5.0);
                        c.border(icon, look::now().edge, 1.0, 5.0);
                    }
                    None => c.symbol(clip_sign(clip.kind), icon, 15.0, look::now().soft),
                }
                let left = icon.right() + 10.0;
                c.label(&clip.title(), Rect::new(left, rect.y + 7.0, rect.right() - 8.0 - left, 24.0), 13.5, look::now().text, false, false);
            }
            return;
        }
        if let Row::File(at) = row {
            if let Some(found) = state.files.get(*at) {
                let icon = Rect::new(rect.x + 8.0, rect.y + (rect.h - 20.0) / 2.0, 20.0, 20.0);
                let kind = FileKind::of(&found.path, found.folder);
                c.symbol(file_sign(kind), icon, 15.0, if found.folder { folder_color() } else { look::now().soft });
                let left = icon.right() + 10.0;
                let place = Rect::new(left, rect.y + 7.0, rect.right() - 8.0 - left, 24.0);
                c.label(clips::file_name(&found.path), place, 13.5, look::now().text, false, false);
            }
            return;
        }
        if *row == Row::Answer {
            if let Some(answer) = &state.answer {
                let half = (rect.w - 60.0) / 2.0;
                let left = Rect::new(rect.x + 8.0, rect.y + 6.0, half, rect.h - 12.0);
                let right = Rect::new(rect.right() - 8.0 - half, rect.y + 6.0, half, rect.h - 12.0);
                fitted(c, &answer.question, left, 21.0, look::now().soft);
                c.symbol('\u{E72A}', Rect::new(left.right(), rect.y, right.x - left.right(), rect.h), 16.0, look::now().faint);
                fitted(c, &answer.answer, right, 21.0, look::now().text);
            }
            return;
        }
        let icon = Rect::new(rect.x + 8.0, rect.y + (rect.h - 24.0) / 2.0, 24.0, 24.0);
        let (title, kind, sign) = match row {
            Row::Item(at) => {
                let item = &state.items[*at];
                (item.title.clone(), kind_name(item), sign(item))
            }
            Row::Address(address) => (address.clone(), "Web", '\u{E774}'),
            Row::New => (state.new_label().to_string(), "", '\u{E710}'),
            Row::Off if state.page == Page::Files => ("File search is off".to_string(), "Turn it on", '\u{E8B7}'),
            Row::Off if matches!(state.page, Page::Weather | Page::Translate) => {
                ("Online answers are off".to_string(), "Turn it on", '\u{E774}')
            }
            Row::Event(at) => {
                let entry = state.web.entries.get(*at);
                let sign = if entry.is_some_and(|entry| entry.event.call) { '\u{E714}' } else { '\u{E787}' };
                (entry.map_or(String::new(), |entry| entry.event.title.clone()), "", sign)
            }
            Row::Card(card) => {
                let on = state.web.cards.contains(card);
                (card.title().to_string(), if on { "Shown" } else { "" }, if on { '\u{E73E}' } else { '\u{E710}' })
            }
            Row::AskTranslate(text, to) => (boards::translate_title(text, *to), "Command", '\u{F2B7}'),
            Row::Off => ("The clipboard history is off".to_string(), "Turn it on", '\u{E77F}'),
            Row::Note(at) => {
                let note = state.notes.get(*at);
                let pinned = note.is_some_and(|note| note.2);
                (note.map(|note| note.1.clone()).unwrap_or_default(), if pinned { "Pinned" } else { "" }, NOTE_SIGN)
            }
            Row::Group(at) => {
                (state.rooms.groups.get(*at).map(|group| group.name.clone()).unwrap_or_default(), "", FOCUS_SIGN)
            }
            Row::AskFiles => {
                (format!("Search files for \u{201c}{}\u{201d}", state.line.text().trim()), "Files", '\u{E8B7}')
            }
            _ if state.web_words().is_empty() => ("Search the web".to_string(), "Web", '\u{E721}'),
            _ => (format!("Search the web for \u{201c}{}\u{201d}", state.web_words()), "Web", '\u{E721}'),
        };
        let still = match row {
            Row::Item(at) => self.icons.get(&state.items[*at].id),
            _ => None,
        };
        match still {
            Some(still) => c.image_fit(still, icon, "fit"),
            None => {
                let (light, dark, ink) = tile(match row {
                    Row::Item(at) => group(&state.items[*at]),
                    Row::New | Row::Off => "",
                    Row::AskFiles => "Files",
                    Row::Note(_) => "Notes",
                    Row::Group(_) => "Focus",
                    Row::Event(_) => "Calendar",
                    Row::Card(card) => if state.web.cards.contains(card) { "Widgets" } else { "" },
                    Row::AskTranslate(..) => "Translate",
                    _ => "Web",
                });
                c.fill_linear(icon, 6.0, (light, 1.0), (dark, 1.0));
                let window = match row {
                    Row::Item(at) => window_part(&state.items[*at].id),
                    _ => None,
                };
                match window {
                    Some(part) => {
                        let frame = Rect::new(icon.x + 4.0, icon.y + 6.0, 16.0, 12.0);
                        c.border(frame, ink, 1.0, 2.0);
                        let (x, y) = (frame.x + part.x * frame.w, frame.y + part.y * frame.h);
                        c.fill(Rect::new(x, y, part.w * frame.w, part.h * frame.h), ink, 1.5);
                    }
                    None => c.symbol(sign, icon, 13.0, ink),
                }
            }
        }
        if let Row::Item(at) = row {
            if state.running.contains(&state.items[*at].id) {
                c.fill(Rect::new(icon.x + 9.0, icon.bottom() + 2.0, 6.0, 2.5), look::now().soft, 1.2);
            }
        }
        let mut end = rect.right() - 8.0;
        let wide = c.text_width(kind, 13.0, false) + 2.0;
        c.label(kind, Rect::new(end - wide, rect.y, wide, rect.h), 13.0, look::now().soft, false, false);
        end -= wide + 10.0;
        if let Some(entry) = match row {
            Row::Event(at) => state.web.entries.get(*at),
            _ => None,
        } {
            let time = boards::span(entry);
            let wide = c.text_width(&time, 12.5, false) + 2.0;
            c.label(&time, Rect::new(end - wide, rect.y, wide, rect.h), 12.5, look::now().soft, false, false);
            end -= wide + 10.0;
        }
        if let Row::Item(at) = row {
            let id = &state.items[*at].id;
            if picked {
                if let Some(keys) = state.book.hotkeys.get(id) {
                    end = keycaps(c, keys, end, rect) - 8.0;
                }
            }
            if let Some(alias) = state.book.aliases.get(id) {
                end = cap(c, alias, end, rect) - 8.0;
            }
            if let Some(snippet) = state.shelf.snippet(id).filter(|snippet| !snippet.keyword.is_empty()) {
                end = cap(c, &snippet.keyword, end, rect) - 8.0;
            }
        }
        let left = icon.right() + 10.0;
        let room = (end - left).max(20.0);
        let wide = (c.text_width(&title, 13.5, true) + 2.0).min(room);
        c.label(&title, Rect::new(left, rect.y, wide, rect.h), 13.5, look::now().text, true, false);
        if let Row::Group(at) = row {
            if let Some(group) = state.rooms.groups.get(*at) {
                let place = Rect::new(left + wide + 10.0, rect.y + 7.0, (room - wide - 10.0).max(0.0), 24.0);
                c.label(&holds(group), place, 13.0, look::now().soft, false, false);
            }
        }
        if let Row::Item(at) = row {
            let item = &state.items[*at];
            let more = match (state.shelf.snippet(&item.id), state.shelf.link(&item.id)) {
                (Some(snippet), _) => snippet.text.split_whitespace().take(20).collect::<Vec<_>>().join(" "),
                (_, Some(link)) => link.link.clone(),
                _ => group(item).to_string(),
            };
            if room - wide > 90.0 && !matches!(state.items[*at].kind, ItemKind::App | ItemKind::Setting) {
                let place = Rect::new(left + wide + 10.0, rect.y + 7.0, room - wide - 10.0, 24.0);
                c.label(&more, place, 13.0, look::now().soft, false, false);
            }
        }
    }

    fn foot(&self, c: &mut Canvas, state: &State, plan: &Plan) {
        let foot = Rect::new(0.0, plan.height - FOOT, plan.width, FOOT);
        let left = Rect::new(50.0, foot.y, plan.main.x - 58.0, foot.h);
        if let Some((text, _)) = &state.note {
            c.label(text, left, 13.0, look::now().text, false, false);
        } else if let Some(emoji) = state.emoji() {
            c.label(emoji.name, left, 13.0, look::now().soft, false, false);
        } else if state.page == Page::Files && state.listing && state.files_fresh() && !state.rows.is_empty() {
            c.label("Still listing your files...", left, 13.0, look::now().soft, false, false);
        } else if state.page == Page::Output && state.output.running {
            c.label("Running...", left, 13.0, look::now().soft, false, false);
        } else if state.page == Page::Output && state.output.failed {
            c.label("It ended with an error", left, 13.0, look::now().warn, false, false);
        } else {
            c.label(&state.source(), left, 12.0, look::now().soft, false, false);
        }
        c.symbol('\u{E700}', plan.settings, 14.0, look::now().soft);
        let mut button = |name: &str, keys: &str, area: Rect, rgb: u32| {
            let start = keycaps(c, keys, area.right() - 6.0, area);
            let wide = c.text_width(name, 13.0, true) + 2.0;
            c.label(name, Rect::new(start - 8.0 - wide, area.y, wide, area.h), 13.0, rgb, true, false);
        };
        let main = state.main_label();
        if !main.is_empty() {
            button(main, "Enter", plan.main, look::now().text);
        }
        button("Actions", "Ctrl+K", plan.actions, look::now().soft);
        c.fill(Rect::new(plan.main.right() + 3.0, foot.y + 13.0, 1.0, FOOT - 26.0), look::now().edge, 0.0);
    }

    /// The picked copy, large, with what is known about it.
    fn preview(&mut self, c: &mut Canvas, state: &State, clip: &Clip, rect: Rect, now: i64) {
        let mut facts = vec![("Type", clip.kind.title().to_string())];
        if !clip.program.is_empty() {
            facts.insert(0, ("Copied from", clip.source()));
        }
        match clip.kind {
            ClipKind::Image => facts.push(("Size", format!("{} x {}, {}", clip.width, clip.height, bytes(clip.bytes)))),
            ClipKind::Text => {
                let (letters, words) = (clip.text.chars().count(), clip.text.split_whitespace().count());
                facts.push(("Length", format!("{letters} letters, {words} words")));
            }
            _ => {}
        }
        facts.push(("Copied", when(state.local(clip.last), state.local(now / 1000))));
        if clip.times > 1 {
            facts.push(("Times copied", clip.times.to_string()));
        }
        let place = facts_box(c, &facts, rect);
        match clip.kind {
            ClipKind::Image => {
                if let Some(still) = self.previews.get(&clip.id) {
                    c.image_fit(still, place, "fit");
                }
            }
            ClipKind::Color => {
                let side = (place.h - 40.0).min(130.0);
                let square = Rect::new(place.x + (place.w - side) / 2.0, place.y + (place.h - side - 34.0) / 2.0, side, side);
                c.fill(square, clips::color(&clip.text).unwrap_or(0), 14.0);
                c.border(square, look::now().edge, 1.0, 14.0);
                let under = Rect::new(place.x, square.bottom() + 8.0, place.w, 26.0);
                c.label(clip.text.trim(), under, 15.0, look::now().text, true, true);
            }
            _ => {
                self.first_lines(c, &clip.text, place);
            }
        }
    }

    /// As much of a text as fits.
    fn first_lines(&mut self, c: &mut Canvas, text: &str, place: Rect) {
        let cut = text.char_indices().nth(PREVIEW).map_or(text.len(), |cut| cut.0);
        let text = text[..cut].replace("\r\n", "\n").replace('\t', "    ");
        self.shown.wrap(c, &text, 13.0, place.w);
        let most = (place.h / 19.0) as usize;
        for (at, line) in self.shown.list.iter().take(most).enumerate() {
            let spot = Rect::new(place.x, place.y + at as f32 * 19.0, place.w + 8.0, 19.0);
            c.label(&self.shown.text[line.clone()], spot, 13.0, look::now().text, false, false);
        }
    }

    /// What a script wrote.
    fn output(&mut self, c: &mut Canvas, state: &State, list: Rect) {
        let place = Rect::new(list.x + 20.0, list.y + 14.0, list.w - 40.0, list.h - 24.0);
        let text = state.output.text.replace("\r\n", "\n").replace('\t', "    ");
        if text.trim().is_empty() {
            if !state.output.running {
                c.label("It wrote nothing", list, 14.0, look::now().soft, false, true);
            }
            return;
        }
        self.shown.wrap(c, text.trim_end(), 13.0, place.w);
        let fits = (place.h / OUTPUT_LINE) as usize;
        let last = self.shown.list.len().saturating_sub(fits);
        self.output_last = last;
        let first = self.output_top.unwrap_or(last).min(last);
        for (at, line) in self.shown.list.iter().skip(first).take(fits + 1).enumerate() {
            let spot = Rect::new(place.x, place.y + at as f32 * OUTPUT_LINE, place.w + 8.0, OUTPUT_LINE);
            c.label(&self.shown.text[line.clone()], spot, 13.0, look::now().text, false, false);
        }
    }

    /// Scrolls what a script wrote by lines.
    pub fn scroll_output(&mut self, by: isize) {
        let now = self.output_top.unwrap_or(self.output_last).min(self.output_last);
        let to = now.saturating_add_signed(by).min(self.output_last);
        self.output_top = (to < self.output_last).then_some(to);
    }

    fn file_preview(&mut self, c: &mut Canvas, state: &State, found: &Found, rect: Rect, now: i64) {
        let folder = found.path.rsplit_once('\\').map_or(found.path.as_str(), |parts| parts.0);
        let home = (!self.home.is_empty()).then(|| folder.strip_prefix(self.home.as_str())).flatten();
        let place = home.filter(|rest| rest.is_empty() || rest.starts_with('\\')).map(|rest| format!("~{rest}"));
        let known = self.file.take().filter(|file| file.0 == found.path);
        let kind = FileKind::of(&found.path, found.folder);
        let ending = clips::file_name(&found.path).rsplit_once('.').map(|parts| parts.1.to_uppercase());
        let name = match (kind, ending) {
            (FileKind::Folders, _) => "Folder".to_string(),
            (_, Some(ending)) if ending.chars().count() <= 8 => format!("{ending} file"),
            _ => "File".to_string(),
        };
        let mut facts = vec![("Where", place.unwrap_or_else(|| folder.to_string())), ("Type", name)];
        let clock = |time: i64| when(state.local(time), state.local(now / 1000));
        if let Some((_, more, _)) = &known {
            match more.size {
                Some(count) if found.folder => facts.push(("Holds", format!("{count} things"))),
                Some(size) => facts.push(("Size", bytes(size))),
                None => {}
            }
            if more.made > 0 {
                facts.push(("Made", clock(more.made)));
            }
        }
        let changed = known.as_ref().map_or(found.changed, |known| known.1.changed);
        if changed > 0 {
            facts.push(("Changed", clock(changed)));
        }
        let place = facts_box(c, &facts, rect);
        match known.as_ref().map(|known| &known.2) {
            Some(Look::Picture(still)) => c.image_fit(still, place, "fit"),
            Some(Look::Text(text)) => self.first_lines(c, text, place),
            _ => c.symbol(file_sign(kind), place, 64.0, if found.folder { folder_color() } else { look::now().faint }),
        }
        self.file = known;
    }

    fn form(&mut self, c: &mut Canvas, form: &Form, plan: &Plan, front: Rect) {
        c.label(&form.title, Rect::new(front.x + 20.0, front.y + 10.0, front.w - 40.0, 34.0), 16.0, look::now().text, true, false);
        for (at, (field, rect)) in form.fields.iter().zip(&plan.fields).enumerate() {
            let on = at == form.at;
            let above = Rect::new(rect.x + 2.0, rect.y - 21.0, rect.w - 4.0, 19.0);
            c.label(&field.label, above, 12.5, look::now().soft, false, false);
            c.fill(*rect, look::now().ground, 8.0);
            c.border(*rect, if on { look::now().soft } else { look::now().edge }, 1.0, 8.0);
            let place = inner(*rect);
            if !field.options.is_empty() {
                c.symbol('\u{E76B}', Rect::new(rect.x + 6.0, rect.y, 20.0, rect.h), 10.0, look::now().soft);
                c.symbol('\u{E76C}', Rect::new(rect.right() - 26.0, rect.y, 20.0, rect.h), 10.0, look::now().soft);
                c.label(field.line.text(), *rect, FORM_TEXT, look::now().text, false, true);
                continue;
            }
            let (caret, composing) = if on { (self.caret, self.composing.as_str()) } else { (false, "") };
            if field.secret {
                let mut dots = LineEdit::long(4_000);
                dots.set(&"\u{2022}".repeat(field.line.text().chars().count()));
                line_box(c, &dots, place, FORM_TEXT, field.hint, caret, "", 0.0);
                continue;
            }
            if !field.line.many() {
                line_box(c, &field.line, place, FORM_TEXT, field.hint, caret, composing, 0.0);
                continue;
            }
            let text = field.line.text();
            if text.is_empty() {
                c.label(field.hint, Rect::new(place.x, place.y, place.w, FORM_LINE), FORM_TEXT, look::now().faint, false, false);
            }
            self.area.wrap(c, text, FORM_TEXT, place.w);
            let shown = (place.h / FORM_LINE) as usize;
            let picked = field.line.selection();
            let caret_line = self.area.line_of(field.line.caret());
            c.clip(Rect::new(rect.x + 1.0, rect.y + 1.0, rect.w - 2.0, rect.h - 2.0));
            for (row, line) in self.area.list.iter().enumerate().skip(self.area_first).take(shown) {
                let y = place.y + (row - self.area_first) as f32 * FORM_LINE;
                let words = &text[line.clone()];
                let (from, to) = (picked.start.max(line.start), picked.end.min(line.end));
                if from < to {
                    let left = c.caret_x(words, FORM_TEXT, false, from - line.start);
                    let right = c.caret_x(words, FORM_TEXT, false, to - line.start);
                    let (left, right) = (left.min(right), left.max(right));
                    c.fill_rgba(Rect::new(place.x + left, y, right - left, FORM_LINE), look::now().shine, 0.24, 2.0);
                }
                c.label(words, Rect::new(place.x, y, place.w + 12.0, FORM_LINE), FORM_TEXT, look::now().text, false, false);
                if caret && row == caret_line {
                    let x = c.caret_x(words, FORM_TEXT, false, field.line.caret() - line.start);
                    c.fill(Rect::new(place.x + x, y + 1.0, 1.6, FORM_LINE - 2.0), look::now().text, 0.0);
                }
            }
            c.unclip();
        }
        for ((name, _), rect) in form.chips().iter().zip(&plan.chips) {
            c.border(*rect, look::now().edge, 1.0, 6.0);
            c.label(name, *rect, 12.0, look::now().soft, false, true);
        }
        let left = Rect::new(front.x + 20.0, plan.no.y, plan.no.x - front.x - 30.0, plan.no.h);
        c.label(&form.problem, left, 13.0, look::now().warn, true, false);
        for (name, rect, on) in [("Cancel", plan.no, false), (form.button(), plan.yes, true)] {
            c.fill(rect, if on { look::now().main } else { look::now().button }, 8.0);
            c.label(name, rect, 13.5, if on { look::now().on_main } else { look::now().text }, true, true);
        }
    }

    fn front(&mut self, c: &mut Canvas, state: &State, plan: &Plan, front: Rect, now: i64) {
        match &state.layer {
            Some(Layer::Actions(menu)) => {
                let found = State::menu_rows(menu);
                if found.is_empty() {
                    let empty = Rect::new(front.x, front.y + 6.0, front.w, MENU_ROW);
                    c.label("No actions", empty, 13.5, look::now().faint, false, true);
                }
                for (place, rect) in &plan.menu_rows {
                    let Some(act) = found.get(*place).map(|i| &menu.acts[*i]) else {
                        continue;
                    };
                    if *place == menu.picked {
                        c.fill_rgba(*rect, look::now().shine, 0.12, 7.0);
                    }
                    let end = if act.2.is_empty() {
                        rect.right() - 10.0
                    } else {
                        keycaps(c, &act.2.replace(' ', "+"), rect.right() - 8.0, *rect) - 8.0
                    };
                    let left = rect.x + 12.0;
                    c.label(&act.1, Rect::new(left, rect.y, end - left, rect.h), 13.5, look::now().text, false, false);
                }
                c.fill_rgba(Rect::new(front.x, plan.front_text.y, front.w, 1.0), look::now().shine, 0.1, 0.0);
                line_box(c, &menu.line, plan.front_text, 14.0, match menu.acts.first() {
                    _ if menu.top => "Search...",
                    Some((Act::GroupApp(_) | Act::With(_), _, _)) => "Search for apps...",
                    _ => "Search for actions...",
                }, self.caret, &self.composing, 0.0);
            }
            Some(Layer::Ask { question, yes, .. }) => {
                c.label(question, Rect::new(front.x + 18.0, front.y + 22.0, front.w - 36.0, 46.0), 16.0, look::now().text, true, true);
                for (name, rect, on) in [("No", plan.no, !yes), ("Yes", plan.yes, *yes)] {
                    c.fill(rect, if on { look::now().main } else { look::now().button }, 8.0);
                    c.label(name, rect, 14.5, if on { look::now().on_main } else { look::now().text }, true, true);
                }
            }
            Some(Layer::Alias { id, line, problem }) => {
                let title = format!("Alias for {}", state.title(id));
                c.label(&title, Rect::new(front.x + 18.0, front.y + 12.0, front.w - 36.0, 34.0), 15.0, look::now().text, true, false);
                c.fill(plan.front_text, look::now().ground, 8.0);
                c.border(plan.front_text, look::now().edge, 1.0, 8.0);
                let inner = Rect::new(plan.front_text.x + 12.0, plan.front_text.y, plan.front_text.w - 24.0, 44.0);
                line_box(c, line, inner, 14.0, "Short word, such as gc", self.caret, &self.composing, 0.0);
                let under = Rect::new(front.x + 18.0, front.bottom() - 46.0, front.w - 36.0, 34.0);
                if problem.is_empty() {
                    c.label("Enter saves it. Leave it empty for no alias.", under, 12.5, look::now().soft, false, false);
                } else {
                    c.label(problem, under, 13.0, look::now().warn, true, false);
                }
            }
            Some(Layer::Hotkey(recorder)) => recorder_box(c, state, recorder, front, now),
            Some(Layer::Form(form)) => self.form(c, form, plan, front),
            None => {}
        }
    }
}

/// Where the text stands in a box of the form.
fn inner(field: Rect) -> Rect {
    if field.h > 60.0 {
        Rect::new(field.x + 12.0, field.y + 8.0, field.w - 24.0, field.h - 16.0)
    } else {
        Rect::new(field.x + 12.0, field.y, field.w - 24.0, field.h)
    }
}

fn plan_form(plan: &mut Plan, form: &Form) {
    const BOX: f32 = 38.0;
    const STEP: f32 = 21.0 + BOX + 9.0;
    let snippet = matches!(form.what, FormFor::Snippet(_));
    let area = if snippet { (plan.height - 276.0).min(300.0) } else { 0.0 };
    let lines = if snippet { 1 } else { form.fields.len() };
    let chips = if form.chips().is_empty() { 0.0 } else { 34.0 };
    let more = if !snippet && form.fields.iter().any(|field| field.line.many()) { 102.0 } else { 0.0 };
    let tall = 46.0 + more + lines as f32 * STEP + if snippet { 21.0 + area + 9.0 } else { 0.0 } + chips + 56.0;
    let wide = if snippet { 620.0 } else { 480.0 };
    let tall = tall.min(plan.height - 12.0);
    let front = Rect::new((plan.width - wide) / 2.0, (plan.height - tall) / 2.0, wide, tall);
    let (left, room) = (front.x + 18.0, wide - 36.0);
    let mut y = front.y + 46.0 + 21.0;
    if snippet {
        let half = (room - 14.0) / 2.0;
        plan.fields.push(Rect::new(left, y, half, BOX));
        plan.fields.push(Rect::new(left + half + 14.0, y, half, BOX));
        y += STEP;
        plan.fields.push(Rect::new(left, y, room, area));
        y += area + 9.0;
    } else {
        let space = front.bottom() - 56.0 - chips - front.y - 46.0 - more;
        let step = STEP.min(space / lines as f32);
        for field in &form.fields {
            let more = if field.line.many() { more } else { 0.0 };
            plan.fields.push(Rect::new(left, y, room, BOX.min(step - 23.0) + more));
            y += step + more;
        }
        y -= 21.0;
    }
    let count = form.chips().len() as f32;
    for at in 0..form.chips().len() {
        plan.chips.push(Rect::new(left + at as f32 * 96.0, y + 2.0, 90.0f32.min(room / count - 6.0), 26.0));
    }
    plan.yes = Rect::new(front.right() - 18.0 - 104.0, front.bottom() - 50.0, 104.0, 34.0);
    plan.no = Rect::new(plan.yes.x - 114.0, plan.yes.y, 104.0, 34.0);
    plan.front = Some(front);
}

/// Names and values at the bottom of a preview.
pub fn facts_box(c: &mut Canvas, facts: &[(&str, String)], rect: Rect) -> Rect {
    let top = rect.bottom() - facts.len() as f32 * FACT - 8.0;
    c.fill(Rect::new(rect.x, top - 6.0, rect.w, 1.0), look::now().line, 0.0);
    for (at, (name, value)) in facts.iter().enumerate() {
        let line = Rect::new(rect.x + 16.0, top + at as f32 * FACT, rect.w - 32.0, FACT);
        c.label(name, line, 12.5, look::now().soft, false, false);
        let room = line.w - 110.0;
        let wide = (c.text_width(value, 12.5, false) + 2.0).min(room);
        c.label(value, Rect::new(line.right() - wide, line.y, wide, line.h), 12.5, look::now().text, false, false);
    }
    Rect::new(rect.x + 16.0, rect.y + 12.0, rect.w - 32.0, top - rect.y - 28.0)
}

fn holds(group: &Group) -> String {
    let count = |number: usize, one: &str| format!("{number} {one}{}", if number == 1 { "" } else { "s" });
    format!("{}, {}", count(group.apps.len(), "app"), count(group.sites.len(), "site"))
}

fn folder_color() -> u32 {
    if look::now().light { 0xA87708 } else { 0xE8C26A }
}

fn file_sign(kind: FileKind) -> char {
    match kind {
        FileKind::Folders => '\u{E8B7}',
        FileKind::Images => '\u{E8B9}',
        FileKind::Videos => '\u{E714}',
        FileKind::Audio => '\u{E8D6}',
        FileKind::Archives => '\u{F012}',
        FileKind::Documents => '\u{E8A5}',
        FileKind::All => '\u{E7C3}',
    }
}

/// The part of the display a window command fills, from 0 to 1.
fn window_part(id: &str) -> Option<Rect> {
    let work = Area { x: 0, y: 0, w: 1600, h: 1200 };
    let small = Area { x: 40, y: 40, w: 700, h: 500 };
    let other = Area { x: 90, y: 200, w: 300, h: 800 };
    let one = target(id, small, work, 0, 0)?;
    (target(id, other, work, 0, 0) == Some(one)).then(|| {
        Rect::new(one.x as f32 / 1600.0, one.y as f32 / 1200.0, one.w as f32 / 1600.0, one.h as f32 / 1200.0)
    })
}

fn clip_sign(kind: ClipKind) -> char {
    match kind {
        ClipKind::Text => '\u{E8A5}',
        ClipKind::Image => '\u{E8B9}',
        ClipKind::Files => '\u{E8B7}',
        ClipKind::Link => '\u{E71B}',
        ClipKind::Color => '\u{E790}',
    }
}

fn bytes(size: u64) -> String {
    if size >= 1024 * 1024 {
        format!("{:.1} MB", size as f64 / 1_048_576.0)
    } else {
        format!("{} KB", size.div_ceil(1024))
    }
}

/// "Today, 14:05" or "3 Dec 2026, 14:05".
fn when(then: i64, now: i64) -> String {
    let (day, rest) = (then.div_euclid(86_400), then.rem_euclid(86_400));
    let time = format!("{:02}:{:02}", rest / 3600, rest / 60 % 60);
    match clips::age(then, now) {
        near @ ("Today" | "Yesterday") => format!("{near}, {time}"),
        _ => {
            let z = day + 719_468;
            let era = z.div_euclid(146_097);
            let doe = z.rem_euclid(146_097);
            let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let (date, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
            let year = yoe + era * 400 + i64::from(month <= 2);
            const NAMES: [&str; 12] =
                ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            format!("{date} {} {year}, {time}", NAMES[month as usize - 1])
        }
    }
}

fn recorder_box(c: &mut Canvas, state: &State, recorder: &Recorder, front: Rect, now: i64) {
    let title = format!("Hotkey for {}", state.title(&recorder.id));
    c.label(&title, Rect::new(front.x + 18.0, front.y + 12.0, front.w - 36.0, 34.0), 15.0, look::now().text, true, false);
    let place = Rect::new(front.x + 18.0, front.y + 54.0, front.w - 36.0, 58.0);
    c.fill(place, look::now().ground, 8.0);
    c.border(place, if recorder.problem.is_empty() { look::now().edge } else { look::now().warn }, 1.0, 8.0);
    if recorder.held.is_empty() {
        c.label("Press the keys", place, 15.0, look::now().soft, false, true);
    } else {
        c.label(&recorder.held.replace('+', "  +  "), place, 18.0, look::now().text, true, true);
    }
    if recorder.key.is_some() {
        let part = ((now - recorder.since) as f32 / SAVE_HOTKEY as f32).clamp(0.0, 1.0);
        c.fill(Rect::new(place.x + 8.0, place.bottom() - 5.0, (place.w - 16.0) * part, 2.0), look::now().main, 1.0);
    }
    let under = Rect::new(front.x + 18.0, front.bottom() - 50.0, front.w - 36.0, 34.0);
    if recorder.problem.is_empty() {
        c.label("Backspace takes the hotkey away.", under, 12.5, look::now().soft, false, false);
    } else {
        c.label(&recorder.problem, under, 13.0, look::now().warn, true, false);
    }
}

/// Text that gets smaller until it fits on one line.
fn fitted(c: &mut Canvas, text: &str, rect: Rect, size: f32, rgb: u32) {
    let wide = c.text_width(text, size, true);
    let size = if wide > rect.w { (size * rect.w / wide).max(12.0) } else { size };
    c.label(text, Rect::new(rect.x, rect.y + rect.h / 2.0 - 16.0, rect.w, 32.0), size, rgb, true, true);
}

/// A key or alias in a small frame that ends at `end`.
fn cap(c: &mut Canvas, text: &str, end: f32, row: Rect) -> f32 {
    let enter = text == "Enter";
    let wide = if enter { 24.0 } else { (c.text_width(text, 11.0, true) + 12.0).max(22.0) };
    let rect = Rect::new(end - wide, row.y + (row.h - 21.0) / 2.0, wide, 21.0);
    c.border(rect, look::now().edge, 1.0, 5.0);
    if enter {
        c.symbol('\u{E751}', rect, 11.0, look::now().soft);
    } else {
        c.label(text, rect, 11.0, look::now().soft, true, true);
    }
    rect.x
}

fn keycaps(c: &mut Canvas, keys: &str, end: f32, row: Rect) -> f32 {
    let mut end = end;
    for key in keys.split('+').rev() {
        end = cap(c, key, end, row) - 4.0;
    }
    end + 4.0
}

/// A line of text with caret and selection.
#[allow(clippy::too_many_arguments)]
fn line_box(
    c: &mut Canvas,
    line: &LineEdit,
    rect: Rect,
    size: f32,
    hint: &str,
    caret: bool,
    composing: &str,
    shift: f32,
) -> f32 {
    let (text, at) = if composing.is_empty() {
        (line.text().to_string(), line.caret())
    } else {
        let mut text = line.text().to_string();
        let range = line.selection();
        text.replace_range(range.clone(), composing);
        (text, range.start + composing.len())
    };
    let x = c.caret_x(&text, size, false, at);
    let shift = shift.min(x).max(x - rect.w + 4.0).max(0.0);
    let tall = size * 1.5;
    let y = rect.y + (rect.h - tall) / 2.0;
    c.clip(Rect::new(rect.x - 1.0, rect.y, rect.w + 2.0, rect.h));
    if text.is_empty() {
        c.label(hint, rect, size, look::now().faint, false, false);
    } else {
        let range = line.selection();
        if composing.is_empty() && !range.is_empty() {
            let from = c.caret_x(&text, size, false, range.start);
            let to = c.caret_x(&text, size, false, range.end);
            let (from, to) = (from.min(to), from.max(to));
            c.fill_rgba(Rect::new(rect.x + from - shift, y, to - from, tall), look::now().shine, 0.24, 3.0);
        }
        let wide = c.text_width(&text, size, false) + 40.0;
        c.label(&text, Rect::new(rect.x - shift, rect.y, wide, rect.h), size, look::now().text, false, false);
    }
    if caret {
        c.fill(Rect::new(rect.x + x - shift, y, 1.6, tall), look::now().text, 0.0);
    }
    c.unclip();
    shift
}

fn kind_name(item: &Item) -> &'static str {
    match item.kind {
        ItemKind::App => "Application",
        ItemKind::Command | ItemKind::Rutova => "Command",
        ItemKind::Setting => "Setting",
        ItemKind::Web => "Web",
        ItemKind::Tool => "Command",
        ItemKind::Snippet => "Snippet",
        ItemKind::Link => "Quicklink",
        ItemKind::Window => "Command",
    }
}

/// What a command belongs to.
fn group(item: &Item) -> &'static str {
    match item.kind {
        ItemKind::App => "App",
        ItemKind::Rutova => "Rutova",
        ItemKind::Setting => "Setting",
        ItemKind::Web => "Web",
        ItemKind::Link => "Quicklinks",
        ItemKind::Snippet => "Snippets",
        ItemKind::Window => "Window",
        ItemKind::Tool => match item.id.split_once(':').map_or("", |parts| parts.1) {
            "clips" => "Clipboard",
            "weather" => "Weather",
            "translate" => "Translate",
            "schedule" | "calendar" => "Calendar",
            "cards" => "Widgets",
            "emoji" => "Emoji",
            "files" | "shots" => "Files",
            "size" | "layout" => "Window",
            "link" | "links" => "Quicklinks",
            _ if item.id.starts_with("notes:") || item.id == "page:notes" => "Notes",
            _ if item.id.starts_with("focus:") || matches!(item.id.as_str(), "page:groups" | "new:group") => "Focus",
            _ if item.id.starts_with("script") || item.id == "new:script" => "Scripts",
            _ => "Snippets",
        },
        ItemKind::Command => match item.id.trim_start_matches("cmd:") {
            "show-desktop" | "dark-mode" => "Windows",
            "open-bin" | "empty-bin" | "hidden-files" => "Files",
            "quit-all" | "quit-others" | "restart-front" => "Apps",
            "play-pause" | "next-track" | "previous-track" => "Sound",
            id if id.starts_with("mute") || id.starts_with("volume") => "Sound",
            _ => "Power",
        },
    }
}

/// Two shades of an icon tile, and the colour of the sign on it.
fn tile(group: &str) -> (u32, u32, u32) {
    match group {
        "Power" => (0xF0585C, 0xC4343A, 0xFFFFFF),
        "Sound" => (0xFA8A35, 0xDB5E0E, 0xFFFFFF),
        "Windows" => (0xA264DA, 0x7A3FB4, 0xFFFFFF),
        "Files" => (0x3DB87C, 0x23875A, 0xFFFFFF),
        "Apps" => (0xEE5594, 0xC42C6C, 0xFFFFFF),
        "Web" => (0x25AFD6, 0x0E7FA6, 0xFFFFFF),
        "Clipboard" => (0xF0585C, 0xC4343A, 0xFFFFFF),
        "Snippets" => (0xF2A33A, 0xD07F14, 0xFFFFFF),
        "Quicklinks" => (0x25AFD6, 0x0E7FA6, 0xFFFFFF),
        "Window" => (0x6C8CF5, 0x4463CC, 0xFFFFFF),
        "Weather" => (0x4DA3F0, 0x2577C8, 0xFFFFFF),
        "Translate" => (0x3DB8A8, 0x1F8A7C, 0xFFFFFF),
        "Calendar" => (0xF0585C, 0xC4343A, 0xFFFFFF),
        "Widgets" => (0xA264DA, 0x7A3FB4, 0xFFFFFF),
        "Notes" => (0xF2BE3A, 0xD59A12, 0xFFFFFF),
        "Focus" => (0x8A6CF0, 0x6343CC, 0xFFFFFF),
        "Scripts" => (0x4A4F57, 0x2B2F36, 0xFFFFFF),
        "Emoji" => (0xF7C948, 0xDFA31C, 0x3A2A00),
        "Rutova" => (0xFFFFFF, 0xD2D2D2, 0x1C1C1C),
        _ => (0x767676, 0x555555, 0xFFFFFF),
    }
}

/// The Windows symbol of an item without a picture.
fn sign(item: &Item) -> char {
    let id = item.id.as_str();
    match id {
        "page:files" => '\u{E8B7}',
        "page:weather" => '\u{E706}',
        "page:translate" => '\u{F2B7}',
        "page:schedule" => '\u{E787}',
        "new:calendar" => '\u{E710}',
        "page:cards" => '\u{F246}',
        "page:shots" => '\u{E91B}',
        "notes:new" | "new:group" | "new:script" => '\u{E710}',
        "notes:toggle" | "page:notes" => NOTE_SIGN,
        "focus:pause" => '\u{E769}',
        "focus:resume" => '\u{E768}',
        "focus:finish" => '\u{E73E}',
        "scripts:open" => '\u{E8B7}',
        _ if id.starts_with("focus:") || id == "page:groups" => FOCUS_SIGN,
        _ if id.starts_with("script:") => '\u{E756}',
        "new:size" => '\u{E740}',
        "new:layout" => '\u{E8A9}',
        "win:minimize" => '\u{E921}',
        "win:full-screen" => '\u{E740}',
        "win:restore" => '\u{E7A7}',
        "win:larger" => '\u{E710}',
        "win:smaller" => '\u{E738}',
        "win:move-left" | "win:previous-window" => '\u{E72B}',
        "win:move-right" | "win:next-window" => '\u{E72A}',
        "win:move-up" => '\u{E74A}',
        "win:move-down" => '\u{E74B}',
        "win:next-display" | "win:previous-display" => '\u{E7F4}',
        "win:new-desktop" => '\u{E710}',
        "win:close-desktop" => '\u{E711}',
        "win:next-desktop" | "win:previous-desktop" => '\u{E7C4}',
        _ if item.kind == ItemKind::Window => '\u{E737}',
        "cmd:lock" | "ms-settings:lockscreen" => '\u{E72E}',
        "cmd:sleep" | "cmd:hibernate" | "cmd:dark-mode" | "ms-settings:nightlight" => '\u{E708}',
        "cmd:sleep-displays" | "cmd:show-desktop" | "ms-settings:display" => '\u{E7F4}',
        "cmd:restart" | "cmd:restart-front" | "ms-settings:windowsupdate" => '\u{E72C}',
        "cmd:shut-down" | "ms-settings:powersleep" => '\u{E7E8}',
        "cmd:log-out" => '\u{F3B1}',
        "cmd:screen-saver" | "rutova:next" | "rutova:previous" => '\u{E8B9}',
        "cmd:play-pause" | "rutova:pause" => '\u{E768}',
        "cmd:next-track" => '\u{E893}',
        "cmd:previous-track" => '\u{E892}',
        "cmd:mute" | "cmd:volume-0" | "rutova:mute" => '\u{E74F}',
        "cmd:mute-microphone" => '\u{E720}',
        "cmd:open-bin" | "cmd:empty-bin" => '\u{E74D}',
        "cmd:hidden-files" => '\u{E890}',
        "cmd:quit-all" | "cmd:quit-others" => '\u{E711}',
        "rutova:wheel" => '\u{E80A}',
        "rutova:open" => '\u{E8A7}',
        "ms-settings:bluetooth" => '\u{E702}',
        "ms-settings:printers" => '\u{E749}',
        "ms-settings:mousetouchpad" => '\u{E962}',
        "ms-settings:typing" => '\u{E765}',
        "ms-settings:network-wifi" => '\u{E701}',
        "ms-settings:network-status" | "ms-settings:network-vpn" => '\u{E774}',
        "ms-settings:network-airplanemode" => '\u{E709}',
        "ms-settings:personalization" | "ms-settings:colors" => '\u{E771}',
        "ms-settings:dateandtime" => '\u{E823}',
        "ms-settings:fonts" => '\u{E8D2}',
        "ms-settings:about" => '\u{E946}',
        "ms-settings:yourinfo" | "ms-settings:signinoptions" => '\u{E77B}',
        "ms-settings:gaming-gamebar" => '\u{E7FC}',
        "ms-settings:easeofaccess" => '\u{E776}',
        "page:clips" => '\u{E77F}',
        "page:emoji" => '\u{E76E}',
        "new:snippet" | "new:link" => '\u{E710}',
        "import:snippets" | "import:links" => '\u{E896}',
        "export:snippets" | "export:links" => '\u{E898}',
        _ if id.starts_with("snippet:") || id == "page:snippets" => '\u{E70B}',
        _ if id.starts_with("link:") || id == "page:links" => '\u{E71B}',
        _ if id.starts_with("cmd:volume") || id == "ms-settings:sound" => '\u{E767}',
        _ if item.kind == ItemKind::App => '\u{ECAA}',
        _ => '\u{E713}',
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::Fixed;
    use crate::state::Key;
    use rutova_core::search::commands;

    fn ready() -> (State, View) {
        let mut state = State { items: commands::items(true), ..Default::default() };
        state.open(0, &Fixed);
        (state, View::default())
    }

    #[test]
    fn the_picked_row_is_always_on_the_panel() {
        let (mut state, mut view) = ready();
        state.type_text("e", 0, &Fixed);
        for step in 0..150 {
            state.key(if step < 90 { Key::Down } else { Key::Up }, 0, &Fixed);
            view.follow(&state);
            let plan = view.plan(&state);
            let row = plan.rows.iter().find(|row| row.0 == state.picked).expect("picked row is drawn").1;
            assert!(row.y >= plan.list.y - 0.1 && row.bottom() <= plan.list.bottom() + 0.1, "{row:?}");
        }
        view.scroll_by(&state, 1e9);
        view.scroll_by(&state, -1e9);
        assert_eq!(view.scroll, 0.0);
    }

    #[test]
    fn the_menu_stays_inside_and_its_rows_can_be_clicked() {
        for large in [false, true] {
            let (mut state, mut view) = ready();
            state.settings.large = large;
            state.key(Key::Actions, 0, &Fixed);
            for _ in 0..12 {
                view.follow(&state);
                let plan = view.plan(&state);
                let front = plan.front.unwrap();
                assert!(front.y > 0.0 && front.right() < plan.width && front.bottom() < plan.height);
                let Some(Layer::Actions(menu)) = &state.layer else { panic!() };
                let row = plan.menu_rows.iter().find(|row| row.0 == menu.picked).unwrap().1;
                assert_eq!(view.hit(&state, row.x + 5.0, row.y + 5.0), Some(Spot::MenuRow(menu.picked)));
                state.key(Key::Down, 0, &Fixed);
            }
            assert_eq!(view.hit(&state, 30.0, 30.0), None);
        }
    }

    #[test]
    fn a_changed_paragraph_is_wrapped_like_the_whole_text() {
        let mut c = Canvas::default();
        let long = "many words that do not fit on one line ".repeat(4);
        let texts = [
            String::new(),
            format!("one\n{long}\nthree\n\nفive 👨‍👩‍👧"),
            format!("one\n{long}x\nthree\n\nفive 👨‍👩‍👧"),
            format!("one\n{long}x\nthree\n{long}\nفive 👨‍👩‍👧"),
            format!("\none\n{long}x\nthree\n{long}\nفive 👨‍👩‍👧\n"),
            format!("{long}\nفive 👨‍👩‍👧\n"),
            "\n\n\n".into(),
            "\n\n".into(),
            "\n\n\n\n".into(),
            "aa\naa\naa".into(),
            "aa\naa".into(),
            long.replace(' ', ""),
            String::new(),
        ];
        let mut lines = Lines::default();
        for text in &texts {
            lines.wrap(&mut c, text, 13.5, 200.0);
            let mut whole = Lines::default();
            whole.wrap(&mut c, text, 13.5, 200.0);
            assert_eq!(lines.list, whole.list, "{text:?}");
            for place in [0, text.len()] {
                assert!(whole.list[whole.line_of(place)].end >= place || whole.list.len() == 1);
            }
        }
    }

    #[test]
    fn a_question_has_two_buttons_apart_from_each_other() {
        let (mut state, view) = ready();
        state.go(crate::state::Go::Open("cmd:shut-down".into()), 0, &Fixed);
        let plan = view.plan(&state);
        assert!(plan.no.right() < plan.yes.x);
        assert_eq!(view.hit(&state, plan.no.x + 4.0, plan.no.y + 4.0), Some(Spot::No));
        assert_eq!(view.hit(&state, plan.yes.x + 4.0, plan.yes.y + 4.0), Some(Spot::Yes));
    }
}
