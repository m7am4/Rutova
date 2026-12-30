//! The menu bar at the top of the screen, on a thread of its own.

use crate::error::last_error;
use crate::to_wide;
use crate::widget_render::{AlignKind, FontFamilyKind, PremulWidgetCanvas, WidgetDib};
use rutova_core::top_bar::{lines, menus, shorter, Act, Line, Menu, TopBarSettings, CTRL, SHIFT, WIN};
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, ENUM_DATE_FORMATS_FLAGS, TIME_FORMAT_FLAGS};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, HDC, HMONITOR,
    MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SetSuspendState, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, TrackMouseEvent, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, TME_LEAVE, TRACKMOUSEEVENT, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LBUTTON,
    VK_LWIN, VK_RBUTTON, VK_SHIFT,
};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ShellExecuteW, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, ABN_FULLSCREENAPP,
    ABN_POSCHANGED, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("RutovaTopBar");
const HEIGHT: f32 = 28.0;
const NEW_SETTINGS: u32 = WM_APP + 1;
const SHELL_SAYS: u32 = WM_APP + 2;
const FRONT_CHANGED: u32 = WM_APP + 3;
const TASKBAR_CAME: u32 = WM_APP + 4;
const TIMER_CLOCK: usize = 1;
const TIMER_MENU: usize = 2;
const TIMER_LAYOUT: usize = 3;
const TIMER_REST: usize = 4;
const TIMER_SECOND: usize = 5;
const REST_AFTER_MS: u32 = 2_500;
const WHITE: u32 = 0xFFFFFF;

// What the rest of Rutova uses

pub struct TopBar {
    thread: Option<(std::thread::JoinHandle<()>, u32)>,
    settings: Arc<Mutex<TopBarSettings>>,
}

impl Default for TopBar {
    fn default() -> Self {
        Self { thread: None, settings: Arc::new(Mutex::new(TopBarSettings::default())) }
    }
}

impl TopBar {
    pub fn apply(&mut self, settings: &TopBarSettings) {
        *self.settings.lock().unwrap() = settings.clone();
        if !settings.enabled {
            self.restore();
            return;
        }
        if let Some((thread, id)) = &self.thread {
            if !thread.is_finished() && unsafe { PostThreadMessageW(*id, NEW_SETTINGS, WPARAM(0), LPARAM(0)) }.is_ok() {
                return;
            }
        }
        self.restore();
        let settings = Arc::clone(&self.settings);
        let (say, heard) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new().name("rutova-top-bar".into()).spawn(move || run(settings, say));
        if let (Ok(thread), Ok(id)) = (thread, heard.recv_timeout(Duration::from_secs(5))) {
            self.thread = Some((thread, id));
        }
    }

    /// Takes the bar away and gives its room back.
    pub fn restore(&mut self) {
        if let Some((thread, id)) = self.thread.take() {
            let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            let asked = Instant::now();
            while !thread.is_finished() && asked.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    pub fn is_on(&self) -> bool {
        self.thread.as_ref().is_some_and(|(thread, _)| !thread.is_finished())
    }
}

impl Drop for TopBar {
    fn drop(&mut self) {
        self.restore();
    }
}

// State

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Zone {
    Menu(Menu),
    Battery,
    Network,
    Sound,
    Search,
    Controls,
    Clock,
}

#[derive(Clone, Copy)]
struct Span {
    left: f32,
    right: f32,
}

struct Bar {
    window: HWND,
    scale: f32,
    /// Points for one unit of the bar: the scale of the screen and the chosen size.
    unit: f32,
    area: RECT,
    zones: Vec<(Span, Zone)>,
    hover: Option<Zone>,
    covered: bool,
    face: Option<Face>,
}

/// The drawn bar and its ten digits, so a new second needs no drawing.
struct Face {
    dib: WidgetDib,
    places: [i32; 2],
    wide: i32,
    digits: Vec<[Vec<u8>; 2]>,
}

struct Popup {
    window: HWND,
    bar: HWND,
    menu: Menu,
    lines: Vec<Option<Line>>,
    size: (f32, f32),
    scale: f32,
    hover: Option<usize>,
    asked: Option<usize>,
    was_down: bool,
}

#[derive(Clone, Default, PartialEq)]
struct Front {
    window: isize,
    name: String,
}

struct State {
    settings: Arc<Mutex<TopBarSettings>>,
    now: TopBarSettings,
    canvas: PremulWidgetCanvas,
    bars: Vec<Bar>,
    popup: Option<Popup>,
    /// None while the desktop is in front.
    front: Option<Front>,
    explorer_back: u32,
    /// The Windows taskbar is hidden; the menu can show it for a while.
    taskbar_away: bool,
    taskbar_hook: Option<HWINEVENTHOOK>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<T>(run: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|state| state.try_borrow_mut().ok()?.as_mut().map(run))
}

fn run(settings: Arc<Mutex<TopBarSettings>>, say: std::sync::mpsc::Sender<u32>) {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _com = crate::real_desk::Com::start();
        let module = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: HINSTANCE(module.0),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&class);
        let mut message = MSG::default();
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        let _ = say.send(GetCurrentThreadId());

        let now = settings.lock().unwrap().clone();
        let state = State {
            settings,
            now,
            canvas: PremulWidgetCanvas::new(),
            bars: Vec::new(),
            popup: None,
            front: None,
            explorer_back: RegisterWindowMessageW(w!("TaskbarCreated")),
            taskbar_away: true,
            taskbar_hook: None,
        };
        STATE.with(|place| *place.borrow_mut() = Some(state));
        with(|state| {
            state.look_in_front(GetForegroundWindow());
            state.build();
        });
        let hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(front_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            if message.hwnd.0.is_null() && message.message == NEW_SETTINGS {
                with(State::take_settings);
                continue;
            }
            DispatchMessageW(&message);
        }
        if !hook.0.is_null() {
            let _ = UnhookWinEvent(hook);
        }
        with(|state| {
            state.close_menu();
            state.watch_taskbar(false);
            state.remove_bars();
        });
        crate::taskbar_away::bring_back();
        STATE.with(|place| *place.borrow_mut() = None);
        crate::d2d_shared::release_target();
    }
}

unsafe extern "system" fn front_changed(_: HWINEVENTHOOK, _: u32, window: HWND, _: i32, _: i32, _: u32, _: u32) {
    let bar = with(|state| state.bars.first().map(|bar| bar.window)).flatten();
    if let Some(bar) = bar {
        let _ = PostMessageW(Some(bar), FRONT_CHANGED, WPARAM(window.0 as usize), LPARAM(0));
    }
}

