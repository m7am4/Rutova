//! The panel's window:

use crate::access::Reader;
use crate::apps::{self, App};
use crate::clipboard::{self, Copied, Copy};
use crate::pages::Page;
use crate::run::{self, Front};
use crate::state::{Effect, Extra, Go, Key, Layer, Row, State};
use crate::store::Store;
use crate::typing::{self, Watcher};
use crate::vault::{packed, Vault};
use crate::view::{size, Spot, View};
use crate::words::PcWorld;
use crate::deliver;
use crate::look;
use crate::online::{self, Card, Got, Need, REST};
use crate::{focus, notes, scripts};
use rutova_core::search::scripts::Script;
use tools::Tools;
use crate::grab::{Grab, STAND_IN};
use crate::winkey::Listener;
use rutova_core::search::winkey::SEARCH;
use crate::finder::{self, Finder, Question, Scope};
use rutova_core::search::book::THEMES;
use rutova_core::search::files::Found;
use std::sync::atomic::{AtomicU64, Ordering};
use crate::state::FileDo;
use crate::tiles::Mover;
use rutova_core::search::files::FileKind;
use rutova_core::search::tiles::{Layout, Placed};
use std::sync::Arc;
use rutova_core::radial::{parse_trigger_binding, TriggerBinding, TriggerKind};
use rutova_core::search::commands::{self, works_in_full_screen};
use rutova_core::search::calc::Clock;
use rutova_core::search::clips::{file_name, Clip, ClipKind};
use rutova_core::search::fill::{arguments, fill, Filled, Use};
use rutova_core::search::shelf::{link_kind, LinkKind};
use rutova_core::search::ItemKind;
use rutova_core::{Error, Json, Result};
use rutova_win::hotkeys::mods_from_trigger;
use rutova_win::imaging::Still;
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::time::Instant;
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmFlush, DwmSetWindowAttribute, DWMWA_BORDER_COLOR,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, EndPaint, GetDC, GetMonitorInfoW, InvalidateRect, MonitorFromPoint,
    MonitorFromWindow, ReleaseDC, ScreenToClient, HBRUSH, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, COPYDATASTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Input::Ime::{
    ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext, ImmSetCandidateWindow, CANDIDATEFORM,
    CFS_CANDIDATEPOS, GCS_COMPSTR, GCS_RESULTSTR,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, MOD_NOREPEAT, MOD_WIN, RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, UnregisterHotKey,
    TME_LEAVE, TRACKMOUSEEVENT, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: windows::core::PCWSTR = w!("RutovaSearchPanel");
const WORK_DONE: u32 = WM_APP + 1;
const OPEN_KEY: i32 = 1;
const WIN_KEY: i32 = 2;
const FIRST_ITEM_KEY: i32 = 100;
const PROBE_KEY: i32 = 2;
const BLINK: usize = 2;
const TICK: usize = 3;
const FREE: usize = 4;
const KEYS_BACK: usize = 5;
const COPIED: usize = 6;
const SAVE_CLIPS: usize = 7;
const ONLINE: usize = 8;
const COPY_PAUSE: u32 = 80;
const KEPT_PREVIEWS: usize = 6;
const FADE_MS: f32 = 120.0;
const RISE: f32 = 10.0;
const KEPT_ICONS: usize = 64;

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_millis() as i64)
}

/// Work done on a thread of its own, so the panel never waits.
enum Job {
    List,
    Icons(Vec<Icon>),
    Clips(ClipJob),
}

/// Work for the clipboard history.
enum ClipJob {
    Read,
    Picture(u64, Vec<u8>),
    Save { list: String, pictures: Vec<u64>, empty: bool },
    Preview { id: u64, width: u32, height: u32 },
}

struct Icon {
    id: String,
    target: String,
    size: u32,
}

/// Adds a job.
#[derive(Default)]
struct Waiting {
    icons: VecDeque<Icon>,
    clips: VecDeque<ClipJob>,
    list: bool,
}

fn queue(waiting: &mut Waiting, job: Job) {
    match job {
        Job::List => waiting.list = true,
        Job::Icons(icons) => icons.into_iter().rev().for_each(|icon| waiting.icons.push_front(icon)),
        Job::Clips(job) => waiting.clips.push_back(job),
    }
}

enum Done {
    List(Vec<App>),
    Icon(String, Option<Still>),
    NoList,
    Failed(String),
    Copied(Copy),
    Preview(u64, Still),
    NotSaved,
    Keyword(typing::Typed),
    Imported { list: Json, links: bool },
    Files(finder::Answer),
    Recycled(String),
    Layout(String, Vec<Placed>),
    Notes(notes::Told),
    Focus(focus::Told),
    Heard(u64, scripts::Heard),
    Scripts(String, Vec<Script>),
    NewScript(String),
    Closed(String),
    Shots(Vec<Found>),
    Said(&'static str),
    Web(Need, std::result::Result<Got, String>),
}

fn worker(window: isize, vault: Vault, jobs: Receiver<Job>, done: Sender<Done>) {
    let _com = apps::Com::new();
    let mut waiting = Waiting::default();
    loop {
        if waiting.icons.is_empty() && waiting.clips.is_empty() && !waiting.list {
            match jobs.recv() {
                Ok(job) => queue(&mut waiting, job),
                Err(_) => return,
            }
        }
        loop {
            match jobs.try_recv() {
                Ok(job) => queue(&mut waiting, job),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    waiting.icons.clear();
                    waiting.list = false;
                    break;
                }
            }
        }
        if waiting.icons.is_empty() && waiting.clips.is_empty() && !waiting.list {
            continue;
        }
        let result = if let Some(job) = waiting.clips.pop_front() {
            let result = match job {
                ClipJob::Read => clipboard::read(HWND(window as _)).map(Done::Copied),
                ClipJob::Picture(id, png) => {
                    let _ = vault.keep_picture(id, &png);
                    None
                }
                ClipJob::Save { list, pictures, empty } => {
                    vault.save(&list, &pictures, empty).err().map(|_| Done::NotSaved)
                }
                ClipJob::Preview { id, width, height } => {
                    vault.preview(id, width, height).map(|still| Done::Preview(id, still))
                }
            };
            match result {
                Some(result) => result,
                None => continue,
            }
        } else if let Some(icon) = waiting.icons.pop_front() {
            Done::Icon(icon.id, apps::icon(&icon.target, icon.size))
        } else {
            waiting.list = false;
            match apps::list() {
                Ok(list) => Done::List(list),
                Err(_) => Done::NoList,
            }
        };
        if done.send(result).is_err() {
            return;
        }
        let _ = unsafe { PostMessageW(Some(HWND(window as _)), WORK_DONE, WPARAM(0), LPARAM(0)) };
    }
}

fn carry_out(go: &Go, app: Option<App>, front: isize) -> Result<()> {
    let front = Front(HWND(front as _));
    let app = || app.ok_or_else(|| Error::new("This app is no longer there."));
    match go {
        Go::Open(id) if id.starts_with("app:") => run::open_app(&app()?, false),
        Go::Open(id) => run::run(id, front),
        Go::Admin(_) => run::open_app(&app()?, true),
        Go::Folder(_) => run::show_in_folder(&app()?),
        Go::Uninstall => run::uninstall_page(),
        Go::Address(address) => run::open_address(address),
        Go::Copy(text) => run::copy_text(text),
        Go::Preferences => run::run("rutova:page:search", front),
        Go::Type(text) => typing::write(front.0, text),
        Go::ShowFile(path) => run::show_path(path),
        Go::File { path, how: FileDo::Open } => finder::open(path),
        Go::File { path, how: FileDo::OpenWith } => finder::open_with(path),
        Go::File { path, how: FileDo::Copy } => finder::copy_file(path),
        _ => Ok(()),
    }
}

fn rutova_win_com() {
    let _ = unsafe {
        windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED)
    };
}

/// Where the panel goes on a screen, always fully inside it.
pub fn place(work: RECT, dpi: u32, units: (f32, f32), full_height: f32) -> RECT {
    let scale = dpi as f32 / 96.0;
    let (wide, high) = (work.right - work.left, work.bottom - work.top);
    let width = ((units.0 * scale).round() as i32).min(wide);
    let height = ((units.1 * scale).round() as i32).min(high);
    let whole = ((full_height * scale).round() as i32).min(high);
    let left = work.left + (wide - width) / 2;
    let top = work.top + ((high - whole) as f32 * 0.38) as i32;
    RECT { left, top, right: left + width, bottom: top + height }
}

#[derive(Default)]
struct Fade {
    from: f32,
    to: f32,
    start: Option<Instant>,
}

pub struct Panel {
    window: HWND,
    pub state: State,
    view: View,
    store: Store,
    clock: crate::clock::PcClock,
    apps: Vec<App>,
    watch: apps::Watch,
    jobs: Sender<Job>,
    done: Receiver<Done>,
    finished: Sender<Done>,
    asked: Vec<String>,
    listed: Option<Instant>,
    reader: Reader,
    front: HWND,
    shown: bool,
    spot: RECT,
    dpi: u32,
    fade: Fade,
    item_keys: Vec<String>,
    recording: bool,
    works: bool,
    warm: bool,
    high: Option<u16>,
    mouse: (i32, i32),
    selecting: bool,
    leaving: bool,
    quit: bool,
    vault: Vault,
    worker: Option<std::thread::JoinHandle<()>>,
    mover: Arc<Mover>,
    finder: Option<(Finder, Scope)>,
    asked_files: Option<(String, FileKind)>,
    serial: u64,
    looked: String,
    look_turn: Arc<AtomicU64>,
    asked_shots: bool,
    wanted: Vec<Need>,
    flying: Vec<Need>,
    tools: Tools,
    listening: bool,
    watcher: Option<Watcher>,
    win_key: Option<Listener>,
    grab: Option<Grab>,
}

