//! Moves windows of other apps to their places, and remembers where they were.

use crate::run;
use rutova_core::search::tiles::{
    cycles, full, may_start, pair, same_program, short_name, target_on, Area, Layout, Placed, Room, MOST_WINDOWS, TILES,
};
use rutova_core::{Error, Result};
use rutova_win::OwnedHandle;
use std::ffi::c_void;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromRect, MonitorFromWindow, HDC, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_CONTROL, VK_D, VK_F4, VK_LCONTROL, VK_LEFT,
    VK_LWIN, VK_MENU, VK_RIGHT, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetAncestor, GetClassNameW, GetForegroundWindow, GetPropW, GetWindow,
    GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow,
    IsIconic, IsWindow, IsWindowVisible, IsZoomed, RemovePropW, SendMessageTimeoutW, SetForegroundWindow, SetPropW,
    SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, ShowWindowAsync, GA_ROOT, GA_ROOTOWNER, GWL_EXSTYLE, GWL_STYLE,
    GW_OWNER, HWND_TOP, MONITORINFOF_PRIMARY, SET_WINDOW_POS_FLAGS, SHOW_WINDOW_CMD, SMTO_ABORTIFHUNG, SM_CXPADDEDBORDER,
    SM_CXSIZEFRAME, SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
    SWP_NOZORDER, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, WINDOWPLACEMENT, WM_NULL,
    WPF_ASYNCWINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_MAXIMIZEBOX, WS_THICKFRAME,
};

const WAIT: Duration = Duration::from_millis(500);
const MOST_REMEMBERED: usize = 64;

// ---- Errors ----

fn refused(error: &windows::core::Error) -> Error {
    match rutova_win::error::error_win32(error) {
        5 => Error::new("Windows does not let Rutova move this app."),
        1400 => Error::new("This window is no longer there."),
        _ => Error::new("Windows could not move this app."),
    }
}

fn nothing_in_front() -> Error {
    Error::new("No window is in front.")
}

fn wait_until(limit: Duration, done: impl Fn() -> bool) -> bool {
    let until = Instant::now() + limit;
    while !done() {
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

// ---- Displays ----

#[derive(Debug, Clone, Copy, PartialEq)]
struct Display {
    handle: isize,
    bounds: Area,
    work: Area,
    dpi: u32,
    main: bool,
}

fn area(r: RECT) -> Area {
    Area::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

fn rect(a: Area) -> RECT {
    RECT { left: a.x, top: a.y, right: a.right(), bottom: a.bottom() }
}

fn display(monitor: HMONITOR) -> Option<Display> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut other) = (96, 96);
    unsafe {
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut other);
    }
    Some(Display {
        handle: monitor.0 as isize,
        bounds: area(info.rcMonitor),
        work: area(info.rcWork),
        dpi,
        main: info.dwFlags & MONITORINFOF_PRIMARY != 0,
    })
}

unsafe extern "system" fn note_display(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
    (*(list.0 as *mut Vec<HMONITOR>)).push(monitor);
    BOOL(1)
}

/// From left to right.
fn displays() -> Vec<Display> {
    let mut all: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(note_display), LPARAM(&mut all as *mut Vec<HMONITOR> as isize));
    }
    let mut all: Vec<Display> = all.into_iter().filter_map(display).collect();
    all.sort_by_key(|d| (d.bounds.x, d.bounds.y));
    all
}

fn is_on_a_display(place: Area) -> bool {
    displays().iter().any(|d| {
        let (a, b) = (d.bounds, place);
        a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
    })
}

fn display_at(place: Area) -> Result<Display> {
    display(unsafe { MonitorFromRect(&rect(place), MONITOR_DEFAULTTONEAREST) })
        .ok_or_else(|| Error::new("No display was found."))
}

/// The gap in real pixels.
fn scaled(gap: u32, dpi: u32) -> i32 {
    ((gap.min(200) * dpi.min(960) + 48) / 96) as i32
}

// ---- Reading a window ----

fn handle(window: isize) -> HWND {
    HWND(window as *mut c_void)
}

/// How a window stands now.
#[derive(Debug, Clone, Copy)]
struct Look {
    raw: Area,
    seen: Area,
    big: bool,
    small: bool,
    normal: RECT,
    big_again: bool,
    style: u32,
}

impl Look {
    fn of(window: HWND) -> Result<Self> {
        let mut raw = RECT::default();
        let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        unsafe {
            GetWindowRect(window, &mut raw).map_err(|error| refused(&error))?;
            GetWindowPlacement(window, &mut placement).map_err(|error| refused(&error))?;
        }
        let mut seen = RECT::default();
        let place = &mut seen as *mut RECT as *mut c_void;
        let size = size_of::<RECT>() as u32;
        let known = unsafe { DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, place, size) }.is_ok();
        let known = known && seen.right > seen.left && seen.bottom > seen.top;
        Ok(Self {
            raw: area(raw),
            seen: area(if known { seen } else { raw }),
            big: unsafe { IsZoomed(window) }.as_bool(),
            small: unsafe { IsIconic(window) }.as_bool(),
            normal: placement.rcNormalPosition,
            big_again: placement.flags.contains(WPF_RESTORETOMAXIMIZED),
            style: unsafe { GetWindowLongPtrW(window, GWL_STYLE) } as u32,
        })
    }

    fn resizable(&self) -> bool {
        self.style & WS_THICKFRAME.0 != 0
    }

    fn can_be_big(&self) -> bool {
        self.style & WS_MAXIMIZEBOX.0 != 0
    }

    fn plain(&self) -> bool {
        !self.big && !self.small
    }

    /// What the eye would see of it in its normal state.
    fn normal_place(&self) -> Area {
        if self.plain() {
            return self.seen;
        }
        let mut place = area(self.normal);
        let Ok(display) = display_at(place) else { return place };
        place.x += display.work.x - display.bounds.x;
        place.y += display.work.y - display.bounds.y;
        let edge = hidden_edge(self.style, display.dpi);
        Area::new(place.x + edge, place.y, (place.w - 2 * edge).max(1), (place.h - edge).max(1))
    }

    fn display(&self, window: HWND) -> Result<Display> {
        if self.small {
            return display_at(self.normal_place());
        }
        display(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) })
            .ok_or_else(|| Error::new("No display was found."))
    }
}

/// Width of the border left, right and below that Windows draws with nothing in it.
fn hidden_edge(style: u32, dpi: u32) -> i32 {
    if style & WS_THICKFRAME.0 == 0 || style & WS_CAPTION.0 != WS_CAPTION.0 {
        return 0;
    }
    unsafe { GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) - 1 }.max(0)
}

// ---- Moving a window ----

