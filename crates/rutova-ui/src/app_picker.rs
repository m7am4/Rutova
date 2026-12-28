//! The window that shows the apps of this PC to pick from.

use super::{clean_pasted_text, clipboard_text, dock_index, App, PAUSE_APPS_EDIT};
use crate::layout::Rect;
use crate::motion::Part;
use crate::render::{Component, PURE_BLACK};
use crate::tiles::{self, CARD, HOLLOW, INK, QUIET, TILE, TILE_LIT, WHITE};
use rutova_core::build::safe_link;
use rutova_core::radial::{RadialItem, MAX_RADIAL_ITEMS};
use rutova_core::settings::{normalize_pause_app, MAX_PAUSE_APPS};
use rutova_core::widgets::{format_dock_entries, parse_dock_entries, DockEntry, MAX_DOCK_ENTRIES};
use rutova_win::app_list::{self, Com, START_APP};
use rutova_win::imaging::Still;
use rutova_win::shell_icons::item_icon;
use rutova_win::widget_providers::dock_entry_to_radial;
use std::path::Path;
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT,
    VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    PostMessageW, WM_APP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
};

pub(super) const APPS_MESSAGE: u32 = WM_APP + 51;
pub(super) const PICKER: i32 = -51;
const ROW: f32 = 58.0;
const GAP: f32 = 8.0;
const CAPTION: f32 = 34.0;
const MOST_USED: usize = 6;
const ICON: u32 = 48;
const LONGEST: usize = 80;

/// What the apps are picked for.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Purpose {
    Wheel,
    Dock(String),
    Pause,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Added,
    Used,
    All,
    Site,
}

#[derive(Clone)]
struct Choice {
    title: String,
    kind: String,
    target: String,
    group: Group,
    icon: Option<Arc<Still>>,
}

enum News {
    Apps(Vec<Choice>),
    Icon(String, Still),
}

type Slot = Mutex<Vec<News>>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Spot {
    Outside,
    Card,
    Close,
    Browse,
    Done,
    Bar,
    Tile(usize),
}

pub(super) struct Picker {
    purpose: Purpose,
    choices: Vec<Choice>,
    shown: Vec<usize>,
    query: String,
    select_all: bool,
    note: String,
    loading: bool,
    news: Arc<Slot>,
    scroll: f32,
    hover: Spot,
    pressed: Option<Spot>,
    grabbed: f32,
    /// Where the keyboard is:
    at: Option<Spot>,
}

// Places

struct Places {
    card: Rect,
    close: Rect,
    search: Rect,
    list: Rect,
    browse: Rect,
    done: Rect,
}

fn places(win_w: f32, win_h: f32) -> Places {
    let (w, h) = ((win_w - 48.0).clamp(420.0, 900.0), (win_h - 56.0).clamp(380.0, 720.0));
    let card = Rect::new(((win_w - w) * 0.5).max(0.0), ((win_h - h) * 0.5).max(0.0), w, h);
    let (x, inner) = (card.x + 24.0, w - 48.0);
    let foot = card.bottom() - 64.0;
    Places {
        card,
        close: Rect::new(card.right() - 54.0, card.y + 18.0, 34.0, 34.0),
        search: Rect::new(x, card.y + 66.0, inner, 44.0),
        list: Rect::new(x, card.y + 122.0, inner, foot - 12.0 - card.y - 122.0),
        browse: Rect::new(x, foot, 170.0, 44.0),
        done: Rect::new(x + inner - 150.0, foot, 150.0, 44.0),
    }
}

/// The captions, the tiles and the full height, all counted from the top of the list.
struct Rows {
    captions: Vec<(Group, f32)>,
    tiles: Vec<Rect>,
    height: f32,
}

fn rows(groups: &[Group], captions: bool, width: f32) -> Rows {
    let width = width - 12.0;
    let columns = ((width + GAP) / 250.0).floor().max(1.0);
    let w = (width - GAP * (columns - 1.0)) / columns;
    let mut out = Rows { captions: Vec::new(), tiles: Vec::new(), height: 0.0 };
    let (mut y, mut column, mut last) = (0.0, 0.0, None);
    for group in groups {
        if last != Some(*group) && (captions || last.is_none()) {
            if column > 0.0 {
                y += ROW + GAP;
                column = 0.0;
            }
            if captions {
                out.captions.push((*group, y));
                y += CAPTION;
            }
            last = Some(*group);
        }
        out.tiles.push(Rect::new(column * (w + GAP), y, w, ROW));
        column += 1.0;
        if column >= columns {
            y += ROW + GAP;
            column = 0.0;
        }
    }
    out.height = if column > 0.0 { y + ROW } else { (y - GAP).max(0.0) };
    out
}

