//! The Windows desktop on the Desktop page, with what this PC has on it.

use rutova_draw::Canvas;
use crate::layout::{Rect, DESKTOP_TAB_START_MENU, DESKTOP_TAB_STATS, DESKTOP_TAB_WHEEL};
use crate::render::View;
use rutova_core::looks::{bar_frame, start_glass, stats_film, taskbar_glass, PRISM_EDGE};
use rutova_core::radial::node_angle_rad;
use rutova_core::start_menu::StartMenuSettings;
use rutova_core::taskbar::TaskbarSettings;
use rutova_core::taskbar_hud::{build_hud_cells, TelemetrySample};
use rutova_win::imaging::Still;
use rutova_win::real_desk::{Named, RealDesk};
use std::sync::Arc;

const PURE_BLACK: u32 = 0x000000;
const SURFACE_LO: u32 = 0x1C1C1C;
const SURFACE_TOP: u32 = 0x2A2A2A;
const SURFACE_HI: u32 = 0x3A3A3A;
const SURFACE_ACTIVE: u32 = 0x444444;
const LINE_LIT: u32 = 0x606060;
const FAINT: u32 = 0x6A6A6A;
const TEXT2: u32 = 0xC8C8C8;
const TEXT: u32 = 0xF5F5F5;
const WHITE: u32 = 0xFFFFFF;

const BAR_SHARE: f32 = 0.085;
const ICONS: [u32; 7] = [
    0xF0F0F0, 0xB8B8B8, 0xD6D6D6, 0x9A9A9A, 0xE4E4E4, 0xAAAAAA, 0xC8C8C8,
];

/// What was last read from this PC:
#[derive(Default)]
pub struct Seen {
    pub desk: RealDesk,
    pub sample: Option<TelemetrySample>,
    pub wallpaper: Option<Arc<Still>>,
}

/// Numbers to show until the real ones are there.
fn example_sample() -> TelemetrySample {
    const GB: u64 = 1 << 30;
    TelemetrySample {
        cpu_pct: 12.0,
        cpu_ghz: 3.1,
        ram_pct: 41.0,
        ram_used_bytes: 13 * GB / 2,
        ram_total_bytes: 16 * GB,
        ram_avail_bytes: 19 * GB / 2,
        gpu_available: true,
        gpu_pct: 8.0,
        gpu_vram_used_bytes: GB,
        gpu_vram_total_bytes: 8 * GB,
        net_down_bps: 2_202_009.0,
        net_up_bps: 122_880.0,
        ssd_available: true,
        ssd_read_bps: 419_430.0,
        ssd_write_bps: 104_857.0,
        ssd_active_pct: 3.0,
    }
}

/// The wallpaper itself, or neutral hills light enough to show see-through styles.
pub fn backdrop(c: &mut Canvas, screen: Rect, v: &View, fit: &str) {
    c.fill(screen, PURE_BLACK, 0.0);
    if let Some(wallpaper) = &v.preview {
        c.image_fit(wallpaper, screen, fit);
        return;
    }
    c.fill_linear(screen, 0.0, (0x8A8A8A, 1.0), (0x4A4A4A, 1.0));
    let base = screen.bottom();
    c.dot(screen.x + screen.w * 0.76, screen.y + screen.h * 0.26, screen.h * 0.09, 0xD8D8D8);
    c.dot(screen.x + screen.w * 0.22, base + screen.h * 0.52, screen.h * 0.86, 0x6A6A6A);
    c.dot(screen.x + screen.w * 0.78, base + screen.h * 0.60, screen.h * 0.88, 0x5A5A5A);
}

/// The part of the page the camera shows:
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub x: f32,
    pub y: f32,
    pub w: f32,
}

fn bar_height(screen: Rect) -> f32 {
    (screen.h * BAR_SHARE).max(18.0)
}

const NEAR: f32 = 2.2;
const LEAST: f32 = 0.8;

/// Height of the taskbar when it is as wide as the real one, so distances on it are true.
fn true_bar_height(screen: Rect, wide: f32) -> f32 {
    48.0 * (screen.w / wide.max(640.0)).max(LEAST / NEAR)
}

/// The mock screen has a margin inside the picture.
fn without_margin(screen: Rect, near: f32) -> Rect {
    let margin = screen.x * near;
    Rect::new(screen.x - margin, screen.y, screen.w + 2.0 * margin, screen.h + margin)
}