/// A hanging app would hold us too.
fn answers(window: HWND) -> Result<()> {
    if !unsafe { IsWindow(Some(window)) }.as_bool() {
        return Err(Error::new("This window is no longer there."));
    }
    let hangs = || Error::new("This app does not answer right now.");
    if unsafe { IsHungAppWindow(window) }.as_bool() {
        return Err(hangs());
    }
    let wait = WAIT.as_millis() as u32;
    let done = unsafe { SendMessageTimeoutW(window, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, wait, None) };
    if done.0 != 0 {
        return Ok(());
    }
    let error = windows::core::Error::from_thread();
    Err(if rutova_win::error::error_win32(&error) == 5 { refused(&error) } else { hangs() })
}

fn set_raw(window: HWND, to: Area, more: SET_WINDOW_POS_FLAGS) -> Result<()> {
    let flags = SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS | more;
    unsafe { SetWindowPos(window, None, to.x, to.y, to.w, to.h, flags) }.map_err(|error| refused(&error))?;
    let until = Instant::now() + Duration::from_millis(300);
    let mut last = (Look::of(window)?.raw, Instant::now());
    let first = last.0;
    while last.0 != to && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
        let now = Look::of(window)?.raw;
        if now != last.0 {
            last = (now, Instant::now());
        } else if now != first && last.1.elapsed() > Duration::from_millis(60) {
            break;
        }
    }
    Ok(())
}

fn show(window: HWND, how: SHOW_WINDOW_CMD, done: impl Fn() -> bool) -> Result<()> {
    if !unsafe { ShowWindowAsync(window, how) }.as_bool() {
        return Err(refused(&windows::core::Error::from_thread()));
    }
    if wait_until(WAIT, done) {
        Ok(())
    } else {
        Err(Error::new("This app does not let itself be changed."))
    }
}

fn is_big(window: HWND) -> bool {
    unsafe { IsZoomed(window) }.as_bool()
}

fn is_small(window: HWND) -> bool {
    unsafe { IsIconic(window) }.as_bool()
}

fn make_big(window: HWND) -> Result<()> {
    show(window, SW_MAXIMIZE, || is_big(window))
}

fn set_normal(window: HWND, normal: RECT, how: SHOW_WINDOW_CMD, big_again: bool) -> Result<()> {
    let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(window, &mut placement) }.map_err(|error| refused(&error))?;
    placement.flags = WPF_ASYNCWINDOWPLACEMENT;
    if big_again {
        placement.flags |= WPF_RESTORETOMAXIMIZED;
    }
    placement.showCmd = how.0 as u32;
    placement.rcNormalPosition = normal;
    unsafe { SetWindowPlacement(window, &placement) }.map_err(|error| refused(&error))
}

/// A big or small window becomes a normal one, right at its new place.
fn make_normal(window: HWND, look: &Look, wanted: Area) -> Result<()> {
    let display = display_at(wanted)?;
    let edge = hidden_edge(look.style, display.dpi);
    let raw = Area::new(
        wanted.x - edge - (display.work.x - display.bounds.x),
        wanted.y - (display.work.y - display.bounds.y),
        wanted.w + 2 * edge,
        wanted.h + edge,
    );
    set_normal(window, rect(raw), SW_SHOWNOACTIVATE, false)?;
    if wait_until(WAIT, || !is_big(window) && !is_small(window)) {
        Ok(())
    } else {
        Err(Error::new("This app does not let itself be changed."))
    }
}

/// Puts the window so that what the eye sees is at `wanted`.
fn put(window: HWND, wanted: Area, room: Area) -> Result<()> {
    answers(window)?;
    let look = Look::of(window)?;
    if !look.plain() {
        make_normal(window, &look, wanted)?;
    }
    let dpi = || unsafe { GetDpiForWindow(window) };
    let first_dpi = dpi();
    let (mut last, mut sure) = (None, false);
    for _ in 0..6 {
        let now = Look::of(window)?;
        if now.seen == wanted {
            if sure || dpi() == first_dpi {
                return Ok(());
            }
            sure = true;
            std::thread::sleep(Duration::from_millis(60));
            continue;
        }
        let size = (now.seen.w, now.seen.h);
        if last == Some(size) && size != (wanted.w, wanted.h) {
            break;
        }
        last = Some(size);
        let raw = Area {
            x: wanted.x - (now.seen.x - now.raw.x),
            y: wanted.y - (now.seen.y - now.raw.y),
            w: wanted.w + now.raw.w - now.seen.w,
            h: wanted.h + now.raw.h - now.seen.h,
        };
        set_raw(window, raw, SET_WINDOW_POS_FLAGS(0))?;
    }
    let now = Look::of(window)?;
    let place = Area { x: wanted.x, y: wanted.y, ..now.seen }.inside(room);
    if (place.x, place.y) != (now.seen.x, now.seen.y) {
        let raw = Area { x: now.raw.x + place.x - now.seen.x, y: now.raw.y + place.y - now.seen.y, ..now.raw };
        set_raw(window, raw, SWP_NOSIZE)?;
    }
    let now = Look::of(window)?.seen;
    if (now.x - place.x).abs() > 2 || (now.y - place.y).abs() > 2 {
        return Err(Error::new("This app does not let itself be moved."));
    }
    Ok(())
}

// ---- Which windows ----

/// What decides if a window may be moved.
#[derive(Debug, Clone, Default)]
struct Facts {
    window: isize,
    process: u32,
    program: String,
    class: String,
    visible: bool,
    owned: bool,
    tool: bool,
    cloaked: bool,
}

const FRAME_HOST: &str = "applicationframehost.exe";

fn file_name(program: &str) -> String {
    program.rsplit('\\').next().unwrap_or(program).to_lowercase()
}

/// Not the desktop, the taskbar, Start, Rutova itself or things nobody sees.
fn may_move(facts: &Facts, own_process: u32) -> bool {
    let name = file_name(&facts.program);
    let shell = match name.as_str() {
        "explorer.exe" => !["CabinetWClass", "ExploreWClass"].contains(&facts.class.as_str()),
        "searchhost.exe" | "startmenuexperiencehost.exe" | "shellexperiencehost.exe" | "shellhost.exe"
        | "textinputhost.exe" | "lockapp.exe" | "logonui.exe" | "sihost.exe" | "dwm.exe" => true,
        _ => facts.class == "Windows.UI.Core.CoreWindow",
    };
    let old_shell = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&facts.class.as_str());
    facts.visible
        && !facts.tool
        && !facts.cloaked
        && facts.process != own_process
        && (own_process == 0 || !name.starts_with("rutova"))
        && !shell
        && !old_shell
}

fn class_of(window: HWND) -> String {
    let mut name = [0u16; 128];
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..length.max(0) as usize])
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0u32;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

fn open_process(process: u32) -> Option<OwnedHandle> {
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) }.ok().and_then(OwnedHandle::new)
}