/// The tile an arrow key leads to.
fn next_tile(tiles: &[Rect], from: usize, key: u16) -> usize {
    let last = tiles.len().saturating_sub(1);
    let here = tiles[from.min(last)];
    let up = key == VK_UP.0;
    match key {
        k if k == VK_LEFT.0 => from.saturating_sub(1),
        k if k == VK_RIGHT.0 => (from + 1).min(last),
        k if k == VK_HOME.0 => 0,
        k if k == VK_END.0 => last,
        _ => {
            let beyond = |r: &Rect| if up { here.y - r.y } else { r.y - here.y };
            tiles
                .iter()
                .enumerate()
                .filter(|(_, r)| beyond(r) > 1.0)
                .min_by(|(_, a), (_, b)| {
                    let far = |r: &Rect| (beyond(r), (r.x - here.x).abs());
                    far(a).partial_cmp(&far(b)).unwrap_or(std::cmp::Ordering::Equal)
                })
                .map_or(from, |(index, _)| index)
        }
    }
}

// Finding

/// Lower is better, nothing when the words are not there.
fn fits(title: &str, query: &str) -> Option<u8> {
    let (title, query) = (title.to_lowercase(), query.trim().to_lowercase());
    let starts = |word: &str| title.split(|c: char| !c.is_alphanumeric()).any(|part| part.starts_with(word));
    let words: Vec<&str> = query.split_whitespace().collect();
    if title.starts_with(&query) {
        Some(0)
    } else if words.iter().all(|word| starts(word)) {
        Some(1)
    } else if words.iter().all(|word| title.contains(word)) {
        Some(2)
    } else {
        None
    }
}

/// The address when somebody types a website.
fn website(query: &str) -> Option<String> {
    let query = query.trim();
    let bare = query.strip_prefix("https://").or_else(|| query.strip_prefix("http://")).unwrap_or(query);
    let host = bare.split('/').next()?;
    let ending = host.rsplit_once('.')?.1;
    let named = ending.len() >= 2 && ending.chars().all(|c| c.is_ascii_alphabetic());
    let program = ["exe", "lnk", "bat", "cmd", "msi"].contains(&ending.to_ascii_lowercase().as_str());
    let link = format!("https://{bare}");
    (named && !program && safe_link(&link)).then_some(link)
}

impl Purpose {
    fn title(&self) -> &'static str {
        match self {
            Self::Wheel => "Apps on the wheel",
            Self::Dock(_) => "Apps in the dock",
            Self::Pause => "Pause while you use",
        }
    }

    fn most(&self) -> usize {
        match self {
            Self::Wheel => MAX_RADIAL_ITEMS,
            Self::Dock(_) => MAX_DOCK_ENTRIES,
            Self::Pause => MAX_PAUSE_APPS,
        }
    }
}

impl Picker {
    fn filter(&mut self) {
        let query = self.query.trim().to_string();
        self.choices.retain(|choice| choice.group != Group::Site);
        if query.is_empty() {
            self.shown = (0..self.choices.len()).collect();
            self.shown.sort_by_key(|&index| self.choices[index].group);
            return;
        }
        let mut found: Vec<(u8, usize)> = self
            .choices
            .iter()
            .enumerate()
            .filter_map(|(index, choice)| Some((fits(&choice.title, &query)?, index)))
            .collect();
        found.sort();
        self.shown = found.into_iter().map(|(_, index)| index).collect();
        if self.purpose != Purpose::Pause {
            if let Some(link) = website(&query) {
                if !self.choices.iter().any(|choice| choice.target == link) {
                    let title = link.trim_start_matches("https://").trim_end_matches('/').to_string();
                    self.shown.push(self.choices.len());
                    self.choices.push(Choice { title, kind: "url".into(), target: link, group: Group::Site, icon: None });
                }
            }
        }
    }

    fn rows(&self, width: f32) -> Rows {
        let groups: Vec<Group> = self.shown.iter().map(|&index| self.choices[index].group).collect();
        rows(&groups, self.query.trim().is_empty(), width)
    }

    fn furthest(&self, list: Rect) -> f32 {
        (self.rows(list.w).height - list.h).max(0.0)
    }

    /// The scroll bar's handle.
    fn handle(&self, list: Rect, scroll: f32) -> Option<Rect> {
        let height = self.rows(list.w).height;
        (height > list.h).then(|| {
            let h = (list.h * list.h / height).max(36.0);
            let share = (scroll / (height - list.h)).clamp(0.0, 1.0);
            Rect::new(list.right() - 5.0, list.y + share * (list.h - h), 5.0, h)
        })
    }

