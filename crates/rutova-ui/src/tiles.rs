//! The parts every page is made of:

use rutova_core::widgets::WIDGET_ACCENT_PRESETS;
use rutova_draw::{Canvas, Rect};

use crate::layout::*;
use crate::motion::mix;
use crate::render::Component;

pub(crate) const TILE: u32 = 0x414145;
pub(crate) const TILE_LIT: u32 = 0x525257;
const TILE_OFF: u32 = 0x343438;
pub(crate) const CARD: u32 = 0x1C1C1F;
pub(crate) const HOLLOW: u32 = 0x121214;
pub(crate) const WHITE: u32 = 0xFFFFFF;
const WHITE_DIM: u32 = 0xE2E2E4;
pub(crate) const INK: u32 = 0x111113;
pub(crate) const QUIET: u32 = 0xC2C2C6;
const QUIET_INK: u32 = 0x505055;
const OFF_TEXT: u32 = 0x98989D;

/// Corners follow the height, so a small button is not a pill and a large one not a box.
pub fn round(h: f32) -> f32 {
    (h * 0.34).clamp(11.0, 22.0)
}

/// Windows' own symbols.
mod sign {
    pub const ADD: char = '\u{E710}';
    pub const REMOVE: char = '\u{E738}';
    pub const CLOSE: char = '\u{E711}';
    pub const CHECK: char = '\u{E73E}';
    pub const ADJUST: char = '\u{E9E9}';
    pub const BIN: char = '\u{E74D}';
    pub const EDIT: char = '\u{E70F}';
    pub const PLAY: char = '\u{E768}';
    pub const PAUSE: char = '\u{E769}';
    pub const UNDO: char = '\u{E7A7}';
    pub const REFRESH: char = '\u{E72C}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const OPEN: char = '\u{E8A7}';
    pub const SOUND: char = '\u{E767}';
    pub const MUTE: char = '\u{E74F}';
    pub const FULL: char = '\u{E740}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const SEARCH: char = '\u{E721}';
    pub const LOCK: char = '\u{E72E}';
    pub const SUN: char = '\u{E706}';
    pub const MOON: char = '\u{E708}';
    pub const BAR: char = '\u{E90E}';
    pub const SCREEN: char = '\u{E7F4}';
    pub const DOWN: char = '\u{E70D}';
}

/// What a tile says besides its own text.
struct Face {
    sign: char,
    name: &'static str,
    /// The second line:
    note: &'static str,
    /// The setting hides something, and the switch shows whether it is there.
    hides: bool,
}

fn face(id: i32) -> Option<Face> {
    let (sign, name, note) = match id {
        400 => (sign::BAR, "Taskbar", ""),
        416 => ('\u{E7C4}', "Floating", ""),
        417 => ('\u{E738}', "Top line", ""),
        420 => (sign::FULL, "Solid", "If maximized"),
        425 => ('\u{E823}', "Clock seconds", ""),
        426 => ('\u{E962}', "Middle click", "Closes apps"),
        TOP_BAR_ON => ('\u{E90E}', "Top bar", ""),
        581 => ('\u{E80A}', "Logo", ""),
        582 => ('\u{E8D2}', "App name", ""),
        583 => ('\u{E700}', "Menus", ""),
        596 => ('\u{E787}', "Date", ""),
        584 => ('\u{E83F}', "Battery", ""),
        585 => ('\u{E701}', "Wi-Fi", ""),
        593 => (sign::SOUND, "Sound", ""),
        594 => (sign::SEARCH, "Search", ""),
        595 => ('\u{E9E9}', "Controls", ""),
        597 => ('\u{E823}', "Seconds", ""),
        598 => ('\u{E8E3}', "Center clock", ""),
        599 => ('\u{E7F4}', "All screens", ""),
        462 => ('\u{E8A9}', "Start menu", ""),
        473 => ('\u{E823}', "Recommended", ""),
        474 => ('\u{E71D}', "All apps", ""),
        475 => (sign::SEARCH, "Search", ""),
        476 => (sign::BAR, "Bottom bar", ""),
        481 => ('\u{E9D9}', "PC stats", "Click one for its apps"),
        484 => ('\u{E950}', "CPU", ""),
        485 => ('\u{E964}', "Memory", ""),
        486 => (sign::SCREEN, "Graphics", ""),
        487 => ('\u{E774}', "Network", ""),
        488 => ('\u{EDA2}', "Disk", ""),
        497 => ('\u{E73F}', "Compact", ""),
        498 => ('\u{E76B}', "Leave room", "On the left"),
        430 => ('\u{F16A}', "App wheel", ""),
        435 => ('\u{E7C9}', "Flick", "Opens apps"),
        436 => ('\u{E8A0}', "Button", "Drag to move"),
        452 => ('\u{E7C4}', "Hide", "If covered"),
        453 => ('\u{E7FC}', "Hide", "In games"),
        500 => ('\u{ECA5}', "Show widgets", ""),
        516 => (sign::LOCK, "Lock in place", ""),
        147 => ('\u{E7E8}', "Start with Windows", ""),
        280 => (sign::KEYBOARD, "Keyboard shortcuts", ""),
        SEARCH_ON => (sign::SEARCH, "Search bar", ""),
        SEARCH_ONLINE => ('\u{E774}', "Online answers", "Weather, money, shares and translations"),
        SEARCH_SOUND => ('\u{EA8F}', "Sound", "At the end"),
        PHOTO_ENHANCE => ('\u{E790}', "Enhance picture", ""),
        MUSIC_MOVES => ('\u{E8D6}', "Move with music", "The wallpaper follows the beat"),
        260 => (sign::MUTE, "Mute", ""),
        263 => (sign::SOUND, "Mute", "On other sound"),
        264 => (sign::FULL, "Mute", "In full screen"),
        160 => ('\u{E8B1}', "Shuffle", ""),
        161 => ('\u{E8EE}', "Repeat", ""),
        _ => return None,
    };
    Some(Face { sign, name, note, hides: matches!(id, 417 | 473..=476) })
}