/// From afar the taskbar is drawn larger than it is; near the live stats it gets its true size.
fn seen_screen(screen: Rect, v: &View) -> (Rect, f32) {
    let zoom = if v.camera.w > 0.0 { (screen.w + 2.0 * screen.x) / v.camera.w } else { 1.0 };
    let near = ((zoom - 1.5) / (NEAR - 1.5)).clamp(0.0, 1.0);
    let far = bar_height(screen);
    let screen = without_margin(screen, near);
    (screen, far + (true_bar_height(screen, v.screen_wide) - far) * near)
}

/// Where the stats begin on the real taskbar.
fn stats_start(style: &str, tb: &TaskbarSettings, leave_room: bool) -> f32 {
    let margin = f32::from(tb.margin_x);
    let start = match style {
        "pill" => margin.clamp(12.0, 120.0) + 16.0,
        "prism" => 20.0,
        "islands" | "shelf" => 12.0,
        "clear" if tb.floating => margin + 14.0,
        _ => 14.0,
    };
    start + if leave_room { 158.0 } else { 0.0 }
}

/// Where the camera goes for a tab.
pub fn camera(tab: i32, window: (f32, f32), screen: Rect, sm: &StartMenuSettings, wide: f32, pins: usize) -> Camera {
    let (width, height) = window;
    let bar_h = bar_height(screen);
    let middle = (screen.x + screen.w / 2.0, screen.y + screen.h / 2.0);
    let (zoom, look_at) = match tab {
        DESKTOP_TAB_START_MENU => {
            let menu = start_menu_rect(screen, bar_h, sm, pins);
            let tall = screen.bottom() - menu.y;
            let zoom = (screen.h / (tall + 12.0)).min(screen.w / (menu.w + 24.0)).clamp(1.0, 1.5);
            (zoom, (menu.x + menu.w / 2.0, menu.y + tall / 2.0))
        }
        DESKTOP_TAB_STATS => {
            let screen = without_margin(screen, 1.0);
            let part = screen.w * 0.40;
            (NEAR, (screen.x + part / 2.0, screen.bottom() - true_bar_height(screen, wide) / 2.0))
        }
        DESKTOP_TAB_WHEEL => {
            let above = screen.bottom() - bar_h - 4.0 - height / 1.25;
            (1.25, (middle.0, above.max(0.0) + middle.1 / 1.25))
        }
        _ => (1.0, middle),
    };
    let (w, h) = (width / zoom, height / zoom);
    Camera {
        x: (look_at.0 - middle.0 / zoom).clamp(0.0, width - w),
        y: (look_at.1 - middle.1 / zoom).clamp(0.0, height - h),
        w,
    }
}

/// Draws the taskbar and Start menu over the wallpaper that already fills the page.
pub fn draw(c: &mut Canvas, screen: Rect, v: &View, rise: f32) {
    let (screen, bar_h) = seen_screen(screen, v);
    if rise > 0.0 {
        let menu = start_menu_rect(screen, bar_h, &v.start_menu, pins(&v.seen.desk));
        let hidden = (1.0 - rise) * (screen.bottom() - bar_h - menu.y + 2.0);
        c.clip(Rect::new(screen.x, screen.y - 40.0, screen.w, screen.h + 40.0 - bar_h));
        start_menu(
            c,
            Rect::new(screen.x, screen.y + hidden, screen.w, screen.h),
            bar_h,
            &v.start_menu,
            &v.seen.desk,
        );
        c.unclip();
    }
    c.clip(screen);
    taskbar(c, screen, bar_h, v);
    c.unclip();
}

/// Tiles of the app wheel in the middle of `area`, as large as they fit.
pub fn wheel_tiles(area: Rect, radius: u16, count: usize, open: f32) -> Vec<Rect> {
    let reach = f32::from(radius) + 48.0;
    let scale = (area.w.min(area.h) / (2.0 * reach)).min(1.15);
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0 - 6.0 * scale);
    let scale = scale * open;
    let size = 50.0 * scale;
    (0..count)
        .map(|index| {
            let angle = node_angle_rad(index, count);
            Rect::new(
                cx + f32::from(radius) * scale * angle.cos() - size / 2.0,
                cy + f32::from(radius) * scale * angle.sin() - size / 2.0,
                size,
                size,
            )
        })
        .collect()
}