    fn spot(&self, p: &Places, x: f32, y: f32) -> Spot {
        if !p.card.contains(x, y) {
            return Spot::Outside;
        }
        for (rect, spot) in [(p.close, Spot::Close), (p.browse, Spot::Browse), (p.done, Spot::Done)] {
            if rect.contains(x, y) {
                return spot;
            }
        }
        if !p.list.contains(x, y) {
            return Spot::Card;
        }
        if x > p.list.right() - 11.0 {
            return Spot::Bar;
        }
        let (x, y) = (x - p.list.x, y - p.list.y + self.scroll);
        self.rows(p.list.w).tiles.iter().position(|tile| tile.contains(x, y)).map_or(Spot::Card, Spot::Tile)
    }
}

// Reading the PC

/// Every app, and the name its icon is asked by.
fn read_apps(pause: bool) -> Vec<(Choice, String)> {
    let apps = app_list::list().unwrap_or_default();
    let used = rutova_win::habits::read(apps.iter().map(|app| (app.target.as_str(), app.target.as_str())));
    let mut order: Vec<(&str, f64)> = used.iter().map(|(target, used)| (target.as_str(), used.count)).collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut out: Vec<(Choice, String)> = Vec::new();
    let mut add = |app: &app_list::Installed, group: Group| {
        let program = app.path.as_deref().and_then(normalize_pause_app).filter(|name| name.ends_with(".exe"));
        let name = format!("{START_APP}{}", app.target);
        let target = match (pause, program) {
            (false, _) => name.clone(),
            (true, Some(program)) if program != "explorer.exe" => program,
            _ => return,
        };
        if !out.iter().any(|(choice, _)| choice.target == target) {
            out.push((Choice { title: app.title.clone(), kind: "app".into(), target, group, icon: None }, name));
        }
    };
    for (target, _) in order.iter().take(MOST_USED) {
        if let Some(app) = apps.iter().find(|app| app.target == *target) {
            add(app, Group::Used);
        }
    }
    for app in &apps {
        add(app, Group::All);
    }
    out
}

/// Icons come one by one, and stop when the window is closed.
fn read_all(pause: bool, mut tell: impl FnMut(News) -> bool) {
    let _com = Com::new();
    let (choices, names): (Vec<Choice>, Vec<String>) = read_apps(pause).into_iter().unzip();
    let targets: Vec<String> = choices.iter().map(|choice| choice.target.clone()).collect();
    if !tell(News::Apps(choices)) {
        return;
    }
    for (target, name) in targets.into_iter().zip(names) {
        if let Some(still) = item_icon(&name, ICON) {
            if !tell(News::Icon(target, still)) {
                return;
            }
        }
    }
}

/// Apps for pictures that must not show a real PC.
fn made_up() -> Vec<Choice> {
    let names = [
        "Browser", "Music", "Photos", "Calculator", "Calendar", "Camera", "Clock", "Files", "Games", "Mail", "Maps",
        "Movies", "Notes", "Paint", "Recorder", "Settings", "Store", "Terminal", "Weather", "Writer",
    ];
    let group = |index: usize| if index < 3 { Group::Used } else { Group::All };
    let made = |(index, name): (usize, &&str)| Choice {
        title: name.to_string(),
        kind: "app".into(),
        target: format!("{START_APP}{name}"),
        group: group(index),
        icon: None,
    };
    names.iter().enumerate().map(made).collect()
}

// The window in the app

impl App {
    pub(super) fn open_picker(&mut self, purpose: Purpose) {
        self.popup = 0;
        let pause = purpose == Purpose::Pause;
        let news: Arc<Slot> = Arc::default();
        self.picker = Some(Picker {
            purpose,
            choices: Vec::new(),
            shown: Vec::new(),
            query: String::new(),
            select_all: false,
            note: String::new(),
            loading: true,
            news: Arc::clone(&news),
            scroll: 0.0,
            hover: Spot::Card,
            pressed: None,
            grabbed: 0.0,
            at: None,
        });
        self.motion.jump((PICKER, 0, Part::Scroll), 0.0);
        self.repaint();
        if self.still_capture {
            let tell = |one: News| {
                news.lock().map(|mut place| place.push(one)).is_ok()
            };
            if std::env::var_os("RUTOVA_CAPTURE_REAL").is_some() {
                read_all(pause, tell);
            } else {
                let _ = { tell }(News::Apps(made_up()));
            }
            self.take_apps();
            return;
        }
        let (raw, place) = (self.window.0 as isize, Arc::downgrade(&news));
        std::thread::spawn(move || {
            read_all(pause, |one| {
                let Some(slot) = place.upgrade() else { return false };
                let first = slot.lock().map(|mut news| {
                    news.push(one);
                    news.len() == 1
                });
                if first.unwrap_or(false) {
                    let _ = unsafe { PostMessageW(Some(HWND(raw as *mut _)), APPS_MESSAGE, WPARAM(0), LPARAM(0)) };
                }
                true
            });
        });
    }

    pub(super) fn close_picker(&mut self) {
        let Some(picker) = self.picker.take() else {
            return;
        };
        for still in picker.choices.iter().filter_map(|choice| choice.icon.as_ref()) {
            self.canvas.remove_image(still.id);
        }
        self.enabled();
        self.repaint();
    }

