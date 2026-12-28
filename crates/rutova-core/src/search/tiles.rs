//! Where windows go:

use super::clips::file_name;
use crate::{Error, Json, Result};

const MOST_SIZES: usize = 100;
const MOST_LAYOUTS: usize = 50;
pub const MOST_WINDOWS: usize = 40;
const MOST_PIXELS: u32 = 20_000;

/// Real pixels of the screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> i32 {
        self.x.saturating_add(self.w)
    }

    pub fn bottom(self) -> i32 {
        self.y.saturating_add(self.h)
    }

    /// The same size, moved as little as needed to lie in `room`.
    pub fn inside(self, room: Area) -> Area {
        let pull = |at: i32, size: i32, from: i32, to: i32| at.min(to.saturating_sub(size)).max(from);
        Area {
            x: pull(self.x, self.w, room.x, room.right()),
            y: pull(self.y, self.h, room.y, room.bottom()),
            ..self
        }
    }

    /// This size in the middle of `room`.
    pub fn centred(self, room: Area) -> Area {
        Area { x: room.x + (room.w - self.w) / 2, y: room.y + (room.h - self.h) / 2, ..self }.inside(room)
    }

    /// The same place on another display.
    pub fn carried(self, from: Area, to: Area) -> Area {
        to.part(self.share(from))
    }

    /// Left, top, width and height as parts of `room`.
    pub fn share(self, room: Area) -> [f32; 4] {
        let (w, h) = (room.w.max(1) as f32, room.h.max(1) as f32);
        clean([
            self.x.saturating_sub(room.x) as f32 / w,
            self.y.saturating_sub(room.y) as f32 / h,
            self.w as f32 / w,
            self.h as f32 / h,
        ])
    }

    pub fn part(self, share: [f32; 4]) -> Area {
        let [x, y, w, h] = clean(share).map(f64::from);
        let (left, top) = (x * f64::from(self.w), y * f64::from(self.h));
        let (right, bottom) = (left + w * f64::from(self.w), top + h * f64::from(self.h));
        let (left, top) = (left.round() as i32, top.round() as i32);
        Area {
            x: self.x + left,
            y: self.y + top,
            w: (right.round() as i32 - left).max(1),
            h: (bottom.round() as i32 - top).max(1),
        }
    }
}

/// Keeps a place on its display, whatever a file says.
fn clean([x, y, w, h]: [f32; 4]) -> [f32; 4] {
    let fine = |n: f32, other: f32| if n.is_finite() { n.clamp(0.0, 1.0) } else { other };
    let (w, h) = (fine(w, 1.0).max(0.01), fine(h, 1.0).max(0.01));
    [fine(x, 0.0).min(1.0 - w), fine(y, 0.0).min(1.0 - h), w, h]
}

pub const TILES: &[(&str, &str, &str)] = &[
    ("win:left-half", "Left Half", "window snap tile"),
    ("win:right-half", "Right Half", "window snap tile"),
    ("win:top-half", "Top Half", "window snap tile upper"),
    ("win:bottom-half", "Bottom Half", "window snap tile lower"),
    ("win:center-half", "Centre Half", "window center middle"),
    ("win:top-left-quarter", "Top Left Quarter", "window corner snap"),
    ("win:top-right-quarter", "Top Right Quarter", "window corner snap"),
    ("win:bottom-left-quarter", "Bottom Left Quarter", "window corner snap"),
    ("win:bottom-right-quarter", "Bottom Right Quarter", "window corner snap"),
    ("win:first-fourth", "First Fourth", "window quarter column"),
    ("win:second-fourth", "Second Fourth", "window quarter column"),
    ("win:third-fourth", "Third Fourth", "window quarter column"),
    ("win:last-fourth", "Last Fourth", "window quarter column"),
    ("win:first-third", "First Third", "window left column"),
    ("win:center-third", "Centre Third", "window center middle column"),
    ("win:last-third", "Last Third", "window right column"),
    ("win:first-two-thirds", "First Two Thirds", "window left 2/3"),
    ("win:last-two-thirds", "Last Two Thirds", "window right 2/3"),
    ("win:top-left-sixth", "Top Left Sixth", "window corner"),
    ("win:top-center-sixth", "Top Centre Sixth", "window center middle"),
    ("win:top-right-sixth", "Top Right Sixth", "window corner"),
    ("win:bottom-left-sixth", "Bottom Left Sixth", "window corner"),
    ("win:bottom-center-sixth", "Bottom Centre Sixth", "window center middle"),
    ("win:bottom-right-sixth", "Bottom Right Sixth", "window corner"),
    ("win:maximize", "Maximise", "maximize window fill big"),
    ("win:almost-maximize", "Almost Maximise", "maximize window 90%"),
    ("win:maximize-width", "Maximise Width", "maximize window wide"),
    ("win:maximize-height", "Maximise Height", "maximize window tall"),
    ("win:reasonable-size", "Reasonable Size", "window normal 60%"),
    ("win:larger", "Make Larger", "window bigger grow"),
    ("win:smaller", "Make Smaller", "window shrink"),
    ("win:center", "Centre", "center window middle"),
    ("win:full-screen", "Toggle Full Screen", "fullscreen window f11 borderless"),
    ("win:minimize", "Minimise", "minimize window hide"),
    ("win:restore", "Restore", "window back undo before"),
    ("win:move-left", "Move Left", "window edge"),
    ("win:move-right", "Move Right", "window edge"),
    ("win:move-up", "Move Up", "window edge top"),
    ("win:move-down", "Move Down", "window edge bottom"),
    ("win:next-display", "Next Display", "window monitor screen move"),
    ("win:previous-display", "Previous Display", "window monitor screen move"),
    ("win:next-window", "Next Window", "same app switch"),
    ("win:previous-window", "Previous Window", "same app switch"),
    ("win:next-desktop", "Next Desktop", "virtual space right"),
    ("win:previous-desktop", "Previous Desktop", "virtual space left"),
    ("win:new-desktop", "New Desktop", "virtual space create add"),
    ("win:close-desktop", "Close Desktop", "virtual space remove"),
];

