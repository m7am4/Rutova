//! The pages inside the panel:

use crate::state::{Act, Effect, Extra, FileDo, Go, Layer, Menu, Row, State};
use rutova_core::search::calc::Clock;
use rutova_core::search::clips::{age, file_name, Clip, ClipKind};
use rutova_core::search::edit::LineEdit;
use rutova_core::search::emoji::{self, Emoji};
use rutova_core::search::fill::{arguments, Argument, Stamp, World};
use rutova_core::search::files::{FileKind, Found};
use rutova_core::search::online::LANGUAGES;
use rutova_core::search::tiles::{Anchor, Part, Size};
use rutova_core::search::shelf::{Link, Shelf, Snippet, MOST_TEXT};
use rutova_core::search::{search, Item, ItemKind};

pub const COLUMNS: usize = 10;
const OFTEN: usize = 20;
const FOUND: usize = 200;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Root,
    Clips,
    Snippets,
    Links,
    Emoji,
    Files,
    Shots,
    Notes,
    Groups,
    Output,
    Weather,
    Translate,
    Schedule,
    Cards,
}

const PARTS: [u32; 13] = [20, 25, 30, 33, 40, 50, 60, 66, 70, 75, 80, 90, 100];

impl Page {
    fn of(id: &str) -> Option<Self> {
        Some(match id {
            "page:clips" => Self::Clips,
            "page:snippets" => Self::Snippets,
            "page:links" => Self::Links,
            "page:emoji" => Self::Emoji,
            "page:files" => Self::Files,
            "page:shots" => Self::Shots,
            "page:notes" => Self::Notes,
            "page:groups" => Self::Groups,
            "page:weather" => Self::Weather,
            "page:translate" => Self::Translate,
            "page:schedule" => Self::Schedule,
            "page:cards" => Self::Cards,
            _ => return None,
        })
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Root => "Search for apps or commands...",
            Self::Clips => "Search what you copied...",
            Self::Snippets => "Search snippets...",
            Self::Links => "Search quicklinks...",
            Self::Emoji => "Search emoji and symbols...",
            Self::Files => "Search files...",
            Self::Shots => "Search screenshots...",
            Self::Notes => "Search notes...",
            Self::Groups => "Search focus groups...",
            Self::Output => "",
            Self::Weather => "Here, or type a town...",
            Self::Translate => "Type or paste a text...",
            Self::Schedule => "Search your events...",
            Self::Cards => "Search widgets...",
        }
    }

    /// What Ctrl+P can pick.
    pub fn filters(self) -> Vec<&'static str> {
        match self {
            Self::Clips => vec!["All Types", "Text", "Images", "Files", "Links", "Colours"],
            Self::Files => FileKind::EVERY.iter().map(|kind| kind.title()).collect(),
            Self::Emoji => {
                let mut names = vec!["All"];
                names.extend(emoji::Group::ALL.iter().map(|group| group.title()));
                names
            }
            Self::Translate => LANGUAGES.iter().map(|language| language.1).collect(),
            _ => Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Field {
    pub label: String,
    pub line: LineEdit,
    pub hint: &'static str,
    pub options: Vec<String>,
    pub secret: bool,
}

impl Field {
    pub fn new(label: &str, text: &str, hint: &'static str) -> Self {
        let mut line = LineEdit::default();
        line.set(text);
        line.select_all();
        Self { label: label.into(), line, hint, options: Vec::new(), secret: false }
    }

    pub fn link(label: &str, text: &str, hint: &'static str) -> Self {
        let mut line = LineEdit::long(4_000);
        line.set(text);
        line.select_all();
        Self { label: label.into(), line, hint, options: Vec::new(), secret: false }
    }

    pub fn area(label: &str, text: &str, hint: &'static str) -> Self {
        let mut line = LineEdit::area();
        line.set(text);
        Self { label: label.into(), line, hint, options: Vec::new(), secret: false }
    }

    pub fn pick(label: &str, options: Vec<String>, at: usize) -> Self {
        let first = options.get(at).cloned().unwrap_or_default();
        Self { options, ..Self::new(label, &first, "") }
    }

    /// The next or the previous of the fixed answers.
    pub fn turn(&mut self, on: bool) {
        let count = self.options.len();
        if count > 0 {
            let at = self.options.iter().position(|option| option == self.line.text()).unwrap_or(0);
            let to = if on { at + 1 } else { at + count - 1 } % count;
            let text = self.options[to].clone();
            self.line.set(&text);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormFor {
    Snippet(String),
    Link(String),
    Fill { id: String, copy: bool },
    Words(String),
    Size(String),
    Layout,
    Focus { change: bool },
    Group(String),
    NewScript,
    Script(String),
    Calendar,
}

#[derive(Debug, Clone)]
pub struct Form {
    pub what: FormFor,
    pub title: String,
    pub fields: Vec<Field>,
    pub at: usize,
    pub problem: String,
}

impl Form {
    /// Placeholders that one click puts into the last field.
    pub fn chips(&self) -> &'static [(&'static str, &'static str)] {
        match self.what {
            FormFor::Snippet(_) => &[
                ("Clipboard", "{clipboard}"),
                ("Cursor", "{cursor}"),
                ("Date", "{date}"),
                ("Time", "{time}"),
                ("Argument", "{argument name=\"name\"}"),
            ],
            FormFor::Link(_) => &[("Argument", "{argument name=\"name\"}"), ("Clipboard", "{clipboard}")],
            _ => &[],
        }
    }

    pub fn button(&self) -> &'static str {
        match &self.what {
            FormFor::Fill { copy: true, .. } => "Copy",
            FormFor::Fill { id, .. } if id.starts_with("link:") => "Open",
            FormFor::Fill { .. } => "Paste",
            FormFor::Focus { change: false } => "Start",
            FormFor::Script(_) => "Run",
            FormFor::NewScript => "Create",
            _ => "Save",
        }
    }

    pub fn insert(&mut self, chip: usize) {
        if let Some((_, text)) = self.chips().get(chip) {
            self.at = self.fields.len() - 1;
            self.fields[self.at].line.insert(text);
            self.problem.clear();
        }
    }

    pub fn step(&mut self, on: bool) {
        let count = self.fields.len();
        self.at = if on { self.at + 1 } else { self.at + count - 1 } % count;
        if !self.fields[self.at].line.many() {
            self.fields[self.at].line.select_all();
        }
    }
}

/// Knows only the snippets:
struct Names<'a>(&'a Shelf);

impl World for Names<'_> {
    fn local_seconds(&self) -> i64 {
        0
    }
    fn written(&self, _: Stamp, _: i64, _: Option<&str>) -> Option<String> {
        None
    }
    fn copied(&self, _: usize) -> Option<String> {
        None
    }
    fn uuid(&self) -> String {
        String::new()
    }
    fn snippet(&self, name: &str) -> Option<String> {
        self.0.snippets.iter().find(|snippet| snippet.name == name).map(|snippet| snippet.text.clone())
    }
}