    pub(super) fn take_apps(&mut self) {
        let Some(picker) = &self.picker else { return };
        let news = picker.news.lock().map(|mut place| std::mem::take(&mut *place)).unwrap_or_default();
        let mut whole = false;
        for one in news {
            match one {
                News::Apps(apps) => {
                    let added = self.added_elsewhere(&apps);
                    let Some(picker) = &mut self.picker else { return };
                    picker.choices = added.into_iter().chain(apps).collect();
                    picker.loading = false;
                    picker.filter();
                    whole = true;
                }
                News::Icon(target, still) => {
                    let Some(picker) = &mut self.picker else { return };
                    if let Some(choice) = picker.choices.iter_mut().find(|choice| choice.target == target) {
                        choice.icon = Some(Arc::new(still));
                    }
                }
            }
        }
        if whole {
            self.repaint();
        } else {
            self.repaint_area(places(self.scene.width, self.scene.height).list);
        }
    }

    /// What is there already but is not in the list of apps, such as folders and websites.
    fn added_elsewhere(&mut self, apps: &[Choice]) -> Vec<Choice> {
        let items: Vec<RadialItem> = match self.picker.as_ref().map(|picker| picker.purpose.clone()) {
            Some(Purpose::Wheel) => self.radial.items.clone(),
            Some(Purpose::Dock(uid)) => self
                .dock_entries(&uid)
                .iter()
                .map(|entry| RadialItem::new("dock", &entry.label, &entry.target, "", "app"))
                .collect(),
            Some(Purpose::Pause) => {
                let named = |name: &String| RadialItem::new("pause", name.trim_end_matches(".exe"), name, "", "app");
                self.settings.behavior.pause_apps.iter().map(named).collect()
            }
            None => Vec::new(),
        };
        items
            .into_iter()
            .filter(|item| !apps.iter().any(|app| app.target == item.target))
            .map(|item| self.choice_of(&item))
            .collect()
    }

    fn choice_of(&mut self, item: &RadialItem) -> Choice {
        let looks = if item.kind == "app" { dock_entry_to_radial(0, &item.label, &item.target) } else { item.clone() };
        Choice {
            title: item.label.clone(),
            kind: item.kind.clone(),
            target: item.target.clone(),
            group: Group::Added,
            icon: self.radial_icons.get_or_load(&looks),
        }
    }

    fn dock_entries(&self, uid: &str) -> Vec<DockEntry> {
        dock_index(&self.widgets, uid).map_or(Vec::new(), |index| parse_dock_entries(&self.widgets.widgets[index].param))
    }

    /// The targets that are ticked.
    fn picked_targets(&self) -> Vec<String> {
        match self.picker.as_ref().map(|picker| &picker.purpose) {
            Some(Purpose::Wheel) => self.radial.items.iter().map(|item| item.target.clone()).collect(),
            Some(Purpose::Dock(uid)) => self.dock_entries(uid).into_iter().map(|entry| entry.target).collect(),
            Some(Purpose::Pause) => self.settings.behavior.pause_apps.clone(),
            None => Vec::new(),
        }
    }

    /// Adds the app, or takes it out again.
    fn turn_choice(&mut self, shown: usize) {
        let picked = self.picked_targets();
        let Some(picker) = &mut self.picker else { return };
        let Some(&index) = picker.shown.get(shown) else { return };
        let choice = picker.choices[index].clone();
        let there = picked.iter().position(|target| *target == choice.target);
        let most = picker.purpose.most();
        picker.note.clear();
        if there.is_none() && picked.len() >= most {
            picker.note = format!("{most} is the most. Take one out first.");
            self.repaint();
            return;
        }
        if choice.group == Group::Site {
            picker.choices[index].group = Group::Added;
        }
        match picker.purpose.clone() {
            Purpose::Wheel => match there {
                Some(at) => self.remove_from_wheel(at as i32),
                None => self.add_to_wheel(&choice.kind, &choice.title, &choice.target),
            },
            Purpose::Dock(uid) => {
                let mut entries = self.dock_entries(&uid);
                match there {
                    Some(at) => drop(entries.remove(at)),
                    None => entries.push(DockEntry { label: choice.title, target: choice.target }),
                }
                if let Some(at) = dock_index(&self.widgets, &uid) {
                    self.widgets.widgets[at].param = format_dock_entries(&entries);
                    self.wgt_loaded_uid.clear();
                    self.widgets_changed();
                }
            }
            Purpose::Pause => {
                let apps = &mut self.settings.behavior.pause_apps;
                match there {
                    Some(at) => drop(apps.remove(at)),
                    None => apps.push(choice.target),
                }
                let text = rutova_core::settings::format_pause_apps_csv(apps);
                if let Some(edit) = self.control_mut(PAUSE_APPS_EDIT) {
                    (edit.text, edit.select_all) = (text, false);
                }
                self.set_controls();
                self.save();
                if self.running {
                    self.job("settings", false);
                }
            }
        }
        self.repaint();
    }

