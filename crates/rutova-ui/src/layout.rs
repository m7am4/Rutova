//! Pure DIP geometry:

use crate::wallpaper_sources::WallpaperSources;

pub use rutova_draw::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Shell,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy)]
pub struct Placement {
    pub id: i32,
    pub pane: Pane,
    pub rect: Rect,
    pub visible: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptionStyle {
    Title,
    Note,
    Card,
}

/// Fixed text and cards, placed together with their controls.
#[derive(Debug, Clone, Copy)]
pub struct Caption {
    pub pane: Pane,
    pub rect: Rect,
    pub text: &'static str,
    pub style: CaptionStyle,
}

#[derive(Debug, Clone, Default)]
pub struct Scene {
    pub width: f32,
    pub height: f32,
    pub footer_y: f32,
    pub center_height: f32,
    pub right_height: f32,
    pub header_left: f32,
    pub header_right: f32,
    pub list_y: f32,
    pub list_h: f32,
    pub playlist_list_rect: Rect,
    pub top_bar: Rect,
    pub stage: Rect,
    pub strip: Rect,
    pub panel: Rect,
    pub center: Rect,
    pub right: Rect,
    pub preview: Rect,
    pub desk: Rect,
    pub information: Rect,
    pub controls: Vec<Placement>,
    pub captions: Vec<Caption>,
}

pub const PAGE_WALLPAPER: i32 = 0;
pub const PAGE_PLAYLISTS: i32 = 1;
pub const PAGE_PREFERENCES: i32 = 2;
pub const PAGE_DESKTOP: i32 = 3;
pub const PAGE_WIDGETS: i32 = 4;
pub const PAGE_SEARCH: i32 = 5;
pub const PAGE_COUNT: i32 = 6;
pub const INSPECTOR_TAB_DISPLAY: i32 = 0;
pub const INSPECTOR_TAB_MOTION: i32 = 1;
pub const INSPECTOR_TAB_PICTURE: i32 = 2;
pub const INSPECTOR_TAB_SOUND: i32 = 3;
pub const DESKTOP_TAB_TASKBAR: i32 = 0;
pub const DESKTOP_TAB_START_MENU: i32 = 1;
pub const DESKTOP_TAB_STATS: i32 = 2;
pub const DESKTOP_TAB_WHEEL: i32 = 3;
/// The Taskbar tab while the top bar is on.
pub const DESKTOP_TAB_TOP: i32 = 4;
pub const SETTINGS_TAB_GENERAL: i32 = 0;
pub const SETTINGS_TAB_PAUSE: i32 = 1;
pub const SETTINGS_TAB_DAY: i32 = 2;
pub const SETTINGS_TAB_LIGHTER: i32 = 3;
pub const SETTINGS_TAB_ABOUT: i32 = 4;
pub const WIDGETS_TAB_ADD: i32 = 0;
pub const WIDGETS_TAB_MINE: i32 = 1;
pub const WALLPAPER_SOURCE_BASE: i32 = 320;
pub const UPDATE_BUTTON: i32 = 295;
pub const UPDATE_CHECK: i32 = 297;
pub const APP_FOLDER: i32 = 292;
pub const SETTINGS_FOLDER: i32 = 293;
pub const COPIES_FOLDER: i32 = 294;
pub const ZOOM_OUT_BUTTON: i32 = 298;
pub const ZOOM_IN_BUTTON: i32 = 299;
pub const INSPECTOR_TAB_BASE: i32 = 265;
pub const DESKTOP_APPLY_BUTTON: i32 = 560;
pub const DESKTOP_UNDO_BUTTON: i32 = 561;
pub const DESKTOP_WHEEL_TAB_BUTTON: i32 = 562;
pub const ADJUST_BUTTON: i32 = 563;
pub const RESET_BUTTON: i32 = 564;
pub const TOP_BAR_ON: i32 = 580;
/// Logo, app name, menus, date, battery, Wi-Fi, sound, search, quick settings, seconds, clock in the middle, all screens.
pub const TOP_BAR_PARTS: [i32; 12] = [581, 582, 583, 596, 584, 585, 593, 594, 595, 597, 598, 599];
pub const TOP_BAR_SHAPES: [i32; 3] = [586, 587, 588];
/// Name and bar of the sliders for darkness and size.
pub const TOP_BAR_DARK: (i32, i32) = (589, 590);
pub const TOP_BAR_SIZE: (i32, i32) = (591, 592);
pub const SETTINGS_TAB_BASE: i32 = 570;
pub const WIDGETS_TAB_BASE: i32 = 575;
pub const TASKBAR_CUSTOM: i32 = 424;
pub const START_CUSTOM: i32 = 479;
pub const WIDGET_CUSTOM: i32 = 540;
pub const WIDGET_CHOICE_BASE: i32 = 541;
pub const WIDGET_CHOICES: i32 = 4;
pub const SEARCH_ON: i32 = 600;
pub const SEARCH_SHORTCUT: i32 = 601;
pub const SEARCH_CHANGE: i32 = 602;
pub const SEARCH_PROBLEM: i32 = 603;
pub const SEARCH_FREE_BASE: i32 = 604;
pub const SEARCH_NORMAL: i32 = 607;
pub const SEARCH_LARGE: i32 = 608;
pub const SEARCH_FULL: i32 = 609;
pub const SEARCH_COMPACT: i32 = 610;
pub const SEARCH_ENGINE: i32 = 611;
pub const SEARCH_LIST: i32 = 612;
pub const SEARCH_REMOVE: i32 = 613;
pub const SEARCH_CLEAR: i32 = 614;
pub const SEARCH_KEEP: i32 = 615;
pub const SEARCH_GAP: i32 = 617;
pub const SEARCH_TAB_BASE: i32 = 618;
pub const SEARCH_THEME: i32 = 620;
pub const SEARCH_HYPER: i32 = 621;
pub const SEARCH_HYPER_KEYS: i32 = 622;
pub const SEARCH_HYPER_TAP: i32 = 623;
pub const SEARCH_SCRIPTS: i32 = 624;
pub const SEARCH_NO_SCRIPTS: i32 = 625;
pub const SEARCH_SNOOZE: i32 = 626;
pub const SEARCH_SOUND: i32 = 627;
pub const SEARCH_WIN: i32 = 628;
pub const SEARCH_WIN_START: i32 = 629;
pub const SEARCH_ONLINE: i32 = 630;
pub const INSPECTOR_CLOSED: i32 = -1;
pub const LIBRARY_TILE_W: f32 = 148.0;
pub const PLAYLIST_ROW_HEIGHT: f32 = 40.0;
pub const WGT_CATALOG_ROW_HEIGHT: f32 = 108.0;
pub const WGT_CATALOG_COLUMNS: i32 = 3;

pub const EDGE: f32 = 16.0;
pub const TOP_H: f32 = 44.0;
const GAP: f32 = 8.0;
const RESET_W: f32 = 82.0;
const TABS_H: f32 = 44.0;
const FIRST: f32 = TABS_H + 10.0;
const CONTENT_TOP: f32 = 72.0;
const DOCK_H: f32 = 52.0;
const DOCK_OPEN_W: f32 = 146.0;
const UPDATE_W: f32 = 150.0;
const DOCK_GAP: f32 = 10.0;
const FOOT_H: f32 = 50.0;
const FOOT: f32 = FOOT_H + 8.0;
const PANEL_PAD: f32 = 12.0;
const INSET: f32 = 14.0;
pub const MIN_W: f32 = 1040.0;
pub const MIN_H: f32 = 580.0;
const PAD: f32 = 16.0;

/// Left edge and width of one of `count` equal parts of a row.
fn part(width: f32, count: usize, index: usize) -> (f32, f32) {
    let w = (width - GAP * (count as f32 - 1.0)) / count as f32;
    (index as f32 * (w + GAP), w)
}

/// Controls that only carry the text of a slider or drop-down list, which draws it itself.
fn text_only(id: i32) -> bool {
    matches!(id, 407 | 589 | 591 | 422 | 438 | 448 | 454 | 457 | 468 | 477 | 530 | 532 | 262 | 225..=229)
}

struct Page {
    scene: Scene,
}

impl Page {
    fn put(&mut self, id: i32, pane: Pane, x: f32, y: f32, w: f32, h: f32) {
        let choice = (WIDGET_CHOICE_BASE..WIDGET_CHOICE_BASE + WIDGET_CHOICES).contains(&id);
        self.scene.controls.push(Placement {
            id,
            pane,
            rect: Rect::new(x, y, w, h),
            visible: id != UPDATE_BUTTON && !choice && !text_only(id),
        });
    }

