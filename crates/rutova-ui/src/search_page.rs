//! The Search page:

use super::{runtime_executable, App};
use crate::layout::{
    PAGE_SEARCH, SEARCH_CHANGE, SEARCH_CLEAR, SEARCH_COMPACT, SEARCH_ENGINE, SEARCH_FREE_BASE, SEARCH_FULL, SEARCH_GAP, SEARCH_KEEP,
    SEARCH_LARGE, SEARCH_LIST, SEARCH_NORMAL, SEARCH_ON, SEARCH_PROBLEM, SEARCH_REMOVE, SEARCH_SHORTCUT,
    SEARCH_HYPER, SEARCH_HYPER_KEYS, SEARCH_HYPER_TAP, SEARCH_NO_SCRIPTS, SEARCH_SCRIPTS, SEARCH_ONLINE, SEARCH_SNOOZE, SEARCH_SOUND, SEARCH_WIN, SEARCH_WIN_START,
    SEARCH_THEME,
};
use rutova_core::config::Command;
use rutova_core::radial::{parse_trigger_binding, TriggerBinding, TriggerKind};
use rutova_core::search::commands::title;
use rutova_core::search::book::{ENGINES, GAPS, HYPERS, KEEP, QUITS, SNOOZES, TAPS, THEMES};
use rutova_core::search::clips::{file_name, program_name};
use rutova_core::search::{good_keys, SearchBook, SearchSettings};
use rutova_core::Json;
use rutova_win::fileio;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, KillTimer, SendMessageTimeoutW, SetTimer, SMTO_ABORTIFHUNG, WM_COPYDATA,
};

pub(super) const TIMER_SEARCH: usize = 6;
const HYPER_KEYS: [&str; 2] = ["Ctrl + Alt + Win", "Ctrl + Alt + Shift + Win"];
const OTHER_SHORTCUTS: [&str; 5] = ["Ctrl+Space", "Ctrl+Alt+Space", "Alt+S", "Ctrl+Alt+S", "Shift+Alt+Space"];

#[derive(Default)]
pub(super) struct SearchPage {
    pub settings: SearchSettings,
    book: SearchBook,
    state: Json,
    rows: Vec<String>,
    free: Vec<TriggerBinding>,
    pub recording: bool,
    prompt: String,
    looks_left: u8,
}

const MOST: usize = 512 * 1024;

fn read(path: PathBuf) -> Option<Json> {
    path.is_file().then(|| fileio::read_json(&path, MOST).ok()).flatten()
}

impl SearchPage {
    pub fn load(&mut self, folder: &Path) {
        self.load_settings(folder);
        self.book = read(folder.join("search-book.json"))
            .and_then(|value| SearchBook::parse(&value).ok())
            .unwrap_or_default();
        self.state = read(folder.join("search-state.json")).unwrap_or_default();
    }

    /// False when the file is there but cannot be read.
    fn load_settings(&mut self, folder: &Path) -> bool {
        let path = folder.join("search.json");
        if !path.exists() {
            self.settings = SearchSettings::default();
            return true;
        }
        let found = read(path).and_then(|value| SearchSettings::parse(&value).ok());
        found.map(|settings| self.settings = settings).is_some()
    }

    /// The shortcut belongs to another program.
    fn taken(&self) -> bool {
        self.settings.enabled
            && self.state.str_field("shortcut") == Some(self.settings.shortcut.as_str())
            && self.state.bool_field("works") == Some(false)
    }

    fn name(&self, id: &str) -> String {
        if let Some(title) = title(id) {
            return title.to_string();
        }
        let known = self.state.get("names").and_then(|names| names.str_field(id));
        known.unwrap_or("App that is no longer there").to_string()
    }