/// Name of a setting whose tile shows its value:
pub fn setting_name(id: i32) -> &'static str {
    match id {
        114 => "A game or video fills the screen",
        115 => "You use another app",
        116 => "Windows cover the desktop",
        117 => "Battery saver is on",
        146 => "How hard your PC works",
        286 => "Shortcut keys, with P, M, left or right",
        282 => "Change the wallpaper by itself",
        285 => "Day starts at",
        289 => "Night starts at",
        283 => "Day wallpaper",
        284 => "Night wallpaper",
        190 => "Make a lighter copy of a video",
        148 => "Playlist",
        158 => "Change wallpaper",
        437 => "Animation",
        447 => "Open it with",
        528 => "Text",
        529 => "Move to",
        UPDATE_CHECK => concat!("Rutova ", env!("CARGO_PKG_VERSION")),
        APP_FOLDER => "App folder",
        SETTINGS_FOLDER => "Settings folder",
        COPIES_FOLDER => "Lighter copies folder",
        SEARCH_SHORTCUT => "Shortcut",
        SEARCH_ENGINE => "Web search",
        SEARCH_THEME => "Colours",
        SEARCH_KEEP => "Clipboard history",
        SEARCH_GAP => "Space between windows",
        SEARCH_HYPER => "Hyper key",
        SEARCH_HYPER_KEYS => "Hyper key presses",
        SEARCH_HYPER_TAP => "Hyper key alone",
        SEARCH_SCRIPTS => "Scripts",
        SEARCH_SNOOZE => "Snooze a focus for",
        _ => "",
    }
}

/// Symbol in front of a button's text, or above it on a tall one.
fn action_sign(id: i32, label: &str) -> Option<char> {
    Some(match id {
        100 | 150 | 154 | 509 => sign::ADD,
        101 | DESKTOP_APPLY_BUTTON => sign::CHECK,
        UPDATE_BUTTON => sign::DOWN,
        ADJUST_BUTTON if label == "Done" => sign::CLOSE,
        ADJUST_BUTTON => sign::ADJUST,
        102 if label.starts_with("Pause") => sign::PAUSE,
        102 | 162 | 171 | 172 => sign::PLAY,
        103 | DESKTOP_UNDO_BUTTON => sign::UNDO,
        151 => sign::EDIT,
        152 | 173 => sign::BIN,
        155 => sign::REMOVE,
        156 => '\u{E70E}',
        157 => sign::DOWN,
        163 => '\u{E892}',
        164 => '\u{E893}',
        165 => sign::SEARCH,
        166 => '\u{E8C8}',
        170 => sign::CLOSE,
        174 | SEARCH_SCRIPTS => sign::FOLDER,
        283 => sign::SUN,
        284 => sign::MOON,
        431 => sign::OPEN,
        SEARCH_CHANGE | 456 => sign::EDIT,
        SEARCH_NO_SCRIPTS => sign::BIN,
        _ => return None,
    })
}