unsafe extern "system" fn taskbar_came(_: HWINEVENTHOOK, _: u32, window: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != 0 || !matches!(class_of(window).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
        return;
    }
    if let Some(bar) = with(|state| state.bars.first().map(|bar| bar.window)).flatten() {
        let _ = PostMessageW(Some(bar), TASKBAR_CAME, WPARAM(0), LPARAM(0));
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = || POINT { x: i32::from((l.0 & 0xFFFF) as i16), y: i32::from((l.0 >> 16 & 0xFFFF) as i16) };
    match message {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => {
            let mut leave = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: window,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut leave);
            with(|state| state.moved(window, Some(at())));
            return LRESULT(0);
        }
        0x02A3 => {
            with(|state| state.moved(window, None));
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            with(|state| state.pressed(window, at()));
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            // What a click starts may send messages back here, so it runs when the state is free again.
            if let Some(Some((act, front))) = with(|state| state.released(window, at())) {
                perform(act, front);
            }
            return LRESULT(0);
        }
        WM_TIMER => {
            with(|state| state.timer(window, w.0));
            return LRESULT(0);
        }
        FRONT_CHANGED => {
            with(|state| {
                state.look_in_front(HWND(w.0 as *mut c_void));
                state.look_for_full_screen();
                state.draw_bars();
            });
            return LRESULT(0);
        }
        TASKBAR_CAME => {
            if with(|state| state.taskbar_away) == Some(true) {
                crate::taskbar_away::send_away();
            }
            return LRESULT(0);
        }
        SHELL_SAYS => {
            with(|state| match w.0 as u32 {
                ABN_POSCHANGED => state.later(TIMER_LAYOUT, 150),
                ABN_FULLSCREENAPP => {
                    state.look_for_full_screen();
                    state.draw_bars();
                }
                _ => {}
            });
            return LRESULT(0);
        }
        WM_POWERBROADCAST | WM_TIMECHANGE | WM_SETTINGCHANGE => {
            with(State::draw_bars);
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            with(|state| state.later(TIMER_LAYOUT, 600));
        }
        other => {
            if with(|state| other == state.explorer_back) == Some(true) {
                with(|state| state.later(TIMER_LAYOUT, 1500));
            }
        }
    }
    DefWindowProcW(window, message, w, l)
}

// Bars

fn all_screens() -> Vec<(HMONITOR, RECT, bool)> {
    unsafe extern "system" fn note(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            (*(list.0 as *mut Vec<(HMONITOR, RECT, bool)>)).push((monitor, info.rcMonitor, info.dwFlags & 1 == 1));
        }
        BOOL(1)
    }
    let mut all: Vec<(HMONITOR, RECT, bool)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(note), LPARAM(&mut all as *mut _ as isize));
    }
    all
}

fn make_window() -> Option<HWND> {
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            CLASS,
            w!("Rutova top bar"),
            WS_POPUP,
            0,
            0,
            16,
            16,
            None,
            None,
            Some(HINSTANCE(module.0)),
            None,
        )
    }
    .ok()
}

fn bar_data(window: HWND, area: RECT) -> APPBARDATA {
    APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: window,
        uCallbackMessage: SHELL_SAYS,
        uEdge: ABE_TOP,
        rc: area,
        ..Default::default()
    }
}

/// Asks Windows for room at the top of a screen, under a bar that is already there.
fn take_room(window: HWND, screen: RECT, tall: i32) -> RECT {
    let mut data = bar_data(window, RECT { bottom: screen.top + tall, ..screen });
    unsafe {
        SHAppBarMessage(ABM_QUERYPOS, &mut data);
        data.rc.bottom = data.rc.top + tall;
        SHAppBarMessage(ABM_SETPOS, &mut data);
    }
    RECT { bottom: data.rc.top + tall, ..data.rc }
}