fn down(key: VIRTUAL_KEY) -> bool {
    let state = unsafe { GetKeyState(key.0 as i32) };
    state < 0
}

fn set<T>(window: HWND, attribute: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE, value: T) -> bool {
    unsafe {
        DwmSetWindowAttribute(window, attribute, &value as *const T as _, std::mem::size_of::<T>() as u32).is_ok()
    }
}

/// A game that has the display for itself would be minimized by any window over it.
pub(crate) fn game_owns_the_screen() -> bool {
    rutova_win::desktop::exclusive_d3d_fullscreen_active()
}

/// Whether the app in front fills a whole screen, on any screen.
pub(crate) fn full_screen_in_front(front: HWND) -> bool {
    if front.is_invalid() {
        return false;
    }
    if game_owns_the_screen() {
        return true;
    }
    if crate::tiles::is_full(front) {
        return false;
    }
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let known = unsafe { GetMonitorInfoW(MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST), &mut info) };
    if !known.as_bool() {
        return false;
    }
    let seen = rutova_win::desktop::observe_foreground(front, info.rcMonitor, std::process::id());
    let title_bar = unsafe { GetWindowLongW(front, GWL_STYLE) } as u32 & WS_CAPTION.0 == WS_CAPTION.0;
    seen.valid && seen.fullscreen && !only_maximized(seen.zoomed, title_bar, seen.monitor, seen.work)
}

/// With a taskbar that hides itself, a maximized window covers the screen like a game does.
fn only_maximized(zoomed: bool, title_bar: bool, monitor: RECT, work: RECT) -> bool {
    zoomed && title_bar && monitor == work
}

