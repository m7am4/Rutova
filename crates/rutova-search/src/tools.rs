//! Notes, focus sessions and scripts inside the panel.

use crate::pages::{Field, Form, FormFor, Page};
use crate::state::{Act, Effect, Go, Layer, Row, State};
use rutova_core::search::calc::Clock;
use rutova_core::search::focus::{Group, Plan};
use rutova_core::search::scripts::{Mode, Script};
use rutova_core::search::{Item, ItemKind};

const LENGTHS: [(u32, &str); 7] = [
    (15, "15 minutes"),
    (25, "25 minutes"),
    (45, "45 minutes"),
    (60, "1 hour"),
    (90, "1 hour and a half"),
    (120, "2 hours"),
    (0, "No limit"),
];
const BLOCK: &str = "Block these";
const ALLOW: &str = "Allow only these";
const ALL_GROUPS: &str = "All groups";
pub const KINDS: [(&str, &str); 5] =
    [("ps1", "PowerShell"), ("bat", "Batch"), ("py", "Python"), ("js", "JavaScript"), ("sh", "Bash")];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteDo {
    Toggle,
    New,
    Open(String),
    Delete(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FocusDo {
    Start(Plan),
    Change(Plan),
    Pause,
    Resume,
    Finish,
}

/// What a script writes, on a page of its own.
#[derive(Debug, Clone, Default)]
pub struct Output {
    pub title: String,
    pub path: String,
    pub values: Vec<String>,
    pub text: String,
    pub running: bool,
    pub failed: bool,
}

impl State {
    // ----- Commands -----

    /// What a command of notes, focus or scripts does.
    pub fn open_tool(&mut self, id: &str, now: i64) -> Option<Effect> {
        let effect = match id {
            "notes:toggle" => Effect::Run(Go::Note(NoteDo::Toggle)),
            "notes:new" => Effect::Run(Go::Note(NoteDo::New)),
            "focus:start" | "focus:edit" => self.edit_focus(None),
            "focus:toggle" => match (&self.focus, self.rooms.last.clone()) {
                (Some(_), _) => Effect::Run(Go::Focus(FocusDo::Finish)),
                (None, Some(plan)) => Effect::Run(Go::Focus(FocusDo::Start(plan))),
                (None, None) => self.edit_focus(None),
            },
            "focus:pause" | "focus:resume" | "focus:finish" if self.focus.is_none() => {
                self.expanded = true;
                self.say("No focus session is running", now);
                return Some(Effect::Redraw);
            }
            "focus:pause" => Effect::Run(Go::Focus(FocusDo::Pause)),
            "focus:resume" => Effect::Run(Go::Focus(FocusDo::Resume)),
            "focus:finish" => Effect::Run(Go::Focus(FocusDo::Finish)),
            "new:group" => self.edit_group(None),
            "new:script" | "scripts:open" if self.settings.scripts.is_empty() => Effect::Run(Go::Preferences),
            "scripts:open" => Effect::Run(Go::ShowFile(self.settings.scripts.clone())),
            "new:script" => self.show_form(Form {
                title: "New Script".into(),
                fields: vec![
                    Field::new("Name", "", "Clean my downloads"),
                    Field::pick("Kind", KINDS.iter().map(|kind| kind.1.to_string()).collect(), 0),
                ],
                what: FormFor::NewScript,
                at: 0,
                problem: String::new(),
            }),
            _ => {
                let script = self.script(id)?.clone();
                return Some(self.use_script(&script, now));
            }
        };
        self.used(id, now);
        Some(effect)
    }

    /// Whether the panel must be there before the command runs.
    pub fn tool_needs_panel(&self, id: &str) -> bool {
        match id {
            "focus:start" | "focus:edit" => true,
            "focus:toggle" => self.focus.is_none() && self.rooms.last.is_none(),
            "focus:pause" | "focus:resume" | "focus:finish" => self.focus.is_none(),
            _ => self.script(id).is_some_and(|script| script.mode != Mode::Silent || !script.fields.is_empty()),
        }
    }

    // ----- Notes -----

    pub fn note(&self) -> Option<&(String, String, bool)> {
        match self.row()? {
            Row::Note(at) => self.notes.get(*at),
            _ => None,
        }
    }

    pub fn list_notes(&mut self, text: &str) {
        if text.is_empty() {
            self.rows.extend((0..self.notes.len()).map(Row::Note));
        } else {
            let points = |at: &usize| rutova_core::search::fuzzy(text, &self.notes[*at].1);
            let mut found: Vec<(i32, usize)> =
                (0..self.notes.len()).filter_map(|at| Some((-points(&at)?, at))).collect();
            found.sort();
            self.rows.extend(found.into_iter().map(|one| Row::Note(one.1)));
        }
        self.rows.push(Row::New);
    }

    // ----- Focus -----

    pub fn group(&self) -> Option<&Group> {
        match self.row()? {
            Row::Group(at) => self.rooms.groups.get(*at),
            _ => None,
        }
    }

    pub fn list_groups(&mut self, text: &str) {
        let fits = |at: &usize| {
            text.is_empty() || rutova_core::search::fuzzy(text, &self.rooms.groups[*at].name).is_some()
        };
        let found: Vec<usize> = (0..self.rooms.groups.len()).filter(fits).collect();
        self.rows.extend(found.into_iter().map(Row::Group));
        self.rows.push(Row::New);
    }

    /// Asks what to focus on, or changes the session that runs.
    pub fn edit_focus(&mut self, group: Option<&str>) -> Effect {
        let old = self.focus.as_ref().map(|focus| focus.0.clone()).or_else(|| self.rooms.last.clone());
        let plan = old.unwrap_or(Plan { goal: String::new(), minutes: Some(25), allow: false, groups: Vec::new() });
        let mut names: Vec<String> = self.rooms.groups.iter().map(|group| group.name.clone()).collect();
        let wanted = group.or(match plan.groups.as_slice() {
            [one] => Some(one.as_str()),
            _ => None,
        });
        let at = wanted.and_then(|id| self.rooms.groups.iter().position(|group| group.id == id));
        names.push(ALL_GROUPS.into());
        let last = names.len() - 1;
        let length = LENGTHS.iter().position(|length| length.0 == plan.minutes.unwrap_or(0)).unwrap_or(1);
        let running = self.focus.is_some();
        self.show_form(Form {
            title: if running { "Change Focus Session" } else { "Start Focus Session" }.into(),
            fields: vec![
                Field::new("Goal (optional)", &plan.goal, "What you want to get done"),
                Field::pick("Time", LENGTHS.iter().map(|length| length.1.to_string()).collect(), length),
                Field::pick("What", vec![BLOCK.into(), ALLOW.into()], usize::from(plan.allow)),
                Field::pick("Group", names, at.unwrap_or(last)),
            ],
            what: FormFor::Focus { change: running },
            at: 0,
            problem: String::new(),
        })
    }

    pub fn edit_group(&mut self, old: Option<Group>) -> Effect {
        let sites = old.as_ref().map(|group| group.sites.join("\n")).unwrap_or_default();
        self.show_form(Form {
            title: if old.is_some() { "Edit Focus Group" } else { "New Focus Group" }.into(),
            fields: vec![
                Field::new("Name", old.as_ref().map_or("", |group| &group.name), "Social media"),
                Field::area("Web sites, one on each line", &sites, "youtube.com"),
            ],
            what: FormFor::Group(old.map(|group| group.id).unwrap_or_default()),
            at: 0,
            problem: String::new(),
        })
    }

    /// The name by which a focus group knows an app.
    fn focus_name(&self, at: usize) -> Option<String> {
        let item = self.items.get(at).filter(|item| item.kind == ItemKind::App)?;
        let extra = self.extra.get(at)?;
        if extra.store {
            return item.id.strip_prefix("app:").map(str::to_lowercase);
        }
        let name = extra.path.as_deref()?.rsplit('\\').next()?.to_lowercase();
        name.ends_with(".exe").then_some(name)
    }

    /// A menu of all apps, with a mark at those that belong to the group.
    fn choose_apps(&mut self, id: &str, picked: usize, again: bool) -> Effect {
        let Some(group) = self.rooms.groups.iter().find(|group| group.id == id) else {
            return Effect::None;
        };
        let mut apps: Vec<(bool, String, String)> = Vec::new();
        for at in 0..self.items.len() {
            if let Some(name) = self.focus_name(at) {
                let on = group.apps.iter().any(|app| app.eq_ignore_ascii_case(&name));
                if !apps.iter().any(|app| app.2 == name) {
                    apps.push((on, self.items[at].title.clone(), name));
                }
            }
        }
        apps.sort_by_key(|app| (!app.0, app.1.to_lowercase()));
        if again {
            apps.sort_by_key(|app| self.offered.iter().position(|name| *name == app.2));
        }
        self.offered = apps.iter().map(|app| app.2.clone()).collect();
        self.chosen_group = id.into();
        let mark = |on: bool| if on { "\u{2713}  " } else { "     " };
        let acts = apps.into_iter().enumerate();
        let acts = acts.map(|(at, app)| (Act::GroupApp(at), format!("{}{}", mark(app.0), app.1), "")).collect();
        self.show_menu(acts, picked, false)
    }

    /// Puts an app into the group or takes it out.
    pub fn toggle_group_app(&mut self, at: usize, menu: Option<crate::state::Menu>) -> Effect {
        let Some(name) = self.offered.get(at).cloned() else {
            return Effect::None;
        };
        let id = self.chosen_group.clone();
        let Some(group) = self.rooms.groups.iter_mut().find(|group| group.id == id) else {
            return Effect::None;
        };
        if group.apps.iter().any(|app| app.eq_ignore_ascii_case(&name)) {
            group.apps.retain(|app| !app.eq_ignore_ascii_case(&name));
        } else {
            group.apps.push(name);
        }
        self.rooms_changed = true;
        let picked = menu.as_ref().map_or(0, |menu| menu.picked);
        let effect = self.choose_apps(&id, picked, true);
        if let (Some(Layer::Actions(new)), Some(old)) = (&mut self.layer, menu) {
            new.line = old.line;
        }
        effect
    }

    // ----- Scripts -----

    pub fn script(&self, id: &str) -> Option<&Script> {
        let path = id.strip_prefix("script:")?;
        self.scripts.iter().find(|script| script.path == path)
    }

    pub fn script_items(&self) -> Vec<Item> {
        let item = |script: &Script| Item {
            id: format!("script:{}", script.path),
            title: script.title.clone(),
            kind: ItemKind::Tool,
            words: vec![format!("{} {} script", script.package, script.words)],
        };
        self.scripts.iter().map(item).collect()
    }

    fn use_script(&mut self, script: &Script, now: i64) -> Effect {
        if script.fields.is_empty() {
            return self.start_script(&script.path, Vec::new(), now);
        }
        let fields = script.fields.iter().map(|field| {
            let label = if field.hint.is_empty() { "Value" } else { &field.hint };
            let label = if field.optional { format!("{label} (optional)") } else { label.to_string() };
            if field.choices.is_empty() {
                Field { secret: field.secret, ..Field::new(&label, "", "") }
            } else {
                Field::pick(&label, field.choices.iter().map(|choice| choice.0.clone()).collect(), 0)
            }
        });
        self.show_form(Form {
            title: script.title.clone(),
            fields: fields.collect(),
            what: FormFor::Script(script.path.clone()),
            at: 0,
            problem: String::new(),
        })
    }

    /// Asks first when the script wants that.
    fn start_script(&mut self, path: &str, values: Vec<String>, now: i64) -> Effect {
        let Some(script) = self.scripts.iter().find(|script| script.path == path).cloned() else {
            return Effect::None;
        };
        self.used(&format!("script:{path}"), now);
        let go = Go::Script { path: path.into(), values };
        if script.asks {
            self.layer = Some(Layer::Ask { go, question: format!("Run {}?", script.title), yes: false, since: now });
            return Effect::Redraw;
        }
        self.layer = None;
        Effect::Run(go)
    }

    /// The page on which a script writes.
    pub fn show_output(&mut self, script: &Script, values: Vec<String>, now: i64, clock: &dyn Clock) {
        self.output = Output {
            title: script.title.clone(),
            path: script.path.clone(),
            values: if script.fields.iter().any(|field| field.secret) { Vec::new() } else { values },
            running: true,
            ..Default::default()
        };
        self.visit(Page::Output, now, clock);
    }

    // ----- Forms -----

    /// Sends one of the forms of this file.
    pub fn submit_tool(&mut self, form: &Form, now: i64) -> Result<Effect, (usize, String)> {
        let text = |at: usize| form.fields[at].line.text().trim().to_string();
        match &form.what {
            FormFor::Focus { change } => {
                let length = LENGTHS.iter().find(|length| length.1 == text(1)).map_or(25, |length| length.0);
                let groups = match self.rooms.groups.iter().find(|group| group.name == text(3)) {
                    Some(group) => vec![group.id.clone()],
                    None => self.rooms.groups.iter().map(|group| group.id.clone()).collect(),
                };
                let chosen = self.rooms.groups.iter().filter(|group| groups.contains(&group.id));
                if chosen.into_iter().all(|group| group.apps.is_empty() && group.sites.is_empty()) {
                    return Err((3, "This group is empty".into()));
                }
                let minutes = (length > 0).then_some(length);
                let plan = Plan { goal: text(0), minutes, allow: text(2) == ALLOW, groups };
                self.rooms.last = Some(plan.clone());
                self.rooms_changed = true;
                self.layer = None;
                let how = if *change { FocusDo::Change(plan) } else { FocusDo::Start(plan) };
                Ok(Effect::Run(Go::Focus(how)))
            }
            FormFor::Group(id) => {
                let sites = form.fields[1].line.text();
                let sites = sites.split(|c: char| c.is_whitespace() || c == ',').filter(|site| !site.is_empty());
                let mut names = Vec::new();
                for site in sites {
                    match rutova_core::search::focus::site(site) {
                        Some(site) if !names.contains(&site) => names.push(site),
                        Some(_) => {}
                        None => return Err((1, format!("{site} is not a web site"))),
                    }
                }
                let apps = self.rooms.groups.iter().find(|group| group.id == *id).map(|group| group.apps.clone());
                let new = Group { id: id.clone(), name: text(0), apps: apps.unwrap_or_default(), sites: names };
                let id = self.rooms.save_group(new).map_err(|error| (0, error.message().to_string()))?;
                self.rooms_changed = true;
                self.layer = None;
                Ok(self.choose_apps(&id, 0, false))
            }
            FormFor::NewScript => {
                if text(0).is_empty() {
                    return Err((0, "It needs a name".into()));
                }
                let kind = KINDS.iter().find(|kind| kind.1 == text(1)).unwrap_or(&KINDS[0]).0;
                self.layer = None;
                Ok(Effect::Run(Go::NewScript { title: text(0), kind }))
            }
            FormFor::Script(path) => {
                let Some(script) = self.scripts.iter().find(|script| script.path == *path).cloned() else {
                    return Err((0, "This script is no longer there".into()));
                };
                let mut values = Vec::new();
                for (at, (field, box_)) in script.fields.iter().zip(&form.fields).enumerate() {
                    let written = box_.line.text().to_string();
                    if written.is_empty() && !field.optional {
                        return Err((at, "This one is needed".into()));
                    }
                    let choice = field.choices.iter().find(|choice| choice.0 == written);
                    values.push(choice.map_or(written, |choice| choice.1.clone()));
                }
                Ok(self.start_script(path, values, now))
            }
            _ => Ok(Effect::None),
        }
    }

    // ----- Menus -----

    pub fn tool_acts(&self) -> Vec<(Act, String, &'static str)> {
        let act = |act: Act, name: &str, keys: &'static str| (act, name.to_string(), keys);
        match self.row() {
            Some(Row::Note(_)) => {
                vec![act(Act::New, "New Note", "Ctrl N"), act(Act::Delete, "Delete", "Ctrl X")]
            }
            Some(Row::Group(_)) => vec![
                act(Act::Edit, "Edit", "Ctrl E"),
                act(Act::Apps, "Choose Apps", "Ctrl O"),
                act(Act::New, "New Group", "Ctrl N"),
                act(Act::Delete, "Delete", "Ctrl X"),
            ],
            Some(Row::Output) if self.output.running => vec![act(Act::Copy, "Copy", "Ctrl Enter")],
            Some(Row::Output) => vec![act(Act::Again, "Run Again", "Ctrl Enter")],
            _ => Vec::new(),
        }
    }

    pub fn tool_act(&mut self, act: Act, now: i64) -> Effect {
        if let Some((id, title, _)) = self.note().cloned() {
            return match act {
                Act::Main => Effect::Run(Go::Note(NoteDo::Open(id))),
                Act::New => Effect::Run(Go::Note(NoteDo::New)),
                Act::Delete => self.ask(Go::Note(NoteDo::Delete(id)), format!("Delete {title}?"), now),
                _ => Effect::None,
            };
        }
        if let Some(group) = self.group().cloned() {
            return match act {
                Act::Main => self.edit_focus(Some(&group.id)),
                Act::Edit => self.edit_group(Some(group)),
                Act::Apps => self.choose_apps(&group.id, 0, false),
                Act::New => self.edit_group(None),
                Act::Delete => self.ask(Go::DeleteShelf(group.id), format!("Delete {}?", group.name), now),
                _ => Effect::None,
            };
        }
        match act {
            Act::Main if self.output.running => Effect::Run(Go::StopScript),
            Act::Main | Act::Copy => Effect::Run(Go::Copy(self.output.text.clone())),
            Act::Again => {
                let (path, values) = (self.output.path.clone(), self.output.values.clone());
                let script = self.scripts.iter().find(|script| script.path == path).cloned();
                if let Some(script) = script.filter(|script| script.fields.len() != values.len()) {
                    return self.use_script(&script, now);
                }
                Effect::Run(Go::Script { path, values })
            }
            _ => Effect::None,
        }
    }

    fn ask(&mut self, go: Go, question: String, now: i64) -> Effect {
        self.layer = Some(Layer::Ask { go, question, yes: false, since: now });
        Effect::Redraw
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::Fixed;
    use crate::state::{Extra, Key};
    use rutova_core::search::commands;
    use rutova_core::search::scripts::Field as Asked;

    const NOW: i64 = 1_798_000_000_000;

    fn ready() -> State {
        let mut state = State { items: commands::items(true), ..Default::default() };
        state.settings.scripts = "C:\\Scripts".into();
        for (id, title, path) in [("app:zoo", "Zoo", "C:\\Zoo\\zoo.exe"), ("app:Shop_1!App", "Shop", "")] {
            state.items.push(Item { id: id.into(), title: title.into(), kind: ItemKind::App, words: Vec::new() });
            state.extra.resize(state.items.len() - 1, Extra::default());
            state.extra.push(Extra { store: path.is_empty(), path: (!path.is_empty()).then(|| path.into()) });
        }
        state.open(NOW, &Fixed);
        state
    }

    fn script(mode: Mode, asks: bool, fields: Vec<Asked>) -> Script {
        let (path, title) = ("C:\\Scripts\\a.ps1".to_string(), "Say hello".to_string());
        Script { path, title, words: String::new(), package: "Mine".into(), mode, asks, fields, folder: None }
    }

    fn open(state: &mut State, id: &str) -> Effect {
        state.go(Go::Open(id.into()), NOW, &Fixed)
    }

    fn press(state: &mut State, key: Key) -> Effect {
        state.key(key, NOW, &Fixed)
    }

    fn write(state: &mut State, text: &str) {
        state.type_text(text, NOW, &Fixed);
    }

    fn problem(state: &State) -> String {
        match &state.layer {
            Some(Layer::Form(form)) => form.problem.clone(),
            _ => panic!("no form"),
        }
    }

    #[test]
    fn a_focus_session_starts_from_the_form_and_then_by_itself() {
        let mut state = ready();
        assert!(state.needs_panel("focus:toggle"));
        assert_eq!(open(&mut state, "focus:toggle"), Effect::Redraw);
        write(&mut state, "Essay");
        press(&mut state, Key::Tab);
        press(&mut state, Key::Right { word: false, select: false });
        let Effect::Run(Go::Focus(FocusDo::Start(plan))) = press(&mut state, Key::Second) else {
            panic!("not started");
        };
        assert_eq!((plan.goal.as_str(), plan.minutes, plan.allow), ("Essay", Some(45), false));
        assert_eq!(plan.groups.len(), state.rooms.groups.len());
        assert!(state.rooms_changed && !state.needs_panel("focus:toggle"));
        assert_eq!(open(&mut state, "focus:toggle"), Effect::Run(Go::Focus(FocusDo::Start(plan.clone()))));
        state.focus = Some((plan, false));
        assert_eq!(open(&mut state, "focus:toggle"), Effect::Run(Go::Focus(FocusDo::Finish)));
        open(&mut state, "focus:edit");
        assert!(matches!(press(&mut state, Key::Second), Effect::Run(Go::Focus(FocusDo::Change(_)))));
        state.focus = None;
        assert_eq!(open(&mut state, "focus:pause"), Effect::Redraw);
        assert!(state.note.is_some());
    }

    #[test]
    fn a_group_takes_sites_and_apps() {
        let mut state = ready();
        open(&mut state, "new:group");
        write(&mut state, "Breaks");
        press(&mut state, Key::Tab);
        write(&mut state, "https://www.example.com/watch\nnot a site");
        press(&mut state, Key::Second);
        assert!(problem(&state).contains("not a web site"), "{}", problem(&state));
        press(&mut state, Key::SelectAll);
        write(&mut state, "https://www.example.com/watch\nexample.com, news.test");
        press(&mut state, Key::Second);
        write(&mut state, "zoo");
        for wanted in [vec!["zoo.exe".to_string()], Vec::new()] {
            press(&mut state, Key::Enter);
            let group = state.rooms.groups.iter().find(|group| group.name == "Breaks").unwrap();
            assert_eq!(group.apps, wanted);
            assert_eq!(group.sites, ["example.com", "news.test"]);
            assert!(matches!(&state.layer, Some(Layer::Actions(menu)) if menu.line.text() == "zoo"));
        }
        press(&mut state, Key::Esc);
        open(&mut state, "page:groups");
        write(&mut state, "breaks");
        press(&mut state, Key::Shortcut("Ctrl X"));
        press(&mut state, Key::Tab);
        press(&mut state, Key::Enter);
        assert!(!state.rooms.groups.iter().any(|group| group.name == "Breaks"));
    }

    #[test]
    fn an_empty_group_cannot_start() {
        let mut state = ready();
        let id = state.rooms.save_group(Group { name: "Empty".into(), ..Default::default() }).unwrap();
        state.edit_focus(Some(&id));
        press(&mut state, Key::Second);
        assert_eq!(problem(&state), "This group is empty");
    }

    #[test]
    fn notes_open_and_are_deleted_after_a_question() {
        let mut state = ready();
        state.notes = vec![("note:1".into(), "Shopping".into(), true), ("note:2".into(), "Ideas".into(), false)];
        open(&mut state, "page:notes");
        assert_eq!(state.rows, [Row::Note(0), Row::Note(1), Row::New]);
        write(&mut state, "idea");
        assert_eq!(press(&mut state, Key::Enter), Effect::Run(Go::Note(NoteDo::Open("note:2".into()))));
        press(&mut state, Key::Shortcut("Ctrl X"));
        assert_eq!(press(&mut state, Key::Enter), Effect::Redraw);
        press(&mut state, Key::Shortcut("Ctrl X"));
        press(&mut state, Key::Tab);
        assert_eq!(press(&mut state, Key::Enter), Effect::Run(Go::Note(NoteDo::Delete("note:2".into()))));
    }

    #[test]
    fn a_script_asks_for_its_values_and_then_for_a_yes() {
        let mut state = ready();
        let field = |hint: &str, optional, secret| Asked { hint: hint.into(), optional, secret, choices: Vec::new() };
        let kinds = vec![("Small".to_string(), "s".to_string()), ("Big".to_string(), "b".to_string())];
        let fields = vec![field("Who", false, true), Asked { choices: kinds, ..field("Kind", false, false) }];
        state.scripts = vec![script(Mode::Full, true, fields)];
        state.place_shelf();
        state.refresh(NOW, &Fixed);
        write(&mut state, "say hello");
        assert_eq!(press(&mut state, Key::Enter), Effect::Redraw);
        press(&mut state, Key::Second);
        assert_eq!(problem(&state), "This one is needed");
        write(&mut state, "me");
        assert!(!state.spoken().contains("me"));
        press(&mut state, Key::Tab);
        press(&mut state, Key::Right { word: false, select: false });
        assert_eq!(press(&mut state, Key::Second), Effect::Redraw);
        press(&mut state, Key::Tab);
        let path = "C:\\Scripts\\a.ps1".to_string();
        let run = Go::Script { path, values: vec!["me".into(), "b".into()] };
        assert_eq!(press(&mut state, Key::Enter), Effect::Run(run.clone()));
        let made = state.scripts[0].clone();
        state.show_output(&made, vec!["me".into(), "b".into()], NOW, &Fixed);
        assert_eq!(press(&mut state, Key::Enter), Effect::Run(Go::StopScript));
        state.output.running = false;
        state.output.text = "hi".into();
        write(&mut state, "x");
        assert_eq!(press(&mut state, Key::Enter), Effect::Run(Go::Copy("hi".into())));
        assert_eq!(press(&mut state, Key::Second), Effect::Redraw);
        assert!(state.output.values.is_empty() && state.on_secret());
        press(&mut state, Key::Esc);
        press(&mut state, Key::Esc);
        assert_eq!(state.page, Page::Root);
    }

    #[test]
    fn a_password_is_not_kept_when_the_panel_closes() {
        let mut state = ready();
        let field = Asked { hint: "Word".into(), optional: false, secret: true, choices: Vec::new() };
        state.scripts = vec![script(Mode::Compact, false, vec![field])];
        state.place_shelf();
        open(&mut state, "script:C:\\Scripts\\a.ps1");
        write(&mut state, "hidden");
        state.closed(NOW, false);
        assert!(state.draft.as_ref().unwrap().fields[0].line.text().is_empty());
    }

    #[test]
    fn without_a_folder_scripts_lead_to_the_settings() {
        let mut state = ready();
        state.settings.scripts.clear();
        assert_eq!(open(&mut state, "new:script"), Effect::Run(Go::Preferences));
        state.settings.scripts = "C:\\Scripts".into();
        open(&mut state, "new:script");
        write(&mut state, "Tidy");
        let made = Go::NewScript { title: "Tidy".into(), kind: "ps1" };
        assert_eq!(press(&mut state, Key::Second), Effect::Run(made));
    }
}