/// Pressed again, these go from a half to two thirds to a third.
pub fn cycles(id: &str) -> bool {
    matches!(id, "win:left-half" | "win:right-half" | "win:top-half" | "win:bottom-half")
}

/// Cells `from` to `to` of a line cut into `of`:
fn cells(start: i32, length: i32, gap: i32, (from, to, of): (i32, i32, i32)) -> (i32, i32) {
    let cut = |n: i32| (i64::from(length - gap) * i64::from(n) / i64::from(of)) as i32;
    (start + cut(from) + gap, (cut(to) - cut(from) - gap).max(1))
}

const WHOLE: (i32, i32, i32) = (0, 1, 1);

fn grid(work: Area, gap: i32, across: (i32, i32, i32), down: (i32, i32, i32)) -> Area {
    let (x, w) = cells(work.x, work.w, gap, across);
    let (y, h) = cells(work.y, work.h, gap, down);
    Area { x, y, w, h }
}

/// A gap that leaves room for windows on a small display.
fn fair_gap(gap: i32, work: Area) -> i32 {
    gap.clamp(0, (work.w.min(work.h) / 20).max(0))
}

/// The display without the gaps at its edges.
pub fn full(work: Area, gap: i32) -> Area {
    grid(work, fair_gap(gap, work), WHOLE, WHOLE)
}

/// Where the window goes.
pub fn target(id: &str, before: Area, work: Area, gap: i32, step: u32) -> Option<Area> {
    target_on(id, before, work, gap, step, 96)
}

/// The same for a display of this DPI.
pub fn target_on(id: &str, before: Area, work: Area, gap: i32, step: u32, dpi: u32) -> Option<Area> {
    let gap = fair_gap(gap, work);
    let full = full(work, gap);
    let tall = work.h > work.w;
    let place = |across, down| grid(work, gap, across, down);
    let line = |part| if tall { place(WHOLE, part) } else { place(part, WHOLE) };
    let sixth = |column: i32, row: i32| {
        let (across, down) = match (tall, column) {
            (false, _) => ((column, column + 1, 3), (row, row + 1, 2)),
            (true, 1) => ((row, row + 1, 2), (1, 2, 3)),
            (true, _) => ((column / 2, column / 2 + 1, 2), (row * 2, row * 2 + 1, 3)),
        };
        place(across, down)
    };
    let first = [(0, 1, 2), (0, 2, 3), (0, 1, 3)][step as usize % 3];
    let last = [(1, 2, 2), (1, 3, 3), (2, 3, 3)][step as usize % 3];
    let sized = |w: i32, h: i32| Area { w: w.clamp(1, full.w), h: h.clamp(1, full.h), ..before };
    let resized = |by: i32| {
        let grow = |now: i32, all: i32, most: i32| {
            let new = now.saturating_add(by * all / 10);
            if by < 0 { new.max(all / 5).min(now) } else { new }.clamp(1, most)
        };
        let (w, h) = (grow(before.w, work.w, full.w), grow(before.h, work.h, full.h));
        Area {
            x: before.x.saturating_add((before.w - w) / 2),
            y: before.y.saturating_add((before.h - h) / 2),
            w,
            h,
        }
        .inside(full)
    };
    Some(match id.strip_prefix("win:")? {
        "left-half" => place(first, WHOLE),
        "right-half" => place(last, WHOLE),
        "top-half" => place(WHOLE, first),
        "bottom-half" => place(WHOLE, last),
        "center-half" => line((1, 3, 4)),
        "top-left-quarter" => place((0, 1, 2), (0, 1, 2)),
        "top-right-quarter" => place((1, 2, 2), (0, 1, 2)),
        "bottom-left-quarter" => place((0, 1, 2), (1, 2, 2)),
        "bottom-right-quarter" => place((1, 2, 2), (1, 2, 2)),
        "first-fourth" => line((0, 1, 4)),
        "second-fourth" => line((1, 2, 4)),
        "third-fourth" => line((2, 3, 4)),
        "last-fourth" => line((3, 4, 4)),
        "first-third" => line((0, 1, 3)),
        "center-third" => line((1, 2, 3)),
        "last-third" => line((2, 3, 3)),
        "first-two-thirds" => line((0, 2, 3)),
        "last-two-thirds" => line((1, 3, 3)),
        "top-left-sixth" => sixth(0, 0),
        "top-center-sixth" => sixth(1, 0),
        "top-right-sixth" => sixth(2, 0),
        "bottom-left-sixth" => sixth(0, 1),
        "bottom-center-sixth" => sixth(1, 1),
        "bottom-right-sixth" => sixth(2, 1),
        "maximize" => full,
        "almost-maximize" => sized(work.w * 9 / 10, work.h * 9 / 10).centred(work),
        "maximize-width" => Area { x: full.x, w: full.w, ..sized(before.w, before.h).inside(full) },
        "maximize-height" => Area { y: full.y, h: full.h, ..sized(before.w, before.h).inside(full) },
        "reasonable-size" => {
            let most = |logical: i32| (i64::from(logical) * i64::from(dpi.clamp(48, 960)) / 96) as i32;
            sized((work.w * 3 / 5).min(most(1025)), (work.h * 3 / 5).min(most(900))).centred(work)
        }
        "larger" => resized(1),
        "smaller" => resized(-1),
        "center" => sized(before.w, before.h).centred(work),
        "move-left" => Area { x: i32::MIN / 2, ..sized(before.w, before.h) }.inside(full),
        "move-right" => Area { x: i32::MAX / 2, ..sized(before.w, before.h) }.inside(full),
        "move-up" => Area { y: i32::MIN / 2, ..sized(before.w, before.h) }.inside(full),
        "move-down" => Area { y: i32::MAX / 2, ..sized(before.w, before.h) }.inside(full),
        _ => return None,
    })
}