/// Buttons that are only a symbol.
fn bare_sign(v: &Component) -> Option<char> {
    Some(match v.id {
        175 => sign::REFRESH,
        142 if v.selected => '\u{E735}',
        142 => '\u{E734}',
        143 if v.selected => '\u{E841}',
        143 => '\u{E718}',
        144 => '\u{E76B}',
        145 => '\u{E76C}',
        111 => sign::BIN,
        290 | 291 => sign::CLOSE,
        ZOOM_OUT_BUTTON => sign::REMOVE,
        ZOOM_IN_BUTTON => sign::ADD,
        _ => return None,
    })
}

fn page_sign(page: i32) -> char {
    match page {
        PAGE_WALLPAPER => '\u{E91B}',
        PAGE_DESKTOP => sign::SCREEN,
        PAGE_WIDGETS => '\u{F246}',
        PAGE_SEARCH => sign::SEARCH,
        PAGE_PLAYLISTS => '\u{E8FD}',
        _ => '\u{E713}',
    }
}

pub fn is_tab(id: i32) -> bool {
    (INSPECTOR_TAB_BASE..INSPECTOR_TAB_BASE + 4).contains(&id)
        || matches!(id, 460 | 461 | 480 | DESKTOP_WHEEL_TAB_BUTTON)
        || (SETTINGS_TAB_BASE..WIDGETS_TAB_BASE + 2).contains(&id)
        || (SEARCH_TAB_BASE..SEARCH_TAB_BASE + 2).contains(&id)
        || (196..=198).contains(&id)
}

pub fn is_style(id: i32) -> bool {
    (402..=406).contains(&id) || TOP_BAR_SHAPES.contains(&id) || (465..=467).contains(&id) || matches!(id, TASKBAR_CUSTOM | START_CUSTOM)
}

/// Text colours on a tile:
#[derive(Clone, Copy)]
struct Inks(u32, u32);

fn inks(v: &Component, on: f32) -> Inks {
    if v.enabled {
        Inks(mix(WHITE, INK, on), mix(QUIET, QUIET_INK, on))
    } else {
        Inks(OFF_TEXT, OFF_TEXT)
    }
}

/// The tile itself.
fn plate(c: &mut Canvas, r: Rect, v: &Component, on: f32) -> Rect {
    let give = 1.5 * v.press_t;
    let r = Rect::new(r.x + give, r.y + give, r.w - 2.0 * give, r.h - 2.0 * give);
    let fill = if v.enabled {
        mix(mix(TILE, TILE_LIT, v.hover_t), mix(WHITE, WHITE_DIM, v.hover_t), on)
    } else {
        TILE_OFF
    };
    c.fill(r, fill, round(r.h));
    ring(c, r, v, on);
    r
}

/// Shows where the keyboard is, inside the tile so that neighbours never cover it.
fn ring(c: &mut Canvas, r: Rect, v: &Component, on: f32) {
    if v.focus {
        let inside = Rect::new(r.x + 3.0, r.y + 3.0, r.w - 6.0, r.h - 6.0);
        c.border(inside, mix(WHITE, INK, on), 1.6, (round(r.h) - 3.0).max(4.0));
    }
}

