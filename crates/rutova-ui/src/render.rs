use rutova_draw::Canvas;
use crate::desktop_preview;
use crate::motion::mix;
use crate::layout::{
    CaptionStyle, Pane, Rect, Scene, DESKTOP_TAB_WHEEL, PAGE_DESKTOP, PAGE_PLAYLISTS, PAGE_PREFERENCES,
    PAGE_WALLPAPER, PAGE_WIDGETS,
};
use crate::tiles::{self, CARD, INK, QUIET, WHITE};

use rutova_core::radial::RadialSettings;
use rutova_core::speed::speed_fraction;
use rutova_core::start_menu::StartMenuSettings;
use rutova_core::taskbar::TaskbarSettings;
use rutova_core::taskbar_hud::TaskbarHudSettings;
use rutova_win::imaging::Still;
use std::sync::Arc;

use crate::wallpaper_sources::WallpaperSource;

pub struct View {
    pub page: i32,
    pub inspector_tab: i32,
    pub library_count: i32,
    pub library_total: i32,
    pub running: bool,
    pub playing: bool,
    pub paused: bool,
    pub busy: bool,
    pub playlist_count: i32,
    pub playlist_items: i32,
    pub playlist_open: bool,
    pub playlist_title: String,
    pub fit: String,
    pub error: String,
    pub brand: Option<Arc<Still>>,
    pub preview: Option<Arc<Still>>,
    pub filename: String,
    pub resolution: String,
    pub rate: String,
    pub duration: String,
    pub size: String,
    pub codec: String,
    pub compatibility: String,
    pub has_meta: bool,
    pub moving: bool,
    pub telemetry: String,
    pub memory: String,
    pub automation_summary: String,
    pub taskbar: TaskbarSettings,
    pub taskbar_hud: TaskbarHudSettings,
    pub start_menu: StartMenuSettings,
    pub radial: RadialSettings,
    pub wheel_icons: Vec<Option<Arc<Still>>>,
    pub wheel_hover: Option<usize>,
    pub wheel_picked: Option<usize>,
    pub seen: Arc<desktop_preview::Seen>,
    pub top_bar: rutova_core::top_bar::TopBarSettings,
    pub desk_colour: Option<u32>,
    pub clock: (String, String),
    pub camera: desktop_preview::Camera,
    pub camera_moving: bool,
    pub stage_w: f32,
    pub screen_wide: f32,
    pub start_rise: f32,
    pub wheel_open: f32,
    pub notice: String,
    pub on_desktop: bool,
    pub widget_preview: Option<Arc<Still>>,
    pub widget_preview_summary: String,
    pub desk_widgets: Vec<DeskWidget>,
    pub desk_ratio: f32,
    pub guides: Option<(bool, bool)>,
    pub widgets_error: String,
}