impl State {
    pub fn visit(&mut self, page: Page, now: i64, clock: &dyn Clock) -> Effect {
        self.set_aside();
        if page == Page::Files {
            self.files.clear();
            self.files_for = None;
            self.files_again = true;
        }
        self.notes_again = page == Page::Notes;
        if page == Page::Shots {
            self.files.clear();
            self.shots = None;
        }
        self.enter_waits = false;
        self.chose = false;
        self.page = page;
        self.filter = match page {
            Page::Translate => LANGUAGES.iter().position(|language| language.0 == self.web.to).unwrap_or(0),
            _ => 0,
        };
        self.layer = None;
        self.line = if matches!(page, Page::Files | Page::Translate) { LineEdit::long(4_000) } else { LineEdit::default() };
        self.expanded = true;
        self.refresh(now, clock);
        Effect::Redraw
    }

    /// Things that open inside the panel and need it on the screen.
    pub fn needs_panel(&self, id: &str) -> bool {
        self.tool_needs_panel(id) || id.starts_with("page:") || id.starts_with("new:") || !self.arguments_of(id).is_empty()
    }

    fn arguments_of(&self, id: &str) -> Vec<Argument> {
        let text = match (self.shelf.snippet(id), self.shelf.link(id)) {
            (Some(snippet), _) => &snippet.text,
            (_, Some(link)) => &link.link,
            _ => return Vec::new(),
        };
        arguments(text, &Names(&self.shelf))
    }

    /// Opens what belongs to a page.
    pub fn open_inside(&mut self, id: &str, now: i64, clock: &dyn Clock) -> Option<Effect> {
        if let Some(page) = Page::of(id) {
            self.used(id, now);
            return Some(self.visit(page, now, clock));
        }
        match id {
            "new:snippet" => return Some(self.edit_snippet(Snippet::default())),
            "new:size" => return Some(self.edit_size(None)),
            "new:calendar" => return Some(self.add_calendar()),
            "new:layout" => {
                return Some(self.show_form(Form {
                    title: "Save Window Layout".into(),
                    fields: vec![Field::new("Name", "", "Work")],
                    what: FormFor::Layout,
                    at: 0,
                    problem: String::new(),
                }))
            }
            "new:link" => {
                let copied = self.clips.list.first().filter(|clip| clip.kind == ClipKind::Link);
                let link = copied.map(|clip| clip.text.trim().to_string()).unwrap_or_default();
                return Some(self.edit_link(Link { link, ..Default::default() }));
            }
            _ => {}
        }
        if let Some(effect) = self.open_tool(id, now) {
            return Some(effect);
        }
        let links = id.ends_with(":links");
        if id.starts_with("import:") {
            return Some(Effect::Run(Go::Import { links }));
        }
        if id.starts_with("export:") {
            return Some(Effect::Run(Go::Export { links }));
        }
        (self.shelf.snippet(id).is_some() || self.shelf.link(id).is_some()).then(|| self.use_shelf(id, false, now))
    }

    /// Pastes a snippet or opens a quicklink, and asks for its arguments first.
    pub fn use_shelf(&mut self, id: &str, copy: bool, now: i64) -> Effect {
        let wanted = self.arguments_of(id);
        if wanted.is_empty() {
            return self.use_filled(id, Vec::new(), copy, now);
        }
        let fields = wanted.into_iter().map(|argument| {
            let label = if argument.name.is_empty() { "Argument" } else { &argument.name };
            let first = argument.default.or_else(|| argument.options.first().cloned()).unwrap_or_default();
            Field { options: argument.options, ..Field::new(label, &first, "") }
        });
        let title = self.shelf.snippet(id).map(|s| &s.name).or_else(|| self.shelf.link(id).map(|l| &l.name));
        self.show_form(Form {
            title: title.cloned().unwrap_or_default(),
            what: FormFor::Fill { id: id.into(), copy },
            fields: fields.collect(),
            at: 0,
            problem: String::new(),
        })
    }

    fn use_filled(&mut self, id: &str, values: Vec<(String, String)>, copy: bool, now: i64) -> Effect {
        self.used(id, now);
        self.layer = None;
        let id = id.to_string();
        Effect::Run(if id.starts_with("link:") { Go::Link { id, values, copy } } else { Go::Snippet { id, values, copy } })
    }

    // ----- Forms -----

    pub fn show_form(&mut self, form: Form) -> Effect {
        self.expanded = true;
        self.set_aside();
        let given = form.what == FormFor::Snippet(String::new()) && !form.fields[2].line.text().is_empty();
        let kept = !given && self.draft.as_ref().is_some_and(|draft| draft.what == form.what);
        let kept = if kept { self.draft.take() } else { None };
        self.layer = Some(Layer::Form(kept.unwrap_or(form)));
        Effect::Redraw
    }

    pub fn edit_snippet(&mut self, old: Snippet) -> Effect {
        let long = old.text.chars().count() > MOST_TEXT;
        self.show_form(Form {
            title: if old.id.is_empty() { "New Snippet" } else { "Edit Snippet" }.into(),
            fields: vec![
                Field::new("Name", &old.name, "My address"),
                Field::new("Keyword (optional)", &old.keyword, "Type it anywhere, such as !address"),
                Field::area("Text", &old.text, "What it turns into"),
            ],
            what: FormFor::Snippet(old.id),
            at: 0,
            problem: if long { "Only the first part fits".into() } else { String::new() },
        })
    }

    pub fn edit_link(&mut self, old: Link) -> Effect {
        self.show_form(Form {
            title: if old.id.is_empty() { "New Quicklink" } else { "Edit Quicklink" }.into(),
            fields: vec![
                Field::new("Name", &old.name, "My project"),
                Field::link("Link", &old.link, "Web page, folder, file or app link"),
            ],
            what: FormFor::Link(old.id),
            at: 0,
            problem: String::new(),
        })
    }

    pub fn edit_words(&mut self, emoji: &str) -> Effect {
        let words = self.book.words.get(emoji).cloned().unwrap_or_default();
        self.show_form(Form {
            title: format!("Search Words for {emoji}"),
            fields: vec![Field::new("Words", &words, "Words that find it")],
            what: FormFor::Words(emoji.into()),
            at: 0,
            problem: String::new(),
        })
    }