/// The app wheel as it opens on the desktop.
pub fn wheel(c: &mut Canvas, area: Rect, v: &View, open: f32) {
    let rw = &v.radial;
    let glass = 0.82 * f32::from(rw.glass_opacity) / 100.0;
    for (index, r) in wheel_tiles(area, rw.radius_dip, rw.items.len(), open).into_iter().enumerate() {
        let item = &rw.items[index];
        let lit = v.wheel_hover == Some(index);
        let round = r.w * 0.25;
        c.fill_rgba(Rect::new(r.x - 2.0, r.y, r.w + 4.0, r.h + 4.0), PURE_BLACK, 0.28 * open, round + 2.0);
        c.fill_rgba(r, if lit { 0x1E1E1E } else { 0x0E0E0E }, if lit { 0.94 } else { glass } * open, round);
        if v.wheel_picked == Some(index) {
            c.border(r, WHITE, 2.0, round);
        } else {
            let edge = if lit { 0.7 } else { 0.24 };
            c.border_sunlit(r, round, 1.0, (WHITE, edge), (WHITE, edge * 0.7), (WHITE, edge * 0.5));
        }
        if let Some(Some(icon)) = v.wheel_icons.get(index) {
            let side = r.w * 0.54;
            c.image_fit(icon, Rect::new(r.x + (r.w - side) / 2.0, r.y + (r.h - side) / 2.0, side, side), "fit");
        } else if open > 0.9 {
            let short: String = item.label.chars().take(2).collect();
            c.label(&short.to_uppercase(), r, 12.0, TEXT, true, true);
        }
        if open < 0.9 {
            continue;
        }
        let w = (c.text_width(&item.label, 9.5, lit) + 16.0).min(r.w + 52.0);
        c.fill_rgba(Rect::new(r.x + (r.w - w) / 2.0, r.bottom() + 3.0, w, 18.0), PURE_BLACK, 0.55, 9.0);
        c.label(
            &item.label,
            Rect::new(r.x - 26.0, r.bottom() + 3.0, r.w + 52.0, 18.0),
            9.5,
            WHITE,
            lit,
            true,
        );
    }
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0 - 6.0);
    if rw.items.is_empty() && open > 0.9 {
        c.fill_rgba(Rect::new(cx - 120.0, cy - 16.0, 240.0, 32.0), PURE_BLACK, 0.72, 16.0);
        c.label("Add an app or folder below", Rect::new(cx - 120.0, cy - 16.0, 240.0, 32.0), 11.5, WHITE, false, true);
    } else if !rw.items.is_empty() {
        c.dot(cx, cy, 3.5 * open, WHITE);
    }
}

const TRAY: f32 = 172.0;

/// How many apps are pinned in Start.
pub fn pins(desk: &RealDesk) -> usize {
    desk.pins.as_ref().map_or(16, Vec::len)
}

fn tray_on_left(desk: &RealDesk) -> bool {
    desk.tray.is_some_and(|(x, w)| x + w / 2.0 < desk.bar_wide / 2.0)
}

/// Left edge, size and gap of the icons on the taskbar, and how many there are.
fn bar_icons(bar: Rect, desk: &RealDesk) -> (f32, f32, f32, usize) {
    let unit = bar.h / 48.0;
    let count = if desk.buttons.is_empty() { ICONS.len() } else { desk.buttons.len() };
    let all = |size: f32, gap: f32| count as f32 * (size + gap) - gap;
    let (mut size, mut gap) = (bar.h * 0.46, bar.h * 0.46 * 0.72);
    let room = bar.w - 2.0 * (TRAY + 30.0) * unit;
    let fit = (room.max(bar.w * 0.3) / all(size, gap)).min(1.0);
    (size, gap) = (size * fit, gap * fit);
    let total = all(size, gap);
    let along = match (desk.buttons.first(), desk.buttons.last()) {
        (Some(first), Some(last)) => first.x / (desk.bar_wide - (last.x + last.w - first.x)).max(1.0),
        _ => 0.5,
    };
    let (least, most) = (bar.x + 14.0 * unit, bar.right() - total - 14.0 * unit);
    let left = least + along.clamp(0.0, 1.0) * (most - least).max(0.0);
    (left, size, gap, count)
}