/// A widget on the mock desktop.
pub struct DeskWidget {
    pub index: usize,
    pub still: Arc<Still>,
    pub area: Rect,
    pub picked: bool,
    pub locked: bool,
    pub hover: Option<DeskSpot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeskSpot {
    Body,
    Close,
    Corner,
}

impl Default for View {
    fn default() -> Self {
        Self {
            page: 0,
            inspector_tab: 0,
            library_count: 0,
            library_total: 0,
            running: false,
            playing: false,
            paused: false,
            busy: false,
            playlist_count: 0,
            playlist_items: 0,
            playlist_open: false,
            playlist_title: String::new(),
            fit: "fill".into(),
            error: String::new(),
            brand: None,
            preview: None,
            filename: String::new(),
            resolution: String::new(),
            rate: String::new(),
            duration: String::new(),
            size: String::new(),
            codec: String::new(),
            compatibility: String::new(),
            has_meta: false,
            moving: false,
            telemetry: String::new(),
            memory: String::new(),
            automation_summary: String::new(),
            taskbar: TaskbarSettings::default(),
            taskbar_hud: TaskbarHudSettings::default(),
            start_menu: StartMenuSettings::default(),
            radial: RadialSettings::default(),
            wheel_icons: Vec::new(),
            wheel_hover: None,
            wheel_picked: None,
            seen: Arc::default(),
            top_bar: Default::default(),
            desk_colour: None,
            clock: ("10:24".into(), String::new()),
            camera: desktop_preview::Camera { x: 0.0, y: 0.0, w: 0.0 },
            camera_moving: false,
            stage_w: 0.0,
            screen_wide: 1920.0,
            start_rise: 0.0,
            wheel_open: 0.0,
            notice: String::new(),
            on_desktop: false,
            widget_preview: None,
            widget_preview_summary: String::new(),
            desk_widgets: Vec::new(),
            desk_ratio: 16.0 / 9.0,
            guides: None,
            widgets_error: String::new(),
        }
    }
}

#[derive(Default)]
pub struct Component {
    pub label: String,
    pub id: i32,
    pub enabled: bool,
    pub selected: bool,
    pub hover: bool,
    pub pressed: bool,
    pub focus: bool,
    pub primary: bool,
    pub toggle: bool,
    pub value: i32,
    pub low: i32,
    pub high: i32,
    pub image: Option<Arc<Still>>,
    pub close: bool,
    pub hover_t: f32,
    pub press_t: f32,
    pub on_t: f32,
    pub knob: f32,
}

pub(crate) const PURE_BLACK: u32 = 0x000000;
const GROUND: u32 = 0x151517;
const RAISED: u32 = 0x333337;
const RAISED_LOW: u32 = 0x232326;
const QUIET_LINE: u32 = 0x7C7C80;

fn close_icon(c: &mut Canvas, cx: f32, cy: f32, r: f32, color: u32) {
    c.line(cx - r, cy - r, cx + r, cy + r, color, 1.4);
    c.line(cx + r, cy - r, cx - r, cy + r, color, 1.4);
}

/// The wallpaper with what is on it, as a picture with round corners.
fn stage(c: &mut Canvas, s: &Scene, v: &View) {
    const CORNER: f32 = 22.0;
    let area = c.snapped(s.stage);
    c.clip(area);
    if v.page == PAGE_DESKTOP && v.camera.w > 0.0 {
        let zoom = v.stage_w / v.camera.w;
        c.look(zoom, v.camera.x - area.x / zoom, v.camera.y - area.y / zoom, v.camera_moving);
        desktop_preview::backdrop(c, Rect::new(0.0, 0.0, area.w, area.h), v, &v.fit);
        desktop_preview::draw(c, s.preview, v, v.start_rise);
        c.look(1.0, 0.0, 0.0, v.camera_moving);
        if v.wheel_open > 0.04 {
            desktop_preview::wheel(c, s.desk, v, v.wheel_open);
        }
        c.look_away();
    } else {
        desktop_preview::backdrop(c, area, v, &v.fit);
    }
    if v.page == PAGE_WALLPAPER {
        let (y, mid) = (s.information.y - 110.0, s.information.y + 40.0);
        c.fill_vertical(Rect::new(area.x, y, area.w, mid - y), (PURE_BLACK, 0.0), (PURE_BLACK, 0.60));
        c.fill_vertical(Rect::new(area.x, mid, area.w, area.bottom() - mid), (PURE_BLACK, 0.60), (PURE_BLACK, 0.80));
    }
    if v.page == PAGE_WIDGETS {
        widget_desk(c, s.desk, v);
    }
    c.unclip();
    let wide = 12.0;
    let around = Rect::new(area.x - wide, area.y - wide, area.w + 2.0 * wide, area.h + 2.0 * wide);
    c.border(around, GROUND, wide, CORNER + wide);
}

/// A panel that stands in front of the ground:
fn raised(c: &mut Canvas, r: Rect) {
    for step in 1..=7 {
        let far = step as f32 * 1.6;
        let shadow = Rect::new(r.x - far, r.y - far + 5.0, r.w + 2.0 * far, r.h + 2.0 * far);
        c.fill_rgba(shadow, PURE_BLACK, 0.10, 24.0 + far);
    }
    c.fill_linear(r, 24.0, (RAISED, 1.0), (RAISED_LOW, 1.0));
}

/// Everything behind the controls:
pub fn shell(c: &mut Canvas, s: &Scene, v: &View) {
    let window = Rect::new(0.0, 0.0, s.width, s.height);
    if s.stage.w > 0.0 {
        c.fill(window, GROUND, 0.0);
        stage(c, s, v);
    } else {
        c.fill_vertical(window, (RAISED, 1.0), (RAISED_LOW, 1.0));
    }
    if s.panel.w > 0.0 {
        raised(c, s.panel);
    }

    c.fill(s.top_bar, CARD, s.top_bar.h / 2.0);
    if let Some(brand) = &v.brand {
        let place = Rect::new(s.top_bar.x + 8.0, s.top_bar.y + 7.0, 30.0, 30.0);
        c.image(brand, place, false, false);
    }
    c.label(
        &v.memory,
        Rect::new(s.top_bar.x + 46.0, s.top_bar.y, 86.0, s.top_bar.h),
        11.5,
        WHITE,
        false,
        false,
    );
    let room = s.header_right - s.header_left;
    let pill_w = telemetry_pill_w(&v.telemetry, room);
    if pill_w > 0.0 {
        let pill = Rect::new(s.header_left, s.top_bar.y, pill_w, s.top_bar.h);
        c.fill(pill, CARD, pill.h / 2.0);
        c.dot(
            pill.x + 16.0,
            pill.y + pill.h * 0.5,
            3.5,
            if v.playing {
                WHITE
            } else if v.running {
                QUIET
            } else {
                QUIET_LINE
            },
        );
        c.label(
            &v.telemetry,
            Rect::new(pill.x + 28.0, pill.y, pill.w - 34.0, pill.h),
            10.5,
            if v.running { WHITE } else { QUIET },
            false,
            false,
        );
    }

    captions(c, s, Pane::Shell);
    if s.list_h > 0.0 && v.library_count == 0 {
        library_empty(c, s, v);
    }
    match v.page {
        PAGE_WALLPAPER => wallpaper_title(c, s, v),
        PAGE_DESKTOP if v.inspector_tab != DESKTOP_TAB_WHEEL && !v.notice.is_empty() => {
            let note = s.information;
            c.fill(note, CARD, tiles::round(note.h));
            let text = Rect::new(note.x + 18.0, note.y, note.w - 36.0, note.h);
            c.label(&v.notice, text, 11.5, WHITE, false, false);
        }
        PAGE_WIDGETS => widget_strip(c, s, v),
        _ => {}
    }
}

fn library_empty(c: &mut Canvas, s: &Scene, v: &View) {
    let (head, line) = if v.library_total > 0 {
        ("No matches", "Clear the search or pick another filter")
    } else {
        ("No wallpapers yet", "Drop a video or picture here")
    };
    let Some(list) = s.controls.iter().find(|control| control.id == 110) else {
        return;
    };
    let area = Rect::new(list.rect.x, list.rect.y + 2.0, list.rect.w, list.rect.h - 10.0);
    c.fill(area, CARD, tiles::round(area.h));
    nothing(c, area, head, line);
}

/// File name without its extension.
pub fn short_name(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, end)) if !stem.is_empty() && end.len() <= 4 => stem,
        _ => name,
    }
}

