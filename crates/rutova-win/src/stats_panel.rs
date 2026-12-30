//! The panel that opens on a number of the live stats and shows which apps use the most.

use crate::imaging::Still;
use crate::top_bar::{described, program_of, show};
use crate::usage::Watch;
use crate::widget_render::{AlignKind, FontFamilyKind, PremulWidgetCanvas, WidgetDib};
use rutova_core::top_bar::shorter;
use rutova_core::usage::{biggest, part_of_windows, Usage, User};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT, VIRTUAL_KEY, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("RutovaStatsPanel");
const WIDE: f32 = 320.0;
const HEAD: f32 = 46.0;
const ROW: f32 = 36.0;
const FOOT: f32 = 40.0;
const PAD: f32 = 8.0;
const ROWS: usize = 6;
const WHITE: u32 = 0xFFFFFF;
const QUIET: u32 = 0xA8A8AD;
const TIMER_LOOK: usize = 1;
const TIMER_WATCH: usize = 2;
const ASKED: u32 = WM_APP + 1;
const ESC: i32 = 1;

#[derive(Clone, Copy)]
struct Wanted {
    usage: Usage,
    over: RECT,
}

/// The thread of the open panel, and what it was asked to show last.
static OPEN: Mutex<(u32, Option<Wanted>)> = Mutex::new((0, None));

/// A click on a number: opens its panel, changes to it, or closes it again. `over` is where the number is.
pub fn toggle(usage: Usage, over: RECT) {
    let mut open = OPEN.lock().unwrap();
    let same = open.1.is_some_and(|now| now.usage == usage && now.over == over);
    if open.0 != 0 {
        let sent = if same {
            unsafe { PostThreadMessageW(open.0, WM_QUIT, WPARAM(0), LPARAM(0)) }
        } else {
            open.1 = Some(Wanted { usage, over });
            unsafe { PostThreadMessageW(open.0, ASKED, WPARAM(0), LPARAM(0)) }
        };
        if sent.is_ok() {
            return;
        }
    }
    *open = (0, Some(Wanted { usage, over }));
    let _ = std::thread::Builder::new().name("rutova-stats-panel".into()).spawn(run);
}