fn program_of(process: u32) -> Option<String> {
    let mut path = vec![0u16; 4096];
    let mut length = path.len() as u32;
    let process = open_process(process)?;
    unsafe { QueryFullProcessImageNameW(process.get(), PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length) }
        .ok()?;
    Some(String::from_utf16_lossy(&path[..length as usize]))
}

fn facts(window: HWND) -> Option<Facts> {
    if window.is_invalid() || !unsafe { IsWindow(Some(window)) }.as_bool() {
        return None;
    }
    let process = process_of(window);
    let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32;
    let mut cloaked = 0u32;
    let place = &mut cloaked as *mut u32 as *mut c_void;
    let known = unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, place, 4) }.is_ok();
    let app = style & WS_EX_APPWINDOW.0 != 0;
    Some(Facts {
        window: window.0 as isize,
        process,
        program: program_of(process).unwrap_or_default(),
        class: class_of(window),
        visible: unsafe { IsWindowVisible(window) }.as_bool(),
        owned: !app && unsafe { GetWindow(window, GW_OWNER) }.is_ok_and(|owner| !owner.is_invalid()),
        tool: style & WS_EX_TOOLWINDOW.0 != 0 || (style & WS_EX_NOACTIVATE.0 != 0 && !app),
        cloaked: known && cloaked != 0,
    })
}

unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    (*(list.0 as *mut Vec<HWND>)).push(window);
    BOOL(1)
}

/// The window a command is for:
fn subject(front: isize, own_process: u32) -> Result<HWND> {
    let front = handle(front);
    if front.is_invalid() {
        return Err(nothing_in_front());
    }
    [GA_ROOT, GA_ROOTOWNER]
        .into_iter()
        .filter_map(|which| facts(unsafe { GetAncestor(front, which) }))
        .find(|facts| may_move(facts, own_process))
        .map(|facts| handle(facts.window))
        .ok_or_else(nothing_in_front)
}

/// The id of the Store app inside its shared frame.
fn framed_app(frame: &Facts) -> Option<String> {
    let mut children: Vec<HWND> = Vec::new();
    unsafe {
        let list = LPARAM(&mut children as *mut Vec<HWND> as isize);
        let _ = EnumChildWindows(Some(handle(frame.window)), Some(collect), list);
    }
    let process = children.into_iter().map(process_of).find(|process| *process != 0 && *process != frame.process)?;
    let process = open_process(process)?;
    let mut name = [0u16; 260];
    let mut length = name.len() as u32;
    let status = unsafe { GetApplicationUserModelId(process.get(), &mut length, Some(PWSTR(name.as_mut_ptr()))) };
    status.is_ok().then(|| rutova_win::strings::from_buffer(&name))
}

struct Open {
    window: isize,
    app: String,
    title: String,
}

/// Normal app windows of this Windows desktop, the front one first.
fn open_windows(own_process: u32) -> Vec<Open> {
    let mut windows: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut windows as *mut Vec<HWND> as isize));
        windows.retain(|window| IsWindowVisible(*window).as_bool());
    }
    let known = windows.into_iter().filter_map(facts).filter(|facts| may_move(facts, own_process) && !facts.owned);
    known
        .filter_map(|facts| {
            let mut title = [0u16; 512];
            let length = unsafe { GetWindowTextW(handle(facts.window), &mut title) };
            let framed = file_name(&facts.program) == FRAME_HOST;
            let app = if framed { framed_app(&facts)? } else { facts.program };
            let title = String::from_utf16_lossy(&title[..length.max(0) as usize]);
            (!app.is_empty() && !title.trim().is_empty()).then_some(Open { window: facts.window, app, title })
        })
        .collect()
}

// ---- Full screen ----
// The window loses its title bar and covers the display. What it was before is kept on the window
// itself, so it comes back even when Rutova was started again in between.

const OLD_STYLE: PCWSTR = w!("RutovaFullScreenStyle");
const OLD_CORNER: PCWSTR = w!("RutovaFullScreenCorner");
const OLD_SIZE: PCWSTR = w!("RutovaFullScreenSize");
const OLD_BIG: PCWSTR = w!("RutovaFullScreenBig");
const BARS: u32 = WS_CAPTION.0 | WS_THICKFRAME.0;

fn two(a: i32, b: i32) -> isize {
    ((i64::from(a) << 32) | i64::from(b as u32)) as isize
}

fn apart(both: isize) -> (i32, i32) {
    ((both as i64 >> 32) as i32, both as i64 as i32)
}

fn kept(window: HWND, name: PCWSTR) -> isize {
    unsafe { GetPropW(window, name) }.0 as isize
}

fn forget_full(window: HWND) {
    for name in [OLD_STYLE, OLD_CORNER, OLD_SIZE, OLD_BIG] {
        unsafe {
            let _ = RemovePropW(window, name);
        }
    }
}

/// Rutova itself made this window full screen.
pub fn is_full(window: HWND) -> bool {
    let old = kept(window, OLD_STYLE) as u32 & BARS;
    old != 0 && unsafe { GetWindowLongPtrW(window, GWL_STYLE) } as u32 & BARS != old
}

fn set_style(window: HWND, style: u32) -> Result<()> {
    unsafe { SetWindowLongPtrW(window, GWL_STYLE, style as i32 as isize) };
    let now = unsafe { GetWindowLongPtrW(window, GWL_STYLE) } as u32;
    if now & BARS == style & BARS {
        return Ok(());
    }
    Err(Error::new("This app does not let itself be changed."))
}

fn enter_full(window: HWND) -> Result<()> {
    answers(window)?;
    forget_full(window);
    let look = Look::of(window)?;
    let display = look.display(window)?;
    if look.style & BARS == 0 {
        let covers = look.raw == display.bounds;
        return Err(Error::new(if covers { "This app is already in full screen." } else { "This window has no full screen." }));
    }
    let old = if look.big { area(look.normal) } else { look.raw };
    let keep = [
        (OLD_STYLE, look.style as isize),
        (OLD_CORNER, two(old.x, old.y)),
        (OLD_SIZE, two(old.w, old.h)),
        (OLD_BIG, isize::from(look.big)),
    ];
    for (name, value) in keep {
        unsafe { SetPropW(window, name, Some(HANDLE(value as *mut c_void))) }.map_err(|error| refused(&error))?;
    }
    let done = (|| {
        if look.big {
            make_normal(window, &look, look.normal_place())?;
        }
        set_style(window, unsafe { GetWindowLongPtrW(window, GWL_STYLE) } as u32 & !BARS)?;
        set_raw(window, display.bounds, SWP_FRAMECHANGED)?;
        if Look::of(window)?.raw != display.bounds {
            set_raw(window, display.bounds, SWP_FRAMECHANGED)?;
        }
        if Look::of(window)?.raw == display.bounds {
            Ok(())
        } else {
            Err(Error::new("This app cannot fill the display."))
        }
    })();
    if done.is_err() {
        let _ = leave_full(window);
    }
    done
}