/// Name, facts and engine state of the wallpaper that fills the window.
fn wallpaper_title(c: &mut Canvas, s: &Scene, v: &View) {
    let info = s.information;
    if v.preview.is_some() {
        let (text, w) = if v.on_desktop {
            ("On your desktop", 136.0)
        } else {
            ("Preview", 82.0)
        };
        let badge = Rect::new(info.x, info.y - 42.0, w, 28.0);
        c.fill(badge, CARD, 14.0);
        c.label(text, badge, 10.5, WHITE, false, true);
    }
    c.label(
        short_name(&v.filename),
        Rect::new(info.x, info.y - 8.0, info.w, 50.0),
        34.0,
        WHITE,
        true,
        false,
    );
    let facts = if v.has_meta {
        let mut facts = vec![v.resolution.as_str()];
        if v.moving {
            facts.extend([v.rate.as_str(), v.duration.as_str()]);
        }
        facts.extend([v.size.as_str(), v.compatibility.as_str()]);
        facts.join("   ·   ")
    } else if !v.error.is_empty() {
        v.error.clone()
    } else if v.busy {
        "Loading…".into()
    } else if v.library_total > 0 {
        "Pick one below to see it here.".into()
    } else {
        "Add a video, GIF or image to start.".into()
    };
    c.label(
        &facts,
        Rect::new(info.x, info.y + 44.0, info.w, 20.0),
        11.5,
        WHITE,
        false,
        false,
    );
    c.dot(
        info.x + 4.0,
        info.y + 79.0,
        3.5,
        if v.busy || v.playing || !v.error.is_empty() {
            WHITE
        } else if v.running && !v.paused {
            QUIET
        } else {
            QUIET_LINE
        },
    );
}