    /// Equal tiles side by side.
    fn row(&mut self, ids: &[i32], pane: Pane, x: f32, y: f32, width: f32, h: f32) {
        for (index, &id) in ids.iter().enumerate() {
            let (at, w) = part(width, ids.len(), index);
            self.put(id, pane, x + at, y, w, h);
        }
    }

    fn slider(&mut self, (label, slider): (i32, i32), pane: Pane, x: f32, y: f32, w: f32, h: f32) {
        self.put(label, pane, x, y, w, h);
        self.put(slider, pane, x, y, w, h);
    }

    fn say(&mut self, pane: Pane, rect: Rect, text: &'static str, style: CaptionStyle) {
        self.scene.captions.push(Caption { pane, rect, text, style });
    }

    fn card(&mut self, pane: Pane, x: f32, y: f32, w: f32, h: f32) {
        self.say(pane, Rect::new(x, y, w, h), "", CaptionStyle::Card);
    }

    fn tabs(&mut self, ids: &[i32], pane: Pane, x: f32, y: f32, w: f32, h: f32) {
        self.card(pane, x, y, w, h);
        let each = (w - 12.0) / ids.len() as f32;
        for (index, &id) in ids.iter().enumerate() {
            self.put(id, pane, x + 6.0 + index as f32 * each, y, each, h);
        }
    }

    /// A card with a name and a few answers to pick from.
    fn choice(&mut self, name: &'static str, ids: &[i32], pane: Pane, x: f32, y: f32, w: f32) {
        self.card(pane, x, y, w, CHOICE_H);
        let line = Rect::new(x + PAD, y + 9.0, w - 2.0 * PAD, 20.0);
        self.say(pane, line, name, CaptionStyle::Title);
        self.row(ids, pane, x + 8.0, y + 36.0, w - 16.0, CHOICE_H - 44.0);
    }