pub(crate) fn show(window: HWND, dib: &WidgetDib, x: i32, y: i32) {
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let size = SIZE { cx: dib.width, cy: dib.height };
    unsafe {
        let _ = UpdateLayeredWindow(
            window,
            None,
            Some(&POINT { x, y }),
            Some(&size),
            Some(dib.dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
    }
}

impl State {
    fn take_settings(&mut self) {
        let new = self.settings.lock().unwrap().clone();
        let shape = |set: &TopBarSettings| (set.every_screen, set.size, room(set).1 as i32);
        let rebuild = shape(&new) != shape(&self.now);
        self.now = new;
        if rebuild {
            self.build();
        } else {
            self.close_menu();
            self.draw_bars();
        }
    }

    fn remove_bars(&mut self) {
        for bar in self.bars.drain(..) {
            unsafe {
                SHAppBarMessage(ABM_REMOVE, &mut bar_data(bar.window, bar.area));
                let _ = DestroyWindow(bar.window);
            }
        }
    }

    fn build(&mut self) {
        self.close_menu();
        self.remove_bars();
        for (monitor, screen, main) in all_screens() {
            if !main && !self.now.every_screen {
                continue;
            }
            let Some(window) = make_window() else {
                eprintln!("top bar window: {}", last_error());
                continue;
            };
            let scale = crate::dpi::dpi_for_monitor(monitor).unwrap_or(96) as f32 / 96.0;
            unsafe { SHAppBarMessage(ABM_NEW, &mut bar_data(window, screen)) };
            let unit = scale * f32::from(self.now.size) / 100.0;
            let area = take_room(window, screen, (room(&self.now).1 * unit).round() as i32);
            self.bars.push(Bar { window, scale, unit, area, zones: Vec::new(), hover: None, covered: false, face: None });
        }
        self.watch_taskbar(self.taskbar_away);
        self.look_for_full_screen();
        self.draw_bars();
        for bar in &self.bars {
            unsafe {
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | if bar.covered { SWP_HIDEWINDOW } else { SWP_SHOWWINDOW };
                let _ = SetWindowPos(bar.window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
            }
        }
        self.later(TIMER_CLOCK, until_next_minute());
        // Maximized windows need a moment to make room, and look like full screen until then.
        self.later(TIMER_LAYOUT, 500);
    }

    /// Hides the Windows taskbar and keeps it hidden, or gives it back.
    fn watch_taskbar(&mut self, away: bool) {
        if let Some(hook) = self.taskbar_hook.take() {
            unsafe {
                let _ = UnhookWinEvent(hook);
            }
        }
        if !away {
            crate::taskbar_away::bring_back();
            return;
        }
        let explorer = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.map_or(0, process_of);
        if explorer != 0 {
            let (show, flags) = (EVENT_OBJECT_SHOW, WINEVENT_OUTOFCONTEXT);
            let hook = unsafe { SetWinEventHook(show, show, None, Some(taskbar_came), explorer, 0, flags) };
            self.taskbar_hook = (!hook.0.is_null()).then_some(hook);
        }
        crate::taskbar_away::send_away();
    }

    /// Puts the new second into the picture that is already drawn.
    fn next_second(&mut self) {
        let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        self.later(TIMER_SECOND, 1_015 - u32::from(now.wMilliseconds).min(999));
        if now.wSecond == 0 {
            self.draw_bars();
            return;
        }
        for bar in self.bars.iter_mut().filter(|bar| !bar.covered) {
            let Some(face) = &mut bar.face else { continue };
            for (place, digit) in [now.wSecond / 10, now.wSecond % 10].into_iter().enumerate() {
                face.dib.put_columns(face.places[place], face.wide, &face.digits[usize::from(digit)][place]);
            }
            show(bar.window, &face.dib, bar.area.left, bar.area.top);
        }
    }

    /// Something moved the room at the screen's edge.
    fn settle(&mut self) {
        let screens = all_screens();
        let mains = screens.iter().filter(|one| one.2 || self.now.every_screen).count();
        let same = mains == self.bars.len()
            && self.bars.iter().all(|bar| {
                let on = unsafe { MonitorFromWindow(bar.window, MONITOR_DEFAULTTONEAREST) };
                screens.iter().any(|(monitor, area, _)| *monitor == on && area.left == bar.area.left && area.right == bar.area.right)
                    && crate::dpi::dpi_for_monitor(on).unwrap_or(96) as f32 / 96.0 == bar.scale
            });
        if !same {
            self.build();
            return;
        }
        for bar in &mut self.bars {
            let on = unsafe { MonitorFromWindow(bar.window, MONITOR_DEFAULTTONEAREST) };
            if let Some((_, screen, _)) = screens.iter().find(|one| one.0 == on) {
                bar.area = take_room(bar.window, *screen, (room(&self.now).1 * bar.unit).round() as i32);
            }
        }
        self.look_for_full_screen();
        if self.bars.iter().any(|bar| bar.covered) {
            self.later(TIMER_LAYOUT, 3_000);
        }
        self.draw_bars();
    }

    fn later(&self, timer: usize, ms: u32) {
        if let Some(bar) = self.bars.first() {
            unsafe { SetTimer(Some(bar.window), timer, ms, None) };
        }
    }

    fn timer(&mut self, window: HWND, timer: usize) {
        match timer {
            TIMER_CLOCK => {
                self.later(TIMER_CLOCK, until_next_minute());
                self.look_for_full_screen();
                self.draw_bars();
            }
            TIMER_LAYOUT => {
                unsafe {
                    let _ = KillTimer(Some(window), TIMER_LAYOUT);
                }
                self.settle();
            }
            TIMER_SECOND => self.next_second(),
            TIMER_REST => {
                unsafe {
                    let _ = KillTimer(Some(window), TIMER_REST);
                }
                self.rest();
            }
            _ => self.watch_menu(),
        }
    }

    fn look_for_full_screen(&mut self) {
        let own = unsafe { GetCurrentProcessId() };
        for bar in &mut self.bars {
            let on = unsafe { MonitorFromWindow(bar.window, MONITOR_DEFAULTTONEAREST) };
            let covered = crate::taskbar::monitor_has_fullscreen(HWND::default(), on, own);
            if covered != bar.covered {
                bar.covered = covered;
                unsafe {
                    let _ = ShowWindow(bar.window, if covered { SW_HIDE } else { SW_SHOWNOACTIVATE });
                }
            }
        }
        if self.popup.as_ref().is_some_and(|popup| self.bars.iter().any(|bar| bar.window == popup.bar && bar.covered)) {
            self.close_menu();
        }
    }

    fn look_in_front(&mut self, window: HWND) {
        match seen_in_front(window) {
            Seen::Desktop => self.front = None,
            Seen::App(front) => self.front = Some(front),
            Seen::Other => {}
        }
    }

    /// The bar stands still most of the time, so its drawing tools go until they are needed.
    fn rest(&mut self) {
        if self.popup.is_some() || self.bars.iter().any(|bar| bar.hover.is_some()) {
            self.later(TIMER_REST, REST_AFTER_MS);
            return;
        }
        self.canvas = PremulWidgetCanvas::new();
        crate::d2d_shared::release_all();
        crate::process::compact_heap();
    }

    fn draw_bars(&mut self) {
        self.later(TIMER_REST, REST_AFTER_MS);
        let battery = battery();
        let seconds = self.now.seconds;
        let clock = clock(self.now.date, seconds.then_some(None));
        let open = self.popup.as_ref().map(|popup| (popup.bar, popup.menu));
        let app = self.front.as_ref().map(|front| shorter(&front.name, 34));
        for bar in &mut self.bars {
            if bar.covered {
                continue;
            }
            let (w, h) = (bar.area.right - bar.area.left, bar.area.bottom - bar.area.top);
            let Some(dib) = WidgetDib::new(w, h) else { continue };
            let lit = open.filter(|(on, _)| *on == bar.window).map(|(_, menu)| Zone::Menu(menu)).or(bar.hover);
            let wide = w as f32 / bar.unit;
            let mut draw = |dib: &WidgetDib, clock: &str| {
                self.canvas.begin(dib, bar.unit).then(|| {
                    let zones = draw_bar(&mut self.canvas, wide, &self.now, app.as_deref(), clock, battery, lit);
                    self.canvas.end();
                    zones
                })
            };
            let Some(zones) = draw(&dib, &clock) else { continue };
            bar.zones = zones;
            show(bar.window, &dib, bar.area.left, bar.area.top);
            bar.face = None;
            if !seconds {
                continue;
            }
            let Some(mut sheet) = WidgetDib::new(w, h) else { continue };
            let texts: Vec<String> = (0..10).map(|digit| self::clock(self.now.date, Some(Some(digit)))).collect();
            let Some(span) = bar.zones.iter().find(|zone| zone.1 == Zone::Clock).map(|zone| zone.0) else { continue };
            let mut sheets = Vec::new();
            for text in &texts {
                if draw(&sheet, text).is_some() {
                    sheets.push(sheet.columns(0, w));
                }
            }
            let Some((places, wide)) = second_places(&mut self.canvas, &clock, span, bar.unit, w) else { continue };
            let digits = sheets
                .iter()
                .map(|drawn| {
                    sheet.put_columns(0, w, drawn);
                    places.map(|x| sheet.columns(x, wide))
                })
                .collect::<Vec<_>>();
            if digits.len() == 10 {
                bar.face = Some(Face { dib, places, wide, digits });
            }
        }
        if seconds {
            let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
            self.later(TIMER_SECOND, 1_015 - u32::from(now.wMilliseconds).min(999));
        } else if let Some(bar) = self.bars.first() {
            unsafe {
                let _ = KillTimer(Some(bar.window), TIMER_SECOND);
            }
        }
    }

    // Mouse

    fn moved(&mut self, window: HWND, at: Option<POINT>) {
        if let Some(popup) = self.popup.as_mut().filter(|popup| popup.window == window) {
            let hover = at.and_then(|at| line_at(&popup.lines, at.y as f32 / popup.scale));
            if hover != popup.hover {
                popup.hover = hover;
                self.draw_menu();
            }
            return;
        }
        let Some(bar) = self.bars.iter_mut().find(|bar| bar.window == window) else { return };
        let hover = at.and_then(|at| zone_at(&bar.zones, at.x as f32 / bar.unit));
        if hover == bar.hover {
            return;
        }
        bar.hover = hover;
        let open = self.popup.as_ref().map(|popup| popup.menu);
        match (open, hover) {
            (Some(open), Some(Zone::Menu(menu))) if menu != open => self.open_menu(window, menu),
            _ => self.draw_bars(),
        }
    }

    fn pressed(&mut self, window: HWND, at: POINT) {
        let Some(bar) = self.bars.iter().find(|bar| bar.window == window) else { return };
        if let Some(Zone::Menu(menu)) = zone_at(&bar.zones, at.x as f32 / bar.unit) {
            if self.popup.as_ref().is_some_and(|popup| popup.menu == menu && popup.bar == window) {
                self.close_menu();
                self.draw_bars();
            } else {
                self.open_menu(window, menu);
            }
        } else {
            self.close_menu();
            self.draw_bars();
        }
    }

    fn released(&mut self, window: HWND, at: POINT) -> Option<(Doing, Option<Front>)> {
        if let Some(popup) = self.popup.as_mut().filter(|popup| popup.window == window) {
            let index = line_at(&popup.lines, at.y as f32 / popup.scale)?;
            let act = popup.lines[index].as_ref()?.act;
            if act.asks() && popup.asked != Some(index) {
                popup.asked = Some(index);
                self.draw_menu();
                return None;
            }
            self.close_menu();
            self.draw_bars();
            if act == Act::Taskbar {
                self.taskbar_away = !self.taskbar_away;
                self.watch_taskbar(self.taskbar_away);
                return None;
            }
            return Some((Doing::Act(act), self.front.clone()));
        }
        let bar = self.bars.iter().find(|bar| bar.window == window)?;
        match zone_at(&bar.zones, at.x as f32 / bar.unit)? {
            Zone::Menu(_) => None,
            zone => Some((Doing::Zone(zone), self.front.clone())),
        }
    }

    // Menus

    fn open_menu(&mut self, bar_window: HWND, menu: Menu) {
        self.close_menu();
        let open = if menu == Menu::Window { open_windows() } else { Vec::new() };
        let app = self.front.as_ref().map(|front| shorter(&front.name, 28));
        let Some(bar) = self.bars.iter().find(|bar| bar.window == bar_window) else { return };
        let Some(left) = bar.zones.iter().find(|(_, zone)| *zone == Zone::Menu(menu)).map(|(span, _)| span.left) else { return };
        let mut lines = lines(menu, app.as_deref(), &open);
        if !self.taskbar_away {
            for line in lines.iter_mut().flatten().filter(|line| line.act == Act::Taskbar) {
                line.text = "Hide Taskbar".into();
            }
        }
        let widest = lines
            .iter()
            .flatten()
            .map(|line| {
                let keys = if line.keys.is_empty() { 0.0 } else { self.canvas.text_width(line.keys, 11.5, 1) + 30.0 };
                self.canvas.text_width(&line.text, 12.5, 1) + keys
            })
            .fold(0.0, f32::max);
        let wide = (widest + 40.0).clamp(190.0, 420.0);
        let tall = PAD * 2.0 + lines.iter().map(line_height).sum::<f32>();
        let Some(window) = make_window() else { return };
        let (scale, area) = (bar.scale, bar.area);
        let most = area.right - (wide * scale) as i32 - 6;
        let x = (area.left + (left * bar.unit) as i32).min(most).max(area.left + 6);
        let y = area.bottom + (4.0 * scale) as i32;
        self.popup = Some(Popup {
            window,
            bar: bar_window,
            menu,
            lines,
            size: (wide, tall),
            scale,
            hover: None,
            asked: None,
            was_down: true,
        });
        unsafe {
            let _ = SetWindowPos(window, Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
        }
        self.draw_menu();
        unsafe {
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        }
        self.later(TIMER_MENU, 40);
        self.draw_bars();
    }

    fn close_menu(&mut self) {
        if let Some(popup) = self.popup.take() {
            unsafe {
                if let Some(bar) = self.bars.first() {
                    let _ = KillTimer(Some(bar.window), TIMER_MENU);
                }
                let _ = DestroyWindow(popup.window);
            }
        }
    }

    /// The bar never takes the keyboard, so a click beside the menu is noticed here.
    fn watch_menu(&mut self) {
        let Some(popup) = self.popup.as_mut() else { return };
        let held = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0;
        let down = held(VK_LBUTTON) || held(VK_RBUTTON);
        let fresh = down && !popup.was_down;
        popup.was_down = down;
        let mut at = POINT::default();
        let beside = unsafe {
            let _ = GetCursorPos(&mut at);
            let under = WindowFromPoint(at);
            under != popup.window && !self.bars.iter().any(|bar| bar.window == under)
        };
        if held(VK_ESCAPE) || (fresh && beside) {
            self.close_menu();
            self.draw_bars();
        }
    }

    fn draw_menu(&mut self) {
        let Some(popup) = &self.popup else { return };
        let (w, h) = popup.size;
        let pixels = |part: f32| (part * popup.scale).round() as i32;
        let Some(dib) = WidgetDib::new(pixels(w), pixels(h)) else { return };
        if !self.canvas.begin(&dib, popup.scale) {
            return;
        }
        draw_lines(&mut self.canvas, popup, w, h);
        self.canvas.end();
        let mut area = RECT::default();
        unsafe {
            let _ = GetWindowRect(popup.window, &mut area);
        }
        show(popup.window, &dib, area.left, area.top);
    }
}

// Drawing

const PAD: f32 = 6.0;
const CLOCK_PAD: f32 = 10.0;

fn line_height(line: &Option<Line>) -> f32 {
    if line.is_some() { 28.0 } else { 9.0 }
}

fn line_at(lines: &[Option<Line>], y: f32) -> Option<usize> {
    let mut top = PAD;
    for (index, line) in lines.iter().enumerate() {
        let below = top + line_height(line);
        if y >= top && y < below {
            return line.is_some().then_some(index);
        }
        top = below;
    }
    None
}

fn zone_at(zones: &[(Span, Zone)], x: f32) -> Option<Zone> {
    zones.iter().find(|(span, _)| x >= span.left && x < span.right).map(|(_, zone)| *zone)
}

fn menu_name(menu: Menu) -> &'static str {
    match menu {
        Menu::Rutova | Menu::App => "",
        Menu::File => "File",
        Menu::Edit => "Edit",
        Menu::View => "View",
        Menu::Window => "Window",
    }
}

fn logo(c: &PremulWidgetCanvas, x: f32, y: f32) {
    for (step, light) in [(0.0, 0.38), (2.6, 0.62), (5.2, 1.0)] {
        c.fill_rr(x + 5.2 - step, y + step, 9.0, 9.0, 2.6, if light < 1.0 { 0x9A9A9E } else { WHITE }, light);
    }
}

/// The room above and beside a floating bar, and how tall the window of the bar is.
fn room(set: &TopBarSettings) -> (f32, f32) {
    if set.shape == "full" { (0.0, HEIGHT) } else { (5.0, HEIGHT + 6.0) }
}

/// `wide` is counted in units of the usual size.
fn draw_bar(
    c: &mut PremulWidgetCanvas,
    wide: f32,
    set: &TopBarSettings,
    app: Option<&str>,
    clock: &str,
    battery: Option<(u8, bool)>,
    lit: Option<Zone>,
) -> Vec<(Span, Zone)> {
    let floats = set.shape != "full";
    let (top, _) = room(set);
    let edge = if floats { 12.0 } else { 0.0 };
    let mut zones: Vec<(Span, Zone)> = Vec::new();

    // Where everything goes, from both ends
    let mut right = wide - edge - 6.0;
    let (_, clock_wide) = clock_pieces(c, clock, 0.0);
    let clock_wide = clock_wide + 2.0 * CLOCK_PAD;
    if !set.clock_middle {
        zones.push((Span { left: right - clock_wide, right }, Zone::Clock));
        right -= clock_wide;
    }
    let signs = [
        (set.controls, Zone::Controls, '\u{E9E9}'),
        (set.search, Zone::Search, '\u{E721}'),
        (set.sound, Zone::Sound, '\u{E767}'),
        (set.network, Zone::Network, '\u{E701}'),
    ];
    for (_, zone, _) in signs.iter().filter(|sign| sign.0) {
        zones.push((Span { left: right - 32.0, right }, *zone));
        right -= 32.0;
    }
    let charge = battery.filter(|_| set.battery).map(|(part, charging)| (part, charging, format!("{part}%")));
    if let Some((_, _, said)) = &charge {
        let w = c.text_width(said, 12.0, 1) + 46.0;
        zones.push((Span { left: right - w, right }, Zone::Battery));
        right -= w;
    }
    let middle = set.clock_middle.then(|| Span { left: (wide - clock_wide) / 2.0, right: (wide + clock_wide) / 2.0 });
    let free = middle.map_or(right, |middle| middle.left) - 10.0;
    zones.extend(middle.map(|middle| (middle, Zone::Clock)));

    let mut left = edge + 8.0;
    let start = left;
    for menu in menus(set, app.is_some()) {
        let weight = if menu == Menu::App { 3 } else { 1 };
        let said = if menu == Menu::App { app.unwrap_or("Desktop") } else { menu_name(menu) };
        let w = if menu == Menu::Rutova { 36.0 } else { c.text_width(said, 12.5, weight) + 20.0 };
        if left + w > free {
            break;
        }
        zones.push((Span { left, right: left + w }, Zone::Menu(menu)));
        left += w;
    }

    // Behind it
    let film = f32::from(set.darkness) / 100.0;
    let round = HEIGHT / 2.0;
    if !floats {
        c.fill_rr(0.0, 0.0, wide, HEIGHT, 0.0, 0x000000, film.max(1.5 / 255.0));
    } else if set.shape == "pill" {
        c.fill_rr(edge, top, wide - 2.0 * edge, HEIGHT, round, 0x000000, film.max(1.5 / 255.0));
    } else {
        let island = |from: f32, to: f32| {
            if to - from > 1.0 {
                c.fill_rr(from, top, to - from, HEIGHT, round, 0x000000, film.max(1.5 / 255.0));
            }
        };
        if left > start {
            island(edge, left + 8.0);
        }
        if right < wide - edge - 6.0 {
            island(right - 6.0, wide - edge);
        }
        if let Some(middle) = middle {
            island(middle.left - 4.0, middle.right + 4.0);
        }
    }

    // On it
    for (span, zone) in &zones {
        if lit == Some(*zone) {
            c.fill_rr(span.left, top + 3.0, span.right - span.left, HEIGHT - 6.0, if floats { 11.0 } else { 6.0 }, WHITE, 0.20);
        }
        match zone {
            Zone::Clock => {
                for (said, at) in clock_pieces(c, clock, span.right - CLOCK_PAD).0 {
                    text(c, &said, at, top, 12.5, 2);
                }
            }
            Zone::Battery => {
                if let Some((part, charging, said)) = &charge {
                    let said_right = span.right - 44.0 + 12.0;
                    text(c, said, Span { left: span.left + 2.0, right: said_right }, top, 12.0, 1);
                    draw_battery(c, span.right - 33.0, top, *part, *charging);
                }
            }
            Zone::Menu(Menu::Rutova) => logo(c, span.left + 11.0, top + 7.0),
            Zone::Menu(Menu::App) => text(c, app.unwrap_or("Desktop"), *span, top, 12.5, 3),
            Zone::Menu(menu) => text(c, menu_name(*menu), *span, top, 12.5, 1),
            other => {
                if let Some((_, _, sign)) = signs.iter().find(|sign| sign.1 == *other) {
                    symbol(c, *sign, *span, top, 14.0);
                }
            }
        }
    }
    zones
}

fn text(c: &mut PremulWidgetCanvas, said: &str, at: Span, top: f32, size: f32, weight: u8) {
    let w = at.right - at.left;
    c.draw_text(said, at.left, top, w, HEIGHT - 1.0, FontFamilyKind::Ui, size, weight, AlignKind::Center, WHITE, 1.0, true);
}

fn symbol(c: &mut PremulWidgetCanvas, sign: char, at: Span, top: f32, size: f32) {
    let w = at.right - at.left;
    let sign = sign.to_string();
    c.draw_text(&sign, at.left, top, w, HEIGHT, FontFamilyKind::Symbol, size, 1, AlignKind::Center, WHITE, 1.0, true);
}

fn draw_battery(c: &mut PremulWidgetCanvas, x: f32, top: f32, part: u8, charging: bool) {
    let y = top + HEIGHT / 2.0 - 5.5;
    c.fill_rr(x, y, 22.0, 11.0, 3.2, WHITE, 0.36);
    c.fill_rr(x + 23.0, y + 3.5, 1.8, 4.0, 0.9, WHITE, 0.5);
    let full = (22.0 * f32::from(part.min(100)) / 100.0).max(4.0);
    let light = if part <= 20 && !charging { 0xFF6961 } else { WHITE };
    c.fill_rr(x, y, full, 11.0, 3.2, light, 1.0);
    if charging {
        c.draw_text("\u{E945}", x, y - 2.0, 22.0, 15.0, FontFamilyKind::Symbol, 9.0, 1, AlignKind::Center, 0x1C1C1E, 1.0, false);
    }
}

fn draw_lines(c: &mut PremulWidgetCanvas, popup: &Popup, w: f32, h: f32) {
    c.fill_rr(0.0, 0.0, w, h, 11.0, 0x1E1E20, 0.985);
    let mut y = PAD;
    for (index, line) in popup.lines.iter().enumerate() {
        let tall = line_height(line);
        let Some(line) = line else {
            c.fill_rr(14.0, y + 4.0, w - 28.0, 1.0, 0.0, WHITE, 0.12);
            y += tall;
            continue;
        };
        if popup.hover == Some(index) {
            c.fill_rr(PAD, y, w - 2.0 * PAD, tall, 7.0, WHITE, 0.14);
        }
        let asks = popup.asked == Some(index);
        let said = if asks { format!("Click again: {}", line.text.trim_end_matches('…')) } else { line.text.clone() };
        let room = w - 36.0;
        c.draw_text(&said, 18.0, y, room, tall - 1.0, FontFamilyKind::Ui, 12.5, if asks { 2 } else { 1 }, AlignKind::Left, WHITE, 1.0, false);
        c.draw_text(line.keys, 18.0, y, room, tall - 1.0, FontFamilyKind::Ui, 11.5, 1, AlignKind::Right, 0xA8A8AD, 1.0, false);
        y += tall;
    }
}

// What the bar says

fn until_next_minute() -> u32 {
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (60 - u32::from(now.wSecond).min(59)) * 1000 - u32::from(now.wMilliseconds).min(999) + 60
}

/// The pieces of the clock and where each one stands. The digits of the seconds have places of
/// their own, because a 1 is narrower than a 0 and the clock would tremble.
fn clock_pieces(c: &mut PremulWidgetCanvas, clock: &str, right: f32) -> (Vec<(String, Span)>, f32) {
    let seconds = clock.matches(':').count() == 2;
    let cut = if seconds { clock.rfind(':').unwrap_or(0) + 1 } else { clock.len() };
    let (before, rest) = clock.split_at(cut);
    let mut texts = vec![(before.to_string(), c.text_width(before, 12.5, 2))];
    if seconds {
        let digit = (0..10).map(|digit| c.text_width(&digit.to_string(), 12.5, 2)).fold(0.0, f32::max);
        texts.extend(rest[..2].chars().map(|one| (one.to_string(), digit)));
        texts.push((rest[2..].to_string(), c.text_width(&rest[2..], 12.5, 2)));
    }
    let wide: f32 = texts.iter().map(|text| text.1).sum();
    let mut left = right - wide;
    let mut pieces = Vec::new();
    for (text, w) in texts {
        pieces.push((text, Span { left, right: left + w }));
        left += w;
    }
    (pieces, wide)
}

/// Where the two digits of the seconds are in the drawn bar, and how wide one is.
fn second_places(c: &mut PremulWidgetCanvas, clock: &str, span: Span, scale: f32, most: i32) -> Option<([i32; 2], i32)> {
    let (pieces, _) = clock_pieces(c, clock, span.right - CLOCK_PAD);
    let x = |index: usize| pieces.get(index).map(|piece| (piece.1.left * scale).round() as i32);
    let (first, second, end) = (x(1)?, x(2)?, x(3)?);
    let wide = (second - first).min(end - second);
    (wide > 0 && first >= 0 && end <= most).then_some(([first, second], wide))
}

/// Height of the bar in its own units.
pub fn units_tall(set: &TopBarSettings) -> f32 {
    room(set).1
}

/// The bar as it looks on a screen, for the preview in the app.
pub fn picture(wide: f32, scale: f32, set: &TopBarSettings, app: &str) -> Option<crate::imaging::Still> {
    let (w, h) = ((wide * scale).round() as i32, (room(set).1 * scale).round() as i32);
    let dib = WidgetDib::new(w, h)?;
    let mut canvas = PremulWidgetCanvas::new();
    canvas.begin(&dib, scale).then_some(())?;
    draw_bar(&mut canvas, wide, set, Some(app), &clock(set.date, set.seconds.then_some(None)), battery(), None);
    canvas.end();
    Some(crate::imaging::Still::new_premultiplied(w as u32, h as u32, dib.copy_bgra()))
}

/// "Tue Dec 30  11:42 PM", with seconds when asked. `Some(Some(4))` writes 44 as the seconds.
fn clock(date: bool, seconds: Option<Option<u16>>) -> String {
    let (mut day, mut time) = ([0u16; 40], [0u16; 40]);
    let form = match (crate::real_desk::counts_to_12(), seconds.is_some()) {
        (true, false) => w!("h:mm tt"),
        (true, true) => w!("h:mm:ss tt"),
        (false, false) => w!("HH:mm"),
        (false, true) => w!("HH:mm:ss"),
    };
    let mut now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    if let Some(Some(digit)) = seconds {
        // Sixty and more is not a time, so high digits stand at the end only.
        now.wSecond = digit;
    }
    let (d, t) = unsafe {
        (
            GetDateFormatEx(w!("en-US"), ENUM_DATE_FORMATS_FLAGS(0), Some(&now), w!("ddd MMM d"), Some(&mut day), PCWSTR::null()),
            GetTimeFormatEx(w!("en-US"), TIME_FORMAT_FLAGS(0), Some(&now), form, Some(&mut time)),
        )
    };
    let said = |text: &[u16], length: i32| String::from_utf16_lossy(&text[..(length - 1).max(0) as usize]);
    let mut time = said(&time, t);
    if let (Some(Some(digit)), Some(at)) = (seconds, time.rfind(':')) {
        time.replace_range(at + 1..at + 3, &format!("{digit}{digit}"));
    }
    if date { format!("{}   {time}", said(&day, d)) } else { time }
}

/// How full it is and whether it charges. None on a PC without a battery.
fn battery() -> Option<(u8, bool)> {
    let mut power = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut power) }.ok()?;
    let none = power.BatteryFlag & 128 != 0 || power.BatteryFlag == 255 || power.BatteryLifePercent > 100;
    (!none).then_some((power.BatteryLifePercent, power.ACLineStatus == 1))
}

// Windows of apps

enum Seen {
    App(Front),
    Desktop,
    Other,
}

fn class_of(window: HWND) -> String {
    let mut name = [0u16; 128];
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..length.max(0) as usize])
}