/// Width of the engine status in the top bar, or zero when there is no room for it.
fn telemetry_pill_w(telemetry: &str, room: f32) -> f32 {
    let wanted = (telemetry.chars().count() as f32 * 6.8 + 34.0).max(76.0);
    if telemetry.is_empty() || wanted > room {
        0.0
    } else {
        wanted
    }
}

fn plain(v: &Component) -> Component {
    Component {
        label: v.label.clone(),
        enabled: v.enabled,
        focus: v.focus,
        hover_t: v.hover_t,
        press_t: v.press_t,
        ..Default::default()
    }
}

/// The cards and fixed texts of a column.
pub fn content(c: &mut Canvas, s: &Scene, v: &View, right: bool) {
    captions(c, s, if right { Pane::Right } else { Pane::Center });
    if !right && v.page == PAGE_PREFERENCES && s.information.w > 0.0 {
        c.label(&v.automation_summary, s.information, 11.5, QUIET, false, false);
    }
    if !right && v.page == PAGE_PLAYLISTS && v.playlist_items == 0 {
        let (head, line) = if v.playlist_open {
            ("This playlist is empty", "Pick a picture below, then press Add")
        } else if v.playlist_count > 0 {
            ("No playlist picked", "Choose one above")
        } else {
            ("No playlists yet", "Type a name above, then press Create")
        };
        nothing(c, s.playlist_list_rect, head, line);
    }
}

fn captions(c: &mut Canvas, s: &Scene, pane: Pane) {
    for caption in s.captions.iter().filter(|caption| caption.pane == pane) {
        let r = caption.rect;
        match caption.style {
            CaptionStyle::Card => c.fill(r, CARD, tiles::round(r.h)),
            CaptionStyle::Title => c.label(caption.text, r, 11.5, WHITE, true, false),
            CaptionStyle::Note => c.label(caption.text, r, 10.5, QUIET, false, false),
        }
    }
}

/// Says that a place is empty and what to do about it.
fn nothing(c: &mut Canvas, r: Rect, head: &str, line: &str) {
    let mid = r.y + r.h / 2.0;
    c.label(head, Rect::new(r.x, mid - 21.0, r.w, 21.0), 12.5, WHITE, true, true);
    c.label(line, Rect::new(r.x, mid + 1.0, r.w, 19.0), 10.5, QUIET, false, true);
}

/// Largest rectangle of the screen's shape that fits the free space of the Widgets page.
pub fn desk_screen(area: Rect, ratio: f32) -> Rect {
    let w = area.w.min(area.h * ratio);
    let h = w / ratio;
    Rect::new(area.x + (area.w - w) / 2.0, area.y + (area.h - h) / 2.0, w, h)
}

/// Where a widget is drawn on that screen.
pub fn desk_place(screen: Rect, share: Rect) -> Rect {
    Rect::new(
        screen.x + share.x * screen.w,
        screen.y + share.y * screen.h,
        share.w * screen.w,
        share.h * screen.h,
    )
}

/// The X at the top right of a widget on the preview.
pub fn desk_close(screen: Rect, place: Rect) -> Rect {
    let size = 24.0;
    Rect::new(
        (place.right() + 3.0 - size / 2.0).min(screen.right() - size - 2.0),
        (place.y - 3.0 - size / 2.0).max(screen.y + 2.0),
        size,
        size,
    )
}

/// The handle at the bottom right that changes its size.
pub fn desk_corner(screen: Rect, place: Rect) -> Rect {
    let size = 22.0;
    Rect::new(
        (place.right() + 4.0 - size / 2.0).min(screen.right() - size),
        (place.bottom() + 4.0 - size / 2.0).min(screen.bottom() - size),
        size,
        size,
    )
}

/// The X on a tile of a strip.
pub fn tile_close(tile: Rect) -> Rect {
    Rect::new(tile.right() - 25.0, tile.y + 3.0, 22.0, 22.0)
}