    fn browse_for_app(&mut self) {
        let Some(purpose) = self.picker.as_ref().map(|picker| picker.purpose.clone()) else { return };
        let Some(path) = self.choose_radial_app(purpose == Purpose::Pause) else { return };
        let title = Path::new(&path).file_stem().and_then(|name| name.to_str()).unwrap_or("App").trim().to_string();
        let mut choice = self.choice_of(&RadialItem::new("file", &title, &path, "", "app"));
        if purpose == Purpose::Pause {
            let Some(program) = normalize_pause_app(&path) else { return };
            choice.target = program;
        }
        let there = self.picked_targets().contains(&choice.target);
        let Some(picker) = &mut self.picker else { return };
        picker.query.clear();
        let index = match picker.choices.iter().position(|one| one.target == choice.target) {
            Some(index) => index,
            None => {
                picker.choices.insert(0, choice);
                0
            }
        };
        picker.filter();
        let shown = picker.shown.iter().position(|&one| one == index).unwrap_or(0);
        self.show_tile(shown);
        if !there {
            self.turn_choice(shown);
        }
        self.repaint();
    }

    fn act_in_picker(&mut self, spot: Spot) {
        match spot {
            Spot::Close | Spot::Done => self.close_picker(),
            Spot::Browse => self.browse_for_app(),
            Spot::Tile(index) => self.turn_choice(index),
            _ => {}
        }
    }

    // Mouse and keys

    pub(super) fn picker_pointer(&mut self, message: u32, x: f32, y: f32) {
        let p = places(self.scene.width, self.scene.height);
        let Some(picker) = &mut self.picker else { return };
        let spot = picker.spot(&p, x, y);
        match message {
            WM_MOUSEMOVE if picker.pressed == Some(Spot::Bar) => {
                let furthest = picker.furthest(p.list);
                if let Some(handle) = picker.handle(p.list, picker.scroll) {
                    let share = (y - picker.grabbed - p.list.y) / (p.list.h - handle.h).max(1.0);
                    picker.scroll = share.clamp(0.0, 1.0) * furthest;
                    self.motion.jump((PICKER, 0, Part::Scroll), picker.scroll);
                    self.repaint_area(p.list);
                }
            }
            WM_MOUSEMOVE => {
                if picker.hover != spot {
                    picker.hover = spot;
                    self.repaint_area(p.card);
                }
            }
            WM_LBUTTONDOWN => {
                picker.pressed = Some(spot);
                picker.at = None;
                if spot == Spot::Bar {
                    if let Some(handle) = picker.handle(p.list, picker.scroll) {
                        let inside = y >= handle.y && y <= handle.bottom();
                        picker.grabbed = if inside { y - handle.y } else { handle.h / 2.0 };
                    }
                }
                unsafe { SetCapture(self.window) };
                if spot == Spot::Bar {
                    self.picker_pointer(WM_MOUSEMOVE, x, y);
                }
                self.repaint_area(p.card);
            }
            WM_LBUTTONUP => {
                let pressed = picker.pressed.take();
                unsafe {
                    let _ = ReleaseCapture();
                }
                if pressed == Some(spot) {
                    if spot == Spot::Outside {
                        self.close_picker();
                    } else {
                        self.act_in_picker(spot);
                    }
                }
                self.repaint();
            }
            _ => {}
        }
    }

    pub(super) fn picker_glides(&self) {
        if self.picker.is_some() {
            self.repaint_area(places(self.scene.width, self.scene.height).list);
        }
    }

    pub(super) fn picker_left(&mut self) {
        if let Some(picker) = &mut self.picker {
            picker.hover = Spot::Card;
            self.repaint();
        }
    }

    pub(super) fn picker_wheel(&mut self, raw: i32) {
        let list = places(self.scene.width, self.scene.height).list;
        let Some(picker) = &mut self.picker else { return };
        let to = (picker.scroll - raw as f32 / 120.0 * (ROW + GAP) * 1.5).clamp(0.0, picker.furthest(list));
        if to != picker.scroll {
            picker.scroll = to;
            picker.hover = Spot::Card;
            self.repaint_area(list);
        }
    }

    fn show_tile(&mut self, index: usize) {
        let list = places(self.scene.width, self.scene.height).list;
        let Some(picker) = &mut self.picker else { return };
        if let Some(tile) = picker.rows(list.w).tiles.get(index) {
            let top = if index == 0 { 0.0 } else { tile.y - 4.0 };
            picker.scroll = picker.scroll.max(tile.bottom() + 4.0 - list.h).min(top).max(0.0);
        }
    }