/// The shapes a style draws behind the taskbar and how round they are.
fn bar_shapes(tb: &TaskbarSettings, bar: Rect, desk: &RealDesk) -> (Vec<Rect>, f32) {
    let frame = bar_frame(
        &tb.style,
        tb.floating,
        u32::from(tb.corner_radius),
        u32::from(tb.margin_x),
        u32::from(tb.margin_y),
    );
    let unit = bar.h / 48.0;
    let (side, top) = (frame.side as f32 * unit, bar.y + frame.top as f32 * unit);
    let h = bar.h - (frame.top + frame.bottom) as f32 * unit;
    let shapes = if frame.pad > 0 {
        let (left, size, gap, count) = bar_icons(bar, desk);
        let pad = (frame.pad as f32 + 6.0) * unit;
        let start = (left - pad).max(bar.x);
        let end = (left + count as f32 * (size + gap) - gap + pad).min(bar.right());
        let tray = TRAY * unit;
        let tray_x = if tray_on_left(desk) { bar.x + side } else { bar.right() - side - tray };
        vec![Rect::new(start, top, end - start, h), Rect::new(tray_x, top, tray, h)]
    } else {
        vec![Rect::new(bar.x + side, top, bar.w - 2.0 * side, h)]
    };
    (shapes, (frame.radius as f32 * unit).min(h / 2.0))
}

/// The icon of an app, or a plain shape in its place.
fn picture(c: &mut Canvas, place: Rect, icon: Option<&Arc<Still>>, index: usize) {
    match icon {
        Some(icon) => c.image_fit(icon, place, "fit"),
        None => c.fill(place, ICONS[index % ICONS.len()], place.w * 0.24),
    }
}