// ---- Own sizes ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Percent(u32),
    Pixels(u32),
}

impl Part {
    /// Reads "50%", "800" or "800 px".
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().to_ascii_lowercase();
        let number = |text: &str| text.trim().parse::<u32>().ok();
        match text.strip_suffix('%') {
            Some(n) => number(n).filter(|n| (1..=100).contains(n)).map(Self::Percent),
            None => number(text.strip_suffix("px").unwrap_or(&text)).filter(|n| (1..=MOST_PIXELS).contains(n)).map(Self::Pixels),
        }
    }

    pub fn text(self) -> String {
        match self {
            Self::Percent(n) => format!("{n}%"),
            Self::Pixels(n) => n.to_string(),
        }
    }

    fn of(self, length: i32, gap: i32) -> i32 {
        let size = match self {
            Self::Percent(n) => (i64::from(length - gap) * i64::from(n.min(100)) / 100) as i32 - gap,
            Self::Pixels(n) => n.min(MOST_PIXELS) as i32,
        };
        size.clamp(1, (length - 2 * gap).max(1))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Anchor {
    pub const ALL: [Anchor; 9] = [
        Self::Center,
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Left,
        Self::Right,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::TopLeft => "Top Left",
            Self::Top => "Top",
            Self::TopRight => "Top Right",
            Self::Left => "Left",
            Self::Center => "Centre",
            Self::Right => "Right",
            Self::BottomLeft => "Bottom Left",
            Self::Bottom => "Bottom",
            Self::BottomRight => "Bottom Right",
        }
    }

    /// The word in the saved file.
    pub fn key(self) -> &'static str {
        match self {
            Self::TopLeft => "top-left",
            Self::Top => "top",
            Self::TopRight => "top-right",
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
            Self::BottomLeft => "bottom-left",
            Self::Bottom => "bottom",
            Self::BottomRight => "bottom-right",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|anchor| anchor.key() == key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Size {
    pub id: String,
    pub name: String,
    pub w: Part,
    pub h: Part,
    pub at: Anchor,
}

impl Size {
    /// Where it puts a window.
    pub fn area(&self, work: Area, gap: i32) -> Area {
        let gap = fair_gap(gap, work);
        let full = full(work, gap);
        let (w, h) = (self.w.of(work.w, gap), self.h.of(work.h, gap));
        let middle = Area { x: 0, y: 0, w, h }.centred(full);
        use Anchor::*;
        Area {
            x: match self.at {
                TopLeft | Left | BottomLeft => full.x,
                TopRight | Right | BottomRight => full.right() - w,
                Top | Center | Bottom => middle.x,
            },
            y: match self.at {
                TopLeft | Top | TopRight => full.y,
                BottomLeft | Bottom | BottomRight => full.bottom() - h,
                Left | Center | Right => middle.y,
            },
            w,
            h,
        }
    }
}

// ---- Layouts ----

/// One window of a layout.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Placed {
    pub app: String,
    pub title: String,
    pub display: u32,
    pub displays: u32,
    pub area: [f32; 4],
    pub maximized: bool,
    pub minimized: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout {
    pub id: String,
    pub name: String,
    pub windows: Vec<Placed>,
}

/// A program a layout may start:
pub fn may_start(app: &str) -> bool {
    let bytes = app.as_bytes();
    let drive = bytes.len() > 7 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    drive
        && app.len() <= 1_000
        && app.to_ascii_lowercase().ends_with(".exe")
        && !app[2..].contains(|c: char| c.is_control() || "/:*?\"<>|".contains(c))
        && app[3..].split('\\').all(|part| !part.is_empty() && !part.ends_with('.') && !part.ends_with(' '))
}

/// The same program, also after an update that put it in a folder with another number.
pub fn same_program(one: &str, two: &str) -> bool {
    let (one, two) = (one.to_lowercase(), two.to_lowercase());
    if one == two {
        return !one.is_empty();
    }
    let (a, b): (Vec<&str>, Vec<&str>) = (one.split('\\').collect(), two.split('\\').collect());
    let digit = |text: &str| text.contains(|c: char| c.is_ascii_digit());
    let start = |text: &str| text.split(|c: char| c.is_ascii_digit()).next().unwrap_or_default().to_string();
    a.len() == b.len()
        && a.len() > 2
        && a.last() == b.last()
        && a.iter().zip(&b).all(|(x, y)| x == y || (digit(x) && digit(y) && start(x) == start(y)))
}

fn likeness(one: &str, two: &str) -> usize {
    if one == two {
        return 1_000;
    }
    let words = |text: &str| -> Vec<String> {
        text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(Into::into).collect()
    };
    let (one, two) = (words(one), words(two));
    one.iter().filter(|word| two.contains(word)).count().min(999)
}

/// For every wanted window the open one that fits best:
pub fn pair(wanted: &[Placed], open: &[(String, String)]) -> Vec<Option<usize>> {
    let mut fits: Vec<(usize, usize, usize)> = Vec::new();
    for (w, want) in wanted.iter().enumerate() {
        for (o, (app, title)) in open.iter().enumerate() {
            if same_program(&want.app, app) {
                fits.push((likeness(&want.title, title), w, o));
            }
        }
    }
    fits.sort_by_key(|(like, w, o)| (std::cmp::Reverse(*like), *w, *o));
    let mut out = vec![None; wanted.len()];
    let mut used = vec![false; open.len()];
    for (_, w, o) in fits {
        if out[w].is_none() && !used[o] {
            out[w] = Some(o);
            used[o] = true;
        }
    }
    out
}

// ---- What is saved ----

/// Sizes and layouts, saved as search-windows.json.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Room {
    pub sizes: Vec<Size>,
    pub layouts: Vec<Layout>,
    next: u64,
}

fn one_line(text: &str, most: usize) -> String {
    let clean: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect()
}

fn tidy(mut window: Placed) -> Option<Placed> {
    let app = &window.app;
    if app.is_empty() || app.len() > 1_000 || app.chars().any(char::is_control) {
        return None;
    }
    window.title = one_line(&window.title, 200);
    window.area = clean(window.area);
    Some(window)
}

impl Room {
    pub fn size(&self, id: &str) -> Option<&Size> {
        self.sizes.iter().find(|size| size.id == id)
    }

    pub fn layout(&self, id: &str) -> Option<&Layout> {
        self.layouts.iter().find(|layout| layout.id == id)
    }

    pub fn name(&self, id: &str) -> Option<&str> {
        self.size(id).map(|size| size.name.as_str()).or_else(|| self.layout(id).map(|layout| layout.name.as_str()))
    }

    fn new_id(&mut self, kind: &str) -> String {
        self.next += 1;
        format!("{kind}:{}", self.next)
    }

    /// Saves a size; one with an id that is not known is new.
    pub fn save_size(&mut self, mut new: Size) -> Result<String> {
        new.name = one_line(&new.name, 100);
        if new.name.is_empty() {
            return Err(Error::new("Give it a name"));
        }
        for part in [new.w, new.h] {
            if Part::parse(&part.text()) != Some(part) {
                return Err(Error::new("Use 1 to 100 percent, or a number of pixels"));
            }
        }
        let full = self.sizes.len() >= MOST_SIZES;
        match self.sizes.iter_mut().find(|size| size.id == new.id) {
            Some(old) => *old = new.clone(),
            None if full => return Err(Error::new("There are too many window sizes")),
            None => {
                new.id = self.new_id("size");
                self.sizes.push(new.clone());
            }
        }
        Ok(new.id)
    }

    pub fn save_layout(&mut self, mut new: Layout) -> Result<String> {
        new.name = one_line(&new.name, 100);
        if new.name.is_empty() {
            return Err(Error::new("Give it a name"));
        }
        new.windows = std::mem::take(&mut new.windows).into_iter().filter_map(tidy).collect();
        let more = new.windows.len().saturating_sub(MOST_WINDOWS);
        new.windows.drain(..more);
        if new.windows.is_empty() {
            return Err(Error::new("No windows are open"));
        }
        let full = self.layouts.len() >= MOST_LAYOUTS;
        match self.layouts.iter_mut().find(|layout| layout.id == new.id) {
            Some(old) => *old = new.clone(),
            None if full => return Err(Error::new("There are too many layouts")),
            None => {
                new.id = self.new_id("layout");
                self.layouts.push(new.clone());
            }
        }
        Ok(new.id)
    }

    pub fn remove(&mut self, id: &str) {
        self.sizes.retain(|size| size.id != id);
        self.layouts.retain(|layout| layout.id != id);
    }

    pub fn json(&self) -> Json {
        let sizes = self.sizes.iter().map(|size| {
            let mut out = Json::object();
            out.set("id", size.id.as_str());
            out.set("name", size.name.as_str());
            out.set("w", size.w.text());
            out.set("h", size.h.text());
            out.set("at", size.at.key());
            out
        });
        let window = |placed: &Placed| {
            let mut out = Json::object();
            out.set("app", placed.app.as_str());
            out.set("title", placed.title.as_str());
            out.set("display", placed.display);
            out.set("displays", placed.displays);
            out.set("area", placed.area.iter().map(|n| Json::from(f64::from(*n))).collect::<Vec<_>>());
            out.set("maximized", placed.maximized);
            out.set("minimized", placed.minimized);
            out
        };
        let layouts = self.layouts.iter().map(|layout| {
            let mut out = Json::object();
            out.set("id", layout.id.as_str());
            out.set("name", layout.name.as_str());
            out.set("windows", layout.windows.iter().map(window).collect::<Vec<_>>());
            out
        });
        let mut value = Json::object();
        value.set("schema", 1);
        value.set("next", self.next as f64);
        value.set("sizes", sizes.collect::<Vec<_>>());
        value.set("layouts", layouts.collect::<Vec<_>>());
        value
    }

    pub fn parse(value: &Json) -> Result<Self> {
        if !value.is_object() {
            return Err(Error::new("The window sizes are not readable"));
        }
        let mut out = Self::default();
        let number = |id: &str, kind: &str| {
            let n = id.strip_prefix(kind)?.parse::<u64>().ok()?;
            (n < 1_000_000_000_000_000 && format!("{kind}{n}") == id).then_some(n)
        };
        let text = |entry: &Json, key: &str, most: usize| one_line(entry.str_field(key).unwrap_or_default(), most);
        for entry in value.array_field("sizes").into_iter().flatten().take(MOST_SIZES) {
            let id = text(entry, "id", 40);
            let part = |key: &str| entry.str_field(key).filter(|text| text.len() < 20).and_then(Part::parse);
            let (Some(n), Some(w), Some(h)) = (number(&id, "size:"), part("w"), part("h")) else {
                continue;
            };
            let name = text(entry, "name", 100);
            if name.is_empty() || out.size(&id).is_some() {
                continue;
            }
            let at = entry.str_field("at").and_then(Anchor::from_key).unwrap_or(Anchor::Center);
            out.next = out.next.max(n);
            out.sizes.push(Size { id, name, w, h, at });
        }
        for entry in value.array_field("layouts").into_iter().flatten().take(MOST_LAYOUTS) {
            let (id, name) = (text(entry, "id", 40), text(entry, "name", 100));
            let Some(n) = number(&id, "layout:").filter(|_| !name.is_empty() && out.layout(&id).is_none()) else {
                continue;
            };
            let windows = entry.array_field("windows").into_iter().flatten().take(MOST_WINDOWS);
            let windows: Vec<Placed> = windows.filter_map(placed).collect();
            if windows.is_empty() {
                continue;
            }
            out.next = out.next.max(n);
            out.layouts.push(Layout { id, name, windows });
        }
        out.next = out.next.max(value.num_field("next").filter(|n| *n >= 0.0 && *n < 1e15).unwrap_or(0.0) as u64);
        Ok(out)
    }
}

fn placed(entry: &Json) -> Option<Placed> {
    let count = |key: &str| entry.num_field(key).filter(|n| (0.0..=64.0).contains(n)).unwrap_or(0.0) as u32;
    let area = entry.array_field("area")?;
    let share = |at: usize| area.get(at).and_then(Json::as_f64).map(|n| n as f32);
    tidy(Placed {
        app: entry.str_field("app")?.into(),
        title: entry.str_field("title").unwrap_or_default().chars().take(1_000).collect(),
        display: count("display"),
        displays: count("displays"),
        area: [share(0)?, share(1)?, share(2)?, share(3)?],
        maximized: entry.bool_field("maximized").unwrap_or(false),
        minimized: entry.bool_field("minimized").unwrap_or(false),
    })
}

/// "notepad" for a path, for messages.
pub fn short_name(app: &str) -> String {
    if app.contains('\\') {
        return super::clips::program_name(app);
    }
    let name = file_name(app).split(['_', '!']).next().unwrap_or(app);
    name.rsplit('.').next().unwrap_or(name).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORKS: [Area; 5] = [
        Area { x: 0, y: 0, w: 1920, h: 1040 },
        Area { x: 0, y: 0, w: 1367, h: 727 },
        Area { x: 1920, y: -300, w: 1080, h: 1873 },
        Area { x: -2560, y: -1441, w: 2560, h: 1399 },
        Area { x: -801, y: 13, w: 801, h: 1281 },
    ];
    const BEFORE: Area = Area { x: 100, y: 100, w: 700, h: 500 };

    fn at(id: &str, work: Area, gap: i32, step: u32) -> Area {
        target(&format!("win:{id}"), BEFORE, work, gap, step).unwrap_or_else(|| panic!("{id}"))
    }

    fn holds(room: Area, area: Area) -> bool {
        area.x >= room.x && area.y >= room.y && area.right() <= room.right() && area.bottom() <= room.bottom()
    }

    #[test]
    fn ids_are_unique_and_words_are_there() {
        let ids: std::collections::BTreeSet<_> = TILES.iter().map(|tile| tile.0).collect();
        assert_eq!((ids.len(), TILES.len()), (47, 47));
        assert!(TILES.iter().all(|(id, title, words)| id.starts_with("win:") && !title.is_empty() && !words.is_empty()));
        assert!(TILES.iter().filter(|t| t.1.contains("Centre")).all(|t| t.2.contains("center")));
        for id in ["", "win:", "win:nothing", "left-half", "win:restore", "win:next-display", "size:1"] {
            assert_eq!(target(id, BEFORE, WORKS[0], 0, 0), None, "{id}");
        }
    }

    #[test]
    fn every_tile_stays_inside_everywhere() {
        let odd = [BEFORE, Area::new(-9_000, 9_000, 1, 1), Area::new(i32::MIN, i32::MAX, i32::MAX, i32::MAX), Area::default()];
        for work in WORKS {
            for gap in [0, 8, 31, 5_000, -4] {
                for before in odd {
                    for (id, ..) in TILES {
                        for step in 0..4 {
                            let Some(area) = target_on(id, before, work, gap, step, 144) else { continue };
                            assert!(area.w > 0 && area.h > 0 && holds(work, area), "{id} {work:?} {gap} {area:?}");
                            if !matches!(*id, "win:almost-maximize" | "win:center" | "win:reasonable-size") {
                                assert!(holds(full(work, gap), area), "{id} {work:?} {gap} {area:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    /// The tiles of a line fill it from edge to edge with one gap between.
    fn fills(line: &[Area], work: Area, gap: i32, down: bool) {
        let side = |a: Area| if down { (a.y, a.bottom()) } else { (a.x, a.right()) };
        let (start, end) = side(work);
        assert_eq!(side(line[0]).0, start + gap, "{line:?}");
        assert_eq!(side(line[line.len() - 1]).1, end - gap, "{line:?}");
        for two in line.windows(2) {
            assert_eq!(side(two[1]).0 - side(two[0]).1, gap, "{two:?}");
        }
        let sum: i32 = line.iter().map(|a| side(*a).1 - side(*a).0).sum();
        assert_eq!(sum + gap * (line.len() as i32 + 1), end - start);
        let sizes: Vec<i32> = line.iter().map(|a| side(*a).1 - side(*a).0).collect();
        assert!(sizes.iter().max().unwrap() - sizes.iter().min().unwrap() <= 1 || line.len() == 2, "{sizes:?}");
    }

    #[test]
    fn neighbours_meet_with_exactly_the_gap() {
        for work in WORKS {
            for gap in [0, 8] {
                let tall = work.h > work.w;
                let line = |ids: &[&str], down: bool| {
                    fills(&ids.iter().map(|id| at(id, work, gap, 0)).collect::<Vec<_>>(), work, gap, down);
                };
                line(&["left-half", "right-half"], false);
                line(&["top-half", "bottom-half"], true);
                for side in ["left", "right"] {
                    line(&[&format!("top-{side}-quarter"), &format!("bottom-{side}-quarter")], true);
                }
                for side in ["top", "bottom"] {
                    line(&[&format!("{side}-left-quarter"), &format!("{side}-right-quarter")], false);
                }
                line(&["first-fourth", "second-fourth", "third-fourth", "last-fourth"], tall);
                line(&["first-third", "center-third", "last-third"], tall);
                line(&["first-two-thirds", "last-third"], tall);
                line(&["first-third", "last-two-thirds"], tall);
                if tall {
                    line(&["top-left-sixth", "top-center-sixth", "bottom-left-sixth"], true);
                    line(&["top-right-sixth", "bottom-center-sixth", "bottom-right-sixth"], true);
                    line(&["top-left-sixth", "top-right-sixth"], false);
                    line(&["top-center-sixth", "bottom-center-sixth"], false);
                } else {
                    for side in ["top", "bottom"] {
                        let ids = ["left", "center", "right"].map(|place| format!("{side}-{place}-sixth"));
                        line(&[&ids[0], &ids[1], &ids[2]], false);
                    }
                    line(&["top-center-sixth", "bottom-center-sixth"], true);
                }
                let quarter = at("top-left-quarter", work, gap, 0);
                let half = at("left-half", work, gap, 0);
                assert_eq!((quarter.x, quarter.w), (half.x, half.w));
                let middle = at("center-half", work, gap, 0);
                let (first, last) = (at("first-fourth", work, gap, 0), at("last-fourth", work, gap, 0));
                let ends = if tall { (middle.y - first.bottom(), last.y - middle.bottom()) } else { (middle.x - first.right(), last.x - middle.right()) };
                assert_eq!(ends, (gap, gap));
                assert_eq!(at("maximize", work, gap, 0), full(work, gap));
            }
        }
    }

    #[test]
    fn a_half_goes_to_two_thirds_to_a_third() {
        for work in WORKS {
            for gap in [0, 8] {
                for step in 0..6 {
                    let other = [0, 2, 1][step as usize % 3];
                    let two = [at("left-half", work, gap, step), at("right-half", work, gap, other)];
                    assert_eq!((two[1].x - two[0].right(), two[1].right()), (gap, work.right() - gap));
                    let two = [at("top-half", work, gap, step), at("bottom-half", work, gap, other)];
                    assert_eq!((two[1].y - two[0].bottom(), two[1].bottom()), (gap, work.bottom() - gap));
                }
            }
        }
        let widths = [0, 1, 2, 3].map(|step| at("left-half", WORKS[0], 0, step).w);
        assert_eq!(widths, [960, 1280, 640, 960]);
        assert!(cycles("win:left-half") && !cycles("win:first-third"));
    }

    #[test]
    fn sizes_that_depend_on_the_window() {
        let work = WORKS[0];
        let go = |id: &str, before| target(id, before, work, 0, 0).unwrap();
        assert_eq!(go("win:center", BEFORE), Area::new(610, 270, 700, 500));
        assert_eq!(go("win:move-left", BEFORE), Area::new(0, 100, 700, 500));
        assert_eq!(go("win:move-down", BEFORE), Area::new(100, 540, 700, 500));
        assert_eq!(target("win:move-right", BEFORE, work, 8, 0), Some(Area::new(1212, 100, 700, 500)));
        assert_eq!(go("win:maximize-width", BEFORE), Area::new(0, 100, 1920, 500));
        assert_eq!(go("win:maximize-height", BEFORE), Area::new(100, 0, 700, 1040));
        assert_eq!(go("win:almost-maximize", BEFORE), Area::new(96, 52, 1728, 936));
        assert_eq!(go("win:reasonable-size", BEFORE), Area::new(447, 208, 1025, 624));
        let big = Area::new(0, 0, 3840, 2100);
        let size = |dpi| target_on("win:reasonable-size", BEFORE, big, 0, 0, dpi).map(|a| (a.w, a.h));
        assert_eq!((size(96), size(192)), (Some((1025, 900)), Some((2050, 1260))));
        let larger = go("win:larger", BEFORE);
        assert_eq!((larger.w, larger.h), (892, 604));
        let mut small = BEFORE;
        for _ in 0..20 {
            small = go("win:smaller", small);
        }
        assert_eq!((small.w, small.h), (384, 208));
        assert_eq!(go("win:smaller", Area::new(5, 5, 90, 60)), Area::new(5, 5, 90, 60));
    }

    #[test]
    fn places_move_between_displays() {
        let (one, two) = (WORKS[0], WORKS[3]);
        let half = Area::new(960, 0, 960, 1040);
        assert_eq!(half.carried(one, two), Area::new(-1280, -1441, 1280, 1399));
        assert_eq!(Area::new(1900, 1000, 300, 300).inside(one), Area::new(1620, 740, 300, 300));
        assert_eq!(Area::new(50, 50, 3000, 300).inside(one), Area::new(0, 50, 3000, 300));
        for share in [[f32::NAN; 4], [f32::INFINITY, -1e30, 0.0, 9.0], [1.0; 4]] {
            assert!(WORKS.iter().all(|work| holds(*work, work.part(share))));
        }
    }

    #[test]
    fn own_sizes_are_read_and_placed() {
        assert_eq!(Part::parse(" 50 % "), Some(Part::Percent(50)));
        assert_eq!((Part::parse("800px"), Part::parse("800")), (Some(Part::Pixels(800)), Some(Part::Pixels(800))));
        for no in ["", "%", "0", "0%", "101%", "-5", "1.5", "99999", "é%", "px"] {
            assert_eq!(Part::parse(no), None, "{no}");
        }
        let size = |w, h, at| Size { id: String::new(), name: "x".into(), w, h, at };
        let half = size(Part::Percent(50), Part::Percent(100), Anchor::Left);
        for work in WORKS {
            for gap in [0, 8] {
                assert_eq!(half.area(work, gap), at("left-half", work, gap, 0));
                for anchor in Anchor::ALL {
                    assert_eq!(Anchor::from_key(anchor.key()), Some(anchor));
                    for part in [Part::Percent(1), Part::Percent(100), Part::Pixels(400), Part::Pixels(20_000)] {
                        assert!(holds(full(work, gap), size(part, part, anchor).area(work, gap)));
                    }
                }
            }
        }
        let corner = size(Part::Pixels(800), Part::Pixels(600), Anchor::BottomRight);
        assert_eq!(corner.area(WORKS[0], 8), Area::new(1112, 432, 800, 600));
    }

    fn window(app: &str, title: &str) -> Placed {
        Placed { app: app.into(), title: title.into(), displays: 1, area: [0.0, 0.25, 0.5, 0.5], ..Default::default() }
    }

    #[test]
    fn the_room_comes_back_and_ids_are_never_used_twice() {
        let mut room = Room::default();
        let size = Size { id: String::new(), name: " My  size ".into(), w: Part::Percent(50), h: Part::Pixels(700), at: Anchor::Top };
        let gone = room.save_size(size.clone()).unwrap();
        let kept = room.save_size(size.clone()).unwrap();
        assert_eq!(room.name(&kept), Some("My size"));
        let windows = vec![window("C:\\a.exe", "A\n1"), Placed { maximized: true, display: 1, ..window("Some.App!App", "") }];
        let layout = room.save_layout(Layout { id: String::new(), name: "Work".into(), windows }).unwrap();
        room.remove(&gone);
        let mut again = Room::parse(&Json::parse(&room.json().dump()).unwrap()).unwrap();
        assert_eq!(again, room);
        assert_eq!(again.name(&layout), Some("Work"));
        again.remove(&layout);
        let new = again.save_size(size.clone()).unwrap();
        assert!(new != gone && new != "size:3");
        assert_eq!(again.save_size(Size { id: kept.clone(), name: "Other".into(), ..size.clone() }).unwrap(), kept);
        assert_eq!((again.name(&kept), again.sizes.len()), (Some("Other"), 2));
        assert!(again.save_size(Size { name: " ".into(), ..size.clone() }).is_err());
        assert!(again.save_size(Size { w: Part::Percent(0), ..size }).is_err());
        assert!(again.save_layout(Layout { name: "x".into(), ..Default::default() }).is_err());
    }

    #[test]
    fn only_so_much_is_kept() {
        let mut room = Room::default();
        let size = Size { id: String::new(), name: "x".into(), w: Part::Percent(50), h: Part::Percent(50), at: Anchor::Top };
        let saved = (0..200).filter(|_| room.save_size(size.clone()).is_ok()).count();
        assert_eq!(saved, MOST_SIZES);
        let windows = (0..60).map(|n| window("C:\\a.exe", &n.to_string())).collect();
        let layout = Layout { id: String::new(), name: "y".into(), windows };
        let id = room.save_layout(layout.clone()).unwrap();
        let windows = &room.layout(&id).unwrap().windows;
        assert_eq!((windows.len(), windows[39].title.as_str()), (MOST_WINDOWS, "59"));
        assert_eq!((0..200).filter(|_| room.save_layout(layout.clone()).is_ok()).count(), MOST_LAYOUTS - 1);
    }

    #[test]
    fn a_damaged_file_does_no_harm() {
        for bad in ["[]", "1", "null", "\"x\""] {
            assert!(Room::parse(&Json::parse(bad).unwrap()).is_err());
        }
        let odd = r#"{"next":-1,"sizes":[1,{},{"id":"size:x","name":"a","w":"1%","h":"1%"},
            {"id":"size:4","name":"a","w":"50%","h":"9","at":"nowhere"},{"id":"size:4","name":"b","w":"1%","h":"1%"},
            {"id":"size:04","name":"b","w":"1%","h":"1%"},{"id":"size:18446744073709551615","name":"b","w":"1%","h":"1%"},
            {"id":"size:5","name":"c","w":50,"h":"-3"}],
            "layouts":[{"id":"layout:7","name":"l","windows":[{"app":"C:\\a.exe","area":[1e39,-5,0,"x"]},
            {"app":"C:\\b.exe","area":[9e300,-5,0,1e300],"display":1e9,"title":5},{"app":"","area":[0,0,1,1]},
            {"app":"C:\\c\u0000.exe","area":[0,0,1,1]},{"app":"C:\\d.exe","area":[0]}]},
            {"id":"layout:8","name":"empty","windows":{}}]}"#;
        let mut room = Room::parse(&Json::parse(odd).unwrap()).unwrap();
        assert_eq!((room.sizes.len(), room.sizes[0].at), (1, Anchor::Center));
        assert_eq!((room.layouts.len(), room.layouts[0].windows.len()), (1, 1));
        let window = &room.layouts[0].windows[0];
        assert_eq!((window.display, window.app.as_str()), (0, "C:\\b.exe"));
        assert!(holds(WORKS[0], WORKS[0].part(window.area)));
        let size = room.sizes[0].clone();
        assert_eq!(room.save_size(Size { id: String::new(), ..size }).unwrap(), "size:8");
    }

    #[test]
    fn only_plain_programs_are_started() {
        assert!(may_start("C:\\Windows\\notepad.exe") && may_start("d:\\Émile\\My App\\a.EXE"));
        for no in [
            "", "notepad.exe", "C:notepad.exe", "C:\\a.bat", "C:\\a.exe /x", "C:\\a.lnk", "\\\\server\\a.exe", "\\\\?\\C:\\a.exe",
            "https://a.b/c.exe", "C:\\a\\..\\b.exe", "C:\\a/b.exe", "C:\\a.txt:b.exe", "C:\\\"a.exe", "C:\\a\n.exe", "C:\\.exe\\",
            "Some.App_x!App", "shell:x.exe", "éC:\\a.exe",
        ] {
            assert!(!may_start(no), "{no}");
        }
    }

    #[test]
    fn windows_are_found_by_program_and_title() {
        let wanted = [window("C:\\b.exe", "Mail - Browser"), window("C:\\b.exe", "News - Browser"), window("C:\\n.exe", "x")];
        let open = |list: &[(&str, &str)]| list.iter().map(|(a, t)| (a.to_string(), t.to_string())).collect::<Vec<_>>();
        let list = open(&[("c:\\B.exe", "News today - Browser"), ("C:\\b.exe", "Mail - Browser"), ("C:\\other.exe", "x")]);
        assert_eq!(pair(&wanted, &list), [Some(1), Some(0), None]);
        assert_eq!(pair(&wanted, &open(&[("C:\\b.exe", "News - Browser")])), [None, Some(0), None]);
        assert_eq!(pair(&wanted, &[]), [None, None, None]);
        assert!(same_program("C:\\Chat\\app-1.0.9\\Chat.exe", "C:\\Chat\\app-1.0.12\\chat.exe"));
        assert!(!same_program("C:\\Chat\\app-1\\Chat.exe", "C:\\Chat\\old-1\\Chat.exe"));
        assert!(!same_program("C:\\a1.exe", "C:\\a2.exe") && !same_program("", ""));
        assert_eq!(short_name("C:\\x\\notepad.exe"), "Notepad");
        assert_eq!(short_name("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"), "WindowsCalculator");
    }
}
