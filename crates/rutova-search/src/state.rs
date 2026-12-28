//! What the panel shows and how it answers to keys.

use crate::online::{Card, Web};
use crate::pages::{Form, Page};
use crate::tools::{FocusDo, NoteDo, Output};
use rutova_core::search::focus::{Plan, Rooms};
use rutova_core::search::scripts::Script;
use rutova_core::radial::TriggerBinding;
use rutova_core::search::calc::{answer, Answer, Clock};
use rutova_core::search::commands::{command, web_address, web_search};
use rutova_core::search::clips::Clips;
use rutova_core::search::edit::LineEdit;
use rutova_core::search::files::{FileKind, Found};
use rutova_core::search::online::{translate, Ask, LANGUAGES};
use rutova_core::search::shelf::{Shelf, Snippet};
use rutova_core::search::tiles::Room;
use rutova_core::search::book::QUITS;
use rutova_core::search::{home, search, Item, ItemKind, SearchBook, SearchSettings};

const KEEP_TEXT: i64 = 90_000;
pub const SAVE_HOTKEY: i64 = 1_500;
const NOTE_TIME: i64 = 4_000;
const MOST_ROWS: usize = 50;
const PAGE: isize = 7;
const SUGGESTED: usize = 5;
const STARTERS: [&str; 6] =
    ["rutova:open", "ms-settings:", "cmd:show-desktop", "cmd:lock", "cmd:dark-mode", "rutova:next"];