fn taskbar(c: &mut Canvas, screen: Rect, bar_h: f32, v: &View) {
    let (tb, desk) = (&v.taskbar, &v.seen.desk);
    let bar = Rect::new(screen.x, screen.bottom() - bar_h, screen.w, bar_h);
    if tb.enabled {
        let darkness = f32::from(tb.opacity) / 100.0;
        let film = taskbar_glass(&tb.style).map_or((PURE_BLACK, darkness), |g| g.film(darkness));
        let (shapes, radius) = bar_shapes(tb, bar, desk);
        for mut shape in shapes {
            let shelf = tb.style == "shelf";
            if shelf {
                c.clip(bar);
                shape.h += radius;
            }
            c.fill_rgba(shape, film.0, film.1, radius);
            let rim = match tb.style.as_str() {
                "pill" => Some([0.54, 0.16, 0.28]),
                "islands" => Some([0.61, 0.19, 0.31]),
                "shelf" => Some([0.86, 0.35, 0.05]),
                _ => None,
            };
            if let Some([a, b, d]) = rim {
                c.border_down(shape, radius, 1.0, (WHITE, a), (WHITE, b), (WHITE, d));
            } else if tb.style == "prism" {
                let [a, b, d] = PRISM_EDGE;
                c.border_sunlit(shape, radius, 1.5, a, b, d);
            }
            if shelf {
                c.unclip();
            }
        }
        if !tb.hide_border {
            c.line(bar.x, bar.y, bar.right(), bar.y, WHITE, 1.0);
        }
    } else {
        c.fill_rgba(bar, 0x202020, 0.94, 0.0);
        c.line(bar.x, bar.y, bar.right(), bar.y, LINE_LIT, 1.0);
    }

    let (left, size, gap_between, count) = bar_icons(bar, desk);
    let y = bar.y + (bar_h - size) / 2.0;
    for index in 0..count {
        let x = left + index as f32 * (size + gap_between);
        let button = desk.buttons.get(index);
        if button.map_or(index == 0, |button| button.start) {
            let cell = size * 0.45;
            for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                c.fill(
                    Rect::new(x + dx * size * 0.55, y + dy * size * 0.55, cell, cell),
                    WHITE,
                    0.8,
                );
            }
        } else {
            picture(c, Rect::new(x, y, size, size), button.and_then(|button| button.icon.as_ref()), index);
        }
    }
    let unit = bar_h / 48.0;
    let left_tray = tray_on_left(desk);
    let tray = if left_tray { bar.x + 12.0 * unit } else { bar.right() - (12.0 + TRAY) * unit };
    let signs = if left_tray { ['\u{E767}', '\u{E701}', '\u{E70E}'] } else { ['\u{E70E}', '\u{E701}', '\u{E767}'] };
    let signs_x = if left_tray { tray + 88.0 * unit } else { tray + 4.0 * unit };
    for (index, sign) in signs.into_iter().enumerate() {
        let place = Rect::new(signs_x + index as f32 * 24.0 * unit, bar.y, 24.0 * unit, bar_h);
        c.symbol(sign, place, 12.0 * unit, TEXT);
    }
    let (time, date) = &v.clock;
    let text = Rect::new(if left_tray { tray } else { tray + 78.0 * unit }, bar.y, 86.0 * unit, bar_h);
    if date.is_empty() {
        c.label(time, text, 9.0 * unit, WHITE, false, true);
    } else {
        let line = |down: f32| Rect::new(text.x, bar.y + down * unit, text.w, 16.0 * unit);
        c.label(time, line(8.0), 8.8 * unit, WHITE, false, true);
        c.label(date, line(24.0), 8.8 * unit, WHITE, false, true);
    }

    let hud = &v.taskbar_hud;
    if hud.enabled && v.start_rise < 0.5 {
        let stats = build_hud_cells(hud, v.seen.sample.as_ref().unwrap_or(&example_sample()));
        if stats.is_empty() {
            return;
        }
        let style = if tb.enabled { tb.style.as_str() } else { "normal" };
        let shell = stats_film(style, f32::from(tb.opacity) / 100.0);
        let start = stats_start(style, tb, hud.avoid_widgets);
        let rail = if style == "prism" { 9.0 } else { 0.0 };
        let pad = if shell.is_some() { 13.0 } else { 4.0 };
        let (least, gap) = if hud.compact { (60.0, 8.0) } else { (43.0, 6.0) };
        let mut column: f32 = least;
        for cell in &stats {
            let (text, size) = if hud.compact { (&cell.compact_text, 8.4) } else { (&cell.value, 9.0) };
            column = column.max(c.text_width(text, size, !hud.compact) + 6.0);
        }
        let count = stats.len() as f32;
        let wanted = 2.0 * pad + rail + count * column + (count - 1.0) * gap;
        let inset = start * unit.min(bar.w / v.screen_wide.max(640.0));
        let icons_end = left + count as f32 * (size + gap_between) - gap_between;
        let free = if left_tray { bar.right() - icons_end } else { left - bar.x };
        let zoom = unit * ((free - 24.0 * unit - inset) / (wanted * unit)).min(1.0);
        if zoom <= 0.0 {
            return;
        }
        let start = if left_tray { bar.right() - inset - wanted * zoom } else { bar.x + inset };
        let middle = bar.y + bar_h / 2.0;
        if let Some(film) = shell {
            let (shapes, radius) = bar_shapes(tb, bar, desk);
            let mut shape = Rect::new(start, shapes[0].y, wanted * zoom, shapes[0].h);
            let shelf = style == "shelf";
            if shelf {
                c.clip(bar);
                shape.h += radius;
            }
            c.fill_rgba(shape, film.0, film.1, radius);
            let [a, b, d] = if shelf { [0.86, 0.35, 0.05] } else { [0.61, 0.19, 0.31] };
            c.border_down(shape, radius, 1.0, (WHITE, a), (WHITE, b), (WHITE, d));
            if shelf {
                c.unclip();
            }
        }
        if style == "prism" {
            c.fill(Rect::new(start + 2.0 * zoom, middle - 14.0 * zoom, 2.5 * zoom, 28.0 * zoom), PRISM_EDGE[0].0, zoom);
        }
        for (index, cell) in stats.into_iter().enumerate() {
            let x = start + (pad + rail + index as f32 * (column + gap)) * zoom;
            let w = column * zoom;
            if index > 0 && shell.is_none() {
                let line = Rect::new(x - gap * zoom / 2.0, middle - 14.0 * zoom, 1.0, 28.0 * zoom);
                c.fill_rgba(line, WHITE, 0.2, 0.0);
            }
            let row = |up: f32, h: f32| Rect::new(x - 4.0, middle + up * zoom, w + 8.0, h * zoom);
            if hud.compact {
                c.label(&cell.compact_text, row(-10.0, 20.0), 8.4 * zoom, WHITE, false, true);
            } else {
                c.label(&cell.label, row(-17.0, 14.0), 6.6 * zoom, TEXT2, false, true);
                c.label(&cell.value, row(-3.0, 17.0), 9.0 * zoom, WHITE, true, true);
            }
        }
    }
}

/// Heights of the parts of the Start menu:
fn start_menu_parts(unit: f32, sm: &StartMenuSettings, pins: usize) -> [f32; 5] {
    let shown = |hidden: bool, h: f32| if sm.enabled && hidden { 0.0 } else { h * unit };
    [
        shown(sm.hide_search, 9.0),
        [0.0, 15.0, 23.0][pins.div_ceil(8).min(2)] * unit,
        shown(sm.hide_recommended, if pins == 0 { 21.0 } else { 14.0 }),
        shown(sm.hide_all_apps, 17.0),
        shown(sm.hide_footer, 9.0),
    ]
}