    pub fn edit_size(&mut self, old: Option<Size>) -> Effect {
        let part = |part: Option<Part>| {
            let wanted = match part {
                Some(Part::Percent(part)) => part,
                _ => 50,
            };
            PARTS.iter().position(|part| *part == wanted).unwrap_or(5)
        };
        let parts = || PARTS.iter().map(|part| format!("{part}%")).collect::<Vec<_>>();
        let (w, h) = (part(old.as_ref().map(|size| size.w)), part(old.as_ref().map(|size| size.h)));
        let at = old.as_ref().and_then(|size| Anchor::ALL.iter().position(|at| *at == size.at)).unwrap_or(0);
        self.show_form(Form {
            title: if old.is_some() { "Edit Window Size" } else { "New Window Size" }.into(),
            fields: vec![
                Field::new("Name", old.as_ref().map_or("", |size| &size.name), "Reading"),
                Field::pick("Width", parts(), w),
                Field::pick("Height", parts(), h),
                Field::pick("Place", Anchor::ALL.iter().map(|at| at.title().to_string()).collect(), at),
            ],
            what: FormFor::Size(old.map(|size| size.id).unwrap_or_default()),
            at: 0,
            problem: String::new(),
        })
    }

    /// Saves the form or runs it.
    pub fn submit(&mut self, now: i64, clock: &dyn Clock) -> Effect {
        let Some(Layer::Form(form)) = &self.layer else {
            return Effect::None;
        };
        if matches!(form.what, FormFor::Focus { .. } | FormFor::Group(_) | FormFor::NewScript | FormFor::Script(_)) {
            let form = form.clone();
            return self.submit_tool(&form, now).unwrap_or_else(|(at, problem)| {
                if let Some(Layer::Form(form)) = &mut self.layer {
                    form.at = at;
                    form.problem = problem;
                }
                Effect::Redraw
            });
        }
        if form.what == FormFor::Calendar {
            let text = |at: usize| form.fields[at].line.text().trim().to_string();
            let (name, link) = (text(0), text(1));
            return self.save_calendar(&name, &link, now, clock).unwrap_or_else(|(at, problem)| {
                if let Some(Layer::Form(form)) = &mut self.layer {
                    form.at = at;
                    form.problem = problem;
                }
                Effect::Redraw
            });
        }
        let text = |at: usize| form.fields[at].line.text().to_string();
        let saved = match form.what.clone() {
            FormFor::Focus { .. } | FormFor::Group(_) | FormFor::NewScript | FormFor::Script(_) | FormFor::Calendar => return Effect::None,
            FormFor::Fill { id, copy } => {
                let wanted = self.arguments_of(&id);
                let empty = wanted.iter().zip(&form.fields).position(|(argument, field)| {
                    field.line.text().is_empty() && argument.default.is_none()
                });
                if let Some(at) = empty {
                    if let Some(Layer::Form(form)) = &mut self.layer {
                        form.at = at;
                        form.problem = "This one is needed".into();
                    }
                    return Effect::Redraw;
                }
                let values = wanted.into_iter().zip(&form.fields).map(|(a, field)| (a.name, field.line.text().into()));
                let values = values.collect();
                return self.use_filled(&id, values, copy, now);
            }
            FormFor::Words(emoji) => {
                let words = text(0).trim().to_string();
                if words.is_empty() {
                    self.book.words.remove(&emoji);
                } else {
                    self.book.words.insert(emoji, words);
                }
                self.unsaved = true;
                self.layer = None;
                let place = self.place();
                self.renew(place, now, clock);
                return Effect::Redraw;
            }
            FormFor::Layout => {
                let name = text(0).trim().to_string();
                if name.is_empty() {
                    if let Some(Layer::Form(form)) = &mut self.layer {
                        form.problem = "It needs a name".into();
                    }
                    return Effect::Redraw;
                }
                self.layer = None;
                return Effect::Run(Go::SaveLayout(name));
            }
            FormFor::Size(id) => {
                let part = |at: usize| {
                    let here = PARTS.iter().find(|part| format!("{part}%") == text(at));
                    Part::Percent(here.copied().unwrap_or(50))
                };
                let at = Anchor::ALL.into_iter().find(|at| at.title() == text(3)).unwrap_or(Anchor::ALL[0]);
                let saved = self.room.save_size(Size { id, name: text(0), w: part(1), h: part(2), at });
                match saved {
                    Ok(id) => self.room_saved(&id, now, clock),
                    Err(error) => {
                        if let Some(Layer::Form(form)) = &mut self.layer {
                            form.problem = error.message().into();
                        }
                    }
                }
                return Effect::Redraw;
            }
            FormFor::Snippet(id) => {
                let new = Snippet { id, name: text(0), keyword: text(1), text: text(2) };
                self.shelf.save_snippet(new).map(|id| (id, Page::Snippets))
            }
            FormFor::Link(id) => {
                let app = self.shelf.link(&id).map(|link| link.app.clone()).unwrap_or_default();
                self.shelf.save_link(Link { id, name: text(0), link: text(1), app }).map(|id| (id, Page::Links))
            }
        };
        match saved {
            Ok((id, page)) => {
                self.shelf_changed = true;
                self.layer = None;
                self.place_shelf();
                self.visit(page, now, clock);
                self.pick_id(&id);
                self.say("Saved", now);
            }
            Err(error) => {
                if let Some(Layer::Form(form)) = &mut self.layer {
                    form.problem = error.message().into();
                }
            }
        }
        Effect::Redraw
    }

    /// A new or changed window size or layout:
    pub fn room_saved(&mut self, id: &str, now: i64, clock: &dyn Clock) {
        self.room_changed = true;
        self.layer = None;
        self.place_shelf();
        let name = self.title(id);
        self.visit(Page::Root, now, clock);
        self.line.set(&name);
        self.refresh(now, clock);
        self.pick_id(id);
        self.say("Saved", now);
    }

    // ----- Files -----

    /// What the file search should look for now.
    pub fn files_wanted(&self) -> Option<(String, FileKind)> {
        let on = self.page == Page::Files && self.settings.files != "off";
        on.then(|| (self.line.text().trim().to_string(), FileKind::EVERY.get(self.filter).copied().unwrap_or_default()))
    }

    /// The pictures of the screen, newest first.
    pub fn place_shots(&mut self, list: Vec<Found>, now: i64, clock: &dyn Clock) {
        if self.page == Page::Shots {
            self.shots = Some(list);
            self.refresh(now, clock);
        }
    }

    pub fn files_fresh(&self) -> bool {
        self.files_for.is_some() && self.files_for == self.files_wanted()
    }