fn title_of(window: HWND) -> String {
    let mut title = [0u16; 256];
    let length = unsafe { GetWindowTextW(window, &mut title) };
    String::from_utf16_lossy(&title[..length.max(0) as usize])
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

pub(crate) fn program_of(process: u32) -> Option<String> {
    let mut path = vec![0u16; 2048];
    let mut length = path.len() as u32;
    unsafe {
        let handle = crate::OwnedHandle::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?)?;
        QueryFullProcessImageNameW(handle.get(), PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length).ok()?;
    }
    Some(String::from_utf16_lossy(&path[..length as usize]))
}

/// "Discord" for its program, as the file itself says.
pub(crate) fn described(program: &str) -> Option<String> {
    let path = to_wide(program);
    let path = PCWSTR(path.as_ptr());
    unsafe {
        let size = GetFileVersionInfoSizeW(path, None);
        if size == 0 || size > 1 << 20 {
            return None;
        }
        let mut data = vec![0u64; size as usize / 8 + 1];
        GetFileVersionInfoW(path, None, size, data.as_mut_ptr().cast()).ok()?;
        let ask = |what: &str| {
            let what = to_wide(what);
            let (mut place, mut length) = (std::ptr::null_mut::<c_void>(), 0u32);
            let found = VerQueryValueW(data.as_ptr().cast(), PCWSTR(what.as_ptr()), &mut place, &mut length);
            (found.as_bool() && !place.is_null() && length > 0).then_some((place, length as usize))
        };
        let (place, length) = ask("\\VarFileInfo\\Translation")?;
        if length < 4 {
            return None;
        }
        let language = std::slice::from_raw_parts(place.cast::<u16>(), 2);
        let what = format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", language[0], language[1]);
        let (place, length) = ask(&what)?;
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(place.cast::<u16>(), length));
        let text = text.split('\0').next().unwrap_or("").trim().to_string();
        (!text.is_empty()).then_some(text)
    }
}