fn start_menu_rect(screen: Rect, bar_h: f32, sm: &StartMenuSettings, pins: usize) -> Rect {
    let unit = screen.h / 100.0;
    let w = screen.w * start_menu_share(sm);
    let h = if sm.enabled && sm.size == "windows" && !sm.hide_all_apps {
        79.0 * unit
    } else {
        7.0 * unit + start_menu_parts(unit, sm, pins).iter().sum::<f32>()
    };
    Rect::new(
        screen.x + (screen.w - w) / 2.0,
        screen.bottom() - bar_h - 2.5 * unit - h,
        w,
        h,
    )
}

fn start_menu_share(sm: &StartMenuSettings) -> f32 {
    match (sm.enabled, sm.size.as_str()) {
        (true, "compact") => 0.38,
        (true, "wide") => 0.60,
        _ => 0.48,
    }
}

/// A file or app with its name beside it.
fn entry(c: &mut Canvas, icon: Rect, text: Rect, named: Option<&Named>, example: bool) {
    if let Some(named) = named {
        picture(c, icon, named.icon.as_ref(), 0);
        let size = text.h * 0.30;
        let mut name = named.name.clone();
        while c.text_width(&name, size, false) > text.w && name.chars().count() > 4 {
            name = name.chars().take(name.chars().count() - 2).collect::<String>() + "…";
        }
        c.label(&name, text, size, TEXT, false, false);
    } else if example {
        c.fill(icon, TEXT2, 1.5);
        c.fill(Rect::new(text.x, text.y + text.h * 0.36, text.w * 0.7, text.h * 0.28), TEXT2, 1.0);
    }
}