    /// Everything the user has set for single items, as (id, name, what is set).
    pub fn special(&self) -> Vec<(String, String, String)> {
        let mut ids: Vec<&String> =
            self.book.aliases.keys().chain(self.book.hotkeys.keys()).chain(self.book.hidden.iter()).chain(self.book.quits.keys()).collect();
        ids.sort();
        ids.dedup();
        let mut rows: Vec<_> = ids
            .into_iter()
            .map(|id| {
                let mut set = Vec::new();
                if let Some(alias) = self.book.aliases.get(id) {
                    set.push(alias.clone());
                }
                if let Some(keys) = self.book.hotkeys.get(id) {
                    set.push(keys.replace('+', " + "));
                }
                if self.book.hidden.contains(id) {
                    set.push("Hidden".into());
                }
                if let Some(quit) = self.book.quits.get(id).and_then(|m| QUITS.iter().find(|quit| quit.0 == *m)) {
                    set.push(format!("Quits after {}", quit.1));
                }
                (id.clone(), self.name(id), set.join("   "))
            })
            .collect();
        rows.extend(self.book.left_out.iter().map(|path| {
            (format!("leave:{path}"), file_name(path).to_string(), "Not searched".into())
        }));
        rows.extend(
            self.book.ignored.iter().map(|p| (format!("ignore:{p}"), program_name(p), "Copies not kept".into())),
        );
        rows.sort_by_key(|row| row.1.to_lowercase());
        rows
    }
}

fn panel() -> Option<HWND> {
    unsafe { FindWindowW(w!("RutovaSearchPanel"), None) }.ok().filter(|window| !window.0.is_null())
}

/// False when the search program does not run or did not answer.
fn tell(text: &str) -> bool {
    let Some(window) = panel() else {
        return false;
    };
    let data = COPYDATASTRUCT { dwData: 0, cbData: text.len() as u32, lpData: text.as_ptr() as _ };
    let mut answer = 0usize;
    let sent = unsafe {
        SendMessageTimeoutW(
            window,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&data as *const COPYDATASTRUCT as isize),
            SMTO_ABORTIFHUNG,
            500,
            Some(&mut answer),
        )
    };
    sent.0 != 0 && answer != 0
}

/// Gives the saved settings to the runtime, and starts it when Search needs it.
pub(super) fn send_to_runtime(folder: PathBuf, identity: rutova_win::ipc::Identity) {
    static ONE: Mutex<()> = Mutex::new(());
    std::thread::spawn(move || {
        let _turn = ONE.lock();
        let mut page = SearchPage::default();
        if !page.load_settings(&folder) {
            return;
        }
        let command = Command { verb: "search-config".into(), payload: page.settings.json(), ..Default::default() };
        if rutova_win::ipc::send_command(&identity, &command).is_ok() || !page.settings.enabled {
            return;
        }
        start_runtime(&identity);
    });
}

pub(super) fn start_runtime(identity: &rutova_win::ipc::Identity) {
    use std::os::windows::process::CommandExt;
    let Ok(engine) = runtime_executable() else {
        return;
    };
    if std::process::Command::new(engine).arg("--start").creation_flags(0x0800_0000).spawn().is_ok() {
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(20));
            if rutova_win::ipc::pipe_present(identity) {
                break;
            }
        }
    }
}

/// Lock, close, switch and the like.
fn belongs_to_windows(keys: &TriggerBinding) -> bool {
    let TriggerKind::Key(vk) = keys.kind else {
        return true;
    };
    match (keys.ctrl, keys.alt, keys.shift, keys.win) {
        (false, false, false, true) => vk == 0x4C,
        (false, true, _, false) => matches!(vk, 0x09 | 0x73),
        (true, false, false, false) => matches!(vk, 0x41 | 0x43 | 0x56 | 0x58 | 0x59 | 0x5A),
        (true, false, true, false) => vk == 0x1B,
        (true, true, _, _) => vk == 0x2E,
        _ => false,
    }
}