fn seen_in_front(window: HWND) -> Seen {
    if window.0.is_null() {
        return Seen::Other;
    }
    let class = class_of(window);
    match class.as_str() {
        "Progman" | "WorkerW" => return Seen::Desktop,
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "XamlExplorerHostIslandWindow" | "Windows.UI.Core.CoreWindow"
        | "TopLevelWindowForOverflowXamlIsland" | "ForegroundStaging" | "MultitaskingViewFrame" | "TaskListThumbnailWnd"
        | "#32768" => return Seen::Other,
        name if name.starts_with("RutovaSearch") => return Seen::Other,
        _ => {}
    }
    let process = process_of(window);
    if process == unsafe { GetCurrentProcessId() } {
        return Seen::Other;
    }
    let name = if class == "ApplicationFrameWindow" {
        Some(title_of(window))
    } else {
        program_of(process).map(|program| match program.rsplit('\\').next() {
            Some(file) if file.eq_ignore_ascii_case("explorer.exe") => "Files".into(),
            Some(file) if file.to_lowercase().starts_with("rutova") => "Rutova".into(),
            file => described(&program).unwrap_or_else(|| file.unwrap_or("App").trim_end_matches(".exe").to_string()),
        })
    };
    match name.filter(|name| !name.trim().is_empty()) {
        Some(name) => Seen::App(Front { window: window.0 as isize, name }),
        None => Seen::Other,
    }
}