pub fn button(c: &mut Canvas, r: Rect, v: &Component) {
    if (180..180 + PAGE_COUNT).contains(&v.id) {
        return page_button(c, r, v);
    }
    if is_tab(v.id) {
        return tab(c, r, v);
    }
    if is_style(v.id) {
        return style(c, r, v);
    }
    if is_screen(v.id) {
        return screen(c, r, v);
    }
    if (522..=527).contains(&v.id) {
        return colour(c, r, v);
    }
    if (503..=507).contains(&v.id) || v.id == 539 || v.id == 545 {
        return category(c, r, v);
    }
    let on = if (v.primary && v.enabled) || v.id == UPDATE_BUTTON {
        1.0
    } else if face(v.id).is_some() {
        0.0
    } else {
        v.on_t
    };
    let r = plate(c, r, v, on);
    let ink = inks(v, on);
    if let Some(sign) = bare_sign(v) {
        c.symbol(sign, r, 15.0, ink.0);
        return;
    }
    if (245..=247).contains(&v.id) || v.id == 254 {
        fit_picture(c, r, &v.label, ink.0);
        c.label(&v.label, Rect::new(r.x, r.bottom() - 27.0, r.w, 20.0), 10.5, ink.0, v.selected, true);
        return;
    }
    if let Some(face) = face(v.id) {
        let shown = if face.hides { 1.0 - v.on_t } else { v.on_t };
        if r.h >= 66.0 {
            tall(c, r, Some(face.sign), face.name, face.note, ink);
            switch(c, r.right() - SWITCH_W - 11.0, r.y + if r.h < 80.0 { 9.0 } else { 13.0 }, shown, v.enabled);
            return;
        }
        let x = if r.w < 170.0 { 12.0 } else { 38.0 };
        if x > 30.0 {
            c.symbol(face.sign, Rect::new(r.x + 12.0, r.y, 18.0, r.h), 15.0, ink.0);
        }
        c.label(face.name, Rect::new(r.x + x, r.y, r.w - x - SWITCH_W - 14.0, r.h), 11.0, ink.0, true, false);
        switch(c, r.right() - SWITCH_W - 9.0, r.y + (r.h - SWITCH_H) / 2.0, shown, v.enabled);
        return;
    }
    let name = setting_name(v.id);
    let sign = action_sign(v.id, &v.label);
    if !name.is_empty() {
        if r.h >= 90.0 {
            return tall(c, r, sign, name, &v.label, ink);
        }
        let mut end = 14.0;
        if v.id == UPDATE_CHECK {
            c.symbol('\u{E895}', Rect::new(r.right() - 44.0, r.y, 24.0, r.h), 19.0, ink.0);
            end = 50.0;
        } else if (APP_FOLDER..=COPIES_FOLDER).contains(&v.id) {
            c.symbol(sign::FOLDER, Rect::new(r.right() - 44.0, r.y, 24.0, r.h), 19.0, ink.0);
            end = 50.0;
        }
        return value(c, r, name, &v.label, end, ink);
    }
    if r.h >= 66.0 {
        let short = match v.id {
            100 => "Add",
            101 => "Apply",
            _ => &v.label,
        };
        return tall(c, r, sign, short, "", ink);
    }
    let size = if r.w < 80.0 { 10.5 } else { 11.5 };
    let bold = v.primary || v.selected || v.id == UPDATE_BUTTON;
    let text_w = c.text_width(&v.label, size, bold);
    if let Some(sign) = sign.filter(|_| text_w + 50.0 <= r.w) {
        let x = r.x + (r.w - text_w - 24.0) / 2.0;
        c.symbol(sign, Rect::new(x, r.y, 16.0, r.h), 14.0, ink.0);
        c.label(&v.label, Rect::new(x + 24.0, r.y, r.right() - x - 26.0, r.h), size, ink.0, bold, false);
    } else {
        c.label(&v.label, Rect::new(r.x + 6.0, r.y, r.w - 12.0, r.h), size, ink.0, bold, true);
    }
}

const SWITCH_W: f32 = 36.0;
const SWITCH_H: f32 = 20.0;

/// Slides from off to on.
fn switch(c: &mut Canvas, x: f32, y: f32, on: f32, enabled: bool) {
    let (track, knob) = if enabled {
        (mix(0x26262A, WHITE, on), mix(0xC8C8CD, INK, on))
    } else {
        (0x2A2A2D, 0x6A6A6F)
    };
    c.fill(Rect::new(x, y, SWITCH_W, SWITCH_H), track, SWITCH_H / 2.0);
    let side = SWITCH_H - 6.0;
    c.dot(x + 3.0 + side / 2.0 + (SWITCH_W - 6.0 - side) * on, y + SWITCH_H / 2.0, side / 2.0, knob);
}

/// The kinds of widgets as pictures; the first one is made of the others.
fn category(c: &mut Canvas, r: Rect, v: &Component) {
    let r = plate(c, r, v, v.on_t);
    let ink = inks(v, v.on_t).0;
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    if v.id == 539 {
        for (at, id) in [545, 503, 504, 506].into_iter().enumerate() {
            let (dx, dy) = ([-7.5, 7.5][at % 2], [-7.5, 7.5][at / 2]);
            category_sign(c, id, x + dx, y + dy, 0.62, ink);
        }
    } else {
        category_sign(c, v.id, x, y, 1.0, ink);
    }
}