fn leave_full(window: HWND) -> Result<()> {
    answers(window)?;
    let old = kept(window, OLD_STYLE) as u32 & BARS;
    let ((x, y), (w, h)) = (apart(kept(window, OLD_CORNER)), apart(kept(window, OLD_SIZE)));
    let (place, big) = (Area::new(x, y, w, h), kept(window, OLD_BIG) != 0);
    set_style(window, unsafe { GetWindowLongPtrW(window, GWL_STYLE) } as u32 | old)?;
    if big {
        let now = Look::of(window)?.raw;
        set_raw(window, now, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE)?;
        set_normal(window, rect(place), SW_SHOWNOACTIVATE, false)?;
        make_big(window)?;
    } else {
        let place = if is_on_a_display(place) { place } else { place.inside(display_at(place)?.work) };
        for _ in 0..3 {
            set_raw(window, place, SWP_FRAMECHANGED)?;
            if Look::of(window)?.raw == place {
                break;
            }
        }
    }
    forget_full(window);
    Ok(())
}

// ---- Keys and other windows ----

/// Windows' own keys for its desktops, held together with Ctrl and Win.
fn desktop_key(id: &str) -> Option<VIRTUAL_KEY> {
    Some(match id {
        "win:next-desktop" => VK_RIGHT,
        "win:previous-desktop" => VK_LEFT,
        "win:new-desktop" => VK_D,
        "win:close-desktop" => VK_F4,
        _ => return None,
    })
}

/// The presses, first down then up again in the other order.
fn chord(which: VIRTUAL_KEY) -> Vec<(VIRTUAL_KEY, bool)> {
    let keys = [VK_LCONTROL, VK_LWIN, which];
    keys.iter().map(|key| (*key, false)).chain(keys.iter().rev().map(|key| (*key, true))).collect()
}

fn press_with_ctrl_win(which: VIRTUAL_KEY) -> Result<()> {
    let held = || {
        let keys = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN];
        keys.into_iter().any(|key| unsafe { GetAsyncKeyState(key.0 as i32) < 0 })
    };
    if !wait_until(Duration::from_millis(800), || !held()) {
        return Err(Error::new("Let go of the keys and try again."));
    }
    let input = |(key, up): (VIRTUAL_KEY, bool)| {
        let mut flags = KEYBD_EVENT_FLAGS(0);
        if [VK_LEFT, VK_RIGHT, VK_LWIN].contains(&key) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if up {
            flags |= KEYEVENTF_KEYUP;
        }
        let scan = unsafe { MapVirtualKeyW(key.0 as u32, MAPVK_VK_TO_VSC) } as u16;
        let ki = KEYBDINPUT { wVk: key, wScan: scan, dwFlags: flags, ..Default::default() };
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
    };
    let keys: Vec<INPUT> = chord(which).into_iter().map(input).collect();
    if unsafe { SendInput(&keys, size_of::<INPUT>() as i32) } as usize == keys.len() {
        Ok(())
    } else {
        Err(Error::new("Windows did not take the keys."))
    }
}

fn bring_front(window: HWND) -> Result<()> {
    if is_small(window) {
        show(window, SW_RESTORE, || !is_small(window))?;
    }
    unsafe {
        let _ = SetForegroundWindow(window);
    }
    if wait_until(WAIT, || unsafe { GetForegroundWindow() } == window) {
        Ok(())
    } else {
        Err(Error::new("The window did not come to the front."))
    }
}

/// The window after or before `now`.
fn neighbour(mut all: Vec<isize>, now: isize, forward: bool) -> Option<isize> {
    all.sort_unstable();
    all.dedup();
    let at = all.iter().position(|window| *window == now)?;
    let next = if forward { at + 1 } else { at + all.len() - 1 } % all.len();
    (next != at).then(|| all[next])
}

fn other_window(window: HWND, forward: bool, own_process: u32) -> Result<()> {
    let all = open_windows(own_process);
    let alone = || Error::new("This app has no other window.");
    let now = all.iter().find(|open| open.window == window.0 as isize).ok_or_else(alone)?;
    let same = all.iter().filter(|open| same_program(&open.app, &now.app)).map(|open| open.window).collect();
    bring_front(handle(neighbour(same, now.window, forward).ok_or_else(alone)?))
}

// ---- The mover ----

/// Where a window was before Rutova moved it.
#[derive(Debug, Clone, Copy)]
struct Before {
    place: Area,
    normal: RECT,
    big: bool,
}

impl Before {
    fn of(look: &Look) -> Self {
        Self { place: look.normal_place(), normal: look.normal, big: look.big }
    }
}

#[derive(Debug, Clone)]
struct Kept {
    window: isize,
    process: u32,
    class: String,
    id: String,
    step: u32,
    place: Area,
    big: bool,
    before: Before,
}

impl Kept {
    fn is_there(&self) -> bool {
        let window = handle(self.window);
        unsafe { IsWindow(Some(window)) }.as_bool() && process_of(window) == self.process && class_of(window) == self.class
    }
}

/// Moves windows, and remembers where they were for Restore.
#[derive(Default)]
pub struct Mover {
    kept: Mutex<Vec<Kept>>,
}

impl Mover {
    fn kept(&self) -> MutexGuard<'_, Vec<Kept>> {
        self.kept.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Runs a command that starts with `win:`, `size:` or `layout:`.
    pub fn run(&self, id: &str, front: isize, gap: u32, room: &Room) -> Result<()> {
        let own = unsafe { GetCurrentProcessId() };
        if let Some(key) = desktop_key(id) {
            return press_with_ctrl_win(key);
        }
        if id.starts_with("layout:") {
            let layout = room.layout(id).ok_or_else(|| Error::new("This layout is no longer there."))?;
            return self.arrange(layout, own, true);
        }
        if room.size(id).is_none() && !TILES.iter().any(|tile| tile.0 == id) {
            return Err(Error::new("This window command is not known."));
        }
        let window = subject(front, own)?;
        match id {
            "win:next-window" => other_window(window, true, own),
            "win:previous-window" => other_window(window, false, own),
            _ => self.act(window, id, gap, room),
        }
    }