/// Windows with a title that the user can switch to, the last used first.
fn open_windows() -> Vec<(isize, String)> {
    unsafe extern "system" fn note(window: HWND, list: LPARAM) -> BOOL {
        let list = &mut *(list.0 as *mut Vec<(isize, String)>);
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        let owned = GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.0.is_null());
        let app = style & WS_EX_APPWINDOW.0 != 0;
        if !IsWindowVisible(window).as_bool() || (!app && (owned || style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0)) {
            return BOOL(1);
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut c_void, 4);
        let title = title_of(window);
        if cloaked == 0 && !title.trim().is_empty() && !matches!(class_of(window).as_str(), "Progman" | "WorkerW") {
            list.push((window.0 as isize, shorter(&title, 46)));
        }
        BOOL(i32::from(list.len() < 10))
    }
    let mut list: Vec<(isize, String)> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(note), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

// Doing it

#[derive(Clone, Copy)]
enum Doing {
    Act(Act),
    Zone(Zone),
}

fn keys(held: u8, key: u16) {
    let one = |key: VIRTUAL_KEY, up: bool| {
        let mut flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
        if matches!(key.0, 0x25..=0x28 | 0x5B) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() } } }
    };
    let held: Vec<VIRTUAL_KEY> =
        [(CTRL, VK_CONTROL), (SHIFT, VK_SHIFT), (WIN, VK_LWIN)].into_iter().filter(|(bit, _)| held & bit != 0).map(|(_, key)| key).collect();
    let mut all: Vec<INPUT> = held.iter().map(|key| one(*key, false)).collect();
    all.extend([one(VIRTUAL_KEY(key), false), one(VIRTUAL_KEY(key), true)]);
    all.extend(held.iter().rev().map(|key| one(*key, true)));
    unsafe { SendInput(&all, std::mem::size_of::<INPUT>() as i32) };
}