    /// An answer of the file search.
    pub fn place_files(&mut self, wanted: (String, FileKind), list: Vec<Found>, complete: bool, now: i64, clock: &dyn Clock) {
        let same = self.files_for.as_ref() == Some(&wanted);
        let old = self.file().filter(|_| same).map(|found| found.path.clone());
        let at = self.picked;
        let menu = matches!(self.layer, Some(Layer::Actions(_)));
        self.files = list;
        self.chose &= same;
        self.files_for = Some(wanted);
        self.listing = !complete;
        if self.page != Page::Files {
            return;
        }
        self.refresh(now, clock);
        let kept = old.and_then(|path| {
            self.rows.iter().position(|row| matches!(row, Row::File(at) if self.files[*at].path == path))
        });
        match kept {
            Some(row) => self.picked = row,
            None => {
                if menu {
                    self.layer = None;
                }
                if same {
                    self.picked = at.min(self.rows.len().saturating_sub(1)).max(self.picked);
                }
            }
        }
    }

    /// Takes a file out of the list.
    pub fn drop_file(&mut self, gone: &str, now: i64, clock: &dyn Clock) {
        let old = self.file().map(|found| found.path.clone());
        let at = self.picked;
        self.files.retain(|found| found.path != gone);
        if let Some(shots) = &mut self.shots {
            shots.retain(|found| found.path != gone);
        }
        if !matches!(self.page, Page::Files | Page::Shots) {
            return;
        }
        self.refresh(now, clock);
        let kept = self.rows.iter().position(|row| matches!(row, Row::File(at) if Some(&self.files[*at].path) == old.as_ref()));
        self.picked = kept.unwrap_or_else(|| at.min(self.rows.len().saturating_sub(1)).max(self.picked));
    }

    pub fn file(&self) -> Option<&Found> {
        match self.row()? {
            Row::File(at) => self.files.get(*at),
            _ => None,
        }
    }

    fn file_act(&mut self, act: Act, now: i64, clock: &dyn Clock) -> Effect {
        let Some(found) = self.file().cloned() else {
            return Effect::None;
        };
        let path = found.path;
        let run = |how| Effect::Run(Go::File { path: path.clone(), how });
        match act {
            Act::Folder => Effect::Run(Go::ShowFile(path)),
            Act::OpenWith => run(FileDo::OpenWith),
            Act::CopyFile => run(FileDo::Copy),
            Act::CopyPath => Effect::Run(Go::Copy(path)),
            Act::CopyName => Effect::Run(Go::Copy(file_name(&path).to_string())),
            Act::LookInside if found.folder => {
                self.filter = 0;
                self.line.set(&format!("{}\\", path.trim_end_matches('\\')));
                self.edited(now, clock)
            }
            Act::MakeLink => {
                let name = file_name(&path).to_string();
                self.edit_link(Link { name, link: path, ..Default::default() })
            }
            Act::LeaveOut => {
                self.book.left_out.insert(path.clone());
                self.unsaved = true;
                self.drop_file(&path, now, clock);
                self.say("Left out. You can bring it back in Search Settings.", now);
                Effect::Redraw
            }
            Act::Delete => {
                let question = format!("Move {} to the Recycle Bin?", file_name(&path));
                let go = Go::File { path, how: FileDo::Recycle };
                self.layer = Some(Layer::Ask { go, question, yes: false, since: now });
                Effect::Redraw
            }
            _ => Effect::None,
        }
    }

    // ----- Lists -----

    /// Puts the snippets and quicklinks into the list of items again.
    pub fn place_shelf(&mut self) {
        self.extra.resize(self.items.len(), Extra::default());
        let own = |item: &Item| {
            matches!(item.kind, ItemKind::Snippet | ItemKind::Link)
                || item.id.starts_with("size:")
                || item.id.starts_with("layout:")
                || item.id.starts_with("script:")
        };
        let kept: Vec<bool> = self.items.iter().map(|item| !own(item)).collect();
        let mut keep = kept.iter();
        self.items.retain(|_| *keep.next().unwrap_or(&true));
        let mut keep = kept.iter();
        self.extra.retain(|_| *keep.next().unwrap_or(&true));
        let item = |id: &str, title: &str, kind, word: &str| Item {
            id: id.into(),
            title: title.into(),
            kind,
            words: if word.is_empty() { Vec::new() } else { vec![word.to_string()] },
        };
        for link in &self.shelf.links {
            let place = link.link.split('{').next().unwrap_or_default();
            self.items.push(item(&link.id, &link.name, ItemKind::Link, place));
        }
        for snippet in &self.shelf.snippets {
            self.items.push(item(&snippet.id, &snippet.name, ItemKind::Snippet, &snippet.keyword));
        }
        for size in &self.room.sizes {
            self.items.push(item(&size.id, &size.name, ItemKind::Window, "window size"));
        }
        for layout in &self.room.layouts {
            self.items.push(item(&layout.id, &layout.name, ItemKind::Window, "window layout"));
        }
        self.extra.resize(self.items.len(), Extra::default());
        for script in self.script_items() {
            self.extra.push(Extra { path: script.id.strip_prefix("script:").map(String::from), store: false });
            self.items.push(script);
        }
    }

    /// Fills the rows of every page but the first one.
    pub fn list_page(&mut self, now: i64) {
        let text = self.line.text().trim().to_string();
        match self.page {
            Page::Root => {}
            Page::Notes => self.list_notes(&text),
            Page::Groups => self.list_groups(&text),
            Page::Output => self.rows.push(Row::Output),
            Page::Weather | Page::Translate | Page::Schedule | Page::Cards => self.list_board(&text),
            Page::Clips => self.list_clips(&text, now),
            Page::Emoji => self.list_emoji(&text, now),
            Page::Shots => {
                let mut found: Vec<(i32, Found)> = Vec::new();
                for shot in self.shots.iter().flatten() {
                    let name = file_name(&shot.path);
                    match rutova_core::search::fuzzy(&text, name) {
                        _ if text.is_empty() => found.push((0, shot.clone())),
                        Some(points) => found.push((points, shot.clone())),
                        None => {}
                    }
                }
                found.sort_by_key(|one| -one.0);
                self.files = found.into_iter().map(|one| one.1).collect();
                self.rows.extend((0..self.files.len()).map(Row::File));
            }
            Page::Files if self.settings.files == "off" => self.rows.push(Row::Off),
            Page::Files => {
                if self.files_for.as_ref().is_some_and(|asked| asked.0.is_empty()) && !self.files.is_empty() {
                    self.rows.push(Row::Heading("Changed Last"));
                }
                self.rows.extend((0..self.files.len()).map(Row::File));
            }
            Page::Snippets | Page::Links => {
                let kind = if self.page == Page::Links { ItemKind::Link } else { ItemKind::Snippet };
                let mut found: Vec<usize> = if text.is_empty() {
                    (0..self.items.len()).collect()
                } else {
                    search(&self.items, &text, &self.book, now / 1000, usize::MAX)
                };
                found.retain(|at| self.items[*at].kind == kind);
                if text.is_empty() {
                    found.sort_by_key(|at| self.items[*at].title.to_lowercase());
                }
                self.rows.extend(found.into_iter().map(Row::Item));
                self.rows.push(Row::New);
            }
        }
    }