#[derive(Debug, Clone, Default)]
pub struct Extra {
    pub store: bool,
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Heading(&'static str),
    Answer,
    Item(usize),
    Address(String),
    Web,
    Clip(u64),
    Emoji(usize),
    New,
    Off,
    File(usize),
    AskFiles,
    Note(usize),
    Group(usize),
    Output,
    Board,
    Date(i64),
    Event(usize),
    Card(Card),
    AskTranslate(String, Option<&'static str>),
}

impl Row {
    pub fn is_heading(&self) -> bool {
        matches!(self, Row::Heading(_) | Row::Date(_))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Go {
    Open(String),
    Admin(String),
    Folder(String),
    Uninstall,
    Address(String),
    Copy(String),
    Preferences,
    PasteClip { id: u64, plain: bool },
    CopyClip(u64),
    ShowFile(String),
    Type(String),
    Snippet { id: String, values: Vec<(String, String)>, copy: bool },
    Link { id: String, values: Vec<(String, String)>, copy: bool },
    Import { links: bool },
    Export { links: bool },
    File { path: String, how: FileDo },
    SaveLayout(String),
    Note(NoteDo),
    Focus(FocusDo),
    Script { path: String, values: Vec<String> },
    StopScript,
    PlayPause,
    NewScript { title: String, kind: &'static str },
    DeleteClips,
    DeleteShelf(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileDo {
    Open,
    OpenWith,
    Copy,
    Recycle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    None,
    Redraw,
    Close,
    Run(Go),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    PageUp,
    PageDown,
    Enter,
    Second,
    Esc,
    Tab,
    BackTab,
    Actions,
    Filter,
    Shortcut(&'static str),
    Configure,
    Preferences,
    Card(usize),
    Left { word: bool, select: bool },
    Right { word: bool, select: bool },
    Home { select: bool },
    End { select: bool },
    Backspace { word: bool },
    Delete { word: bool },
    SelectAll,
    Undo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Main,
    Copy,
    Admin,
    Folder,
    Favourite,
    FavouriteUp,
    FavouriteDown,
    Alias,
    Hotkey,
    CopyName,
    CopyPath,
    Uninstall,
    Hide,
    Reset,
    Preferences,
    PastePlain,
    OpenCopied,
    Pin,
    SaveSnippet,
    Ignore,
    Delete,
    DeleteAll,
    Tones,
    UsualTone,
    Tone(u8),
    SetTone(u8),
    Words,
    CopyCode,
    Filter(usize),
    New,
    Edit,
    Duplicate,
    OpenWith,
    LookInside,
    MakeLink,
    LeaveOut,
    CopyFile,
    With(Option<usize>),
    AutoQuit,
    QuitAfter(u32),
    Apps,
    GroupApp(usize),
    Again,
    Paste,
    FromMenu,
    From(Option<usize>),
    Turn,
    DropMenu,
    Drop(usize),
}

#[derive(Debug, Clone)]
pub struct Menu {
    pub line: LineEdit,
    pub acts: Vec<(Act, String, &'static str)>,
    pub picked: usize,
    pub top: bool,
}

#[derive(Debug, Clone)]
pub struct Recorder {
    pub id: String,
    pub held: String,
    pub key: Option<TriggerBinding>,
    pub problem: String,
    pub since: i64,
}

#[derive(Debug, Clone)]
pub enum Layer {
    Actions(Menu),
    Ask { go: Go, question: String, yes: bool, since: i64 },
    Alias { id: String, line: LineEdit, problem: String },
    Hotkey(Recorder),
    Form(Form),
}

/// Typed first, these look only for folders or only on the web.
const FOLDER_SIGN: char = '/';
const WEB_SIGN: char = '!';

#[derive(Default)]
pub struct State {
    pub items: Vec<Item>,
    pub extra: Vec<Extra>,
    pub running: Vec<String>,
    pub book: SearchBook,
    pub settings: SearchSettings,
    pub line: LineEdit,
    pub rows: Vec<Row>,
    pub picked: usize,
    pub answer: Option<Answer>,
    pub layer: Option<Layer>,
    pub note: Option<(String, i64)>,
    pub expanded: bool,
    pub unsaved: bool,
    pub closed_at: Option<i64>,
    pub page: Page,
    pub filter: usize,
    pub clips: Clips,
    pub shelf: Shelf,
    pub room: Room,
    pub room_changed: bool,
    pub files: Vec<Found>,
    pub shots: Option<Vec<Found>>,
    pub files_for: Option<(String, FileKind)>,
    pub files_again: bool,
    pub listing: bool,
    pub enter_waits: bool,
    pub chose: bool,
    pub clips_changed: bool,
    pub shelf_changed: bool,
    pub draft: Option<Form>,
    pub reopen: bool,
    pub offered: Vec<String>,
    pub notes: Vec<(String, String, bool)>,
    pub notes_again: bool,
    pub rooms: Rooms,
    pub rooms_changed: bool,
    pub chosen_group: String,
    pub focus: Option<(Plan, bool)>,
    pub scripts: Vec<Script>,
    pub output: Output,
    pub web: Web,
    pub asked: Option<Ask>,
    pub offset: i32,
}

fn seconds(now: i64) -> i64 {
    now / 1000
}

impl State {
    /// `now` is in milliseconds since 1970 everywhere.
    pub fn open(&mut self, now: i64, clock: &dyn Clock) {
        let old = self.closed_at.is_none_or(|at| now - at > KEEP_TEXT || now < at);
        if old {
            self.line.set("");
            self.page = Page::Root;
            self.filter = 0;
        }
        self.line.select_all();
        self.layer = None;
        self.note = None;
        self.enter_waits = false;
        self.chose = false;
        self.expanded = false;
        if std::mem::take(&mut self.reopen) && !old {
            self.layer = self.draft.take().map(Layer::Form);
        }
        self.refresh(now, clock);
    }

    pub fn closed(&mut self, now: i64, done: bool) {
        self.enter_waits = false;
        if matches!(self.layer, Some(Layer::Form(_))) {
            self.set_aside();
            self.reopen = true;
        } else {
            self.layer = None;
        }
        if done {
            self.line.set("");
            self.page = Page::Root;
            self.filter = 0;
        }
        self.closed_at = Some(now);
    }

    pub fn compact_now(&self) -> bool {
        self.settings.compact && self.page == Page::Root && self.line.text().is_empty() && self.layer.is_none() && !self.expanded
    }

    /// Works the list out again and picks its first row.
    pub fn refresh(&mut self, now: i64, clock: &dyn Clock) {
        self.rows.clear();
        self.offset = clock.local_offset(seconds(now));
        self.asked = None;
        if self.page != Page::Root {
            self.answer = None;
            self.list_page(now);
            self.picked = self.first();
            return;
        }
        let text = self.line.text().trim();
        if text.is_empty() {
            self.answer = None;
            let shown = home(&self.items, &self.book, seconds(now));
            let mut suggestions = shown.suggestions;
            for id in self.running.iter().map(String::as_str).chain(STARTERS) {
                if suggestions.len() >= SUGGESTED {
                    break;
                }
                let found = self.items.iter().position(|item| item.id == id && !self.book.hidden.contains(id));
                if let Some(at) = found.filter(|at| !suggestions.contains(at) && !shown.favourites.contains(at)) {
                    suggestions.push(at);
                }
            }
            let rest = |kinds: &[ItemKind]| -> Vec<usize> {
                let free = |at: &usize| {
                    let item = &self.items[*at];
                    kinds.contains(&item.kind)
                        && !self.book.hidden.contains(&item.id)
                        && !shown.favourites.contains(at)
                        && !suggestions.contains(at)
                };
                (0..self.items.len()).filter(free).collect()
            };
            let windows = rest(&[ItemKind::Window]);
            let commands = rest(&[ItemKind::Tool, ItemKind::Command, ItemKind::Rutova]);
            let links = rest(&[ItemKind::Link]);
            let settings = rest(&[ItemKind::Setting]);
            let mut apps = rest(&[ItemKind::App]);
            apps.sort_by_key(|at| self.items[*at].title.to_lowercase());
            let sections = [
                ("Favourites", shown.favourites),
                ("Suggestions", suggestions),
                ("Quicklinks", links),
                ("Commands", commands),
                ("Applications", apps),
                ("Window Management", windows),
                ("Windows Settings", settings),
            ];
            for (heading, list) in sections {
                if !list.is_empty() {
                    self.rows.push(Row::Heading(heading));
                    self.rows.extend(list.into_iter().map(Row::Item));
                }
            }
        } else if text.starts_with(WEB_SIGN) {
            self.answer = None;
            if let Some(address) = web_address(self.web_words()) {
                self.rows.push(Row::Address(address));
            }
            self.rows.push(Row::Web);
        } else {
            let text = text.to_string();
            self.answer = answer(&text, clock).or_else(|| self.online_answer(&text));
            let text = text.as_str();
            if self.answer.is_some() {
                self.rows.push(Row::Answer);
            }
            if let Some((words, to)) = translate(text).filter(|_| self.settings.online) {
                self.rows.push(Row::AskTranslate(words, to));
            }
            if let Some(address) = web_address(text) {
                self.rows.push(Row::Address(address));
            }
            self.rows.extend(
                search(&self.items, text, &self.book, seconds(now), MOST_ROWS).into_iter().map(Row::Item),
            );
            self.rows.push(Row::Web);
            if self.settings.files != "off" {
                self.rows.push(Row::AskFiles);
            }
        }
        self.picked = self.first();
    }

    /// What to look for on the web, without the sign in front.
    pub fn web_words(&self) -> &str {
        let text = self.line.text().trim();
        text.strip_prefix(WEB_SIGN).unwrap_or(text).trim_start()
    }

    fn first(&self) -> usize {
        self.rows.iter().position(|row| !row.is_heading()).unwrap_or(0)
    }

    /// Seconds since 1970 as this PC's clock shows them.
    pub fn local(&self, seconds: i64) -> i64 {
        seconds + i64::from(self.offset) * 60
    }

    pub fn used(&mut self, id: &str, now: i64) {
        self.book.used(id, seconds(now));
        self.unsaved = true;
    }

    pub fn row(&self) -> Option<&Row> {
        self.rows.get(self.picked).filter(|row| !row.is_heading())
    }

    pub fn item(&self) -> Option<&Item> {
        match self.row()? {
            Row::Item(index) => self.items.get(*index),
            _ => None,
        }
    }

    pub fn title(&self, id: &str) -> String {
        self.items.iter().find(|item| item.id == id).map_or_else(|| "another item".into(), |i| i.title.clone())
    }

    fn extra_of(&self, id: &str) -> Extra {
        let at = self.items.iter().position(|item| item.id == id);
        at.and_then(|index| self.extra.get(index)).cloned().unwrap_or_default()
    }

    /// Steps over headings; one step past an end goes to the other end.
    fn step(&mut self, by: isize) {
        self.chose = true;
        let real: Vec<usize> =
            (0..self.rows.len()).filter(|i| !self.rows[*i].is_heading()).collect();
        if real.is_empty() {
            return;
        }
        let last = real.len() as isize - 1;
        let at = real.iter().position(|i| *i == self.picked).unwrap_or(0) as isize;
        let to = match by {
            -1 if at == 0 => last,
            1 if at == last => 0,
            _ => (at + by).clamp(0, last),
        };
        self.picked = real[to as usize];
    }

    pub fn main_label(&self) -> &'static str {
        match self.row() {
            Some(Row::Answer) if matches!(self.asked, Some(Ask::Weather(_))) => "Open Weather",
            Some(Row::Answer) if self.answer.as_ref().is_some_and(|answer| answer.copy.is_empty()) => "",
            Some(Row::Answer) => "Copy Answer",
            Some(Row::Address(_)) => "Open in Browser",
            Some(Row::Web) => "Search the Web",
            Some(Row::Clip(_) | Row::Emoji(_)) => "Paste",
            Some(Row::New) => self.new_label(),
            Some(Row::Off) => "Search Settings",
            Some(Row::File(_)) => "Open",
            Some(Row::AskFiles) => "Search Files",
            Some(Row::Note(_)) => "Open Note",
            Some(Row::Group(_)) => "Start Focus Session",
            Some(Row::Board | Row::Event(_) | Row::Card(_) | Row::AskTranslate(..)) => self.board_label(),
            Some(Row::Output) => if self.output.running { "Stop" } else { "Copy" },
            Some(Row::Item(index)) => match self.items[*index].kind {
                ItemKind::App => "Open Application",
                ItemKind::Setting => "Open Setting",
                ItemKind::Snippet => "Paste Snippet",
                ItemKind::Link => "Open Quicklink",
                _ => "Run Command",
            },
            _ => "",
        }
    }

    pub fn new_label(&self) -> &'static str {
        match self.page {
            Page::Links => "Create Quicklink",
            Page::Notes => "New Note",
            Page::Groups => "Create Focus Group",
            Page::Schedule => "Add Calendar",
            _ => "Create Snippet",
        }
    }

    fn main_go(&mut self, now: i64) -> Option<Go> {
        if let Some(emoji) = self.emoji() {
            self.used(&format!("emoji:{}", emoji.text), now);
            return Some(Go::Type(self.toned(emoji)));
        }
        Some(match self.row()? {
            Row::Answer => Go::Copy(self.answer.as_ref().map(|a| a.copy.clone()).filter(|copy| !copy.is_empty())?),
            Row::Address(address) => Go::Address(address.clone()),
            Row::Web if self.web_words().is_empty() => return None,
            Row::Web => Go::Address(web_search(&self.settings.engine, self.web_words())),
            Row::Item(index) => Go::Open(self.items.get(*index)?.id.clone()),
            Row::Clip(id) => Go::PasteClip { id: *id, plain: false },
            Row::New if self.page == Page::Links => Go::Open("new:link".into()),
            Row::New if self.page == Page::Notes => Go::Open("notes:new".into()),
            Row::New if self.page == Page::Groups => Go::Open("new:group".into()),
            Row::New => Go::Open("new:snippet".into()),
            Row::Off => Go::Preferences,
            Row::File(at) => Go::File { path: self.files.get(*at)?.path.clone(), how: FileDo::Open },
            Row::Heading(_) | Row::Emoji(_) | Row::AskFiles | Row::Note(_) | Row::Group(_) | Row::Output => return None,
            Row::Board | Row::Date(_) | Row::Event(_) | Row::Card(_) | Row::AskTranslate(..) => return None,
        })
    }

    /// Runs it, or asks first when it is risky.
    pub fn go(&mut self, go: Go, now: i64, clock: &dyn Clock) -> Effect {
        if let Go::Open(id) = &go {
            if let Some(question) = command(id).and_then(|c| c.asks) {
                let question = question.into();
                self.set_aside();
                self.layer = Some(Layer::Ask { go, question, yes: false, since: now });
                return Effect::Redraw;
            }
            if let Some(effect) = self.open_inside(&id.clone(), now, clock) {
                return effect;
            }
        }
        self.run(go, now, clock)
    }

    fn run(&mut self, go: Go, now: i64, clock: &dyn Clock) -> Effect {
        self.layer = None;
        match &go {
            Go::DeleteClips => {
                self.clips.list.clear();
                self.clips_changed = true;
                self.refresh(now, clock);
                return Effect::Redraw;
            }
            Go::DeleteShelf(id) => {
                if self.shelf.snippet(id).is_some() || self.shelf.link(id).is_some() {
                    self.shelf.remove(id);
                    self.shelf_changed = true;
                } else if id.starts_with("group:") {
                    self.rooms.remove(id);
                    self.rooms_changed = true;
                } else {
                    self.room.remove(id);
                    self.room_changed = true;
                }
                self.book.forget(id);
                self.book.uses.remove(id);
                self.book.favourites.retain(|favourite| favourite != id);
                self.unsaved = true;
                self.place_shelf();
                self.refresh(now, clock);
                return Effect::Redraw;
            }
            _ => {}
        }
        if let Go::Open(id) | Go::Admin(id) = &go {
            self.book.used(id, seconds(now));
            self.unsaved = true;
        }
        Effect::Run(go)
    }

    /// Keeps a half-written form for later when something else takes its place.
    pub fn set_aside(&mut self) {
        if matches!(self.layer, Some(Layer::Form(_))) {
            if let Some(Layer::Form(mut form)) = self.layer.take() {
                for field in form.fields.iter_mut().filter(|field| field.secret) {
                    field.line.set("");
                }
                self.draft = Some(form);
            }
        }
    }

    /// Whether the user writes in a field that shows dots.
    pub fn on_secret(&self) -> bool {
        matches!(&self.layer, Some(Layer::Form(form)) if form.fields.get(form.at).is_some_and(|field| field.secret))
    }

    pub fn say(&mut self, text: &str, now: i64) {
        self.note = Some((text.into(), now + NOTE_TIME));
    }

    fn acts(&self) -> Vec<(Act, String, &'static str)> {
        let mut acts = vec![(Act::Main, self.main_label().to_string(), "Enter")];
        match self.row() {
            Some(Row::Item(index)) => {
                let item = &self.items[*index];
                let extra = self.extra.get(*index).cloned().unwrap_or_default();
                let app = item.kind == ItemKind::App;
                if app && !extra.store {
                    acts.push((Act::Admin, "Run as Administrator".into(), "Ctrl Enter"));
                    if extra.path.is_some() {
                        acts.push((Act::Folder, "Show in Folder".into(), ""));
                    }
                }
                if self.book.favourites.contains(&item.id) {
                    acts.push((Act::Favourite, "Remove from Favourites".into(), ""));
                    acts.push((Act::FavouriteUp, "Move Up in Favourites".into(), ""));
                    acts.push((Act::FavouriteDown, "Move Down in Favourites".into(), ""));
                } else {
                    acts.push((Act::Favourite, "Add to Favourites".into(), ""));
                }
                let own = matches!(item.kind, ItemKind::Snippet | ItemKind::Link);
                if own {
                    let copy = if item.kind == ItemKind::Link { "Copy Link" } else { "Copy Text" };
                    acts.insert(1, (Act::Copy, copy.into(), "Ctrl Enter"));
                    acts.insert(2, (Act::Edit, "Edit".into(), "Ctrl E"));
                    acts.insert(3, (Act::Duplicate, "Duplicate".into(), "Ctrl D"));
                    if item.kind == ItemKind::Link {
                        acts.insert(4, (Act::OpenWith, "Choose the App".into(), ""));
                    }
                }
                acts.push((Act::Alias, "Set Alias".into(), "Ctrl Shift ,"));
                acts.push((Act::Hotkey, "Set Hotkey".into(), ""));
                if own {
                    acts.push((Act::New, "Create Another".into(), "Ctrl N"));
                    acts.push((Act::Delete, "Delete".into(), "Ctrl X"));
                } else {
                    let keys = if extra.store || !app { "Ctrl Enter" } else { "" };
                    acts.push((Act::CopyName, "Copy Name".into(), keys));
                }
                if item.id.starts_with("size:") {
                    acts.insert(1, (Act::Edit, "Edit".into(), "Ctrl E"));
                }
                if item.id.starts_with("size:") || item.id.starts_with("layout:") {
                    acts.push((Act::Delete, "Delete".into(), "Ctrl X"));
                }
                if item.id.starts_with("script:") {
                    acts.insert(1, (Act::OpenWith, "Edit With".into(), "Ctrl E"));
                    acts.insert(2, (Act::Folder, "Show in Folder".into(), "Ctrl O"));
                }
                if extra.path.is_some() {
                    acts.push((Act::CopyPath, "Copy Path".into(), ""));
                }
                if app {
                    let after = self.book.quits.get(&item.id).and_then(|m| QUITS.iter().find(|quit| quit.0 == *m));
                    let name = after.map_or("Quit When Not Used".into(), |quit| format!("Quits after {}", quit.1));
                    if crate::idle::can_quit(&item.id, extra.path.as_deref()) {
                        acts.push((Act::AutoQuit, name, ""));
                    }
                    acts.push((Act::Uninstall, "Uninstall".into(), ""));
                }
                acts.push((Act::Hide, "Hide from Search".into(), ""));
                if self.book.uses.contains_key(&item.id) {
                    acts.push((Act::Reset, "Reset Ranking".into(), ""));
                }
            }
            Some(Row::Address(_) | Row::Web) => acts.push((Act::Copy, "Copy Address".into(), "Ctrl Enter")),
            Some(Row::Answer) if self.answer.as_ref().is_some_and(|answer| answer.copy.is_empty()) => {}
            Some(Row::Answer) => acts.push((Act::Copy, "Copy Question and Answer".into(), "Ctrl Enter")),
            Some(Row::Clip(_) | Row::Emoji(_) | Row::File(_)) => acts.extend(self.page_acts()),
            Some(Row::Note(_) | Row::Group(_) | Row::Output) => acts.extend(self.tool_acts()),
            Some(Row::Board | Row::Event(_) | Row::Card(_)) => acts.extend(self.board_acts()),
            Some(Row::New) if self.page == Page::Schedule => acts.extend(self.board_acts()),
            Some(Row::New | Row::AskFiles | Row::AskTranslate(..)) => {}
            _ => acts.clear(),
        }
        acts.push((Act::Preferences, "Search Settings".into(), "Ctrl ,"));
        acts
    }

    fn act(&mut self, act: Act, now: i64, clock: &dyn Clock) -> Effect {
        let menu = match self.layer.take() {
            Some(Layer::Actions(menu)) => Some(menu),
            _ => None,
        };
        if let Act::GroupApp(at) = act {
            return self.toggle_group_app(at, menu);
        }
        if let Act::Filter(at) = act {
            self.filter = at;
            if self.page == Page::Translate {
                self.web.to = LANGUAGES.get(at).map_or("en", |language| language.0).into();
                self.web.prefs_changed = true;
            }
            self.enter_waits = false;
            self.chose = false;
            self.refresh(now, clock);
            return Effect::Redraw;
        }
        if act == Act::Main {
            if matches!(self.row(), Some(Row::AskFiles)) {
                let text = self.line.text().trim().to_string();
                let _ = self.visit(Page::Files, now, clock);
                self.line.set(&text);
                self.refresh(now, clock);
                return Effect::Redraw;
            }
            if self.page == Page::Files && !self.files_fresh() && !self.chose {
                self.enter_waits = true;
                return Effect::None;
            }
        }
        if let Some(effect) = self.board_act(act, now, clock) {
            return effect;
        }
        if matches!(self.row(), Some(Row::Clip(_) | Row::Emoji(_) | Row::File(_))) && !matches!(act, Act::Main | Act::Preferences) {
            return self.page_act(act, now, clock);
        }
        if matches!(self.row(), Some(Row::Note(_) | Row::Group(_) | Row::Output)) && act != Act::Preferences {
            return self.tool_act(act, now);
        }
        let id = self.item().map(|item| item.id.clone()).unwrap_or_default();
        if let Some(path) = id.strip_prefix("script:").map(String::from) {
            match act {
                Act::OpenWith => return Effect::Run(Go::File { path, how: FileDo::OpenWith }),
                Act::Folder => return Effect::Run(Go::ShowFile(path)),
                _ => {}
            }
        }
        if self.shelf.snippet(&id).is_some() || self.shelf.link(&id).is_some() {
            if let Some(effect) = self.shelf_act(act, &id, now, clock) {
                return effect;
            }
        }
        match act {
            Act::Main => match self.main_go(now) {
                Some(go) => self.go(go, now, clock),
                None => Effect::None,
            },
            Act::Copy => match (self.row().cloned(), &self.answer) {
                (Some(Row::Answer), Some(a)) => Effect::Run(Go::Copy(format!("{} = {}", a.question, a.answer))),
                (Some(Row::Address(address)), _) => Effect::Run(Go::Copy(address)),
                _ => Effect::Run(Go::Copy(web_search(&self.settings.engine, self.web_words()))),
            },
            Act::Admin => self.run(Go::Admin(id), now, clock),
            Act::Folder => Effect::Run(Go::Folder(id)),
            Act::CopyName => Effect::Run(Go::Copy(self.title(&id))),
            Act::CopyPath => match self.extra_of(&id).path {
                Some(path) => Effect::Run(Go::Copy(path)),
                None => Effect::None,
            },
            Act::Uninstall => Effect::Run(Go::Uninstall),
            Act::AutoQuit => {
                let now = self.book.quits.get(&id).copied().unwrap_or(0);
                let mut acts = vec![(Act::QuitAfter(0), "Never".to_string(), "")];
                acts.extend(QUITS.iter().map(|quit| (Act::QuitAfter(quit.0), format!("After {}", quit.1), "")));
                let picked = QUITS.iter().position(|quit| quit.0 == now).map_or(0, |at| at + 1);
                self.show_menu(acts, picked, false)
            }
            Act::QuitAfter(minutes) => {
                if minutes == 0 {
                    self.book.quits.remove(&id);
                } else {
                    self.book.quits.insert(id, minutes);
                }
                self.unsaved = true;
                self.say("Saved", now);
                Effect::Redraw
            }
            Act::Preferences => Effect::Run(Go::Preferences),
            Act::Alias => {
                let mut line = LineEdit::default();
                line.set(self.book.aliases.get(&id).map_or("", String::as_str));
                line.select_all();
                self.layer = Some(Layer::Alias { id, line, problem: String::new() });
                Effect::Redraw
            }
            Act::Hotkey => {
                let held = self.book.hotkeys.get(&id).cloned().unwrap_or_default();
                self.layer = Some(Layer::Hotkey(Recorder {
                    id,
                    held,
                    key: None,
                    problem: String::new(),
                    since: now,
                }));
                Effect::Redraw
            }
            Act::Favourite | Act::FavouriteUp | Act::FavouriteDown | Act::Hide | Act::Reset => {
                match act {
                    Act::Favourite => self.book.toggle_favourite(&id),
                    Act::FavouriteUp => self.book.move_favourite(&id, false),
                    Act::FavouriteDown => self.book.move_favourite(&id, true),
                    Act::Hide => {
                        self.book.favourites.retain(|f| *f != id);
                        self.book.hidden.insert(id.clone());
                        self.say("Hidden. You can show it again in Search Settings.", now);
                    }
                    _ => {
                        self.book.uses.remove(&id);
                    }
                }
                self.unsaved = true;
                self.refresh(now, clock);
                self.pick_id(&id);
                Effect::Redraw
            }
            Act::Edit => match self.room.sizes.iter().find(|size| size.id == id).cloned() {
                Some(size) => self.edit_size(Some(size)),
                None => Effect::None,
            },
            Act::Delete if self.room.name(&id).is_some() => {
                let question = format!("Delete {}?", self.title(&id));
                self.layer = Some(Layer::Ask { go: Go::DeleteShelf(id), question, yes: false, since: now });
                Effect::Redraw
            }
            Act::New => {
                let new = if self.page == Page::Links { "new:link" } else { "new:snippet" };
                self.go(Go::Open(new.into()), now, clock)
            }
            _ => Effect::None,
        }
    }

    /// What only snippets and quicklinks can do.
    fn shelf_act(&mut self, act: Act, id: &str, now: i64, clock: &dyn Clock) -> Option<Effect> {
        let (snippet, link) = (self.shelf.snippet(id).cloned(), self.shelf.link(id).cloned());
        Some(match act {
            Act::Copy => self.use_shelf(id, true, now),
            Act::Edit => match (snippet, link) {
                (Some(snippet), _) => self.edit_snippet(snippet),
                (_, Some(link)) => self.edit_link(link),
                _ => Effect::None,
            },
            Act::Duplicate => {
                let new = self.shelf.duplicate(id)?;
                self.shelf_changed = true;
                self.place_shelf();
                self.refresh(now, clock);
                self.pick_id(&new);
                Effect::Redraw
            }
            Act::New if link.is_some() => self.go(Go::Open("new:link".into()), now, clock),
            Act::New => self.edit_snippet(Snippet::default()),
            Act::Delete => {
                let question = format!("Delete {}?", self.title(id));
                self.layer = Some(Layer::Ask { go: Go::DeleteShelf(id.into()), question, yes: false, since: now });
                Effect::Redraw
            }
            Act::OpenWith => {
                let app = link?.app;
                let mut acts = vec![(Act::With(None), "Usual App".to_string(), "")];
                let mut picked = 0;
                let mut apps: Vec<usize> =
                    (0..self.items.len()).filter(|at| self.extra.get(*at).is_some_and(|extra| extra.path.is_some())).collect();
                apps.sort_by_key(|at| self.items[*at].title.to_lowercase());
                self.offered = apps.iter().map(|at| self.items[*at].id.clone()).collect();
                for (place, at) in apps.into_iter().enumerate() {
                    if self.items[at].id == app {
                        picked = acts.len();
                    }
                    acts.push((Act::With(Some(place)), self.items[at].title.clone(), ""));
                }
                self.show_menu(acts, picked, false)
            }
            Act::With(app) => {
                let app = app.and_then(|at| self.offered.get(at)).cloned().unwrap_or_default();
                let link = self.shelf.links.iter_mut().find(|link| link.id == id)?;
                link.app = app;
                self.shelf_changed = true;
                self.say("Saved", now);
                Effect::Redraw
            }
            _ => return None,
        })
    }

    /// Picks the row of an item again after the list has changed.
    pub fn pick_id(&mut self, id: &str) {
        let place = self.rows.iter().position(|row| matches!(row, Row::Item(i) if self.items[*i].id == id));
        if let Some(place) = place {
            self.picked = place;
        }
    }

    /// The picked row, to find it again in a new list.
    pub fn place(&self) -> Option<(Row, Option<String>)> {
        Some((self.row()?.clone(), self.item().map(|item| item.id.clone())))
    }

    /// Works a changed list out and stays on the same row.
    pub fn renew(&mut self, place: Option<(Row, Option<String>)>, now: i64, clock: &dyn Clock) {
        self.refresh(now, clock);
        let found = place.and_then(|(old, id)| {
            self.rows.iter().position(|row| match (row, &id) {
                (Row::Item(at), Some(id)) => self.items[*at].id == *id,
                (Row::Item(_), None) | (_, Some(_)) => false,
                (Row::Clip(_) | Row::Emoji(_) | Row::Event(_) | Row::Card(_) | Row::Date(_), _) => *row == old,
                _ => std::mem::discriminant(row) == std::mem::discriminant(&old),
            })
        });
        match found {
            Some(at) => self.picked = at,
            None if matches!(self.layer, Some(Layer::Actions(_))) => self.layer = None,
            None => {}
        }
    }

    /// Actions that fit what was typed in the menu.
    pub fn menu_rows(menu: &Menu) -> Vec<usize> {
        let text = menu.line.text().trim();
        (0..menu.acts.len())
            .filter(|i| text.is_empty() || rutova_core::search::fuzzy(text, &menu.acts[*i].1).is_some())
            .collect()
    }

    /// The text box that has the keyboard.
    pub fn focused(&mut self) -> Option<&mut LineEdit> {
        match &mut self.layer {
            None if self.page == Page::Output => None,
            None => Some(&mut self.line),
            Some(Layer::Actions(menu)) => Some(&mut menu.line),
            Some(Layer::Alias { line, .. }) => Some(line),
            Some(Layer::Form(form)) => {
                let field = &mut form.fields[form.at];
                field.options.is_empty().then_some(&mut field.line)
            }
            Some(_) => None,
        }
    }

    pub fn type_text(&mut self, text: &str, now: i64, clock: &dyn Clock) -> Effect {
        let Some(line) = self.focused() else {
            return Effect::None;
        };
        line.insert(text);
        self.edited(now, clock)
    }

    /// Call after the focused text has changed.
    pub fn edited(&mut self, now: i64, clock: &dyn Clock) -> Effect {
        if self.page == Page::Root && self.layer.is_none() {
            if let Some(name) = self.line.text().strip_prefix(FOLDER_SIGN).map(|name| name.trim_start().to_string()) {
                let _ = self.visit(Page::Files, now, clock);
                self.filter = FileKind::EVERY.iter().position(|kind| *kind == FileKind::Folders).unwrap_or(0);
                self.line.set(&name);
            }
        }
        match &mut self.layer {
            None => {
                self.note = None;
                self.enter_waits = false;
                self.chose = false;
                self.refresh(now, clock);
            }
            Some(Layer::Actions(menu)) => menu.picked = 0,
            Some(Layer::Alias { problem, .. }) => problem.clear(),
            Some(Layer::Form(form)) => form.problem.clear(),
            Some(_) => {}
        }
        Effect::Redraw
    }

    pub fn open_actions(&mut self) -> Effect {
        self.chose = true;
        self.show_menu(self.acts(), 0, false)
    }

    pub fn key(&mut self, key: Key, now: i64, clock: &dyn Clock) -> Effect {
        match key {
            Key::Preferences => return Effect::Run(Go::Preferences),
            Key::Card(at) if self.layer.is_none() => return self.open_card(at, now, clock),
            Key::Shortcut(keys) => {
                if !matches!(self.layer, None | Some(Layer::Actions(_))) {
                    return Effect::None;
                }
                let known = self.acts().into_iter().find(|act| act.2 == keys);
                return known.map_or(Effect::None, |act| self.act(act.0, now, clock));
            }
            Key::Backspace { .. }
                if self.layer.is_none() && self.page != Page::Root && self.line.text().is_empty() =>
            {
                return self.visit(Page::Root, now, clock);
            }
            Key::Left { .. } | Key::Right { .. } if self.layer.is_none() && self.page == Page::Emoji => {
                self.step(if matches!(key, Key::Left { .. }) { -1 } else { 1 });
                return Effect::Redraw;
            }
            Key::Left { .. }
            | Key::Right { .. }
            | Key::Home { .. }
            | Key::End { .. }
            | Key::Backspace { .. }
            | Key::Delete { .. }
            | Key::SelectAll
            | Key::Undo => {
                if let Some(line) = self.focused() {
                    let before = line.text().to_string();
                    match key {
                        Key::Left { word, select } => line.left(word, select),
                        Key::Right { word, select } => line.right(word, select),
                        Key::Home { select } => line.home(select),
                        Key::End { select } => line.end(select),
                        Key::Backspace { word } => line.backspace(word),
                        Key::Delete { word } => line.delete(word),
                        Key::SelectAll => line.select_all(),
                        _ => line.undo(),
                    }
                    if line.text() != before {
                        return self.edited(now, clock);
                    }
                    return Effect::Redraw;
                }
            }
            _ => {}
        }
        match &mut self.layer {
            None => match key {
                Key::Up | Key::Down | Key::PageUp | Key::PageDown => {
                    if self.compact_now() {
                        self.expanded = true;
                    } else if self.page == Page::Emoji {
                        self.step_line(match key {
                            Key::Up => -1,
                            Key::Down => 1,
                            Key::PageUp => -5,
                            _ => 5,
                        });
                    } else {
                        self.step(match key {
                            Key::Up => -1,
                            Key::Down => 1,
                            Key::PageUp => -PAGE,
                            _ => PAGE,
                        });
                    }
                    Effect::Redraw
                }
                Key::Enter if self.compact_now() => Effect::None,
                Key::Enter => self.act(Act::Main, now, clock),
                Key::Second => {
                    let second = self.acts().into_iter().find(|a| a.2 == "Ctrl Enter");
                    second.map_or(Effect::None, |a| self.act(a.0, now, clock))
                }
                Key::Tab if matches!(self.row(), Some(Row::File(_))) => self.act(Act::LookInside, now, clock),
                Key::Actions => self.open_actions(),
                Key::Filter => self.open_filter(),
                Key::Configure if self.item().is_some() => self.act(Act::Alias, now, clock),
                Key::Esc if self.line.text().is_empty() && self.page != Page::Root => {
                    self.visit(Page::Root, now, clock)
                }
                Key::Esc if self.line.text().is_empty() => Effect::Close,
                Key::Esc => {
                    self.line.set("");
                    self.edited(now, clock)
                }
                _ => Effect::None,
            },
            Some(Layer::Actions(menu)) => {
                let rows = Self::menu_rows(menu);
                match key {
                    Key::Esc | Key::Actions | Key::Filter => {
                        self.layer = None;
                        Effect::Redraw
                    }
                    Key::Up | Key::Down | Key::PageUp | Key::PageDown if !rows.is_empty() => {
                        let last = rows.len() - 1;
                        menu.picked = match key {
                            Key::Up if menu.picked == 0 => last,
                            Key::Up => menu.picked - 1,
                            Key::Down if menu.picked >= last => 0,
                            Key::Down => menu.picked + 1,
                            Key::PageUp => 0,
                            _ => last,
                        };
                        Effect::Redraw
                    }
                    Key::Enter => match rows.get(menu.picked) {
                        Some(row) => {
                            let act = menu.acts[*row].0;
                            self.act(act, now, clock)
                        }
                        None => Effect::None,
                    },
                    _ => Effect::None,
                }
            }
            Some(Layer::Ask { yes, .. }) => match key {
                Key::Tab | Key::Left { .. } | Key::Right { .. } | Key::Up | Key::Down => {
                    *yes = !*yes;
                    Effect::Redraw
                }
                Key::Enter => {
                    let yes = *yes;
                    self.answer_question(yes, now, clock)
                }
                Key::Esc => self.answer_question(false, now, clock),
                _ => Effect::None,
            },
            Some(Layer::Alias { id, line, problem }) => match key {
                Key::Enter => {
                    let (id, text) = (id.clone(), line.text().to_string());
                    match self.book.set_alias(&id, &text) {
                        Ok(()) => {
                            self.unsaved = true;
                            self.layer = None;
                            self.refresh(now, clock);
                            self.pick_id(&id);
                        }
                        Err(error) => *problem = error.message().into(),
                    }
                    Effect::Redraw
                }
                Key::Esc => {
                    self.layer = None;
                    Effect::Redraw
                }
                _ => Effect::None,
            },
            Some(Layer::Form(form)) => match key {
                Key::Second => self.submit(now, clock),
                Key::Enter if form.at + 1 == form.fields.len() => {
                    if form.fields[form.at].line.many() {
                        return self.type_text("\n", now, clock);
                    }
                    self.submit(now, clock)
                }
                Key::Enter | Key::Tab | Key::Down => {
                    form.step(true);
                    Effect::Redraw
                }
                Key::BackTab | Key::Up => {
                    form.step(false);
                    Effect::Redraw
                }
                Key::Left { .. } | Key::Right { .. } => {
                    let at = form.at;
                    form.fields[at].turn(matches!(key, Key::Right { .. }));
                    form.problem.clear();
                    Effect::Redraw
                }
                Key::Esc => {
                    self.layer = None;
                    self.draft = None;
                    Effect::Redraw
                }
                _ => Effect::None,
            },
            Some(Layer::Hotkey(_)) => match key {
                Key::Esc => {
                    self.layer = None;
                    Effect::Redraw
                }
                _ => Effect::None,
            },
        }
    }

    /// A click on Yes.
    pub fn click_yes(&mut self, now: i64, double_click: i64, clock: &dyn Clock) -> Effect {
        match &self.layer {
            Some(Layer::Ask { since, .. }) if now - since > double_click => self.answer_question(true, now, clock),
            _ => Effect::None,
        }
    }

    pub fn answer_question(&mut self, yes: bool, now: i64, clock: &dyn Clock) -> Effect {
        match self.layer.take() {
            Some(Layer::Ask { go, .. }) if yes => self.run(go, now, clock),
            _ => Effect::Redraw,
        }
    }

    /// Keys held in the recorder that are not a whole shortcut yet.
    pub fn held(&mut self, keys: &str) -> Effect {
        match &mut self.layer {
            Some(Layer::Hotkey(recorder)) if recorder.key.is_none() => {
                recorder.held = keys.into();
                Effect::Redraw
            }
            _ => Effect::None,
        }
    }

    /// A whole shortcut was pressed.
    pub fn record(&mut self, key: TriggerBinding, free: bool, now: i64) -> Effect {
        let canonical = key.canonical();
        let Some(Layer::Hotkey(recorder)) = &self.layer else {
            return Effect::None;
        };
        let owner = self
            .book
            .hotkeys
            .iter()
            .find(|(id, taken)| **taken == canonical && **id != recorder.id)
            .map(|(id, _)| self.title(id));
        let same = self.book.hotkeys.get(&recorder.id) == Some(&canonical);
        let problem = if canonical == self.settings.shortcut {
            "Used to open Search".to_string()
        } else if let Some(owner) = owner {
            format!("Used by {owner}")
        } else if !free && !same {
            "Taken by another program".into()
        } else {
            String::new()
        };
        if let Some(Layer::Hotkey(recorder)) = &mut self.layer {
            recorder.held = key.display_label();
            recorder.key = problem.is_empty().then_some(key);
            recorder.problem = problem;
            recorder.since = now;
        }
        Effect::Redraw
    }

    /// A key that cannot be a hotkey alone.
    pub fn refuse(&mut self, keys: &str) -> Effect {
        if let Some(Layer::Hotkey(recorder)) = &mut self.layer {
            recorder.held = keys.into();
            recorder.key = None;
            recorder.problem = "Hold Ctrl, Alt or Win with it".into();
        }
        Effect::Redraw
    }

    /// Takes the hotkey of the item in the recorder away.
    pub fn clear_hotkey(&mut self) -> Effect {
        if let Some(Layer::Hotkey(recorder)) = self.layer.take() {
            self.book.hotkeys.remove(&recorder.id);
            self.unsaved = true;
        }
        Effect::Redraw
    }

    pub fn save_hotkey(&mut self) -> Effect {
        if let Some(Layer::Hotkey(recorder)) = &self.layer {
            if let Some(key) = &recorder.key {
                self.book.hotkeys.insert(recorder.id.clone(), key.canonical());
                self.unsaved = true;
                self.layer = None;
                return Effect::Redraw;
            }
        }
        Effect::None
    }

    /// Things that happen by themselves.
    pub fn tick(&mut self, now: i64) -> bool {
        let mut changed = false;
        if self.note.as_ref().is_some_and(|note| now >= note.1) {
            self.note = None;
            changed = true;
        }
        let due = matches!(&self.layer, Some(Layer::Hotkey(r)) if r.key.is_some() && now - r.since >= SAVE_HOTKEY);
        if due {
            self.save_hotkey();
            changed = true;
        }
        changed
    }

    /// Whether `tick` has something to wait for.
    pub fn waiting(&self) -> bool {
        self.note.is_some() || matches!(&self.layer, Some(Layer::Hotkey(r)) if r.key.is_some())
    }

    /// What a screen reader says about the picked row.
    pub fn spoken(&self) -> String {
        match &self.layer {
            Some(Layer::Actions(menu)) => {
                let rows = Self::menu_rows(menu);
                rows.get(menu.picked).map_or("No actions".into(), |row| menu.acts[*row].1.clone())
            }
            Some(Layer::Ask { question, yes, .. }) => format!("{question} {}", if *yes { "Yes" } else { "No" }),
            Some(Layer::Alias { problem, .. }) if !problem.is_empty() => problem.clone(),
            Some(Layer::Alias { id, .. }) => format!("Alias for {}", self.title(id)),
            Some(Layer::Hotkey(r)) if !r.problem.is_empty() => r.problem.clone(),
            Some(Layer::Hotkey(r)) => format!("Hotkey for {} {}", self.title(&r.id), r.held),
            Some(Layer::Form(form)) if !form.problem.is_empty() => form.problem.clone(),
            Some(Layer::Form(form)) => {
                let field = &form.fields[form.at];
                let written = if field.secret { "" } else { field.line.text() };
                format!("{} {} {written}", form.title, field.label)
            }
            None => match self.row() {
                Some(Row::Clip(id)) => self.clips.get(*id).map_or(String::new(), |clip| clip.title()),
                Some(Row::Emoji(_)) => self.emoji().map_or(String::new(), |emoji| emoji.name.to_string()),
                Some(Row::New | Row::Off) => self.main_label().into(),
                Some(Row::Answer) => self.answer.as_ref().map_or(String::new(), |a| a.answer.clone()),
                Some(Row::Item(index)) => self.items[*index].title.clone(),
                Some(Row::Address(address)) => format!("Open {address}"),
                Some(Row::Web) => "Search the web".into(),
                Some(Row::AskFiles) => "Search files".into(),
                Some(Row::Note(at)) => self.notes.get(*at).map_or(String::new(), |note| note.1.clone()),
                Some(Row::Group(at)) => self.rooms.groups.get(*at).map_or(String::new(), |group| group.name.clone()),
                Some(Row::Output) => format!("{} {}", self.output.title, self.output.text.lines().last().unwrap_or("")),
                Some(Row::File(at)) => self.files.get(*at).map_or(String::new(), |found| found.path.clone()),
                Some(Row::Board | Row::Event(_) | Row::Card(_) | Row::AskTranslate(..)) => self.board_spoken(0),
                _ => String::new(),
            },
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use rutova_core::radial::parse_trigger_binding;
    use rutova_core::search::commands;

    pub struct Fixed;
    impl Clock for Fixed {
        fn now(&self) -> i64 {
            1_798_000_000
        }
        fn local_offset(&self, _: i64) -> i32 {
            480
        }
        fn zone_offset(&self, _: &str, _: i64) -> Option<i32> {
            Some(540)
        }
    }

    fn ready() -> State {
        let mut state = State { items: commands::items(true), ..Default::default() };
        for (id, title, store) in [("app:code", "Visual Studio Code", false), ("app:calc", "Calculator", true)] {
            state.items.push(Item { id: id.into(), title: title.into(), kind: ItemKind::App, words: Vec::new() });
            state.extra.resize(state.items.len(), Extra::default());
            state.extra[state.items.len() - 1] = Extra { store, path: (!store).then(|| "C:\\code.exe".into()) };
        }
        state.open(0, &Fixed);
        state
    }

    fn press(state: &mut State, key: Key) -> Effect {
        state.key(key, 0, &Fixed)
    }

    fn write(state: &mut State, text: &str) {
        state.line.select_all();
        state.type_text(text, 0, &Fixed);
    }

    #[test]
    fn enter_opens_the_best_app_and_counts_it() {
        let mut state = ready();
        write(&mut state, "vsc");
        assert_eq!(press(&mut state, Key::Enter), Effect::Run(Go::Open("app:code".into())));
        assert!(state.unsaved && state.book.uses.contains_key("app:code"));
        assert_eq!(press(&mut state, Key::Second), Effect::Run(Go::Admin("app:code".into())));
    }

    #[test]
    fn enter_twice_never_shuts_the_pc_down() {
        for id in ["cmd:shut-down", "cmd:restart", "cmd:log-out", "cmd:empty-bin", "cmd:quit-all", "cmd:quit-others"] {
            let mut state = ready();
            let title = state.title(id);
            write(&mut state, &title);
            assert_eq!(state.item().unwrap().id, id);
            for _ in 0..6 {
                assert_eq!(press(&mut state, Key::Enter), Effect::Redraw, "{id}");
            }
            assert_eq!(state.go(Go::Open(id.into()), 0, &Fixed), Effect::Redraw);
            assert!(!state.book.uses.contains_key(id));
            press(&mut state, Key::Tab);
            assert_eq!(press(&mut state, Key::Enter), Effect::Run(Go::Open(id.into())));
        }
    }

    #[test]
    fn a_double_click_never_answers_yes() {
        let mut state = ready();
        assert_eq!(state.go(Go::Open("cmd:shut-down".into()), 1_000, &Fixed), Effect::Redraw);
        assert_eq!(state.click_yes(1_200, 500, &Fixed), Effect::None);
        assert!(matches!(state.layer, Some(Layer::Ask { yes: false, .. })));
        assert_eq!(state.click_yes(1_600, 500, &Fixed), Effect::Run(Go::Open("cmd:shut-down".into())));
        assert_eq!(state.click_yes(9_000, 500, &Fixed), Effect::None);
    }

    #[test]
    fn a_new_list_keeps_the_row_and_closes_a_menu_without_one() {
        let mut state = ready();
        write(&mut state, "lock");
        let web = state.rows.iter().position(|row| *row == Row::Web).unwrap();
        state.picked = web;
        let place = state.place();
        state.items.insert(0, Item { id: "app:lock".into(), title: "Lock".into(), kind: ItemKind::App, words: vec![] });
        state.extra.insert(0, Extra::default());
        state.renew(place, 0, &Fixed);
        assert_eq!(state.row(), Some(&Row::Web));

        state.pick_id("app:lock");
        state.open_actions();
        let place = state.place();
        state.renew(place.clone(), 0, &Fixed);
        assert!(state.layer.is_some() && state.item().unwrap().id == "app:lock");
        state.items.remove(0);
        state.extra.remove(0);
        state.renew(place, 0, &Fixed);
        assert!(state.layer.is_none());
    }

    #[test]
    fn esc_goes_back_step_by_step() {
        let mut state = ready();
        write(&mut state, "lock");
        press(&mut state, Key::Actions);
        assert!(state.layer.is_some());
        assert_eq!(press(&mut state, Key::Esc), Effect::Redraw);
        assert!(state.layer.is_none() && state.line.text() == "lock");
        assert_eq!(press(&mut state, Key::Esc), Effect::Redraw);
        assert_eq!(state.line.text(), "");
        assert_eq!(press(&mut state, Key::Esc), Effect::Close);
    }

    #[test]
    fn the_list_goes_round_and_skips_headings() {
        let mut state = ready();
        assert_eq!(state.rows[0], Row::Heading("Suggestions"));
        assert_eq!(state.picked, 1);
        press(&mut state, Key::Up);
        assert_eq!(state.picked, state.rows.len() - 1);
        press(&mut state, Key::Down);
        assert_eq!(state.picked, 1);
        press(&mut state, Key::PageUp);
        assert_eq!(state.picked, 1);
        state.rows.clear();
        press(&mut state, Key::Down);
        assert_eq!(press(&mut state, Key::Enter), Effect::None);
        press(&mut state, Key::Actions);
        assert_eq!(press(&mut state, Key::Enter), Effect::Run(Go::Preferences));
    }

    #[test]
    fn text_comes_back_for_a_short_while() {
        let mut state = ready();
        write(&mut state, "code");
        state.closed(1_000, false);
        state.open(80_000, &Fixed);
        assert_eq!(state.line.selected(), "code");
        state.closed(80_000, false);
        state.open(180_000, &Fixed);
        assert_eq!(state.line.text(), "");
        write(&mut state, "code");
        state.closed(180_000, true);
        state.open(180_001, &Fixed);
        assert_eq!(state.line.text(), "");
    }

    #[test]
    fn the_menu_is_searched_and_fits_the_item() {
        let mut state = ready();
        write(&mut state, "calculator");
        press(&mut state, Key::Actions);
        let Some(Layer::Actions(menu)) = &state.layer else { panic!() };
        assert!(!menu.acts.iter().any(|a| matches!(a.0, Act::Admin | Act::Folder | Act::CopyPath)));
        state.type_text("fav", 0, &Fixed);
        press(&mut state, Key::Enter);
        assert_eq!(state.book.favourites, ["app:calc"]);
        assert_eq!(state.line.text(), "calculator");
        press(&mut state, Key::Actions);
        state.type_text("zzzz", 0, &Fixed);
        assert_eq!(press(&mut state, Key::Enter), Effect::None);
    }

    #[test]
    fn addresses_and_web_searches_come_with_every_text() {
        let mut state = ready();
        write(&mut state, "github.com");
        assert_eq!(press(&mut state, Key::Enter), Effect::Run(Go::Address("https://github.com".into())));
        write(&mut state, "qqqq zz");
        assert_eq!(state.rows, [Row::Web, Row::AskFiles]);
        assert_eq!(
            press(&mut state, Key::Enter),
            Effect::Run(Go::Address("https://www.google.com/search?q=qqqq%20zz".into()))
        );
    }

    #[test]
    fn a_slash_looks_for_folders_and_an_exclamation_mark_on_the_web() {
        let mut state = ready();
        state.settings.files = "mine".into();
        write(&mut state, "/games");
        assert_eq!((state.page, state.line.text()), (Page::Files, "games"));
        assert_eq!(state.files_wanted(), Some(("games".into(), FileKind::Folders)));

        let mut state = ready();
        state.type_text("/", 0, &Fixed);
        state.type_text("ga", 0, &Fixed);
        assert_eq!(state.files_wanted(), Some(("ga".into(), FileKind::Folders)));
        press(&mut state, Key::Esc);
        press(&mut state, Key::Esc);
        assert_eq!((state.page, state.filter), (Page::Root, 0));

        write(&mut state, "!");
        assert_eq!(state.rows, [Row::Web]);
        assert_eq!(press(&mut state, Key::Enter), Effect::None);
        write(&mut state, "! calculator");
        assert_eq!(state.rows, [Row::Web]);
        assert_eq!(
            press(&mut state, Key::Enter),
            Effect::Run(Go::Address("https://www.google.com/search?q=calculator".into()))
        );
        write(&mut state, "5/2");
        assert_eq!(state.page, Page::Root);
    }

    #[test]
    fn an_alias_is_set_and_a_bad_one_is_explained() {
        let mut state = ready();
        write(&mut state, "calculator");
        press(&mut state, Key::Configure);
        state.type_text("c+", 0, &Fixed);
        press(&mut state, Key::Enter);
        assert!(matches!(&state.layer, Some(Layer::Alias { problem, .. }) if !problem.is_empty()));
        press(&mut state, Key::Backspace { word: false });
        press(&mut state, Key::Enter);
        assert!(state.layer.is_none());
        write(&mut state, "c");
        assert_eq!(state.item().unwrap().id, "app:calc");
    }

    #[test]
    fn hotkeys_are_checked_before_they_are_saved() {
        let mut state = ready();
        state.book.hotkeys.insert("cmd:lock".into(), "Ctrl+Alt+K".into());
        write(&mut state, "calculator");
        state.act(Act::Hotkey, 0, &Fixed);
        let key = |text: &str| parse_trigger_binding(text).unwrap();
        let problem = |state: &State| match &state.layer {
            Some(Layer::Hotkey(r)) => r.problem.clone(),
            _ => panic!(),
        };
        state.record(key("Ctrl+Alt+K"), true, 0);
        assert_eq!(problem(&state), "Used by Lock Screen");
        state.record(key("Alt+Space"), true, 0);
        assert_eq!(problem(&state), "Used to open Search");
        state.record(key("Ctrl+Alt+J"), false, 0);
        assert_eq!(problem(&state), "Taken by another program");
        assert!(!state.tick(9_000));
        state.record(key("Ctrl+Alt+J"), true, 1_000);
        assert!(!state.tick(2_000) && state.tick(2_500));
        assert_eq!(state.book.hotkeys["app:calc"], "Ctrl+Alt+J");
        state.act(Act::Hotkey, 0, &Fixed);
        state.clear_hotkey();
        assert!(!state.book.hotkeys.contains_key("app:calc"));
    }

    #[test]
    fn a_compact_panel_grows_when_it_is_used() {
        let mut state = ready();
        state.settings.compact = true;
        assert!(state.compact_now());
        assert_eq!(press(&mut state, Key::Enter), Effect::None);
        press(&mut state, Key::Down);
        assert!(!state.compact_now() && state.picked == 1);
        state.closed(0, false);
        state.open(1, &Fixed);
        write(&mut state, "x");
        assert!(!state.compact_now());
    }

    #[test]
    fn the_first_screen_shows_open_apps_first_and_everything_below() {
        let mut state = ready();
        state.running = vec!["app:calc".into(), "app:unknown".into()];
        state.book.favourites = vec!["cmd:lock".into()];
        state.book.hidden.insert("cmd:sleep".into());
        state.refresh(0, &Fixed);
        let headings: Vec<_> =
            state.rows.iter().filter_map(|row| if let Row::Heading(name) = row { Some(*name) } else { None }).collect();
        assert_eq!(headings, ["Favourites", "Suggestions", "Commands", "Applications", "Window Management", "Windows Settings"]);
        let ids: Vec<&str> = state
            .rows
            .iter()
            .filter_map(|row| if let Row::Item(at) = row { Some(state.items[*at].id.as_str()) } else { None })
            .collect();
        assert_eq!(ids[..2], ["cmd:lock", "app:calc"]);
        assert_eq!(ids.len(), state.items.len() - 1);
        assert_eq!(ids.iter().collect::<std::collections::HashSet<_>>().len(), ids.len());
        assert!(!ids.contains(&"cmd:sleep"));
    }
}