fn open(what: &str, with: &str) {
    let (what, with) = (to_wide(what), to_wide(with));
    unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(what.as_ptr()), PCWSTR(with.as_ptr()), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

fn open_rutova() {
    if let Some(app) = std::env::current_exe().ok().and_then(|own| Some(own.parent()?.join("Rutova.exe"))) {
        open(&app.to_string_lossy(), "");
    }
}

fn perform(doing: Doing, front: Option<Front>) {
    let act = match doing {
        Doing::Act(act) => act,
        Doing::Zone(zone) => {
            match zone {
                Zone::Battery => open("ms-settings:powersleep", ""),
                Zone::Network => open("ms-availablenetworks:", ""),
                Zone::Sound => open("ms-settings:sound", ""),
                Zone::Search => open_search(),
                Zone::Controls => keys(WIN, u16::from(b'A')),
                Zone::Clock => keys(WIN, u16::from(b'N')),
                Zone::Menu(_) => {}
            }
            return;
        }
    };
    let target = front.map(|front| HWND(front.window as *mut c_void)).filter(|window| unsafe { IsWindow(Some(*window)) }.as_bool());
    if act.needs_app() && target.is_none() && !matches!(act, Act::Keys(WIN, _)) {
        return;
    }
    unsafe {
        match act {
            Act::Keys(held, key) => {
                if let Some(window) = target.filter(|window| *window != GetForegroundWindow()) {
                    let _ = SetForegroundWindow(window);
                    std::thread::sleep(Duration::from_millis(60));
                }
                keys(held, key);
            }
            Act::Open(what) => open(what, ""),
            Act::Rutova => open_rutova(),
            Act::Taskbar => {}
            Act::TaskManager => open("taskmgr.exe", ""),
            Act::Sleep => {
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_millis(600));
                    let _ = SetSuspendState(false, false, false);
                });
            }
            Act::Restart => open("shutdown.exe", "/r /t 0"),
            Act::ShutDown => open("shutdown.exe", "/s /t 0"),
            Act::SignOut => open("shutdown.exe", "/l"),
            Act::Lock => open("rundll32.exe", "user32.dll,LockWorkStation"),
            Act::Hide => {
                let _ = ShowWindowAsync(target.unwrap_or_default(), SW_MINIMIZE);
            }
            Act::HideOthers => {
                for (window, _) in open_windows() {
                    let window = HWND(window as *mut c_void);
                    if Some(window) != target {
                        let _ = ShowWindowAsync(window, SW_MINIMIZE);
                    }
                }
            }
            Act::Quit => {
                let _ = PostMessageW(target, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            Act::Zoom => {
                let window = target.unwrap_or_default();
                let _ = ShowWindowAsync(window, if IsZoomed(window).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
            }
            Act::Front(window) => {
                let window = HWND(window as *mut c_void);
                if IsIconic(window).as_bool() {
                    let _ = ShowWindowAsync(window, SW_RESTORE);
                }
                let _ = SetForegroundWindow(window);
            }
        }
    }
}

fn open_search() {
    const WORD: &[u8] = b"open";
    let data = COPYDATASTRUCT { dwData: 0, cbData: WORD.len() as u32, lpData: WORD.as_ptr() as _ };
    let shown = unsafe {
        let panel = FindWindowW(w!("RutovaSearchPanel"), None).ok().filter(|window| !window.0.is_null());
        panel.is_some_and(|panel| {
            let mut answer = 0usize;
            let _ = AllowSetForegroundWindow(process_of(panel));
            let data = LPARAM(&data as *const COPYDATASTRUCT as isize);
            SendMessageTimeoutW(panel, WM_COPYDATA, WPARAM(0), data, SMTO_ABORTIFHUNG, 500, Some(&mut answer)).0 != 0
        })
    };
    if !shown {
        keys(WIN, u16::from(b'S'));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rutova_core::top_bar::SHAPES;

    fn drawn(wide: f32, set: &TopBarSettings, app: Option<&str>) -> (Vec<(Span, Zone)>, Vec<u8>) {
        let _com = crate::real_desk::Com::start();
        let mut canvas = PremulWidgetCanvas::new();
        let dib = WidgetDib::new(wide as i32, room(set).1 as i32).unwrap();
        assert!(canvas.begin(&dib, 1.0));
        let zones = draw_bar(&mut canvas, wide, set, app, "Tue Dec 30   11:42 PM", Some((80, true)), None);
        canvas.end();
        (zones, dib.copy_bgra())
    }

    #[test]
    fn nothing_in_the_bar_lies_over_something_else() {
        for wide in [500.0, 800.0, 1366.0, 1920.0, 3440.0] {
            let all = TopBarSettings::default();
            let sets = SHAPES.iter().flat_map(|shape| [false, true].map(|clock_middle| TopBarSettings { shape: shape.to_string(), clock_middle, ..all.clone() }));
            for (set, app) in sets.flat_map(|set| [(set.clone(), None), (set, Some("A rather long name of an app here"))]) {
                if set.clock_middle && wide < 1000.0 {
                    continue;
                }
                let (mut zones, _) = drawn(wide, &set, app);
                zones.sort_by(|a, b| a.0.left.total_cmp(&b.0.left));
                assert!(zones.windows(2).all(|two| two[0].0.right <= two[1].0.left + 0.01), "{wide}");
                assert!(zones[0].0.left >= 0.0 && zones[zones.len() - 1].0.right <= wide);
                assert!(zones.iter().any(|zone| zone.1 == Zone::Clock));
            }
        }
    }

    #[test]
    fn a_clear_bar_still_catches_the_mouse() {
        let clear = TopBarSettings { darkness: 0, ..Default::default() };
        let (_, pixels) = drawn(1366.0, &clear, Some("Notes"));
        assert!(pixels.chunks_exact(4).all(|point| point[3] > 0));
        assert!(pixels.chunks_exact(4).filter(|point| point[3] < 6).count() > 1366 * 14);
    }

    #[test]
    fn a_second_put_into_the_picture_looks_like_a_drawn_one() {
        let _com = crate::real_desk::Com::start();
        let mut c = PremulWidgetCanvas::new();
        for scale in [1.0f32, 1.25, 1.5] {
            let (w, h) = ((1000.0 * scale) as i32, (HEIGHT * scale) as i32);
            let text = |two: &str| format!("Wed Dec 30   2:00:{two} AM");
            let mut draw = |two: &str| {
                let dib = WidgetDib::new(w, h).unwrap();
                assert!(c.begin(&dib, scale));
                let zones = draw_bar(&mut c, 1000.0, &TopBarSettings::default(), Some("Notes"), &text(two), None, None);
                c.end();
                (dib, zones)
            };
            let (mut shown, zones) = draw("11");
            let (mut fours, mut sevens, whole) = (draw("44").0, draw("77").0, draw("47").0);
            let span = zones.iter().find(|zone| zone.1 == Zone::Clock).unwrap().0;
            let (places, wide) = second_places(&mut c, &text("11"), span, scale, w).unwrap();
            let (tens, ones) = (fours.columns(places[0], wide), sevens.columns(places[1], wide));
            shown.put_columns(places[0], wide, &tens);
            shown.put_columns(places[1], wide, &ones);
            let off = shown.copy_bgra().iter().zip(&whole.copy_bgra()).filter(|(a, b)| a.abs_diff(**b) > 40).count();
            assert!(off < 12, "{scale}: {off}");
        }
    }

    #[test]
    fn the_line_under_the_mouse_is_found() {
        let all = lines(Menu::App, Some("Notes"), &[]);
        assert_eq!(line_at(&all, PAD + 1.0), Some(0));
        assert_eq!(line_at(&all, PAD + 28.0 * 2.0 + 4.0), None);
        assert_eq!(line_at(&all, PAD + 28.0 * 2.0 + 10.0), Some(3));
        assert_eq!(line_at(&all, 500.0), None);
    }

    #[test]
    fn the_clock_waits_for_the_next_minute() {
        assert!((1..=60_060).contains(&until_next_minute()) && !clock(true, None).is_empty());
        let (plain, nines) = (clock(true, Some(None)), clock(true, Some(Some(9))));
        assert!(clock(false, None).len() < clock(true, None).len());
        assert!(nines.contains(":99") && plain.matches(':').count() == 2 && nines.len() == plain.len());
    }
}