    fn list_clips(&mut self, text: &str, now: i64) {
        let kinds = [None, Some(ClipKind::Text), Some(ClipKind::Image), Some(ClipKind::Files), Some(ClipKind::Link), Some(ClipKind::Color)];
        let kind = kinds.get(self.filter).copied().flatten();
        let mut last = "";
        for at in self.clips.find(text, kind) {
            let clip = &self.clips.list[at];
            let heading = if clip.pinned { "Pinned" } else { age(self.local(clip.last), self.local(now / 1000)) };
            if heading != last {
                self.rows.push(Row::Heading(heading));
                last = heading;
            }
            self.rows.push(Row::Clip(clip.id));
        }
        if !self.settings.clipboard && self.rows.is_empty() {
            self.rows.push(Row::Off);
        }
    }

    fn list_emoji(&mut self, text: &str, now: i64) {
        let all = emoji::all();
        let group = self.filter.checked_sub(1).and_then(|at| emoji::Group::ALL.get(at).copied());
        let fits = |at: &usize| group.is_none_or(|group| all[*at].group == group);
        if !text.is_empty() {
            let found = emoji::find(text, &self.book.words, usize::MAX);
            self.rows.extend(found.into_iter().filter(fits).take(FOUND).map(Row::Emoji));
            return;
        }
        let mut section = |name: &'static str, list: Vec<usize>| {
            if !list.is_empty() {
                self.rows.push(Row::Heading(name));
                self.rows.extend(list.into_iter().map(Row::Emoji));
            }
        };
        if group.is_none() {
            let pins: Vec<usize> = self.book.pins.iter().filter_map(|text| emoji::position(text)).collect();
            let mut often: Vec<(f64, usize)> = self
                .book
                .uses
                .keys()
                .filter_map(|id| Some((self.book.liking(id, now / 1000), emoji::position(id.strip_prefix("emoji:")?)?)))
                .filter(|(liking, at)| *liking > 0.0 && !pins.contains(at))
                .collect();
            often.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            often.truncate(OFTEN);
            section("Pinned", pins);
            section("Used Most", often.into_iter().map(|hit| hit.1).collect());
        }
        for one in emoji::Group::ALL {
            if group.is_none_or(|group| group == one) {
                section(one.title(), (0..all.len()).filter(|at| all[*at].group == one).collect());
            }
        }
    }

    // ----- What is picked -----

    pub fn clip(&self) -> Option<&Clip> {
        match self.row()? {
            Row::Clip(id) => self.clips.get(*id),
            _ => None,
        }
    }

    pub fn emoji(&self) -> Option<&'static Emoji> {
        match self.row()? {
            Row::Emoji(at) => emoji::all().get(*at),
            _ => None,
        }
    }

    /// The menu entries of a copy or an emoji.
    pub fn page_acts(&self) -> Vec<(Act, String, &'static str)> {
        let mut acts: Vec<(Act, String, &'static str)> = Vec::new();
        let mut add = |act: Act, name: &str, keys: &'static str| acts.push((act, name.to_string(), keys));
        if let Some(clip) = self.clip() {
            add(Act::Copy, "Copy", "Ctrl Enter");
            if clip.html.is_some() {
                add(Act::PastePlain, "Paste as Plain Text", "Ctrl Shift Enter");
            }
            match clip.kind {
                ClipKind::Link => add(Act::OpenCopied, "Open in Browser", "Ctrl O"),
                ClipKind::Files => add(Act::OpenCopied, "Show in Folder", "Ctrl O"),
                _ => {}
            }
            add(Act::Pin, if clip.pinned { "Unpin" } else { "Pin" }, "Ctrl Shift P");
            if !matches!(clip.kind, ClipKind::Image | ClipKind::Files) {
                add(Act::SaveSnippet, "Save as Snippet", "Ctrl S");
            }
            if !clip.program.is_empty() {
                add(Act::Ignore, &format!("Keep Nothing from {}", clip.source()), "");
            }
            add(Act::Delete, "Delete", "Ctrl X");
            add(Act::DeleteAll, "Delete All", "Ctrl Shift X");
        } else if let Some(found) = self.file() {
            add(Act::Folder, "Show in Folder", "Ctrl Enter");
            if found.folder {
                add(Act::LookInside, "Look Inside", "Tab");
            } else {
                add(Act::OpenWith, "Open With", "Ctrl O");
            }
            add(Act::CopyFile, if found.folder { "Copy Folder" } else { "Copy File" }, "Ctrl Shift C");
            add(Act::CopyPath, "Copy Path", "");
            add(Act::CopyName, "Copy Name", "");
            add(Act::MakeLink, "Create Quicklink", "");
            if self.page == Page::Files {
                add(Act::LeaveOut, "Leave Out of Search", "");
            }
            add(Act::Delete, "Move to Recycle Bin", "Ctrl X");
        } else if let Some(emoji) = self.emoji() {
            add(Act::Copy, "Copy", "Ctrl Enter");
            if emoji.tones {
                add(Act::Tones, "Paste with Skin Tone", "");
            }
            add(Act::UsualTone, "Usual Skin Tone", "");
            let pinned = self.book.pins.iter().any(|pin| pin == emoji.text);
            add(Act::Pin, if pinned { "Unpin" } else { "Pin" }, "Ctrl Shift P");
            add(Act::Words, "Set Search Words", "Ctrl E");
            add(Act::CopyCode, "Copy Code", "");
        }
        acts
    }

    pub fn page_act(&mut self, act: Act, now: i64, clock: &dyn Clock) -> Effect {
        if let Some(emoji) = self.emoji() {
            return self.emoji_act(act, emoji, now, clock);
        }
        if self.file().is_some() {
            return self.file_act(act, now, clock);
        }
        let Some(clip) = self.clip().cloned() else {
            return Effect::None;
        };
        match act {
            Act::Copy => Effect::Run(Go::CopyClip(clip.id)),
            Act::PastePlain => Effect::Run(Go::PasteClip { id: clip.id, plain: true }),
            Act::OpenCopied if clip.kind == ClipKind::Files => {
                Effect::Run(Go::ShowFile(clip.text.lines().next().unwrap_or_default().into()))
            }
            Act::OpenCopied => Effect::Run(Go::Address(
                rutova_core::search::commands::web_address(&clip.text).unwrap_or_default(),
            )),
            Act::SaveSnippet => self.edit_snippet(Snippet { text: clip.text, ..Default::default() }),
            Act::Ignore => {
                self.book.ignored.insert(file_name(&clip.program).to_lowercase());
                self.unsaved = true;
                self.say(&format!("Nothing new is kept from {}", clip.source()), now);
                Effect::Redraw
            }
            Act::DeleteAll => {
                let question = "Delete everything you copied, also what is pinned?".into();
                self.layer = Some(Layer::Ask { go: Go::DeleteClips, question, yes: false, since: now });
                Effect::Redraw
            }
            Act::Pin => {
                self.clips.toggle_pin(clip.id);
                self.clips_changed = true;
                let place = self.place();
                self.renew(place, now, clock);
                Effect::Redraw
            }
            Act::Delete => {
                self.clips.remove(clip.id);
                self.clips_changed = true;
                let at = self.picked;
                self.refresh(now, clock);
                let real = |row: &Row| !row.is_heading();
                let next = (at..self.rows.len()).find(|i| real(&self.rows[*i]));
                self.picked = next.or_else(|| self.rows.iter().rposition(real)).unwrap_or(0);
                Effect::Redraw
            }
            _ => Effect::None,
        }
    }

    fn emoji_act(&mut self, act: Act, emoji: &'static Emoji, now: i64, clock: &dyn Clock) -> Effect {
        let tones = |make: fn(u8) -> Act| -> Vec<(Act, String, &'static str)> {
            (0u8..6)
                .map(|tone| {
                    let sample = if emoji.tones { emoji } else { &emoji::all()[emoji::position("👍").unwrap_or(0)] };
                    let name = emoji::TONES[tone as usize];
                    (make(tone), format!("{}   {name}", emoji::with_tone(sample, tone)), "")
                })
                .collect()
        };
        match act {
            Act::Copy => Effect::Run(Go::Copy(self.toned(emoji))),
            Act::CopyCode => Effect::Run(Go::Copy(emoji::code(&self.toned(emoji)))),
            Act::Words => self.edit_words(emoji.text),
            Act::Tones => self.show_menu(tones(Act::Tone), 0, false),
            Act::UsualTone => self.show_menu(tones(Act::SetTone), self.book.tone as usize, false),
            Act::Tone(tone) => {
                self.used(&format!("emoji:{}", emoji.text), now);
                Effect::Run(Go::Type(emoji::with_tone(emoji, tone)))
            }
            Act::SetTone(tone) => {
                self.book.tone = tone;
                self.unsaved = true;
                Effect::Redraw
            }
            Act::Pin => {
                self.book.toggle_pin(emoji.text);
                self.unsaved = true;
                let place = self.place();
                self.renew(place, now, clock);
                Effect::Redraw
            }
            _ => Effect::None,
        }
    }

    pub fn toned(&self, emoji: &Emoji) -> String {
        emoji::with_tone(emoji, if emoji.tones { self.book.tone } else { 0 })
    }

    pub fn show_menu(&mut self, acts: Vec<(Act, String, &'static str)>, picked: usize, top: bool) -> Effect {
        self.expanded = true;
        self.layer = Some(Layer::Actions(Menu { line: LineEdit::default(), acts, picked, top }));
        Effect::Redraw
    }

    pub fn open_filter(&mut self) -> Effect {
        let names = self.page.filters();
        if names.is_empty() {
            return Effect::None;
        }
        let acts = names.into_iter().enumerate().map(|(at, name)| (Act::Filter(at), name.to_string(), ""));
        self.show_menu(acts.collect(), self.filter, true)
    }

    /// Lines of the emoji page, as places in `rows`.
    fn lines(&self) -> Vec<Vec<usize>> {
        let mut lines: Vec<Vec<usize>> = Vec::new();
        let mut open = false;
        for (at, row) in self.rows.iter().enumerate() {
            if row.is_heading() {
                open = false;
                continue;
            }
            match lines.last_mut().filter(|line| open && line.len() < COLUMNS) {
                Some(line) => line.push(at),
                None => lines.push(vec![at]),
            }
            open = true;
        }
        lines
    }

    /// Up or down in the grid, staying in the same column where there is one.
    pub fn step_line(&mut self, by: isize) {
        let lines = self.lines();
        let spot = lines.iter().enumerate().find_map(|(y, line)| Some((y, line.iter().position(|at| *at == self.picked)?)));
        let Some((y, x)) = spot else {
            return;
        };
        let last = lines.len() as isize - 1;
        let to = match by {
            -1 if y == 0 => last,
            1 if y as isize == last => 0,
            _ => (y as isize + by).clamp(0, last),
        };
        let line = &lines[to as usize];
        self.picked = line[x.min(line.len() - 1)];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::Fixed;
    use crate::state::Key;
    use rutova_core::search::commands;

    fn ready() -> State {
        let mut state = State { items: commands::items(true), ..Default::default() };
        let now = 1_798_000_000;
        for (text, ago) in [("old", 86_400 * 3), ("https://github.com", 60), ("new words", 0)] {
            state.clips.add(Clip::text(text.into(), None, "C:\\chrome.exe".into(), now - ago));
        }
        state.open(now * 1000, &Fixed);
        state
    }

    fn open(state: &mut State, id: &str) -> Effect {
        state.go(Go::Open(id.into()), 1_798_000_000_000, &Fixed)
    }

    fn press(state: &mut State, key: Key) -> Effect {
        state.key(key, 1_798_000_000_000, &Fixed)
    }

    fn write(state: &mut State, text: &str) {
        state.type_text(text, 1_798_000_000_000, &Fixed);
    }

    fn form(state: &State) -> &Form {
        match &state.layer {
            Some(Layer::Form(form)) => form,
            _ => panic!("no form"),
        }
    }

    #[test]
    fn a_page_opens_from_the_list_and_esc_goes_back() {
        let mut state = ready();
        write(&mut state, "clipboard history");
        assert_eq!(press(&mut state, Key::Enter), Effect::Redraw);
        assert_eq!((state.page, state.line.text()), (Page::Clips, ""));
        write(&mut state, "x");
        press(&mut state, Key::Esc);
        assert_eq!(state.page, Page::Clips);
        press(&mut state, Key::Esc);
        assert_eq!(state.page, Page::Root);
        open(&mut state, "page:emoji");
        press(&mut state, Key::Backspace { word: false });
        assert_eq!(state.page, Page::Root);
        assert_eq!(press(&mut state, Key::Esc), Effect::Close);
    }

    #[test]
    fn screenshots_are_found_by_name_and_need_no_file_search() {
        let mut state = ready();
        state.settings.files = "off".into();
        open(&mut state, "page:shots");
        assert!(state.rows.is_empty() && state.files_wanted().is_none());
        let shot = |name: &str| Found { path: format!("C:\\Shots\\{name}.png"), folder: false, changed: 5 };
        state.place_shots(vec![shot("Screenshot 2"), shot("Budget"), shot("Screenshot 1")], 0, &Fixed);
        assert_eq!((state.rows.len(), state.file().unwrap().path.as_str()), (3, "C:\\Shots\\Screenshot 2.png"));
        write(&mut state, "budg");
        assert_eq!(state.rows.len(), 1);
        assert!(!state.page_acts().iter().any(|act| act.0 == Act::LeaveOut));
        state.drop_file("C:\\Shots\\Budget.png", 0, &Fixed);
        assert!(state.rows.is_empty());
        press(&mut state, Key::Esc);
        assert_eq!(state.rows.len(), 2);
        press(&mut state, Key::Esc);
        open(&mut state, "page:shots");
        assert!(state.shots.is_none() && state.rows.is_empty());
    }

    #[test]
    fn an_app_can_quit_when_it_is_not_used() {
        let mut state = ready();
        state.items.push(Item { id: "app:x".into(), title: "Zebra".into(), kind: ItemKind::App, words: Vec::new() });
        state.extra.resize(state.items.len() - 1, Extra::default());
        state.extra.push(Extra { path: Some("C:\\Zebra\\zebra.exe".into()), store: false });
        assert!(!crate::idle::can_quit("app:x", Some("C:\\Windows\\explorer.exe")));
        write(&mut state, "zebra");
        for picks in [3, 0] {
            press(&mut state, Key::Actions);
            write(&mut state, "quit");
            press(&mut state, Key::Enter);
            press(&mut state, Key::PageUp);
            for _ in 0..picks {
                press(&mut state, Key::Down);
            }
            press(&mut state, Key::Enter);
            assert_eq!(state.book.quits.get("app:x").copied(), (picks == 3).then_some(30));
        }
    }

    #[test]
    fn copies_are_pasted_pinned_and_deleted() {
        let mut state = ready();
        open(&mut state, "page:clips");
        assert_eq!(state.rows[0], Row::Heading("Today"));
        let newest = state.clip().unwrap().id;
        assert_eq!(press(&mut state, Key::Enter), Effect::Run(Go::PasteClip { id: newest, plain: false }));
        assert_eq!(press(&mut state, Key::Second), Effect::Run(Go::CopyClip(newest)));
        press(&mut state, Key::Down);
        press(&mut state, Key::Shortcut("Ctrl Shift P"));
        assert_eq!(state.rows[0], Row::Heading("Pinned"));
        assert_eq!(state.clip().unwrap().text, "https://github.com");
        press(&mut state, Key::Shortcut("Ctrl X"));
        assert_eq!(state.clips.list.len(), 2);
        assert!(state.clips_changed && state.clip().is_some());
        for _ in 0..3 {
            press(&mut state, Key::Shortcut("Ctrl X"));
        }
        assert!(state.clips.list.is_empty() && state.row().is_none());
        assert_eq!(press(&mut state, Key::Enter), Effect::None);
    }

    #[test]
    fn deleting_all_asks_first() {
        let mut state = ready();
        open(&mut state, "page:clips");
        press(&mut state, Key::Shortcut("Ctrl Shift X"));
        press(&mut state, Key::Enter);
        assert_eq!(state.clips.list.len(), 3);
        press(&mut state, Key::Shortcut("Ctrl Shift X"));
        press(&mut state, Key::Tab);
        assert_eq!(press(&mut state, Key::Enter), Effect::Redraw);
        assert!(state.clips.list.is_empty() && state.clips_changed);
    }

    #[test]
    fn a_type_is_picked_with_the_filter() {
        let mut state = ready();
        open(&mut state, "page:clips");
        press(&mut state, Key::Filter);
        write(&mut state, "links");
        press(&mut state, Key::Enter);
        assert_eq!(state.rows.len(), 2);
        assert_eq!(state.clip().unwrap().kind, ClipKind::Link);
        assert!(state.layer.is_none());
    }

    #[test]
    fn a_snippet_is_made_used_and_deleted() {
        let mut state = ready();
        open(&mut state, "new:snippet");
        write(&mut state, "Mail");
        press(&mut state, Key::Tab);
        write(&mut state, "!m");
        press(&mut state, Key::Tab);
        write(&mut state, "Hi {argument name=\"who\"}\n");
        press(&mut state, Key::Enter);
        write(&mut state, "Bye");
        press(&mut state, Key::Second);
        assert!(state.layer.is_none() && state.shelf_changed);
        assert_eq!(state.shelf.snippets[0].text, "Hi {argument name=\"who\"}\n\nBye");
        let id = state.item().unwrap().id.clone();
        assert!(state.needs_panel(&id));
        press(&mut state, Key::Enter);
        press(&mut state, Key::Enter);
        assert_eq!(form(&state).problem, "This one is needed");
        write(&mut state, "Robin");
        let values = vec![("who".to_string(), "Robin".to_string())];
        assert_eq!(press(&mut state, Key::Enter), Effect::Run(Go::Snippet { id: id.clone(), values, copy: false }));
        press(&mut state, Key::Shortcut("Ctrl X"));
        assert_eq!(state.shelf.snippets.len(), 1, "it asks first");
        press(&mut state, Key::Tab);
        press(&mut state, Key::Enter);
        assert!(state.shelf.snippets.is_empty() && !state.items.iter().any(|item| item.id == id));
    }

    #[test]
    fn a_half_written_snippet_survives_a_click_outside() {
        let mut state = ready();
        open(&mut state, "new:snippet");
        write(&mut state, "Half");
        state.closed(1_798_000_000_000, false);
        state.open(1_798_000_001_000, &Fixed);
        assert_eq!(form(&state).fields[0].line.text(), "Half");
        state.closed(1_798_000_000_000, false);
        state.open(1_798_009_000_000, &Fixed);
        assert!(state.layer.is_none());
        open(&mut state, "new:snippet");
        assert_eq!(form(&state).fields[0].line.text(), "Half");
        press(&mut state, Key::Esc);
        open(&mut state, "new:snippet");
        assert_eq!(form(&state).fields[0].line.text(), "");
    }

    #[test]
    fn files_are_found_opened_and_looked_into() {
        let mut state = ready();
        state.settings.files = "mine".into();
        let now = 1_798_000_000_000;
        write(&mut state, "report");
        state.picked = state.rows.iter().position(|row| *row == Row::AskFiles).unwrap();
        press(&mut state, Key::Enter);
        assert_eq!(state.files_wanted(), Some(("report".into(), FileKind::All)));
        assert_eq!(press(&mut state, Key::Enter), Effect::None);
        assert!(state.enter_waits);
        let found = |path: &str, folder| Found { path: path.into(), folder, changed: 5 };
        let list = vec![found("C:\\a\\report.txt", false), found("C:\\a\\Reports", true)];
        let wanted = state.files_wanted().unwrap();
        state.place_files(wanted.clone(), list.clone(), false, now, &Fixed);
        assert!(state.files_fresh() && state.listing);
        press(&mut state, Key::Down);
        let mut more = vec![found("C:\\report", true)];
        more.extend(list);
        state.place_files(wanted, more, true, now, &Fixed);
        assert_eq!(state.file().unwrap().path, "C:\\a\\Reports");
        press(&mut state, Key::Tab);
        assert_eq!(state.files_wanted().unwrap().0, "C:\\a\\Reports\\");
        assert_eq!(press(&mut state, Key::Enter), Effect::None);
        press(&mut state, Key::Down);
        let shown = state.file().unwrap().path.clone();
        assert_eq!(press(&mut state, Key::Enter), Effect::Run(Go::File { path: shown, how: FileDo::Open }));
        state.enter_waits = true;
        state.closed(now, false);
        assert!(!state.enter_waits);
        let wanted = state.files_wanted().unwrap();
        state.place_files(wanted, vec![found("C:\\a\\Reports\\b.txt", false)], true, now, &Fixed);
        let path = "C:\\a\\Reports\\b.txt".to_string();
        assert_eq!(press(&mut state, Key::Second), Effect::Run(Go::ShowFile(path.clone())));
        press(&mut state, Key::Shortcut("Ctrl X"));
        assert!(matches!(state.layer, Some(Layer::Ask { yes: false, .. })));
        press(&mut state, Key::Enter);
        assert!(state.layer.is_none());
        press(&mut state, Key::Shortcut("Ctrl X"));
        press(&mut state, Key::Tab);
        assert_eq!(press(&mut state, Key::Enter), Effect::Run(Go::File { path, how: FileDo::Recycle }));
    }

    #[test]
    fn a_window_size_is_made_without_typing_numbers() {
        let mut state = ready();
        open(&mut state, "new:size");
        write(&mut state, "Reading");
        press(&mut state, Key::Tab);
        press(&mut state, Key::Right { word: false, select: false });
        press(&mut state, Key::Second);
        let size = state.room.sizes[0].clone();
        assert_eq!((size.w, size.h), (Part::Percent(60), Part::Percent(50)));
        assert_eq!(state.item().unwrap().id, size.id);
        press(&mut state, Key::Shortcut("Ctrl E"));
        assert_eq!(form(&state).fields[1].line.text(), "60%");
        press(&mut state, Key::Esc);
        press(&mut state, Key::Shortcut("Ctrl X"));
        press(&mut state, Key::Tab);
        press(&mut state, Key::Enter);
        assert!(state.room.sizes.is_empty() && state.room_changed);
        open(&mut state, "new:layout");
        assert_eq!(press(&mut state, Key::Second), Effect::Redraw);
        write(&mut state, "Work");
        assert_eq!(press(&mut state, Key::Second), Effect::Run(Go::SaveLayout("Work".into())));
    }

    #[test]
    fn another_form_does_not_throw_a_draft_away() {
        let mut state = ready();
        let link = Link { name: "a".into(), link: "https://a.com/{argument}".into(), ..Default::default() };
        let id = state.shelf.save_link(link).unwrap();
        state.place_shelf();
        open(&mut state, "new:snippet");
        write(&mut state, "Half");
        open(&mut state, &id);
        assert!(matches!(form(&state).what, FormFor::Fill { .. }));
        write(&mut state, "x");
        press(&mut state, Key::Enter);
        open(&mut state, "page:clips");
        open(&mut state, "new:snippet");
        assert_eq!(form(&state).fields[0].line.text(), "Half");
        press(&mut state, Key::Tab);
        press(&mut state, Key::Tab);
        write(&mut state, "text");
        press(&mut state, Key::Second);
        open(&mut state, "new:snippet");
        assert_eq!(form(&state).fields[0].line.text(), "", "a saved one is done");
    }

    #[test]
    fn a_quicklink_is_in_the_normal_search() {
        let mut state = ready();
        open(&mut state, "new:link");
        write(&mut state, "My Repo");
        press(&mut state, Key::Tab);
        write(&mut state, "github.com/x");
        press(&mut state, Key::Enter);
        let id = state.shelf.links[0].id.clone();
        press(&mut state, Key::Esc);
        write(&mut state, "my repo");
        assert_eq!(state.item().unwrap().id, id);
        assert_eq!(press(&mut state, Key::Enter), Effect::Run(Go::Link { id, values: vec![], copy: false }));
    }

    #[test]
    fn fixed_answers_are_turned_with_the_arrows() {
        let mut state = ready();
        let link = "https://a.com/{argument name=\"x\" options=\"one, two\"}";
        let id = state.shelf.save_link(Link { name: "a".into(), link: link.into(), ..Default::default() }).unwrap();
        state.place_shelf();
        open(&mut state, &id);
        write(&mut state, "nothing");
        press(&mut state, Key::Right { word: false, select: false });
        let values = vec![("x".to_string(), "two".to_string())];
        assert_eq!(press(&mut state, Key::Enter), Effect::Run(Go::Link { id, values, copy: false }));
    }

    #[test]
    fn arrows_walk_the_emoji_grid() {
        let mut state = ready();
        open(&mut state, "page:emoji");
        let start = state.picked;
        press(&mut state, Key::Down);
        assert_eq!(state.picked, start + COLUMNS);
        press(&mut state, Key::Right { word: false, select: false });
        press(&mut state, Key::Up);
        assert_eq!(state.picked, start + 1);
        for _ in 0..600 {
            press(&mut state, Key::Down);
            assert!(state.emoji().is_some());
        }
        for key in [Key::PageUp, Key::PageDown, Key::Up] {
            press(&mut state, key);
            assert!(state.emoji().is_some());
        }
    }

    #[test]
    fn an_emoji_is_typed_with_the_usual_tone_and_remembered() {
        let mut state = ready();
        open(&mut state, "page:emoji");
        write(&mut state, "thumbs up");
        assert_eq!(state.emoji().unwrap().text, "👍");
        press(&mut state, Key::Actions);
        write(&mut state, "usual");
        press(&mut state, Key::Enter);
        write(&mut state, "dark");
        press(&mut state, Key::Down);
        press(&mut state, Key::Enter);
        assert!(state.book.tone >= 4);
        let Effect::Run(Go::Type(text)) = press(&mut state, Key::Enter) else { panic!() };
        assert!(text.starts_with("👍") && text.len() > "👍".len());
        press(&mut state, Key::Esc);
        assert_eq!(state.rows[0], Row::Heading("Used Most"));
        assert_eq!(state.emoji().unwrap().text, "👍");
    }
}