    fn typed_in_picker(&mut self, change: impl FnOnce(&mut String)) {
        let Some(picker) = &mut self.picker else { return };
        if std::mem::take(&mut picker.select_all) {
            picker.query.clear();
        }
        change(&mut picker.query);
        picker.note.clear();
        picker.filter();
        picker.scroll = 0.0;
        picker.at = (!picker.query.trim().is_empty() && !picker.shown.is_empty()).then_some(Spot::Tile(0));
        self.motion.jump((PICKER, 0, Part::Scroll), 0.0);
        self.repaint();
    }

    pub(super) fn picker_character(&mut self, letter: char) {
        let had_all = self.picker.as_ref().is_some_and(|picker| picker.select_all);
        match letter {
            '\u{8}' => self.typed_in_picker(|query| {
                if !had_all {
                    query.pop();
                }
            }),
            ' '.. => self.typed_in_picker(|query| {
                if query.chars().count() < LONGEST {
                    query.push(letter);
                }
            }),
            _ => {}
        }
    }

    pub(super) fn picker_key(&mut self, key: u32) {
        let down = |key: u16| unsafe { GetKeyState(key as i32) } < 0;
        let list = places(self.scene.width, self.scene.height).list;
        let key = key as u16;
        if down(VK_CONTROL.0) {
            if key == b'V' as u16 {
                if let Some(raw) = clipboard_text(self.window) {
                    let text = clean_pasted_text(&raw, LONGEST);
                    self.typed_in_picker(|query| query.push_str(&text));
                }
            } else if key == b'A' as u16 {
                if let Some(picker) = &mut self.picker {
                    picker.select_all = !picker.query.is_empty();
                }
                self.repaint();
            }
            return;
        }
        let Some(picker) = &mut self.picker else { return };
        let on = if let Some(Spot::Tile(index)) = picker.at { Some(index) } else { None };
        if key == VK_ESCAPE.0 {
            if picker.query.is_empty() {
                self.close_picker();
            } else {
                self.typed_in_picker(String::clear);
            }
        } else if key == VK_RETURN.0 {
            if let Some(spot) = picker.at {
                picker.select_all = on.is_some() && !picker.query.is_empty();
                self.act_in_picker(spot);
            }
        } else if key == VK_TAB.0 {
            let mut stops = vec![Spot::Browse, Spot::Done, Spot::Close];
            if !picker.shown.is_empty() {
                stops.insert(0, Spot::Tile(on.unwrap_or(0)));
            }
            let step = if down(VK_SHIFT.0) { stops.len() - 1 } else { 1 };
            let now = picker.at.and_then(|at| stops.iter().position(|stop| *stop == at));
            picker.at = Some(now.map_or(stops[0], |now| stops[(now + step) % stops.len()]));
            self.repaint();
        } else if key == VK_NEXT.0 || key == VK_PRIOR.0 {
            let page = if key == VK_NEXT.0 { list.h - ROW } else { ROW - list.h };
            picker.scroll = (picker.scroll + page).clamp(0.0, picker.furthest(list));
            self.repaint_area(list);
        } else if [VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_HOME, VK_END].iter().any(|arrow| arrow.0 == key)
            && !picker.shown.is_empty()
        {
            let tiles = picker.rows(list.w).tiles;
            let to = on.map_or(0, |on| next_tile(&tiles, on, key));
            picker.at = Some(Spot::Tile(to));
            self.show_tile(to);
            self.repaint();
        }
    }

    // Drawing