    /// Filter, search box, order, and the tools for the picked picture.
    fn library_tools(&mut self, strip: Rect, y: f32, tools: &[i32]) {
        let shell = Pane::Shell;
        self.tabs(&[196, 197, 198], shell, strip.x, y, 252.0, TOOL_H);
        self.put(140, shell, strip.x + 260.0, y, 190.0, TOOL_H);
        self.put(141, shell, strip.x + 458.0, y, 140.0, TOOL_H);
        let mut x = strip.right() - tools.len() as f32 * (TOOL_H + 6.0) + 6.0;
        for &id in tools {
            self.put(id, shell, x, y, TOOL_H, TOOL_H);
            x += TOOL_H + 6.0;
        }
    }
}

const TOOL_H: f32 = 38.0;
const CHOICE_H: f32 = 84.0;

// ---- Screens ----

pub const SCREEN_BASE: i32 = 700;
pub const MOST_SCREENS: usize = 8;
pub const SCREEN_MODE_BASE: i32 = 277;
pub const PHOTO_ENHANCE: i32 = 270;
pub const MUSIC_MOVES: i32 = 271;
const SCREENS_H: f32 = 108.0;

/// The screens as small pictures, placed like they stand on the desk.
pub fn screen_places(area: Rect, screens: &[[i32; 4]]) -> Vec<Rect> {
    let edge = |at: usize| screens.iter().map(move |s| s[at] as f32);
    let (left, top) = (edge(0).fold(f32::MAX, f32::min), edge(1).fold(f32::MAX, f32::min));
    let (right, bottom) = (edge(2).fold(f32::MIN, f32::max), edge(3).fold(f32::MIN, f32::max));
    let (w, h) = ((right - left).max(1.0), (bottom - top).max(1.0));
    let scale = (area.w / w).min(area.h / h);
    let (x, y) = (area.x + (area.w - w * scale) / 2.0, area.y + (area.h - h * scale) / 2.0);
    screens
        .iter()
        .map(|s| {
            let place = |at: usize| s[at] as f32;
            Rect::new(
                x + (place(0) - left) * scale + 2.0,
                y + (place(1) - top) * scale + 2.0,
                ((place(2) - place(0)) * scale - 4.0).max(4.0),
                ((place(3) - place(1)) * scale - 4.0).max(4.0),
            )
        })
        .collect()
}

/// The wallpaper library and the playback bar belong to these pages only.
pub fn layout(width: f32, height: f32, page: i32, inspector_tab: i32, screens: &[[i32; 4]]) -> Scene {
    use Pane::Shell;

    let order = [
        PAGE_WALLPAPER,
        PAGE_DESKTOP,
        PAGE_WIDGETS,
        PAGE_SEARCH,
        PAGE_PLAYLISTS,
        PAGE_PREFERENCES,
    ];
    let dock_w = 5.0 * (DOCK_H + DOCK_GAP) + DOCK_OPEN_W;
    let dock = Rect::new((width - dock_w) / 2.0, height - 14.0 - DOCK_H, dock_w, DOCK_H);
    let floor = dock.y - 12.0;
    let room = floor - CONTENT_TOP;
    let adjusting = page == PAGE_WALLPAPER && inspector_tab != INSPECTOR_CLOSED;
    let wheel = page == PAGE_DESKTOP && inspector_tab == DESKTOP_TAB_WHEEL;

    let panel_w = match page {
        PAGE_WALLPAPER if adjusting => 384.0,
        PAGE_DESKTOP | PAGE_WIDGETS => (width * 0.39).clamp(440.0, 500.0),
        _ => 0.0,
    };
    let panel = if panel_w > 0.0 {
        Rect::new(width - EDGE - panel_w, EDGE, panel_w, floor - EDGE)
    } else {
        Rect::default()
    };
    let stage = match page {
        PAGE_WALLPAPER | PAGE_DESKTOP | PAGE_WIDGETS => {
            let right = if panel_w > 0.0 { panel.x - 12.0 } else { width - EDGE };
            Rect::new(EDGE, EDGE, right - EDGE, floor - EDGE)
        }
        _ => Rect::default(),
    };
    let on_stage = Rect::new(stage.x + INSET, stage.y + INSET, stage.w - 2.0 * INSET, stage.h - 2.0 * INSET);
    let inner = Rect::new(
        panel.x + PANEL_PAD,
        panel.y + PANEL_PAD,
        (panel_w - 2.0 * PANEL_PAD).max(0.0),
        (panel.h - 2.0 * PANEL_PAD).max(0.0),
    );
    let foot = if wheel { 0.0 } else { FOOT };
    let body = Rect { h: (inner.h - foot).max(0.0), ..inner };
    let columns = |most: f32, share: f32, h: f32| {
        let w = (width - 2.0 * EDGE).min(most);
        let (x, left) = ((width - w) / 2.0, ((w - 14.0) * share).round());
        (
            Rect::new(x, CONTENT_TOP, left, h),
            Rect::new(x + left + 14.0, CONTENT_TOP, w - 14.0 - left, h),
        )
    };
    let (center, right) = match page {
        PAGE_WALLPAPER => (Rect::default(), body),
        PAGE_DESKTOP | PAGE_WIDGETS => (body, Rect::default()),
        PAGE_PREFERENCES => {
            let w = (width - 2.0 * EDGE).min(760.0);
            (Rect::new((width - w) / 2.0, CONTENT_TOP, w, room), Rect::default())
        }
        PAGE_SEARCH => columns(1180.0, 0.58, room),
        _ => columns(width, 0.60, room - 160.0),
    };
    let (cw, rw) = (center.w, right.w);

    let mut p = Page {
        scene: Scene {
            width,
            height,
            footer_y: floor,
            top_bar: if stage.w > 0.0 {
                Rect::new(on_stage.x, on_stage.y, 212.0, TOP_H)
            } else {
                Rect::new(EDGE, EDGE, 212.0, TOP_H)
            },
            stage,
            panel,
            center,
            right,
            ..Default::default()
        },
    };

    let mut x = dock.x;
    for id in order {
        let w = if id == page { DOCK_OPEN_W } else { DOCK_H };
        p.put(180 + id, Shell, x, dock.y, w, DOCK_H);
        x += w + DOCK_GAP;
    }
    let bar = p.scene.top_bar;
    p.put(ZOOM_OUT_BUTTON, Shell, bar.x + 132.0, bar.y + 5.0, 34.0, 34.0);
    p.put(ZOOM_IN_BUTTON, Shell, bar.x + 172.0, bar.y + 5.0, 34.0, 34.0);
    p.scene.header_left = p.scene.top_bar.right() + 10.0;
    p.scene.header_right = if stage.w > 0.0 { on_stage.right() } else { width - EDGE };
    p.put(UPDATE_BUTTON, Shell, EDGE, dock.y + 4.0, UPDATE_W, DOCK_H - 8.0);

    let foot_y = inner.bottom() - FOOT_H;
    let under_bar = bar.bottom() + 12.0;
    match page {
        PAGE_WALLPAPER => {
            let title_floor = if adjusting {
                p.put(ADJUST_BUTTON, Shell, inner.x, foot_y, 104.0, FOOT_H);
                p.put(RESET_BUTTON, Shell, inner.x + 112.0, foot_y, RESET_W, FOOT_H);
                p.put(101, Shell, inner.x + 202.0, foot_y, inner.w - 202.0, FOOT_H);
                adjust(&mut p, rw, inspector_tab, screens);
                on_stage.bottom() + 6.0
            } else {
                let strip = Rect::new(on_stage.x, on_stage.bottom() - 114.0, on_stage.w, 118.0);
                p.scene.strip = strip;
                let (y, h) = (strip.y + 2.0, 108.0);
                let mut x = strip.right();
                for (id, w) in [(101, 112.0), (ADJUST_BUTTON, 104.0), (0, 116.0), (100, 104.0)] {
                    x -= w;
                    if id == 0 {
                        p.put(102, Shell, x, y, w, (h - GAP) / 2.0);
                        p.put(103, Shell, x, y + (h + GAP) / 2.0, w, (h - GAP) / 2.0);
                    } else {
                        p.put(id, Shell, x, y, w, h);
                    }
                    x -= GAP;
                }
                p.scene.list_y = strip.y;
                p.scene.list_h = strip.h;
                p.put(110, Shell, strip.x, strip.y, x - strip.x, strip.h);
                let tools = strip.y - TOOL_H - 10.0;
                p.library_tools(strip, tools, &[142, 143, 144, 145, 111, 175]);
                tools
            };
            let info = Rect::new(on_stage.x + 4.0, title_floor - 104.0, on_stage.w - 4.0, 94.0);
            p.scene.information = info;
            let state_w = 190.0f32.min(info.w * 0.45);
            p.put(108, Shell, info.x + 14.0, info.y + 69.0, state_w, 20.0);
            let x = info.x + 22.0 + state_w;
            p.put(109, Shell, x, info.y + 69.0, (info.right() - x).max(40.0), 20.0);
        }
        PAGE_PLAYLISTS => playlists(&mut p, floor),
        PAGE_DESKTOP => {
            p.scene.preview = Rect::new(10.0, 64.0, stage.w - 20.0, stage.h - 74.0);
            p.scene.desk = Rect::new(on_stage.x, under_bar, on_stage.w, on_stage.bottom() - 162.0 - under_bar);
            if wheel {
                let strip = Rect::new(on_stage.x, on_stage.bottom() - 146.0, on_stage.w, 150.0);
                p.scene.strip = strip;
                let mut x = strip.x;
                for (id, w) in [(441, 70.0), (442, 84.0), (443, 108.0)] {
                    p.put(id, Shell, x, strip.y, w, TOOL_H);
                    x += w + GAP;
                }
                let mut x = strip.right();
                for (id, w) in [(450, 62.0), (445, 76.0), (444, 86.0)] {
                    x -= w;
                    p.put(id, Shell, x, strip.y, w, TOOL_H);
                    x -= GAP;
                }
                p.put(440, Shell, strip.x, strip.y + 46.0, strip.w, 104.0);
            } else {
                p.scene.information = Rect::new(on_stage.x, under_bar, on_stage.w.min(460.0), 46.0);
                p.put(DESKTOP_APPLY_BUTTON, Shell, inner.x, foot_y, inner.w - 196.0, FOOT_H);
                p.put(DESKTOP_UNDO_BUTTON, Shell, inner.right() - 188.0, foot_y, 98.0, FOOT_H);
                let reset = match inspector_tab {
                    DESKTOP_TAB_START_MENU => 463,
                    DESKTOP_TAB_STATS => 482,
                    _ => 401,
                };
                p.put(reset, Shell, inner.right() - 82.0, foot_y, 82.0, FOOT_H);
            }
            desktop(&mut p, cw, inspector_tab);
        }
        PAGE_WIDGETS => {
            p.put(DESKTOP_APPLY_BUTTON, Shell, inner.x, foot_y, inner.w - 196.0, FOOT_H);
            p.put(DESKTOP_UNDO_BUTTON, Shell, inner.right() - 188.0, foot_y, 98.0, FOOT_H);
            p.put(RESET_BUTTON, Shell, inner.right() - RESET_W, foot_y, RESET_W, FOOT_H);
            let strip = Rect::new(on_stage.x, on_stage.bottom() - 150.0, on_stage.w, 150.0);
            p.scene.strip = strip;
            p.scene.desk = Rect::new(on_stage.x, under_bar, strip.w, strip.y - 12.0 - under_bar);
            widgets(&mut p, strip, inspector_tab == WIDGETS_TAB_MINE);
        }
        PAGE_SEARCH => search(&mut p, inspector_tab == 1),
        _ => settings(&mut p, cw, inspector_tab),
    }
    p.scene
}

/// The Adjust column of the Wallpaper page; each tab holds a single topic.
fn adjust(p: &mut Page, w: f32, tab: i32, screens: &[[i32; 4]]) {
    let pane = Pane::Right;
    let tabs = [0, 1, 2, 3].map(|index| INSPECTOR_TAB_BASE + index);
    p.tabs(&tabs, pane, 0.0, 0.0, w, TABS_H);
    p.scene.right_height = match tab {
        INSPECTOR_TAB_MOTION => {
            p.put(248, pane, 0.0, FIRST, w, 50.0);
            p.put(272, pane, 0.0, FIRST + 58.0, w - 98.0, 40.0);
            p.put(249, pane, w - 90.0, FIRST + 58.0, 90.0, 40.0);
            p.choice("Frame rate limit", &[256, 257, 258, 259], pane, 0.0, FIRST + 106.0, w);
            p.choice("Fade between wallpapers", &[273, 274, 275, 276], pane, 0.0, FIRST + 198.0, w);
            FIRST + 282.0
        }
        INSPECTOR_TAB_PICTURE => {
            for index in 0..5 {
                p.slider((225 + index, 130 + index), pane, 0.0, FIRST + index as f32 * 54.0, w, 46.0);
            }
            p.row(&[PHOTO_ENHANCE], pane, 0.0, FIRST + 270.0, w, 70.0);
            FIRST + 340.0
        }
        INSPECTOR_TAB_SOUND => {
            p.slider((262, 261), pane, 0.0, FIRST, w, 50.0);
            p.row(&[260, 263, 264], pane, 0.0, FIRST + 58.0, w, 100.0);
            p.row(&[MUSIC_MOVES], pane, 0.0, FIRST + 166.0, w, 74.0);
            FIRST + 240.0
        }
        _ => {
            p.card(pane, 0.0, FIRST, w, SCREENS_H);
            let area = Rect::new(8.0, FIRST + 8.0, w - 16.0, SCREENS_H - 16.0);
            for (index, place) in screen_places(area, screens).into_iter().take(MOST_SCREENS).enumerate() {
                p.put(SCREEN_BASE + index as i32, pane, place.x, place.y, place.w, place.h);
            }
            let mut y = FIRST + SCREENS_H + GAP;
            if screens.len() > 1 {
                p.row(&[0, 1, 2].map(|index| SCREEN_MODE_BASE + index), pane, 0.0, y, w, 74.0);
                y += 74.0 + GAP;
            }
            p.row(&[245, 246, 247, 254], pane, 0.0, y, w, 74.0);
            y += 74.0 + GAP;
            p.card(pane, 0.0, y, w, 94.0);
            let line = Rect::new(PAD, y + 9.0, w - 2.0 * PAD, 20.0);
            p.say(pane, line, "Get more wallpapers", CaptionStyle::Title);
            let ids: Vec<i32> =
                (0..WallpaperSources::all.len() as i32).map(|index| WALLPAPER_SOURCE_BASE + index).collect();
            p.row(&ids, pane, 8.0, y + 36.0, w - 16.0, 50.0);
            y + 94.0
        }
    };
}

/// The options beside the desktop, one tool on each tab.
fn desktop(p: &mut Page, w: f32, tab: i32) {
    let pane = Pane::Center;
    p.tabs(&[460, 461, 480, DESKTOP_WHEEL_TAB_BUTTON], pane, 0.0, 0.0, w, TABS_H);
    p.scene.center_height = match tab {
        DESKTOP_TAB_START_MENU => {
            p.row(&[465, 466, 467, START_CUSTOM], pane, 0.0, FIRST, w, 78.0);
            p.slider((468, 469), pane, 0.0, FIRST + 86.0, w, 42.0);
            p.slider((477, 478), pane, 0.0, FIRST + 136.0, w, 42.0);
            p.row(&[470, 471, 472], pane, 0.0, FIRST + 186.0, w, 40.0);
            p.row(&[462, 473, 474], pane, 0.0, FIRST + 234.0, w, 74.0);
            p.row(&[475, 476], pane, 0.0, FIRST + 316.0, w, 74.0);
            FIRST + 390.0
        }
        DESKTOP_TAB_STATS => {
            p.row(&[481, 497, 498], pane, 0.0, FIRST, w, 84.0);
            let left = (w * 0.44).round();
            for index in 0..5 {
                let y = FIRST + 92.0 + index as f32 * 50.0;
                p.put(484 + index, pane, 0.0, y, left, 42.0);
                p.put(489 + index, pane, left + GAP, y, w - left - GAP, 42.0);
            }
            p.row(&[494, 495, 496], pane, 0.0, FIRST + 342.0, w, 42.0);
            FIRST + 384.0
        }
        DESKTOP_TAB_WHEEL => {
            let third = part(w, 3, 0).1;
            p.put(430, pane, 0.0, FIRST, third, 84.0);
            let (x, rest) = (third + GAP, w - third - GAP);
            p.put(447, pane, x, FIRST, rest, 46.0);
            p.row(&[456, 431], pane, x, FIRST + 52.0, rest, 32.0);
            p.choice("Pick an app by", &[432, 433, 434], pane, 0.0, FIRST + 92.0, w);
            for (index, (label, slider)) in [(454, 455), (438, 439), (448, 449)].into_iter().enumerate() {
                p.slider((label, slider), pane, 0.0, FIRST + 184.0 + index as f32 * 48.0, w, 40.0);
            }
            p.put(457, pane, 0.0, FIRST + 328.0, w, 54.0);
            p.put(437, pane, 0.0, FIRST + 328.0, w, 54.0);
            p.row(&[435, 436, 452, 453], pane, 0.0, FIRST + 390.0, w, 78.0);
            FIRST + 468.0
        }
        DESKTOP_TAB_TOP => {
            p.row(&TOP_BAR_SHAPES, pane, 0.0, FIRST, w, 70.0);
            let (right, half) = part(w, 2, 1);
            p.slider(TOP_BAR_DARK, pane, 0.0, FIRST + 77.0, half, 40.0);
            p.slider(TOP_BAR_SIZE, pane, right, FIRST + 77.0, half, 40.0);
            for (index, four) in TOP_BAR_PARTS.chunks(4).enumerate() {
                p.row(four, pane, 0.0, FIRST + 124.0 + index as f32 * 77.0, w, 70.0);
            }
            p.put(TOP_BAR_ON, pane, 0.0, FIRST + 355.0, w, 70.0);
            FIRST + 425.0
        }
        _ => {
            p.row(&[402, 403, 404], pane, 0.0, FIRST, w, 70.0);
            p.row(&[405, 406, TASKBAR_CUSTOM], pane, 0.0, FIRST + 77.0, w, 70.0);
            let (right, half) = part(w, 2, 1);
            p.slider((407, 408), pane, 0.0, FIRST + 154.0, half, 40.0);
            p.slider((422, 423), pane, right, FIRST + 154.0, half, 40.0);
            p.row(&[400, 416, 417], pane, 0.0, FIRST + 201.0, w, 70.0);
            p.row(&[420, 425, 426], pane, 0.0, FIRST + 278.0, w, 70.0);
            p.put(TOP_BAR_ON, pane, 0.0, FIRST + 355.0, w, 70.0);
            FIRST + 425.0
        }
    };
}

fn widgets(p: &mut Page, strip: Rect, mine: bool) {
    use Pane::{Center, Shell};
    let w = p.scene.center.w;
    p.tabs(&[WIDGETS_TAB_BASE, WIDGETS_TAB_BASE + 1], Center, 0.0, 0.0, w, TABS_H);
    if mine {
        p.put(500, Shell, strip.x, strip.y, 164.0, TOOL_H);
        p.put(501, Shell, strip.x + 172.0, strip.y, 96.0, TOOL_H);
        p.put(514, Shell, strip.right() - 104.0, strip.y, 104.0, TOOL_H);
        p.scene.information = Rect::new(strip.x + 280.0, strip.y, strip.w - 396.0, TOOL_H);
        p.put(511, Shell, strip.x, strip.y + 46.0, strip.w, 104.0);

        p.card(Center, 0.0, FIRST, w, 46.0);
        p.put(515, Center, PAD, FIRST, w - 184.0, 46.0);
        p.put(516, Center, w - 158.0, FIRST + 5.0, 152.0, 36.0);
        p.row(&[518, 519, 520, 521, WIDGET_CUSTOM], Center, 0.0, FIRST + 54.0, w, 38.0);
        p.row(&[522, 523, 524, 525, 526, 527], Center, 0.0, FIRST + 100.0, w, 38.0);
        p.row(&[528, 529], Center, 0.0, FIRST + 146.0, w, 56.0);
        let (x, half) = part(w, 2, 1);
        p.slider((530, 531), Center, 0.0, FIRST + 210.0, half, 44.0);
        p.slider((532, 533), Center, x, FIRST + 210.0, half, 44.0);

        let y = FIRST + 262.0;
        p.card(Center, 0.0, y, w, 78.0);
        p.put(534, Center, PAD, y + 7.0, w - 2.0 * PAD, 20.0);
        let (x, inner) = (8.0, w - 16.0);
        p.put(535, Center, x, y + 32.0, inner - 160.0, 38.0);
        p.put(537, Center, x + inner - 154.0, y + 32.0, 80.0, 38.0);
        p.put(538, Center, x + inner - 70.0, y + 32.0, 70.0, 38.0);
        let each = inner / WIDGET_CHOICES as f32;
        for index in 0..WIDGET_CHOICES {
            let at = x + index as f32 * each;
            p.put(WIDGET_CHOICE_BASE + index, Center, at, y + 32.0, each, 38.0);
        }
        p.row(&[512, 513], Center, 0.0, y + 86.0, w, 42.0);
        p.scene.center_height = y + 128.0;
    } else {
        p.card(Shell, strip.x, strip.y, strip.w, strip.h);
        let near = (strip.w * 0.32).clamp(180.0, 300.0);
        p.scene.preview = Rect::new(strip.x + 10.0, strip.y + 10.0, near, strip.h - 20.0);
        let button_w = 176.0;
        let x = strip.right() - 10.0 - button_w;
        p.put(509, Shell, x, strip.y + 10.0, button_w, 76.0);
        p.put(510, Shell, x, strip.y + 94.0, button_w, 46.0);
        let left = p.scene.preview.right() + 16.0;
        let room = x - 14.0 - left;
        p.put(515, Shell, left, strip.y + 20.0, room, 26.0);
        p.scene.information = Rect::new(left, strip.y + 48.0, room, 90.0);

        p.row(&[539, 545, 503, 504, 505, 506, 507], Center, 0.0, FIRST, w, 38.0);
        let top = FIRST + 48.0;
        let rows = ((p.scene.center.h - top) / WGT_CATALOG_ROW_HEIGHT).floor().max(2.0);
        p.put(508, Center, 0.0, top, w, rows * WGT_CATALOG_ROW_HEIGHT);
        p.scene.center_height = top + rows * WGT_CATALOG_ROW_HEIGHT;
    }
}

/// Your pictures along the bottom; above them the playlist they go into, and its player.
fn playlists(p: &mut Page, floor: f32) {
    use Pane::{Center, Right, Shell};
    let (width, center, right) = (p.scene.width, p.scene.center, p.scene.right);
    let strip = Rect::new(EDGE, floor - 104.0, width - 2.0 * EDGE, 104.0);
    p.scene.strip = strip;
    p.scene.list_y = strip.y;
    p.scene.list_h = strip.h;
    p.put(110, Shell, strip.x, strip.y, strip.w - 116.0, strip.h);
    p.put(100, Shell, strip.right() - 106.0, strip.y + 2.0, 106.0, strip.h - 10.0);
    p.library_tools(strip, strip.y - TOOL_H - 8.0, &[]);

    let (w, h) = (center.w, center.h);
    let pick = (w * 0.34).round();
    p.put(148, Center, 0.0, 0.0, pick, 56.0);
    let rest = w - pick - GAP;
    let name = (rest * 0.42).round();
    p.put(149, Center, pick + GAP, 0.0, name, 56.0);
    p.row(&[150, 151, 152], Center, pick + 2.0 * GAP + name, 0.0, rest - name - GAP, 56.0);

    let list_h = h - 64.0;
    p.card(Center, 0.0, 64.0, w, list_h);
    let side = 116.0;
    let list = Rect::new(10.0, 74.0, w - side - 28.0, list_h - 20.0);
    p.scene.playlist_list_rect = list;
    p.put(153, Center, list.x, list.y, list.w, list.h);
    let each = (list.h - 3.0 * GAP) / 4.0;
    for (index, id) in [154, 155, 156, 157].into_iter().enumerate() {
        p.put(id, Center, w - side - 10.0, list.y + index as f32 * (each + GAP), side, each);
    }
    p.scene.center_height = h;

    let half = ((h - 2.0 * GAP - 44.0) / 2.0).min(170.0);
    let small = ((right.w - 2.0 * GAP) * 0.26).round();
    p.put(163, Right, 0.0, 0.0, small, half);
    p.put(162, Right, small + GAP, 0.0, right.w - 2.0 * (small + GAP), half);
    p.put(164, Right, right.w - small, 0.0, small, half);
    p.put(160, Right, 0.0, half + GAP, small, half);
    p.put(161, Right, small + GAP, half + GAP, small, half);
    let x = 2.0 * (small + GAP);
    p.put(158, Right, x, half + GAP, right.w - x, half);
    p.put(RESET_BUTTON, Right, right.w - RESET_W, 2.0 * (half + GAP), RESET_W, 44.0);
    p.scene.right_height = h;
}

fn search(p: &mut Page, tools: bool) {
    use Pane::{Center, Right};
    let w = p.scene.center.w;
    let (x, half) = part(w, 2, 1);
    p.tabs(&[SEARCH_TAB_BASE, SEARCH_TAB_BASE + 1], Center, 0.0, 0.0, w - RESET_W - GAP, TABS_H);
    p.put(RESET_BUTTON, Center, w - RESET_W, 0.0, RESET_W, TABS_H);
    let step = CHOICE_H + GAP;
    let y = |row: i32| FIRST + row as f32 * step;
    if tools {
        for (row, pair) in [
            [SEARCH_KEEP, SEARCH_GAP],
            [SEARCH_HYPER, SEARCH_HYPER_KEYS],
            [SEARCH_HYPER_TAP, SEARCH_ONLINE],
        ]
        .iter()
        .enumerate()
        {
            p.row(pair, Center, 0.0, y(row as i32), w, CHOICE_H);
        }
        for (at, pair) in [(0.0, [SEARCH_SCRIPTS, SEARCH_NO_SCRIPTS]), (x, [SEARCH_SNOOZE, SEARCH_SOUND])] {
            let first = (half * 0.60).round();
            p.put(pair[0], Center, at, y(3), first, CHOICE_H);
            p.put(pair[1], Center, at + first + GAP, y(3), half - first - GAP, CHOICE_H);
        }
    } else {
        p.put(SEARCH_ON, Center, 0.0, y(0), half, CHOICE_H);
        let first = (half * 0.60).round();
        p.put(SEARCH_SHORTCUT, Center, x, y(0), first, CHOICE_H);
        p.put(SEARCH_CHANGE, Center, x + first + GAP, y(0), half - first - GAP, CHOICE_H);
        p.choice("Tap the Windows key for", &[SEARCH_WIN, SEARCH_WIN_START], Center, 0.0, y(1), half);
        p.choice("Size", &[SEARCH_NORMAL, SEARCH_LARGE], Center, x, y(1), half);
        p.choice("Before you type", &[SEARCH_FULL, SEARCH_COMPACT], Center, 0.0, y(2), half);
        p.put(SEARCH_ENGINE, Center, x, y(2), half, CHOICE_H);
        p.put(SEARCH_THEME, Center, 0.0, y(3), half, CHOICE_H);
        p.put(SEARCH_PROBLEM, Center, x + 4.0, y(3) + 2.0, half - 8.0, 32.0);
        let free = [0, 1, 2].map(|index| SEARCH_FREE_BASE + index);
        p.row(&free, Center, x, y(3) + 40.0, half, CHOICE_H - 40.0);
    }
    p.scene.center_height = y(3) + CHOICE_H;
    p.scene.center.h = p.scene.center.h.min(p.scene.center_height);
    p.scene.right.h = p.scene.right.h.min(p.scene.center_height);

    let (rw, h) = (p.scene.right.w, p.scene.right.h);
    p.card(Right, 0.0, 0.0, rw, h);
    for (y, text, style) in [
        (14.0, "Your aliases and hotkeys", CaptionStyle::Title),
        (36.0, "Pick an item in the bar and press Ctrl K", CaptionStyle::Note),
    ] {
        p.say(Right, Rect::new(PAD, y, rw - 2.0 * PAD, 20.0), text, style);
    }
    p.put(SEARCH_LIST, Right, 10.0, 66.0, rw - 20.0, h - 132.0);
    p.row(&[SEARCH_REMOVE, SEARCH_CLEAR], Right, 10.0, h - 56.0, rw - 20.0, 46.0);
    p.scene.right_height = h;
}

fn settings(p: &mut Page, w: f32, tab: i32) {
    let pane = Pane::Center;
    let tabs = [0, 1, 2, 3, 4].map(|index| SETTINGS_TAB_BASE + index);
    let about = tab == SETTINGS_TAB_ABOUT;
    p.tabs(&tabs, pane, 0.0, 0.0, w - if about { 0.0 } else { RESET_W + GAP }, TABS_H);
    if !about {
        p.put(RESET_BUTTON, pane, w - RESET_W, 0.0, RESET_W, TABS_H);
    }
    let (x, half) = part(w, 2, 1);
    let y = FIRST;
    let end = match tab {
        SETTINGS_TAB_PAUSE => {
            p.row(&[114, 115], pane, 0.0, y, w, 76.0);
            p.row(&[116, 117], pane, 0.0, y + 84.0, w, 76.0);
            let y = y + 168.0;
            p.card(pane, 0.0, y, w, 96.0);
            let line = Rect::new(PAD, y + 11.0, w - 2.0 * PAD, 20.0);
            p.say(pane, line, "Also pause while you use these apps", CaptionStyle::Title);
            p.put(287, pane, 10.0, y + 42.0, w - 226.0, 44.0);
            p.put(288, pane, w - 208.0, y + 42.0, 86.0, 44.0);
            p.put(281, pane, w - 114.0, y + 42.0, 104.0, 44.0);
            y + 96.0
        }
        SETTINGS_TAB_DAY => {
            p.put(282, pane, 0.0, y, w, 76.0);
            for (at, set, hour, clear) in [(0.0, 283, 285, 290), (x, 284, 289, 291)] {
                p.put(set, pane, at, y + 84.0, half - 48.0, 104.0);
                p.put(clear, pane, at + half - 40.0, y + 84.0, 40.0, 104.0);
                p.put(hour, pane, at, y + 196.0, half, 76.0);
            }
            y + 272.0
        }
        SETTINGS_TAB_LIGHTER => {
            p.put(190, pane, 0.0, y, w, 70.0);
            p.card(pane, 0.0, y + 78.0, w, 58.0);
            p.put(168, pane, PAD, y + 80.0, w - 2.0 * PAD, 54.0);
            p.row(&[165, 166, 170], pane, 0.0, y + 144.0, w, 84.0);
            p.row(&[171, 172, 173, 174], pane, 0.0, y + 236.0, w, 84.0);
            y + 320.0
        }
        SETTINGS_TAB_ABOUT => {
            for (index, id) in [UPDATE_CHECK, APP_FOLDER, SETTINGS_FOLDER, COPIES_FOLDER].into_iter().enumerate() {
                p.put(id, pane, 0.0, y + index as f32 * 74.0, w, 66.0);
            }
            y + 3.0 * 74.0 + 66.0
        }
        _ => {
            p.row(&[147, 280], pane, 0.0, y, w, 112.0);
            p.row(&[146, 286], pane, 0.0, y + 120.0, w, 76.0);
            p.card(pane, 0.0, y + 204.0, w, 48.0);
            p.scene.information = Rect::new(PAD, y + 204.0, w - 2.0 * PAD, 48.0);
            y + 252.0
        }
    };
    p.scene.center_height = end;
    p.scene.center.h = p.scene.center.h.min(end);
}

/// Tabs of a page, as `inspector_tab` values.
#[cfg(test)]
pub fn page_tabs(page: i32) -> &'static [i32] {
    match page {
        PAGE_WALLPAPER => &[INSPECTOR_CLOSED, 0, 1, 2, 3],
        PAGE_DESKTOP => &[0, 1, 2, 3, 4],
        PAGE_PREFERENCES => &[0, 1, 2, 3, 4],
        PAGE_WIDGETS | PAGE_SEARCH => &[0, 1],
        _ => &[0],
    }
}