fn close_button(c: &mut Canvas, r: Rect, lit: bool, shown: f32) {
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    c.fill_rgba(r, if lit { WHITE } else { PURE_BLACK }, if lit { 1.0 } else { 0.78 * shown }, r.w / 2.0);
    if !lit {
        c.border_sunlit(r, r.w / 2.0, 1.0, (WHITE, 0.5 * shown), (WHITE, 0.4 * shown), (WHITE, 0.4 * shown));
    }
    if shown > 0.5 {
        close_icon(c, x, y, 4.0, if lit { INK } else { WHITE });
    }
}

/// The widgets where they will sit, over the wallpaper that already fills the page.
fn widget_desk(c: &mut Canvas, area: Rect, v: &View) {
    let screen = c.snapped(desk_screen(area, v.desk_ratio));
    c.fill_rgba(screen, WHITE, 0.05, 14.0);
    c.border_sunlit(screen, 14.0, 1.0, (WHITE, 0.40), (WHITE, 0.24), (WHITE, 0.24));
    c.clip(screen);
    for widget in &v.desk_widgets {
        let place = desk_place(screen, widget.area);
        c.image_fit(&widget.still, place, "fit");
        let ring = Rect::new(place.x - 4.0, place.y - 4.0, place.w + 8.0, place.h + 8.0);
        if widget.picked {
            c.border(ring, WHITE, 1.6, 8.0);
        } else if widget.hover.is_some() {
            c.border_sunlit(ring, 8.0, 1.0, (WHITE, 0.6), (WHITE, 0.5), (WHITE, 0.5));
        }
    }
    if let Some((on_x, on_y)) = v.guides {
        let (x, y) = (screen.x + screen.w / 2.0, screen.y + screen.h / 2.0);
        for (line, on) in [
            (Rect::new(x - 0.5, screen.y, 1.0, screen.h), on_x),
            (Rect::new(screen.x, y - 0.5, screen.w, 1.0), on_y),
        ] {
            c.fill_rgba(line, WHITE, if on { 1.0 } else { 0.32 }, 0.0);
        }
    }
    for widget in &v.desk_widgets {
        let place = desk_place(screen, widget.area);
        if v.guides.is_some() {
            continue;
        }
        if !widget.locked && (widget.picked || widget.hover.is_some()) {
            let grip = desk_corner(screen, place);
            let lit = widget.hover == Some(DeskSpot::Corner);
            let side = if lit { 12.0 } else { 10.0 };
            let knob = Rect::new(
                grip.x + (grip.w - side) / 2.0,
                grip.y + (grip.h - side) / 2.0,
                side,
                side,
            );
            c.fill(knob, WHITE, 3.0);
            c.border(knob, INK, 1.0, 3.0);
        }
        if widget.hover.is_some() {
            close_button(c, desk_close(screen, place), widget.hover == Some(DeskSpot::Close), 1.0);
        }
    }
    c.unclip();
    if v.desk_widgets.is_empty() {
        let text = Rect::new(screen.x, screen.y + screen.h / 2.0 - 16.0, screen.w, 32.0);
        let pill = Rect::new(screen.x + screen.w / 2.0 - 110.0, text.y, 220.0, text.h);
        c.fill_rgba(pill, PURE_BLACK, 0.72, 16.0);
        c.label("No widgets on the desktop", pill, 11.5, WHITE, false, true);
    }
}

/// Texts of the strip along the bottom of the Widgets page.
fn widget_strip(c: &mut Canvas, s: &Scene, v: &View) {
    let info = s.information;
    if s.preview.w <= 0.0 {
        if !v.widgets_error.is_empty() {
            c.fill(info, CARD, tiles::round(info.h));
            c.label(&v.widgets_error, Rect::new(info.x + 14.0, info.y, info.w - 20.0, info.h), 11.0, WHITE, false, false);
        }
        return;
    }
    let stage = s.preview;
    c.fill(stage, tiles::HOLLOW, 14.0);
    let inside = Rect::new(stage.x + 8.0, stage.y + 8.0, stage.w - 16.0, stage.h - 16.0);
    if let Some(still) = &v.widget_preview {
        c.image_fit(still, inside, "fit");
    } else {
        c.symbol('\u{F246}', stage, 30.0, QUIET);
    }
    let text = Rect::new(info.x, info.y, info.w, 40.0);
    let empty = v.widget_preview.is_none();
    let summary = if empty { "Click a widget to see it. Double-click adds it." } else { &v.widget_preview_summary };
    c.label(summary, text, 11.0, QUIET, false, false);
    let below = Rect::new(info.x, info.bottom() - 24.0, info.w, 20.0);
    c.label(&v.widgets_error, below, 10.5, WHITE, false, false);
}