impl Panel {
    pub fn create(store: Store) -> Result<Box<Self>> {
        rutova_win_com();
        let module = unsafe { GetModuleHandleW(None) }.map_err(|_| Error::new("module"))?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: module.into(),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            hbrBackground: HBRUSH::default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        unsafe { RegisterClassW(&class) };
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
                CLASS,
                w!("Rutova Search"),
                WS_POPUP,
                0,
                0,
                10,
                10,
                None,
                None,
                Some(module.into()),
                None,
            )
        }
        .map_err(|_| Error::new("The search window could not be made"))?;
        set(window, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
        let (jobs, waiting) = channel();
        let (finished, done) = channel();
        let handle = window.0 as isize;
        let results = finished.clone();
        let vault = Vault::new(store.folder());
        let files = vault.clone();
        let worker = std::thread::Builder::new()
            .name("search-worker".into())
            .stack_size(512 * 1024)
            .spawn(move || worker(handle, files, waiting, results))
            .map_err(|_| Error::new("The search worker could not be started"))?;
        let mut panel = Box::new(Self {
            window,
            state: State {
                settings: store.settings(),
                book: store.book(),
                shelf: store.shelf(),
                room: store.room(),
                rooms: store.rooms(),
                clips: vault.load(),
                ..Default::default()
            },
            view: View { home: std::env::var("USERPROFILE").unwrap_or_default(), ..View::default() },
            store,
            clock: crate::clock::PcClock::default(),
            apps: Vec::new(),
            watch: apps::Watch::new(),
            jobs,
            done,
            finished,
            asked: Vec::new(),
            listed: None,
            reader: Reader::new(window),
            front: HWND::default(),
            shown: false,
            spot: RECT::default(),
            dpi: 96,
            fade: Fade::default(),
            item_keys: Vec::new(),
            recording: false,
            works: true,
            warm: false,
            high: None,
            mouse: (i32::MIN, i32::MIN),
            selecting: false,
            leaving: false,
            quit: false,
            vault,
            worker: Some(worker),
            mover: Arc::default(),
            finder: None,
            asked_files: None,
            serial: 0,
            looked: String::new(),
            look_turn: Arc::default(),
            asked_shots: false,
            wanted: Vec::new(),
            flying: Vec::new(),
            win_key: None,
            grab: None,
            tools: Tools::default(),
            listening: false,
            watcher: None,
        });
        panel.view.canvas.see_through(true);
        online::country(&mut panel.state.web);
        panel.state.web.read_prefs(&panel.store.online());
        panel.state.web.read_sources(&panel.vault.calendars());
        panel.state.web.read_rates(&panel.store.rates());
        panel.recolor();
        panel.fill_items();
        panel.list_apps();
        unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, &mut *panel as *mut Self as isize) };
        panel.register_keys();
        Ok(panel)
    }

    /// Takes the colours of the settings.
    fn recolor(&mut self) {
        look::choose(&self.state.settings.theme, run::windows_is_light);
        let colors = look::now();
        set(self.window, DWMWA_USE_IMMERSIVE_DARK_MODE, BOOL::from(!colors.light));
        set(self.window, DWMWA_BORDER_COLOR, colors.edge.swap_bytes() >> 8);
        self.recolor_tools();
        self.changed();
    }

    fn list_apps(&mut self) {
        self.listed = Some(Instant::now());
        let _ = self.jobs.send(Job::List);
    }

    /// Puts the built-in things and the apps into one list.
    fn fill_items(&mut self) {
        let mut items = commands::items(run::can_hibernate());
        let mut extra = vec![Extra::default(); items.len()];
        for app in &self.apps {
            items.push(app.item.clone());
            extra.push(Extra { store: app.store, path: app.path.clone() });
        }
        self.state.items = items;
        self.state.extra = extra;
        self.state.place_shelf();
        self.read_habits();
    }

    fn read_habits(&mut self) {
        self.state.book.habits = crate::habits::read(self.apps.iter().map(|app| (&*app.item.id, &*app.target)));
    }

    // ----- Shortcut and hotkeys -----

    fn register(&self, id: i32, key: &TriggerBinding) -> bool {
        let TriggerKind::Key(vk) = key.kind else {
            return false;
        };
        unsafe { RegisterHotKey(Some(self.window), id, mods_from_trigger(key), vk) }.is_ok()
    }

    fn release_keys(&mut self) {
        self.win_key = None;
        unsafe {
            let _ = UnregisterHotKey(Some(self.window), WIN_KEY);
        }
        self.release_hotkeys();
    }

    fn release_hotkeys(&mut self) {
        self.grab = None;
        unsafe {
            let _ = UnregisterHotKey(Some(self.window), OPEN_KEY);
            for at in 0..self.item_keys.len() {
                let _ = UnregisterHotKey(Some(self.window), FIRST_ITEM_KEY + at as i32);
            }
        }
        self.item_keys.clear();
    }

    fn register_keys(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.window), KEYS_BACK);
        }
        self.release_hotkeys();
        let open = parse_trigger_binding(&self.state.settings.shortcut);
        self.works = open.is_some_and(|key| {
            if self.register(OPEN_KEY, &key) {
                return true;
            }
            let stand_in = TriggerBinding { kind: TriggerKind::Key(u32::from(STAND_IN)), ..key.clone() };
            if self.register(OPEN_KEY, &stand_in) {
                self.grab = Grab::start(&key);
            }
            self.grab.is_some()
        });
        self.write_state();
        if !self.state.settings.win_key {
            self.win_key = None;
            let _ = unsafe { UnregisterHotKey(Some(self.window), WIN_KEY) };
        } else if self.win_key.is_none() {
            let tap = unsafe { RegisterHotKey(Some(self.window), WIN_KEY, MOD_WIN | MOD_NOREPEAT, u32::from(SEARCH)) };
            self.win_key = tap.ok().and_then(|()| Listener::start());
        }
        for (id, keys) in self.state.book.hotkeys.clone().into_iter().take(500) {
            if let Some(key) = parse_trigger_binding(&keys) {
                if self.register(FIRST_ITEM_KEY + self.item_keys.len() as i32, &key) {
                    self.item_keys.push(id);
                }
            }
        }
    }

    /// Lets the Rutova window know about the shortcut and the names of apps.
    fn write_state(&self) {
        let book = &self.state.book;
        let ids = book.aliases.keys().chain(book.hotkeys.keys()).chain(book.hidden.iter()).chain(book.quits.keys());
        let names = ids.filter_map(|id| {
            let app = self.apps.iter().find(|app| app.item.id == *id).map(|app| &app.item.title);
            let shelf = &self.state.shelf;
            let name = app
                .or_else(|| shelf.snippet(id).map(|snippet| &snippet.name))
                .or_else(|| shelf.link(id).map(|link| &link.name))
                .or_else(|| self.state.script(id).map(|script| &script.title))
                .cloned()
                .or_else(|| self.state.room.name(id).map(String::from))?;
            Some((id.clone(), name))
        });
        self.store.save_state(&self.state.settings.shortcut, self.works, names.collect());
    }

    fn pressed(&mut self, id: i32) {
        let front = unsafe { GetForegroundWindow() };
        if id == OPEN_KEY || id == WIN_KEY {
            if self.shown && !self.leaving {
                self.hide(false, true);
            } else if !game_owns_the_screen() {
                self.show();
            }
            return;
        }
        let Some(item) = self.item_keys.get((id - FIRST_ITEM_KEY) as usize).cloned() else {
            return;
        };
        if !works_in_full_screen(&item) && full_screen_in_front(front) {
            return;
        }
        if !self.shown {
            self.front = front;
        }
        if self.state.needs_panel(&item) {
            if !self.shown || self.leaving {
                self.show();
            }
            let effect = self.state.go(Go::Open(item), now_ms(), &self.clock);
            self.apply(effect);
            return;
        }
        let effect = self.state.go(Go::Open(item), now_ms(), &self.clock);
        if matches!(self.state.layer, Some(Layer::Ask { .. })) {
            let question = self.state.layer.take();
            if !self.shown || self.leaving {
                self.show();
            }
            self.state.set_aside();
            self.state.expanded = true;
            self.state.layer = question;
            self.changed();
        } else {
            self.apply(effect);
        }
    }

    // ----- Showing and hiding -----

    pub fn show(&mut self) {
        let front = unsafe { GetForegroundWindow() };
        if front != self.window {
            self.front = front;
        }
        if self.watch.changed() || self.listed.is_none_or(|at| at.elapsed().as_secs() > 600) {
            self.list_apps();
        }
        unsafe {
            let _ = KillTimer(Some(self.window), FREE);
        }
        self.trim_clips();
        self.state.running = apps::open_apps(&self.apps, &run::running());
        self.read_habits();
        self.state.notes_again |= self.state.web.cards.contains(&Card::Notes);
        self.state.web.playing_at = None;
        self.state.open(now_ms(), &self.clock);
        self.view.scroll_to_top();
        self.view.caret = true;
        self.view.composing.clear();
        self.reader.forget();
        let mut mouse = POINT::default();
        let _ = unsafe { GetCursorPos(&mut mouse) };
        self.mouse = (mouse.x, mouse.y);
        self.leaving = false;
        self.shown = true;
        self.read_scripts();
        self.arrange(Some(mouse));
        self.fade_to(1.0);
        self.changed();
        unsafe {
            let _ = ShowWindow(self.window, SW_SHOWNOACTIVATE);
            self.paint_now();
            let _ = SetForegroundWindow(self.window);
            let _ = SetFocus(Some(self.window));
            SetTimer(Some(self.window), BLINK, blink_time(), None);
        }
    }

    pub fn hide(&mut self, done: bool, back: bool) {
        if !self.shown || self.leaving {
            return;
        }
        self.stop_recording();
        self.state.closed(now_ms(), done);
        self.save();
        self.leaving = true;
        self.selecting = false;
        self.wanted.clear();
        unsafe {
            let _ = KillTimer(Some(self.window), BLINK);
            let _ = KillTimer(Some(self.window), TICK);
            let _ = KillTimer(Some(self.window), ONLINE);
            if back && !self.front.is_invalid() && IsWindow(Some(self.front)).as_bool() {
                let _ = SetForegroundWindow(self.front);
            }
        }
        self.fade_to(0.0);
    }

    fn gone(&mut self) {
        self.shown = false;
        self.leaving = false;
        self.rest_files();
        unsafe {
            let _ = ShowWindow(self.window, SW_HIDE);
            SetTimer(Some(self.window), FREE, 8_000, None);
        }
    }

    fn free(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.window), FREE);
        }
        if !self.shown {
            self.view.canvas.release_render_target();
            self.view.icons.clear();
            self.view.previews.clear();
            self.view.file = None;
            self.looked.clear();
            self.asked.clear();
            rutova_win::process::trim_working_set();
        }
    }

    /// Puts the window in its place.
    fn arrange(&mut self, at: Option<POINT>) {
        let monitor = unsafe {
            match at {
                Some(point) => MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST),
                None => MonitorFromWindow(self.window, MONITOR_DEFAULTTONEAREST),
            }
        };
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            return;
        }
        self.dpi = rutova_win::dpi::dpi_for_monitor(monitor).unwrap_or(96);
        let units = size(&self.state);
        let full = if self.state.settings.large { 570.0 } else { 475.0 };
        self.spot = place(info.rcWork, self.dpi, units, full);
        self.move_to_spot();
    }

    fn move_to_spot(&self) {
        let lift = ((1.0 - self.strength()) * RISE * self.scale()) as i32;
        let r = self.spot;
        let _ = unsafe {
            SetWindowPos(
                self.window,
                Some(HWND_TOPMOST),
                r.left,
                r.top + lift,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE,
            )
        };
    }

    fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    fn strength(&self) -> f32 {
        let Some(start) = self.fade.start else {
            return self.fade.to;
        };
        let part = (start.elapsed().as_secs_f32() * 1000.0 / FADE_MS).min(1.0);
        let soft = 1.0 - (1.0 - part).powi(3);
        self.fade.from + (self.fade.to - self.fade.from) * soft
    }

    fn fade_to(&mut self, to: f32) {
        let mut animations = BOOL::from(true);
        let _ = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some(&mut animations as *mut BOOL as _),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        let from = self.strength();
        self.fade = Fade { from, to, start: animations.as_bool().then(Instant::now) };
        self.fade_step();
    }

    fn fade_step(&mut self) {
        let strength = self.strength();
        let _ = unsafe {
            SetLayeredWindowAttributes(
                self.window,
                Default::default(),
                (strength * 255.0).round() as u8,
                LWA_ALPHA,
            )
        };
        self.move_to_spot();
        let over = self.fade.start.is_none_or(|s| s.elapsed().as_secs_f32() * 1000.0 >= FADE_MS);
        if over {
            self.fade.start = None;
            if self.leaving {
                self.gone();
            }
        }
    }

    // ----- Drawing -----

    /// Call after anything the user can see has changed.
    fn changed(&mut self) {
        if !self.shown || self.leaving {
            return;
        }
        let units = size(&self.state);
        let height = (units.1 * self.scale()).round() as i32;
        if height != self.spot.bottom - self.spot.top {
            self.arrange(None);
        }
        self.ask_files();
        self.ask_online();
        self.view.follow(&self.state);
        self.ask_icons();
        let spoken = self.state.spoken();
        self.reader.update(self.state.line.text(), spoken);
        unsafe {
            let _ = InvalidateRect(Some(self.window), None, false);
            if self.state.waiting() {
                let pace = if matches!(self.state.layer, Some(Layer::Hotkey(_))) { 30 } else { 250 };
                SetTimer(Some(self.window), TICK, pace, None);
            } else {
                let _ = KillTimer(Some(self.window), TICK);
            }
        }
    }

    /// Asks the internet for what the screen needs, once typing pauses.
    fn ask_online(&mut self) {
        let mut needs = self.state.needs(now_ms());
        needs.retain(|need| !self.flying.contains(&need.0));
        let wait = needs.iter().map(|need| need.1).min().unwrap_or(0);
        let wanted: Vec<Need> = needs.into_iter().map(|need| need.0).collect();
        if wanted.is_empty() && self.flying.is_empty() && self.state.web.waits() {
            self.wanted.clear();
            unsafe { SetTimer(Some(self.window), ONLINE, REST as u32 + 200, None) };
            return;
        }
        if wanted == self.wanted {
            return;
        }
        unsafe {
            if wanted.is_empty() {
                let _ = KillTimer(Some(self.window), ONLINE);
            } else {
                SetTimer(Some(self.window), ONLINE, wait.max(USER_TIMER_MINIMUM), None);
            }
        }
        self.wanted = wanted;
    }

    fn go_online(&mut self) {
        let _ = unsafe { KillTimer(Some(self.window), ONLINE) };
        if self.wanted.is_empty() {
            self.state.web.try_again();
            return self.changed();
        }
        for need in std::mem::take(&mut self.wanted) {
            self.flying.push(need.clone());
            let sources = self.state.web.sources.clone();
            self.in_background(move || {
                let got = online::fetch(&need, &sources, now_ms(), &crate::clock::PcClock::default());
                Ok(Some(Done::Web(need, got)))
            });
        }
    }

    /// Asks for the files and the preview that the page needs now.
    fn ask_files(&mut self) {
        if std::mem::take(&mut self.state.notes_again) {
            self.list_notes();
        }
        let shots = self.state.page == Page::Shots && self.state.shots.is_none();
        if shots && !std::mem::replace(&mut self.asked_shots, shots) {
            self.in_background(|| Ok(Some(Done::Shots(finder::screenshots()))));
        }
        let wanted = self.state.files_wanted();
        let Some((text, kind)) = wanted else {
            if self.state.page != Page::Shots {
                return self.rest_files();
            }
            return self.look_at_file();
        };
        let Some((finder, _)) = &self.finder else {
            return;
        };
        let again = std::mem::take(&mut self.state.files_again);
        if again || self.asked_files.as_ref() != Some(&(text.clone(), kind)) {
            self.serial += 1;
            finder.ask(Question { serial: self.serial, text: text.clone(), kind });
            self.asked_files = Some((text, kind));
        }
        self.look_at_file();
    }

    /// Asks for the preview of the picked file.
    fn look_at_file(&mut self) {
        let picked = self.state.file().map_or(String::new(), |found| found.path.clone());
        if picked == self.looked {
            return;
        }
        self.looked = picked.clone();
        let room = self.view.plan(&self.state).preview;
        let size = (room.w.max(room.h) * self.scale()) as u32;
        let turn = self.look_turn.fetch_add(1, Ordering::Relaxed) + 1;
        match &self.finder {
            _ if picked.is_empty() => {}
            Some((finder, _)) => finder.look(picked, size),
            None => {
                let now = self.look_turn.clone();
                self.in_background(move || {
                    let seen = finder::preview(&picked, size, &|| now.load(Ordering::Relaxed) != turn);
                    Ok(seen.map(|(facts, look)| Done::Files(finder::Answer::Preview { path: picked, facts, look })))
                });
            }
        }
    }

    fn rest_files(&mut self) {
        if self.asked_files.take().is_some() || !self.looked.is_empty() {
            self.serial += 1;
            self.state.files_for = None;
            self.looked.clear();
            if let Some((finder, _)) = &self.finder {
                finder.rest();
            }
        }
    }

    /// Starts, changes or ends the file search after the settings have changed.
    fn set_finder(&mut self) {
        let left_out: Vec<String> = self.state.book.left_out.iter().cloned().collect();
        let scope = finder::scope(&left_out);
        match &mut self.finder {
            Some((finder, old)) if *old != scope => {
                finder.change(scope.clone());
                *old = scope;
                self.state.files_again = true;
            }
            Some(_) => {}
            None => {
                let (finished, window) = (self.finished.clone(), self.window.0 as isize);
                let finder = Finder::start(self.store.folder(), scope.clone(), move |answer| {
                    if finished.send(Done::Files(answer)).is_ok() {
                        let _ = unsafe { PostMessageW(Some(HWND(window as _)), WORK_DONE, WPARAM(0), LPARAM(0)) };
                    }
                });
                self.finder = Some((finder, scope));
            }
        }
    }

    fn files_came(&mut self, answer: finder::Answer) {
        match answer {
            finder::Answer::Files { serial, list, complete } => {
                let Some(asked) = self.asked_files.clone().filter(|_| serial == self.serial) else {
                    return;
                };
                self.state.place_files(asked, list, complete, now_ms(), &self.clock);
                if !self.state.files_fresh() {
                    return;
                }
                let enter = std::mem::take(&mut self.state.enter_waits) && complete && self.shown && !self.leaving;
                if enter && self.state.layer.is_none() && self.state.file().is_some() {
                    let effect = self.state.key(Key::Enter, now_ms(), &self.clock);
                    self.apply(effect);
                }
            }
            finder::Answer::Preview { path, facts, look } => {
                if path == self.looked {
                    self.view.canvas.clear_images();
                    self.view.file = Some((path, facts, look));
                }
            }
        }
    }

    fn ask_icons(&mut self) {
        if self.view.icons.len() > KEPT_ICONS {
            self.view.icons.clear();
            self.view.canvas.clear_images();
            self.asked.clear();
        }
        let mut icons = Vec::new();
        for (index, _) in self.view.plan(&self.state).rows {
            let Row::Item(at) = self.state.rows[index] else {
                continue;
            };
            let item = &self.state.items[at];
            if item.kind != ItemKind::App || self.asked.contains(&item.id) {
                continue;
            }
            if let Some(app) = self.apps.iter().find(|app| app.item.id == item.id) {
                self.asked.push(item.id.clone());
                let size = (24.0 * self.scale()).ceil() as u32;
                icons.push(Icon { id: item.id.clone(), target: app.target.clone(), size });
            }
        }
        if !icons.is_empty() {
            let _ = self.jobs.send(Job::Icons(icons));
        }
        let picked = self.state.clip().filter(|clip| clip.kind == ClipKind::Image).map(|clip| clip.id);
        if let Some(id) = picked.filter(|id| !self.asked.contains(&format!("clip:{id}"))) {
            if self.view.previews.len() >= KEPT_PREVIEWS {
                self.view.previews.clear();
                self.view.canvas.clear_images();
                self.asked.retain(|asked| !asked.starts_with("clip:"));
            }
            self.asked.push(format!("clip:{id}"));
            let room = self.view.plan(&self.state).preview;
            let (width, height) = ((room.w * self.scale()) as u32, (room.h * self.scale()) as u32);
            let _ = self.jobs.send(Job::Clips(ClipJob::Preview { id, width, height }));
        }
    }

    fn paint_now(&mut self) {
        let dc = unsafe { GetDC(Some(self.window)) };
        self.paint(dc);
        unsafe {
            ReleaseDC(Some(self.window), dc);
        }
    }

    fn paint(&mut self, dc: windows::Win32::Graphics::Gdi::HDC) {
        let mut area = RECT::default();
        if unsafe { GetClientRect(self.window, &mut area) }.is_err() {
            return;
        }
        for _ in 0..2 {
            if self.view.canvas.begin((area.right, area.bottom), area, self.dpi) {
                self.view.draw(&self.state, now_ms());
                if self.view.canvas.end() && self.view.canvas.show(dc, area) {
                    return;
                }
            }
        }
    }

    // ----- Doing things -----

    fn save(&mut self) {
        if std::mem::take(&mut self.state.shelf_changed) {
            if !self.store.save_shelf(&self.state.shelf) {
                self.state.say("This could not be saved.", now_ms());
            }
            self.watch_keywords();
        }
        if std::mem::take(&mut self.state.room_changed) && !self.store.save_room(&self.state.room) {
            self.state.say("This could not be saved.", now_ms());
        }
        if std::mem::take(&mut self.state.rooms_changed) && !self.store.save_rooms(&self.state.rooms) {
            self.state.say("This could not be saved.", now_ms());
        }
        if std::mem::take(&mut self.state.web.prefs_changed) && !self.store.save_online(&self.state.web.prefs()) {
            self.state.say("This could not be saved.", now_ms());
        }
        if std::mem::take(&mut self.state.web.sources_changed)
            && self.vault.save_calendars(&self.state.web.pack_sources()).is_err()
        {
            self.state.say("This could not be saved.", now_ms());
        }
        if self.state.clips_changed {
            unsafe { SetTimer(Some(self.window), SAVE_CLIPS, 1_500, None) };
        }
        if std::mem::take(&mut self.state.unsaved) {
            self.store.save_book(&self.state.book);
            if self.finder.is_some() {
                self.set_finder();
            }
            self.set_idle();
            if !self.recording {
                self.register_keys();
            }
        }
    }

    fn apply(&mut self, effect: Effect) {
        if self.recording && !matches!(self.state.layer, Some(Layer::Hotkey(_))) {
            self.stop_recording();
        } else if !self.recording && matches!(self.state.layer, Some(Layer::Hotkey(_))) {
            self.recording = true;
            self.release_keys();
        }
        self.save();
        match effect {
            Effect::None => {}
            Effect::Redraw => self.changed(),
            Effect::Close => self.hide(false, true),
            Effect::Run(go) => self.run(go),
        }
    }

    fn stop_recording(&mut self) {
        if self.recording {
            self.recording = false;
            self.register_keys();
        }
    }

    // ----- Clipboard history and snippets -----

    /// Starts what Rutova needs to see copies and keywords.
    pub fn start_listening(&mut self) {
        self.trim_clips();
        self.listen();
        self.watch_keywords();
        self.set_finder();
        self.start_tools();
    }

    fn listen(&mut self) {
        let wanted = self.state.settings.clipboard;
        if wanted && !self.listening {
            self.listening = clipboard::listen(self.window);
        } else if !wanted && self.listening {
            clipboard::stop_listening(self.window);
            self.listening = false;
        }
    }

    fn watch_keywords(&mut self) {
        let words = self.state.shelf.snippets.iter().map(|snippet| snippet.keyword.clone());
        let words: Vec<String> = words.filter(|word| !word.is_empty()).collect();
        if words.is_empty() {
            self.watcher = None;
        } else if let Some(watcher) = &self.watcher {
            watcher.change(words);
        } else {
            let (finished, window) = (self.finished.clone(), self.window.0 as isize);
            self.watcher = Watcher::start(words, move |word| {
                if finished.send(Done::Keyword(word)).is_ok() {
                    let _ = unsafe { PostMessageW(Some(HWND(window as _)), WORK_DONE, WPARAM(0), LPARAM(0)) };
                }
            });
        }
    }

    fn trim_clips(&mut self) {
        if self.state.clips.trim(now_ms() / 1000, self.state.settings.keep_days) {
            self.state.clips_changed = true;
        }
    }

    /// Lets the worker finish the history, then saves what is left.
    fn finish_clips(&mut self) {
        self.jobs = channel().0;
        if let Some(worker) = self.worker.take() {
            let start = Instant::now();
            while !worker.is_finished() && start.elapsed().as_secs() < 3 {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        while let Ok(done) = self.done.try_recv() {
            self.state.clips_changed |= matches!(done, Done::NotSaved);
        }
        self.save_clips(true);
    }

    fn save_clips(&mut self, at_once: bool) {
        unsafe {
            let _ = KillTimer(Some(self.window), SAVE_CLIPS);
        }
        if std::mem::take(&mut self.state.clips_changed) {
            let (list, pictures) = packed(&self.state.clips);
            let empty = self.state.clips.list.is_empty();
            if at_once {
                let _ = self.vault.save(&list, &pictures, empty);
            } else {
                let _ = self.jobs.send(Job::Clips(ClipJob::Save { list, pictures, empty }));
            }
        }
    }

    fn copied(&mut self, copy: Copy) {
        let program = copy.program.unwrap_or_default();
        if !self.listening || self.state.book.ignored.contains(&file_name(&program).to_lowercase()) {
            return;
        }
        let now = now_ms() / 1000;
        let (clip, png) = match copy.what {
            Copied::Text { text, .. } if text.trim().is_empty() => return,
            Copied::Text { text, html } => {
                (Clip::text(text, html.and_then(|html| String::from_utf8(html).ok()), program, now), None)
            }
            Copied::Files(files) => (Clip::files(&files, program, now), None),
            Copied::Image { png, width, height } => (Clip::image(&png, width, height, program, now), Some(png)),
        };
        let place = self.state.place();
        let id = self.state.clips.add(clip);
        if let Some(png) = png.filter(|_| !self.vault.has_picture(id)) {
            let _ = self.jobs.send(Job::Clips(ClipJob::Picture(id, png)));
        }
        self.state.clips_changed = true;
        self.trim_clips();
        if self.shown && self.state.page == Page::Clips {
            self.state.renew(place, now_ms(), &self.clock);
        }
        self.save();
    }

    fn world(&self) -> PcWorld<'_> {
        let utc = now_ms() / 1000;
        let mut copied: Vec<String> = (0..20).map_while(|back| self.state.clips.copied(back)).map(String::from).collect();
        if let Some(text) = clipboard_text(self.window, 1_000_000).filter(|text| {
            let plain = |text: &str| text.replace("\r\n", "\n");
            copied.first().is_none_or(|first| plain(first) != plain(text))
        }) {
            copied.insert(0, text);
        }
        PcWorld { local: utc + i64::from(self.clock.local_offset(utc)) * 60, copied, shelf: &self.state.shelf }
    }

    fn filled(&self, id: &str, values: &[(String, String)]) -> Option<Filled> {
        if let Some(snippet) = self.state.shelf.snippet(id) {
            return Some(fill(&snippet.text, values, &self.world(), Use::Snippet));
        }
        let link = self.state.shelf.link(id)?;
        let kind = if link_kind(&link.link) == Some(LinkKind::Path) { Use::Path } else { Use::WebLink };
        Some(fill(&link.link, values, &self.world(), kind))
    }

    /// A keyword was typed in the app in front.
    fn keyword(&mut self, typed: typing::Typed) {
        let front = unsafe { GetForegroundWindow() };
        let Some(snippet) = self.state.shelf.snippets.iter().find(|snippet| snippet.keyword == typed.keyword) else {
            return;
        };
        if front.is_invalid() || front == self.window || front.0 as isize != typed.front || full_screen_in_front(front) {
            return;
        }
        let id = snippet.id.clone();
        if !arguments(&snippet.text, &self.world()).is_empty() {
            if typing::erase(&typed).unwrap_or(false) {
                self.show();
                let effect = self.state.go(Go::Open(id), now_ms(), &self.clock);
                self.apply(effect);
            }
            return;
        }
        let Some(filled) = self.filled(&id, &[]) else {
            return;
        };
        self.state.used(&id, now_ms());
        self.save();
        let front = front.0 as isize;
        self.in_background(move || deliver::snippet(front, filled, Some(typed)).map(|()| None));
    }

    fn imported(&mut self, list: &Json, links: bool) {
        let note = match self.state.shelf.import(list, links) {
            Ok(0) => "Nothing new in this file".to_string(),
            Ok(count) => format!("{count} added"),
            Err(error) => error.message().to_string(),
        };
        self.state.shelf_changed = true;
        self.state.place_shelf();
        self.show();
        let effect = self.state.visit(if links { Page::Links } else { Page::Snippets }, now_ms(), &self.clock);
        self.state.say(&note, now_ms());
        self.apply(effect);
    }

    /// Windows can take its time.
    fn in_background(&mut self, work: impl FnOnce() -> Result<Option<Done>> + Send + 'static) {
        let (finished, window) = (self.finished.clone(), self.window.0 as isize);
        let started = std::thread::Builder::new().name("search-open".into()).spawn(move || {
            let result = work().unwrap_or_else(|error| Some(Done::Failed(error.message().to_string())));
            if result.is_some_and(|result| finished.send(result).is_ok()) {
                let _ = unsafe { PostMessageW(Some(HWND(window as _)), WORK_DONE, WPARAM(0), LPARAM(0)) };
            }
        });
        if started.is_err() {
            self.failed("Windows could not open this right now.");
        }
    }

    /// Things from the pages.
    fn run_page(&mut self, go: Go) -> Option<Go> {
        let front = self.front.0 as isize;
        match go {
            Go::PasteClip { id, .. } | Go::CopyClip(id) => {
                let clip = self.state.clips.get(id)?.clone();
                let vault = self.vault.clone();
                let paste = matches!(go, Go::PasteClip { .. });
                let html = !matches!(go, Go::PasteClip { plain: true, .. });
                self.in_background(move || {
                    let what = vault.copied(&clip)?;
                    if paste {
                        deliver::paste(front, &what, html)?;
                    } else {
                        clipboard::put(&what, html)?;
                    }
                    Ok(None)
                });
            }
            Go::Snippet { id, values, copy } | Go::Link { id, values, copy } => {
                let filled = self.filled(&id, &values)?;
                let link = self.state.shelf.link(&id).cloned();
                if copy {
                    if let Err(error) = run::copy_text(&filled.text) {
                        self.failed(error.message());
                    }
                } else if let Some(link) = link {
                    let app = self.apps.iter().find(|app| app.item.id == link.app).cloned();
                    self.in_background(move || deliver::open_link(&filled.text, app).map(|()| None));
                } else {
                    self.in_background(move || deliver::snippet(front, filled, None).map(|()| None));
                }
            }
            Go::Open(id) if ["win:", "size:", "layout:"].iter().any(|start| id.starts_with(start)) => {
                let (mover, room, gap) = (self.mover.clone(), self.state.room.clone(), self.state.settings.gap);
                self.in_background(move || mover.run(&id, front, gap, &room).map(|()| None));
            }
            Go::SaveLayout(name) => {
                let mover = self.mover.clone();
                self.in_background(move || Ok(Some(Done::Layout(name, mover.snapshot()?))));
            }
            Go::Import { links } => {
                self.in_background(move || Ok(deliver::import()?.map(|list| Done::Imported { list, links })));
            }
            Go::Export { links } => {
                let value = self.state.shelf.export(links);
                self.in_background(move || Ok(deliver::export(&value, links)?.then_some(Done::Said("Saved"))));
            }
            go => return Some(go),
        }
        None
    }

    fn run(&mut self, go: Go) {
        let Some(go) = self.run_tool(go) else {
            return;
        };
        if go == Go::PlayPause {
            self.in_background(|| Ok(Some(Done::Web(Need::Playing, Ok(Got::Playing(rutova_win::media::toggle()?))))));
            return;
        }
        if let Go::File { path, how: FileDo::Recycle } = go {
            self.in_background(move || finder::recycle(&path).map(|()| Some(Done::Recycled(path))));
            return self.changed();
        }
        let front_first = ["cmd:", "win:", "size:", "layout:"];
        let back = matches!(&go, Go::Open(id) if front_first.iter().any(|start| id.starts_with(start)))
            || matches!(
                go,
                Go::SaveLayout(_)
                    | Go::File { how: FileDo::Copy, .. }
                    | Go::Copy(_)
                    | Go::PasteClip { .. } | Go::CopyClip(_) | Go::Type(_) | Go::Snippet { .. } | Go::Link { copy: true, .. }
            );
        self.hide(true, back);
        let Some(go) = self.run_page(go) else {
            return;
        };
        if let Go::Copy(text) = &go {
            if let Err(error) = run::copy_text(text) {
                self.failed(error.message());
            }
            return;
        }
        let front = self.front.0 as isize;
        let app = match &go {
            Go::Open(id) | Go::Admin(id) | Go::Folder(id) => self.apps.iter().find(|app| app.item.id == *id).cloned(),
            _ => None,
        };
        if matches!(&go, Go::Open(id) if id.starts_with("cmd:volume-") || id.starts_with("cmd:mute")) {
            if let Err(error) = carry_out(&go, app, front) {
                self.failed(error.message());
            }
            return;
        }
        self.in_background(move || carry_out(&go, app, front).map(|()| None));
    }

    /// Comes back to say what went wrong.
    fn failed(&mut self, why: &str) {
        if !self.shown || self.leaving {
            self.show();
        }
        self.state.expanded = true;
        self.state.say(why, now_ms());
        self.list_apps();
        self.changed();
    }

    fn take_results(&mut self) {
        let mut only_icons = true;
        while let Ok(done) = self.done.try_recv() {
            only_icons &= matches!(done, Done::Icon(..) | Done::Preview(..));
            match done {
                Done::List(list) => {
                    self.apps = list;
                    self.write_state();
                    let place = self.state.place();
                    self.fill_items();
                    if self.shown {
                        self.state.running = apps::open_apps(&self.apps, &run::running());
                        self.state.renew(place, now_ms(), &self.clock);
                    } else {
                        if !std::mem::replace(&mut self.warm, true) {
                            self.warm_up((750, 475), 96);
                            unsafe { SetTimer(Some(self.window), FREE, 1_000, None) };
                        }
                        self.state.rows.clear();
                    }
                }
                Done::Icon(id, Some(still)) => {
                    self.view.icons.insert(id, still);
                }
                Done::Icon(_, None) => {}
                Done::NoList => {
                    self.listed = None;
                    if self.shown && self.apps.is_empty() {
                        self.state.say("Windows did not give the list of apps.", now_ms());
                    }
                }
                Done::Failed(why) => self.failed(&why),
                Done::Copied(copy) => self.copied(copy),
                Done::Preview(id, still) => {
                    self.view.previews.insert(id, still);
                }
                Done::Keyword(typed) => self.keyword(typed),
                Done::NotSaved => {
                    self.state.clips_changed = true;
                    unsafe { SetTimer(Some(self.window), SAVE_CLIPS, 30_000, None) };
                }
                Done::Imported { list, links } => self.imported(&list, links),
                Done::Files(answer) => self.files_came(answer),
                Done::Recycled(path) => {
                    self.state.drop_file(&path, now_ms(), &self.clock);
                    self.state.files_again = true;
                    self.state.say("Moved to the Recycle Bin", now_ms());
                }
                Done::Layout(name, windows) => match self.state.room.save_layout(Layout { name, windows, ..Default::default() }) {
                    Ok(id) => {
                        self.show();
                        self.state.room_saved(&id, now_ms(), &self.clock);
                        self.state.expanded = true;
                        self.save();
                    }
                    Err(error) => self.failed(error.message()),
                },
                Done::Notes(_)
                | Done::Focus(_)
                | Done::Heard(..)
                | Done::Scripts(..)
                | Done::NewScript(_)
                | Done::Closed(_) => self.tool_done(done),
                Done::Shots(list) => {
                    self.asked_shots = false;
                    self.state.place_shots(list, now_ms(), &self.clock);
                }
                Done::Web(need, got) => {
                    self.flying.retain(|flying| *flying != need);
                    let now = now_ms();
                    self.state.web.take(need, got, now, &self.clock);
                    if std::mem::take(&mut self.state.web.rates_changed) {
                        if let Some((rates, _)) = &self.state.web.rates {
                            self.store.save_rates(&rates.json());
                        }
                    }
                    if self.shown {
                        let place = self.state.place();
                        self.state.renew(place, now, &self.clock);
                    }
                }
                Done::Said(text) => {
                    self.show();
                    self.state.say(text, now_ms());
                }
            }
        }
        if only_icons {
            self.redraw();
        } else {
            self.changed();
        }
    }

    /// A short text from the runtime or the Rutova window.
    fn told(&mut self, text: &str) -> bool {
        match text {
            "reload" => {
                self.state.settings = self.store.settings();
                self.register_keys();
                self.listen();
                self.set_finder();
                self.set_tools();
                self.trim_clips();
                self.save();
                self.recolor();
            }
            "open" => self.show(),
            "quiet" => {
                self.release_keys();
                unsafe { SetTimer(Some(self.window), KEYS_BACK, 30_000, None) };
            }
            "quit" => self.quit = true,
            "clear-history" => {
                self.state.book.forget_history();
                self.state.unsaved = true;
                self.save();
            }
            _ => match text.strip_prefix("forget ") {
                Some(id) => {
                    self.state.book.forget(id);
                    self.state.unsaved = true;
                    self.save();
                }
                None => return false,
            },
        }
        if self.quit {
            unsafe { PostQuitMessage(0) };
        }
        true
    }

    // ----- Keys -----

    fn edit_key(vk: u32) -> Option<Key> {
        let (ctrl, shift) = (down(VK_CONTROL), down(VK_SHIFT));
        let command = ctrl && !down(VK_MENU);
        Some(match vk {
            0x26 => Key::Up,
            0x28 => Key::Down,
            0x21 => Key::PageUp,
            0x22 => Key::PageDown,
            0x0D if ctrl && shift => Key::Shortcut("Ctrl Shift Enter"),
            0x0D if ctrl => Key::Second,
            0x0D => Key::Enter,
            0x1B => Key::Esc,
            0x09 if shift => Key::BackTab,
            0x09 => Key::Tab,
            0x50 if command && shift => Key::Shortcut("Ctrl Shift P"),
            0x50 if command => Key::Filter,
            0x43 if command && shift => Key::Shortcut("Ctrl Shift C"),
            0x58 if command && shift => Key::Shortcut("Ctrl Shift X"),
            0x58 if command => Key::Shortcut("Ctrl X"),
            0x4F if command => Key::Shortcut("Ctrl O"),
            0x53 if command => Key::Shortcut("Ctrl S"),
            0x45 if command => Key::Shortcut("Ctrl E"),
            0x44 if command => Key::Shortcut("Ctrl D"),
            0x4E if command => Key::Shortcut("Ctrl N"),
            0x25 => Key::Left { word: ctrl, select: shift },
            0x27 => Key::Right { word: ctrl, select: shift },
            0x24 => Key::Home { select: shift },
            0x23 => Key::End { select: shift },
            0x08 => Key::Backspace { word: ctrl },
            0x2E => Key::Delete { word: ctrl },
            0x4B if command => Key::Actions,
            0xBC if command && shift => Key::Configure,
            0xBC if command => Key::Preferences,
            0x31..=0x34 if command => Key::Card(vk as usize - 0x31),
            0x41 if command => Key::SelectAll,
            0x5A if command => Key::Undo,
            _ => return None,
        })
    }

    fn key(&mut self, vk: u32) -> bool {
        if self.recording {
            self.record(vk);
            return true;
        }
        self.view.caret = true;
        let now = now_ms();
        if self.state.page == Page::Output && self.state.layer.is_none() {
            let by = match vk {
                0x26 => -1,
                0x28 => 1,
                0x21 => -14,
                0x22 => 14,
                0x24 => isize::MIN + 1,
                0x23 => isize::MAX,
                _ => 0,
            };
            if by != 0 {
                self.view.scroll_output(by);
                self.redraw();
                return true;
            }
        }
        let mut picked = self.state.focused().map(|line| line.selected().to_string()).unwrap_or_default();
        if self.state.on_secret() {
            picked.clear();
        }
        let cut = vk == 0x58 && !down(VK_SHIFT) && !picked.is_empty();
        if down(VK_CONTROL) && !down(VK_MENU) && (cut || vk == 0x56 || vk == 0x43 && !down(VK_SHIFT)) {
            match vk {
                0x56 => {
                    if let Some(text) = clipboard_text(self.window, 200_000) {
                        let effect = self.state.type_text(&text, now, &self.clock);
                        self.apply(effect);
                    }
                }
                _ if !picked.is_empty() => {
                    let _ = run::copy_text(&picked);
                    if vk == 0x58 {
                        let effect = self.state.key(Key::Backspace { word: false }, now, &self.clock);
                        self.apply(effect);
                    }
                }
                _ => {}
            }
            return true;
        }
        let Some(key) = Self::edit_key(vk) else {
            return false;
        };
        if matches!(key, Key::Up | Key::Down | Key::Home { .. } | Key::End { .. })
            && self.view.move_in_area(&mut self.state, key, down(VK_SHIFT))
        {
            self.changed();
            return true;
        }
        let effect = self.state.key(key, now, &self.clock);
        self.apply(effect);
        true
    }

    fn record(&mut self, vk: u32) {
        let (ctrl, alt, shift) = (down(VK_CONTROL), down(VK_MENU), down(VK_SHIFT));
        let win = down(VK_LWIN) || down(VK_RWIN);
        let bare = !(ctrl || alt || shift || win);
        let effect = match vk {
            0x1B if bare => self.state.key(Key::Esc, now_ms(), &self.clock),
            0x08 if bare => self.state.clear_hotkey(),
            0x0D if bare => self.state.save_hotkey(),
            0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5 => {
                let held: Vec<&str> = [(ctrl, "Ctrl"), (alt, "Alt"), (shift, "Shift"), (win, "Win")]
                    .iter()
                    .filter(|part| part.0)
                    .map(|part| part.1)
                    .collect();
                self.state.held(&held.join("+"))
            }
            _ => match TriggerBinding::from_vk(ctrl, alt, shift, win, vk).filter(rutova_core::search::good_keys) {
                Some(key) => {
                    let free = self.register(PROBE_KEY, &key);
                    unsafe {
                        let _ = UnregisterHotKey(Some(self.window), PROBE_KEY);
                    }
                    self.state.record(key, free, now_ms())
                }
                None => {
                    let name = rutova_core::radial::vk_to_key_name(vk).unwrap_or_default();
                    self.state.refuse(&name)
                }
            },
        };
        self.apply(effect);
    }

    fn letter(&mut self, unit: u16) {
        let text = match (self.high.take(), unit) {
            (_, 0xD800..=0xDBFF) => {
                self.high = Some(unit);
                return;
            }
            (Some(high), 0xDC00..=0xDFFF) => String::from_utf16_lossy(&[high, unit]),
            _ => String::from_utf16_lossy(&[unit]),
        };
        if self.recording || text.chars().all(char::is_control) || (down(VK_CONTROL) && !down(VK_MENU)) {
            return;
        }
        self.view.caret = true;
        let effect = self.state.type_text(&text, now_ms(), &self.clock);
        self.apply(effect);
    }

    /// Text from an input method, such as Chinese or Japanese.
    fn composition(&mut self, flags: u32) {
        let context = unsafe { ImmGetContext(self.window) };
        if context.is_invalid() {
            return;
        }
        let read = |what| {
            let bytes = unsafe { ImmGetCompositionStringW(context, what, None, 0) };
            let mut units = vec![0u16; (bytes.max(0) as usize) / 2];
            if !units.is_empty() {
                unsafe { ImmGetCompositionStringW(context, what, Some(units.as_mut_ptr() as _), bytes as u32) };
            }
            String::from_utf16_lossy(&units)
        };
        if flags & GCS_RESULTSTR.0 != 0 {
            let text = read(GCS_RESULTSTR);
            self.view.composing.clear();
            let effect = self.state.type_text(&text, now_ms(), &self.clock);
            self.apply(effect);
        }
        if flags & GCS_COMPSTR.0 != 0 {
            self.view.composing = read(GCS_COMPSTR);
        }
        let spot = self.view.caret_spot(&self.state);
        let form = CANDIDATEFORM {
            dwIndex: 0,
            dwStyle: CFS_CANDIDATEPOS,
            ptCurrentPos: POINT { x: (spot.0 * self.scale()) as i32, y: (spot.1 * self.scale()) as i32 },
            rcArea: RECT::default(),
        };
        unsafe {
            let _ = ImmSetCandidateWindow(context, &form);
            let _ = ImmReleaseContext(self.window, context);
        }
        self.changed();
    }

    // ----- Mouse -----

    fn point(&self, l: LPARAM) -> (f32, f32) {
        let x = (l.0 & 0xFFFF) as u16 as i16 as f32;
        let y = ((l.0 >> 16) & 0xFFFF) as u16 as i16 as f32;
        (x / self.scale(), y / self.scale())
    }

    fn moved(&mut self, l: LPARAM) {
        let mut at = POINT { x: (l.0 & 0xFFFF) as u16 as i16 as i32, y: ((l.0 >> 16) & 0xFFFF) as u16 as i16 as i32 };
        let _ = unsafe { ClientToScreen(self.window, &mut at) };
        if (at.x, at.y) == self.mouse {
            return;
        }
        self.mouse = (at.x, at.y);
        let (x, y) = self.point(l);
        if self.selecting {
            let place = self.view.text_place(&mut self.state, x, y);
            if let Some(line) = self.state.focused() {
                line.click(place, true);
            }
            self.redraw();
            return;
        }
        let spot = self.view.hit(&self.state, x, y);
        let card = match spot {
            Some(Spot::Card(at)) => Some(at),
            _ => None,
        };
        if std::mem::replace(&mut self.view.card, card) != card {
            self.redraw();
        }
        match spot {
            Some(Spot::Row(index)) if self.state.layer.is_none() && self.state.picked != index => {
                self.state.picked = index;
                self.redraw();
            }
            Some(Spot::MenuRow(index)) => {
                if let Some(Layer::Actions(menu)) = &mut self.state.layer {
                    if menu.picked != index {
                        menu.picked = index;
                        self.redraw();
                    }
                }
            }
            _ => {}
        }
    }

    fn redraw(&mut self) {
        let spoken = self.state.spoken();
        self.reader.update(self.state.line.text(), spoken);
        self.ask_icons();
        unsafe {
            let _ = InvalidateRect(Some(self.window), None, false);
        }
    }

    fn click(&mut self, l: LPARAM, right: bool) {
        let (x, y) = self.point(l);
        let now = now_ms();
        let spot = self.view.hit(&self.state, x, y);
        let effect = match spot {
            Some(Spot::Field(at)) => {
                if let Some(Layer::Form(form)) = &mut self.state.layer {
                    form.at = at;
                    form.fields[at].turn(true);
                }
                if self.state.focused().is_some() {
                    self.view.follow(&self.state);
                    let place = self.view.text_place(&mut self.state, x, y);
                    if let Some(line) = self.state.focused() {
                        line.click(place, down(VK_SHIFT));
                    }
                    self.selecting = true;
                    unsafe { SetCapture(self.window) };
                }
                Effect::Redraw
            }
            Some(Spot::Chip(at)) => {
                if let Some(Layer::Form(form)) = &mut self.state.layer {
                    form.insert(at);
                }
                Effect::Redraw
            }
            Some(Spot::Back) => self.state.visit(Page::Root, now, &self.clock),
            Some(Spot::Filter) => self.state.open_filter(),
            Some(Spot::Yes) if matches!(self.state.layer, Some(Layer::Form(_))) => self.state.submit(now, &self.clock),
            Some(Spot::No) if matches!(self.state.layer, Some(Layer::Form(_))) => {
                self.state.key(Key::Esc, now, &self.clock)
            }
            Some(Spot::Text) if !right => {
                let place = self.view.text_place(&mut self.state, x, y);
                if let Some(line) = self.state.focused() {
                    line.click(place, down(VK_SHIFT));
                }
                self.selecting = true;
                unsafe { SetCapture(self.window) };
                Effect::Redraw
            }
            Some(Spot::Row(index)) => {
                self.state.picked = index;
                self.state.chose = true;
                if right {
                    self.state.open_actions()
                } else {
                    self.state.key(Key::Enter, now, &self.clock)
                }
            }
            Some(Spot::MenuRow(index)) => {
                if let Some(Layer::Actions(menu)) = &mut self.state.layer {
                    menu.picked = index;
                }
                self.state.key(Key::Enter, now, &self.clock)
            }
            Some(Spot::Main) => self.state.key(Key::Enter, now, &self.clock),
            Some(Spot::Actions) => self.state.open_actions(),
            Some(Spot::Settings) => Effect::Run(Go::Preferences),
            Some(Spot::Card(at)) => self.state.open_card(at, now, &self.clock),
            Some(Spot::Yes) => {
                let double_click = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() };
                self.state.click_yes(now, double_click as i64, &self.clock)
            }
            Some(Spot::No) => self.state.answer_question(false, now, &self.clock),
            None if matches!(self.state.layer, Some(Layer::Form(_))) => Effect::None,
            None if self.state.layer.is_some() => self.state.key(Key::Esc, now, &self.clock),
            _ => Effect::None,
        };
        self.apply(effect);
    }

    fn message(&mut self, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let input = matches!(
            message,
            WM_KEYDOWN
                | WM_SYSKEYDOWN
                | WM_CHAR
                | WM_IME_COMPOSITION
                | WM_MOUSEMOVE
                | WM_LBUTTONDOWN
                | WM_RBUTTONDOWN
                | WM_MOUSEWHEEL
        );
        if input && (!self.shown || self.leaving) {
            return Some(LRESULT(0));
        }
        match message {
            WM_KEYDOWN if w.0 == 0x0D && l.0 & (1 << 30) != 0 => {}
            WM_HOTKEY => self.pressed(w.0 as i32),
            WM_CLIPBOARDUPDATE => unsafe {
                SetTimer(Some(self.window), COPIED, COPY_PAUSE, None);
            },
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = unsafe { BeginPaint(self.window, &mut paint) };
                self.paint(dc);
                let _ = unsafe { EndPaint(self.window, &paint) };
            }
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_NCACTIVATE => {
                return Some(unsafe { DefWindowProcW(self.window, message, WPARAM(1), LPARAM(-1)) });
            }
            WM_ACTIVATE if w.0 & 0xFFFF == WA_INACTIVE as usize => self.hide(false, false),
            WM_KEYDOWN => {
                if !self.key(w.0 as u32) {
                    return None;
                }
            }
            WM_SYSKEYDOWN => {
                if w.0 == 0x73 && !self.recording {
                    self.hide(false, true);
                } else if self.recording {
                    self.record(w.0 as u32);
                }
            }
            WM_KEYUP if self.recording => self.record_release(),
            WM_SYSKEYUP => {
                if self.recording {
                    self.record_release();
                }
            }
            WM_SYSCHAR => {}
            WM_SYSCOMMAND if w.0 & 0xFFF0 == SC_KEYMENU as usize => {}
            WM_CHAR => self.letter(w.0 as u16),
            WM_IME_STARTCOMPOSITION => {}
            WM_IME_COMPOSITION => self.composition(l.0 as u32),
            WM_IME_ENDCOMPOSITION => {
                self.view.composing.clear();
                self.changed();
            }
            WM_IME_SETCONTEXT => {
                let kept = l.0 & !0x8000_0000;
                return Some(unsafe { DefWindowProcW(self.window, message, w, LPARAM(kept)) });
            }
            WM_MOUSEMOVE => {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.window,
                    dwHoverTime: 0,
                };
                let _ = unsafe { TrackMouseEvent(&mut track) };
                self.moved(l);
            }
            WM_LBUTTONDOWN => self.click(l, false),
            WM_RBUTTONDOWN => self.click(l, true),
            WM_LBUTTONUP => {
                self.selecting = false;
                let _ = unsafe { ReleaseCapture() };
            }
            WM_MOUSEWHEEL => {
                let notch = ((w.0 >> 16) & 0xFFFF) as u16 as i16 as f32 / 120.0;
                match &mut self.state.layer {
                    Some(Layer::Actions(_)) => {
                        let key = if notch > 0.0 { Key::Up } else { Key::Down };
                        let effect = self.state.key(key, now_ms(), &self.clock);
                        self.apply(effect);
                    }
                    Some(_) => {}
                    None if self.state.page == Page::Output => {
                        self.view.scroll_output((-notch * 3.0) as isize);
                        self.redraw();
                    }
                    None => {
                        self.view.scroll_by(&self.state, -notch * 84.0);
                        if let Some(Spot::Row(index)) = self.under_mouse() {
                            self.state.picked = index;
                        }
                        self.redraw();
                    }
                }
            }
            WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize => {
                let on_text = matches!(self.under_mouse(), Some(Spot::Text | Spot::Field(_)));
                let shape = if on_text { IDC_IBEAM } else { IDC_ARROW };
                unsafe { SetCursor(LoadCursorW(None, shape).ok()) };
                return Some(LRESULT(1));
            }
            WM_TIMER => match w.0 {
                BLINK => {
                    self.view.caret = !self.view.caret;
                    unsafe {
                        let _ = InvalidateRect(Some(self.window), None, false);
                    }
                }
                TICK => {
                    if self.state.tick(now_ms()) {
                        self.apply(Effect::Redraw);
                    } else if matches!(self.state.layer, Some(Layer::Hotkey(_))) {
                        unsafe {
                            let _ = InvalidateRect(Some(self.window), None, false);
                        }
                    }
                }
                FREE => self.free(),
                KEYS_BACK => self.register_keys(),
                COPIED => {
                    unsafe {
                        let _ = KillTimer(Some(self.window), COPIED);
                    }
                    let _ = self.jobs.send(Job::Clips(ClipJob::Read));
                }
                SAVE_CLIPS => self.save_clips(false),
                ONLINE => self.go_online(),
                _ => {}
            },
            WM_DISPLAYCHANGE => self.hide(false, false),
            WM_SETTINGCHANGE if self.state.settings.theme == THEMES[0].0 => self.recolor(),
            WM_DPICHANGED => {}
            WM_GETOBJECT if l.0 as i32 == windows::Win32::UI::Accessibility::UiaRootObjectId => {
                return Some(self.reader.object(self.window, w, l));
            }
            WM_COPYDATA => {
                let data = unsafe { (l.0 as *const COPYDATASTRUCT).as_ref() };
                let text = data.filter(|d| !d.lpData.is_null() && d.cbData <= 4096).and_then(|d| {
                    let bytes = unsafe { std::slice::from_raw_parts(d.lpData as *const u8, d.cbData as usize) };
                    std::str::from_utf8(bytes).ok().map(String::from)
                });
                let known = text.is_some_and(|text| self.told(&text));
                return Some(LRESULT(known as isize));
            }
            WORK_DONE => self.take_results(),
            WM_CLOSE => self.hide(false, true),
            _ => return None,
        }
        Some(LRESULT(0))
    }

    fn under_mouse(&self) -> Option<Spot> {
        let mut at = POINT::default();
        let known = unsafe { GetCursorPos(&mut at).is_ok() && ScreenToClient(self.window, &mut at).as_bool() };
        known.then(|| self.view.hit(&self.state, at.x as f32 / self.scale(), at.y as f32 / self.scale())).flatten()
    }

    fn record_release(&mut self) {
        if !(down(VK_CONTROL) || down(VK_MENU) || down(VK_SHIFT) || down(VK_LWIN) || down(VK_RWIN)) {
            let effect = self.state.held("");
            self.apply(effect);
        }
    }

    /// Runs until told to quit or until the runtime has ended. The messages change the panel
    /// through its window, so the loop itself holds only a pointer to it.
    pub fn stay(self: Box<Self>, owner: Option<HANDLE>) {
        let panel = Box::into_raw(self);
        unsafe {
            SetWindowLongPtrW((*panel).window, GWLP_USERDATA, panel as isize);
            Self::wait_for_messages(panel, owner);
            drop(Box::from_raw(panel));
        }
    }

    unsafe fn wait_for_messages(panel: *mut Self, owner: Option<HANDLE>) {
        let handles: Vec<HANDLE> = owner.into_iter().collect();
        loop {
            // A fade takes one step for every picture of the screen.
            let fading = (*panel).fade.start.is_some();
            if fading {
                (*panel).fade_step();
                if DwmFlush().is_err() {
                    std::thread::sleep(std::time::Duration::from_millis(8));
                }
            }
            let woke = MsgWaitForMultipleObjects(
                if handles.is_empty() { None } else { Some(&handles) },
                false,
                if fading { 0 } else { u32::MAX },
                QS_ALLINPUT,
            );
            if !handles.is_empty() && woke == WAIT_OBJECT_0 {
                // The runtime ended. If it had no time to clean up, the taskbar is still away.
                rutova_win::taskbar_away::bring_back();
                return;
            }
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    return;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    /// Draws once where nobody sees it, so that the first real opening is fast.
    fn warm_up(&mut self, size: (i32, i32), dpi: u32) {
        self.state.open(now_ms(), &self.clock);
        self.view.follow(&self.state);
        let area = RECT { left: 0, top: 0, right: size.0, bottom: size.1 };
        if self.view.canvas.begin(size, area, dpi) {
            self.view.draw(&self.state, 0);
            self.view.canvas.end();
        }
    }

    /// Milliseconds for:
    pub fn measure(&mut self) -> [f64; 3] {
        let time = |start: Instant| start.elapsed().as_secs_f64() * 1000.0;
        let start = Instant::now();
        self.warm_up((1125, 713), 144);
        let first = time(start);
        self.view.canvas.release_render_target();
        let start = Instant::now();
        self.warm_up((1125, 713), 144);
        let again = time(start);
        let start = Instant::now();
        self.state.type_text("vis", 0, &self.clock);
        [first, again, time(start)]
    }
}

#[path = "window_tools.rs"]
mod tools;

impl Drop for Panel {
    fn drop(&mut self) {
        self.tools = Tools::default();
        self.watcher = None;
        self.finder = None;
        self.finish_clips();
        if self.listening {
            clipboard::stop_listening(self.window);
        }
        self.release_keys();
        unsafe {
            SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.window);
        }
        self.view.canvas.release_render_target();
    }
}