fn category_sign(c: &mut Canvas, id: i32, x: f32, y: f32, scale: f32, ink: u32) {
    let sign = match id {
        503 => '\u{E823}',
        506 => '\u{E8D6}',
        507 => '\u{E977}',
        _ => ' ',
    };
    let at = |dx: f32, dy: f32, w: f32, h: f32| Rect::new(x + dx * scale, y + dy * scale, w * scale, h * scale);
    match id {
        504 => {
            for index in 0..9 {
                let (dx, dy) = ((index % 3 - 1) as f32 * 6.0, (index / 3 - 1) as f32 * 6.0);
                c.dot(x + dx * scale, y + dy * scale, 1.9 * scale, ink);
            }
        }
        505 => {
            c.border(at(-9.0, -7.0, 18.0, 14.0), ink, 1.5, 4.0 * scale);
            c.fill_rgba(at(-6.5, -4.5, 13.0, 4.5), ink, 0.45, 2.0 * scale);
        }
        545 => {
            c.fill(at(-8.5, -8.5, 7.5, 7.5), ink, 2.2 * scale);
            c.fill(at(1.0, -8.5, 7.5, 7.5), ink, 2.2 * scale);
            c.fill(at(-8.5, 1.0, 17.0, 7.5), ink, 2.2 * scale);
        }
        _ => c.symbol(sign, at(-11.0, -11.0, 22.0, 22.0), 18.0 * scale, ink),
    }
}

/// Symbol at the top, name and state at the bottom.
fn tall(c: &mut Canvas, r: Rect, sign: Option<char>, name: &str, state: &str, ink: Inks) {
    let x = r.x + if r.w < 110.0 { 12.0 } else { 16.0 };
    let w = r.right() - x - 6.0;
    if let Some(sign) = sign {
        c.symbol(sign, Rect::new(x, r.y + if r.h < 80.0 { 9.0 } else { 13.0 }, 20.0, 20.0), 18.0, ink.0);
    }
    let size = if r.w < 100.0 { 10.5 } else { 11.5 };
    if state.is_empty() {
        c.label(name, Rect::new(x, r.bottom() - 32.0, w, 20.0), size, ink.0, true, false);
    } else {
        let low = if r.h < 80.0 { 23.0 } else { 27.0 };
        c.label(name, Rect::new(x, r.bottom() - low - 17.0, w, 18.0), size, ink.0, true, false);
        c.label(state, Rect::new(x, r.bottom() - low, w, 17.0), 10.0, ink.1, false, false);
    }
}

/// What a setting is for, and below it what it is set to.
fn value(c: &mut Canvas, r: Rect, name: &str, value: &str, end: f32, ink: Inks) {
    let w = r.w - 16.0 - end;
    let mid = r.y + r.h / 2.0;
    c.label(name, Rect::new(r.x + 16.0, mid - 21.0, w, 18.0), 10.5, ink.1, false, false);
    c.label(value, Rect::new(r.x + 16.0, mid + 1.0, w, 20.0), 12.0, ink.0, true, false);
}

fn page_button(c: &mut Canvas, r: Rect, v: &Component) {
    let give = 1.5 * v.press_t;
    let r = Rect::new(r.x + give, r.y + give, r.w - 2.0 * give, r.h - 2.0 * give);
    let fill = mix(mix(0x2B2B2F, TILE_LIT, v.hover_t), mix(WHITE, WHITE_DIM, v.press_t), v.on_t);
    c.fill(r, fill, r.h / 2.0);
    if v.focus {
        let inside = Rect::new(r.x + 3.0, r.y + 3.0, r.w - 6.0, r.h - 6.0);
        c.border(inside, mix(WHITE, INK, v.on_t), 1.6, inside.h / 2.0);
    }
    let ink = mix(WHITE, INK, v.on_t);
    let sign = page_sign(v.id - 180);
    if v.selected {
        let text_w = c.text_width(&v.label, 12.0, true);
        let x = r.x + (r.w - text_w - 27.0) / 2.0;
        c.clip(r);
        c.symbol(sign, Rect::new(x, r.y, 18.0, r.h), 17.0, ink);
        c.label(&v.label, Rect::new(x + 27.0, r.y, text_w + 6.0, r.h), 12.0, ink, true, false);
        c.unclip();
    } else {
        c.symbol(sign, r, 18.0, ink);
    }
}