pub fn close() {
    let open = OPEN.lock().unwrap();
    if open.0 != 0 {
        let _ = unsafe { PostThreadMessageW(open.0, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

struct Row {
    name: String,
    amount: f64,
    icon: Option<Still>,
}

struct Panel {
    window: HWND,
    canvas: PremulWidgetCanvas,
    wanted: Wanted,
    watch: Option<Watch>,
    rows: Option<Vec<Row>>,
    known: HashMap<String, (String, Option<Still>)>,
    scale: f32,
    foot_lit: bool,
    was_down: bool,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

fn with<T>(run: impl FnOnce(&mut Panel) -> T) -> Option<T> {
    PANEL.with(|panel| panel.try_borrow_mut().ok()?.as_mut().map(run))
}

fn run() {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _com = crate::real_desk::Com::start();
        let mut message = MSG::default();
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        let wanted = {
            let mut open = OPEN.lock().unwrap();
            open.0 = GetCurrentThreadId();
            open.1
        };
        if let (Some(wanted), Some(window)) = (wanted, make_window()) {
            let panel = Panel {
                window,
                canvas: PremulWidgetCanvas::new(),
                wanted,
                watch: None,
                rows: None,
                known: HashMap::new(),
                scale: 1.0,
                foot_lit: false,
                was_down: true,
            };
            PANEL.with(|place| *place.borrow_mut() = Some(panel));
            with(Panel::start);
            // Esc belongs to the panel while it is open.
            let _ = RegisterHotKey(None, ESC, MOD_NOREPEAT, u32::from(VK_ESCAPE.0));
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                if message.message == WM_HOTKEY {
                    break;
                }
                if message.hwnd.0.is_null() && message.message == ASKED {
                    if let Some(wanted) = OPEN.lock().unwrap().1 {
                        with(|panel| panel.change(wanted));
                    }
                    continue;
                }
                DispatchMessageW(&message);
            }
            let _ = UnregisterHotKey(None, ESC);
            PANEL.with(|place| *place.borrow_mut() = None);
            let _ = DestroyWindow(window);
        }
        *OPEN.lock().unwrap() = (0, None);
        crate::d2d_shared::release_all();
    }
    crate::process::give_back_memory();
}

fn make_window() -> Option<HWND> {
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: HINSTANCE(module.0),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&class);
        let looks = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        CreateWindowExW(looks, CLASS, w!("Rutova stats"), WS_POPUP, 0, 0, 16, 16, None, None, Some(HINSTANCE(module.0)), None)
    }
    .ok()
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let y = f32::from((l.0 >> 16 & 0xFFFF) as i16);
    match message {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            with(|panel| panel.moved(y));
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            if with(|panel| panel.on_foot(y)) == Some(true) {
                ShellExecuteW(None, w!("open"), w!("taskmgr.exe"), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
                PostQuitMessage(0);
            }
            return LRESULT(0);
        }
        WM_TIMER => {
            if with(|panel| panel.timer(w.0)) == Some(true) {
                PostQuitMessage(0);
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(window, message, w, l)
}

fn class_under(at: POINT) -> String {
    let mut name = [0u16; 64];
    let length = unsafe { GetClassNameW(WindowFromPoint(at), &mut name) };
    String::from_utf16_lossy(&name[..length.max(0) as usize])
}

impl Panel {
    fn start(&mut self) {
        self.place();
        self.draw();
        unsafe {
            let _ = ShowWindow(self.window, SW_SHOWNOACTIVATE);
        }
        // Windows can need half a second to start counting, so the panel is there first.
        let watch = Watch::new(self.wanted.usage);
        let ready = !watch.needs_two_looks();
        self.watch = Some(watch);
        if ready {
            self.look();
            self.draw();
        }
        unsafe {
            SetTimer(Some(self.window), TIMER_LOOK, if self.rows.is_some() { 1_500 } else { 500 }, None);
            SetTimer(Some(self.window), TIMER_WATCH, 40, None);
        }
    }

    fn change(&mut self, wanted: Wanted) {
        self.wanted = wanted;
        self.watch = None;
        self.rows = None;
        self.was_down = true;
        self.start();
    }

    fn tall() -> f32 {
        HEAD + ROW * ROWS as f32 + FOOT + PAD
    }

    /// Above the number, or below it when the taskbar is at the top.
    fn place(&mut self) {
        let over = self.wanted.over;
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let monitor = unsafe { MonitorFromRect(&over, MONITOR_DEFAULTTONEAREST) };
        unsafe {
            let _ = GetMonitorInfoW(monitor, &mut info);
        }
        self.scale = crate::dpi::dpi_for_monitor(monitor).unwrap_or(96) as f32 / 96.0;
        let pixels = |part: f32| (part * self.scale).round() as i32;
        let (w, h, gap, screen) = (pixels(WIDE), pixels(Self::tall()), pixels(12.0), info.rcMonitor);
        let x = ((over.left + over.right - w) / 2).clamp(screen.left + gap, (screen.right - gap - w).max(screen.left + gap));
        let low = over.top > (screen.top + screen.bottom) / 2;
        let y = if low { over.top - gap - h } else { over.bottom + gap };
        let y = y.clamp(screen.top + gap, (screen.bottom - gap - h).max(screen.top + gap));
        unsafe {
            let _ = SetWindowPos(self.window, Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    fn look(&mut self) {
        let usage = self.wanted.usage;
        let Some(watch) = &mut self.watch else { return };
        let top = biggest(usage, watch.look(), ROWS);
        let known = &mut self.known;
        self.rows = Some(top.into_iter().map(|user| row(known, user)).collect());
    }

    fn timer(&mut self, timer: usize) -> bool {
        if timer == TIMER_LOOK {
            self.look();
            self.draw();
            unsafe { SetTimer(Some(self.window), TIMER_LOOK, 1_500, None) };
            return false;
        }
        let held = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0;
        let down = held(VK_LBUTTON) || held(VK_RBUTTON);
        let fresh = down && !self.was_down;
        self.was_down = down;
        let mut at = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut at);
        }
        let ours = matches!(class_under(at).as_str(), "RutovaStatsPanel" | "RutovaTaskbarHud");
        if self.foot_lit && !ours {
            self.foot_lit = false;
            self.draw();
        }
        held(VK_ESCAPE) || (fresh && !ours)
    }

    fn on_foot(&self, y: f32) -> bool {
        y / self.scale >= Self::tall() - FOOT - PAD
    }

    fn moved(&mut self, y: f32) {
        let lit = self.on_foot(y);
        if lit != self.foot_lit {
            self.foot_lit = lit;
            self.draw();
        }
    }

    fn draw(&mut self) {
        let (w, h) = (WIDE, Self::tall());
        let Some(dib) = WidgetDib::new((w * self.scale).round() as i32, (h * self.scale).round() as i32) else { return };
        if !self.canvas.begin(&dib, self.scale) {
            return;
        }
        draw_panel(&mut self.canvas, self.wanted.usage, self.rows.as_deref(), self.foot_lit);
        self.canvas.end();
        let mut area = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.window, &mut area);
        }
        show(self.window, &dib, area.left, area.top);
    }
}

fn row(known: &mut HashMap<String, (String, Option<Still>)>, user: User) -> Row {
    let (name, icon) = known.entry(user.program.to_lowercase()).or_insert_with(|| {
        if let Some(name) = part_of_windows(&user.program) {
            return (name.into(), None);
        }
        let path = program_of(user.process);
        let plain = user.program.trim_end_matches(".exe").trim_end_matches(".EXE");
        let name = path.as_deref().and_then(described).unwrap_or_else(|| plain.to_string());
        let name = if plain.to_lowercase().starts_with("rutova") { "Rutova".into() } else { name };
        (shorter(&name, 30), path.and_then(|path| crate::shell_icons::item_icon(&path, 48)))
    });
    Row { name: name.clone(), amount: user.amount, icon: icon.clone() }
}

fn draw_panel(c: &mut PremulWidgetCanvas, usage: Usage, rows: Option<&[Row]>, foot_lit: bool) {
    let (w, h) = (WIDE, Panel::tall());
    let ui = FontFamilyKind::Ui;
    c.fill_rr(0.0, 0.0, w, h, 14.0, 0x1E1E20, 0.985);
    c.draw_text(usage.title(), 18.0, 6.0, 180.0, HEAD - 8.0, ui, 15.0, 2, AlignKind::Left, WHITE, 1.0, false);
    c.draw_text("Top apps", w - 128.0, 7.0, 110.0, HEAD - 8.0, ui, 12.0, 1, AlignKind::Right, QUIET, 1.0, false);
    let most = rows.and_then(|rows| rows.first()).map_or(1.0, |row| row.amount.max(1e-9));
    for index in 0..ROWS {
        let y = HEAD + index as f32 * ROW;
        let Some(rows) = rows else {
            c.fill_rr(18.0, y + 8.0, 20.0, 20.0, 6.0, WHITE, 0.10);
            c.fill_rr(48.0, y + 13.0, 130.0 - index as f32 * 12.0, 10.0, 5.0, WHITE, 0.10);
            continue;
        };
        let Some(row) = rows.get(index) else { continue };
        let share = (row.amount / most).clamp(0.0, 1.0) as f32;
        c.fill_rr(PAD, y + 2.0, ((w - 2.0 * PAD) * share).max(12.0), ROW - 4.0, 9.0, WHITE, 0.08);
        match &row.icon {
            Some(icon) => c.draw_still(icon, 18.0, y + 8.0, 20.0, 20.0, 1.0),
            None => c.draw_text("\u{E713}", 18.0, y, 20.0, ROW, FontFamilyKind::Symbol, 16.0, 1, AlignKind::Center, WHITE, 0.85, false),
        }
        c.draw_text(&row.name, 48.0, y, 160.0, ROW - 1.0, ui, 13.0, 1, AlignKind::Left, WHITE, 1.0, false);
        c.draw_text(&usage.say(row.amount), w - 128.0, y, 110.0, ROW - 1.0, ui, 13.0, 2, AlignKind::Right, WHITE, 1.0, false);
    }
    if rows.is_some_and(<[Row]>::is_empty) {
        c.draw_text(usage.nothing(), 0.0, HEAD, w, ROW * 4.0, ui, 13.0, 1, AlignKind::Center, QUIET, 1.0, false);
    }
    let y = h - FOOT - PAD;
    c.fill_rr(PAD, y + 4.0, w - 2.0 * PAD, FOOT - 4.0, 10.0, WHITE, if foot_lit { 0.18 } else { 0.09 });
    c.draw_text("Open Task Manager", 0.0, y + 4.0, w, FOOT - 5.0, ui, 13.0, 2, AlignKind::Center, WHITE, 1.0, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_draws_apps_nothing_and_the_wait() {
        let _com = crate::real_desk::Com::start();
        let mut c = PremulWidgetCanvas::new();
        let mut draw = |rows: Option<&[Row]>| {
            let dib = WidgetDib::new(WIDE as i32, Panel::tall() as i32).unwrap();
            assert!(c.begin(&dib, 1.0));
            draw_panel(&mut c, Usage::Ram, rows, false);
            c.end();
            dib.copy_bgra()
        };
        let one = |name: &str, amount| Row { name: name.into(), amount, icon: None };
        let full = draw(Some(&[one("Brave Browser", 2.1e9), one("Discord", 6e8)]));
        let (empty, wait) = (draw(Some(&[])), draw(None));
        assert!(full != empty && empty != wait && full != wait);
        assert!(full.chunks_exact(4).filter(|point| point[0] > 200).count() > 200);
    }
}