    fn act(&self, window: HWND, id: &str, gap: u32, room: &Room) -> Result<()> {
        let mut kept = self.kept();
        kept.retain(Kept::is_there);
        answers(window)?;
        match id {
            "win:minimize" => return show(window, SW_MINIMIZE, || is_small(window)),
            "win:full-screen" if is_full(window) => return leave_full(window),
            "win:full-screen" => return enter_full(window),
            _ => {}
        }
        if is_full(window) {
            leave_full(window)?;
            if id == "win:restore" {
                return Ok(());
            }
        }
        let look = Look::of(window)?;
        let at = kept.iter().position(|old| old.window == window.0 as isize);
        if id == "win:restore" {
            return match at.map(|at| kept.remove(at)) {
                Some(old) => bring_back(window, &old.before),
                None if !look.plain() => show(window, SW_RESTORE, || !(is_small(window) || is_big(window) && look.big)),
                None => Err(Error::new("This window has no earlier place.")),
            };
        }
        let old = at.map(|at| kept.remove(at)).filter(|old| old.place == look.seen && old.big == look.big);
        let before = old.as_ref().map_or_else(|| Before::of(&look), |old| old.before);
        let same = old.as_ref().filter(|old| old.id == id);
        let step = same.filter(|_| cycles(id)).map_or(0, |old| (old.step + 1) % 3);
        let done = match id {
            "win:next-display" | "win:previous-display" => {
                let last = old.as_ref().map(|old| (old.id.as_str(), old.step));
                other_display(window, &look, id == "win:next-display", gap, room, last)
            }
            _ => place(window, &look, id, gap, room, step),
        };
        let (id, step) = match &old {
            Some(old) if id.ends_with("-display") => (old.id.clone(), old.step),
            _ => (id.to_string(), step),
        };
        if done.is_ok() || old.is_some() {
            remember(&mut kept, window, id, step, before);
        }
        done
    }

    /// The open windows, for a layout.
    pub fn snapshot(&self) -> Result<Vec<Placed>> {
        snapshot(unsafe { GetCurrentProcessId() })
    }

    /// Puts windows where a layout has them.
    fn arrange(&self, layout: &Layout, own_process: u32, focus: bool) -> Result<()> {
        let wanted = &layout.windows[..layout.windows.len().min(MOST_WINDOWS)];
        let mut found: Vec<Option<isize>> = vec![None; wanted.len()];
        let mut trouble: Vec<String> = Vec::new();
        let mut put_there = |found: &[Option<isize>], new: &[usize]| {
            for at in new {
                let Some(window) = found[*at] else { continue };
                if let Err(error) = self.settle(handle(window), &wanted[*at], &layout.id) {
                    trouble.push(format!("{}: {}", short_name(&wanted[*at].app), error.message()));
                }
            }
        };
        let open = open_windows(own_process);
        let list: Vec<(String, String)> = open.iter().map(|o| (o.app.clone(), o.title.clone())).collect();
        for (at, fit) in pair(wanted, &list).into_iter().enumerate() {
            found[at] = fit.map(|fit| open[fit].window);
        }
        put_there(&found, &(0..wanted.len()).collect::<Vec<_>>());

        let mut started: Vec<&str> = Vec::new();
        for want in wanted {
            let known = open.iter().any(|open| same_program(&open.app, &want.app));
            if known || started.iter().any(|app| same_program(app, &want.app)) || !may_start(&want.app) {
                continue;
            }
            if Path::new(&want.app).is_file() && run::open_with(&want.app, None).is_ok() {
                started.push(&want.app);
            }
        }
        let ours = |at: usize| started.iter().any(|app| same_program(app, &wanted[at].app));
        let until = Instant::now() + Duration::from_secs(10);
        let mut seen: Vec<(isize, Instant)> = Vec::new();
        while !started.is_empty() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(150));
            for window in found.iter_mut().filter(|window| window.is_some_and(|w| !is_window(w))) {
                *window = None;
            }
            let missing: Vec<usize> = (0..wanted.len()).filter(|at| found[*at].is_none() && ours(*at)).collect();
            if missing.is_empty() {
                break;
            }
            let mut fresh = open_windows(own_process);
            fresh.retain(|open| !found.contains(&Some(open.window)));
            for open in &fresh {
                if !seen.iter().any(|(window, _)| *window == open.window) {
                    seen.push((open.window, Instant::now()));
                }
            }
            let old = |window: isize| seen.iter().any(|(w, since)| *w == window && since.elapsed() > Duration::from_millis(700));
            fresh.retain(|open| old(open.window));
            let list: Vec<(String, String)> = fresh.iter().map(|o| (o.app.clone(), o.title.clone())).collect();
            let want: Vec<Placed> = missing.iter().map(|at| wanted[*at].clone()).collect();
            let mut new = Vec::new();
            for (at, fit) in missing.iter().zip(pair(&want, &list)) {
                if let Some(fit) = fit {
                    found[*at] = Some(fresh[fit].window);
                    new.push(*at);
                }
            }
            put_there(&found, &new);
        }
        if focus {
            let last = (0..wanted.len()).rev().filter(|at| !wanted[*at].minimized).find_map(|at| found[at]);
            if let Some(window) = last.filter(|window| is_window(*window)) {
                let _ = bring_front(handle(window));
            }
        }
        let mut missing: Vec<String> = Vec::new();
        for name in (0..wanted.len()).filter(|at| found[*at].is_none()).map(|at| short_name(&wanted[at].app)) {
            if !missing.contains(&name) {
                missing.push(name);
            }
        }
        if !missing.is_empty() {
            return Err(Error::new(format!("Not all windows are open: {}.", missing.join(", "))));
        }
        trouble.into_iter().next().map_or(Ok(()), |text| Err(Error::new(text)))
    }

    /// Puts one window of a layout in its place.
    fn settle(&self, window: HWND, want: &Placed, id: &str) -> Result<()> {
        let mut kept = self.kept();
        kept.retain(Kept::is_there);
        answers(window)?;
        if is_full(window) {
            leave_full(window)?;
        }
        let look = Look::of(window)?;
        let before = match kept.iter().position(|old| old.window == window.0 as isize).map(|at| kept.remove(at)) {
            Some(old) if old.place == look.seen && old.big == look.big => old.before,
            _ => Before::of(&look),
        };
        let displays = displays();
        let same = displays.len() == want.displays as usize;
        let display = displays.get(want.display as usize).filter(|_| same).or_else(|| displays.iter().find(|d| d.main));
        let work = display.ok_or_else(|| Error::new("No display was found."))?.work;
        let mut wanted = work.part(want.area);
        if !look.resizable() {
            let own = look.normal_place();
            wanted = Area { x: wanted.x, y: wanted.y, w: own.w, h: own.h }.inside(work);
        }
        let big = want.maximized && look.can_be_big();
        let there = look.big && !look.small && big && display_at(look.seen)?.work == work;
        if !there && !(look.small && want.minimized) {
            put(window, wanted, work)?;
            if big {
                make_big(window)?;
            }
        }
        if want.minimized && !look.small {
            show(window, SW_SHOWMINNOACTIVE, || is_small(window))?;
        }
        if !want.minimized {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
            unsafe {
                let _ = SetWindowPos(window, Some(HWND_TOP), 0, 0, 0, 0, flags);
            }
        }
        remember(&mut kept, window, id.into(), 0, before);
        Ok(())
    }
}

