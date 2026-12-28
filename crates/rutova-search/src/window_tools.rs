//! What the panel does for notes, focus sessions, scripts, the hyper key and apps that are not used.

use super::{now_ms, Done, Panel, WORK_DONE};
use crate::focus::{self, Guard};
use crate::hyper::Hyper;
use crate::idle::Idle;
use crate::notes::{self, Notes};
use crate::pages::Page;
use crate::scripts::{self, Heard, Running};
use crate::state::Go;
use crate::tools::{FocusDo, NoteDo};
use rutova_core::search::keys::{HyperSettings, Tap};
use rutova_core::search::scripts::Mode;
use std::collections::BTreeMap;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Default)]
pub(super) struct Tools {
    notes: Option<Notes>,
    guard: Option<Guard>,
    hyper: Option<Hyper>,
    hyper_for: Option<(String, bool, String)>,
    idle: Option<Idle>,
    page: Option<(u64, Running)>,
    others: BTreeMap<u64, Running>,
    run: u64,
}

impl Panel {
    /// Hands a result to the panel's own loop.
    fn teller(&self) -> impl Fn(Done) + Send + Clone + 'static {
        let (finished, window) = (self.finished.clone(), self.window.0 as isize);
        move |done| {
            if finished.send(done).is_ok() {
                let _ = unsafe { PostMessageW(Some(HWND(window as _)), WORK_DONE, WPARAM(0), LPARAM(0)) };
            }
        }
    }

    pub(super) fn start_tools(&mut self) {
        let tell = self.teller();
        self.tools.guard = Some(Guard::new(self.store.folder(), move |told| tell(Done::Focus(told))));
        self.set_tools();
        self.set_idle();
        self.focus_changed();
    }

    /// Follows the settings.
    pub(super) fn set_tools(&mut self) {
        let settings = &self.state.settings;
        let wanted = (settings.hyper.clone(), settings.hyper_shift, settings.hyper_tap.clone());
        if self.tools.hyper_for.as_ref() != Some(&wanted) {
            self.tools.hyper = None;
            let tap = match wanted.2.as_str() {
                "itself" => Tap::Itself,
                "escape" => Tap::Escape,
                _ => Tap::Nothing,
            };
            if wanted.0 != "off" {
                self.tools.hyper = Hyper::start(HyperSettings { key: wanted.0.clone(), shift: wanted.1, tap });
            }
            self.tools.hyper_for = Some(wanted);
        }
        let (snooze, sound) = (self.state.settings.snooze, self.state.settings.focus_sound);
        if let Some(guard) = &mut self.tools.guard {
            guard.options(snooze, sound);
        }
        self.read_scripts();
    }

    /// Apps that are closed when they are not used.
    pub(super) fn set_idle(&mut self) {
        let rules = &self.state.book.quits;
        match &self.tools.idle {
            _ if rules.is_empty() => self.tools.idle = None,
            Some(idle) => idle.change(rules.clone()),
            None => {
                let tell = self.teller();
                self.tools.idle = Some(Idle::start(rules.clone(), move |id| tell(Done::Closed(id))));
            }
        }
    }

    pub(super) fn recolor_tools(&mut self) {
        if let Some(notes) = &mut self.tools.notes {
            notes.recolor();
        }
        if let Some(guard) = &mut self.tools.guard {
            guard.recolor();
        }
    }

    /// Looks into the scripts folder again.
    pub(super) fn read_scripts(&mut self) {
        let folder = self.state.settings.scripts.clone();
        if folder.is_empty() {
            if !self.state.scripts.is_empty() {
                self.scripts_came(Vec::new());
            }
            return;
        }
        self.in_background(move || Ok(Some(Done::Scripts(folder.clone(), scripts::list(&folder)))));
    }

    fn scripts_came(&mut self, list: Vec<rutova_core::search::scripts::Script>) {
        if self.state.scripts == list {
            return;
        }
        let place = self.state.place();
        self.state.scripts = list;
        self.state.place_shelf();
        self.write_state();
        if self.shown {
            self.state.renew(place, now_ms(), &self.clock);
        } else {
            self.state.rows.clear();
        }
    }

    fn notes(&mut self) -> &mut Notes {
        let (folder, tell) = (self.store.folder(), self.teller());
        self.tools.notes.get_or_insert_with(|| Notes::new(folder, move |told| tell(Done::Notes(told))))
    }

    /// Reads the notes when their page is open.
    pub(super) fn list_notes(&mut self) {
        if self.state.page == Page::Notes {
            let list = self.notes().list();
            if self.state.notes != list {
                let place = self.state.place();
                self.state.notes = list;
                self.state.renew(place, now_ms(), &self.clock);
            }
        }
    }

    fn focus_changed(&mut self) {
        let guard = self.tools.guard.as_ref();
        self.state.focus = guard.and_then(|guard| Some((guard.plan()?.clone(), guard.paused())));
    }

    /// Things of this file.
    pub(super) fn run_tool(&mut self, go: Go) -> Option<Go> {
        match go {
            Go::Note(NoteDo::Delete(id)) => {
                if let Err(error) = self.notes().delete(&id) {
                    self.state.say(error.message(), now_ms());
                }
                self.list_notes();
                self.changed();
            }
            Go::Note(what) => {
                self.hide(true, false);
                match what {
                    NoteDo::Toggle => self.notes().toggle(),
                    NoteDo::New => self.notes().create(),
                    NoteDo::Open(id) => self.notes().open(Some(&id)),
                    NoteDo::Delete(_) => {}
                }
            }
            Go::Focus(what) => {
                self.hide(true, true);
                let rooms = self.state.rooms.clone();
                let Some(guard) = &mut self.tools.guard else {
                    return None;
                };
                let done = match what {
                    FocusDo::Start(plan) => guard.start(plan, &rooms),
                    FocusDo::Change(plan) => guard.change(plan, &rooms),
                    FocusDo::Pause => {
                        guard.pause(None);
                        Ok(())
                    }
                    FocusDo::Resume => {
                        guard.resume();
                        Ok(())
                    }
                    FocusDo::Finish => {
                        guard.finish();
                        Ok(())
                    }
                };
                self.focus_changed();
                if let Err(error) = done {
                    self.failed(error.message());
                }
            }
            Go::Script { path, values } => self.run_script(&path, values),
            Go::StopScript => {
                if let Some((_, script)) = &self.tools.page {
                    script.stop();
                }
            }
            Go::NewScript { title, kind } => {
                self.hide(true, false);
                let folder = self.state.settings.scripts.clone();
                self.in_background(move || Ok(Some(Done::NewScript(scripts::create(&folder, &title, kind)?))));
            }
            go => return Some(go),
        }
        None
    }

    fn run_script(&mut self, path: &str, values: Vec<String>) {
        let Some(script) = self.state.scripts.iter().find(|script| script.path == path).cloned() else {
            return self.failed("This script is no longer there.");
        };
        self.tools.run += 1;
        let (run, tell) = (self.tools.run, self.teller());
        match script.mode {
            Mode::Silent => self.hide(true, true),
            Mode::Full => {
                self.tools.others.extend(self.tools.page.take());
                self.view.output_top = None;
                self.state.show_output(&script, values.clone(), now_ms(), &self.clock);
            }
            Mode::Compact | Mode::Inline => self.state.say("Running...", now_ms() + 3_600_000),
        }
        match Running::start(&script, &values, move |heard| tell(Done::Heard(run, heard))) {
            Ok(running) if script.mode == Mode::Full => self.tools.page = Some((run, running)),
            Ok(running) => {
                self.tools.others.insert(run, running);
            }
            Err(error) => {
                self.state.note = None;
                if script.mode == Mode::Full {
                    self.state.output.running = false;
                    self.state.output.failed = true;
                    self.state.output.text = error.message().to_string();
                }
                self.failed(error.message());
            }
        }
        self.changed();
    }

    pub(super) fn tool_done(&mut self, done: Done) {
        match done {
            Done::Notes(notes::Told::Changed) => self.list_notes(),
            Done::Notes(notes::Told::Failed(why)) | Done::Focus(focus::Told::Failed(why)) => self.failed(&why),
            Done::Focus(focus::Told::Changed) => self.focus_changed(),
            Done::Focus(focus::Told::Edit) => {
                self.focus_changed();
                self.show();
                let _ = self.state.edit_focus(None);
            }
            Done::Scripts(folder, list) if folder == self.state.settings.scripts => self.scripts_came(list),
            Done::NewScript(path) => {
                self.read_scripts();
                self.in_background(move || crate::finder::open_with(&path).map(|()| None));
            }
            Done::Closed(id) => {
                let name = self.state.title(&id);
                if self.shown {
                    self.state.say(&format!("{name} was closed because it was not used"), now_ms());
                }
            }
            Done::Heard(run, heard) => self.heard(run, heard),
            _ => {}
        }
    }

    fn heard(&mut self, run: u64, heard: Heard) {
        let writes = self.tools.page.as_ref().is_some_and(|page| page.0 == run);
        match heard {
            Heard::Text(text) if writes => self.state.output.text = text,
            Heard::Text(_) => {}
            Heard::Done { ok, last } => {
                self.tools.others.remove(&run);
                if writes {
                    self.tools.page = None;
                    self.state.output.running = false;
                    self.state.output.failed = !ok;
                    if self.state.page == Page::Output {
                        return;
                    }
                }
                self.state.note = None;
                let last: String = last.chars().take(200).collect();
                match (ok, last.is_empty()) {
                    (false, true) => self.failed("The script ended with an error."),
                    (false, false) => self.failed(&last),
                    (true, false) if self.shown => self.state.say(&last, now_ms()),
                    (true, true) if self.shown => self.state.say("Done", now_ms()),
                    _ => {}
                }
            }
        }
    }
}

#[test]
fn every_command_of_the_tools_has_a_name() {
    for id in ["notes:toggle", "notes:new", "page:notes", "focus:start", "focus:toggle", "focus:finish", "scripts:open"] {
        assert!(rutova_core::search::commands::title(id).is_some(), "{id}");
    }
}