    pub(super) fn paint_picker(&mut self) {
        let picked = self.picked_targets();
        let Some(picker) = &self.picker else { return };
        let (win_w, win_h) = (self.scene.width, self.scene.height);
        let p = places(win_w, win_h);
        let c = &mut self.canvas;
        c.offset(0.0, 0.0);
        c.fill_rgba(Rect::new(0.0, 0.0, win_w, win_h), PURE_BLACK, 0.66, 0.0);
        c.fill(p.card, CARD, 22.0);
        let title = Rect::new(p.search.x, p.card.y + 18.0, p.search.w - 150.0, 34.0);
        c.label(picker.purpose.title(), title, 21.0, WHITE, true, false);
        let count = format!("{} of {}", picked.len(), picker.purpose.most());
        let wide = c.text_width(&count, 12.0, false) + 4.0;
        c.label(&count, Rect::new(p.close.x - wide - 12.0, p.close.y, wide, p.close.h), 12.0, QUIET, false, false);

        c.fill(p.search, HOLLOW, tiles::round(p.search.h));
        c.symbol('\u{E721}', Rect::new(p.search.x + 14.0, p.search.y, 18.0, p.search.h), 15.0, QUIET);
        let typed = Rect::new(p.search.x + 44.0, p.search.y, p.search.w - 60.0, p.search.h);
        let end = c.text_width(&picker.query, 13.0, false).min(typed.w);
        if picker.select_all {
            c.fill(Rect::new(typed.x - 3.0, typed.y + 10.0, end + 6.0, typed.h - 20.0), 0x4C4C50, 5.0);
        } else {
            c.line(typed.x + end + 1.0, typed.y + 13.0, typed.x + end + 1.0, typed.bottom() - 13.0, WHITE, 1.2);
        }
        if picker.query.is_empty() {
            c.label("Search your apps", Rect::new(typed.x + 6.0, typed.y, typed.w - 6.0, typed.h), 13.0, QUIET, false, false);
        } else {
            c.label(&picker.query, typed, 13.0, WHITE, false, false);
        }

        let rows = picker.rows(p.list.w);
        let scroll = self.motion.at((PICKER, 0, Part::Scroll), picker.scroll);
        c.clip(p.list);
        let place = |r: Rect| Rect::new(p.list.x + r.x, p.list.y + r.y - scroll, r.w, r.h);
        let visible = |r: &Rect| r.bottom() > p.list.y && r.y < p.list.bottom();
        for (group, y) in &rows.captions {
            let r = place(Rect::new(2.0, *y, p.list.w - 20.0, CAPTION - 8.0));
            let name = match group {
                Group::Added => "Added",
                Group::Used => "Used most",
                _ => "All apps",
            };
            if visible(&r) {
                c.label(name, r, 12.0, QUIET, true, false);
            }
        }
        for (index, (tile, &choice)) in rows.tiles.iter().zip(&picker.shown).enumerate() {
            let r = place(*tile);
            if !visible(&r) {
                continue;
            }
            let choice = &picker.choices[choice];
            let spot = Spot::Tile(index);
            let on = picked.contains(&choice.target);
            let press = picker.pressed == Some(spot) && picker.hover == spot;
            let r = if press { Rect::new(r.x + 1.5, r.y + 1.5, r.w - 3.0, r.h - 3.0) } else { r };
            let lit = picker.hover == spot;
            c.fill(r, if on { WHITE } else if lit { TILE_LIT } else { TILE }, tiles::round(ROW));
            let ink = if on { INK } else { WHITE };
            if picker.at == Some(spot) {
                let inside = Rect::new(r.x + 3.0, r.y + 3.0, r.w - 6.0, r.h - 6.0);
                c.border(inside, ink, 1.6, tiles::round(ROW) - 3.0);
            }
            let icon = Rect::new(r.x + 12.0, r.y + (r.h - 34.0) / 2.0, 34.0, 34.0);
            if let Some(still) = &choice.icon {
                c.image(still, icon, false, false);
            } else if choice.kind == "url" {
                c.symbol('\u{E774}', icon, 22.0, ink);
            } else {
                let first: String = choice.title.chars().take(1).flat_map(char::to_uppercase).collect();
                c.fill(icon, if on { 0xE2E2E4 } else { TILE_LIT }, 9.0);
                c.label(&first, icon, 14.0, ink, true, true);
            }
            let name = Rect::new(icon.right() + 11.0, r.y, r.right() - icon.right() - 46.0, r.h);
            c.label(&choice.title, name, 12.5, ink, true, false);
            let (x, y) = (r.right() - 22.0, r.y + r.h / 2.0);
            if on {
                c.line(x - 6.0, y, x - 1.5, y + 4.5, ink, 2.0);
                c.line(x - 1.5, y + 4.5, x + 7.0, y - 5.0, ink, 2.0);
            } else if lit {
                c.line(x - 5.0, y, x + 6.0, y, ink, 1.8);
                c.line(x + 0.5, y - 5.5, x + 0.5, y + 5.5, ink, 1.8);
            }
        }
        if picker.shown.is_empty() {
            let text = match (picker.loading, picker.purpose == Purpose::Pause) {
                (true, _) => "Looking at your apps…",
                (_, true) => "No app has this name. Browse for its file instead.",
                _ => "No app has this name. Type a website, or browse for a file.",
            };
            c.label(text, Rect::new(p.list.x, p.list.y + 24.0, p.list.w, 30.0), 13.0, QUIET, false, true);
        }
        c.unclip();
        if let Some(handle) = picker.handle(p.list, scroll) {
            let held = picker.pressed == Some(Spot::Bar) || picker.hover == Spot::Bar;
            c.fill(handle, if held { WHITE } else { 0x6A6A70 }, 2.5);
        }

        let note = Rect::new(p.browse.right() + 16.0, p.browse.y, p.done.x - p.browse.right() - 32.0, p.browse.h);
        c.label(&picker.note, note, 12.0, WHITE, false, true);
        for (spot, r, id, label) in [
            (Spot::Browse, p.browse, 0, "Browse for a file"),
            (Spot::Done, p.done, 0, "Done"),
            (Spot::Close, p.close, 290, ""),
        ] {
            let share = |yes: bool| if yes { 1.0 } else { 0.0 };
            let button = Component {
                id,
                label: label.into(),
                enabled: true,
                primary: spot == Spot::Done,
                focus: picker.at == Some(spot),
                hover_t: share(picker.hover == spot),
                press_t: share(picker.pressed == Some(spot) && picker.hover == spot),
                ..Default::default()
            };
            tiles::button(c, r, &button);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picker(names: &[&str]) -> Picker {
        let choice = |name: &&str| Choice {
            title: name.to_string(),
            kind: "app".into(),
            target: format!("{START_APP}{name}"),
            group: Group::All,
            icon: None,
        };
        Picker {
            purpose: Purpose::Wheel,
            choices: names.iter().map(choice).collect(),
            shown: Vec::new(),
            query: String::new(),
            select_all: false,
            note: String::new(),
            loading: false,
            news: Arc::default(),
            scroll: 0.0,
            hover: Spot::Card,
            pressed: None,
            grabbed: 0.0,
            at: None,
        }
    }

    fn found(picker: &mut Picker, query: &str) -> Vec<String> {
        picker.query = query.into();
        picker.filter();
        picker.shown.iter().map(|&index| picker.choices[index].title.clone()).collect()
    }

    #[test]
    fn typing_finds_apps_with_the_best_first() {
        let mut all = picker(&["Adobe Photoshop", "Photos", "Visual Studio Code", "Telephoto"]);
        assert_eq!(found(&mut all, "photo"), ["Photos", "Adobe Photoshop", "Telephoto"]);
        assert_eq!(found(&mut all, "code vis"), ["Visual Studio Code"]);
        assert_eq!(found(&mut all, "nothing").len(), 0);
        assert_eq!(found(&mut all, "  ").len(), 4);
    }

    #[test]
    fn a_typed_website_can_be_added() {
        assert_eq!(website("youtube.com").as_deref(), Some("https://youtube.com"));
        assert_eq!(website("http://a.org/b").as_deref(), Some("https://a.org/b"));
        for no in ["youtube", "game.exe", "v1.2", "192.168.1.1", "a b.com", ""] {
            assert_eq!(website(no), None, "{no}");
        }
        let mut all = picker(&["Mail"]);
        assert_eq!(found(&mut all, "youtube.com"), ["youtube.com"]);
        assert_eq!(found(&mut all, ""), ["Mail"]);
        all.purpose = Purpose::Pause;
        assert_eq!(found(&mut all, "youtube.com").len(), 0);
    }

    #[test]
    fn tiles_never_overlap_and_stay_in_the_list() {
        let groups = [Group::Added, Group::Used, Group::Used, Group::Used, Group::Used, Group::All, Group::All];
        for (w, h) in [(640.0, 440.0), (1100.0, 660.0), (1920.0, 1080.0)] {
            let p = places(w, h);
            assert!(p.card.x >= 0.0 && p.card.right() <= w && p.card.y >= 0.0 && p.card.bottom() <= h);
            assert!(p.list.bottom() < p.browse.y && p.browse.right() < p.done.x && p.list.h > ROW * 2.0);
            let rows = rows(&groups, true, p.list.w);
            assert_eq!(rows.captions.len(), 3);
            for (index, a) in rows.tiles.iter().enumerate() {
                assert!(a.right() <= p.list.w - 11.0 && a.bottom() <= rows.height + 0.1);
                for b in &rows.tiles[index + 1..] {
                    assert!(a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y);
                }
            }
        }
    }

    #[test]
    fn arrows_walk_over_uneven_rows() {
        let groups = [Group::Used, Group::Used, Group::All, Group::All, Group::All, Group::All];
        let tiles = rows(&groups, true, 780.0).tiles;
        assert_eq!(next_tile(&tiles, 1, VK_DOWN.0), 3);
        assert_eq!(next_tile(&tiles, 4, VK_UP.0), 1);
        assert_eq!(next_tile(&tiles, 0, VK_UP.0), 0);
        assert_eq!(next_tile(&tiles, 5, VK_RIGHT.0), 5);
        assert_eq!(next_tile(&tiles, 2, VK_END.0), 5);
    }

    #[test]
    fn this_pc_has_apps_to_show() {
        let started = std::time::Instant::now();
        let apps = read_apps(false);
        println!("{} apps in {:?}", apps.len(), started.elapsed());
        assert!(apps.len() > 20 && apps.iter().all(|(app, _)| app.target.starts_with(START_APP)));
        assert!(apps.iter().all(|(app, _)| rutova_core::radial::validate_radial_target("app", &app.target).is_ok()));
        let programs = read_apps(true);
        assert!(!programs.is_empty() && programs.iter().all(|(app, _)| app.target.ends_with(".exe")));
    }
}