#[cfg(test)]
mod tests {
    use super::{layout, page_tabs, DESKTOP_APPLY_BUTTON, DESKTOP_UNDO_BUTTON, Pane, MIN_H, MIN_W, PAGE_PREFERENCES, PAGE_WIDGETS};

    #[test]
    fn panes_fit_default_minimum_and_large_windows() {
        for (width, height) in [(MIN_W, MIN_H), (1100.0, 660.0), (1580.0, 900.0), (1920.0, 1080.0)] {
            for page in 0..super::PAGE_COUNT {
                for &tab in page_tabs(page) {
                    let scene = layout(width, height, page, tab, &[[0, 0, 1920, 1080], [1920, 0, 3000, 1920]]);
                    let fits = |r: super::Rect| {
                        r.x >= 0.0 && r.y >= 0.0 && r.right() <= width + 0.01 && r.bottom() <= height
                    };
                    for area in [scene.strip, scene.panel, scene.center, scene.right] {
                        assert!(fits(area), "{width}x{height} page {page} tab {tab} {area:?}");
                        assert!(area.bottom() <= scene.footer_y, "page {page} tab {tab} covers the menu");
                    }
                    assert!(fits(scene.top_bar));
                    for placement in &scene.controls {
                        if placement.pane == Pane::Shell {
                            assert!(
                                placement.rect.right() <= width + 0.01,
                                "{width}x{height} page {page} tab {tab} id {}",
                                placement.id
                            );
                            assert!(
                                placement.rect.bottom() <= height + 0.01,
                                "{width}x{height} page {page} tab {tab} id {}",
                                placement.id
                            );
                        } else if placement.pane == Pane::Center {
                            assert!(
                                placement.rect.right() <= scene.center.w + 0.01,
                                "{width}x{height} page {page} tab {tab} center id {}",
                                placement.id
                            );
                            assert!(
                                placement.rect.bottom() <= scene.center_height + 0.01,
                                "{width}x{height} page {page} tab {tab} center id {}",
                                placement.id
                            );
                        } else if placement.pane == Pane::Right {
                            assert!(
                                placement.rect.right() <= scene.right.w + 0.01,
                                "{width}x{height} page {page} tab {tab} right id {}",
                                placement.id
                            );
                            assert!(
                                placement.rect.bottom() <= scene.right_height + 0.01,
                                "{width}x{height} page {page} tab {tab} right id {}",
                                placement.id
                            );
                        }
                    }
                    for (i, a) in scene.controls.iter().enumerate() {
                        if !a.visible {
                            continue;
                        }
                        for b in &scene.controls[i + 1..] {
                            if !b.visible || a.pane != b.pane {
                                continue;
                            }
                            let overlap_x =
                                a.rect.x < b.rect.right() - 0.5 && b.rect.x < a.rect.right() - 0.5;
                            let overlap_y =
                                a.rect.y < b.rect.bottom() - 0.5 && b.rect.y < a.rect.bottom() - 0.5;
                            assert!(
                                !(overlap_x && overlap_y),
                                "{width}x{height} page {page} tab {tab} overlap between {} and {}",
                                a.id,
                                b.id
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn screens_stand_like_on_the_desk_and_never_overlap() {
        let area = super::Rect::new(8.0, 62.0, 344.0, 92.0);
        for screens in [
            vec![[0, 0, 1920, 1080]],
            vec![[0, 0, 1920, 1080], [1920, -400, 3000, 1520]],
            vec![[-2560, 0, 0, 1440], [0, 0, 1920, 1080], [0, -1080, 1920, 0]],
        ] {
            let places = super::screen_places(area, &screens);
            assert_eq!(places.len(), screens.len());
            for (i, a) in places.iter().enumerate() {
                assert!(a.x >= area.x && a.y >= area.y && a.right() <= area.right() && a.bottom() <= area.bottom());
                for b in &places[i + 1..] {
                    let apart = a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y;
                    assert!(apart, "{a:?} {b:?}");
                }
            }
        }
        let two = super::screen_places(area, &[[1920, 0, 3840, 1080], [0, 0, 1920, 1080]]);
        assert!(two[1].x < two[0].x);
    }

    #[test]
    fn widgets_fit_the_window_rutova_opens_with() {
        for &tab in page_tabs(PAGE_WIDGETS) {
            let scene = layout(1160.0, 620.0, PAGE_WIDGETS, tab, &[]);
            assert!(scene.right_height <= scene.right.h + 0.01, "tab {tab}");
            assert!(scene.center_height <= scene.center.h + 0.01, "tab {tab}");
        }
    }

    #[test]
    fn pages_fit_without_scrolling() {
        for (width, height) in [(1100.0, 660.0), (1580.0, 900.0), (1920.0, 1080.0)] {
            for page in 0..super::PAGE_COUNT {
                for &tab in page_tabs(page) {
                    let scene = layout(width, height, page, tab, &[[0, 0, 1920, 1080], [1920, 0, 3000, 1920]]);
                    assert!(
                        scene.center_height <= scene.center.h + 0.01,
                        "{width}x{height} page {page} tab {tab} overflows center: {} > {}",
                        scene.center_height,
                        scene.center.h
                    );
                    assert!(
                        scene.right_height <= scene.right.h + 0.01,
                        "{width}x{height} page {page} tab {tab} overflows right: {} > {}",
                        scene.right_height,
                        scene.right.h
                    );
                }
            }
        }
    }

    #[test]
    fn the_update_button_is_free_at_the_bottom_left() {
        for (width, height) in [(1040.0, 620.0), (1160.0, 700.0), (1920.0, 1040.0)] {
            for page in 0..super::PAGE_COUNT {
                for &tab in page_tabs(page) {
                    let scene = layout(width, height, page, tab, &[[0, 0, 1920, 1080], [1920, 0, 3000, 1920]]);
                    let button = scene.controls.iter().find(|place| place.id == super::UPDATE_BUTTON).unwrap().rect;
                    assert!(button.x < 20.0 && button.bottom() <= height && button.y >= scene.footer_y, "{width} {page}");
                    for place in scene.controls.iter().filter(|place| (180..180 + super::PAGE_COUNT).contains(&place.id)) {
                        assert!(button.right() + 8.0 <= place.rect.x, "page button {} at {width}", place.id);
                    }
                }
            }
        }
    }

    #[test]
    fn every_setting_and_widget_option_is_on_one_of_the_tabs() {
        let placed = |page| -> Vec<i32> {
            page_tabs(page)
                .iter()
                .flat_map(|&tab| layout(1160.0, 620.0, page, tab, &[]).controls)
                .map(|control| control.id)
                .collect()
        };
        let settings = placed(PAGE_PREFERENCES);
        for id in [114, 115, 116, 117, 146, 147, 165, 166, 168, 170, 171, 172, 173, 174, 190]
            .into_iter()
            .chain([280, 281, 282, 283, 284, 285, 286, 287, 288, 289, 290, 291])
            .chain([super::UPDATE_CHECK, super::APP_FOLDER, super::SETTINGS_FOLDER, super::COPIES_FOLDER])
        {
            assert!(settings.contains(&id), "setting {id} can't be reached");
        }
        let widgets = placed(PAGE_WIDGETS);
        for id in (500..=540).chain([545]).filter(|id| ![502, 517, 536].contains(id)).chain([DESKTOP_APPLY_BUTTON, DESKTOP_UNDO_BUTTON]) {
            assert!(widgets.contains(&id), "widget option {id} can't be reached");
        }
    }
}