fn is_window(window: isize) -> bool {
    unsafe { IsWindow(Some(handle(window))) }.as_bool()
}

fn remember(kept: &mut Vec<Kept>, window: HWND, id: String, step: u32, before: Before) {
    let Ok(look) = Look::of(window) else { return };
    if kept.len() >= MOST_REMEMBERED {
        kept.remove(0);
    }
    kept.push(Kept {
        window: window.0 as isize,
        process: process_of(window),
        class: class_of(window),
        id,
        step,
        place: look.seen,
        big: look.big,
        before,
    });
}

fn bring_back(window: HWND, before: &Before) -> Result<()> {
    let work = display_at(before.place)?.work;
    if !is_on_a_display(before.place) {
        put(window, before.place.inside(work), work)?;
        return if before.big { make_big(window) } else { Ok(()) };
    }
    if before.big {
        if !is_big(window) {
            set_normal(window, before.normal, SW_SHOWNOACTIVATE, false)?;
        }
        return make_big(window);
    }
    put(window, before.place, before.place)
}

fn place(window: HWND, look: &Look, id: &str, gap: u32, room: &Room, step: u32) -> Result<()> {
    let display = look.display(window)?;
    let (work, gap) = (display.work, scaled(gap, display.dpi));
    let whole = full(work, gap);
    if look.big && matches!(id, "win:larger" | "win:maximize-width" | "win:maximize-height") {
        return Ok(());
    }
    if id == "win:maximize" && gap == 0 && look.can_be_big() {
        return if look.big { Ok(()) } else { make_big(window) };
    }
    let start = if look.big && id == "win:smaller" { look.seen } else { look.normal_place() };
    let mut wanted = match room.size(id) {
        Some(size) => size.area(work, gap),
        None => target_on(id, start, work, gap, step, display.dpi)
            .ok_or_else(|| Error::new("This window command is not known."))?,
    };
    if !look.resizable() {
        if matches!(id, "win:larger" | "win:smaller") {
            return Err(Error::new("This window has a fixed size."));
        }
        wanted = Area { w: start.w, h: start.h, ..wanted }.centred(wanted).inside(whole);
        if id.starts_with("win:move-") {
            wanted = target_on(id, start, work, gap, step, display.dpi).unwrap_or(wanted);
            (wanted.w, wanted.h) = (start.w, start.h);
        }
    }
    put(window, wanted, whole)
}

/// Whether a command puts every window at the same place.
fn is_fixed(id: &str, room: &Room) -> bool {
    let work = Area::new(0, 0, 1000, 800);
    let from = |place| target_on(id, place, work, 0, 0, 96);
    let (one, two) = (from(Area::new(0, 0, 300, 300)), from(Area::new(90, 90, 500, 450)));
    room.size(id).is_some() || (one.is_some() && one == two)
}

fn other_display(
    window: HWND,
    look: &Look,
    forward: bool,
    gap: u32,
    room: &Room,
    last: Option<(&str, u32)>,
) -> Result<()> {
    let all = displays();
    if all.len() < 2 {
        return Err(Error::new("There is only one display."));
    }
    let now = look.display(window)?;
    let at = all.iter().position(|d| d.handle == now.handle).unwrap_or(0);
    let to = all[if forward { at + 1 } else { at + all.len() - 1 } % all.len()];
    let (start, scaled_gap) = (look.normal_place(), scaled(gap, to.dpi));
    let whole = full(to.work, scaled_gap);
    let mut wanted = start.carried(now.work, to.work);
    if !look.resizable() {
        wanted = Area { w: start.w, h: start.h, ..wanted }.centred(wanted).inside(to.work);
    } else if let Some((id, step)) = last.filter(|(id, _)| !look.big && is_fixed(id, room)) {
        let tile = target_on(id, start, to.work, scaled_gap, step, to.dpi);
        wanted = room.size(id).map(|size| size.area(to.work, scaled_gap)).or(tile).unwrap_or(wanted);
        return put(window, wanted, whole);
    }
    put(window, wanted, to.work)?;
    if look.big {
        make_big(window)?;
    }
    Ok(())
}