fn tab(c: &mut Canvas, r: Rect, v: &Component) {
    let ink = if v.enabled { mix(mix(QUIET, WHITE, v.hover_t), WHITE, v.on_t) } else { OFF_TEXT };
    c.label(&v.label, r, 11.5, ink, v.selected, true);
    if v.on_t > 0.0 {
        let w = (c.text_width(&v.label, 11.5, true) * v.on_t).min(r.w);
        c.fill_rgba(Rect::new(r.x + (r.w - w) / 2.0, r.bottom() - 7.0, w, 2.5), WHITE, v.on_t, 1.25);
    }
    if v.focus {
        c.border(Rect::new(r.x + 2.0, r.y + 5.0, r.w - 4.0, r.h - 10.0), WHITE, 1.4, 9.0);
    }
}

/// A colour to pick.
fn colour(c: &mut Canvas, r: Rect, v: &Component) {
    c.fill(r, if v.enabled { mix(TILE, TILE_LIT, v.hover_t) } else { TILE_OFF }, round(r.h));
    if v.on_t > 0.0 {
        c.border(r, mix(TILE, WHITE, v.on_t), 2.0, round(r.h));
    }
    ring(c, r, v, 0.0);
    let swatch = WIDGET_ACCENT_PRESETS.get((v.id - 522) as usize).map_or(WHITE, |preset| preset.1);
    c.dot(r.x + r.w / 2.0, r.y + r.h / 2.0, 7.0 + v.on_t, if v.enabled { swatch } else { OFF_TEXT });
}

pub fn is_screen(id: i32) -> bool {
    (SCREEN_BASE..SCREEN_BASE + MOST_SCREENS as i32).contains(&id)
}

/// One of your screens with its wallpaper; the ones that change are bright.
fn screen(c: &mut Canvas, r: Rect, v: &Component) {
    let corner = 8.0f32.min(r.h / 4.0);
    match &v.image {
        Some(picture) => c.image_rounded(picture, r, corner),
        None => c.fill(r, mix(TILE, TILE_LIT, v.hover_t), corner),
    }
    let shade = 0.55 * (1.0 - v.on_t) * (1.0 - 0.5 * v.hover_t);
    if v.image.is_some() && shade > 0.0 {
        c.fill_rgba(r, 0x000000, shade, corner);
    }
    let number = v.label.split(' ').next().unwrap_or("");
    let (text, w) = if r.w >= 124.0 { (v.label.as_str(), 100.0) } else { (number, 22.0) };
    let tag = Rect::new(r.x + 6.0, r.bottom() - 26.0, w, 20.0);
    c.fill(tag, mix(0x141416, WHITE, v.on_t), 10.0);
    c.label(text, tag, 10.0, mix(WHITE, INK, v.on_t), true, true);
    ring(c, r, v, 0.0);
}

pub fn is_screen_mode(id: i32) -> bool {
    (SCREEN_MODE_BASE..SCREEN_MODE_BASE + 3).contains(&id)
}

/// Your own screens in small: each its own picture, the same one on all, or one across them.
pub fn screen_mode(c: &mut Canvas, r: Rect, v: &Component, screens: &[[i32; 4]]) {
    let r = plate(c, r, v, v.on_t);
    let ink = inks(v, v.on_t).0;
    c.label(&v.label, Rect::new(r.x, r.bottom() - 27.0, r.w, 20.0), 10.5, ink, v.selected, true);
    let places = screen_places(Rect::new(r.x + 10.0, r.y + 9.0, r.w - 20.0, 30.0), screens);
    let mode = v.id - SCREEN_MODE_BASE;
    for (index, one) in places.iter().enumerate() {
        if mode == 2 {
            c.fill(Rect::new(one.x - 1.25, one.y - 1.25, one.w + 2.5, one.h + 2.5), ink, 2.0);
            continue;
        }
        c.border(*one, ink, 1.4, 4.0f32.min(one.h / 4.0));
        let (x, y) = (one.x + one.w / 2.0, one.y + one.h / 2.0);
        let size = (one.w.min(one.h) * 0.25).clamp(1.5, 4.5);
        let shape = if mode == 0 { index % 3 } else { 0 };
        match shape {
            0 => c.dot(x, y, size, ink),
            1 => c.fill(Rect::new(x - size, y - size, size * 2.0, size * 2.0), ink, 1.0),
            _ => c.fill(Rect::new(x - size * 1.4, y - size * 0.5, size * 2.8, size), ink, size * 0.5),
        }
    }
}