/// A widget to add, only as a picture.
pub fn catalog_tile(c: &mut Canvas, r: Rect, v: &Component, added: bool) {
    let radius = tiles::round(r.h);
    c.fill(r, mix(CARD, tiles::TILE, v.hover_t), radius);
    if let Some(image) = &v.image {
        c.image_fit(image, Rect::new(r.x + 8.0, r.y + 8.0, r.w - 16.0, r.h - 16.0), "fit");
    }
    if added {
        let (x, y) = (r.right() - 13.0, r.y + 13.0);
        c.dot(x, y, 8.0, WHITE);
        c.symbol('\u{E73E}', Rect::new(x - 8.0, y - 8.0, 16.0, 16.0), 9.0, INK);
    }
    if v.selected {
        c.border(r, WHITE, 2.4, radius);
    } else if v.focus {
        c.border(r, WHITE, 1.4, radius);
    }
}

/// One of your widgets, or one app of the wheel, in the strip.
pub fn widget_tile(c: &mut Canvas, r: Rect, v: &Component, state: &str) {
    let named = v.id == 440 || v.selected || !state.is_empty();
    let radius = tiles::round(r.h);
    c.fill(r, mix(CARD, tiles::TILE, v.hover_t), radius);
    if let Some(image) = &v.image {
        let below = if named { 36.0 } else { 14.0 };
        let mut place = Rect::new(r.x + 10.0, r.y + 7.0, r.w - 20.0, r.h - below);
        if v.id == 440 {
            place = Rect::new(r.x + (r.w - 34.0) / 2.0, r.y + 16.0, 34.0, 34.0);
        }
        c.image_fit(image, place, "fit");
    }
    let name = Rect::new(r.x + 8.0, r.bottom() - 27.0, r.w - 16.0, 20.0);
    let hidden = !state.is_empty();
    let text = if hidden { format!("{state} · {}", v.label) } else { v.label.clone() };
    if named {
        c.label(&text, name, 10.0, if hidden { QUIET } else { WHITE }, v.selected, true);
    }
    if v.selected {
        c.border(r, WHITE, 2.4, radius);
    } else if v.focus {
        c.border(r, WHITE, 1.4, radius);
    }
    if v.hover_t > 0.0 {
        close_button(c, tile_close(r), v.close, v.hover_t);
    }
}

/// A page on the web.
fn link(c: &mut Canvas, r: Rect, v: &Component, left: f32, name: &str, line: &str) {
    let blank = Component { label: String::new(), ..plain(v) };
    tiles::button(c, r, &blank);
    let (x, w) = (r.x + left, r.w - left - 34.0);
    let mid = r.y + r.h / 2.0;
    c.label(name, Rect::new(x, mid - 19.0, w, 19.0), 11.5, WHITE, true, false);
    c.label(line, Rect::new(x, mid, w, 17.0), 9.5, QUIET, false, false);
    c.symbol('\u{E8A7}', Rect::new(r.right() - 32.0, r.y, 20.0, r.h), 12.0, mix(QUIET, WHITE, v.hover_t));
}

/// A living wallpaper to pick.
pub fn scene_tile(c: &mut Canvas, r: Rect, v: &Component, name: &str) {
    let radius = tiles::round(r.h);
    c.fill(r, CARD, radius);
    if let Some(image) = &v.image {
        c.image_rounded(image, r, radius);
    }
    let strip = Rect::new(r.x + 6.0, r.bottom() - 25.0, r.w - 12.0, 20.0);
    c.fill_rgba(strip, PURE_BLACK, 0.72, 10.0);
    c.label(name, strip, 10.0, WHITE, true, true);
    if v.selected || v.focus {
        c.border(r, WHITE, if v.selected { 3.0 } else { 1.6 }, radius);
    } else if v.hover_t > 0.0 {
        c.border(r, mix(CARD, WHITE, v.hover_t), 1.6, radius);
    }
}