impl App {
    pub(super) fn set_search_controls(&mut self) {
        let settings = self.search.settings.clone();
        let taken = self.search.taken();
        let recording = self.search.recording;
        let keys = |text: &str| parse_trigger_binding(text).map_or(text.to_string(), |b| b.display_label());
        self.set(SEARCH_ON, if settings.enabled { "[x] Search bar" } else { "[ ] Search bar" });
        let shortcut = if recording { "Press the keys".into() } else { keys(&settings.shortcut) };
        self.set(SEARCH_SHORTCUT, &shortcut);
        self.set(SEARCH_CHANGE, if recording { "Cancel" } else { "Change" });
        let problem = if recording && !self.search.prompt.is_empty() {
            self.search.prompt.clone()
        } else if taken && !recording {
            "Another program uses these keys. Free ones:".into()
        } else {
            String::new()
        };
        self.set(SEARCH_PROBLEM, &problem);
        if taken && self.search.free.is_empty() {
            self.search.free = OTHER_SHORTCUTS
                .iter()
                .filter_map(|text| parse_trigger_binding(text))
                .filter(|binding| binding.canonical() != settings.shortcut && self.is_free(binding))
                .take(3)
                .collect();
        }
        for index in 0..3 {
            let label = self.search.free.get(index).map(TriggerBinding::display_label);
            if let Some(widget) = self.control_mut(SEARCH_FREE_BASE + index as i32) {
                widget.enabled = label.is_some();
                widget.text = label.unwrap_or_default();
            }
        }
        if let Some(widget) = self.control_mut(SEARCH_ENGINE) {
            widget.items = ENGINES.iter().map(|engine| engine.1.to_string()).collect();
            widget.selected = ENGINES.iter().position(|engine| engine.0 == settings.engine).unwrap_or(0) as i32;
        }
        if let Some(widget) = self.control_mut(SEARCH_KEEP) {
            widget.items = std::iter::once("Off").chain(KEEP.iter().map(|days| days.1)).map(String::from).collect();
            let kept = KEEP.iter().position(|days| days.0 == settings.keep_days).unwrap_or(2) as i32 + 1;
            widget.selected = if settings.clipboard { kept } else { 0 };
        }
        if let Some(widget) = self.control_mut(SEARCH_GAP) {
            widget.items = GAPS.iter().map(|gap| gap.1.to_string()).collect();
            widget.selected = GAPS.iter().position(|gap| gap.0 == settings.gap).unwrap_or(0) as i32;
        }
        fn place<K: Copy>(list: &[(K, &str)], is: impl Fn(K) -> bool) -> (Vec<String>, i32) {
            let at = list.iter().position(|one| is(one.0)).unwrap_or(0) as i32;
            (list.iter().map(|one| one.1.to_string()).collect(), at)
        }
        for (id, (items, at)) in [
            (SEARCH_THEME, place(&THEMES, |theme| theme == settings.theme)),
            (SEARCH_HYPER, place(&HYPERS, |hyper| hyper == settings.hyper)),
            (SEARCH_HYPER_KEYS, (HYPER_KEYS.map(String::from).to_vec(), i32::from(settings.hyper_shift))),
            (SEARCH_HYPER_TAP, place(&TAPS, |tap| tap == settings.hyper_tap)),
            (SEARCH_SNOOZE, place(&SNOOZES, |snooze| snooze == settings.snooze)),
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.items = items;
                widget.selected = at;
                widget.enabled = settings.hyper != "off" || !matches!(id, SEARCH_HYPER_KEYS | SEARCH_HYPER_TAP);
            }
        }
        let scripts = if settings.scripts.is_empty() { "Choose folder" } else { file_name(&settings.scripts) };
        self.set(SEARCH_SCRIPTS, scripts);
        if let Some(widget) = self.control_mut(SEARCH_NO_SCRIPTS) {
            widget.enabled = !settings.scripts.is_empty();
        }
        let rows = self.search.special();
        self.search.rows = rows.iter().map(|row| row.0.clone()).collect();
        let mut picked = false;
        if let Some(list) = self.control_mut(SEARCH_LIST) {
            list.items = rows.into_iter().map(|row| format!("{}\t{}", row.1, row.2)).collect();
            list.selected = list.selected.min(list.items.len() as i32 - 1);
            list.top = list.top.clamp(0, (list.items.len() as i32 - 1).max(0));
            picked = list.selected >= 0;
        }
        if let Some(widget) = self.control_mut(SEARCH_REMOVE) {
            widget.enabled = picked;
        }
        let used = !self.search.book.uses.is_empty();
        if let Some(widget) = self.control_mut(SEARCH_CLEAR) {
            widget.enabled = used;
        }
        self.show_search_controls();
    }

    /// The free shortcuts only show when they are needed.
    pub(super) fn show_search_controls(&mut self) {
        if self.page != PAGE_SEARCH {
            return;
        }
        let offered = if self.search_tab == 0 && self.search.taken() && !self.search.recording { self.search.free.len() as i32 } else { 0 };
        for id in SEARCH_FREE_BASE..SEARCH_FREE_BASE + 3 {
            let visible = id - SEARCH_FREE_BASE < offered;
            if let Some(placement) = self.scene.controls.iter_mut().find(|p| p.id == id) {
                placement.visible = visible;
            }
            if let Some(widget) = self.control_mut(id) {
                widget.visible = visible;
            }
        }
    }

    pub(super) fn search_selected(&self, id: i32) -> bool {
        let settings = &self.search.settings;
        match id {
            SEARCH_NORMAL => !settings.large,
            SEARCH_LARGE => settings.large,
            SEARCH_WIN => settings.win_key,
            SEARCH_WIN_START => !settings.win_key,
            SEARCH_FULL => !settings.compact,
            SEARCH_COMPACT => settings.compact,
            SEARCH_SOUND => settings.focus_sound,
            SEARCH_ONLINE => settings.online,
            SEARCH_SHORTCUT => self.search.recording,
            _ => false,
        }
    }

    fn is_free(&self, binding: &TriggerBinding) -> bool {
        const PROBE: i32 = 0x3A7;
        let TriggerKind::Key(vk) = binding.kind else {
            return false;
        };
        unsafe {
            let free =
                RegisterHotKey(Some(self.window), PROBE, rutova_win::hotkeys::mods_from_trigger(binding), vk).is_ok();
            if free {
                let _ = UnregisterHotKey(Some(self.window), PROBE);
            }
            free
        }
    }

    fn save_search(&mut self) {
        let _ = fileio::write_json(&self.directory.join("search.json"), &self.search.settings.json());
        send_to_runtime(self.directory.clone(), self.identity.clone());
        self.look_again();
        self.set_controls();
        self.repaint();
    }

    /// The search program needs a moment until it has written its side.
    fn look_again(&mut self) {
        self.search.looks_left = 4;
        unsafe { SetTimer(Some(self.window), TIMER_SEARCH, 500, None) };
    }

    pub(super) fn search_timer(&mut self) {
        self.search.looks_left = self.search.looks_left.saturating_sub(1);
        if self.search.looks_left == 0 {
            unsafe {
                let _ = KillTimer(Some(self.window), TIMER_SEARCH);
            }
        }
        self.reload_search();
    }

    pub(super) fn reload_search(&mut self) {
        if self.search.recording {
            return;
        }
        let folder = self.directory.clone();
        self.search.load(&folder);
        self.search.free.clear();
        self.set_controls();
        self.repaint();
    }

    pub(super) fn stop_search_recording(&mut self) {
        if std::mem::take(&mut self.search.recording) {
            rutova_win::key_recorder::stop();
            self.search.prompt.clear();
            let _ = tell("reload");
            self.set_controls();
            self.repaint();
        }
    }

    pub(super) fn search_record_key(&mut self, vk: u32, held: (bool, bool, bool, bool)) {
        let (ctrl, alt, shift, win) = held;
        if vk == 0x1B {
            self.stop_search_recording();
            return;
        }
        self.search.prompt = match TriggerBinding::from_vk(ctrl, alt, shift, win, vk).filter(good_keys) {
            _ if matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5) => "Now press the other key".into(),
            None => "Hold Ctrl, Alt or Win with it".into(),
            Some(binding) if self.search.book.hotkeys.values().any(|keys| *keys == binding.canonical()) => {
                "One of your hotkeys uses these keys".into()
            }
            Some(binding) if belongs_to_windows(&binding) => "Windows needs these keys. Try others".into(),
            Some(binding) if self.radial.enabled && self.radial.hotkey == binding.canonical() => {
                "Your app wheel uses these keys".into()
            }
            Some(binding) => {
                self.use_shortcut(binding);
                return;
            }
        };
        self.set_controls();
        self.repaint();
    }

    fn use_shortcut(&mut self, binding: TriggerBinding) {
        self.search.recording = false;
        rutova_win::key_recorder::stop();
        self.search.prompt.clear();
        self.search.free.clear();
        self.search.settings.shortcut = binding.canonical();
        self.save_search();
    }

    pub(super) fn reset_search(&mut self, tab: i32) {
        let new = SearchSettings::default();
        let old = std::mem::take(&mut self.search.settings);
        self.search.settings = if tab == 0 {
            SearchSettings {
                enabled: old.enabled,
                shortcut: new.shortcut,
                win_key: new.win_key,
                large: new.large,
                compact: new.compact,
                engine: new.engine,
                theme: new.theme,
                ..old
            }
        } else {
            SearchSettings {
                enabled: old.enabled,
                shortcut: old.shortcut,
                win_key: old.win_key,
                large: old.large,
                compact: old.compact,
                engine: old.engine,
                theme: old.theme,
                ..new
            }
        };
        self.search.free.clear();
        self.save_search();
    }

    pub(super) fn search_engine_picked(&mut self, index: i32) {
        if let Some(engine) = ENGINES.get(index.max(0) as usize) {
            self.search.settings.engine = engine.0.into();
            self.save_search();
        }
    }

    pub(super) fn search_keep_picked(&mut self, index: i32) {
        let days = usize::try_from(index - 1).ok().and_then(|at| KEEP.get(at));
        self.search.settings.clipboard = days.is_some();
        if let Some(days) = days {
            self.search.settings.keep_days = days.0;
        }
        self.save_search();
    }

    pub(super) fn search_gap_picked(&mut self, index: i32) {
        if let Some(gap) = GAPS.get(index.max(0) as usize) {
            self.search.settings.gap = gap.0;
            self.save_search();
        }
    }

    pub(super) fn search_tool_picked(&mut self, id: i32, index: i32) {
        let (at, settings) = (index.max(0) as usize, &mut self.search.settings);
        match id {
            SEARCH_THEME => settings.theme = THEMES[at.min(THEMES.len() - 1)].0.into(),
            SEARCH_HYPER => settings.hyper = HYPERS[at.min(HYPERS.len() - 1)].0.into(),
            SEARCH_HYPER_KEYS => settings.hyper_shift = at == 1,
            SEARCH_HYPER_TAP => settings.hyper_tap = TAPS[at.min(TAPS.len() - 1)].0.into(),
            _ => settings.snooze = SNOOZES[at.min(SNOOZES.len() - 1)].0,
        }
        self.save_search();
    }

    pub(super) fn search_action(&mut self, id: i32) -> bool {
        match id {
            SEARCH_ON => self.search.settings.enabled = !self.search.settings.enabled,
            SEARCH_NORMAL | SEARCH_LARGE => self.search.settings.large = id == SEARCH_LARGE,
            SEARCH_WIN | SEARCH_WIN_START => self.search.settings.win_key = id == SEARCH_WIN,
            SEARCH_FULL | SEARCH_COMPACT => self.search.settings.compact = id == SEARCH_COMPACT,
            SEARCH_SOUND => self.search.settings.focus_sound = !self.search.settings.focus_sound,
            SEARCH_ONLINE => self.search.settings.online = !self.search.settings.online,
            SEARCH_NO_SCRIPTS => self.search.settings.scripts.clear(),
            SEARCH_SCRIPTS => match self.choose_folder("Choose the folder with your scripts") {
                Some(folder) => self.search.settings.scripts = folder,
                None => return true,
            },
            SEARCH_SHORTCUT | SEARCH_CHANGE => {
                if self.search.recording {
                    self.stop_search_recording();
                } else {
                    self.search.recording = true;
                    let _ = tell("quiet");
                    rutova_win::key_recorder::start(self.window, super::RECORDED_KEY);
                    unsafe {
                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(self.window));
                    }
                    self.set_controls();
                    self.repaint();
                }
                return true;
            }
            _ if (SEARCH_FREE_BASE..SEARCH_FREE_BASE + 3).contains(&id) => {
                if let Some(binding) = self.search.free.get((id - SEARCH_FREE_BASE) as usize).cloned() {
                    self.use_shortcut(binding);
                }
                return true;
            }
            SEARCH_REMOVE => {
                let row = self.control(SEARCH_LIST).map_or(-1, |list| list.selected);
                if let Some(item) = self.search.rows.get(row.max(0) as usize).filter(|_| row >= 0).cloned() {
                    self.change_book(&format!("forget {item}"), |book| book.forget(&item));
                }
                return true;
            }
            SEARCH_CLEAR => {
                self.change_book("clear-history", SearchBook::forget_history);
                return true;
            }
            _ => return false,
        }
        self.save_search();
        true
    }

    /// The search program keeps the book in memory, so it makes the change when it runs.
    fn change_book(&mut self, message: &str, change: impl Fn(&mut SearchBook)) {
        if panel().is_some() {
            let _ = tell(message);
        } else {
            change(&mut self.search.book);
            let _ = fileio::write_json(&self.directory.join("search-book.json"), &self.search.book.json());
        }
        self.reload_search();
        self.look_again();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_shows_what_was_set_and_a_taken_shortcut() {
        let folder = std::env::temp_dir().join(format!("rutova-search-page-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut page = SearchPage::default();
        page.load(&folder);
        assert!(page.settings.enabled && !page.taken() && page.special().is_empty());
        let mut book = SearchBook::default();
        book.set_alias("cmd:lock", "lk").unwrap();
        book.hotkeys.insert("app:code".into(), "Ctrl+Alt+V".into());
        book.hidden.insert("app:gone".into());
        book.ignored.insert("notes.exe".into());
        fileio::write_json(&folder.join("search-book.json"), &book.json()).unwrap();
        let state = r#"{"shortcut":"Alt+Space","works":false,"names":{"app:code":"Visual Studio Code"}}"#;
        std::fs::write(folder.join("search-state.json"), state).unwrap();
        page.load(&folder);
        assert!(page.taken());
        let rows: Vec<_> = page.special().into_iter().map(|row| (row.1, row.2)).collect();
        assert_eq!(
            rows,
            [
                ("App that is no longer there".into(), "Hidden".into()),
                ("Lock Screen".into(), "lk".into()),
                ("Notes".into(), "Copies not kept".into()),
                ("Visual Studio Code".to_string(), "Ctrl + Alt + V".to_string()),
            ]
        );
        page.settings.enabled = false;
        assert!(!page.taken());
        std::fs::write(folder.join("search.json"), "{ half").unwrap();
        assert!(!page.load_settings(&folder) && !page.settings.enabled);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn every_offered_shortcut_can_be_used() {
        for text in OTHER_SHORTCUTS {
            let binding = parse_trigger_binding(text).unwrap();
            assert!(binding.has_modifier(), "{text}");
            let mut settings = SearchSettings { shortcut: binding.canonical(), ..Default::default() };
            settings = SearchSettings::parse(&settings.json()).unwrap();
            assert_eq!(settings.shortcut, binding.canonical());
        }
    }
}