fn start_menu(c: &mut Canvas, screen: Rect, bar_h: f32, sm: &StartMenuSettings, desk: &RealDesk) {
    let on = sm.enabled;
    let unit = screen.h / 100.0;
    let pad = 3.5 * unit;
    let [search_h, pinned_h, rec_h, all_h, foot_h] = start_menu_parts(unit, sm, pins(desk));
    let (hide_search, hide_rec, hide_all, hide_foot) =
        (search_h == 0.0, rec_h == 0.0, all_h == 0.0, foot_h == 0.0);
    let share = start_menu_share(sm);
    let panel = start_menu_rect(screen, bar_h, sm, pins(desk));
    let radius = if on {
        (f32::from(sm.corner_radius) * 0.55).min(16.0)
    } else {
        5.0
    };
    if on {
        let darkness = f32::from(sm.opacity) / 100.0;
        let film = start_glass(&sm.style).map_or((PURE_BLACK, darkness), |g| g.film(darkness));
        c.fill_rgba(panel, film.0, film.1, radius);
        match sm.style.as_str() {
            "prism" => {
                let [a, b, d] = PRISM_EDGE;
                c.border_sunlit(panel, radius, 1.5, a, b, d);
            }
            "glass" => {
                c.border_down(panel, radius, 1.0, (WHITE, 0.80), (WHITE, 0.28), (WHITE, 0.46))
            }
            _ => c.border_down(panel, radius, 1.0, (WHITE, 0.45), (WHITE, 0.16), (WHITE, 0.26)),
        }
    } else {
        c.fill_linear(panel, radius, (SURFACE_TOP, 1.0), (SURFACE_LO, 1.0));
        c.border(panel, LINE_LIT, 1.0, radius);
    }

    let x = panel.x + pad;
    let inner = panel.w - 2.0 * pad;
    let mut y = panel.y + pad;
    if !hide_search {
        let field = Rect::new(x, y, inner, 6.0 * unit);
        c.fill_rgba(field, WHITE, 0.14, field.h / 2.0);
        c.border(field, FAINT, 1.0, field.h / 2.0);
        c.label(
            "Search",
            Rect::new(x + 3.0 * unit, y, inner - 6.0 * unit, field.h),
            7.0,
            TEXT2,
            false,
            false,
        );
        y += search_h;
    }
    let title = |c: &mut Canvas, text: &str, y: f32| {
        c.label(text, Rect::new(x, y, inner, 4.5 * unit), 7.0, TEXT, true, false);
    };
    let columns = if share < 0.45 { 6 } else { 8 };
    let cell = inner / columns as f32;
    let icon = 5.4 * unit;
    if pinned_h > 0.0 {
        title(c, "Pinned", y);
    }
    let lines = if pinned_h > 20.0 * unit { 2 } else { 1 };
    for index in 0..(columns * lines).min(pins(desk)) {
        let column = index % columns;
        let place = Rect::new(
            x + column as f32 * cell + (cell - icon) / 2.0,
            y + 6.0 * unit + (index / columns) as f32 * 8.0 * unit,
            icon,
            icon,
        );
        let pin = desk.pins.as_ref().and_then(|pins| pins.get(index));
        picture(c, place, pin.and_then(|pin| pin.icon.as_ref()), index * 3 + 1);
    }
    y += pinned_h;
    if !hide_rec {
        title(c, "Recommended", y);
        for index in 0..if rec_h > 20.0 * unit { 4 } else { 2 } {
            let (left, y) = (x + (index % 2) as f32 * inner / 2.0, y + (index / 2) as f32 * 7.0 * unit);
            let icon = Rect::new(left, y + 6.0 * unit, 4.8 * unit, 4.8 * unit);
            let text = Rect::new(left + 6.4 * unit, y + 5.6 * unit, inner / 2.0 - 8.0 * unit, 5.6 * unit);
            entry(c, icon, text, desk.recent.get(index), desk.recent.is_empty());
        }
        y += rec_h;
    }
    if !hide_all {
        title(c, "All", y);
        let floor = panel.bottom() - foot_h - pad * 0.4;
        let lines = (((floor - y - 5.0 * unit) / (13.0 * unit)) as usize).clamp(1, 3);
        let tile = inner / 4.0;
        let (tile_h, small) = (11.6 * unit, 4.2 * unit);
        for index in 0..4 * lines {
            let place = Rect::new(
                x + (index % 4) as f32 * tile + 0.6 * unit,
                y + 6.0 * unit + (index / 4) as f32 * 13.0 * unit,
                tile - 1.2 * unit,
                tile_h,
            );
            c.fill_rgba(place, if on { SURFACE_ACTIVE } else { SURFACE_HI }, if on { 0.75 } else { 1.0 }, 1.6 * unit);
            let (cx, cy) = (place.x + place.w / 2.0, place.y + place.h / 2.0);
            for dot in 0..4 {
                let spot = Rect::new(
                    cx + if dot % 2 == 0 { -small - 0.5 * unit } else { 0.5 * unit },
                    cy + if dot / 2 == 0 { -small - 0.5 * unit } else { 0.5 * unit },
                    small,
                    small,
                );
                let app = (!desk.apps.is_empty()).then(|| &desk.apps[(index * 4 + dot) % desk.apps.len()]);
                picture(c, spot, app.and_then(|app| app.icon.as_ref()), index + dot);
            }
        }
    }
    if !hide_foot {
        let base = panel.bottom() - foot_h - pad * 0.4;
        c.line(x, base, x + inner, base, FAINT, 1.0);
        c.dot(x + 2.6 * unit, base + foot_h * 0.55, 2.4 * unit, TEXT2);
        c.fill(
            Rect::new(x + 6.6 * unit, base + foot_h * 0.55 - 0.8 * unit, inner * 0.22, 1.6 * unit),
            TEXT2,
            1.0,
        );
        c.dot(x + inner - 2.6 * unit, base + foot_h * 0.55, 1.8 * unit, TEXT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{layout, PAGE_DESKTOP};
    use rutova_core::taskbar::UI_TASKBAR_STYLES;

    #[test]
    fn the_camera_stays_on_the_wallpaper_and_shows_its_subject() {
        for (width, height) in [(1040.0, 580.0), (1160.0, 620.0), (1500.0, 900.0), (1920.0, 1080.0)] {
            let screen = layout(width, height, PAGE_DESKTOP, 0, &[]).preview;
            let bar_h = bar_height(screen);
            for size in ["windows", "compact", "wide"] {
                let sm = StartMenuSettings {
                    enabled: true,
                    size: size.into(),
                    ..StartMenuSettings::default()
                };
                for tab in 0..4 {
                    let view = camera(tab, (width, height), screen, &sm, 1920.0, 16);
                    let zoom = width / view.w;
                    assert!(zoom >= 0.999 && view.x >= -0.01 && view.y >= -0.01);
                    assert!(view.x + view.w <= width + 0.01);
                    assert!(view.y + height / zoom <= height + 0.01);
                    let shown = |r: Rect| {
                        let left = (r.x - view.x) * zoom;
                        let top = (r.y - view.y) * zoom;
                        left >= -0.5
                            && top >= 0.0
                            && left + r.w * zoom <= screen.right() + 14.0
                            && top + r.h * zoom <= height
                    };
                    if tab == DESKTOP_TAB_START_MENU {
                        assert!(shown(start_menu_rect(screen, bar_h, &sm, 16)), "{width}x{height} {size}");
                    } else if tab == DESKTOP_TAB_STATS {
                        let screen = without_margin(screen, 1.0);
                        let bar_h = true_bar_height(screen, 1920.0);
                        let stats = Rect::new(screen.x, screen.bottom() - bar_h, screen.w * 0.30, bar_h);
                        assert!(shown(stats), "{width}x{height}");
                    }
                }
            }
        }
    }

    #[test]
    fn stats_have_the_same_place_as_on_the_real_taskbar() {
        let tb = TaskbarSettings { style: "clear".into(), floating: true, margin_x: 12, ..TaskbarSettings::default() };
        assert_eq!((stats_start("clear", &tb, false), stats_start("clear", &tb, true)), (26.0, 184.0));
        for (width, wide) in [(1138.0, 1920.0), (1138.0, 2560.0), (900.0, 1366.0)] {
            let screen = Rect::new(0.0, 0.0, width, 800.0);
            let bar_h = true_bar_height(screen, wide);
            let share = 184.0 * bar_h / 48.0 / width;
            assert!((share - 184.0 / wide).abs() < 0.001, "{width} {wide}");
        }
        let screen = Rect::new(0.0, 0.0, 500.0, 400.0);
        let bar_h = true_bar_height(screen, 1920.0);
        assert!(bar_h * NEAR >= 48.0 * LEAST - 0.01);
        let (left, ..) = bar_icons(Rect::new(0.0, 0.0, screen.w, bar_h), &RealDesk::default());
        assert!((172.0 + 340.0 + 24.0) * bar_h / 48.0 <= left);
    }

    #[test]
    fn icons_stand_where_they_do_on_the_real_taskbar() {
        use rutova_win::real_desk::BarButton;
        let button = |x: f32| BarButton { start: x < 20.0, x, w: 44.0, icon: None };
        let bar = Rect::new(10.0, 200.0, 600.0, 40.0);
        let row = |first: f32, count: usize| (0..count).map(|at| button(first + at as f32 * 44.0)).collect::<Vec<_>>();
        let mut desk = RealDesk { bar_wide: 1920.0, buttons: row(806.0, 7), ..RealDesk::default() };
        let (left, size, gap, count) = bar_icons(bar, &desk);
        let end = left + count as f32 * (size + gap) - gap;
        assert_eq!(count, 7);
        assert!((left - bar.x - (bar.right() - end)).abs() < 0.1);
        desk.buttons = row(0.0, 24);
        let (left, size, gap, count) = bar_icons(bar, &desk);
        assert!(left < bar.x + 14.0 && left + count as f32 * (size + gap) <= bar.right());
        desk.tray = Some((0.0, 206.0));
        assert!(tray_on_left(&desk));
        desk.tray = Some((1714.0, 206.0));
        assert!(!tray_on_left(&desk));
    }

    #[test]
    fn the_wheel_fits_whatever_is_on_it() {
        for (width, height) in [(1040.0, 580.0), (1500.0, 900.0)] {
            let area = layout(width, height, PAGE_DESKTOP, DESKTOP_TAB_WHEEL, &[]).desk;
            for radius in [105, 138, 190] {
                for count in 1..=12 {
                    let tiles = wheel_tiles(area, radius, count, 1.0);
                    assert_eq!(tiles.len(), count);
                    for tile in tiles {
                        assert!(tile.x >= area.x && tile.right() <= area.right());
                        assert!(tile.y >= area.y - 8.0 && tile.bottom() + 8.0 <= area.bottom());
                    }
                }
            }
        }
    }

    #[test]
    fn every_taskbar_style_stays_on_the_mock_screen() {
        let bar = Rect::new(10.0, 200.0, 480.0, 24.0);
        for &(style, _) in UI_TASKBAR_STYLES {
            for floating in [false, true] {
                let tb = TaskbarSettings {
                    style: style.into(),
                    floating,
                    ..TaskbarSettings::default()
                };
                let (shapes, _) = bar_shapes(&tb, bar, &RealDesk::default());
                assert!(!shapes.is_empty(), "{style}");
                for shape in shapes {
                    assert!(shape.x >= bar.x && shape.right() <= bar.right(), "{style}");
                    assert!(shape.bottom() <= bar.bottom() + 0.01, "{style}");
                }
            }
        }
    }
}