pub fn source_row(c: &mut Canvas, r: Rect, v: &Component, source: &WallpaperSource) {
    link(c, r, v, 14.0, source.name, source.subtitle);
}

/// Where a slider stands, as a share of its bar.
pub fn slider_share(v: &Component) -> f32 {
    if v.id == 248 {
        speed_fraction(v.value) as f32
    } else {
        (v.value - v.low) as f32 / (v.high - v.low).max(1) as f32
    }
}

/// One picture of the library.
pub fn library_tile(c: &mut Canvas, r: Rect, v: &Component, status: &str) {
    let radius = tiles::round(r.h);
    c.fill(r, CARD, radius);
    if let Some(image) = &v.image {
        c.image_rounded(image, r, radius);
    } else {
        c.symbol('\u{E8B9}', Rect::new(r.x, r.y, r.w, r.h - 14.0), 22.0, QUIET);
    }
    let named = if v.selected || v.focus || v.image.is_none() { 1.0 } else { v.hover_t };
    if named > 0.05 {
        let name = Rect::new(r.x + 7.0, r.bottom() - 32.0, r.w - 14.0, 25.0);
        c.fill_rgba(name, PURE_BLACK, 0.80 * named, 11.0);
        if named > 0.5 {
            let text = Rect::new(name.x + 9.0, name.y, name.w - 14.0, name.h);
            c.label(short_name(&v.label), text, 9.5, WHITE, v.selected, false);
        }
    }
    if matches!(status, "Playing" | "Current") {
        let (x, y) = (r.right() - 19.0, r.y + 19.0);
        c.dot(x, y, 11.0, WHITE);
        c.symbol('\u{E73E}', Rect::new(x - 11.0, y - 11.0, 22.0, 22.0), 11.0, INK);
    }
    if v.selected {
        c.border(r, WHITE, 3.0, radius);
    } else if v.focus || v.hover_t > 0.0 {
        c.border(r, mix(CARD, WHITE, v.hover_t.max(if v.focus { 1.0 } else { 0.0 })), 1.6, radius);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UpdateModalLayout {
    pub card: Rect,
    pub close: Rect,
    pub download: Rect,
    pub later: Rect,
}

pub fn update_modal_layout(win_w: f32, win_h: f32) -> UpdateModalLayout {
    let card_w = (win_w - 48.0).clamp(360.0, 580.0);
    let card_h = (win_h - 48.0).clamp(300.0, 424.0);
    let x = ((win_w - card_w) * 0.5).max(16.0);
    let y = ((win_h - card_h) * 0.5).max(16.0);
    let card = Rect::new(x, y, card_w, card_h);
    let close = Rect::new(card.right() - 52.0, card.y + 18.0, 34.0, 34.0);
    let btn_y = card.bottom() - 62.0;
    let wide = card_w - 44.0;
    let later = Rect::new(card.x + 18.0, btn_y, wide * 0.34, 44.0);
    let download = Rect::new(later.right() + 8.0, btn_y, wide * 0.66, 44.0);
    UpdateModalLayout {
        card,
        close,
        download,
        later,
    }
}

/// Returns:
pub fn update_modal_hit(x: f32, y: f32, win_w: f32, win_h: f32) -> i32 {
    let m = update_modal_layout(win_w, win_h);
    if m.download.contains(x, y) {
        1
    } else if m.later.contains(x, y) {
        2
    } else if m.close.contains(x, y) {
        3
    } else if m.card.contains(x, y) {
        0
    } else {
        -1
    }
}

/// How far an update is.
#[derive(Clone, Debug, PartialEq)]
pub enum UpdateStep {
    Ready,
    Getting(u32),
    Starting,
    Failed(String),
}

pub fn update_modal(
    c: &mut Canvas,
    win_w: f32,
    win_h: f32,
    info: &rutova_core::updates::UpdateInfo,
    step: &UpdateStep,
    hover_hit: i32,
    pressed_hit: i32,
) {
    let m = update_modal_layout(win_w, win_h);
    c.offset(0.0, 0.0);
    c.fill_rgba(Rect::new(0.0, 0.0, win_w, win_h), PURE_BLACK, 0.66, 0.0);
    c.fill(m.card, CARD, 22.0);
    let (x, w) = (m.card.x + 26.0, m.card.w - 52.0);
    let short = rutova_core::updates::short_version(&info.version);
    let title = Rect::new(x, m.card.y + 20.0, w - 44.0, 34.0);
    c.label(&format!("Rutova {short} is ready"), title, 21.0, WHITE, true, false);

    let mut lines: Vec<&str> = std::iter::once(info.notes.trim())
        .chain(info.details.iter().map(String::as_str))
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        lines.push("Your wallpapers and settings stay as they are.");
    }
    for (index, line) in lines.into_iter().enumerate() {
        let y = m.card.y + 72.0 + index as f32 * 32.0;
        if y + 28.0 > m.download.y - 36.0 {
            break;
        }
        c.dot(x + 4.0, y + 12.0, 3.0, QUIET);
        c.label(line, Rect::new(x + 18.0, y, w - 18.0, 24.0), 12.0, WHITE, false, false);
    }

    let (note, main, busy) = match step {
        UpdateStep::Ready => (String::new(), "Update now".to_string(), false),
        UpdateStep::Getting(done) => (
            "Rutova closes and opens again by itself.".into(),
            format!("Downloading {done}%"),
            true,
        ),
        UpdateStep::Starting => ("Rutova closes and opens again by itself.".into(), "Installing…".into(), true),
        UpdateStep::Failed(why) => (why.clone(), "Try again".into(), false),
    };
    c.label(&note, Rect::new(x, m.download.y - 32.0, w, 22.0), 11.5, QUIET, false, false);
    for (spot, r, id, label) in [
        (1, m.download, 0, main.as_str()),
        (2, m.later, 0, if busy { "Cancel" } else { "Later" }),
        (3, m.close, 290, ""),
    ] {
        let share = |hit: i32| if hit == spot { 1.0 } else { 0.0 };
        let button = Component {
            id,
            label: label.into(),
            enabled: spot != 1 || !busy,
            primary: spot == 1,
            hover_t: share(hover_hit),
            press_t: share(pressed_hit),
            ..Default::default()
        };
        tiles::button(c, r, &button);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_and_accent_stand_out_from_their_backgrounds() {
        let luminance = |color: u32| {
            let channel = |shift: u32| {
                let v = f64::from((color >> shift) & 0xFF) / 255.0;
                if v <= 0.03928 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
        };
        let contrast = |a: u32, b: u32| {
            let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
            a.max(b) / a.min(b)
        };
        for back in [CARD, tiles::TILE, tiles::HOLLOW, RAISED, RAISED_LOW, GROUND] {
            assert!(contrast(WHITE, back) >= 7.0, "text on 0x{back:06X}");
            assert!(contrast(QUIET, back) >= 4.5, "small text on 0x{back:06X}");
        }
        assert!(contrast(INK, WHITE) >= 7.0);
    }

    #[test]
    fn update_modal_layout_fits_and_separates_hit_zones() {
        for &(w, h) in &[(1100.0, 660.0), (1440.0, 860.0)] {
            let m = super::update_modal_layout(w, h);
            assert!(m.card.x >= 16.0 && m.card.y >= 16.0);
            assert!(m.card.right() <= w - 16.0 && m.card.bottom() <= h - 16.0);
            assert!(m.card.contains(m.download.x + 1.0, m.download.y + 1.0));
            assert!(m.card.contains(m.later.x + 1.0, m.later.y + 1.0));
            assert!(m.card.contains(m.close.x + 1.0, m.close.y + 1.0));
            assert!(m.later.right() < m.download.x);
            assert_eq!(
                super::update_modal_hit(m.download.x + 5.0, m.download.y + 5.0, w, h),
                1
            );
            assert_eq!(
                super::update_modal_hit(m.later.x + 5.0, m.later.y + 5.0, w, h),
                2
            );
            assert_eq!(
                super::update_modal_hit(m.close.x + 5.0, m.close.y + 5.0, w, h),
                3
            );
            assert_eq!(super::update_modal_hit(2.0, 2.0, w, h), -1);
        }
    }
}