/// How a picture sits on a screen.
fn fit_picture(c: &mut Canvas, r: Rect, label: &str, ink: u32) {
    let (w, h) = (34.0f32.min(r.w - 20.0), 20.0);
    let screen = Rect::new(r.x + (r.w - w) / 2.0, r.y + 13.0, w, h);
    c.border(screen, ink, 1.4, 4.0);
    let (dx, dy) = match label {
        "Fill" => (3.0, 3.0),
        "Fit" => (8.0, 3.0),
        "Center" => (11.0, 6.0),
        _ => (3.0, 7.0),
    };
    c.fill(Rect::new(screen.x + dx, screen.y + dy, w - 2.0 * dx, h - 2.0 * dy), ink, 1.5);
}

/// A style with a small desktop that wears it.
fn style(c: &mut Canvas, r: Rect, v: &Component) {
    let r = plate(c, r, v, v.on_t);
    let ink = inks(v, v.on_t);
    let name = Rect::new(r.x + 12.0, r.bottom() - 24.0, r.w - 16.0, 18.0);
    c.label(&v.label, name, 10.5, ink.0, true, false);
    let desk = c.snapped(Rect::new(r.x + 6.0, r.y + 6.0, r.w - 12.0, r.h - 33.0));
    if matches!(v.id, TASKBAR_CUSTOM | START_CUSTOM) {
        c.symbol(sign::ADJUST, desk, 19.0, ink.0);
        return;
    }
    let corner = (round(r.h) - 5.0).max(6.0);
    match &v.image {
        Some(picture) => c.image_rounded(picture, desk, corner),
        None => c.fill_linear(desk, corner, (0xA8A8AC, 1.0), (0x6E6E73, 1.0)),
    }
    c.clip(desk);
    const BAR: u32 = 0x141416;
    let (x, floor) = (desk.x + desk.w / 2.0, desk.bottom());
    let icons = |c: &mut Canvas, x: f32, y: f32, count: i32| {
        for index in 0..count {
            let at = x + (index as f32 - (count - 1) as f32 / 2.0) * 7.0;
            c.fill(Rect::new(at - 2.0, y - 2.0, 4.0, 4.0), WHITE, 1.0);
        }
    };
    if let Some(shape) = TOP_BAR_SHAPES.iter().position(|id| *id == v.id) {
        let top = desk.y + if shape == 0 { 0.0 } else { 4.0 };
        let mut bar = |x: f32, w: f32, round: f32| c.fill(Rect::new(x, top, w, 9.0), BAR, round);
        match shape {
            0 => bar(desk.x, desk.w, 0.0),
            1 => bar(desk.x + 6.0, desk.w - 12.0, 4.5),
            _ => {
                bar(desk.x + 6.0, 34.0, 4.5);
                bar(desk.right() - 32.0, 26.0, 4.5);
            }
        }
        icons(c, desk.x + 22.0, top + 4.5, 3);
        icons(c, desk.right() - 19.0, top + 4.5, 2);
    } else if v.id < 460 {
        match v.id {
            402 => {}
            403 => c.fill(Rect::new(x - desk.w * 0.34, floor - 13.0, desk.w * 0.68, 9.0), BAR, 4.5),
            404 => {
                c.fill(Rect::new(x - 20.0, floor - 13.0, 40.0, 9.0), BAR, 4.5);
                c.fill(Rect::new(desk.right() - 19.0, floor - 13.0, 14.0, 9.0), BAR, 4.5);
            }
            405 => c.fill(Rect::new(x - desk.w * 0.34, floor - 11.0, desk.w * 0.68, 22.0), BAR, 5.0),
            _ => {
                c.fill_rgba(Rect::new(desk.x, floor - 12.0, desk.w, 12.0), BAR, 0.72, 0.0);
                c.fill_rgba(Rect::new(desk.x, floor - 12.0, desk.w, 1.2), WHITE, 0.9, 0.0);
            }
        }
        icons(c, x, floor - if v.id < 405 { 8.5 } else { 5.5 }, 4);
    } else {
        let menu = Rect::new(x - 20.0, desk.y + 6.0, 40.0, desk.h + 6.0);
        match v.id {
            465 => c.fill_rgba(menu, BAR, 0.22, 6.0),
            466 => c.fill_rgba(menu, BAR, 0.62, 6.0),
            _ => {
                c.fill_rgba(menu, BAR, 0.90, 6.0);
                c.border(menu, WHITE, 1.0, 6.0);
            }
        }
        icons(c, x, menu.y + 8.0, 4);
        icons(c, x, menu.y + 16.0, 4);
    }
    c.unclip();
}