fn snapshot(own_process: u32) -> Result<Vec<Placed>> {
    let displays = displays();
    let mut out: Vec<Placed> = open_windows(own_process)
        .into_iter()
        .take(MOST_WINDOWS)
        .filter_map(|open| {
            let window = handle(open.window);
            let look = Look::of(window).ok()?;
            let display = look.display(window).ok()?;
            Some(Placed {
                app: open.app,
                title: open.title,
                display: displays.iter().position(|d| d.handle == display.handle)? as u32,
                displays: displays.len() as u32,
                area: look.normal_place().share(display.work),
                maximized: look.big || (look.small && look.big_again),
                minimized: look.small,
            })
        })
        .collect();
    if out.is_empty() {
        return Err(Error::new("No windows are open."));
    }
    out.reverse();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rutova_core::search::tiles::{Anchor, Part, Size};
    use std::sync::mpsc::{channel, Sender};
    use std::thread::JoinHandle;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{COLORREF, LRESULT};
    use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostMessageW, PostQuitMessage,
        RegisterClassW, SetLayeredWindowAttributes, ShowWindow, HWND_BOTTOM, LWA_ALPHA, MINMAXINFO, MSG, WINDOW_STYLE,
        WM_APP, WM_CLOSE, WM_DESTROY, WM_GETMINMAXINFO, WNDCLASSW, WS_EX_LAYERED, WS_EX_TRANSPARENT, WS_OVERLAPPEDWINDOW,
        WS_POPUP,
    };

    fn window(class: &str, program: &str) -> Facts {
        Facts { window: 1, process: 10, program: program.into(), class: class.into(), visible: true, ..Default::default() }
    }

    #[test]
    fn tiles_only_touch_normal_windows() {
        let normal = window("Notepad", "C:\\x\\Notepad.exe");
        assert!(may_move(&normal, 99) && may_move(&window("CabinetWClass", "C:\\Windows\\explorer.exe"), 99));
        assert!(may_move(&Facts { owned: true, ..normal.clone() }, 99));
        assert!(may_move(&window("x", ""), 99));
        let odd = [
            window("Shell_TrayWnd", "C:\\Windows\\explorer.exe"),
            window("Progman", "C:\\Windows\\explorer.exe"),
            window("WorkerW", ""),
            window("x", "C:\\Windows\\SystemApps\\StartMenuExperienceHost.exe"),
            window("x", "C:\\Rutova\\Rutova.Search.exe"),
            window("Windows.UI.Core.CoreWindow", "C:\\x.exe"),
            Facts { visible: false, ..normal.clone() },
            Facts { tool: true, ..normal.clone() },
            Facts { cloaked: true, ..normal.clone() },
            Facts { process: 99, ..normal },
        ];
        for facts in odd {
            assert!(!may_move(&facts, 99), "{facts:?}");
        }
        let mover = Mover::default();
        for id in ["win:left-half", "win:restore", "win:next-window", "win:minimize"] {
            assert_eq!(mover.run(id, 0, 0, &Room::default()).unwrap_err().message(), "No window is in front.");
        }
        for id in ["win:nothing", "size:1", "layout:1", ""] {
            assert!(mover.run(id, 0, 0, &Room::default()).is_err());
        }
    }

    #[test]
    fn tiles_numbers_and_keys() {
        for (a, b) in [(0, 0), (-1920, 5), (7, -1), (i32::MIN, i32::MAX)] {
            assert_eq!(apart(two(a, b)), (a, b));
        }
        assert_eq!([scaled(0, 144), scaled(8, 96), scaled(8, 144), scaled(5, 120)], [0, 8, 12, 6]);
        assert_eq!(neighbour(vec![30, 10, 20], 30, true), Some(10));
        assert_eq!(neighbour(vec![30, 10, 20], 10, false), Some(30));
        assert_eq!((neighbour(vec![5], 5, true), neighbour(vec![5], 6, true)), (None, None));
        let keys = chord(VK_D);
        assert_eq!(keys.iter().filter(|key| key.1).count() * 2, keys.len());
        assert_eq!((keys[2], keys[3]), ((VK_D, false), (VK_D, true)));
        let room = Room::default();
        assert!(is_fixed("win:left-half", &room) && is_fixed("win:last-fourth", &room) && !is_fixed("win:center", &room));
        for (id, ..) in TILES {
            let named = ["win:restore", "win:minimize", "win:full-screen"].contains(id)
                || id.ends_with("-display")
                || id.ends_with("-window")
                || desktop_key(id).is_some();
            assert!(named != target_on(id, Area::default(), Area::new(0, 0, 900, 500), 0, 0, 96).is_some(), "{id}");
        }
    }

    #[test]
    fn tiles_know_the_displays() {
        let all = displays();
        assert!(all.iter().filter(|d| d.main).count() <= 1);
        assert!(all.iter().all(|d| d.work.w > 0 && d.dpi >= 96));
    }

    // ---- Live, only with windows made here ----

    const HANG: u32 = WM_APP + 1;

    unsafe extern "system" fn plain(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
        match message {
            WM_DESTROY => PostQuitMessage(0),
            HANG => std::thread::sleep(Duration::from_millis(1_500)),
            _ => return DefWindowProcW(window, message, wide, long),
        }
        LRESULT(0)
    }

    unsafe extern "system" fn stubborn(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
        if message == WM_GETMINMAXINFO {
            let info = &mut *(long.0 as *mut MINMAXINFO);
            (info.ptMinTrackSize.x, info.ptMinTrackSize.y) = (1_100, 500);
            return LRESULT(0);
        }
        plain(window, message, wide, long)
    }

    struct Mine(isize, Option<JoinHandle<()>>);

    impl Mine {
        /// Nobody sees or clicks it, and it never takes the keyboard.
        fn new(title: &str, style: WINDOW_STYLE, stubborn_size: bool) -> Self {
            let (send, made) = channel();
            let title = title.to_string();
            let thread = std::thread::spawn(move || Self::live(&title, style, stubborn_size, send));
            Self(made.recv().unwrap(), Some(thread))
        }

        fn live(title: &str, style: WINDOW_STYLE, stubborn_size: bool, made: Sender<isize>) {
            unsafe {
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                let name = if stubborn_size { w!("RutovaTestStubborn") } else { w!("RutovaTestPlain") };
                let procedure = if stubborn_size { stubborn } else { plain };
                let class = WNDCLASSW { lpfnWndProc: Some(procedure), lpszClassName: name, ..Default::default() };
                RegisterClassW(&class);
                let more = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_APPWINDOW;
                let window =
                    CreateWindowExW(more, name, &HSTRING::from(title), style, 140, 130, 640, 420, None, None, None, None).unwrap();
                SetLayeredWindowAttributes(window, COLORREF(0), 1, LWA_ALPHA).unwrap();
                let _ = SetWindowPos(window, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                made.send(window.0 as isize).unwrap();
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    DispatchMessageW(&message);
                }
            }
        }

        fn window(&self) -> HWND {
            handle(self.0)
        }

        fn look(&self) -> Look {
            Look::of(self.window()).unwrap()
        }
    }

    impl Drop for Mine {
        fn drop(&mut self) {
            unsafe {
                let _ = PostMessageW(Some(self.window()), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            if let Some(thread) = self.1.take() {
                let _ = thread.join();
            }
            unsafe {
                let _ = DestroyWindow(self.window());
            }
        }
    }

    fn precise() {
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    }

    #[test]
    #[ignore = "shows windows"]
    fn live_tiles_meet_exactly_and_come_back() {
        precise();
        let (one, two) = (Mine::new("Rutova test 1", WS_OVERLAPPEDWINDOW, false), Mine::new("Rutova test 2", WS_OVERLAPPEDWINDOW, false));
        let (mover, room) = (Mover::default(), Room::default());
        let start = one.look();
        let display = start.display(one.window()).unwrap();
        println!("{display:?} hidden {:?} {:?}", start.raw, start.seen);
        let act = |mine: &Mine, id: &str, gap| {
            let began = Instant::now();
            mover.act(mine.window(), id, gap, &room).unwrap_or_else(|error| panic!("{id}: {error}"));
            println!("{id} {gap}: {:?} in {:?}", mine.look().seen, began.elapsed());
        };
        for gap in [0u32, 8] {
            let (px, work) = (scaled(gap, display.dpi), display.work);
            act(&one, "win:left-half", gap);
            act(&two, "win:right-half", gap);
            let (a, b) = (one.look().seen, two.look().seen);
            assert_eq!((a.x, b.x - a.right(), b.right()), (work.x + px, px, work.right() - px));
            assert_eq!((a.y, a.bottom()), (work.y + px, work.bottom() - px));
            act(&one, "win:left-half", gap);
            act(&two, "win:right-half", gap);
            act(&two, "win:right-half", gap);
            let (a, b) = (one.look().seen, two.look().seen);
            assert_eq!(b.x - a.right(), px);
            assert!(a.w > b.w);
            for (id, ..) in TILES {
                let Some(wanted) = target_on(id, one.look().normal_place(), work, px, 0, display.dpi) else { continue };
                if !cycles(id) && !(gap == 0 && *id == "win:maximize") {
                    act(&one, id, gap);
                    assert_eq!(one.look().seen, wanted, "{id}");
                }
            }
            act(&one, "win:restore", gap);
            act(&two, "win:restore", gap);
            assert_eq!(one.look().raw, start.raw);
            assert!(mover.act(one.window(), "win:restore", gap, &room).is_err());
        }
        act(&one, "win:maximize", 0);
        assert!(one.look().big);
        let other = Mover::default();
        other.act(one.window(), "win:left-half", 0, &room).unwrap();
        assert!(!one.look().big && one.look().seen.x == display.work.x);
        other.act(one.window(), "win:restore", 0, &room).unwrap();
        assert!(one.look().big);
        assert_eq!(one.look().normal, start.normal);
        act(&one, "win:restore", 0);
        assert_eq!(one.look().raw, start.raw);
        act(&one, "win:left-half", 0);
        let hand = Area::new(display.work.x + 200, display.work.y + 90, 500, 400);
        set_raw(one.window(), hand, SET_WINDOW_POS_FLAGS(0)).unwrap();
        act(&one, "win:right-half", 0);
        assert!(one.look().seen.w > display.work.w / 2 - 2);
        act(&one, "win:restore", 0);
        assert_eq!(one.look().raw, hand);
        act(&two, "win:minimize", 0);
        assert!(two.look().small);
        act(&two, "win:left-half", 0);
        assert!(two.look().plain() && two.look().seen.x == display.work.x);
        let front = process_of(unsafe { GetForegroundWindow() });
        assert_ne!(front, std::process::id());
    }

    #[test]
    #[ignore = "shows windows"]
    fn live_tiles_full_screen_comes_back_exactly() {
        precise();
        let one = Mine::new("Rutova test 3", WS_OVERLAPPEDWINDOW, false);
        let (mover, room) = (Mover::default(), Room::default());
        let go = |id: &str| mover.act(one.window(), id, 0, &room).unwrap_or_else(|error| panic!("{id}: {error}"));
        let start = one.look();
        let bounds = start.display(one.window()).unwrap().bounds;
        go("win:full-screen");
        assert_eq!(one.look().raw, bounds);
        assert_eq!(one.look().style & BARS, 0);
        Mover::default().act(one.window(), "win:full-screen", 0, &room).unwrap();
        assert_eq!((one.look().raw, one.look().style), (start.raw, start.style));
        assert_eq!(kept(one.window(), OLD_STYLE), 0);
        go("win:full-screen");
        go("win:left-half");
        assert_eq!(one.look().style, start.style);
        go("win:restore");
        assert_eq!(one.look().raw, start.raw);
        go("win:maximize");
        let big = one.look();
        go("win:full-screen");
        assert_eq!((one.look().raw, one.look().big), (bounds, false));
        go("win:restore");
        let now = one.look();
        assert_eq!((now.raw, now.big, now.style, now.normal), (big.raw, true, big.style, big.normal));
    }

    #[test]
    #[ignore = "shows windows"]
    fn live_tiles_with_odd_windows() {
        precise();
        let (mover, mut room) = (Mover::default(), Room::default());
        let fixed = Mine::new("Rutova test 4", WS_POPUP | WS_CAPTION, false);
        let size = fixed.look().raw;
        let work = fixed.look().display(fixed.window()).unwrap().work;
        for id in ["win:left-half", "win:maximize", "win:move-right", "win:last-fourth"] {
            mover.act(fixed.window(), id, 8, &room).unwrap();
            let now = fixed.look();
            assert_eq!((now.raw.w, now.raw.h), (size.w, size.h), "{id}");
            assert_eq!(now.seen.inside(work), now.seen);
        }
        assert!(mover.act(fixed.window(), "win:larger", 0, &room).is_err());
        mover.act(fixed.window(), "win:restore", 0, &room).unwrap();
        assert_eq!(fixed.look().raw, size);

        let stubborn = Mine::new("Rutova test 5", WS_OVERLAPPEDWINDOW, true);
        mover.act(stubborn.window(), "win:bottom-right-sixth", 0, &room).unwrap();
        let now = stubborn.look();
        println!("stubborn {now:?}");
        assert!(now.raw.w >= 1_100);
        assert_eq!((now.seen.right(), now.seen.bottom()), (work.right(), work.bottom()));

        let normal = Mine::new("Rutova test 6", WS_OVERLAPPEDWINDOW, false);
        let own = Size { id: String::new(), name: "x".into(), w: Part::Pixels(700), h: Part::Pixels(500), at: Anchor::BottomRight };
        let id = room.save_size(own).unwrap();
        mover.act(normal.window(), &id, 0, &room).unwrap();
        assert_eq!(normal.look().seen, Area::new(work.right() - 700, work.bottom() - 500, 700, 500));

        unsafe { PostMessageW(Some(normal.window()), HANG, WPARAM(0), LPARAM(0)) }.unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let began = Instant::now();
        let error = mover.act(normal.window(), "win:left-half", 0, &room).unwrap_err();
        println!("hanging: {error} after {:?}", began.elapsed());
        assert!(began.elapsed() < Duration::from_millis(1_000));

        drop(stubborn);
        std::thread::sleep(Duration::from_millis(1_600));
        mover.act(fixed.window(), "win:center", 0, &room).unwrap();
        assert!(mover.kept().iter().all(Kept::is_there));
    }

    #[test]
    #[ignore = "shows windows"]
    fn live_tiles_layout() {
        precise();
        let make = |n: &str| Mine::new(&format!("Rutova layout {n}"), WS_OVERLAPPEDWINDOW, false);
        let (one, two, three) = (make("one"), make("two"), make("three"));
        let (mover, room) = (Mover::default(), Room::default());
        mover.act(one.window(), "win:left-half", 0, &room).unwrap();
        mover.act(two.window(), "win:top-right-quarter", 0, &room).unwrap();
        make_big(three.window()).unwrap();
        let mut windows = snapshot(0).unwrap();
        assert!(snapshot(std::process::id()).map_or(true, |all| all.iter().all(|w| !w.title.starts_with("Rutova layout"))));
        windows.retain(|w| w.title.starts_with("Rutova layout") && w.app.contains("RutovaSearch"));
        assert_eq!(windows.len(), 3);
        let layout = Layout { id: "layout:1".into(), name: "x".into(), windows };
        let old = [one.look(), two.look(), three.look()];
        for (mine, id) in [(&one, "win:center-third"), (&two, "win:minimize"), (&three, "win:smaller")] {
            mover.act(mine.window(), id, 0, &room).unwrap();
        }
        let gone = Placed { app: "C:\\nothing here\\at all.exe".into(), area: [0.0, 0.0, 1.0, 1.0], ..Default::default() };
        mover.arrange(&layout, 0, false).unwrap();
        for (old, now) in old.iter().zip([one.look(), two.look(), three.look()]) {
            assert_eq!((old.seen, old.big, old.small), (now.seen, now.big, now.small));
        }
        let more = Layout { windows: vec![gone], ..layout };
        let error = mover.arrange(&more, 0, false).unwrap_err();
        assert_eq!(error.message(), "Not all windows are open: At all.");
    }
}