fn blink_time() -> u32 {
    match unsafe { windows::Win32::UI::WindowsAndMessaging::GetCaretBlinkTime() } {
        0 | u32::MAX => 0x7FFF_FFFF,
        time => time,
    }
}

fn clipboard_text(window: HWND, most: usize) -> Option<String> {
    const UNICODE_TEXT: u32 = 13;
    unsafe {
        IsClipboardFormatAvailable(UNICODE_TEXT).ok()?;
        OpenClipboard(Some(window)).ok()?;
        let text = GetClipboardData(UNICODE_TEXT).ok().and_then(|data| {
            let memory = windows::Win32::Foundation::HGLOBAL(data.0);
            let start = GlobalLock(memory) as *const u16;
            if start.is_null() {
                return None;
            }
            let most = (GlobalSize(memory) / 2).min(most);
            let units = std::slice::from_raw_parts(start, most);
            let end = units.iter().position(|unit| *unit == 0).unwrap_or(most);
            let text = String::from_utf16_lossy(&units[..end]);
            let _ = GlobalUnlock(memory);
            Some(text)
        });
        let _ = CloseClipboard();
        text
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let panel = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Panel;
    if let Some(panel) = panel.as_mut() {
        if let Some(result) = panel.message(message, w, l) {
            return result;
        }
    }
    DefWindowProcW(window, message, w, l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_maximized_window_is_not_a_full_screen_app() {
        let screen = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let above_taskbar = RECT { bottom: 1032, ..screen };
        assert!(only_maximized(true, true, screen, screen));
        assert!(!only_maximized(true, false, screen, screen));
        assert!(!only_maximized(false, true, screen, screen));
        assert!(!only_maximized(true, true, screen, above_taskbar));
    }

    #[test]
    fn the_panel_is_always_fully_on_its_screen() {
        let screens = [
            (0, 0, 1920, 1040),
            (-2560, -300, 0, 1100),
            (1920, 0, 3286, 728),
            (0, 0, 640, 400),
            (0, 1080, 1080, 3000),
        ];
        for (left, top, right, bottom) in screens {
            for dpi in [96, 120, 144, 192, 288] {
                for units in [(750.0, 475.0), (900.0, 570.0), (750.0, 60.0)] {
                    let work = RECT { left, top, right, bottom };
                    let r = place(work, dpi, units, if units.0 > 800.0 { 570.0 } else { 475.0 });
                    assert!(r.left >= left && r.top >= top && r.right <= right && r.bottom <= bottom);
                    assert!(r.right > r.left && r.bottom > r.top);
                }
            }
        }
    }

    #[test]
    fn icons_on_the_panel_now_are_loaded_first() {
        let icons = |names: &[&str]| {
            Job::Icons(names.iter().map(|n| Icon { id: n.to_string(), target: String::new(), size: 24 }).collect())
        };
        let mut waiting = Waiting::default();
        queue(&mut waiting, icons(&["old 1", "old 2"]));
        queue(&mut waiting, Job::List);
        queue(&mut waiting, icons(&["new 1", "new 2"]));
        let order: Vec<_> = waiting.icons.iter().map(|icon| icon.id.as_str()).collect();
        assert_eq!(order, ["new 1", "new 2", "old 1", "old 2"]);
        assert!(waiting.list);
    }

    #[test]
    fn a_compact_panel_starts_where_the_full_one_does() {
        let work = RECT { left: 0, top: 0, right: 2560, bottom: 1392 };
        let small = place(work, 144, (750.0, 60.0), 475.0);
        assert_eq!(small.top, place(work, 144, (750.0, 475.0), 475.0).top);
    }
}