pub fn dropdown(c: &mut Canvas, r: Rect, v: &Component) {
    let r = plate(c, r, v, 0.0);
    let ink = inks(v, 0.0);
    c.symbol(sign::DOWN, Rect::new(r.right() - 30.0, r.y, 18.0, r.h), 11.0, ink.1);
    let name = setting_name(v.id);
    if name.is_empty() || r.h < 54.0 {
        c.label(&v.label, Rect::new(r.x + 14.0, r.y, r.w - 46.0, r.h), 11.5, ink.0, false, false);
    } else {
        value(c, r, name, &v.label, 34.0, ink);
    }
}

/// A bar that fills up.
pub fn slider(c: &mut Canvas, r: Rect, v: &Component) {
    let radius = round(r.h);
    c.fill(r, if v.enabled { mix(TILE, TILE_LIT, v.hover_t) } else { TILE_OFF }, radius);
    let full = Rect::new(r.x, r.y, r.w * v.knob.clamp(0.0, 1.0), r.h);
    let (name, set) = v.label.split_once(' ').unwrap_or((&v.label, ""));
    let set_w = c.text_width(set, 11.5, false) + 4.0;
    let rest = Rect::new(full.right(), r.y, r.w - full.w, r.h);
    let light = if v.enabled { mix(WHITE, WHITE_DIM, v.press_t) } else { 0x6A6A6F };
    let light_ink = if v.enabled { Inks(INK, QUIET_INK) } else { Inks(WHITE, WHITE) };
    for (part, white) in [(rest, false), (full, true)] {
        if part.w < 0.5 {
            continue;
        }
        c.clip(part);
        if white {
            c.fill(r, light, radius);
        }
        let ink = if white { light_ink } else { inks(v, 0.0) };
        c.label(name, Rect::new(r.x + 16.0, r.y, r.w - set_w - 34.0, r.h), 11.5, ink.0, true, false);
        c.label(set, Rect::new(r.right() - set_w - 14.0, r.y, set_w + 2.0, r.h), 11.5, ink.1, false, false);
        c.unclip();
    }
    let words = c.text_width(name, 11.5, true) + 28.0;
    if full.w > 14.0 && (full.w < words || (full.w > r.w - set_w - 20.0 && full.w < r.w - 8.0)) {
        return ring(c, r, v, 0.0);
    }
    let grip = Rect::new((full.right() - 8.0).max(r.x + 5.0), r.y + r.h * 0.3, 3.0, r.h * 0.4);
    c.fill(grip, if full.w > 14.0 { 0xA0A0A5 } else { WHITE }, 1.5);
    ring(c, r, v, if v.knob > 0.5 { 1.0 } else { 0.0 });
}

/// Where a point on a slider is, as a share of the whole.
pub fn slider_at(r: Rect, x: f32) -> f32 {
    ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0)
}

/// Frame of a box to type in.
pub fn hollow(c: &mut Canvas, r: Rect, v: &Component) {
    c.fill(r, HOLLOW, round(r.h));
    if v.focus {
        c.border(r, WHITE, 1.6, round(r.h));
    } else if v.hover_t > 0.0 {
        c.border(r, mix(HOLLOW, TILE_LIT, v.hover_t), 1.0, round(r.h));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slider_reaches_both_ends() {
        let bar = Rect::new(20.0, 0.0, 200.0, 44.0);
        assert_eq!(slider_at(bar, 10.0), 0.0);
        assert_eq!(slider_at(bar, 120.0), 0.5);
        assert_eq!(slider_at(bar, 240.0), 1.0);
    }

    #[test]
    fn every_tab_is_plain_text_and_no_page_button_is() {
        for id in [265, 268, 460, 461, 480, 562, 570, 574, 575, 576, 618, 619, 196, 198] {
            assert!(is_tab(id), "{id}");
        }
        assert!((180..186).all(|id| !is_tab(id) && !is_style(id)));
    }
}
