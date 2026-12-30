use rutova_draw::Canvas;
use crate::layout::{
    self, Pane, Rect, Scene, START_CUSTOM, TASKBAR_CUSTOM, WIDGET_CHOICES, WIDGET_CHOICE_BASE,
    WIDGET_CUSTOM, ADJUST_BUTTON, DESKTOP_APPLY_BUTTON, DESKTOP_TAB_START_MENU, DESKTOP_TAB_STATS,
    DESKTOP_TAB_TASKBAR, DESKTOP_TAB_WHEEL, DESKTOP_UNDO_BUTTON, DESKTOP_WHEEL_TAB_BUTTON,
    INSPECTOR_CLOSED, SETTINGS_TAB_BASE, WIDGETS_TAB_BASE, INSPECTOR_TAB_BASE, INSPECTOR_TAB_DISPLAY, LIBRARY_TILE_W, PAGE_DESKTOP,
    PLAYLIST_ROW_HEIGHT, UPDATE_BUTTON, UPDATE_CHECK,
    APP_FOLDER, COPIES_FOLDER, SETTINGS_FOLDER,
    WALLPAPER_SOURCE_BASE, WGT_CATALOG_COLUMNS, WGT_CATALOG_ROW_HEIGHT, ZOOM_IN_BUTTON,
    ZOOM_OUT_BUTTON,
};
use crate::library::{Library, LIMIT};
use crate::media_jobs;
use crate::desktop_preview::{self, Camera};
use crate::render::{self, Component, DeskSpot, View};
use crate::tiles::{self, CARD, WHITE};
use crate::wallpaper_sources::WallpaperSources;
use rutova_core::build;
use rutova_core::config::{Command, Config, OutputAssignment};
use rutova_core::json::Json;
use rutova_core::optimizer::{optimizer_actions as compute_optimizer_actions, OptimizerActions};
use rutova_core::output_selection::{resolve_target, PRIMARY_TARGET};
use rutova_core::output_topology::OutputMapping;
use rutova_core::playlist::Playlist;
use rutova_core::radial::{
    self, parse_trigger_binding, MouseTriggerButton, RadialItem, RadialSettings, TriggerBinding,
    MAX_RADIAL_ITEMS,
};
use rutova_core::settings::{
    format_pause_apps_csv, parse_hotkey_binding, parse_pause_apps_csv, performance_preset,
    sync_global_behavior, PlaybackSettings,
};
use rutova_core::start_menu::{StartMenuSettings, START_MENU_SIZES, START_MENU_THEMES};
use rutova_core::status::{format_control_error, output_status};
use rutova_core::taskbar::{TaskbarSettings, UI_TASKBAR_STYLES};
use rutova_core::top_bar::TopBarSettings;
use rutova_core::taskbar_hud::{
    TaskbarHudSettings, CPU_UNITS, GPU_UNITS, NET_UNITS, RAM_UNITS, REFRESH_RATES, SSD_UNITS,
};
use rutova_core::widgets::{
    default_opacity, find_catalog, param_choice, param_choices, snap_position, WidgetInstance, WidgetsSettings, MAX_WIDGETS,
    WIDGET_ACCENT_PRESETS, WIDGET_CATALOG, WIDGET_SNAP_PRESETS, WIDGET_TEXT_MODES,
};
use rutova_core::updates::UpdateInfo;
use crate::motion::{mix, Motion, Part};
use rutova_core::{Error, Result};
use rutova_win::fileio;
use rutova_win::imaging::Still;
use rutova_win::ipc::{local_identity, send_command, status};
use rutova_win::startup_task;
use rutova_win::strings::to_wide;
use rutova_win::widgets::{render_widget_cutout, render_widget_preview_still};
use rutova_win::{imaging, paths, updates};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateCompatibleDC, CreateDIBSection, DeleteDC,
    DeleteObject, EndPaint, FillRect,     GetMonitorInfoW, InvalidateRect, MonitorFromWindow, ScreenToClient, SelectObject, ValidateRect, BITMAPINFO,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HBRUSH, HDC, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    PAINTSTRUCT, UpdateWindow,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{IAccessible, LresultFromObject, NotifyWinEvent};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NODEREFERENCELINKS,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use rutova_win::dpi::{adjust_window_rect_ex_for_dpi, dpi_for_window};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LCONTROL, VK_LEFT, VK_LMENU,
    VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN,
    VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, FileOpenDialog, IFileOpenDialog, ShellExecuteW,
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, HDROP, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::{core::BOOL, Win32::Foundation::COLORREF};

#[path = "app_accessibility.rs"]
mod accessibility;
#[path = "app_picker.rs"]
mod app_picker;
#[path = "top_bar_page.rs"]
mod top_bar_page;
#[path = "search_page.rs"]
mod search_page;
#[path = "reset.rs"]
mod reset;

const COMPLETED_MESSAGE: u32 = WM_APP + 40;
const PROGRESS_MESSAGE: u32 = WM_APP + 41;
const STILL_MESSAGE: u32 = WM_APP + 42;
const UI_REFRESH_MESSAGE: u32 = WM_APP + 43;
const WM_MOUSELEAVE: u32 = 0x02A3;
const LAYOUT_MESSAGE: u32 = WM_APP + 44;
const UPDATE_MESSAGE: u32 = WM_APP + 45;
const OPEN_PAGE: u32 = WM_APP + 46;
const UPDATE_STEP: u32 = WM_APP + 47;
const SHOW_UPDATE: u32 = WM_APP + 48;
const RECORDED_KEY: u32 = WM_APP + 49;
const SEEN_MESSAGE: u32 = WM_APP + 50;
const OPENED: u32 = WM_APP + 52;
const LOOK_AGAIN: Duration = Duration::from_secs(5);
const WHEEL_STEP: f32 = 84.0;
const TIMER_DESKTOP_DEBOUNCE: usize = 5;
const TIMER_LOOK: usize = 7;
const TIMER_REST: usize = 8;
const TIMER_PEEK: usize = 9;
const TIMER_WAKE: usize = 10;
const TIMER_SHOWN: usize = 11;
const TIMER_SECOND: usize = 12;
const PEEK_LASTS: Duration = Duration::from_millis(2600);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Peek {
    Solid,
    Close,
}
const REST_AFTER_MS: u32 = 30_000;
const PEEK_MS: u32 = 1_000;
const WAKE_WITHIN_MS: u32 = 600;

const BROWSE: i32 = 100;
const APPLY: i32 = 101;
const PAUSE_BUTTON: i32 = 102;
const STOP_BUTTON: i32 = 103;
const STATUS_TITLE: i32 = 108;
const STATUS_DETAIL: i32 = 109;
const LIBRARY_LIST: i32 = 110;
const REMOVE_ITEM: i32 = 111;
const FULLSCREEN_COMBO: i32 = 114;
const FOCUS_COMBO: i32 = 115;
const COVERED_COMBO: i32 = 116;
const POWER_COMBO: i32 = 117;
const VISUAL_BRIGHTNESS: i32 = 130;
const VISUAL_CONTRAST: i32 = 131;
const VISUAL_SATURATION: i32 = 132;
const VISUAL_HUE: i32 = 133;
const VISUAL_SHARPNESS: i32 = 134;
const SEARCH_BOX: i32 = 140;
const SORT_COMBO: i32 = 141;
const FAVORITE_BUTTON: i32 = 142;
const PIN_BUTTON: i32 = 143;
const LIBRARY_UP: i32 = 144;
const LIBRARY_DOWN: i32 = 145;
const PRESET_COMBO: i32 = 146;
const STARTUP_BUTTON: i32 = 147;
const PLAYLIST_COMBO: i32 = 148;
const PLAYLIST_NAME: i32 = 149;
const PLAYLIST_CREATE: i32 = 150;
const PLAYLIST_RENAME: i32 = 151;
const PLAYLIST_DELETE: i32 = 152;
const PLAYLIST_ITEMS: i32 = 153;
const PLAYLIST_ADD: i32 = 154;
const PLAYLIST_REMOVE: i32 = 155;
const PLAYLIST_UP: i32 = 156;
const PLAYLIST_DOWN: i32 = 157;
const PLAYLIST_INTERVAL: i32 = 158;
const PLAYLIST_SHUFFLE: i32 = 160;
const PLAYLIST_LOOP: i32 = 161;
const PLAYLIST_START: i32 = 162;
const PLAYLIST_PREVIOUS: i32 = 163;
const PLAYLIST_NEXT: i32 = 164;
const OPTIMIZE_BUTTON: i32 = 165;
const CONVERT_BUTTON: i32 = 166;
const OPTIMIZATION_INFO: i32 = 168;
const CANCEL_CONVERSION: i32 = 170;
const PLAY_ORIGINAL: i32 = 171;
const PLAY_PREPARED: i32 = 172;
const REMOVE_PREPARED: i32 = 173;
const RELINK_SOURCE: i32 = 174;
const REFRESH_STATUS: i32 = 175;
const TAB_WALLPAPER: i32 = 180;
const TAB_PLAYLISTS: i32 = 181;
const TAB_TOOLS: i32 = 182;
const TAB_DESKTOP: i32 = 183;
const TAB_WIDGETS: i32 = 184;
const TAB_SEARCH: i32 = 185;
const OPTIMIZER_PRESET: i32 = 190;
const FILTER_ALL: i32 = 196;
const FILTER_FAVORITES: i32 = 197;
const FILTER_PINNED: i32 = 198;
const FIT_FILL: i32 = 245;
const FIT_FIT: i32 = 246;
const FIT_STRETCH: i32 = 247;
const SPEED_SLIDER: i32 = 248;
const SPEED_VALUE: i32 = 249;
const FIT_CENTER: i32 = 254;
const FPS_CAP_NATIVE: i32 = 256;
const FPS_CAP_30: i32 = 257;
const FPS_CAP_60: i32 = 258;
const FPS_CAP_120: i32 = 259;
const AUDIO_MUTE: i32 = 260;
const AUDIO_VOLUME: i32 = 261;
const AUDIO_VOLUME_VAL: i32 = 262;
const AUDIO_AUTO_OTHER: i32 = 263;
const AUDIO_AUTO_FS: i32 = 264;
const SPEED_RESET: i32 = 272;
const TRANSITION_OFF: i32 = 273;
const TRANSITION_300: i32 = 274;
const TRANSITION_500: i32 = 275;
const TRANSITION_1000: i32 = 276;
const HOTKEYS_TOGGLE: i32 = 280;
const PAUSE_APPS_CYCLE: i32 = 281;
const AUTO_SWITCH_MODE: i32 = 282;
const SET_DAY_WALLPAPER: i32 = 283;
const SET_NIGHT_WALLPAPER: i32 = 284;
const AUTO_SWITCH_HOURS: i32 = 285;
const HOTKEY_SCHEME_COMBO: i32 = 286;
const PAUSE_APPS_EDIT: i32 = 287;
const PAUSE_APPS_SAVE: i32 = 288;
const AUTO_SWITCH_NIGHT_HOUR: i32 = 289;
const CLEAR_DAY_WALLPAPER: i32 = 290;
const CLEAR_NIGHT_WALLPAPER: i32 = 291;

const CHK_TB_ENABLED: i32 = 400;
const BTN_TB_RESTORE: i32 = 401;
const BTN_TB_STYLE_BASE: i32 = 402;
const LBL_TB_OPACITY: i32 = 407;
const SLD_TB_OPACITY: i32 = 408;
const CHK_TB_FLOATING: i32 = 416;
const CHK_TB_HIDE_BORDER: i32 = 417;
const CHK_TB_MAXIMIZED: i32 = 420;
const CHK_TB_SECONDS: i32 = 425;
const CHK_TB_MIDDLE: i32 = 426;
const LBL_TB_RADIUS: i32 = 422;
const SLD_TB_RADIUS: i32 = 423;

const CHK_RADIAL_ENABLED: i32 = 430;
const BTN_RADIAL_OPEN: i32 = 431;
const BTN_RADIAL_MODE_BASE: i32 = 432;
const CHK_RADIAL_FLICK: i32 = 435;
const CHK_RADIAL_FLOATING_BTN: i32 = 436;
const CMB_RADIAL_ANIM: i32 = 437;
const LBL_RADIAL_RADIUS: i32 = 438;
const SLD_RADIAL_RADIUS: i32 = 439;
const RADIAL_ITEMS_LIST: i32 = 440;
const BTN_RADIAL_ADD_APP: i32 = 441;
const BTN_RADIAL_ADD_FOLDER: i32 = 442;
const CMB_RADIAL_ADD_PRESET: i32 = 443;
const BTN_RADIAL_ITEM_UP: i32 = 444;
const BTN_RADIAL_ITEM_REMOVE: i32 = 445;
const BTN_RADIAL_TRIGGER: i32 = 447;
const LBL_RADIAL_DWELL: i32 = 448;
const SLD_RADIAL_DWELL: i32 = 449;
const BTN_RADIAL_RESET: i32 = 450;
const CHK_RADIAL_HIDE_OVERLAP: i32 = 452;
const CHK_RADIAL_HIDE_FULLSCREEN: i32 = 453;
const LBL_RADIAL_GLASS: i32 = 454;
const SLD_RADIAL_GLASS: i32 = 455;
const BTN_RADIAL_CHANGE: i32 = 456;
const LBL_RADIAL_ANIM: i32 = 457;

const BTN_DESKTOP_TAB_TB: i32 = 460;
const BTN_DESKTOP_TAB_SM: i32 = 461;
const CHK_SM_ENABLED: i32 = 462;
const BTN_SM_RESTORE: i32 = 463;
const BTN_SM_STYLE_BASE: i32 = 465;
const LBL_SM_OPACITY: i32 = 468;
const SLD_SM_OPACITY: i32 = 469;
const BTN_SM_SIZE_BASE: i32 = 470;
const CHK_SM_HIDE_REC: i32 = 473;
const CHK_SM_HIDE_ALL: i32 = 474;
const CHK_SM_HIDE_SEARCH: i32 = 475;
const CHK_SM_HIDE_FOOTER: i32 = 476;
const LBL_SM_RADIUS: i32 = 477;
const SLD_SM_RADIUS: i32 = 478;

const BTN_DESKTOP_TAB_STATS: i32 = 480;
const CHK_HUD_ENABLED: i32 = 481;
const BTN_HUD_RESET: i32 = 482;
const CHK_HUD_CPU: i32 = 484;
const CHK_HUD_RAM: i32 = 485;
const CHK_HUD_GPU: i32 = 486;
const CHK_HUD_NET: i32 = 487;
const CHK_HUD_SSD: i32 = 488;
const CMB_HUD_CPU_UNIT: i32 = 489;
const CMB_HUD_RAM_UNIT: i32 = 490;
const CMB_HUD_GPU_UNIT: i32 = 491;
const CMB_HUD_NET_UNIT: i32 = 492;
const CMB_HUD_SSD_UNIT: i32 = 493;
const BTN_HUD_RATE_BASE: i32 = 494;
const CHK_HUD_COMPACT: i32 = 497;
const CHK_HUD_AVOID_WIDGETS: i32 = 498;
const CHK_WGT_ENABLED: i32 = 500;
const BTN_WGT_LOCK_ALL: i32 = 501;
const BTN_WGT_CAT_BASE: i32 = 503;
const BTN_WGT_CAT_TILES: i32 = 545;
const LST_WGT_CATALOG: i32 = 508;
const BTN_WGT_ADD: i32 = 509;
const BTN_WGT_STARTER: i32 = 510;
const LST_WGT_ACTIVE: i32 = 511;
const BTN_WGT_TOGGLE_VIS: i32 = 512;
const BTN_WGT_REMOVE: i32 = 513;
const BTN_WGT_CLEAR_ALL: i32 = 514;
const LBL_WGT_SELECTED: i32 = 515;
const CHK_WGT_LOCK_ONE: i32 = 516;
const BTN_WGT_SURF_BASE: i32 = 518;
const BTN_WGT_ACCENT_BASE: i32 = 522;
const CMB_WGT_TEXT_MODE: i32 = 528;
const CMB_WGT_SNAP: i32 = 529;
const LBL_WGT_SCALE: i32 = 530;
const SLD_WGT_SCALE: i32 = 531;
const LBL_WGT_OPACITY: i32 = 532;
const SLD_WGT_OPACITY: i32 = 533;
const LBL_WGT_PARAM: i32 = 534;
const EDT_WGT_PARAM: i32 = 535;
const BTN_WGT_PARAM_BROWSE: i32 = 537;
const BTN_WGT_PARAM_RESET: i32 = 538;
const BTN_WGT_CAT_ALL: i32 = 539;

/// The catalogue of widgets shows several beside each other.
fn list_columns(id: i32) -> i32 {
    if id == LST_WGT_CATALOG { WGT_CATALOG_COLUMNS } else { 1 }
}

/// Place of an entry of a list from top to bottom, when `first` is at the top.
fn list_cell(id: i32, rect: Rect, index: i32, first: f32) -> Rect {
    let columns = list_columns(id);
    let (w, h) = (rect.w / columns as f32, list_row_height(id));
    let row = (index / columns) as f32 - first / columns as f32;
    let gap = if columns > 1 { 8.0 } else { 4.0 };
    Rect::new(rect.x + (index % columns) as f32 * w, rect.y + row * h, w - gap, h - gap)
}

fn list_sideways(id: i32) -> bool {
    matches!(id, LST_WGT_ACTIVE | RADIAL_ITEMS_LIST | LIBRARY_LIST)
}

/// How many entries of a list fit in its rectangle.
fn list_rows(id: i32, rect: Rect) -> i32 {
    let fitting = if list_sideways(id) {
        rect.w / LIBRARY_TILE_W
    } else {
        rect.h / list_row_height(id) + 0.01
    };
    (fitting as i32).max(1) * list_columns(id)
}

/// Entry under a point, when `first` is the entry (or part of one) at the start of the list.
fn list_entry_at(id: i32, rect: Rect, first: f32, x: f32, y: f32) -> i32 {
    if list_sideways(id) {
        return (first + (x - rect.x) / LIBRARY_TILE_W).floor() as i32;
    }
    let columns = list_columns(id);
    let row = (first / columns as f32 + (y - rect.y) / list_row_height(id)).floor() as i32;
    let column = ((x - rect.x) / rect.w.max(1.0) * columns as f32) as i32;
    row * columns + column.clamp(0, columns - 1)
}

/// Tile of a strip, counted in entries from the start of the list.
fn strip_tile(rect: Rect, step: f32) -> Rect {
    Rect::new(
        rect.x + step * LIBRARY_TILE_W,
        rect.y + 2.0,
        LIBRARY_TILE_W - 10.0,
        rect.h - 10.0,
    )
}

fn list_row_height(id: i32) -> f32 {
    match id {
        LST_WGT_CATALOG => WGT_CATALOG_ROW_HEIGHT,
        _ => PLAYLIST_ROW_HEIGHT,
    }
}

const WGT_CATEGORIES: &[(&str, &str)] = &[
    ("clocks", "Clocks"),
    ("nothing", "Dotted"),
    ("glass", "Glass"),
    ("audio", "Sound"),
    ("system", "PC"),
    ("tile", "Tiles"),
];

fn category_button(index: i32) -> i32 {
    if index == 5 { BTN_WGT_CAT_TILES } else { BTN_WGT_CAT_BASE + index }
}

const WGT_UI_SURFACES: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("glass", "Glass"),
    ("nothing", "Dotted"),
    ("clear", "Clear"),
];

const TILE_SURFACES: &[(&str, &str)] = &[("white", "White"), ("dark", "Dark"), ("glass", "Glass"), ("clear", "Clear")];

/// Styles to pick from for a kind of widget.
fn surfaces_of(kind: &str) -> &'static [(&'static str, &'static str)] {
    let square = find_catalog(kind).is_some_and(|entry| entry.category == "tile");
    if square || matches!(kind, "greeting_clock" | "music_card" | "icon_row") { TILE_SURFACES } else { WGT_UI_SURFACES }
}

fn picks_picture(kind: &str) -> bool {
    matches!(kind, "photo_frame" | "tile_photo")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Label,
    Button,
    Edit,
    Combo,
    Slider,
    List,
}

#[derive(Clone)]
struct Widget {
    id: i32,
    kind: Kind,
    text: String,
    hint: String,
    name: String,
    items: Vec<String>,
    selected: i32,
    top: i32,
    value: i32,
    low: i32,
    high: i32,
    limit: usize,
    enabled: bool,
    visible: bool,
    select_all: bool,
    rect: Rect,
    pane: Pane,
}

impl Widget {
    fn new(id: i32, kind: Kind, text: &str) -> Self {
        Self {
            id,
            kind,
            text: text.into(),
            hint: String::new(),
            name: text.into(),
            items: Vec::new(),
            selected: -1,
            top: 0,
            value: 0,
            low: 0,
            high: 100,
            limit: 512,
            enabled: true,
            visible: false,
            select_all: false,
            rect: Rect::default(),
            pane: Pane::Shell,
        }
    }
}

struct JobResult {
    action: String,
    error: String,
    preview: Json,
    repair_preview: Json,
    prepared_preview: Json,
    applied_path: String,
    applied_source_path: String,
    reply: Json,
    plan: Json,
    outputs: Vec<OutputMapping>,
    mapped: bool,
    startup_enabled: Option<bool>,
    stills: Vec<(String, Arc<Still>)>,
}

struct JobContext {
    path: String,
    repair_path: String,
    poster: String,
    output: String,
    identity: String,
    fit: String,
    monitor_mode: String,
    settings: PlaybackSettings,
    metadata: Json,
    plan: Json,
    playlist_id: String,
    map: bool,
    preset: String,
    choice: String,
    fix_fit: bool,
    auto_optimize: bool,
    existing_prepared_path: String,
    existing_prepared_poster: String,
    display: Option<OutputMapping>,
    stills: Vec<(String, bool)>,
    taskbar: TaskbarSettings,
    taskbar_hud: TaskbarHudSettings,
    start_menu: StartMenuSettings,
    radial: RadialSettings,
    widgets: WidgetsSettings,
    startup_target: Option<bool>,
    cancellation: Arc<AtomicBool>,
}

struct JobApartment {
    uninitialize: bool,
}

impl JobApartment {
    fn new() -> Result<Self> {
        let result = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
        };
        let changed_mode = windows::core::HRESULT(0x8001_0106u32 as i32);
        if result.is_err() && result != changed_mode {
            return Err(Error::new("Background COM apartment"));
        }
        Ok(Self {
            uninitialize: result.is_ok(),
        })
    }
}

impl Drop for JobApartment {
    fn drop(&mut self) {
        if self.uninitialize {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

/// How often a playlist can change the wallpaper.
fn playlist_paces(now: u32) -> Vec<(u32, String)> {
    let mut paces: Vec<(u32, String)> = [
        (0, "Only when I press Next"),
        (30, "Every 30 seconds"),
        (60, "Every minute"),
        (300, "Every 5 minutes"),
        (900, "Every 15 minutes"),
        (1800, "Every 30 minutes"),
        (3600, "Every hour"),
        (21600, "Every 6 hours"),
        (86400, "Every day"),
    ]
    .map(|(seconds, name)| (seconds, name.to_string()))
    .to_vec();
    if let Err(place) = paces.binary_search_by_key(&now, |pace| pace.0) {
        paces.insert(place, (now, format!("Every {now} seconds")));
    }
    paces
}

const TRANSLUCENT_TB_NOTE: &str = "TranslucentTB is also running. Close it, or the two will clash.";
const WIN10_START_MENU_NOTE: &str = "Windows 11 required · Native Windows 10 Start Menu is kept";

fn start_menu_supported() -> bool {
    rutova_win::session::windows_build() >= 22000
}

fn default_start_menu_status() -> String {
    if start_menu_supported() {
        "Default Windows Start Menu".into()
    } else {
        WIN10_START_MENU_NOTE.into()
    }
}

struct App {
    window: HWND,
    dpi: u32,
    directory: PathBuf,
    identity: rutova_win::ipc::Identity,
    library: Library,
    path: String,
    relinking: String,
    relink_selection: String,
    selected_output: String,
    fit: String,
    monitor_mode: String,
    startup_enabled: bool,
    selection_error: String,
    current_asset: String,
    /// Picture and fit of the wallpaper that plays; no picture when Windows shows its own.
    desk_picture: (String, String),
    desk_known: bool,
    preview: Json,
    optimization: Json,
    optimizer_choice: String,
    outputs: Vec<OutputMapping>,
    library_view: Vec<usize>,
    playlists: Vec<Playlist>,
    drafts: BTreeMap<String, OutputAssignment>,
    settings: PlaybackSettings,
    running: bool,
    paused_now: bool,
    playback_active: bool,
    busy: bool,
    active_job: String,
    pending_action: String,
    closing: bool,
    close_requested: bool,
    initialized: bool,
    mapping_dirty: bool,
    still_dirty: bool,
    live_pending: bool,
    applied_taskbar: TaskbarSettings,
    applied_hud: TaskbarHudSettings,
    /// What the preview shows for a moment after a switch was turned on.
    peek: Option<(Peek, Instant)>,
    top_bar: TopBarSettings,
    applied_top_bar: TopBarSettings,
    top_bar_picture: Option<(String, Arc<Still>)>,
    applied_start_menu: StartMenuSettings,
    desktop_error: String,
    system_dpi: u32,
    zoom_steps: i32,
    radial_pending: bool,
    applied_widgets: WidgetsSettings,
    widgets_error: String,
    wgt_desk: HashMap<String, Arc<Still>>,
    queued_taskbar_action: Option<&'static str>,
    queued_hud_action: Option<&'static str>,
    queued_start_menu_action: Option<&'static str>,
    queued_radial_action: Option<&'static str>,
    queued_widgets_action: Option<&'static str>,
    queued_startup_target: Option<bool>,
    queued_status: bool,
    pending_startup_target: Option<bool>,
    last_ui_refresh_poll: Option<Instant>,
    conversion_serial: u32,
    skip_auto_optimize: bool,
    cancel: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
    result: Arc<Mutex<Option<JobResult>>>,
    canvas: Canvas,
    scene: Scene,
    controls: BTreeMap<i32, Widget>,
    motion: Motion,
    wheel_rest: f32,
    show_focus: bool,
    center_scroll: [i32; layout::PAGE_COUNT as usize],
    right_scroll: [i32; layout::PAGE_COUNT as usize],
    taskbar: TaskbarSettings,
    taskbar_hud: TaskbarHudSettings,
    start_menu: StartMenuSettings,
    radial: RadialSettings,
    widgets: WidgetsSettings,
    taskbar_status_text: String,
    other_taskbar_app: Option<(Instant, bool)>,
    start_menu_status_text: String,
    radial_prompt: String,
    radial_icons: rutova_win::shell_icons::IconCache,
    own_taskbar: Option<(u8, u16)>,
    own_start: Option<(u8, u16)>,
    own_widgets: HashMap<String, u8>,
    size_anchor: Option<SizeAnchor>,
    desk_hover: Option<(usize, DeskSpot)>,
    hovered_close: bool,
    wheel_hover: Option<usize>,
    closing_popup: Option<(i32, Rect, Vec<String>)>,
    camera_window: (f32, f32),
    slide_window: (f32, f32),
    recording_radial_trigger: bool,
    search: search_page::SearchPage,
    recorded_key: bool,
    wgt_category_filter: i32,
    wgt_catalog_view: Vec<usize>,
    wgt_loaded_uid: String,
    wgt_thumbs: BTreeMap<&'static str, Arc<Still>>,
    wgt_preview_key: String,
    wgt_preview_still: Option<Arc<Still>>,
    wgt_preview_summary: String,
    page: i32,
    inspector_tab: i32,
    desktop_tab: i32,
    settings_tab: i32,
    search_tab: i32,
    widgets_tab: i32,
    library_filter: i32,
    focused: i32,
    hovered: i32,
    hovered_item: i32,
    pressed: i32,
    popup: i32,
    popup_top: i32,
    popup_selected: i32,
    popup_rect: Rect,
    drag_pane: i32,
    desk_drag: Option<DeskDrag>,
    drag_start: f32,
    drag_offset: f32,
    last_status: Json,
    brand: Option<Arc<Still>>,
    thumbnail: Option<Arc<Still>>,
    preview_bitmap: Option<Arc<Still>>,
    preview_path: String,
    library_bitmaps: BTreeMap<String, Arc<Still>>,
    import_queue: Vec<String>,
    repair_queue: Vec<String>,
    repair_target: String,
    pending_selection: String,
    pending_selection_apply: bool,
    fix_fit_pending: bool,
    pending_high_surrogate: Option<u16>,
    accessible: Option<IAccessible>,
    accessibility_state: Arc<accessibility::AccessibilityState>,
    available_update: Option<UpdateInfo>,
    update_pending: Arc<Mutex<Option<Result<Option<UpdateInfo>>>>>,
    seen: Arc<desktop_preview::Seen>,
    seen_pending: Arc<Mutex<Option<desktop_preview::Seen>>>,
    looked_at: Option<Instant>,
    looking: bool,
    /// The window lies behind others and has let go of its pictures.
    resting: bool,
    /// Pictures are being read again; the window keeps its last look until they are there.
    waking: bool,
    lighter: bool,
    update_step: Arc<Mutex<render::UpdateStep>>,
    update_stop: Arc<AtomicBool>,
    picker: Option<app_picker::Picker>,
    update_modal_open: bool,
    update_modal_hover: i32,
    update_modal_pressed: i32,
    still_capture: bool,
    minimized: bool,
    paint_retries: u8,
    _com: UiCom,
}

static OBSERVED: AtomicPtr<App> = AtomicPtr::new(std::ptr::null_mut());
static LAYOUT_PENDING: AtomicBool = AtomicBool::new(false);
static CLOSE_PENDING: AtomicBool = AtomicBool::new(false);
static PAINT_DEFERRED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static UI_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static DEFERRED_MESSAGES: RefCell<Vec<(u32, WPARAM, LPARAM)>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn ui_active() -> bool {
    UI_ACTIVE.with(|active| active.get())
}

/// Like `clamp_list_scroll`, for a list with several entries in a row.
fn list_top(id: i32, top: i32, selected: i32, count: usize, visible: i32) -> i32 {
    let columns = list_columns(id);
    let lines = count.div_ceil(columns as usize);
    let picked = if selected < 0 { -1 } else { selected / columns };
    clamp_list_scroll(top / columns, picked, lines, visible / columns) * columns
}

fn clamp_list_scroll(top: i32, selected: i32, item_count: usize, visible_rows: i32) -> i32 {
    let rows = visible_rows.max(1);
    let max_top = (item_count as i32 - rows).max(0);
    let mut next = top.clamp(0, max_top);
    if selected >= 0 && (selected as usize) < item_count {
        if selected < next {
            next = selected;
        } else if selected >= next + rows {
            next = (selected - rows + 1).clamp(0, max_top);
        }
    }
    next
}

struct UiCom {
    uninitialize: bool,
}

impl UiCom {
    fn new() -> Result<Self> {
        let result = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let changed_mode = windows::core::HRESULT(0x8001_0106u32 as i32);
        if result.is_err() && result != changed_mode {
            return Err(Error::new("Control COM apartment"));
        }
        Ok(Self {
            uninitialize: result.is_ok(),
        })
    }
}

impl Drop for UiCom {
    fn drop(&mut self) {
        if self.uninitialize {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

struct UiGuard;

impl UiGuard {
    fn enter() -> Self {
        UI_ACTIVE.with(|active| active.set(true));
        Self
    }
}

impl Drop for UiGuard {
    fn drop(&mut self) {
        UI_ACTIVE.with(|active| active.set(false));
    }
}

fn lo_word(value: LPARAM) -> i32 {
    (value.0 as u32 & 0xFFFF) as u16 as i16 as i32
}

fn hi_word(value: LPARAM) -> i32 {
    ((value.0 as u32 >> 16) & 0xFFFF) as u16 as i16 as i32
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn decode_char(unit: u16, pending_high: &mut Option<u16>) -> Option<char> {
    if (0xD800..=0xDBFF).contains(&unit) {
        *pending_high = Some(unit);
        return None;
    }
    if (0xDC00..=0xDFFF).contains(&unit) {
        let high = pending_high.take()?;
        let scalar = 0x10000 + ((u32::from(high) - 0xD800) << 10) + (u32::from(unit) - 0xDC00);
        return char::from_u32(scalar);
    }
    *pending_high = None;
    char::from_u32(u32::from(unit))
}

fn dock_index(widgets: &WidgetsSettings, uid: &str) -> Option<usize> {
    widgets.widgets.iter().position(|widget| widget.uid == uid && widget.kind == "app_dock")
}

fn clean_pasted_text(raw: &str, limit: usize) -> String {
    let mut result = String::new();
    for ch in raw.chars() {
        if ch.is_control() {
            if (ch == '\r' || ch == '\n' || ch == '\t')
                && !result.is_empty()
                && !result.ends_with(' ')
            {
                result.push(' ');
            }
            continue;
        }
        if utf16_len(&result) + ch.len_utf16() > limit {
            break;
        }
        result.push(ch);
    }
    result
}

fn clipboard_text(window: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(Some(window)).is_err() {
            return None;
        }
        let value = (|| {
            let handle = GetClipboardData(u32::from(CF_UNICODETEXT.0)).ok()?;
            let pointer = GlobalLock(HGLOBAL(handle.0)) as *const u16;
            if pointer.is_null() {
                return None;
            }
            let mut length = 0usize;
            while length < 1_048_576 && *pointer.add(length) != 0 {
                length += 1;
            }
            let slice = std::slice::from_raw_parts(pointer, length);
            let text = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(HGLOBAL(handle.0));
            Some(text)
        })();
        let _ = CloseClipboard();
        value
    }
}

fn set_clipboard_text(window: HWND, text: &str) {
    unsafe {
        if OpenClipboard(Some(window)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        wide.push(0);
        if let Ok(handle) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) {
            let pointer = GlobalLock(handle) as *mut u16;
            if !pointer.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), pointer, wide.len());
                let _ = GlobalUnlock(handle);
                if SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(handle.0))).is_err() {
                    let _ = windows::Win32::Foundation::GlobalFree(Some(handle));
                }
            } else {
                let _ = windows::Win32::Foundation::GlobalFree(Some(handle));
            }
        }
        let _ = CloseClipboard();
    }
}

/// Only photos that fill more than their own size get help.
fn wants_enhance(settings: &PlaybackSettings, fit: &str, path: &str) -> bool {
    settings.enhance && fit != "center" && media_jobs::media_kind_for_path(Path::new(path)) == "image"
}

fn text(value: &Json, key: &str, fallback: &str) -> String {
    value
        .str_field(key)
        .map(str::to_string)
        .unwrap_or_else(|| fallback.to_string())
}

fn number(value: &Json, key: &str) -> f64 {
    value.num_field(key).unwrap_or(0.0)
}

#[cfg(test)]
fn selected_output_row(row: &Json, selected: &str) -> bool {
    selected_output_row_in(row, selected, 0)
}

fn selected_output_row_in(row: &Json, selected: &str, total_outputs: usize) -> bool {
    selected.is_empty()
        || (selected == PRIMARY_TARGET && (flag(row, "primary") || total_outputs == 1))
        || text(row, "monitor", "") == selected
        || text(row, "target", "") == selected
}

fn flag(value: &Json, key: &str) -> bool {
    value.bool_field(key).unwrap_or(false)
}

fn executable() -> Result<PathBuf> {
    paths::executable()
}

fn guid_string() -> String {
    let guid = unsafe { windows::Win32::System::Com::CoCreateGuid() }.unwrap_or_default();
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        guid.data1,
        guid.data2,
        guid.data3,
        guid.data4[0],
        guid.data4[1],
        guid.data4[2],
        guid.data4[3],
        guid.data4[4],
        guid.data4[5],
        guid.data4[6],
        guid.data4[7]
    )
}

impl App {
    fn create() -> Result<Box<Self>> {
        let com = UiCom::new()?;
        let accessibility_state = Arc::new(accessibility::AccessibilityState::default());
        let directory = paths::data_directory()?;
        let identity = local_identity()?;
        let library = Library::open()?;
        let mut app = Box::new(Self {
            window: HWND::default(),
            dpi: 96,
            directory,
            identity,
            library,
            path: String::new(),
            relinking: String::new(),
            relink_selection: String::new(),
            selected_output: String::new(),
            fit: "fill".into(),
            monitor_mode: "per-monitor".into(),
            startup_enabled: false,
            selection_error: String::new(),
            current_asset: String::new(),
            desk_picture: Default::default(),
            desk_known: false,
            preview: Json::Null,
            optimization: Json::Null,
            optimizer_choice: "balanced".into(),
            outputs: Vec::new(),
            library_view: Vec::new(),
            playlists: Vec::new(),
            drafts: BTreeMap::new(),
            settings: PlaybackSettings::default(),
            running: false,
            paused_now: false,
            playback_active: false,
            busy: false,
            active_job: String::new(),
            pending_action: String::new(),
            closing: false,
            close_requested: false,
            initialized: false,
            mapping_dirty: false,
            still_dirty: true,
            live_pending: false,
            applied_taskbar: TaskbarSettings::default(),
            applied_hud: TaskbarHudSettings::default(),
            peek: None,
            top_bar: TopBarSettings::default(),
            applied_top_bar: TopBarSettings::default(),
            top_bar_picture: None,
            applied_start_menu: StartMenuSettings::default(),
            desktop_error: String::new(),
            system_dpi: 96,
            zoom_steps: 0,
            radial_pending: false,
            applied_widgets: WidgetsSettings::default(),
            widgets_error: String::new(),
            wgt_desk: HashMap::new(),
            queued_taskbar_action: None,
            queued_hud_action: None,
            queued_start_menu_action: None,
            queued_radial_action: None,
            queued_widgets_action: None,
            queued_startup_target: None,
            queued_status: false,
            pending_startup_target: None,
            last_ui_refresh_poll: None,
            conversion_serial: 0,
            skip_auto_optimize: false,
            cancel: Arc::new(AtomicBool::new(false)),
            worker: None,
            result: Arc::new(Mutex::new(None)),
            canvas: Canvas::new(),
            scene: Scene::default(),
            controls: BTreeMap::new(),
            motion: Motion::new(),
            wheel_rest: 0.0,
            show_focus: false,
            center_scroll: [0; layout::PAGE_COUNT as usize],
            right_scroll: [0; layout::PAGE_COUNT as usize],
            taskbar: TaskbarSettings::default(),
            taskbar_hud: TaskbarHudSettings::default(),
            start_menu: StartMenuSettings::default(),
            radial: RadialSettings::default(),
            widgets: WidgetsSettings::default(),
            taskbar_status_text: "Default Windows taskbar".into(),
            other_taskbar_app: None,
            start_menu_status_text: default_start_menu_status(),
            radial_prompt: String::new(),
            radial_icons: rutova_win::shell_icons::IconCache::new(),
            own_taskbar: None,
            own_start: None,
            own_widgets: HashMap::new(),
            size_anchor: None,
            desk_hover: None,
            hovered_close: false,
            wheel_hover: None,
            closing_popup: None,
            camera_window: (0.0, 0.0),
            slide_window: (0.0, 0.0),
            recording_radial_trigger: false,
            recorded_key: false,
            search: Default::default(),
            wgt_category_filter: -1,
            wgt_catalog_view: Vec::new(),
            wgt_loaded_uid: String::new(),
            wgt_thumbs: BTreeMap::new(),
            wgt_preview_key: String::new(),
            wgt_preview_still: None,
            wgt_preview_summary: String::new(),
            page: 0,
            inspector_tab: INSPECTOR_CLOSED,
            desktop_tab: DESKTOP_TAB_TASKBAR,
            settings_tab: layout::SETTINGS_TAB_GENERAL,
            search_tab: 0,
            widgets_tab: layout::WIDGETS_TAB_ADD,
            library_filter: 0,
            focused: 0,
            hovered: 0,
            hovered_item: -1,
            pressed: 0,
            popup: 0,
            popup_top: 0,
            popup_selected: 0,
            popup_rect: Rect::default(),
            drag_pane: 0,
            desk_drag: None,
            drag_start: 0.0,
            drag_offset: 0.0,
            last_status: Json::Object(Default::default()),
            brand: None,
            thumbnail: None,
            preview_bitmap: None,
            preview_path: String::new(),
            library_bitmaps: BTreeMap::new(),
            import_queue: Vec::new(),
            repair_queue: Vec::new(),
            repair_target: String::new(),
            pending_selection: String::new(),
            pending_selection_apply: false,
            fix_fit_pending: false,
            pending_high_surrogate: None,
            accessible: None,
            accessibility_state: accessibility_state.clone(),
            available_update: updates::load_state().available,
            update_pending: Arc::new(Mutex::new(None)),
            seen: Arc::default(),
            seen_pending: Arc::default(),
            looked_at: None,
            looking: false,
            resting: false,
            waking: false,
            lighter: false,
            update_step: Arc::new(Mutex::new(render::UpdateStep::Ready)),
            update_stop: Arc::default(),
            picker: None,
            update_modal_open: false,
            update_modal_hover: 0,
            update_modal_pressed: 0,
            still_capture: false,
            minimized: false,
            paint_retries: 0,
            _com: com,
        });
        app.read_selection()?;
        OBSERVED.store(&mut *app as *mut App, Ordering::SeqCst);
        let app_pointer = &mut *app as *mut App;
        app.accessibility_state
            .app
            .store(app_pointer, Ordering::Release);
        if let Err(error) = app.initialize() {
            OBSERVED.store(std::ptr::null_mut(), Ordering::SeqCst);
            return Err(error);
        }
        Ok(app)
    }

    fn initialize(&mut self) -> Result<()> {
        let _active = UiGuard::enter();
        let class_name = to_wide("RutovaControl");
        let module = unsafe { GetModuleHandleW(None) }.map_err(|_| Error::new("App location"))?;
        let instance = windows::Win32::Foundation::HINSTANCE(module.0);
        let (big_icon, small_icon) = rutova_win::icon::load_app_icons(instance);
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            hInstance: instance,
            lpfnWndProc: Some(window_proc),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            hIcon: big_icon,
            hIconSm: small_icon,
            style: CS_DBLCLKS,
            ..Default::default()
        };
        let atom = unsafe { RegisterClassExW(&class) };
        if atom == 0 && rutova_win::error::last_error() != 1410 {
            return Err(rutova_win::error::win32_error(
                "Register control app",
                rutova_win::error::last_error(),
            ));
        }
        let title = to_wide("Rutova");
        self.window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_name.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                1080,
                790,
                None,
                None,
                Some(instance),
                None,
            )
        }
        .map_err(|_| {
            rutova_win::error::win32_error(
                "Open Rutova",
                rutova_win::error::last_error(),
            )
        })?;
        rutova_win::icon::apply_window_icons(self.window, big_icon, small_icon);
        self.system_dpi = dpi_for_window(self.window);
        self.load_zoom();
        self.refresh_zoom();
        unsafe {
            DragAcceptFiles(self.window, true);
        }
        self.create_controls();
        self.read_still_branding();
        self.place();
        self.size_window(None);
        self.refresh_zoom();
        self.place();
        let mut wr = RECT::default();
        let mut cr = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.window, &mut wr);
            let _ = GetClientRect(self.window, &mut cr);
        }
        self.apply_dark_chrome();
        self.set_controls();
        self.refresh_library();
        self.queue_library_repairs();
        self.refresh_playlists("");
        if let Some(index) = self.library.find(&self.path) {
            self.select_library(index, false);
        }
        self.enabled();
        self.initialized = true;
        self.timer(TIMER_REST, Some(REST_AFTER_MS));
        self.sync_update_badge();
        self.show_own_folders();
        self.spawn_update_check(false);
        std::thread::spawn(updates::clear_downloads);
        unsafe {
            let _ = ShowWindow(self.window, SW_SHOW);
        }
        self.repaint();
        LAYOUT_PENDING.store(false, Ordering::Release);
        self.job("status", true);
        Ok(())
    }

    fn apply_dark_chrome(&self) {
        let dark: BOOL = BOOL(1);
        if unsafe {
            DwmSetWindowAttribute(
                self.window,
                DWMWINDOWATTRIBUTE(20),
                &dark as *const _ as *const core::ffi::c_void,
                std::mem::size_of::<BOOL>() as u32,
            )
        }
        .is_err()
        {
            let _ = unsafe {
                DwmSetWindowAttribute(
                    self.window,
                    DWMWINDOWATTRIBUTE(19),
                    &dark as *const _ as *const core::ffi::c_void,
                    std::mem::size_of::<BOOL>() as u32,
                )
            };
        }
        let caption = COLORREF(0x00050505);
        let caption_text = COLORREF(0x00F5F5F5);
        let border = COLORREF(0x00262626);
        let corner: u32 = 2;
        let _ = unsafe {
            DwmSetWindowAttribute(
                self.window,
                DWMWINDOWATTRIBUTE(33),
                &corner as *const _ as *const core::ffi::c_void,
                4,
            )
        };
        let _ = unsafe {
            DwmSetWindowAttribute(
                self.window,
                DWMWINDOWATTRIBUTE(35),
                &caption as *const _ as *const core::ffi::c_void,
                4,
            )
        };
        let _ = unsafe {
            DwmSetWindowAttribute(
                self.window,
                DWMWINDOWATTRIBUTE(36),
                &caption_text as *const _ as *const core::ffi::c_void,
                4,
            )
        };
        let _ = unsafe {
            DwmSetWindowAttribute(
                self.window,
                DWMWINDOWATTRIBUTE(34),
                &border as *const _ as *const core::ffi::c_void,
                4,
            )
        };
    }

    fn read_still_branding(&mut self) {
        self.brand =
            imaging::load_branding_png(include_bytes!("../../../assets/branding.png"))
                .ok()
                .map(Arc::new);
    }

    fn add(&mut self, kind: Kind, title: &str, id: i32) -> &mut Widget {
        let widget = Widget::new(id, kind, title);
        self.controls.insert(id, widget);
        self.controls.get_mut(&id).unwrap()
    }

    fn control(&self, id: i32) -> Option<&Widget> {
        self.controls.get(&id)
    }

    fn control_mut(&mut self, id: i32) -> Option<&mut Widget> {
        self.controls.get_mut(&id)
    }
}

fn control_specs() -> Vec<(Kind, &'static str, i32)> {
    vec![
        (Kind::Button, "Add wallpaper", BROWSE),
        (Kind::Button, "Remove", REMOVE_ITEM),
        (Kind::List, "", LIBRARY_LIST),
        (Kind::Button, "Apply wallpaper", APPLY),
        (Kind::Label, "Checking status…", STATUS_TITLE),
        (Kind::Label, "", STATUS_DETAIL),
        (Kind::Button, "Pause", PAUSE_BUTTON),
        (Kind::Button, "Restore", STOP_BUTTON),
        (Kind::Button, "Refresh status", REFRESH_STATUS),
        (Kind::Combo, "", FULLSCREEN_COMBO),
        (Kind::Combo, "", FOCUS_COMBO),
        (Kind::Combo, "", COVERED_COMBO),
        (Kind::Combo, "", POWER_COMBO),
        (Kind::Edit, "", SEARCH_BOX),
        (Kind::Combo, "", SORT_COMBO),
        (Kind::Button, "Favorite", FAVORITE_BUTTON),
        (Kind::Button, "Pin", PIN_BUTTON),
        (Kind::Button, "Up", LIBRARY_UP),
        (Kind::Button, "Down", LIBRARY_DOWN),
        (Kind::Combo, "", PRESET_COMBO),
        (Kind::Button, "Start with Windows", STARTUP_BUTTON),
        (Kind::Combo, "", PLAYLIST_COMBO),
        (Kind::Edit, "", PLAYLIST_NAME),
        (Kind::Button, "Create", PLAYLIST_CREATE),
        (Kind::Button, "Rename", PLAYLIST_RENAME),
        (Kind::Button, "Delete", PLAYLIST_DELETE),
        (Kind::List, "", PLAYLIST_ITEMS),
        (Kind::Button, "Add", PLAYLIST_ADD),
        (Kind::Button, "Remove", PLAYLIST_REMOVE),
        (Kind::Button, "Up", PLAYLIST_UP),
        (Kind::Button, "Down", PLAYLIST_DOWN),
        (Kind::Combo, "", PLAYLIST_INTERVAL),
        (Kind::Button, "Shuffle", PLAYLIST_SHUFFLE),
        (Kind::Button, "Loop", PLAYLIST_LOOP),
        (Kind::Button, "Play playlist", PLAYLIST_START),
        (Kind::Button, "Previous", PLAYLIST_PREVIOUS),
        (Kind::Button, "Next", PLAYLIST_NEXT),
        (Kind::Combo, "", OPTIMIZER_PRESET),
        (Kind::Button, "Cancel", CANCEL_CONVERSION),
        (Kind::Button, "Play my own file", PLAY_ORIGINAL),
        (Kind::Button, "Play the lighter copy", PLAY_PREPARED),
        (Kind::Button, "Delete the lighter copy", REMOVE_PREPARED),
        (Kind::Button, "Find a moved file", RELINK_SOURCE),
        (Kind::Button, "Check first", OPTIMIZE_BUTTON),
        (Kind::Button, "Make the copy", CONVERT_BUTTON),
        (
            Kind::Label,
            "Pick a video on the Wallpaper page first. Check first shows how much smaller the copy will be.",
            OPTIMIZATION_INFO,
        ),
        (Kind::Button, "Fill", FIT_FILL),
        (Kind::Button, "Fit", FIT_FIT),
        (Kind::Button, "Stretch", FIT_STRETCH),
        (Kind::Button, "Center", FIT_CENTER),
        (Kind::Button, "", layout::SCREEN_BASE),
        (Kind::Button, "", layout::SCREEN_BASE + 1),
        (Kind::Button, "", layout::SCREEN_BASE + 2),
        (Kind::Button, "", layout::SCREEN_BASE + 3),
        (Kind::Button, "", layout::SCREEN_BASE + 4),
        (Kind::Button, "", layout::SCREEN_BASE + 5),
        (Kind::Button, "", layout::SCREEN_BASE + 6),
        (Kind::Button, "", layout::SCREEN_BASE + 7),
        (Kind::Button, "Each its own", layout::SCREEN_MODE_BASE),
        (Kind::Button, "Same on all", layout::SCREEN_MODE_BASE + 1),
        (Kind::Button, "One across all", layout::SCREEN_MODE_BASE + 2),
        (Kind::Button, "[x] Enhance picture", layout::PHOTO_ENHANCE),
        (Kind::Button, "[ ] Move with music", layout::MUSIC_MOVES),
        (Kind::Button, "Native", FPS_CAP_NATIVE),
        (Kind::Button, "30", FPS_CAP_30),
        (Kind::Button, "60", FPS_CAP_60),
        (Kind::Button, "120", FPS_CAP_120),
        (Kind::Button, "Off", TRANSITION_OFF),
        (Kind::Button, "300ms", TRANSITION_300),
        (Kind::Button, "500ms", TRANSITION_500),
        (Kind::Button, "1s", TRANSITION_1000),
        (Kind::Button, "[x] Mute audio", AUDIO_MUTE),
        (Kind::Slider, "", AUDIO_VOLUME),
        (Kind::Label, "50%", AUDIO_VOLUME_VAL),
        (Kind::Button, "[x] Auto-mute on other audio", AUDIO_AUTO_OTHER),
        (Kind::Button, "[x] Auto-mute in fullscreen", AUDIO_AUTO_FS),
        (Kind::Slider, "", SPEED_SLIDER),
        (Kind::Label, "0", 225),
        (Kind::Label, "0", 226),
        (Kind::Label, "0", 227),
        (Kind::Label, "0", 228),
        (Kind::Label, "0", 229),
        (Kind::Slider, "", VISUAL_BRIGHTNESS),
        (Kind::Slider, "", VISUAL_CONTRAST),
        (Kind::Slider, "", VISUAL_SATURATION),
        (Kind::Slider, "", VISUAL_HUE),
        (Kind::Slider, "", VISUAL_SHARPNESS),
        (Kind::Button, "Reset", layout::RESET_BUTTON),
        (Kind::Button, "All", FILTER_ALL),
        (Kind::Button, "Favorites", FILTER_FAVORITES),
        (Kind::Button, "Pinned", FILTER_PINNED),
        (Kind::Button, "Wallpaper", TAB_WALLPAPER),
        (Kind::Button, "Playlists", TAB_PLAYLISTS),
        (Kind::Button, "Settings", TAB_TOOLS),
        (Kind::Button, "Desktop", TAB_DESKTOP),
        (Kind::Button, "Widgets", TAB_WIDGETS),
        (Kind::Button, "Search", TAB_SEARCH),
        (Kind::Button, "[x] Search bar", layout::SEARCH_ON),
        (Kind::Button, "Alt + Space", layout::SEARCH_SHORTCUT),
        (Kind::Button, "Change", layout::SEARCH_CHANGE),
        (Kind::Label, "", layout::SEARCH_PROBLEM),
        (Kind::Button, "", layout::SEARCH_FREE_BASE),
        (Kind::Button, "", layout::SEARCH_FREE_BASE + 1),
        (Kind::Button, "", layout::SEARCH_FREE_BASE + 2),
        (Kind::Button, "Search bar", layout::SEARCH_WIN),
        (Kind::Button, "Start", layout::SEARCH_WIN_START),
        (Kind::Button, "Normal", layout::SEARCH_NORMAL),
        (Kind::Button, "Large", layout::SEARCH_LARGE),
        (Kind::Button, "Favourites", layout::SEARCH_FULL),
        (Kind::Button, "Only the bar", layout::SEARCH_COMPACT),
        (Kind::Combo, "", layout::SEARCH_ENGINE),
        (Kind::Combo, "", layout::SEARCH_KEEP),
        (Kind::Combo, "", layout::SEARCH_GAP),
        (Kind::Button, "Search bar", layout::SEARCH_TAB_BASE),
        (Kind::Button, "Tools", layout::SEARCH_TAB_BASE + 1),
        (Kind::Combo, "", layout::SEARCH_THEME),
        (Kind::Combo, "", layout::SEARCH_HYPER),
        (Kind::Combo, "", layout::SEARCH_HYPER_KEYS),
        (Kind::Combo, "", layout::SEARCH_HYPER_TAP),
        (Kind::Button, "Choose folder", layout::SEARCH_SCRIPTS),
        (Kind::Button, "Remove", layout::SEARCH_NO_SCRIPTS),
        (Kind::Combo, "", layout::SEARCH_SNOOZE),
        (Kind::Button, "Sound", layout::SEARCH_SOUND),
        (Kind::Button, "Online answers", layout::SEARCH_ONLINE),
        (Kind::List, "", layout::SEARCH_LIST),
        (Kind::Button, "Remove", layout::SEARCH_REMOVE),
        (Kind::Button, "Reset ranking", layout::SEARCH_CLEAR),
        (Kind::Edit, "1.00", SPEED_VALUE),
        (Kind::Button, "Display", INSPECTOR_TAB_BASE),
        (Kind::Button, "Motion", INSPECTOR_TAB_BASE + 1),
        (Kind::Button, "Picture", INSPECTOR_TAB_BASE + 2),
        (Kind::Button, "Sound", INSPECTOR_TAB_BASE + 3),
        (Kind::Button, "-", ZOOM_OUT_BUTTON),
        (Kind::Button, "+", ZOOM_IN_BUTTON),
        (Kind::Button, "Adjust", ADJUST_BUTTON),
        (Kind::Button, "General", SETTINGS_TAB_BASE),
        (Kind::Button, "Pausing", SETTINGS_TAB_BASE + 1),
        (Kind::Button, "Day and night", SETTINGS_TAB_BASE + 2),
        (Kind::Button, "Lighter copy", SETTINGS_TAB_BASE + 3),
        (Kind::Button, "About", SETTINGS_TAB_BASE + 4),
        (Kind::Button, "Add widgets", WIDGETS_TAB_BASE),
        (Kind::Button, "My widgets", WIDGETS_TAB_BASE + 1),
        (Kind::Button, "Apply to desktop", DESKTOP_APPLY_BUTTON),
        (Kind::Button, "Undo", DESKTOP_UNDO_BUTTON),
        (Kind::Button, "App Wheel", DESKTOP_WHEEL_TAB_BUTTON),
        (Kind::Button, "1×", SPEED_RESET),
        (Kind::Button, "[x] Keyboard shortcuts", HOTKEYS_TOGGLE),
        (Kind::Combo, "", HOTKEY_SCHEME_COMBO),
        (Kind::Edit, "", PAUSE_APPS_EDIT),
        (Kind::Button, "Save", PAUSE_APPS_SAVE),
        (Kind::Button, "Choose apps", PAUSE_APPS_CYCLE),
        (Kind::Combo, "", AUTO_SWITCH_MODE),
        (Kind::Combo, "", AUTO_SWITCH_HOURS),
        (Kind::Combo, "", AUTO_SWITCH_NIGHT_HOUR),
        (Kind::Button, "Set Day", SET_DAY_WALLPAPER),
        (Kind::Button, "×", CLEAR_DAY_WALLPAPER),
        (Kind::Button, "Set Night", SET_NIGHT_WALLPAPER),
        (Kind::Button, "×", CLEAR_NIGHT_WALLPAPER),
        (Kind::Button, "New update", UPDATE_BUTTON),
        (Kind::Button, "Check for updates", UPDATE_CHECK),
        (Kind::Button, "", APP_FOLDER),
        (Kind::Button, "", SETTINGS_FOLDER),
        (Kind::Button, "", COPIES_FOLDER),
        (Kind::Button, "[x] Style my taskbar", CHK_TB_ENABLED),
        (Kind::Button, "Reset", BTN_TB_RESTORE),
        (Kind::Button, "Clear", BTN_TB_STYLE_BASE),
        (Kind::Button, "Pill", BTN_TB_STYLE_BASE + 1),
        (Kind::Button, "Islands", BTN_TB_STYLE_BASE + 2),
        (Kind::Button, "Shelf", BTN_TB_STYLE_BASE + 3),
        (Kind::Button, "Prism", BTN_TB_STYLE_BASE + 4),
        (Kind::Label, "Darkness · 0%", LBL_TB_OPACITY),
        (Kind::Slider, "", SLD_TB_OPACITY),
        (Kind::Button, "[ ] Top bar", layout::TOP_BAR_ON),
        (Kind::Button, "[x] Logo", 581),
        (Kind::Button, "[x] App name", 582),
        (Kind::Button, "[x] Menus", 583),
        (Kind::Button, "[x] Date", 596),
        (Kind::Button, "[x] Battery", 584),
        (Kind::Button, "[x] Wi-Fi", 585),
        (Kind::Button, "[x] Sound", 593),
        (Kind::Button, "[x] Search", 594),
        (Kind::Button, "[x] Controls", 595),
        (Kind::Button, "[x] Seconds", 597),
        (Kind::Button, "[x] Clock in the middle", 598),
        (Kind::Button, "[x] All screens", 599),
        (Kind::Button, "Full", layout::TOP_BAR_SHAPES[0]),
        (Kind::Button, "Pill", layout::TOP_BAR_SHAPES[1]),
        (Kind::Button, "Islands", layout::TOP_BAR_SHAPES[2]),
        (Kind::Label, "Darkness 40%", layout::TOP_BAR_DARK.0),
        (Kind::Slider, "", layout::TOP_BAR_DARK.1),
        (Kind::Label, "Size 100%", layout::TOP_BAR_SIZE.0),
        (Kind::Slider, "", layout::TOP_BAR_SIZE.1),
        (Kind::Button, "[ ] Floating bar", CHK_TB_FLOATING),
        (Kind::Button, "[ ] Clock seconds", CHK_TB_SECONDS),
        (Kind::Button, "[ ] Middle click closes apps", CHK_TB_MIDDLE),
        (Kind::Button, "[x] Hide the thin line on top", CHK_TB_HIDE_BORDER),
        (Kind::Button, "[ ] Solid when maximized", CHK_TB_MAXIMIZED),
        (Kind::Label, "Round corners · Auto", LBL_TB_RADIUS),
        (Kind::Slider, "", SLD_TB_RADIUS),
        (Kind::Button, "[x] Enable App Launcher", CHK_RADIAL_ENABLED),
        (Kind::Button, "Open", BTN_RADIAL_OPEN),
        (Kind::Button, "Hover", BTN_RADIAL_MODE_BASE),
        (Kind::Button, "Wait", BTN_RADIAL_MODE_BASE + 1),
        (Kind::Button, "Click", BTN_RADIAL_MODE_BASE + 2),
        (Kind::Button, "[x] Outer flick launch", CHK_RADIAL_FLICK),
        (Kind::Button, "[x] Floating edge tab", CHK_RADIAL_FLOATING_BTN),
        (Kind::Button, "[x] Hide on overlap", CHK_RADIAL_HIDE_OVERLAP),
        (Kind::Button, "[x] Hide in fullscreen", CHK_RADIAL_HIDE_FULLSCREEN),
        (Kind::Combo, "", CMB_RADIAL_ANIM),
        (Kind::Label, "Spread · 138 px", LBL_RADIAL_RADIUS),
        (Kind::Slider, "", SLD_RADIAL_RADIUS),
        (Kind::List, "", RADIAL_ITEMS_LIST),
        (Kind::Button, "+ App", BTN_RADIAL_ADD_APP),
        (Kind::Button, "+ Folder", BTN_RADIAL_ADD_FOLDER),
        (Kind::Combo, "", CMB_RADIAL_ADD_PRESET),
        (Kind::Button, "Move left", BTN_RADIAL_ITEM_UP),
        (Kind::Button, "Remove", BTN_RADIAL_ITEM_REMOVE),
        (Kind::Button, "Ctrl+Alt+Space", BTN_RADIAL_TRIGGER),
        (Kind::Label, "Wait 140 ms", LBL_RADIAL_DWELL),
        (Kind::Slider, "", SLD_RADIAL_DWELL),
        (Kind::Button, "Reset", BTN_RADIAL_RESET),
        (Kind::Label, "Darkness 88%", LBL_RADIAL_GLASS),
        (Kind::Slider, "", SLD_RADIAL_GLASS),
        (Kind::Button, "Change", BTN_RADIAL_CHANGE),
        (Kind::Label, "Animation", LBL_RADIAL_ANIM),
        (Kind::Button, "Custom", TASKBAR_CUSTOM),
        (Kind::Button, "Custom", START_CUSTOM),
        (Kind::Button, "Custom", WIDGET_CUSTOM),
        (Kind::Button, "", WIDGET_CHOICE_BASE),
        (Kind::Button, "", WIDGET_CHOICE_BASE + 1),
        (Kind::Button, "", WIDGET_CHOICE_BASE + 2),
        (Kind::Button, "", WIDGET_CHOICE_BASE + 3),
        (Kind::Button, "Taskbar", BTN_DESKTOP_TAB_TB),
        (Kind::Button, "Live Stats", BTN_DESKTOP_TAB_STATS),
        (Kind::Button, "Start Menu", BTN_DESKTOP_TAB_SM),
        (Kind::Button, "[x] Enable Taskbar Stats", CHK_HUD_ENABLED),
        (Kind::Button, "Reset", BTN_HUD_RESET),
        (Kind::Button, "[x] CPU monitor", CHK_HUD_CPU),
        (Kind::Button, "[x] RAM memory", CHK_HUD_RAM),
        (Kind::Button, "[x] GPU engine", CHK_HUD_GPU),
        (Kind::Button, "[x] Network speed", CHK_HUD_NET),
        (Kind::Button, "[x] SSD / Disk", CHK_HUD_SSD),
        (Kind::Combo, "", CMB_HUD_CPU_UNIT),
        (Kind::Combo, "", CMB_HUD_RAM_UNIT),
        (Kind::Combo, "", CMB_HUD_GPU_UNIT),
        (Kind::Combo, "", CMB_HUD_NET_UNIT),
        (Kind::Combo, "", CMB_HUD_SSD_UNIT),
        (Kind::Button, "0.5s Fast", BTN_HUD_RATE_BASE),
        (Kind::Button, "1s Normal", BTN_HUD_RATE_BASE + 1),
        (Kind::Button, "2s Eco", BTN_HUD_RATE_BASE + 2),
        (Kind::Button, "[ ] Compact layout", CHK_HUD_COMPACT),
        (Kind::Button, "[ ] Offset for Widgets", CHK_HUD_AVOID_WIDGETS),
        (Kind::Button, "[x] Enable Start Menu", CHK_SM_ENABLED),
        (Kind::Button, "Reset", BTN_SM_RESTORE),
        (Kind::Button, "Clear", BTN_SM_STYLE_BASE),
        (Kind::Button, "Glass", BTN_SM_STYLE_BASE + 1),
        (Kind::Button, "Prism", BTN_SM_STYLE_BASE + 2),
        (Kind::Label, "Darkness · 0%", LBL_SM_OPACITY),
        (Kind::Slider, "", SLD_SM_OPACITY),
        (Kind::Button, "Same as Windows", BTN_SM_SIZE_BASE),
        (Kind::Button, "Compact", BTN_SM_SIZE_BASE + 1),
        (Kind::Button, "Wide", BTN_SM_SIZE_BASE + 2),
        (Kind::Button, "[x] Pinned only", CHK_SM_HIDE_REC),
        (Kind::Button, "[x] Hide All Apps", CHK_SM_HIDE_ALL),
        (Kind::Button, "[ ] Hide search bar", CHK_SM_HIDE_SEARCH),
        (Kind::Button, "[ ] Hide footer", CHK_SM_HIDE_FOOTER),
        (Kind::Label, "Round corners · 28 px", LBL_SM_RADIUS),
        (Kind::Slider, "", SLD_SM_RADIUS),
        (Kind::Button, "[ ] Show widgets", CHK_WGT_ENABLED),
        (Kind::Button, "Lock all", BTN_WGT_LOCK_ALL),
        (Kind::Button, "All", BTN_WGT_CAT_ALL),
        (Kind::Button, WGT_CATEGORIES[0].1, BTN_WGT_CAT_BASE),
        (Kind::Button, WGT_CATEGORIES[1].1, BTN_WGT_CAT_BASE + 1),
        (Kind::Button, WGT_CATEGORIES[2].1, BTN_WGT_CAT_BASE + 2),
        (Kind::Button, WGT_CATEGORIES[3].1, BTN_WGT_CAT_BASE + 3),
        (Kind::Button, WGT_CATEGORIES[4].1, BTN_WGT_CAT_BASE + 4),
        (Kind::Button, WGT_CATEGORIES[5].1, BTN_WGT_CAT_TILES),
        (Kind::List, "", LST_WGT_CATALOG),
        (Kind::Button, "Add this widget", BTN_WGT_ADD),
        (Kind::Button, "Add a set of five", BTN_WGT_STARTER),
        (Kind::List, "", LST_WGT_ACTIVE),
        (Kind::Button, "Hide", BTN_WGT_TOGGLE_VIS),
        (Kind::Button, "Remove", BTN_WGT_REMOVE),
        (Kind::Button, "Remove all", BTN_WGT_CLEAR_ALL),
        (Kind::Label, "Select an active widget", LBL_WGT_SELECTED),
        (Kind::Button, "[ ] Lock in place", CHK_WGT_LOCK_ONE),
        (Kind::Button, WGT_UI_SURFACES[0].1, BTN_WGT_SURF_BASE),
        (Kind::Button, WGT_UI_SURFACES[1].1, BTN_WGT_SURF_BASE + 1),
        (Kind::Button, WGT_UI_SURFACES[2].1, BTN_WGT_SURF_BASE + 2),
        (Kind::Button, WGT_UI_SURFACES[3].1, BTN_WGT_SURF_BASE + 3),
        (Kind::Button, WIDGET_ACCENT_PRESETS[0].0, BTN_WGT_ACCENT_BASE),
        (Kind::Button, WIDGET_ACCENT_PRESETS[1].0, BTN_WGT_ACCENT_BASE + 1),
        (Kind::Button, WIDGET_ACCENT_PRESETS[2].0, BTN_WGT_ACCENT_BASE + 2),
        (Kind::Button, WIDGET_ACCENT_PRESETS[3].0, BTN_WGT_ACCENT_BASE + 3),
        (Kind::Button, WIDGET_ACCENT_PRESETS[4].0, BTN_WGT_ACCENT_BASE + 4),
        (Kind::Button, WIDGET_ACCENT_PRESETS[5].0, BTN_WGT_ACCENT_BASE + 5),
        (Kind::Combo, "", CMB_WGT_TEXT_MODE),
        (Kind::Combo, "", CMB_WGT_SNAP),
        (Kind::Label, "Size 100%", LBL_WGT_SCALE),
        (Kind::Slider, "", SLD_WGT_SCALE),
        (Kind::Label, "Background 85%", LBL_WGT_OPACITY),
        (Kind::Slider, "", SLD_WGT_OPACITY),
        (Kind::Label, "Option", LBL_WGT_PARAM),
        (Kind::Edit, "", EDT_WGT_PARAM),
        (Kind::Button, "Browse…", BTN_WGT_PARAM_BROWSE),
        (Kind::Button, "Reset", BTN_WGT_PARAM_RESET),
    ]
}

impl App {
    fn create_controls(&mut self) {
        let specs = control_specs();
        self.init_controls_from(specs);
    }

    fn init_controls_from(&mut self, specs: Vec<(Kind, &'static str, i32)>) {
        for (kind, title, id) in specs {
            self.add(kind, title, id);
        }
        for (index, source) in WallpaperSources::all.iter().enumerate() {
            let widget = self.add(Kind::Button, source.name, WALLPAPER_SOURCE_BASE + index as i32);
            widget.name = source.name.into();
            widget.hint = source.subtitle.into();
        }
        if let Some(widget) = self.control_mut(FULLSCREEN_COMBO) {
            widget.items = vec![
                "Pause".into(),
                "Keep playing".into(),
                "Pause and free memory".into(),
            ];
        }
        if let Some(widget) = self.control_mut(FOCUS_COMBO) {
            widget.items = vec!["Keep playing".into(), "Pause".into()];
        }
        if let Some(widget) = self.control_mut(COVERED_COMBO) {
            widget.items = vec!["Pause".into(), "Keep playing".into()];
        }
        if let Some(widget) = self.control_mut(POWER_COMBO) {
            widget.items = vec![
                "Keep playing".into(),
                "Play at half speed".into(),
                "Pause".into(),
            ];
        }
        if let Some(widget) = self.control_mut(SORT_COMBO) {
            widget.items = vec!["Manual".into(), "Name".into(), "Recent".into()];
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(PRESET_COMBO) {
            widget.items = vec![
                "Automatic".into(),
                "As little as possible".into(),
                "Best picture".into(),
                "Never pause".into(),
                "My own choices".into(),
            ];
            widget.selected = 4;
        }
        let optimizer_index = if self.optimizer_choice == "quality" {
            2
        } else if self.optimizer_choice == "balanced" {
            1
        } else {
            0
        };
        if let Some(widget) = self.control_mut(OPTIMIZER_PRESET) {
            widget.items = vec![
                "Lightest".into(),
                "Balanced".into(),
                "Best picture, up to 4K".into(),
            ];
            widget.selected = optimizer_index;
        }
        if let Some(widget) = self.control_mut(SEARCH_BOX) {
            widget.hint = "Search…".into();
            widget.name = "Search wallpapers".into();
        }
        if let Some(widget) = self.control_mut(SPEED_SLIDER) {
            widget.low = 100;
            widget.high = 4000;
            widget.value = 1000;
        }
        let audio_volume = self.settings.audio.volume.clamp(0, 100);
        if let Some(widget) = self.control_mut(AUDIO_VOLUME) {
            widget.low = 0;
            widget.high = 100;
            widget.value = audio_volume;
        }
        for index in 0..5 {
            if let Some(widget) = self.control_mut(VISUAL_BRIGHTNESS + index) {
                widget.low = if index == 4 { 0 } else { -100 };
                widget.high = 100;
            }
        }
        if let Some(widget) = self.control_mut(PLAYLIST_NAME) {
            widget.limit = 128;
            widget.hint = "Playlist name".into();
        }
        if let Some(widget) = self.control_mut(SPEED_VALUE) {
            widget.limit = 5;
        }
        if let Some(widget) = self.control_mut(HOTKEY_SCHEME_COMBO) {
            widget.items = vec![
                "Ctrl + Alt".into(),
                "Ctrl + Shift".into(),
                "Alt + Shift".into(),
                "Win + Alt".into(),
            ];
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(PAUSE_APPS_EDIT) {
            widget.limit = 512;
            widget.hint = "For example: game.exe, blender.exe".into();
        }
        if let Some(widget) = self.control_mut(AUTO_SWITCH_MODE) {
            widget.items = vec![
                "Off".into(),
                "With Windows light and dark".into(),
                "By time of day".into(),
            ];
            widget.selected = 0;
        }
        let hour_labels: Vec<String> = (0..24).map(|h| format!("{h:02}:00")).collect();
        if let Some(widget) = self.control_mut(AUTO_SWITCH_HOURS) {
            widget.items = hour_labels.clone();
            widget.selected = 6;
        }
        if let Some(widget) = self.control_mut(AUTO_SWITCH_NIGHT_HOUR) {
            widget.items = hour_labels;
            widget.selected = 18;
        }
        let tb_opacity = i32::from(self.taskbar.opacity);
        let tb_radius = i32::from(self.taskbar.corner_radius);
        let sm_opacity = i32::from(self.start_menu.opacity);
        let sm_radius = i32::from(self.start_menu.corner_radius);
        let rw_radius = i32::from(self.radial.radius_dip);
        let rw_dwell = i32::from(self.radial.dwell_ms);
        if let Some(widget) = self.control_mut(SLD_TB_OPACITY) {
            widget.low = 0;
            widget.high = 100;
            widget.value = tb_opacity;
        }
        if let Some(widget) = self.control_mut(SLD_TB_RADIUS) {
            widget.low = 0;
            widget.high = 24;
            widget.value = tb_radius;
        }
        if let Some(widget) = self.control_mut(SLD_SM_OPACITY) {
            widget.low = 0;
            widget.high = 100;
            widget.value = sm_opacity;
        }
        if let Some(widget) = self.control_mut(SLD_SM_RADIUS) {
            widget.low = 0;
            widget.high = 28;
            widget.value = sm_radius;
        }
        if let Some(widget) = self.control_mut(SLD_RADIAL_RADIUS) {
            widget.low = 105;
            widget.high = 190;
            widget.value = rw_radius;
        }
        if let Some(widget) = self.control_mut(SLD_RADIAL_DWELL) {
            widget.low = 80;
            widget.high = 600;
            widget.value = rw_dwell;
        }
        if let Some(widget) = self.control_mut(SLD_RADIAL_GLASS) {
            widget.low = 55;
            widget.high = 100;
        }
        if let Some(widget) = self.control_mut(CMB_RADIAL_ANIM) {
            widget.items = vec![
                "Instant".into(),
                "Snappy".into(),
                "Smooth".into(),
                "Cinematic".into(),
            ];
            widget.selected = 1;
        }
        if let Some(widget) = self.control_mut(CMB_HUD_CPU_UNIT) {
            widget.items = CPU_UNITS.iter().map(|&(_, l)| l.into()).collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_HUD_RAM_UNIT) {
            widget.items = RAM_UNITS.iter().map(|&(_, l)| l.into()).collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_HUD_GPU_UNIT) {
            widget.items = GPU_UNITS.iter().map(|&(_, l)| l.into()).collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_HUD_NET_UNIT) {
            widget.items = NET_UNITS.iter().map(|&(_, l)| l.into()).collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_HUD_SSD_UNIT) {
            widget.items = SSD_UNITS.iter().map(|&(_, l)| l.into()).collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_WGT_TEXT_MODE) {
            widget.items = WIDGET_TEXT_MODES.iter().map(|&(_, l)| l.into()).collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_WGT_SNAP) {
            widget.items = WIDGET_SNAP_PRESETS.iter().map(|&(_, l)| l.into()).collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(SLD_WGT_SCALE) {
            widget.low = 70;
            widget.high = 180;
            widget.value = 100;
        }
        if let Some(widget) = self.control_mut(SLD_WGT_OPACITY) {
            widget.low = 0;
            widget.high = 100;
            widget.value = 85;
        }
        if let Some(widget) = self.control_mut(EDT_WGT_PARAM) {
            widget.limit = 260;
            widget.hint = "Type here".into();
        }
        for (id, name) in [
            (layout::SCREEN_MODE_BASE, "Each screen has its own wallpaper"),
            (layout::SCREEN_MODE_BASE + 1, "The same wallpaper on all screens"),
            (layout::SCREEN_MODE_BASE + 2, "One wallpaper across all screens"),
            (FIT_CENTER, "Center"),
            (FPS_CAP_NATIVE, "Native FPS"),
            (FPS_CAP_30, "30 FPS cap"),
            (FPS_CAP_60, "60 FPS cap"),
            (FPS_CAP_120, "120 FPS cap"),
            (TRANSITION_OFF, "Instant switch (no crossfade)"),
            (TRANSITION_300, "300 ms crossfade transition"),
            (TRANSITION_500, "500 ms crossfade transition"),
            (TRANSITION_1000, "1 second crossfade transition"),
            (AUDIO_MUTE, "Mute wallpaper audio"),
            (AUDIO_VOLUME, "Audio volume"),
            (AUDIO_AUTO_OTHER, "Auto-mute on other app audio"),
            (AUDIO_AUTO_FS, "Auto-mute in fullscreen"),
            (FULLSCREEN_COMBO, "When a game or video fills the screen"),
            (FOCUS_COMBO, "When you are using another app"),
            (COVERED_COMBO, "When windows cover the desktop"),
            (POWER_COMBO, "When battery saver is on"),
            (SORT_COMBO, "Library sort"),
            (PRESET_COMBO, "How hard your PC works"),
            (PLAYLIST_COMBO, "Playlist"),
            (PLAYLIST_ITEMS, "Playlist items"),
            (PLAYLIST_NAME, "Playlist name"),
            (PLAYLIST_INTERVAL, "Change wallpaper"),
            (SEARCH_BOX, "Search wallpapers"),
            (OPTIMIZER_PRESET, "Quality of the lighter copy"),
            (REFRESH_STATUS, "Refresh status"),
            (SPEED_RESET, "Reset playback speed to 1×"),
            (FAVORITE_BUTTON, "Favorite wallpaper"),
            (PIN_BUTTON, "Pin wallpaper"),
            (LIBRARY_UP, "Move wallpaper up"),
            (LIBRARY_DOWN, "Move wallpaper down"),
            (REMOVE_ITEM, "Remove wallpaper"),
            (HOTKEYS_TOGGLE, "Keyboard shortcuts on or off"),
            (HOTKEY_SCHEME_COMBO, "Keys to hold for a shortcut"),
            (PAUSE_APPS_EDIT, "Apps that pause the wallpaper"),
            (PAUSE_APPS_SAVE, "Save the list of apps"),
            (PAUSE_APPS_CYCLE, "Choose apps that pause the wallpaper"),
            (AUTO_SWITCH_MODE, "Change the wallpaper by itself"),
            (AUTO_SWITCH_HOURS, "Day starts at"),
            (AUTO_SWITCH_NIGHT_HOUR, "Night starts at"),
            (SET_DAY_WALLPAPER, "Use the picked wallpaper for the day"),
            (CLEAR_DAY_WALLPAPER, "Remove the day wallpaper"),
            (SET_NIGHT_WALLPAPER, "Use the picked wallpaper for the night"),
            (CLEAR_NIGHT_WALLPAPER, "Remove the night wallpaper"),
            (TAB_DESKTOP, "Desktop studio: Custom taskbar and Radial app launcher"),
            (ZOOM_OUT_BUTTON, "Make the app smaller (Ctrl and minus)"),
            (ZOOM_IN_BUTTON, "Make the app bigger (Ctrl and plus)"),
            (ADJUST_BUTTON, "Open or close the picture, motion and sound options"),
            (DESKTOP_APPLY_BUTTON, "Use the previewed changes on the desktop"),
            (DESKTOP_UNDO_BUTTON, "Go back to what is on the desktop now"),
            (layout::RESET_BUTTON, "Set this section back to how it was at first"),
            (CHK_TB_ENABLED, "Enable custom taskbar"),
            (BTN_TB_RESTORE, "Reset taskbar to default"),
            (BTN_TB_STYLE_BASE, "Clear taskbar style"),
            (BTN_TB_STYLE_BASE + 1, "Floating full-width pill taskbar style"),
            (BTN_TB_STYLE_BASE + 2, "Split floating taskbar and system tray islands"),
            (BTN_TB_STYLE_BASE + 3, "Bottom-anchored curved glass shelf taskbar style"),
            (BTN_TB_STYLE_BASE + 4, "Futuristic edge-to-edge prismatic crystal HUD taskbar style"),
            (SLD_TB_OPACITY, "Taskbar tint strength"),
            (CHK_TB_FLOATING, "Floating rounded taskbar shape"),
            (CHK_TB_HIDE_BORDER, "Hide top taskbar hairline"),
            (CHK_TB_MAXIMIZED, "Make taskbar solid when a window is maximized"),
            (598, "Puts the clock in the middle of the bar"),
            (599, "Shows the bar on every screen"),
            (595, "Opens Quick settings"),
            (layout::TOP_BAR_ON, "A menu bar at the top of the screen, like on a Mac"),
            (CHK_TB_SECONDS, "Show seconds in the taskbar clock"),
            (CHK_TB_MIDDLE, "Close an app with the middle mouse button on its taskbar icon"),
            (SLD_TB_RADIUS, "Floating taskbar corner roundness"),
            (CHK_RADIAL_ENABLED, "Enable Radial App Launcher"),
            (BTN_RADIAL_OPEN, "Open Radial App Launcher now"),
            (CHK_RADIAL_FLICK, "Launch when cursor flicks past outer edge"),
            (CHK_RADIAL_FLOATING_BTN, "Show a button for the wheel on the desktop. Drag it to move it"),
            (CHK_RADIAL_HIDE_OVERLAP, "Hide floating launcher tab whenever an app window overlaps it"),
            (CHK_RADIAL_HIDE_FULLSCREEN, "Hide floating tab and wheel when a fullscreen app or game is active"),
            (CMB_RADIAL_ANIM, "Launcher spring animation speed"),
            (BTN_RADIAL_TRIGGER, "Click to record any key or mouse shortcut"),
            (SLD_RADIAL_RADIUS, "Launcher icon spread in DIPs"),
            (SLD_RADIAL_DWELL, "Dwell launch timeout in milliseconds"),
            (RADIAL_ITEMS_LIST, "Apps on the wheel"),
            (BTN_RADIAL_ADD_APP, "Add an app to the wheel"),
            (BTN_RADIAL_ADD_FOLDER, "Add a folder to the wheel"),
            (CMB_RADIAL_ADD_PRESET, "Add something that comes with Windows"),
            (BTN_RADIAL_ITEM_UP, "Move selected shortcut earlier"),
            (BTN_RADIAL_ITEM_REMOVE, "Remove selected shortcut"),
            (BTN_RADIAL_RESET, "Set the wheel back to its first apps and options"),
            (BTN_DESKTOP_TAB_TB, "Taskbar customization settings"),
            (BTN_DESKTOP_TAB_STATS, "Left-side taskbar live hardware telemetry settings"),
            (BTN_DESKTOP_TAB_SM, "Start Menu transparency and layout settings"),
            (CHK_HUD_ENABLED, "Enable style-matched left-side taskbar Live Stats"),
            (BTN_HUD_RESET, "Reset Live Stats to default"),
            (CHK_HUD_CPU, "Show CPU monitor on taskbar"),
            (CHK_HUD_RAM, "Show RAM memory on taskbar"),
            (CHK_HUD_GPU, "Show GPU usage or VRAM on taskbar"),
            (CHK_HUD_NET, "Show Network upload/download speed on taskbar"),
            (CHK_HUD_SSD, "Show SSD / Disk speed or activity on taskbar"),
            (CMB_HUD_CPU_UNIT, "CPU display unit"),
            (CMB_HUD_RAM_UNIT, "RAM display format"),
            (CMB_HUD_GPU_UNIT, "GPU display format"),
            (CMB_HUD_NET_UNIT, "Network speed format"),
            (CMB_HUD_SSD_UNIT, "SSD / Disk display format"),
            (BTN_HUD_RATE_BASE, "Fast 0.5 second refresh interval"),
            (BTN_HUD_RATE_BASE + 1, "Balanced 1 second refresh interval"),
            (BTN_HUD_RATE_BASE + 2, "Eco 2 second refresh interval"),
            (CHK_HUD_COMPACT, "Use compact single-line metric layout"),
            (CHK_HUD_AVOID_WIDGETS, "Shift HUD right to leave space for Windows Widgets"),
            (CHK_SM_ENABLED, "Enable custom Windows 11 Start Menu"),
            (BTN_SM_RESTORE, "Reset Start Menu to default"),
            (BTN_SM_STYLE_BASE, "Clear Start Menu surface"),
            (BTN_SM_STYLE_BASE + 1, "Liquid glass Start Menu surface"),
            (BTN_SM_STYLE_BASE + 2, "Futuristic panoramic Prism HUD Start Menu style"),
            (SLD_SM_OPACITY, "Start Menu surface tint or opacity strength"),
            (BTN_SM_SIZE_BASE, "Keep the width and height Windows gives Start"),
            (BTN_SM_SIZE_BASE + 1, "Make Start smaller"),
            (BTN_SM_SIZE_BASE + 2, "Make Start wider"),
            (CHK_SM_HIDE_REC, "Hide Recommended / Recent files section in Start Menu"),
            (CHK_SM_HIDE_ALL, "Hide the list of all apps. Your pinned apps stay"),
            (CHK_SM_HIDE_SEARCH, "Hide Start Menu top search box"),
            (CHK_SM_HIDE_FOOTER, "Hide Start Menu bottom account and power footer"),
            (SLD_SM_RADIUS, "Start Menu frame corner roundness in pixels"),
            (TAB_WIDGETS, "Widgets: clocks, weather and more for your desktop"),
            (TAB_SEARCH, "Search: open apps and run commands with a shortcut"),
            (layout::SEARCH_ON, "Search bar on or off"),
            (layout::SEARCH_SHORTCUT, "Shortcut of the search bar. Click to change it"),
            (layout::SEARCH_CHANGE, "Record another shortcut for the search bar"),
            (layout::SEARCH_NORMAL, "Normal size"),
            (layout::SEARCH_LARGE, "Large size"),
            (layout::SEARCH_WIN, "A tap of the Windows key opens the search bar"),
            (layout::SEARCH_WIN_START, "The Windows key opens Start, as always"),
            (layout::SEARCH_FULL, "Show favourites and suggestions before you type"),
            (layout::SEARCH_COMPACT, "Show only the bar before you type"),
            (layout::SEARCH_ENGINE, "Website for web searches"),
            (layout::SEARCH_KEEP, "How long the search bar keeps what you copy"),
            (layout::SEARCH_GAP, "Space between windows that Rutova places"),
            (layout::SEARCH_THEME, "Colours of the search bar, notes and focus"),
            (layout::SEARCH_HYPER, "One key that counts as several together"),
            (layout::SEARCH_HYPER_KEYS, "The keys that the hyper key stands for"),
            (layout::SEARCH_HYPER_TAP, "What a short press of the hyper key does"),
            (layout::SEARCH_SCRIPTS, "Choose the folder with your scripts"),
            (layout::SEARCH_NO_SCRIPTS, "Stop using this folder. Your files stay"),
            (layout::SEARCH_SNOOZE, "How long Snooze lets you use a blocked app"),
            (layout::SEARCH_SOUND, "Play a sound when a focus session ends"),
            (layout::SEARCH_ONLINE, "Let the search bar ask the internet for weather, money, shares and translations"),
            (layout::SEARCH_LIST, "Your aliases and hotkeys"),
            (layout::SEARCH_REMOVE, "Take the alias and hotkey of this item away, and show it again if it is hidden"),
            (layout::SEARCH_CLEAR, "Forget which items you used most"),
            (CHK_WGT_ENABLED, "Show widgets on the desktop"),
            (BTN_WGT_LOCK_ALL, "Lock or unlock every widget"),
            (BTN_WGT_CAT_ALL, "Show all widgets"),
            (BTN_WGT_CAT_BASE, "Show only clocks"),
            (BTN_WGT_CAT_BASE + 1, "Show only dotted widgets"),
            (BTN_WGT_CAT_BASE + 2, "Show only glass widgets"),
            (BTN_WGT_CAT_BASE + 3, "Show only sound widgets"),
            (BTN_WGT_CAT_BASE + 4, "Show only PC widgets"),
            (BTN_WGT_CAT_TILES, "Show only square widgets"),
            (LST_WGT_CATALOG, "Widgets you can add"),
            (BTN_WGT_ADD, "Add selected widget to desktop"),
            (BTN_WGT_STARTER, "Replace your widgets with a set of five"),
            (LST_WGT_ACTIVE, "Your widgets"),
            (BTN_WGT_TOGGLE_VIS, "Show or hide selected active widget"),
            (BTN_WGT_REMOVE, "Remove selected active widget"),
            (BTN_WGT_CLEAR_ALL, "Remove all active widgets"),
            (CHK_WGT_LOCK_ONE, "Lock selected widget position on desktop"),
            (BTN_WGT_ACCENT_BASE, "Ice blue accent swatch"),
            (BTN_WGT_ACCENT_BASE + 1, "Pure white accent swatch"),
            (BTN_WGT_ACCENT_BASE + 2, "Crimson red accent swatch"),
            (BTN_WGT_ACCENT_BASE + 3, "Emerald green accent swatch"),
            (BTN_WGT_ACCENT_BASE + 4, "Violet accent swatch"),
            (BTN_WGT_ACCENT_BASE + 5, "Amber gold accent swatch"),
            (CMB_WGT_TEXT_MODE, "Widget foreground text ink mode"),
            (CMB_WGT_SNAP, "Snap selected widget to preset screen position"),
            (SLD_WGT_SCALE, "Selected widget scale from 70% to 180%"),
            (SLD_WGT_OPACITY, "Selected widget surface opacity from 0% to 100%"),
            (EDT_WGT_PARAM, "Widget-specific option (cities, ticker, image path, or apps)"),
            (TASKBAR_CUSTOM, "Your own taskbar look"),
            (START_CUSTOM, "Your own Start menu look"),
            (WIDGET_CUSTOM, "Your own background strength for this widget"),
            (BTN_RADIAL_CHANGE, "Change the key that opens the app wheel"),
            (SLD_RADIAL_GLASS, "Darkness of the tiles on the app wheel"),
            (BTN_WGT_PARAM_BROWSE, "Browse image file or application for selected widget"),
            (BTN_WGT_PARAM_RESET, "Reset widget option to default"),
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.name = name.into();
            }
        }
    }

    /// Without the zoom of the interface.
    fn system_px(&self, value: i32) -> i32 {
        (value * self.system_dpi.max(96) as i32 + 48) / 96
    }

    fn work_area(&self) -> RECT {
        let monitor = unsafe { MonitorFromWindow(self.window, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe {
            let _ = GetMonitorInfoW(monitor, &mut info);
        }
        info.rcWork
    }

    /// Enlarges the interface to suit the window, plus the steps chosen with - and +.
    fn refresh_zoom(&mut self) {
        let mut client = RECT::default();
        if unsafe { GetClientRect(self.window, &mut client) }.is_err() || client.right <= 0 || client.bottom <= 0 {
            return;
        }
        let scale = 96.0 / self.system_dpi.max(96) as f32;
        let (low, automatic, high) = zoom_range(client.right as f32 * scale, client.bottom as f32 * scale);
        let zoom = if self.still_capture {
            1.0
        } else {
            (automatic + self.zoom_steps as f32 * ZOOM_STEP).clamp(low, high)
        };
        self.dpi = (self.system_dpi as f32 * zoom).round() as u32;
    }

    fn zoom_file(&self) -> PathBuf {
        self.directory.join("interface.json")
    }

    fn load_zoom(&mut self) {
        let file = self.zoom_file();
        if file.is_file() {
            if let Ok(saved) = fileio::read_json(&file, fileio::MESSAGE_LIMIT) {
                self.zoom_steps = saved
                    .num_field("zoom_steps")
                    .map(|value| value as i32)
                    .unwrap_or(0)
                    .clamp(-10, 10);
            }
        }
    }

    /// `None` goes back to the automatic size.
    fn change_zoom(&mut self, step: Option<i32>) {
        let before = (self.zoom_steps, self.dpi);
        self.zoom_steps = step.map_or(0, |step| self.zoom_steps + step);
        self.refresh_zoom();
        if step.is_some() && self.dpi == before.1 {
            self.zoom_steps = before.0;
        }
        let mut saved = Json::object();
        saved.set("schema", 1).set("zoom_steps", self.zoom_steps);
        let _ = fileio::write_json(&self.zoom_file(), &saved);
        self.place();
        self.repaint();
    }

    /// The draft on the Desktop page differs from what Windows runs.
    fn desktop_dirty(&self) -> bool {
        !self.desktop_error.is_empty()
            || self.taskbar != self.applied_taskbar
            || self.taskbar_hud != self.applied_hud
            || self.start_menu != self.applied_start_menu
            || self.top_bar != self.applied_top_bar
    }

    /// A Desktop option changed:
    fn desktop_changed(&mut self) {
        self.set_controls();
        self.enabled();
        let options_change = self.controls.get(&layout::TOP_BAR_SHAPES[0]).is_some_and(|tile| tile.visible) != (self.placed_tab() == layout::DESKTOP_TAB_TOP);
        if options_change {
            self.place();
        }
    }

    fn apply_desktop(&mut self) {
        let retry = !std::mem::take(&mut self.desktop_error).is_empty();
        if retry || self.taskbar != self.applied_taskbar {
            let (new, old) = (&self.taskbar, &self.applied_taskbar);
            let extras = (new.clock_seconds, new.middle_click_close) != (old.clock_seconds, old.middle_click_close);
            self.applied_taskbar = self.taskbar.clone();
            self.save_taskbar();
            self.job(
                if self.taskbar.enabled || extras {
                    "taskbar-config"
                } else {
                    "taskbar-restore"
                },
                false,
            );
        }
        if retry || self.top_bar != self.applied_top_bar {
            self.apply_top_bar();
        }
        if retry || self.start_menu != self.applied_start_menu {
            self.applied_start_menu = self.start_menu.clone();
            self.save_start_menu();
            self.job(
                if self.start_menu.enabled {
                    "start-menu-config"
                } else {
                    "start-menu-restore"
                },
                false,
            );
        }
        if retry || self.taskbar_hud != self.applied_hud {
            self.applied_hud = self.taskbar_hud.clone();
            self.save_taskbar_hud();
            self.job(
                if self.taskbar_hud.enabled {
                    "taskbar-hud-config"
                } else {
                    "taskbar-hud-restore"
                },
                false,
            );
        }
        self.desktop_changed();
    }

    fn desk_ratio(&self) -> f32 {
        let (_, _, width, height) = self.primary_work_area_dip();
        width as f32 / height as f32
    }

    fn show_for_a_moment(&mut self, peek: Peek) {
        self.peek = Some((peek, Instant::now()));
        self.timer(TIMER_SHOWN, Some(PEEK_LASTS.as_millis() as u32 + 20));
    }

    /// The draft's visible widgets with their place as shares of the screen.
    fn desk_widgets(&self) -> Vec<render::DeskWidget> {
        let (left, top, width, height) = self.primary_work_area_dip();
        let picked = (self.widgets_tab == layout::WIDGETS_TAB_MINE)
            .then(|| self.selected_widget_index())
            .flatten();
        self.widgets
            .widgets
            .iter()
            .enumerate()
            .filter(|(_, w)| self.widgets.enabled && w.enabled)
            .filter_map(|(index, w)| {
                let (w_px, h_px) = w.scaled_size();
                let (x, y) = (w.x - left, w.y - top);
                if x >= width || y >= height || x + i32::from(w_px) <= 0 || y + i32::from(h_px) <= 0 {
                    return None;
                }
                Some(render::DeskWidget {
                    index,
                    still: self.wgt_desk.get(&widget_look(w))?.clone(),
                    area: Rect::new(
                        (w.x - left) as f32 / width as f32,
                        (w.y - top) as f32 / height as f32,
                        f32::from(w_px) / width as f32,
                        f32::from(h_px) / height as f32,
                    ),
                    picked: picked == Some(index),
                    locked: w.locked || self.widgets.global_locked,
                    hover: self
                        .desk_hover
                        .filter(|hover| hover.0 == index)
                        .map(|hover| hover.1),
                })
            })
            .collect()
    }

    /// The widget under the mouse on the preview, and which part of it.
    fn desk_spot(&self, x: f32, y: f32) -> Option<(usize, DeskSpot)> {
        let screen = render::desk_screen(self.scene.desk, self.desk_ratio());
        if !screen.contains(x, y) {
            return None;
        }
        let widgets = self.desk_widgets();
        let handle = |w: &render::DeskWidget| {
            let place = render::desk_place(screen, w.area);
            if render::desk_close(screen, place).contains(x, y) {
                Some((w.index, DeskSpot::Close))
            } else if render::desk_corner(screen, place).contains(x, y) {
                Some((w.index, DeskSpot::Corner))
            } else {
                None
            }
        };
        widgets
            .iter()
            .filter(|w| w.hover.is_some() || w.picked)
            .find_map(handle)
            .or_else(|| {
                widgets
                    .iter()
                    .rev()
                    .find(|w| render::desk_place(screen, w.area).contains(x, y))
                    .map(|w| (w.index, DeskSpot::Body))
            })
    }

    /// Picks, removes or grabs the widget under the mouse on the preview.
    fn pick_on_desk(&mut self, x: f32, y: f32) {
        let Some((index, spot)) = self.desk_spot(x, y) else {
            return;
        };
        if spot == DeskSpot::Close {
            self.remove_widget(index);
            return;
        }
        let resize = spot == DeskSpot::Corner;
        if let Some(w) = self.widgets.widgets.get(index) {
            if !w.locked && !self.widgets.global_locked {
                self.desk_drag = Some(DeskDrag {
                    index,
                    mouse: (x, y),
                    from: (w.x, w.y),
                    resize: resize.then_some(w.scale_pct),
                    centred: (false, false),
                    moved: false,
                });
                unsafe {
                    SetCapture(self.window);
                }
            }
        }
        if self.widgets_tab != layout::WIDGETS_TAB_MINE {
            self.widgets_tab = layout::WIDGETS_TAB_MINE;
            self.enter();
        }
        if let Some(list) = self.control_mut(LST_WGT_ACTIVE) {
            list.selected = index as i32;
        }
        self.place();
        self.set_controls();
        self.enabled();
        self.repaint();
    }

    fn finish_desk_drag(&mut self) {
        if self.desk_drag.take().is_some_and(|drag| drag.moved) {
            self.size_anchor = None;
            self.widgets_changed();
        }
    }

    fn drag_on_desk(&mut self, mut drag: DeskDrag, x: f32, y: f32) {
        let was = (drag.moved, drag.centred, self.widgets_dirty(), self.dragged_place(drag.index));
        drag.moved |= (x - drag.mouse.0).abs().max((y - drag.mouse.1).abs()) >= 4.0;
        self.desk_drag = Some(drag);
        if !drag.moved {
            return;
        }
        let work = self.primary_work_area_dip();
        let screen = render::desk_screen(self.scene.desk, self.desk_ratio());
        let scale = work.2 as f32 / screen.w;
        let by = ((x - drag.mouse.0) * scale, (y - drag.mouse.1) * scale);
        if let Some(w) = self.widgets.widgets.get_mut(drag.index) {
            if let Some(from) = drag.resize {
                w.scale_pct = from;
                let room = (work.0 + work.2 - w.x, work.1 + work.3 - w.y);
                w.scale_pct = resized_to(from, by, w.scaled_size(), room);
            } else {
                let size = w.scaled_size();
                let at = dragged_to(drag.from, by, size, work);
                ((w.x, w.y), drag.centred) = centred(at, size, work, 8.0 * scale);
                self.desk_drag = Some(drag);
            }
        }
        if drag.resize.is_some() {
            self.set_controls();
        }
        let place = self.dragged_place(drag.index);
        let same = (drag.moved, drag.centred, self.widgets_dirty()) == (was.0, was.1, was.2);
        match (was.3, place) {
            (Some(from), Some(to)) if same && drag.resize.is_none() => {
                self.repaint_area(from);
                self.repaint_area(to);
            }
            _ => self.enabled(),
        }
    }

    /// Where a widget and the ring around it are drawn on the preview.
    fn dragged_place(&self, index: usize) -> Option<Rect> {
        let screen = render::desk_screen(self.scene.desk, self.desk_ratio());
        let widget = self.desk_widgets().into_iter().find(|w| w.index == index)?;
        let place = render::desk_place(screen, widget.area);
        Some(Rect::new(place.x - 6.0, place.y - 6.0, place.w + 12.0, place.h + 12.0))
    }

    /// Changes the size of a widget without moving its middle.
    fn resize_in_place(&mut self, index: usize, percent: u16) {
        let work = self.primary_work_area_dip();
        let Some(w) = self.widgets.widgets.get_mut(index) else {
            return;
        };
        let (width, height) = w.scaled_size();
        let anchor = self
            .size_anchor
            .filter(|anchor| anchor.index == index && anchor.placed == (w.x, w.y))
            .map_or(
                (2 * w.x + i32::from(width), 2 * w.y + i32::from(height)),
                |anchor| anchor.middle,
            );
        let on_screen = w.x >= work.0
            && w.y >= work.1
            && w.x + i32::from(width) <= work.0 + work.2
            && w.y + i32::from(height) <= work.1 + work.3;
        w.scale_pct = percent;
        let size = w.scaled_size();
        let at = (
            (anchor.0 - i32::from(size.0)).div_euclid(2),
            (anchor.1 - i32::from(size.1)).div_euclid(2),
        );
        (w.x, w.y) = if on_screen { dragged_to(at, (0.0, 0.0), size, work) } else { at };
        self.size_anchor = Some(SizeAnchor {
            index,
            middle: anchor,
            placed: (w.x, w.y),
        });
        self.widgets_changed();
    }

    /// Fixed answers get buttons; anything else is typed.
    fn show_widget_option(&mut self) {
        if self.page != layout::PAGE_WIDGETS || self.widgets_tab != layout::WIDGETS_TAB_MINE {
            return;
        }
        let kind = self
            .selected_widget_index()
            .map_or(String::new(), |index| self.widgets.widgets[index].kind.clone());
        let choices = param_choices(&kind);
        let row = |scene: &Scene, id: i32| {
            scene.controls.iter().find(|p| p.id == id).map(|p| p.rect).unwrap_or_default()
        };
        let left = row(&self.scene, EDT_WGT_PARAM);
        let reset = row(&self.scene, BTN_WGT_PARAM_RESET);
        let browse = picks_picture(&kind) || kind == "app_dock";
        let mut show = |id: i32, visible: bool, rect: Rect, text: Option<&str>| {
            if let Some(p) = self.scene.controls.iter_mut().find(|p| p.id == id) {
                (p.visible, p.rect) = (visible, rect);
            }
            if let Some(widget) = self.controls.get_mut(&id) {
                (widget.visible, widget.rect) = (visible, rect);
                if let Some(text) = text {
                    widget.text = text.into();
                    widget.name = text.into();
                }
            }
        };
        let dock = kind == "app_dock";
        let typed = choices.is_empty();
        let edit_end = if browse { reset.x - 90.0 } else { reset.x - 6.0 };
        show(EDT_WGT_PARAM, typed && !dock, Rect::new(left.x, left.y, edit_end - left.x, left.h), None);
        show(
            BTN_WGT_PARAM_BROWSE,
            typed && browse,
            if dock { Rect::new(left.x, left.y, reset.x - 6.0 - left.x, left.h) } else { Rect::new(reset.x - 84.0, reset.y, 78.0, reset.h) },
            Some(if dock { "Choose apps" } else { "Browse…" }),
        );
        show(BTN_WGT_PARAM_RESET, typed, reset, None);
        let w = (reset.right() - left.x + 5.0) / choices.len().max(1) as f32;
        for index in 0..WIDGET_CHOICES {
            let choice = choices.get(index as usize);
            show(
                WIDGET_CHOICE_BASE + index,
                choice.is_some(),
                Rect::new(left.x + index as f32 * w, left.y, w - 5.0, left.h),
                Some(choice.map_or("", |choice| choice.1)),
            );
        }
    }

    fn widgets_dirty(&self) -> bool {
        !self.widgets_error.is_empty() || self.widgets != self.applied_widgets
    }

    /// The draft changed.
    fn widgets_changed(&mut self) {
        self.set_controls();
        self.enabled();
        self.ensure_wgt_previews();
        self.repaint();
    }

    fn apply_widgets(&mut self) {
        self.widgets_error.clear();
        self.applied_widgets = self.widgets.clone();
        self.save_widgets();
        self.job(
            if self.applied_widgets.any_active() {
                "widgets-config"
            } else {
                "widgets-restore"
            },
            false,
        );
        self.widgets_changed();
    }

    /// A lock works at once, without the other changes that wait for Apply.
    fn apply_locks(&mut self) {
        if copy_locks(&self.widgets, &mut self.applied_widgets) {
            self.save_widgets();
            if self.applied_widgets.any_active() {
                self.job("widgets-config", false);
            }
        }
        self.widgets_changed();
    }

    fn undo_widgets(&mut self) {
        self.widgets_error.clear();
        self.widgets = self.applied_widgets.clone();
        self.wgt_loaded_uid.clear();
        self.widgets_changed();
    }

    fn undo_desktop(&mut self) {
        self.desktop_error.clear();
        self.taskbar = self.applied_taskbar.clone();
        self.taskbar_hud = self.applied_hud.clone();
        self.start_menu = self.applied_start_menu.clone();
        self.top_bar = self.applied_top_bar.clone();
        self.desktop_changed();
    }

    fn repaint(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.window), None, true);
        }
    }

    /// Redraws only this control.
    fn touch(&self, id: i32) {
        if let Some(widget) = self.control(id) {
            self.repaint_area(self.screen_rect(widget));
        }
    }

    fn repaint_area(&self, area: Rect) {
        let scale = self.dpi as f32 / 96.0;
        let dirty = RECT {
            left: ((area.x - 4.0) * scale).floor() as i32,
            top: ((area.y - 4.0) * scale).floor() as i32,
            right: ((area.right() + 4.0) * scale).ceil() as i32,
            bottom: ((area.bottom() + 4.0) * scale).ceil() as i32,
        };
        unsafe {
            let _ = InvalidateRect(Some(self.window), Some(&dirty), false);
        }
    }

    /// First entry of a list as it is drawn now, which can be part of one while it glides.
    fn list_first(&self, widget: &Widget) -> f32 {
        self.motion
            .value((widget.id, -1, Part::List))
            .unwrap_or(widget.top as f32)
    }

    /// Scroll position of a pane as it is drawn now, on whole screen pixels.
    fn drawn_scroll(&self, pane: Pane) -> f32 {
        let page = self.page as usize;
        let (side, target) = if pane == Pane::Right {
            (1, self.right_scroll[page])
        } else {
            (0, self.center_scroll[page])
        };
        let value = self
            .motion
            .value((self.page, side, Part::Scroll))
            .unwrap_or(target as f32);
        let scale = self.dpi as f32 / 96.0;
        (value * scale).round() / scale
    }

    fn scroll_at_once(&mut self) {
        let page = self.page as usize;
        self.motion
            .jump((self.page, 0, Part::Scroll), self.center_scroll[page] as f32);
        self.motion
            .jump((self.page, 1, Part::Scroll), self.right_scroll[page] as f32);
    }

    /// Lets the contents of a new page or tab fade in.
    fn enter(&mut self) {
        self.motion.enabled = !self.still_capture && animations_wanted();
        self.motion.jump((0, 0, Part::Enter), 0.0);
        self.motion.at((0, 0, Part::Enter), 1.0);
    }

    /// Fades out what is shown now while the next page takes its place.
    fn leave(&mut self) {
        self.motion.enabled = !self.still_capture && animations_wanted();
        if self.motion.enabled {
            self.canvas.keep();
            self.motion.jump((0, 0, Part::Fade), 1.0);
            self.motion.at((0, 0, Part::Fade), 0.0);
        }
    }

    /// How much wider the picture still is than it will be, in whole pixels.
    fn slide(&mut self) -> f32 {
        let (wide, window) = (self.scene.stage.w, (self.scene.width, self.scene.height));
        let resized = std::mem::replace(&mut self.slide_window, window) != window;
        if resized {
            self.motion.jump((0, 0, Part::Slide), wide);
            for id in TAB_WALLPAPER..=TAB_SEARCH {
                if let Some(rect) = self.control(id).map(|button| button.rect) {
                    self.motion.jump((id, 0, Part::Slide), rect.x);
                    self.motion.jump((id, 1, Part::Slide), rect.w);
                }
            }
        }
        if wide <= 0.0 {
            return 0.0;
        }
        let scale = self.dpi as f32 / 96.0;
        ((self.motion.at((0, 0, Part::Slide), wide) - wide) * scale).round() / scale
    }

    /// Draws the top bar again when it would look different.
    fn picture_top_bar(&mut self) {
        let wanted = self.page == PAGE_DESKTOP && self.desktop_tab == DESKTOP_TAB_TASKBAR && self.top_bar.enabled;
        let (unit, wide) = (desktop_preview::top_bar_unit(self.scene.preview, self.top_bar.size), self.scene.preview.w);
        if !wanted || wide < 10.0 {
            return;
        }
        let set = self.top_bar.clone();
        let seconds = set.seconds;
        let scale = unit * self.dpi as f32 / 96.0;
        let key = format!("{set:?} {seconds} {wide} {scale} {:?}", rutova_win::real_desk::clock(seconds));
        if self.top_bar_picture.as_ref().is_some_and(|(old, _)| *old == key) {
            return;
        }
        let Some(new) = rutova_win::top_bar::picture(wide / unit, scale, &set, "Rutova") else { return };
        if let Some((_, old)) = self.top_bar_picture.replace((key, Arc::new(new))) {
            self.canvas.remove_image(old.id);
        }
    }

    /// Moves the view of the Desktop page towards the part its tab is about.
    fn follow_with_camera(&mut self, view: &mut View) {
        let window = (self.scene.stage.w, self.scene.stage.h);
        view.screen_wide = self.primary_work_area_dip().2 as f32;
        let to = desktop_preview::camera(self.desktop_tab, window, self.scene.preview, &view.start_menu, view.screen_wide, desktop_preview::pins(&self.seen.desk));
        let targets = [to.x, to.y, to.w];
        if self.camera_window != window {
            self.camera_window = window;
            for (row, target) in targets.into_iter().enumerate() {
                self.motion.jump((0, row as i32, Part::Camera), target);
            }
        }
        let [x, y, w] = [0, 1, 2].map(|row| self.motion.at((0, row as i32, Part::Camera), targets[row]));
        view.camera = Camera { x, y, w };
        view.camera_moving = [x, y, w] != targets;
        let shown = |tab: i32| if self.desktop_tab == tab { 1.0 } else { 0.0 };
        let (start, wheel) = (shown(DESKTOP_TAB_START_MENU), shown(DESKTOP_TAB_WHEEL));
        view.start_rise = self.motion.at((0, 0, Part::Rise), start);
        view.wheel_open = self.motion.at((0, 1, Part::Rise), wheel);
        view.camera_moving |= view.start_rise != start || view.wheel_open != wheel;
        let peek = self.peek.filter(|(_, at)| at.elapsed() < PEEK_LASTS).map(|(peek, _)| peek);
        let on = |this: Peek| if self.desktop_tab == DESKTOP_TAB_TASKBAR && peek == Some(this) { 1.0 } else { 0.0 };
        let (solid, close) = (on(Peek::Solid), on(Peek::Close));
        view.solid_peek = self.motion.at((0, 2, Part::Rise), solid);
        view.close_peek = self.motion.at((0, 3, Part::Rise), close);
        view.camera_moving |= view.solid_peek != solid || view.close_peek != close;
        if view.wheel_open > 0.0 {
            view.wheel_icons =
                self.radial.items.iter().map(|item| self.radial_icons.get_or_load(item)).collect();
        }
    }

    /// Closes the open drop-down list and lets it fold up.
    fn close_popup(&mut self) {
        if self.popup != 0 {
            let items = self.control(self.popup).map_or(Vec::new(), |list| list.items.clone());
            self.closing_popup = Some((self.popup, self.popup_rect, items));
            self.popup = 0;
            self.repaint_area(self.popup_rect);
        }
    }

    /// Draws the next moment of everything that is moving.
    fn frame(&mut self, seconds: f32) {
        let mut camera = false;
        for (id, row, part) in self.motion.step(seconds) {
            match part {
                Part::Scroll if id == app_picker::PICKER => self.picker_glides(),
                Part::Scroll if id == self.page => {
                    self.repaint_area(self.viewport(if row == 1 { Pane::Right } else { Pane::Center }));
                    if self.popup != 0 {
                        self.popup_layout();
                        self.repaint();
                    }
                }
                Part::Scroll => {}
                Part::Enter => {
                    self.repaint_area(self.scene.center);
                    self.repaint_area(self.scene.right);
                }
                Part::Popup => self.repaint_area(self.popup_rect),
                Part::Camera | Part::Rise | Part::Slide | Part::Fade => camera = true,
                _ => self.touch(id),
            }
        }
        if camera {
            self.repaint();
        }
    }

    fn place(&mut self) {
        if unsafe { IsIconic(self.window).as_bool() } {
            return;
        }
        let mut rect = RECT::default();
        unsafe {
            let _ = GetClientRect(self.window, &mut rect);
        }
        if rect.right <= 0 || rect.bottom <= 0 {
            return;
        }
        self.closing_popup = None;
        (self.desk_hover, self.wheel_hover) = (None, None);
        self.scene = layout::layout(
            rect.right as f32 * 96.0 / self.dpi as f32,
            rect.bottom as f32 * 96.0 / self.dpi as f32,
            self.page,
            self.placed_tab(),
            &self.screen_bounds(),
        );
        for widget in self.controls.values_mut() {
            widget.visible = false;
        }
        for placement in &self.scene.controls {
            if let Some(widget) = self.controls.get_mut(&placement.id) {
                widget.rect = placement.rect;
                widget.pane = placement.pane;
                widget.visible = placement.visible;
            }
        }
        let adjust = if self.inspector_tab == INSPECTOR_CLOSED { "Adjust" } else { "Done" };
        if let Some(button) = self.controls.get_mut(&ADJUST_BUTTON) {
            button.text = adjust.into();
        }
        for id in [
            LIBRARY_LIST,
            PLAYLIST_ITEMS,
            RADIAL_ITEMS_LIST,
            LST_WGT_CATALOG,
            LST_WGT_ACTIVE,
            layout::SEARCH_LIST,
        ] {
            let row_h = list_row_height(id);
            if let Some(widget) = self.controls.get_mut(&id) {
                if widget.rect.h > 0.0 && row_h > 0.0 {
                    let rows = list_rows(id, widget.rect);
                    widget.top = list_top(id, widget.top, widget.selected, widget.items.len(), rows);
                }
            }
        }
        self.show_widget_option();
        self.show_search_controls();
        self.look_at_desk();
        if self.page == layout::PAGE_WIDGETS {
            self.ensure_wgt_previews();
        } else if !self.wgt_desk.is_empty() || !self.wgt_thumbs.is_empty() || self.wgt_preview_still.is_some() {
            self.clear_widget_previews();
        }
        self.popup = 0;
        self.sync_update_badge();
        self.scroll_panes();
        self.scroll_at_once();
    }

    /// The button at the bottom left is there only while there is something to get.
    fn sync_update_badge(&mut self) {
        let version = self.available_update.as_ref().map(|info| rutova_core::updates::short_version(&info.version));
        if let Some(place) = self.scene.controls.iter_mut().find(|place| place.id == UPDATE_BUTTON) {
            place.visible = version.is_some();
        }
        if let Some(widget) = self.controls.get_mut(&UPDATE_BUTTON) {
            widget.visible = version.is_some();
            widget.name = format!("New update: Rutova {}. See what is new", version.unwrap_or_default());
        }
    }

    /// `asked`:
    /// Reads the real taskbar, Start and wallpaper for the previews.
    fn look_at_desk(&mut self) {
        let wanted = matches!(self.page, PAGE_DESKTOP | layout::PAGE_WIDGETS);
        let private = self.still_capture && std::env::var_os("RUTOVA_CAPTURE_REAL").is_none();
        if !wanted || private || self.minimized || self.resting || !(self.desk_known || self.still_capture) || self.looking || self.looked_at.is_some_and(|at| at.elapsed() < LOOK_AGAIN) {
            return;
        }
        self.looking = true;
        let desk_picture = self.desk_picture.clone();
        let over_all = self.monitor_mode == "span";
        let (raw, slot) = (self.window.0 as isize, Arc::clone(&self.seen_pending));
        let widgets = self.widgets.widgets.clone();
        let read = move || {
            let _com = rutova_win::real_desk::Com::start();
            let ours = !desk_picture.0.is_empty();
            let picture = if ours { Some((PathBuf::from(&desk_picture.0), over_all)) } else { rutova_win::real_desk::windows_wallpaper() };
            let fit = if ours { desk_picture.1.clone() } else { rutova_win::real_desk::windows_fit().into() };
            let colour = if ours { Some(0) } else { rutova_win::real_desk::windows_colour() };
            let shown = picture.as_ref().map(|(path, _)| path.to_string_lossy().into_owned()).unwrap_or_default();
            let facts = std::thread::spawn(move || rutova_win::widgets::use_real_facts(&widgets, &shown));
            let wallpaper = picture
                .and_then(|(path, over_all)| rutova_win::real_desk::on_main_screen(&path, over_all, (1280, 720)))
                .map(Arc::new);
            let desk = rutova_win::real_desk::read();
            desktop_preview::Seen { desk, wallpaper, fit, colour, desk_picture, sample: facts.join().ok() }
        };
        if self.still_capture {
            self.seen = Arc::new(read());
            self.clear_widget_previews();
            self.looked_at = Some(Instant::now());
            self.looking = false;
            return;
        }
        std::thread::spawn(move || {
            let seen = read();
            if let Ok(mut place) = slot.lock() {
                *place = Some(seen);
            }
            let _ = unsafe { PostMessageW(Some(HWND(raw as *mut _)), SEEN_MESSAGE, WPARAM(0), LPARAM(0)) };
        });
    }

    fn take_seen(&mut self) {
        self.looking = false;
        self.looked_at = Some(Instant::now());
        let Some(new) = self.seen_pending.lock().ok().and_then(|mut place| place.take()) else {
            return;
        };
        let old = std::mem::replace(&mut self.seen, Arc::new(new));
        let desk = &old.desk;
        let grouped = desk.groups.iter().flat_map(|group| &group.apps);
        let named = desk.pins.iter().flatten().chain(grouped).chain(&desk.recent).map(|one| &one.icon);
        for still in named.chain([&old.wallpaper]).flatten() {
            self.canvas.remove_image(still.id);
        }
        self.clear_widget_previews();
        if self.page == layout::PAGE_WIDGETS {
            self.ensure_wgt_previews();
        }
        let seconds = u64::from(rutova_win::real_desk::seconds_to_next_minute());
        unsafe { SetTimer(Some(self.window), TIMER_LOOK, seconds as u32 * 1000 + 200, None) };
        self.repaint();
        self.follow_desk();
    }

    /// Reads the desktop again when another wallpaper plays than the one that was read.
    fn follow_desk(&mut self) {
        if self.desk_known && self.seen.desk_picture != self.desk_picture {
            self.looked_at = None;
            self.look_at_desk();
        }
    }

    /// Picture, fit and colour that the previews show as the desktop.
    fn desk_look(&self) -> (Option<Arc<Still>>, String, Option<u32>) {
        let seen = &self.seen;
        if seen.colour.is_some() && seen.desk_picture == self.desk_picture {
            return (seen.wallpaper.clone(), seen.fit.clone(), seen.colour);
        }
        let (poster, fit) = &self.desk_picture;
        if !self.desk_known && self.still_capture {
            return (self.preview_bitmap.clone(), self.fit.clone(), None);
        }
        // Until the desktop is read, the picture from the list of wallpapers does.
        let listed = self.library.find(&self.current_asset).map(|at| text(&self.library.entries[at], "poster", ""));
        let ready = self.library_bitmaps.get(poster).or_else(|| self.library_bitmaps.get(&listed?)).cloned();
        (ready, fit.clone(), Some(0x1C1C1C))
    }

    fn spawn_update_check(&self, asked: bool) {
        let hwnd_raw = self.window.0 as isize;
        let slot = Arc::clone(&self.update_pending);
        std::thread::spawn(move || {
            let info = if asked { updates::check_now() } else { Ok(updates::check_from_app()) };
            if let Ok(mut guard) = slot.lock() {
                *guard = Some(info);
            }
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    UPDATE_MESSAGE,
                    WPARAM(asked.into()),
                    LPARAM(0),
                );
            }
        });
    }

    fn update_step(&self) -> render::UpdateStep {
        self.update_step.lock().map_or(render::UpdateStep::Ready, |step| step.clone())
    }

    fn update_busy(&self) -> bool {
        matches!(self.update_step(), render::UpdateStep::Getting(_) | render::UpdateStep::Starting)
    }

    fn close_update(&mut self) {
        if matches!(self.update_step(), render::UpdateStep::Getting(_)) {
            self.update_stop.store(true, Ordering::Relaxed);
        }
        self.update_modal_open = false;
        self.update_modal_hover = 0;
        self.update_modal_pressed = 0;
        self.repaint();
    }

    fn show_update(&mut self) {
        if self.available_update.is_none() {
            self.available_update = updates::load_state().available;
            self.sync_update_badge();
        }
        if self.available_update.is_some() {
            self.popup = 0;
            if !self.update_busy() {
                if let Ok(mut step) = self.update_step.lock() {
                    *step = render::UpdateStep::Ready;
                }
            }
            self.update_modal_open = true;
            self.update_modal_hover = 0;
            self.update_modal_pressed = 0;
            self.repaint();
        }
    }

    /// Downloads the new version and lets its installer take over.
    fn start_update(&mut self) {
        let Some(info) = self.available_update.clone() else { return };
        if self.update_busy() {
            return;
        }
        self.update_stop = Arc::default();
        self.update_step = Arc::new(Mutex::new(render::UpdateStep::Getting(0)));
        let (step, stop) = (Arc::clone(&self.update_step), Arc::clone(&self.update_stop));
        let window = self.window.0 as isize;
        std::thread::spawn(move || {
            let tell = |now: render::UpdateStep| {
                if let Ok(mut step) = step.lock() {
                    *step = now;
                }
                unsafe {
                    let _ = PostMessageW(Some(HWND(window as *mut _)), UPDATE_STEP, WPARAM(0), LPARAM(0));
                }
            };
            let done = updates::download_setup(&info, &stop, &|percent| {
                tell(render::UpdateStep::Getting(percent));
            });
            tell(match done {
                Ok(_) => render::UpdateStep::Starting,
                Err(_) if stop.load(Ordering::Relaxed) => render::UpdateStep::Ready,
                Err(error) => render::UpdateStep::Failed(error.to_string()),
            });
        });
        self.repaint();
    }

    /// Rutova's own folders, as shown on the About page.
    fn own_folder(&self, id: i32) -> Option<PathBuf> {
        match id {
            APP_FOLDER => paths::executable().ok()?.parent().map(Path::to_path_buf),
            SETTINGS_FOLDER => Some(self.directory.clone()),
            COPIES_FOLDER => Some(self.directory.join("Prepared")),
            _ => None,
        }
    }

    fn show_own_folders(&mut self) {
        for id in [APP_FOLDER, SETTINGS_FOLDER, COPIES_FOLDER] {
            if let Some(folder) = self.own_folder(id) {
                self.set(id, &folder.to_string_lossy());
            }
        }
    }

    fn open_own_folder(&mut self, id: i32) {
        let Some(folder) = self.own_folder(id) else { return };
        let _ = std::fs::create_dir_all(&folder);
        let file = to_wide(&folder.to_string_lossy());
        unsafe {
            ShellExecuteW(
                Some(self.window),
                windows::core::w!("open"),
                PCWSTR(file.as_ptr()),
                None,
                None,
                SW_SHOWNORMAL,
            );
        }
    }

    /// The open tab of the current page.
    fn page_tab(&self) -> i32 {
        match self.page {
            PAGE_DESKTOP => self.desktop_tab,
            layout::PAGE_PREFERENCES => self.settings_tab,
            layout::PAGE_WIDGETS => self.widgets_tab,
            layout::PAGE_SEARCH => self.search_tab,
            _ => self.inspector_tab,
        }
    }

    fn scroll_panes(&mut self) {
        let clamp = |value: &mut i32, total: f32, height: f32| {
            *value = (*value).clamp(0, (total - height).max(0.0) as i32);
        };
        let page = self.page as usize;
        clamp(
            &mut self.center_scroll[page],
            self.scene.center_height,
            self.scene.center.h,
        );
        clamp(
            &mut self.right_scroll[page],
            self.scene.right_height,
            self.scene.right.h,
        );
        for (side, target) in [self.center_scroll[page], self.right_scroll[page]].into_iter().enumerate() {
            self.motion.at((self.page, side as i32, Part::Scroll), target as f32);
        }
        self.popup_layout();
        self.repaint();
    }

    fn popup_layout(&mut self) {
        let Some(widget) = self.control(self.popup).cloned() else {
            self.popup_rect = Rect::default();
            return;
        };
        let rect = self.screen_rect(&widget);
        let rows = 8.min(widget.items.len() as i32);
        let height = rows as f32 * 34.0 + 6.0;
        let mut y = rect.y + rect.h + 4.0;
        if y + height > self.scene.footer_y {
            y = (rect.y - height - 4.0).max(8.0);
        }
        self.popup_rect = Rect::new(rect.x, y, rect.w, height);
        let max = (widget.items.len() as i32 - rows).max(0);
        self.popup_top = self.popup_top.clamp(0, max);
    }

    fn screen_rect(&self, widget: &Widget) -> Rect {
        let mut rect = widget.rect;
        if widget.pane != Pane::Shell {
            let viewport = self.viewport(widget.pane);
            rect.x += viewport.x;
            rect.y += viewport.y - self.drawn_scroll(widget.pane);
        }
        rect
    }

    fn viewport(&self, pane: Pane) -> Rect {
        match pane {
            Pane::Center => self.scene.center,
            Pane::Right => self.scene.right,
            Pane::Shell => Rect::new(0.0, 0.0, self.scene.width, self.scene.height),
        }
    }

    fn hit(&self, x: f32, y: f32) -> i32 {
        for placement in self.scene.controls.iter().rev() {
            if let Some(widget) = self.control(placement.id) {
                if widget.visible
                    && widget.kind != Kind::Label
                    && self.viewport(widget.pane).contains(x, y)
                    && self.screen_rect(widget).contains(x, y)
                {
                    return widget.id;
                }
            }
        }
        0
    }

    fn selected_library(&self) -> Option<usize> {
        let widget = self.control(LIBRARY_LIST)?;
        if widget.selected < 0 {
            return None;
        }
        self.library_view.get(widget.selected as usize).copied()
    }

    fn canonical_output_key(&self, raw: &str) -> String {
        if raw.is_empty() {
            return "*".into();
        }
        if raw == PRIMARY_TARGET {
            if let Some(mapping) = resolve_target(PRIMARY_TARGET, "", &self.outputs, true) {
                return mapping.monitor.clone();
            }
        }
        raw.to_string()
    }

    fn reconcile_drafts(&mut self) {
        if self.outputs.is_empty() {
            return;
        }
        if let Some(primary) = resolve_target(PRIMARY_TARGET, "", &self.outputs, true).cloned() {
            if let Some(primary_draft) = self.drafts.remove(PRIMARY_TARGET) {
                let replace_existing = self.selected_output == PRIMARY_TARGET
                    || !self.drafts.contains_key(&primary.monitor);
                if replace_existing {
                    let mut migrated = primary_draft;
                    migrated.monitor = primary.monitor.clone();
                    migrated.identity = primary.stable_identity.clone();
                    self.drafts.insert(primary.monitor.clone(), migrated);
                }
            }
        }
        for draft in self.drafts.values_mut() {
            if draft.monitor != "*" {
                if let Some(mapping) =
                    resolve_target(&draft.monitor, &draft.identity, &self.outputs, false)
                {
                    draft.identity = mapping.stable_identity.clone();
                }
            }
            sync_global_behavior(&mut draft.settings.behavior, &self.settings.behavior);
        }
    }

    fn save_taskbar(&self) {
        let _ = fileio::write_json(&self.directory.join("taskbar.json"), &self.taskbar.json());
    }

    fn save_taskbar_hud(&self) {
        let _ = fileio::write_json(
            &self.directory.join("taskbar-hud.json"),
            &self.taskbar_hud.json(),
        );
    }

    fn save_start_menu(&self) {
        let _ = fileio::write_json(
            &self.directory.join("start-menu.json"),
            &self.start_menu.json(),
        );
    }

    fn save_radial(&self) {
        let _ = fileio::write_json(&self.directory.join("radial-wheel.json"), &self.radial.json());
    }

    fn save_widgets(&self) {
        let _ = fileio::write_json(&self.directory.join("widgets.json"), &self.applied_widgets.json());
    }

    fn primary_work_area_dip(&self) -> (i32, i32, i32, i32) {
        let dpi = self.system_dpi.max(96) as i32;
        let monitor = unsafe { MonitorFromWindow(self.window, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            let l = info.rcWork.left * 96 / dpi;
            let t = info.rcWork.top * 96 / dpi;
            let w = ((info.rcWork.right - info.rcWork.left) * 96 / dpi).max(640);
            let h = ((info.rcWork.bottom - info.rcWork.top) * 96 / dpi).max(480);
            (l, t, w, h)
        } else {
            (0, 0, 1280, 720)
        }
    }

    fn selected_widget_index(&self) -> Option<usize> {
        let sel = self.control(LST_WGT_ACTIVE)?.selected;
        if sel < 0 {
            return None;
        }
        let idx = sel as usize;
        (idx < self.widgets.widgets.len()).then_some(idx)
    }

    fn inspected_catalog_entry(&self) -> Option<&'static rutova_core::widgets::WidgetCatalogEntry> {
        let picked = self.control(LST_WGT_CATALOG).map_or(-1, |w| w.selected);
        let index = self.wgt_catalog_view.get(usize::try_from(picked).ok()?)?;
        WIDGET_CATALOG.get(*index)
    }

    /// Lazily generates visible catalog/active thumbnails and right-pane Hero Preview only on Widgets page.
    fn ensure_wgt_previews(&mut self) {
        if self.page != layout::PAGE_WIDGETS {
            return;
        }
        let shown = |id: i32| -> Option<std::ops::Range<usize>> {
            let list = self.control(id).filter(|list| list.visible)?;
            let start = list.top.max(0) as usize;
            Some(start..start + list_rows(id, list.rect) as usize)
        };
        let mut slugs: Vec<&str> = Vec::new();
        if let Some(range) = shown(LST_WGT_CATALOG) {
            slugs.extend(
                range
                    .filter_map(|row| self.wgt_catalog_view.get(row))
                    .filter_map(|&index| WIDGET_CATALOG.get(index))
                    .map(|entry| entry.slug),
            );
        }
        if let Some(range) = shown(LST_WGT_ACTIVE) {
            slugs.extend(
                range
                    .filter_map(|row| self.widgets.widgets.get(row))
                    .map(|widget| widget.kind.as_str()),
            );
        }
        let needed: Vec<_> = slugs
            .into_iter()
            .filter_map(find_catalog)
            .filter(|entry| !self.wgt_thumbs.contains_key(entry.slug))
            .collect();
        for entry in needed {
            if !self.wgt_thumbs.contains_key(entry.slug) {
                let new = rutova_win::widgets::new_widget(entry, String::new(), 0, 0);
                if let Some(still) = render_widget_cutout(entry, &new, 1.0) {
                    self.wgt_thumbs.insert(entry.slug, Arc::new(still));
                }
            }
        }

        let mut desk = std::mem::take(&mut self.wgt_desk);
        for w in self.widgets.widgets.iter().filter(|w| w.enabled) {
            let key = widget_look(w);
            let still = desk
                .remove(&key)
                .or_else(|| render_widget_cutout(find_catalog(&w.kind)?, w, 1.0).map(Arc::new));
            if let Some(still) = still {
                self.wgt_desk.insert(key, still);
            }
            if self.wgt_desk.len() >= 64 {
                break;
            }
        }
        for still in desk.into_values() {
            self.canvas.remove_image(still.id);
        }

        let mine = self.widgets_tab == layout::WIDGETS_TAB_MINE;
        let active_target = if mine {
            self.selected_widget_index()
                .and_then(|idx| self.widgets.widgets.get(idx))
        } else {
            None
        };
        if let Some(w) = active_target {
            if let Some(entry) = find_catalog(&w.kind) {
                let key = widget_look(w);
                if self.wgt_preview_key != key {
                    let next = render_widget_preview_still(entry, Some(w), 2.0).map(Arc::new);
                    self.set_wgt_preview_still(next);
                    self.wgt_preview_key = key;
                }
                self.wgt_preview_summary = entry.summary.to_string();
                return;
            }
        }
        if let Some(entry) = self.inspected_catalog_entry().filter(|_| !mine) {
            let key = format!("cat:{}", entry.slug);
            if self.wgt_preview_key != key {
                let large = render_widget_preview_still(entry, None, 2.0).map(Arc::new);
                self.set_wgt_preview_still(large);
                self.wgt_preview_key = key;
            }
            let active = self.applied_widgets.enabled
                && self
                    .applied_widgets
                    .widgets
                    .iter()
                    .any(|w| w.kind == entry.slug && w.enabled);
            self.wgt_preview_summary = if active {
                format!("{}. It is on your desktop now", entry.summary)
            } else {
                entry.summary.to_string()
            };
        } else {
            self.wgt_preview_key.clear();
            self.set_wgt_preview_still(None);
            self.wgt_preview_summary.clear();
        }
    }

    fn set_wgt_preview_still(&mut self, next: Option<Arc<Still>>) {
        let next_id = next.as_ref().map(|still| still.id);
        if let Some(prev) = self.wgt_preview_still.take() {
            if Some(prev.id) != next_id
                && !self.wgt_thumbs.values().any(|still| still.id == prev.id)
            {
                self.canvas.remove_image(prev.id);
            }
        }
        self.wgt_preview_still = next;
    }

    fn clear_widget_previews(&mut self) {
        let thumbs = std::mem::take(&mut self.wgt_thumbs);
        let desk = std::mem::take(&mut self.wgt_desk);
        for still in thumbs.into_values().chain(desk.into_values()) {
            self.canvas.remove_image(still.id);
        }
        self.set_wgt_preview_still(None);
        self.wgt_preview_key.clear();
        self.wgt_preview_summary.clear();
        rutova_win::widgets::release_widget_preview_canvas();
    }

    fn on_minimized(&mut self) {
        self.minimized = true;
        (self.resting, self.waking) = (false, false);
        self.let_go(false);
    }

    fn let_go(&mut self, keep_desk: bool) {
        self.library_bitmaps.clear();
        self.preview_bitmap = None;
        self.thumbnail = None;
        self.preview_path.clear();
        self.clear_widget_previews();
        if !keep_desk {
            self.seen = Arc::default();
            self.looked_at = None;
        }
        self.still_dirty = true;
        self.canvas.release_render_target();
        rutova_win::process::give_back_memory();
    }

    // Rest while other windows are used

    fn is_covered(&self) -> bool {
        let mut at = RECT::default();
        if unsafe { GetWindowRect(self.window, &mut at) }.is_err() {
            return false;
        }
        look_points(at).all(|point| unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) } != self.window)
    }

    fn timer(&self, id: usize, wait: Option<u32>) {
        unsafe {
            match wait {
                Some(ms) => {
                    let _ = SetTimer(Some(self.window), id, ms, None);
                }
                None => {
                    let _ = KillTimer(Some(self.window), id);
                }
            }
        }
    }

    fn rest(&mut self) {
        if self.minimized || self.resting || unsafe { GetForegroundWindow() } == self.window {
            self.timer(TIMER_REST, None);
        } else if self.busy || self.looking || self.waking || !self.initialized {
            self.timer(TIMER_REST, Some(PEEK_MS));
        } else if self.is_covered() {
            self.timer(TIMER_REST, None);
            self.let_go(matches!(self.page, PAGE_DESKTOP | layout::PAGE_WIDGETS));
            self.resting = true;
        } else if self.lighter {
            self.timer(TIMER_REST, Some(REST_AFTER_MS));
        } else {
            self.timer(TIMER_REST, Some(REST_AFTER_MS));
            self.lighter = true;
            self.canvas.release_render_target();
            rutova_win::process::give_back_memory();
        }
    }

    fn wake(&mut self) {
        self.timer(TIMER_REST, None);
        self.lighter = false;
        if !std::mem::take(&mut self.resting) {
            return;
        }
        self.timer(TIMER_PEEK, None);
        self.ensure_wgt_previews();
        self.waking = true;
        self.timer(TIMER_WAKE, Some(WAKE_WITHIN_MS));
        if !self.busy {
            self.job("preview-still", false);
        }
    }

    fn awake(&mut self) {
        if std::mem::take(&mut self.waking) {
            self.timer(TIMER_WAKE, None);
            self.repaint();
        }
    }

    /// Whether the window should keep what it shows instead of drawing now.
    fn holds_its_look(&mut self) -> bool {
        if self.resting {
            if self.is_covered() {
                self.timer(TIMER_PEEK, Some(PEEK_MS));
                return true;
            }
            self.wake();
            self.timer(TIMER_REST, Some(REST_AFTER_MS));
        }
        self.waking
    }

    fn refresh_wgt_catalog(&mut self) {
        let cat_filter = WGT_CATEGORIES.get(self.wgt_category_filter as usize).map(|x| x.0);
        self.wgt_catalog_view.clear();
        let mut items = Vec::new();
        for (idx, entry) in WIDGET_CATALOG.iter().enumerate() {
            if let Some(cat) = cat_filter {
                if entry.category != cat {
                    continue;
                }
            }
            self.wgt_catalog_view.push(idx);
            let active = self.widgets.widgets.iter().any(|w| w.kind == entry.slug && w.enabled);
            items.push(format!("{}{}", entry.name, if active { " · Added" } else { "" }));
        }
        if let Some(widget) = self.control_mut(LST_WGT_CATALOG) {
            let prev_sel = widget.selected;
            let prev_top = widget.top;
            widget.items = items;
            if widget.items.is_empty() {
                widget.selected = -1;
                widget.top = 0;
            } else {
                widget.selected = if prev_sel >= 0 && (prev_sel as usize) < widget.items.len() {
                    prev_sel
                } else {
                    -1
                };
                let rows = list_rows(LST_WGT_CATALOG, widget.rect);
                widget.top = list_top(LST_WGT_CATALOG, prev_top, -1, widget.items.len(), rows);
            }
        }
    }

    fn choose_widget_image(&self) -> Option<String> {
        let mut buffer = vec![0u16; 1024];
        let filter: Vec<u16> =
            "Images & GIFs\0*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.gif\0All files\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title = to_wide("Choose image for Photo Frame widget");
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.window,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buffer.as_mut_ptr()),
            nMaxFile: buffer.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER,
            ..Default::default()
        };
        if !unsafe { GetOpenFileNameW(&mut dialog) }.as_bool() {
            return None;
        }
        let end = buffer.iter().position(|u| *u == 0).unwrap_or(0);
        let path = String::from_utf16_lossy(&buffer[..end]);
        (!path.is_empty()).then_some(path)
    }

    fn save(&mut self) {
        let mut value = Json::object();
        value
            .set("schema", 1)
            .set("defaults_version", 2)
            .set("optimizer_preset", self.optimizer_choice.clone())
            .set("path", self.path.clone())
            .set("output", self.selected_output.clone())
            .set("fit", self.fit.clone())
            .set("monitor_mode", self.monitor_mode.clone())
            .set("settings", self.settings.json());
        for other in self.drafts.values_mut() {
            sync_global_behavior(&mut other.settings.behavior, &self.settings.behavior);
        }
        if !self.path.is_empty() && self.preview.is_object() {
            let key = self.canonical_output_key(&self.selected_output);
            let mut draft = OutputAssignment::default();
            draft.monitor = key.clone();
            draft.path = self.path.clone();
            draft.poster = text(&self.preview, "poster", "");
            draft.fit = self.fit.clone();
            draft.settings = self.settings.clone();
            if key != "*" {
                if let Some(mapping) = resolve_target(&key, "", &self.outputs, key == PRIMARY_TARGET)
                {
                    draft.identity = mapping.stable_identity.clone();
                }
            }
            self.drafts.insert(key, draft);
        }
        let mut drafts = Json::array();
        for draft in self.drafts.values() {
            drafts.push(draft.json());
        }
        value.set("drafts", drafts);
        let _ = fileio::write_json(&self.directory.join("selection.json"), &value);
    }

    fn read_selection(&mut self) -> Result<()> {
        let selection_path = self.directory.join("selection.json");
        let config_path = self.directory.join("config.json");
        let has_selection = selection_path.is_file();
        let has_config = config_path.is_file();
        let mut selection_broken = false;
        let selection = if has_selection {
            match fileio::read_json(&selection_path, fileio::MESSAGE_LIMIT) {
                Ok(val) => Some(val),
                Err(_) => {
                    selection_broken = true;
                    None
                }
            }
        } else {
            None
        };
        if let Some(ref selection) = selection {
            let mut choice = text(selection, "optimizer_preset", "balanced");
            if choice == "efficient" && number(selection, "defaults_version") < 2.0 {
                choice = "balanced".into();
            }
            self.optimizer_choice = if matches!(choice.as_str(), "efficient" | "quality" | "balanced")
            {
                choice
            } else {
                "balanced".into()
            };
            self.path = text(selection, "path", "");
            self.selected_output = text(selection, "output", "");
            self.fit = text(selection, "fit", "fill");
            let mode = text(selection, "monitor_mode", "per-monitor");
            self.monitor_mode = if matches!(mode.as_str(), "per-monitor" | "duplicate" | "span") {
                mode
            } else {
                "per-monitor".into()
            };
            if let Some(settings) = selection.get("settings") {
                match PlaybackSettings::parse(settings) {
                    Ok(parsed) => self.settings = parsed,
                    Err(_) => selection_broken = true,
                }
            }
            if let Some(drafts) = selection.get("drafts").and_then(Json::as_array) {
                for item in drafts {
                    if let Ok(assignment) = OutputAssignment::parse(item) {
                        self.drafts.insert(assignment.monitor.clone(), assignment);
                    }
                }
            }
            if selection.get("settings").is_none() {
                let key = if self.selected_output.is_empty() {
                    "*".to_string()
                } else {
                    self.selected_output.clone()
                };
                if let Some(active) = self.drafts.get(&key) {
                    if active.path == self.path {
                        self.settings = active.settings.clone();
                    }
                }
            }
        }
        if has_config {
            if let Ok(config) =
                fileio::read_json(&config_path, fileio::MESSAGE_LIMIT).and_then(|v| Config::parse(&v))
            {
                if selection.is_none() {
                    self.path = config.path.clone();
                    self.selected_output = config.output.clone();
                    self.fit = config.fit.clone();
                    self.monitor_mode = if matches!(
                        config.monitor_mode.as_str(),
                        "per-monitor" | "duplicate" | "span"
                    ) {
                        config.monitor_mode.clone()
                    } else {
                        "per-monitor".into()
                    };
                    self.settings = config.settings.clone();
                }
                if selection.is_none() || self.drafts.is_empty() {
                    if config.assignments.is_empty() && !config.path.is_empty() {
                        let assignment = config.assignment(if self.selected_output.is_empty() {
                            "*"
                        } else {
                            &self.selected_output
                        });
                        self.drafts.insert(assignment.monitor.clone(), assignment);
                    } else {
                        for assignment in &config.assignments {
                            self.drafts
                                .insert(assignment.monitor.clone(), assignment.clone());
                        }
                    }
                }
            } else {
                selection_broken = true;
            }
        }
        let lib_err = self.library.load().is_err();
        let pl_err = match load_playlists() {
            Ok(lists) => {
                self.playlists = lists;
                false
            }
            Err(_) => true,
        };
        let fresh_store = !has_selection
            && !has_config
            && !self
                .directory
                .join("Library")
                .join("library.json")
                .is_file()
            && !self.directory.join("playlists.json").is_file();
        if fresh_store {
            if startup_task::task_startup_enabled() || startup_task::legacy_startup_enabled() {
                self.startup_enabled = true;
            } else if let Ok(runtime) = runtime_executable() {
                if startup_task::configure_startup_task(true, &runtime).is_ok() {
                    self.startup_enabled = true;
                }
            }
            self.save();
            if !self.directory.join("taskbar.json").is_file() {
                self.save_taskbar();
            }
            if !self.directory.join("taskbar-hud.json").is_file() {
                self.save_taskbar_hud();
            }
            if !self.directory.join("start-menu.json").is_file() {
                self.save_start_menu();
            }
        }
        if !matches!(self.fit.as_str(), "fill" | "fit" | "stretch" | "center") {
            self.fit = "fill".into();
        }
        let tb_path = self.directory.join("taskbar.json");
        if tb_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&tb_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| TaskbarSettings::parse(&v))
            {
                self.taskbar = parsed;
            }
        }
        self.taskbar.clock_seconds = rutova_win::taskbar_extras::clock_shows_seconds();
        let hud_path = self.directory.join("taskbar-hud.json");
        if hud_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&hud_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| TaskbarHudSettings::parse(&v))
            {
                self.taskbar_hud = parsed;
            }
        }
        let sm_path = self.directory.join("start-menu.json");
        if sm_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&sm_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| StartMenuSettings::parse(&v))
            {
                self.start_menu = parsed;
            }
        }
        let rw_path = self.directory.join("radial-wheel.json");
        if rw_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&rw_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| RadialSettings::parse(&v))
            {
                self.radial = parsed;
            }
        }
        let folder = self.directory.clone();
        self.search.load(&folder);
        let w_path = self.directory.join("widgets.json");
        if w_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&w_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| WidgetsSettings::parse(&v))
            {
                self.widgets = parsed;
            }
        }
        self.applied_taskbar = self.taskbar.clone();
        self.applied_hud = self.taskbar_hud.clone();
        self.applied_start_menu = self.start_menu.clone();
        self.top_bar = top_bar_page::saved(&self.directory);
        self.applied_top_bar = self.top_bar.clone();
        self.applied_widgets = self.widgets.clone();
        if selection_broken || lib_err || pl_err {
            self.selection_error =
                "Some saved settings could not be read cleanly; library was preserved.".into();
        }
        Ok(())
    }
}
impl App {
    fn size_window(&mut self, position: Option<RECT>) {
        let work = self.work_area();
        let scale = 96.0 / self.system_dpi.max(96) as f32;
        let share = |size: i32, part: f32, least: f32| (size as f32 * scale * part).max(least) as i32;
        self.size_window_to(
            position,
            share(work.right - work.left, 0.74, layout::MIN_W),
            share(work.bottom - work.top, 0.80, layout::MIN_H),
        );
    }

    fn size_window_to(&mut self, position: Option<RECT>, client_w: i32, client_h: i32) {
        let mut bounds = RECT {
            left: 0,
            top: 0,
            right: self.system_px(client_w),
            bottom: self.system_px(client_h),
        };
        let style = unsafe { GetWindowLongPtrW(self.window, GWL_STYLE) } as u32;
        let _ = adjust_window_rect_ex_for_dpi(
            &mut bounds,
            WINDOW_STYLE(style),
            false,
            WINDOW_EX_STYLE(0),
            self.system_dpi,
        );
        let monitor = unsafe { MonitorFromWindow(self.window, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe {
            let _ = GetMonitorInfoW(monitor, &mut info);
        }
        let work_width = info.rcWork.right - info.rcWork.left;
        let work_height = info.rcWork.bottom - info.rcWork.top;
        let width = (bounds.right - bounds.left).min(work_width - 24);
        let height = (bounds.bottom - bounds.top).min(work_height - 24);
        let x = position
            .map(|value| value.left)
            .unwrap_or(info.rcWork.left + (work_width - width) / 2);
        let y = position
            .map(|value| value.top)
            .unwrap_or(info.rcWork.top + (work_height - height) / 2);
        unsafe {
            let _ = SetWindowPos(
                self.window,
                None,
                x,
                y,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    fn set(&mut self, id: i32, value: &str) {
        if let Some(widget) = self.control_mut(id) {
            if widget.text != value {
                widget.text = value.to_string();
                self.repaint();
            }
        }
    }

    fn optimizer_state(&self) -> OptimizerActions {
        let available = !self.busy
            || matches!(
                self.active_job.as_str(),
                "status"
                    | "startup-query"
                    | "repair-preview"
                    | "settings"
                    | "live"
                    | "taskbar-config"
                    | "taskbar-restore"
                    | "taskbar-hud-config"
                    | "taskbar-hud-restore"
                    | "start-menu-config"
                    | "start-menu-restore"
                    | "radial-config"
                    | "radial-config-commit"
                    | "radial-capture-on"
                    | "radial-capture-off"
                    | "radial-toggle"
                    | "widgets-config"
                    | "widgets-restore"
            );
        compute_optimizer_actions(
            &self.library.entries,
            &self.path,
            |item| self.library.evidence(item),
            available,
            false,
            self.busy && matches!(self.active_job.as_str(), "convert" | "apply" | "apply-playlist"),
            &self.optimization,
        )
    }

    fn enabled(&mut self) {
        let optimizer = self.optimizer_state();
        let available = !self.busy
            || matches!(
                self.active_job.as_str(),
                "status"
                    | "startup-query"
                    | "repair-preview"
                    | "settings"
                    | "live"
                    | "taskbar-config"
                    | "taskbar-restore"
                    | "taskbar-hud-config"
                    | "taskbar-hud-restore"
                    | "start-menu-config"
                    | "start-menu-restore"
                    | "radial-config"
                    | "radial-config-commit"
                    | "radial-capture-on"
                    | "radial-capture-off"
                    | "radial-toggle"
                    | "widgets-config"
                    | "widgets-restore"
            );
        let selected = self.selected_library();
        let sort = self
            .control(SORT_COMBO)
            .map(|widget| widget.selected)
            .unwrap_or(0);
        let playlist_len = self.playlists.len();
        let playlist_info = self
            .selected_playlist()
            .map(|playlist| playlist.items.len());
        let playlist_item_sel = self
            .control(PLAYLIST_ITEMS)
            .map(|widget| widget.selected)
            .unwrap_or(-1);
        let has_preview = self.preview.is_object();
        let speed_modified = self.settings.rate_milli != 1000;
        for widget in self.controls.values_mut() {
            widget.enabled = available;
        }
        let outputs_ready = !self.outputs.is_empty();
        let running = self.running;
        if let Some(widget) = self.control_mut(APPLY) {
            widget.enabled = available && has_preview && outputs_ready;
        }
        let has_wallpaper = text(&self.last_status, "state", "") != "desktop-tools";
        if let Some(widget) = self.control_mut(PAUSE_BUTTON) {
            widget.enabled = available && running && has_wallpaper;
        }
        if let Some(widget) = self.control_mut(STOP_BUTTON) {
            widget.enabled = available && running;
        }
        if let Some(widget) = self.control_mut(REMOVE_ITEM) {
            widget.enabled = available && selected.is_some();
        }
        if let Some(widget) = self.control_mut(FAVORITE_BUTTON) {
            widget.enabled = available && selected.is_some();
        }
        if let Some(widget) = self.control_mut(PIN_BUTTON) {
            widget.enabled = available && selected.is_some();
        }
        if let Some(widget) = self.control_mut(LIBRARY_UP) {
            widget.enabled =
                available && sort == 0 && selected.is_some_and(|index| index > 0);
        }
        let library_len = self.library.entries.len();
        if let Some(widget) = self.control_mut(LIBRARY_DOWN) {
            widget.enabled =
                available && sort == 0 && selected.is_some_and(|index| index + 1 < library_len);
        }
        if let Some(widget) = self.control_mut(SPEED_RESET) {
            widget.enabled = available && speed_modified;
        }
        if let Some(widget) = self.control_mut(PLAYLIST_COMBO) {
            widget.enabled = available && playlist_len > 0;
        }
        if let Some(widget) = self.control_mut(PLAYLIST_CREATE) {
            widget.enabled = available && playlist_len < 16;
        }
        let has_playlist = playlist_info.is_some();
        let item_count = playlist_info.unwrap_or(0);
        for id in [
            PLAYLIST_RENAME,
            PLAYLIST_DELETE,
            PLAYLIST_INTERVAL,
            PLAYLIST_SHUFFLE,
            PLAYLIST_LOOP,
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && has_playlist;
            }
        }
        if let Some(widget) = self.control_mut(PLAYLIST_ADD) {
            widget.enabled = available && has_playlist && selected.is_some();
        }
        if let Some(widget) = self.control_mut(PLAYLIST_REMOVE) {
            widget.enabled = available
                && has_playlist
                && playlist_item_sel >= 0
                && (playlist_item_sel as usize) < item_count;
        }
        if let Some(widget) = self.control_mut(PLAYLIST_UP) {
            widget.enabled = available && has_playlist && playlist_item_sel > 0;
        }
        if let Some(widget) = self.control_mut(PLAYLIST_DOWN) {
            widget.enabled = available
                && has_playlist
                && playlist_item_sel >= 0
                && (playlist_item_sel as usize + 1) < item_count;
        }
        if let Some(widget) = self.control_mut(PLAYLIST_START) {
            widget.enabled = available && has_playlist && item_count > 0;
        }
        if let Some(widget) = self.control_mut(PLAYLIST_PREVIOUS) {
            widget.enabled = available && running && has_playlist && item_count > 1;
        }
        if let Some(widget) = self.control_mut(PLAYLIST_NEXT) {
            widget.enabled = available && running && has_playlist && item_count > 1;
        }
        for (id, enabled) in [
            (PLAY_ORIGINAL, optimizer.play_original),
            (PLAY_PREPARED, optimizer.play_prepared),
            (REMOVE_PREPARED, optimizer.remove),
            (RELINK_SOURCE, optimizer.relink),
            (OPTIMIZE_BUTTON, optimizer.analyze),
            (CONVERT_BUTTON, optimizer.convert),
            (CANCEL_CONVERSION, optimizer.cancel),
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = enabled;
            }
        }
        let startup_enabled = self.queued_startup_target.unwrap_or(self.startup_enabled);
        let startup_queued = self.queued_startup_target.is_some();
        if let Some(widget) = self.control_mut(STARTUP_BUTTON) {
            widget.enabled = available && !startup_queued;
            widget.text = if startup_enabled {
                "[x] Start with Windows".into()
            } else {
                "[ ] Start with Windows".into()
            };
        }
        let audio_muted = self.settings.audio.muted;
        if let Some(widget) = self.control_mut(AUDIO_VOLUME) {
            widget.enabled = available && !audio_muted;
        }
        let by_time = self.settings.behavior.auto_switch_mode == "schedule";
        let picked = !self.path.is_empty();
        let shortcuts = self.settings.behavior.hotkeys;
        for (id, useful) in [
            (AUTO_SWITCH_HOURS, by_time),
            (AUTO_SWITCH_NIGHT_HOUR, by_time),
            (SET_DAY_WALLPAPER, picked),
            (SET_NIGHT_WALLPAPER, picked),
            (HOTKEY_SCHEME_COMBO, shortcuts),
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && useful;
            }
        }
        let has_day = !self.settings.behavior.day_path.is_empty();
        if let Some(widget) = self.control_mut(CLEAR_DAY_WALLPAPER) {
            widget.enabled = available && has_day;
        }
        let has_night = !self.settings.behavior.night_path.is_empty();
        if let Some(widget) = self.control_mut(CLEAR_NIGHT_WALLPAPER) {
            widget.enabled = available && has_night;
        }
        let tb_on = self.taskbar.enabled;
        let tb_clear = self.taskbar.style == "clear";
        let tb_float = self.taskbar.floating;
        for i in 0..UI_TASKBAR_STYLES.len() as i32 {
            if let Some(widget) = self.control_mut(BTN_TB_STYLE_BASE + i) {
                widget.enabled = available && tb_on;
            }
        }
        if let Some(widget) = self.control_mut(CHK_TB_FLOATING) {
            widget.enabled = available && tb_on && tb_clear;
        }
        for id in [CHK_TB_HIDE_BORDER, CHK_TB_MAXIMIZED] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && tb_on;
            }
        }
        for id in [CHK_TB_SECONDS, CHK_TB_MIDDLE] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && rutova_win::session::windows_build() >= 22000;
            }
        }
        if let Some(widget) = self.control_mut(SLD_TB_OPACITY) {
            widget.enabled = available && tb_on;
        }
        for id in [CHK_TB_ENABLED, TASKBAR_CUSTOM] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available;
            }
        }
        if let Some(widget) = self.control_mut(SLD_TB_RADIUS) {
            widget.enabled = available && tb_on && (tb_float || !tb_clear);
        }
        let desktop_dirty = if self.page == layout::PAGE_WIDGETS {
            self.widgets_dirty()
        } else {
            self.desktop_dirty()
        };
        for id in [DESKTOP_APPLY_BUTTON, DESKTOP_UNDO_BUTTON] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && desktop_dirty;
            }
        }
        let sm_supported = start_menu_supported();
        let sm_on = sm_supported && self.start_menu.enabled;
        let hud_on = self.taskbar_hud.enabled;
        self.enable_top_bar();
        for id in [
            BTN_DESKTOP_TAB_TB,
            BTN_DESKTOP_TAB_STATS,
            BTN_DESKTOP_TAB_SM,
            CHK_HUD_ENABLED,
            BTN_HUD_RESET,
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available;
            }
        }
        for id in [CHK_SM_ENABLED, BTN_SM_RESTORE] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && sm_supported;
            }
        }
        let metric_flags = [
            self.taskbar_hud.show_cpu,
            self.taskbar_hud.show_ram,
            self.taskbar_hud.show_gpu,
            self.taskbar_hud.show_net,
            self.taskbar_hud.show_ssd,
        ];
        for i in 0..5 {
            if let Some(widget) = self.control_mut(CHK_HUD_CPU + i as i32) {
                widget.enabled = available && hud_on;
            }
            if let Some(widget) = self.control_mut(CMB_HUD_CPU_UNIT + i as i32) {
                widget.enabled = available && hud_on && metric_flags[i];
            }
        }
        for i in 0..REFRESH_RATES.len() as i32 {
            if let Some(widget) = self.control_mut(BTN_HUD_RATE_BASE + i) {
                widget.enabled = available && hud_on;
            }
        }
        for id in [CHK_HUD_COMPACT, CHK_HUD_AVOID_WIDGETS] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && hud_on;
            }
        }
        for i in 0..START_MENU_THEMES.len() as i32 {
            if let Some(widget) = self.control_mut(BTN_SM_STYLE_BASE + i) {
                widget.enabled = available && sm_on;
            }
        }
        for i in 0..START_MENU_SIZES.len() as i32 {
            if let Some(widget) = self.control_mut(BTN_SM_SIZE_BASE + i) {
                widget.enabled = available && sm_on;
            }
        }
        for id in [
            CHK_SM_HIDE_REC,
            CHK_SM_HIDE_ALL,
            CHK_SM_HIDE_SEARCH,
            CHK_SM_HIDE_FOOTER,
            START_CUSTOM,
            SLD_SM_OPACITY,
            SLD_SM_RADIUS,
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && sm_on;
            }
        }
        let rw_count = self.radial.items.len();
        let rw_sel = self
            .control(RADIAL_ITEMS_LIST)
            .map(|w| w.selected)
            .unwrap_or(-1);
        let rw_dwell = self.radial.launch_mode == "hover-dwell";
        if let Some(widget) = self.control_mut(SLD_RADIAL_DWELL) {
            widget.enabled = available && rw_dwell;
        }
        if let Some(widget) = self.control_mut(BTN_RADIAL_ADD_APP) {
            widget.enabled = available;
        }
        for id in [BTN_RADIAL_ADD_FOLDER, CMB_RADIAL_ADD_PRESET] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && rw_count < MAX_RADIAL_ITEMS;
            }
        }
        if self.free_presets().is_empty() {
            if let Some(widget) = self.control_mut(CMB_RADIAL_ADD_PRESET) {
                widget.enabled = false;
            }
        }
        if let Some(widget) = self.control_mut(BTN_RADIAL_ITEM_UP) {
            widget.enabled = available && rw_sel > 0 && (rw_sel as usize) < rw_count;
        }
        if let Some(widget) = self.control_mut(BTN_RADIAL_ITEM_REMOVE) {
            widget.enabled = available && rw_sel >= 0 && (rw_sel as usize) < rw_count;
        }
        let cat_sel_ok = self
            .control(LST_WGT_CATALOG)
            .map(|w| w.selected >= 0 && (w.selected as usize) < self.wgt_catalog_view.len())
            .unwrap_or(false);
        let wgt_len = self.widgets.widgets.len();
        if let Some(widget) = self.control_mut(BTN_WGT_ADD) {
            widget.enabled = available && cat_sel_ok && wgt_len < MAX_WIDGETS;
        }
        if let Some(widget) = self.control_mut(BTN_WGT_CLEAR_ALL) {
            widget.enabled = available && wgt_len > 0;
        }
        let wgt_sel = self.selected_widget_index();
        let has_wgt_sel = wgt_sel.is_some();
        let can_browse = wgt_sel
            .and_then(|i| self.widgets.widgets.get(i))
            .is_some_and(|w| picks_picture(&w.kind) || w.kind == "app_dock");
        for id in [
            BTN_WGT_TOGGLE_VIS,
            BTN_WGT_REMOVE,
            CHK_WGT_LOCK_ONE,
            CMB_WGT_TEXT_MODE,
            CMB_WGT_SNAP,
            SLD_WGT_SCALE,
            SLD_WGT_OPACITY,
            EDT_WGT_PARAM,
            BTN_WGT_PARAM_RESET,
            WIDGET_CUSTOM,
            WIDGET_CHOICE_BASE,
            WIDGET_CHOICE_BASE + 1,
            WIDGET_CHOICE_BASE + 2,
            WIDGET_CHOICE_BASE + 3,
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && has_wgt_sel;
            }
        }
        for i in 0..4 {
            if let Some(widget) = self.control_mut(BTN_WGT_SURF_BASE + i) {
                widget.enabled = available && has_wgt_sel;
            }
        }
        for i in 0..WIDGET_ACCENT_PRESETS.len() as i32 {
            if let Some(widget) = self.control_mut(BTN_WGT_ACCENT_BASE + i) {
                widget.enabled = available && has_wgt_sel;
            }
        }
        if let Some(widget) = self.control_mut(BTN_WGT_PARAM_BROWSE) {
            widget.enabled = available && can_browse;
        }
        self.repaint();
    }

    fn refresh_library(&mut self) {
        self.still_dirty = true;
        self.library_view.clear();
        let needle = self
            .control(SEARCH_BOX)
            .map(|widget| widget.text.to_lowercase())
            .unwrap_or_default();
        let sort = self
            .control(SORT_COMBO)
            .map(|widget| widget.selected)
            .unwrap_or(0);
        for (index, entry) in self.library.entries.iter().enumerate() {
            let title = text(entry, "path", "").to_lowercase();
            if self.library.is_hidden_copy(entry)
                || !title.contains(&needle)
                || ((sort == 3 || self.library_filter == 1) && !flag(entry, "favorite"))
                || (self.library_filter == 2 && !flag(entry, "pinned"))
            {
                continue;
            }
            self.library_view.push(index);
        }
        let entries = self.library.entries.clone();
        self.library_view.sort_by(|a, b| {
            let x = &entries[*a];
            let y = &entries[*b];
            if flag(x, "pinned") != flag(y, "pinned") {
                return flag(y, "pinned").cmp(&flag(x, "pinned"));
            }
            if sort == 1 {
                let name = |entry: &Json| {
                    Path::new(&text(entry, "path", ""))
                        .file_name()
                        .map(|value| value.to_string_lossy().to_lowercase())
                        .unwrap_or_default()
                };
                name(x).cmp(&name(y))
            } else if sort == 2 {
                number(y, "recent")
                    .partial_cmp(&number(x, "recent"))
                    .unwrap_or(std::cmp::Ordering::Equal)
            } else {
                a.cmp(b)
            }
        });
        let preview_poster = text(&self.preview, "poster", "");
        let entries = self.library.entries.clone();
        self.library_bitmaps.retain(|key, _| {
            key == &preview_poster
                || entries
                    .iter()
                    .any(|entry| text(entry, "poster", "") == *key)
        });
        let mut items = Vec::new();
        let mut selected = -1;
        for (view_index, library_index) in self.library_view.iter().enumerate() {
            let entry = &self.library.entries[*library_index];
            let name = Path::new(&text(entry, "path", ""))
                .file_name()
                .map(|value| value.to_string_lossy().to_string())
                .unwrap_or_default();
            let prefix = if flag(entry, "pinned") { "↑ " } else { "" };
            let star = if flag(entry, "favorite") { "★ " } else { "" };
            items.push(format!("{prefix}{star}{name}"));
            if text(entry, "path", "") == self.path {
                selected = view_index as i32;
            }
        }
        let saved_top = self
            .control(LIBRARY_LIST)
            .map(|widget| widget.top)
            .unwrap_or(0);
        let view_len = self.library_view.len();
        if let Some(widget) = self.control_mut(LIBRARY_LIST) {
            widget.items = items;
            widget.selected = selected;
            let rows = list_rows(LIBRARY_LIST, widget.rect);
            let max_top = (view_len as i32 - rows).max(0);
            widget.top = saved_top.clamp(0, max_top);
            if selected >= 0 {
                if selected < widget.top {
                    widget.top = selected;
                } else if selected >= widget.top + rows {
                    widget.top = selected - rows + 1;
                }
            }
        }
        self.enabled();
        self.repaint();
    }

    fn queue_library_repairs(&mut self) {
        for entry in &self.library.entries {
            let p = text(entry, "path", "");
            if !p.is_empty()
                && p != self.path
                && Path::new(&p).is_file()
                && !self.library.fresh(entry)
                && !self.repair_queue.contains(&p)
            {
                self.repair_queue.push(p);
            }
        }
    }

    fn load_thumbnail(&mut self) {
        self.still_dirty = true;
        self.job("status", false);
    }

    /// The list shows your own files. The lighter copy that plays stays behind them.
    fn stay_on_own_file(&mut self) {
        let own = self.library.own_path(&self.path);
        if own == self.path {
            return;
        }
        if let Some(index) = self.library.find(&own) {
            self.path = own;
            self.preview = self.library.entries[index].clone();
            self.preview_bitmap = self.library_bitmaps.get(&text(&self.preview, "poster", "")).cloned();
            self.thumbnail = self.preview_bitmap.clone();
            self.still_dirty = true;
            self.save();
            self.refresh_library();
            self.load_thumbnail();
        }
    }

    fn drop_old_copies(&mut self) {
        let folder = self.directory.join("Prepared");
        let mut used = self.current_asset.clone();
        for name in ["config.json", "selection.json", "playlists.json"] {
            let file = self.directory.join(name);
            if file.is_file() {
                let Ok(content) = std::fs::read_to_string(file) else {
                    return;
                };
                used.push_str(&content);
            }
        }
        self.library.drop_old_copies(&folder, &used);
    }

    fn select_library(&mut self, index: usize, apply_now: bool) {
        if index >= self.library.entries.len() {
            return;
        }
        let own = self.library.own_path(&text(&self.library.entries[index], "path", ""));
        let index = if apply_now { index } else { self.library.find(&own).unwrap_or(index) };
        if self.busy {
            self.pending_selection = text(&self.library.entries[index], "path", "");
            self.pending_selection_apply |= apply_now;
            return;
        }
        let item = self.library.entries[index].clone();
        self.path = text(&item, "path", "");
        if let Some(view_index) = self
            .library_view
            .iter()
            .position(|&entry_idx| entry_idx == index)
        {
            let row_h = list_row_height(LIBRARY_LIST);
            if let Some(widget) = self.controls.get_mut(&LIBRARY_LIST) {
                widget.selected = view_index as i32;
                if widget.rect.h > 0.0 && row_h > 0.0 {
                    let rows = list_rows(LIBRARY_LIST, widget.rect);
                    widget.top =
                        clamp_list_scroll(widget.top, widget.selected, widget.items.len(), rows);
                }
            }
        }
        self.selection_error.clear();
        self.save();
        if !Path::new(&self.path).is_file() {
            self.preview = Json::Null;
            self.preview_bitmap = None;
            self.thumbnail = None;
            self.selection_error =
                "Source file is missing or moved. Relink its new location; originals are never moved."
                    .into();
            self.set(STATUS_TITLE, "Source file is missing");
            let missing = self.selection_error.clone();
            self.set(STATUS_DETAIL, &missing);
            self.enabled();
            return;
        }
        if !self.library.fresh(&item) {
            self.preview = Json::Null;
            self.preview_bitmap = None;
            self.thumbnail = None;
            self.selection_error.clear();
            self.set(STATUS_TITLE, "Refreshing wallpaper preview...");
            self.set(STATUS_DETAIL, &paths::file_name(&self.path));
            if apply_now {
                self.pending_action = "apply".into();
            }
            self.enabled();
            self.job("preview", false);
            return;
        }
        self.optimization = Json::Null;
        self.preview = item.clone();
        let poster = text(&item, "poster", "");
        if !poster.is_empty() {
            if let Some(still) = self.library_bitmaps.get(&poster) {
                self.preview_bitmap = Some(still.clone());
                self.thumbnail = Some(still.clone());
            }
            if self.preview_path != poster {
                self.still_dirty = true;
                self.job("preview-still", false);
            }
        }
        self.job("status", false);
        if apply_now {
            self.job("apply", false);
        }
    }

    fn refresh_playlists(&mut self, chosen: &str) {
        let mut selected = if self.playlists.is_empty() { -1 } else { 0 };
        for (index, playlist) in self.playlists.iter().enumerate() {
            if playlist.id == chosen {
                selected = index as i32;
            }
        }
        let names: Vec<String> = self.playlists.iter().map(|p| p.name.clone()).collect();
        if let Some(widget) = self.control_mut(PLAYLIST_COMBO) {
            widget.items = names;
            widget.selected = selected;
        }
        self.refresh_playlist();
    }

    fn selected_playlist(&self) -> Option<&Playlist> {
        let index = self.control(PLAYLIST_COMBO)?.selected;
        if index < 0 {
            return None;
        }
        self.playlists.get(index as usize)
    }

    fn selected_playlist_mut(&mut self) -> Option<&mut Playlist> {
        let index = self.control(PLAYLIST_COMBO)?.selected;
        if index < 0 {
            return None;
        }
        self.playlists.get_mut(index as usize)
    }

    fn refresh_playlist(&mut self) {
        let playlist = self.selected_playlist().cloned();
        if let Some(widget) = self.control_mut(PLAYLIST_ITEMS) {
            widget.items = playlist
                .as_ref()
                .map(|playlist| {
                    playlist
                        .items
                        .iter()
                        .map(|source| paths::file_name(source))
                        .collect()
                })
                .unwrap_or_default();
            widget.selected = -1;
            widget.top = 0;
        }
        self.set(
            PLAYLIST_NAME,
            playlist.as_ref().map(|p| p.name.as_str()).unwrap_or(""),
        );
        let seconds = playlist.as_ref().map_or(0, |p| p.seconds);
        let choices = playlist_paces(seconds);
        if let Some(widget) = self.control_mut(PLAYLIST_INTERVAL) {
            widget.selected = choices.iter().position(|c| c.0 == seconds).map_or(-1, |i| i as i32);
            widget.items = choices.into_iter().map(|c| c.1).collect();
        }
        self.set(
            PLAYLIST_SHUFFLE,
            if playlist.as_ref().map(|p| p.shuffle).unwrap_or(false) {
                "[x] Random order"
            } else {
                "[ ] Random order"
            },
        );
        self.set(
            PLAYLIST_LOOP,
            if playlist.as_ref().map(|p| p.looped).unwrap_or(true) {
                "[x] Start again at the end"
            } else {
                "[ ] Start again at the end"
            },
        );
        self.enabled();
    }

    fn set_controls(&mut self) {
        self.sync_preset();
        self.set_search_controls();
        let visuals = self.settings.visual.values;
        for index in 0..5 {
            if let Some(widget) = self.control_mut(VISUAL_BRIGHTNESS + index) {
                widget.value = visuals[index as usize];
            }
            self.set(225 + index, &visuals[index as usize].to_string());
        }
        let enhance = self.settings.enhance;
        if let Some(widget) = self.control_mut(layout::PHOTO_ENHANCE) {
            widget.text = format!("[{}] Enhance picture", if enhance { "x" } else { " " });
        }
        let music = self.settings.music;
        if let Some(widget) = self.control_mut(layout::MUSIC_MOVES) {
            widget.text = format!("[{}] Move with music", if music { "x" } else { " " });
        }
        let muted = self.settings.audio.muted;
        let auto_other = self.settings.audio.auto_mute_other_audio;
        let auto_fs = self.settings.audio.auto_mute_fullscreen;
        let vol = self.settings.audio.volume.clamp(0, 100);
        if let Some(widget) = self.control_mut(AUDIO_MUTE) {
            widget.text = if muted {
                "[x] Mute audio".into()
            } else {
                "[ ] Mute audio".into()
            };
        }
        if let Some(widget) = self.control_mut(AUDIO_VOLUME) {
            widget.value = vol;
        }
        self.set(AUDIO_VOLUME_VAL, &format!("{vol}%"));
        if let Some(widget) = self.control_mut(AUDIO_AUTO_OTHER) {
            widget.text = if auto_other {
                "[x] Auto-mute on other audio".into()
            } else {
                "[ ] Auto-mute on other audio".into()
            };
        }
        if let Some(widget) = self.control_mut(AUDIO_AUTO_FS) {
            widget.text = if auto_fs {
                "[x] Auto-mute in fullscreen".into()
            } else {
                "[ ] Auto-mute in fullscreen".into()
            };
        }
        let rate = self.settings.rate_milli;
        if let Some(widget) = self.control_mut(SPEED_SLIDER) {
            widget.value = rate;
        }
        self.set(SPEED_VALUE, &format!("{:.2}", rate as f64 / 1000.0));
        let fullscreen = if self.settings.behavior.fullscreen == "keep" {
            1
        } else if self.settings.behavior.fullscreen == "release" {
            2
        } else {
            0
        };
        if let Some(widget) = self.control_mut(FULLSCREEN_COMBO) {
            widget.selected = fullscreen;
        }
        let focus = if self.settings.behavior.focus == "pause" {
            1
        } else {
            0
        };
        if let Some(widget) = self.control_mut(FOCUS_COMBO) {
            widget.selected = focus;
        }
        let covered = if self.settings.behavior.covered == "keep" {
            1
        } else {
            0
        };
        if let Some(widget) = self.control_mut(COVERED_COMBO) {
            widget.selected = covered;
        }
        let power = if self.settings.behavior.power == "normal" {
            0
        } else if self.settings.behavior.power == "reduce" {
            1
        } else {
            2
        };
        if let Some(widget) = self.control_mut(POWER_COMBO) {
            widget.selected = power;
        }
        let hotkeys_on = self.settings.behavior.hotkeys;
        if let Some(widget) = self.control_mut(HOTKEYS_TOGGLE) {
            widget.text = if hotkeys_on {
                "[x] Keyboard shortcuts".into()
            } else {
                "[ ] Keyboard shortcuts".into()
            };
        }
        let scheme_idx = self.detected_hotkey_scheme();
        if let Some(widget) = self.control_mut(HOTKEY_SCHEME_COMBO) {
            let mut items = vec![
                "Ctrl + Alt".into(),
                "Ctrl + Shift".into(),
                "Alt + Shift".into(),
                "Win + Alt".into(),
            ];
            if scheme_idx == 4 {
                items.push("Custom".into());
            }
            widget.items = items;
            widget.selected = scheme_idx;
        }
        let pause_csv = format_pause_apps_csv(&self.settings.behavior.pause_apps);
        if self.focused != PAUSE_APPS_EDIT {
            if let Some(widget) = self.control_mut(PAUSE_APPS_EDIT) {
                widget.text = pause_csv;
            }
        }
        if let Some(widget) = self.control_mut(PAUSE_APPS_CYCLE) {
            widget.text = "Choose apps".into();
        }
        let mode_sel = match self.settings.behavior.auto_switch_mode.as_str() {
            "theme" => 1,
            "schedule" => 2,
            _ => 0,
        };
        if let Some(widget) = self.control_mut(AUTO_SWITCH_MODE) {
            widget.selected = mode_sel;
        }
        let day_h = self.settings.behavior.day_hour.min(23);
        let night_h = self.settings.behavior.night_hour.min(23);
        if let Some(widget) = self.control_mut(AUTO_SWITCH_HOURS) {
            widget.selected = i32::from(day_h);
        }
        if let Some(widget) = self.control_mut(AUTO_SWITCH_NIGHT_HOUR) {
            widget.selected = i32::from(night_h);
        }
        let day_name = if self.settings.behavior.day_path.is_empty() {
            "Use picked one".into()
        } else {
            paths::file_name(&self.settings.behavior.day_path)
        };
        if let Some(widget) = self.control_mut(SET_DAY_WALLPAPER) {
            widget.text = day_name;
        }
        let night_name = if self.settings.behavior.night_path.is_empty() {
            "Use picked one".into()
        } else {
            paths::file_name(&self.settings.behavior.night_path)
        };
        if let Some(widget) = self.control_mut(SET_NIGHT_WALLPAPER) {
            widget.text = night_name;
        }
        let check_text = |on: bool, label: &str| {
            if on {
                format!("[x] {label}")
            } else {
                format!("[ ] {label}")
            }
        };
        self.set_top_bar_controls();
        let tb = self.taskbar.clone();
        if let Some(widget) = self.control_mut(CHK_TB_ENABLED) {
            widget.text = check_text(tb.enabled, "Style my taskbar");
        }
        if let Some(widget) = self.control_mut(CHK_TB_FLOATING) {
            widget.text = check_text(tb.floating, "Floating bar");
        }
        if let Some(widget) = self.control_mut(CHK_TB_HIDE_BORDER) {
            widget.text = check_text(tb.hide_border, "Hide the thin line on top");
        }
        for (id, on, name) in [
            (CHK_TB_SECONDS, tb.clock_seconds, "Clock seconds"),
            (CHK_TB_MIDDLE, tb.middle_click_close, "Middle click closes apps"),
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.text = check_text(on, name);
            }
        }
        if let Some(widget) = self.control_mut(CHK_TB_MAXIMIZED) {
            widget.text = check_text(tb.maximized_style != "same", "Solid when maximized");
        }
        if let Some(widget) = self.control_mut(SLD_TB_OPACITY) {
            widget.value = i32::from(tb.opacity);
        }
        self.set(
            LBL_TB_OPACITY,
            &format!("Darkness {}%", tb.opacity),
        );
        if let Some(widget) = self.control_mut(SLD_TB_RADIUS) {
            widget.value = i32::from(tb.corner_radius);
        }
        self.set(
            LBL_TB_RADIUS,
            &if tb.corner_radius == 0 && tb.style != "clear" {
                "Corners auto".to_string()
            } else {
                format!("Corners {} px", tb.corner_radius)
            },
        );

        let sm = self.start_menu.clone();
        if let Some(widget) = self.control_mut(CHK_SM_ENABLED) {
            widget.text = check_text(start_menu_supported() && sm.enabled, "Style my Start menu");
        }
        if let Some(widget) = self.control_mut(SLD_SM_OPACITY) {
            widget.value = i32::from(sm.opacity);
        }
        self.set(
            LBL_SM_OPACITY,
            &format!("Darkness {}%", sm.opacity),
        );
        if let Some(widget) = self.control_mut(CHK_SM_HIDE_REC) {
            widget.text = check_text(sm.hide_recommended, "Hide Recommended");
        }
        if let Some(widget) = self.control_mut(CHK_SM_HIDE_ALL) {
            widget.text = check_text(sm.hide_all_apps, "Hide the list of apps");
        }
        if let Some(widget) = self.control_mut(CHK_SM_HIDE_SEARCH) {
            widget.text = check_text(sm.hide_search, "Hide search");
        }
        if let Some(widget) = self.control_mut(CHK_SM_HIDE_FOOTER) {
            widget.text = check_text(sm.hide_footer, "Hide bottom bar");
        }
        if let Some(widget) = self.control_mut(SLD_SM_RADIUS) {
            widget.value = i32::from(sm.corner_radius);
        }
        self.set(
            LBL_SM_RADIUS,
            &format!("Corners {} px", sm.corner_radius),
        );

        let hud = self.taskbar_hud.clone();
        if let Some(widget) = self.control_mut(CHK_HUD_ENABLED) {
            widget.text = check_text(hud.enabled, "Show PC stats");
        }
        for (id, checked, label) in [
            (CHK_HUD_CPU, hud.show_cpu, "CPU"),
            (CHK_HUD_RAM, hud.show_ram, "Memory"),
            (CHK_HUD_GPU, hud.show_gpu, "Graphics"),
            (CHK_HUD_NET, hud.show_net, "Network"),
            (CHK_HUD_SSD, hud.show_ssd, "Disk"),
            (CHK_HUD_COMPACT, hud.compact, "Compact"),
            (CHK_HUD_AVOID_WIDGETS, hud.avoid_widgets, "Leave room left"),
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.text = check_text(checked, label);
            }
        }
        let unit_sel = |list: &[(&str, &str)], val: &str| -> i32 {
            list.iter().position(|&(k, _)| k == val).unwrap_or(0) as i32
        };
        if let Some(widget) = self.control_mut(CMB_HUD_CPU_UNIT) {
            widget.selected = unit_sel(CPU_UNITS, &hud.cpu_unit);
        }
        if let Some(widget) = self.control_mut(CMB_HUD_RAM_UNIT) {
            widget.selected = unit_sel(RAM_UNITS, &hud.ram_unit);
        }
        if let Some(widget) = self.control_mut(CMB_HUD_GPU_UNIT) {
            widget.selected = unit_sel(GPU_UNITS, &hud.gpu_unit);
        }
        if let Some(widget) = self.control_mut(CMB_HUD_NET_UNIT) {
            widget.selected = unit_sel(NET_UNITS, &hud.net_unit);
        }
        if let Some(widget) = self.control_mut(CMB_HUD_SSD_UNIT) {
            widget.selected = unit_sel(SSD_UNITS, &hud.ssd_unit);
        }

        let rw = self.radial.clone();
        if let Some(widget) = self.control_mut(CHK_RADIAL_ENABLED) {
            widget.text = check_text(rw.enabled, "App wheel");
        }
        if let Some(widget) = self.control_mut(CHK_RADIAL_FLICK) {
            widget.text = check_text(rw.outer_flick_launch, "Flick to launch");
        }
        if let Some(widget) = self.control_mut(CHK_RADIAL_FLOATING_BTN) {
            widget.text = check_text(rw.floating_button, "Edge button");
        }
        if let Some(widget) = self.control_mut(CHK_RADIAL_HIDE_OVERLAP) {
            widget.text = check_text(rw.hide_on_overlap, "Hide if covered");
        }
        if let Some(widget) = self.control_mut(CHK_RADIAL_HIDE_FULLSCREEN) {
            widget.text = check_text(rw.hide_in_fullscreen, "Hide in games");
        }
        let anim_sel = match rw.anim_speed.as_str() {
            "instant" => 0,
            "smooth" => 2,
            "cinematic" => 3,
            _ => 1,
        };
        if let Some(widget) = self.control_mut(CMB_RADIAL_ANIM) {
            widget.selected = anim_sel;
        }
        let trigger_text = if self.recording_radial_trigger {
            self.radial_prompt.clone()
        } else if rw.hotkey.trim().is_empty() {
            "No key yet".to_string()
        } else {
            parse_trigger_binding(&rw.hotkey)
                .map(|b| b.display_label())
                .unwrap_or_else(|| rw.hotkey.clone())
        };
        if let Some(widget) = self.control_mut(BTN_RADIAL_TRIGGER) {
            widget.text = trigger_text;
        }
        let change = if self.recording_radial_trigger { "Cancel" } else { "Change" };
        self.set(BTN_RADIAL_CHANGE, change);
        if let Some(widget) = self.control_mut(SLD_RADIAL_RADIUS) {
            widget.value = i32::from(rw.radius_dip);
        }
        self.set(LBL_RADIAL_RADIUS, &format!("Size {} px", rw.radius_dip));
        if let Some(widget) = self.control_mut(SLD_RADIAL_GLASS) {
            widget.value = i32::from(rw.glass_opacity);
        }
        self.set(LBL_RADIAL_GLASS, &format!("Darkness {}%", rw.glass_opacity));
        self.set(LBL_RADIAL_ANIM, "Animation");
        if let Some(widget) = self.control_mut(SLD_RADIAL_DWELL) {
            widget.value = i32::from(rw.dwell_ms);
        }
        self.set(LBL_RADIAL_DWELL, &format!("Wait {} ms", rw.dwell_ms));
        if let Some(widget) = self.control_mut(RADIAL_ITEMS_LIST) {
            let prev_sel = widget.selected;
            widget.items = rw.items.iter().map(|item| item.label.clone()).collect();
            if widget.items.is_empty() {
                widget.selected = -1;
                widget.top = 0;
            } else if prev_sel >= 0 && (prev_sel as usize) < widget.items.len() {
                widget.selected = prev_sel;
            } else {
                widget.selected = 0;
            }
        }

        let presets = self.free_presets();
        if let Some(widget) = self.control_mut(CMB_RADIAL_ADD_PRESET) {
            widget.items = presets.iter().map(|preset| preset.0.to_string()).collect();
            widget.selected = -1;
        }

        let wgt_enabled = self.widgets.enabled;
        let wgt_global_lock = self.widgets.global_locked;
        let wgt_all_locked = all_locked(&self.widgets);
        if let Some(widget) = self.control_mut(CHK_WGT_ENABLED) {
            widget.text = check_text(wgt_enabled, "Show widgets");
        }
        if let Some(widget) = self.control_mut(BTN_WGT_LOCK_ALL) {
            widget.text = if wgt_all_locked {
                "Unlock all".into()
            } else {
                "Lock all".into()
            };
        }
        self.refresh_wgt_catalog();
        let active_items: Vec<String> = self
            .widgets
            .widgets
            .iter()
            .map(|w| {
                let entry = find_catalog(&w.kind);
                let name = entry.map(|e| e.name).unwrap_or(w.kind.as_str());
                let state = if w.enabled { "On" } else { "Off" };
                let lock = if w.locked || wgt_global_lock {
                    " · Locked"
                } else {
                    ""
                };
                format!("{name} · {state}{lock}")
            })
            .collect();
        if let Some(widget) = self.control_mut(LST_WGT_ACTIVE) {
            let prev_sel = widget.selected;
            let prev_top = widget.top;
            widget.items = active_items;
            if widget.items.is_empty() {
                widget.selected = -1;
                widget.top = 0;
            } else {
                widget.selected = if prev_sel >= 0 && (prev_sel as usize) < widget.items.len() {
                    prev_sel
                } else {
                    0
                };
                let rows = list_rows(LST_WGT_ACTIVE, widget.rect);
                let max_top = (widget.items.len() as i32 - rows).max(0);
                widget.top = prev_top.clamp(0, max_top);
            }
        }
        let sel_w = self
            .selected_widget_index()
            .and_then(|i| self.widgets.widgets.get(i))
            .cloned();
        if let Some(w) = sel_w {
            let entry = find_catalog(&w.kind);
            let name = entry.map(|e| e.name).unwrap_or(w.kind.as_str());
            let param_label = entry.map(|e| e.param_label).unwrap_or("Option");
            self.set(LBL_WGT_SELECTED, name);
            for (index, style) in surfaces_of(&w.kind).iter().enumerate() {
                if let Some(widget) = self.control_mut(BTN_WGT_SURF_BASE + index as i32) {
                    widget.text = style.1.into();
                    widget.name = format!("{} style", style.1);
                }
            }
            if let Some(widget) = self.control_mut(CHK_WGT_LOCK_ONE) {
                widget.text = check_text(w.locked || wgt_global_lock, "Lock in place");
            }
            if let Some(widget) = self.control_mut(BTN_WGT_TOGGLE_VIS) {
                widget.text = if w.enabled { "Hide" } else { "Show" }.into();
            }
            if let Some(widget) = self.control_mut(CMB_WGT_TEXT_MODE) {
                widget.selected = WIDGET_TEXT_MODES
                    .iter()
                    .position(|&(k, _)| k == w.text_mode)
                    .unwrap_or(0) as i32;
            }
            if let Some(widget) = self.control_mut(CMB_WGT_SNAP) {
                widget.selected = 0;
            }
            if let Some(widget) = self.control_mut(SLD_WGT_SCALE) {
                widget.value = i32::from(w.scale_pct);
            }
            self.set(LBL_WGT_SCALE, &format!("Size {}%", w.scale_pct));
            if let Some(widget) = self.control_mut(SLD_WGT_OPACITY) {
                widget.value = i32::from(w.opacity_pct);
            }
            self.set(LBL_WGT_OPACITY, &format!("Background {}%", w.opacity_pct));
            self.set(LBL_WGT_PARAM, param_label);
            if self.focused != EDT_WGT_PARAM || self.wgt_loaded_uid != w.uid {
                if let Some(widget) = self.control_mut(EDT_WGT_PARAM) {
                    widget.text = w.param.clone();
                    widget.select_all = false;
                }
                self.wgt_loaded_uid = w.uid.clone();
            }
        } else {
            self.set(LBL_WGT_SELECTED, "No widget picked");
            if let Some(widget) = self.control_mut(CHK_WGT_LOCK_ONE) {
                widget.text = "[ ] Lock in place".into();
            }
            if let Some(widget) = self.control_mut(BTN_WGT_TOGGLE_VIS) {
                widget.text = "Hide".into();
            }
            if let Some(widget) = self.control_mut(CMB_WGT_TEXT_MODE) {
                widget.selected = 0;
            }
            if let Some(widget) = self.control_mut(CMB_WGT_SNAP) {
                widget.selected = 0;
            }
            if let Some(widget) = self.control_mut(SLD_WGT_SCALE) {
                widget.value = 100;
            }
            self.set(LBL_WGT_SCALE, "Size 100%");
            if let Some(widget) = self.control_mut(SLD_WGT_OPACITY) {
                widget.value = 85;
            }
            self.set(LBL_WGT_OPACITY, "Background 85%");
            self.set(LBL_WGT_PARAM, "Option");
            if self.focused != EDT_WGT_PARAM {
                if let Some(widget) = self.control_mut(EDT_WGT_PARAM) {
                    widget.text.clear();
                    widget.select_all = false;
                }
            }
            self.wgt_loaded_uid.clear();
        }
        if self.widgets_tab == layout::WIDGETS_TAB_ADD {
            let name = self.inspected_catalog_entry().map(|entry| entry.name).unwrap_or("");
            self.set(LBL_WGT_SELECTED, name);
        }
        let count = self.widgets.widgets.len();
        self.set(
            WIDGETS_TAB_BASE + layout::WIDGETS_TAB_MINE,
            &if count == 0 { "My widgets".to_string() } else { format!("My widgets ({count})") },
        );
        self.set(
            BTN_WGT_STARTER,
            if count == 0 { "Add a set of five" } else { "Replace with a set of five" },
        );
        self.show_widget_option();
        self.ensure_wgt_previews();
    }

    fn read_controls(&mut self, persist: bool) {
        let selected = |widget: Option<&Widget>| widget.map(|widget| widget.selected).unwrap_or(-1);
        if let Some(widget) = self.control(SPEED_SLIDER) {
            self.settings.rate_milli = widget.value;
        }
        if let Some(widget) = self.control(AUDIO_VOLUME) {
            self.settings.audio.volume = widget.value.clamp(0, 100);
        }
        for index in 0..5 {
            if let Some(widget) = self.control(VISUAL_BRIGHTNESS + index) {
                self.settings.visual.values[index as usize] = widget.value;
            }
        }
        let full = selected(self.control(FULLSCREEN_COMBO));
        self.settings.behavior.fullscreen = if full == 1 {
            "keep".into()
        } else if full == 2 {
            "release".into()
        } else {
            "pause".into()
        };
        self.settings.behavior.focus = if selected(self.control(FOCUS_COMBO)) == 1 {
            "pause".into()
        } else {
            "keep".into()
        };
        self.settings.behavior.covered = if selected(self.control(COVERED_COMBO)) == 1 {
            "keep".into()
        } else {
            "pause".into()
        };
        let power = selected(self.control(POWER_COMBO));
        self.settings.behavior.power = if power == 0 {
            "normal".into()
        } else if power == 1 {
            "reduce".into()
        } else {
            "pause".into()
        };
        self.sync_preset();
        if persist {
            self.save();
        }
    }

    fn sync_preset(&mut self) {
        let mut selected = 4;
        let cur = &self.settings.behavior;
        for (index, name) in ["balanced", "efficiency", "quality", "always"]
            .iter()
            .enumerate()
        {
            if let Ok(preset) = performance_preset(name) {
                let p = &preset.behavior;
                if p.fullscreen == cur.fullscreen
                    && p.focus == cur.focus
                    && p.covered == cur.covered
                    && p.power == cur.power
                    && p.adaptive_mode == cur.adaptive_mode
                {
                    selected = index as i32;
                }
            }
        }
        if let Some(widget) = self.control_mut(PRESET_COMBO) {
            widget.selected = selected;
        }
    }

    fn switch_output(&mut self, monitor: &str) {
        self.show_output(monitor);
        self.job("status", false);
    }

    /// Loads the wallpaper and settings kept for that screen.
    fn show_output(&mut self, monitor: &str) {
        self.save();
        self.selected_output = monitor.to_string();
        let canonical = self.canonical_output_key(monitor);
        let raw_key = if monitor.is_empty() { "*" } else { monitor };
        if let Some(draft) = self
            .drafts
            .get(&canonical)
            .or_else(|| self.drafts.get(raw_key))
            .cloned()
        {
            self.path = draft.path;
            self.fit = draft.fit;
            self.settings = draft.settings;
            self.set_controls();
            if let Some(index) = self.library.find(&self.path) {
                self.select_library(index, false);
            } else {
                self.preview = Json::Null;
                self.preview_bitmap = None;
                self.thumbnail = None;
                if !self.path.is_empty() {
                    self.selection_error = "Add this source to the library before applying.".into();
                }
            }
        }
        self.save();
    }

    fn live_settings(&mut self) {
        if !self.live_pending {
            unsafe {
                let _ = SetTimer(Some(self.window), 2, 40, None);
            }
        }
        self.live_pending = true;
        self.repaint();
    }

    fn map_outputs(&mut self, outputs: Vec<OutputMapping>) {
        self.outputs = if self.still_capture { pretend_screens(outputs) } else { outputs };
        self.reconcile_drafts();
        let identity = self
            .drafts
            .get(&self.selected_output)
            .map(|draft| draft.identity.clone())
            .unwrap_or_default();
        let outputs_snapshot = self.outputs.clone();
        let chosen = if self.selected_output.is_empty() {
            None
        } else {
            resolve_target(&self.selected_output, &identity, &outputs_snapshot, true)
        };
        if let Some(chosen) = chosen {
            if self.selected_output != PRIMARY_TARGET
                && !identity.is_empty()
                && chosen.stable_identity == identity
                && chosen.monitor != self.selected_output
            {
                if let Some(mut draft) = self.drafts.remove(&self.selected_output) {
                    draft.monitor = chosen.monitor.clone();
                    self.drafts.insert(draft.monitor.clone(), draft);
                }
                self.selected_output = chosen.monitor.clone();
                self.save();
            }
        }
        let waiting = !self.selected_output.is_empty() && self.selected_output != PRIMARY_TARGET && chosen.is_none();
        if waiting && !self.outputs.is_empty() {
            self.show_output(PRIMARY_TARGET);
        }
        for index in 0..layout::MOST_SCREENS {
            let (label, name) = self.outputs.get(index).map_or_else(Default::default, |mapping| {
                let b = mapping.bounds;
                let size = format!("{} × {}", b.right - b.left, b.bottom - b.top);
                let main = if mapping.primary { ", your main screen" } else { "" };
                (format!("{}  {size}", index + 1), format!("Screen {}, {size}{main}", index + 1))
            });
            if let Some(widget) = self.control_mut(layout::SCREEN_BASE + index as i32) {
                (widget.text, widget.name) = (label, name);
            }
        }
        self.place();
    }

    // ---- Screens ----

    fn screen_bounds(&self) -> Vec<[i32; 4]> {
        self.outputs.iter().map(|m| [m.bounds.left, m.bounds.top, m.bounds.right, m.bounds.bottom]).collect()
    }

    /// Whether the choices beside the picture change this screen.
    fn screen_selected(&self, id: i32) -> bool {
        let Some(mapping) = self.outputs.get((id - layout::SCREEN_BASE) as usize) else {
            return false;
        };
        self.monitor_mode != "per-monitor"
            || self.selected_output.is_empty()
            || self.selected_output == mapping.monitor
            || (self.selected_output == PRIMARY_TARGET && mapping.primary)
    }

    fn screen_picture(&self, id: i32) -> Option<Arc<Still>> {
        if self.screen_selected(id) {
            return self.preview_bitmap.clone();
        }
        let mapping = self.outputs.get((id - layout::SCREEN_BASE) as usize)?;
        let entry = self.library.find(&self.drafts.get(&mapping.monitor)?.path)?;
        self.library_bitmaps.get(&text(&self.library.entries[entry], "poster", "")).cloned()
    }

    /// True when the chosen photo is smaller than its screen and will be made clearer.
    fn photo_enhanced(&self) -> bool {
        let screen = self.analysis_display().map_or((1920, 1080), |m| {
            ((m.bounds.right - m.bounds.left) as u32, (m.bounds.bottom - m.bounds.top) as u32)
        });
        let size = (number(&self.preview, "width") as u32, number(&self.preview, "height") as u32);
        wants_enhance(&self.settings, &self.fit, &self.path)
            && rutova_core::enhance::target_size(size.0, size.1, screen).is_some()
    }

    /// Reads the preview again so that it shows the photo with or without help.
    fn refresh_photo(&mut self) {
        self.preview_path.clear();
        self.still_dirty = true;
        if !self.busy {
            self.job("preview-still", false);
        }
    }

    /// What is wrong with the taskbar or Start, if anything.
    fn desktop_notice(&self) -> String {
        if !self.desktop_error.is_empty() {
            return self.desktop_error.clone();
        }
        let (on, note) = match self.desktop_tab {
            DESKTOP_TAB_START_MENU => (self.start_menu.enabled, &self.start_menu_status_text),
            DESKTOP_TAB_TASKBAR => (self.taskbar.enabled, &self.taskbar_status_text),
            _ => return String::new(),
        };
        if on && is_problem(note) {
            note.clone()
        } else {
            String::new()
        }
    }

    fn view(&self) -> View {
        let has_meta = self.preview.is_object()
            && number(&self.preview, "width") > 0.0
            && number(&self.preview, "height") > 0.0;
        let mut view = View {
            page: self.page,
            inspector_tab: self.page_tab(),
            library_count: self.library_view.len() as i32,
            library_total: self.library.entries.len() as i32,
            running: self.running,
            playing: self.playback_active,
            paused: self.paused_now,
            busy: self.busy,
            playlist_count: self.playlists.len() as i32,
            playlist_items: self
                .control(PLAYLIST_ITEMS)
                .map(|widget| widget.items.len() as i32)
                .unwrap_or(0),
            playlist_open: self.selected_playlist().is_some(),
            error: self.selection_error.clone(),
            fit: self.fit.clone(),
            filename: if self.path.is_empty() {
                "No wallpaper selected".into()
            } else {
                paths::file_name(&self.path)
            },
            brand: self.brand.clone(),
            preview: self.thumbnail.clone(),
            has_meta,
            moving: number(&self.preview, "fps") > 0.0,
            ..Default::default()
        };
        if let Some(playlist) = self.selected_playlist() {
            view.playlist_title = playlist.name.clone();
        }
        if has_meta {
            view.resolution = format!(
                "{} × {}",
                number(&self.preview, "width") as i64,
                number(&self.preview, "height") as i64
            );
            view.rate = format!("{:.2} FPS", number(&self.preview, "fps"));
            let seconds = number(&self.preview, "seconds") as i64;
            view.duration = format!("{}:{:02}", seconds / 60, seconds % 60);
            let bytes = number(&self.preview, "bytes");
            view.size = if bytes < 1_048_576.0 {
                format!("{:.1} KB", bytes / 1024.0)
            } else {
                format!("{:.1} MB", bytes / 1_048_576.0)
            };
            view.codec = text(&self.preview, "codec", "—");
            view.compatibility = if self.photo_enhanced() {
                "Enhanced for your screen".into()
            } else {
                text(&self.preview, "compatibility", "Checked on Apply")
            };
        } else {
            view.resolution = "—".into();
            view.rate = "—".into();
            view.duration = "—".into();
            view.size = "—".into();
            view.codec = "—".into();
            view.compatibility = if self.path.is_empty() {
                "—".into()
            } else if self.busy && self.selection_error.is_empty() {
                "Loading…".into()
            } else {
                "Unavailable".into()
            };
        }
        view.telemetry = self.telemetry_text();
        view.memory = self.memory_text();
        view.automation_summary = match self.settings_tab {
            layout::SETTINGS_TAB_GENERAL if self.settings.behavior.hotkeys => {
                let registered = self
                    .running
                    .then(|| self.last_status.num_field("hotkeys_registered"))
                    .flatten();
                match registered {
                    Some(count) if count < 4.0 => format!(
                        "Only {} of the 4 shortcuts work. Another app already uses the rest, so try other keys.",
                        count as u32
                    ),
                    _ => {
                        let (pause, mute, next, previous) = self.effective_hotkey_tuple();
                        format!("Pause {pause}   ·   Mute {mute}   ·   Next {next}   ·   Previous {previous}")
                    }
                }
            }
            layout::SETTINGS_TAB_GENERAL => "Turn on Keyboard shortcuts to use them.".into(),
            _ => String::new(),
        };
        view.taskbar = self.taskbar.clone();
        view.taskbar_hud = self.taskbar_hud.clone();
        view.top_bar = self.top_bar.clone();
        view.top_bar_picture = self.top_bar_picture.as_ref().map(|(_, still)| Arc::clone(still));
        view.start_menu = self.start_menu.clone();
        view.start_menu.enabled &= start_menu_supported();
        if self.page == PAGE_DESKTOP {
            view.notice = self.desktop_notice();
            view.radial = self.radial.clone();
            view.wheel_hover = self.wheel_hover;
            view.wheel_picked = self
                .control(RADIAL_ITEMS_LIST)
                .and_then(|list| usize::try_from(list.selected).ok());
        }
        if matches!(self.page, PAGE_DESKTOP | layout::PAGE_WIDGETS) {
            view.seen = Arc::clone(&self.seen);
            if self.looked_at.is_some() || !self.still_capture {
                let seconds = self.page == PAGE_DESKTOP && (if self.top_bar.enabled { self.top_bar.seconds } else { self.taskbar.clock_seconds });
                view.clock = rutova_win::real_desk::clock(seconds);
                if seconds && !self.still_capture && unsafe { GetForegroundWindow() } == self.window {
                    unsafe { SetTimer(Some(self.window), TIMER_SECOND, 1000, None) };
                }
            }
            (view.preview, view.fit, view.desk_colour) = self.desk_look();
        }
        view.on_desktop = self.running && !self.path.is_empty() && self.path == self.current_asset;
        if self.page == layout::PAGE_WIDGETS {
            view.desk_ratio = self.desk_ratio();
            view.guides = self
                .desk_drag
                .filter(|drag| drag.moved && drag.resize.is_none())
                .map(|drag| drag.centred);
            view.widgets_error = self.widgets_error.clone();
            view.desk_widgets = self.desk_widgets();
        }
        view.widget_preview = self.wgt_preview_still.clone();
        view.widget_preview_summary = self.wgt_preview_summary.clone();
        view
    }

    /// Memory of the background program, or that it is off.
    fn memory_text(&self) -> String {
        if !self.running {
            return "Off".into();
        }
        let bytes = self
            .last_status
            .get("process_memory")
            .and_then(|memory| memory.num_field("private_working_set_bytes"));
        bytes.map(|bytes| format!("RAM {:.1} MB", bytes / 1_048_576.0)).unwrap_or_default()
    }

    /// What the wallpaper does.
    fn telemetry_text(&self) -> String {
        if !self.running {
            return String::new();
        }
        let app_rule_paused = self.last_status.bool_field("paused_by_app_rule") == Some(true);
        let fg_app = text(&self.last_status, "foreground_app", "");
        let slot = text(&self.last_status, "auto_switch_active_slot", "");
        let mut badge = if app_rule_paused && !fg_app.is_empty() {
            format!("App Rule ({fg_app})")
        } else if self.paused_now {
            "Paused".into()
        } else if self.playback_active {
            "Live".into()
        } else if text(&self.last_status, "state", "") == "desktop-tools" {
            return String::new();
        } else {
            "Suspended".into()
        };
        if !slot.is_empty() {
            badge.push_str(&format!("  ·  {slot}"));
        }
        badge
    }

    /// Name and value of a slider, which are written on the bar itself.
    fn slider_text(&self, slider: &Widget) -> String {
        let of = |id: i32| self.control(id).map_or("", |label| label.text.as_str());
        match slider.id {
            SPEED_SLIDER => format!("Speed {:.2}×", slider.value as f64 / 1000.0),
            AUDIO_VOLUME => format!("Volume {}", of(AUDIO_VOLUME_VAL)),
            VISUAL_BRIGHTNESS..=VISUAL_SHARPNESS => {
                let index = slider.id - VISUAL_BRIGHTNESS;
                let name = ["Brightness", "Contrast", "Saturation", "Hue", "Sharpness"][index as usize];
                format!("{name} {}", of(225 + index))
            }
            id => of(id - 1).to_string(),
        }
    }

    fn paint_widget(&mut self, widget: &Widget) {
        let mut component = Component {
            id: widget.id,
            enabled: widget.enabled,
            focus: self.focused == widget.id && (self.show_focus || widget.kind == Kind::Edit),
            hover: self.hovered == widget.id,
            pressed: self.pressed == widget.id,
            label: widget.text.clone(),
            value: widget.value,
            low: widget.low,
            high: widget.high,
            ..Default::default()
        };
        let live = |on: bool| if on && widget.enabled { 1.0 } else { 0.0 };
        component.hover_t = self
            .motion
            .at((widget.id, -1, Part::Hover), live(component.hover || component.pressed));
        component.press_t = self
            .motion
            .at((widget.id, -1, Part::Press), live(component.pressed || self.popup == widget.id));
        let rect = widget.rect;
        let source_end = WALLPAPER_SOURCE_BASE + WallpaperSources::all.len() as i32;
        if (WALLPAPER_SOURCE_BASE..source_end).contains(&widget.id) {
            if let Some(source) =
                WallpaperSources::all.get((widget.id - WALLPAPER_SOURCE_BASE) as usize)
            {
                render::source_row(&mut self.canvas, rect, &component, source);
                return;
            }
        }
        match widget.kind {
            Kind::Slider => {
                let share = render::slider_share(&component);
                component.knob = self.motion.at((widget.id, -1, Part::Knob), share);
                component.label = self.slider_text(widget);
                tiles::slider(&mut self.canvas, rect, &component);
            }
            Kind::Combo => {
                component.label =
                    if widget.id == CMB_RADIAL_ADD_PRESET {
                        "+ Built-in".into()
                    } else if widget.selected >= 0 && (widget.selected as usize) < widget.items.len() {
                        widget.items[widget.selected as usize].clone()
                    } else if widget.id == PLAYLIST_COMBO && widget.items.is_empty() {
                        "No playlists".into()
                    } else {
                        "Select…".into()
                    };
                component.pressed = self.popup == widget.id;
                tiles::dropdown(&mut self.canvas, rect, &component);
            }
            Kind::Edit => {
                tiles::hollow(&mut self.canvas, rect, &component);
                if component.focus && widget.select_all {
                    self.canvas.fill(
                        Rect::new(rect.x + 8.0, rect.y + 6.0, rect.w - 16.0, rect.h - 12.0),
                        0x4C4C50,
                        5.0,
                    );
                }
                let label = if widget.text.is_empty() {
                    widget.hint.clone()
                } else {
                    widget.text.clone()
                };
                self.canvas.label(
                    &label,
                    Rect::new(rect.x + 12.0, rect.y, rect.w - 24.0, rect.h),
                    11.5,
                    if !widget.enabled {
                        0x98989D
                    } else if widget.text.is_empty() {
                        tiles::QUIET
                    } else {
                        WHITE
                    },
                    false,
                    false,
                );
                if component.focus && !widget.select_all {
                    let caret = rect.x + 12.0 + (rect.w - 28.0).min(widget.text.chars().count() as f32 * 7.1);
                    self.canvas.line(
                        caret,
                        rect.y + 7.0,
                        caret,
                        rect.y + rect.h - 7.0,
                        WHITE,
                        1.2,
                    );
                }
            }
            Kind::Label => {
                let size = if widget.id == STATUS_DETAIL {
                    10.5
                } else if widget.id == LBL_WGT_SELECTED {
                    14.0
                } else {
                    11.5
                };
                self.canvas.label(
                    &widget.text,
                    rect,
                    size,
                    if widget.id == STATUS_TITLE || widget.id == LBL_WGT_SELECTED {
                        WHITE
                    } else {
                        tiles::QUIET
                    },
                    widget.id == STATUS_TITLE || widget.id == LBL_WGT_SELECTED,
                    false,
                );
            }
            Kind::List => {
                self.canvas.clip(rect);
                let list_focused = component.focus;
                let sideways = list_sideways(widget.id);
                let rows = list_rows(widget.id, rect);
                if widget.id == layout::SEARCH_LIST && widget.items.is_empty() {
                    self.canvas.label("Nothing here yet", rect, 12.0, tiles::QUIET, false, true);
                }
                if widget.id == LST_WGT_ACTIVE && widget.items.is_empty() {
                    let place = strip_tile(rect, 0.0);
                    let place = Rect::new(place.x, place.y, 340.0f32.min(rect.w), place.h);
                    self.canvas.fill(place, CARD, tiles::round(place.h));
                    self.canvas.label(
                        "No widgets yet. Open Add widgets to pick one.",
                        place,
                        10.5,
                        tiles::QUIET,
                        false,
                        true,
                    );
                }
                let first = self
                    .motion
                    .at((widget.id, -1, Part::List), widget.top.max(0) as f32);
                let columns = list_columns(widget.id);
                let start = (first / columns as f32).floor() as i32 * columns;
                for index in start..widget.items.len() as i32 {
                    let step = index as f32 - first;
                    let item = if sideways { strip_tile(rect, step) } else { list_cell(widget.id, rect, index, first) };
                    if if sideways { step * LIBRARY_TILE_W >= rect.w - 30.0 } else { item.y >= rect.bottom() } {
                        break;
                    }
                    component.selected = index == widget.selected;
                    component.focus = list_focused && component.selected;
                    component.hover = self.hovered == widget.id && index == self.hovered_item;
                    component.hover_t = self
                        .motion
                        .at((widget.id, index, Part::Hover), if component.hover { 1.0 } else { 0.0 });
                    component.label = widget.items[index as usize].clone();
                    component.close = component.hover && self.hovered_close;
                    if widget.id == LIBRARY_LIST {
                        if let Some(library_index) = self.library_view.get(index as usize) {
                            let entry = &self.library.entries[*library_index];
                            let poster = text(entry, "poster", "");
                            let kind = text(entry, "kind", "video");
                            component.image = self
                                .library_bitmaps
                                .get(&poster)
                                .cloned()
                                .or_else(|| {
                                    (poster == self.preview_path)
                                        .then(|| self.preview_bitmap.clone())
                                        .flatten()
                                });
                            let status = if entry.get("error").is_some() {
                                "Needs attention"
                            } else if text(entry, "path", "") == self.current_asset {
                                if self.playback_active {
                                    "Playing"
                                } else {
                                    "Current"
                                }
                            } else if kind == "image" {
                                "Image"
                            } else if kind == "gif" {
                                "GIF"
                            } else {
                                "Video"
                            };
                            render::library_tile(&mut self.canvas, item, &component, status);
                        }
                    } else if widget.id == LST_WGT_ACTIVE {
                        let Some(w) = self.widgets.widgets.get(index as usize) else {
                            continue;
                        };
                        let entry = find_catalog(&w.kind);
                        component.label = entry.map_or(w.kind.as_str(), |e| e.name).to_string();
                        component.image = self
                            .wgt_desk
                            .get(&widget_look(w))
                            .or_else(|| self.wgt_thumbs.get(entry?.slug))
                            .cloned();
                        let state = if !w.enabled {
                            "Hidden"
                        } else if !self.applied_widgets.enabled
                            || !self
                                .applied_widgets
                                .widgets
                                .iter()
                                .any(|old| old.uid == w.uid && old.enabled)
                        {
                            "New"
                        } else {
                            ""
                        };
                        render::widget_tile(&mut self.canvas, item, &component, state);
                    } else if widget.id == RADIAL_ITEMS_LIST {
                        component.image = self
                            .radial
                            .items
                            .get(index as usize)
                            .and_then(|item| self.radial_icons.get_or_load(item));
                        render::widget_tile(&mut self.canvas, item, &component, "");
                    } else if widget.id == LST_WGT_CATALOG {
                        let entry = self.wgt_catalog_view.get(index as usize).and_then(|&entry| WIDGET_CATALOG.get(entry));
                        component.image = entry.and_then(|entry| self.wgt_thumbs.get(entry.slug)).cloned();
                        let added = entry
                            .is_some_and(|entry| self.widgets.widgets.iter().any(|w| w.kind == entry.slug && w.enabled));
                        render::catalog_tile(&mut self.canvas, item, &component, added);
                    } else {
                        let picked = component.selected;
                        let fill = if picked { WHITE } else { mix(CARD, tiles::TILE, component.hover_t) };
                        self.canvas.fill(item, fill, tiles::round(item.h));
                        let (ink, quiet) = if picked { (tiles::INK, 0x505055) } else { (WHITE, tiles::QUIET) };
                        if let Some((name, set)) = component.label.split_once('\t') {
                            let set_w = self.canvas.text_width(set, 11.0, false) + 2.0;
                            let set_x = item.right() - 14.0 - set_w;
                            let name_w = (set_x - item.x - 24.0).max(20.0);
                            self.canvas.label(name, Rect::new(item.x + 14.0, item.y, name_w, item.h), 12.0, ink, picked, false);
                            self.canvas.label(set, Rect::new(set_x, item.y, set_w, item.h), 11.0, quiet, false, false);
                            continue;
                        }
                        let badge = (index + 1).to_string();
                        let title_text = render::short_name(&component.label);
                        let badge_w = 24.0;
                        self.canvas.label(
                            &badge,
                            Rect::new(item.x + 14.0, item.y, badge_w, item.h),
                            9.5,
                            quiet,
                            false,
                            false,
                        );
                        self.canvas.label(
                            title_text,
                            Rect::new(
                                item.x + 16.0 + badge_w,
                                item.y,
                                item.w - (22.0 + badge_w),
                                item.h,
                            ),
                            11.5,
                            ink,
                            picked,
                            false,
                        );
                    }
                }
                let total = widget.items.len() as i32;
                if total > rows && sideways {
                    let thumb_w = (rows as f32 / total as f32 * rect.w).clamp(28.0, rect.w);
                    let frac = (first / (total - rows) as f32).clamp(0.0, 1.0);
                    self.canvas.fill_rgba(
                        Rect::new(
                            rect.x + frac * (rect.w - thumb_w),
                            rect.bottom() - 4.0,
                            thumb_w,
                            3.0,
                        ),
                        tiles::QUIET,
                        0.55,
                        1.5,
                    );
                } else if total > rows {
                    let track_h = (rect.h - 8.0).max(12.0);
                    let thumb_h = ((rows as f32 / total as f32) * track_h).clamp(18.0, track_h);
                    let max_top = (total - rows).max(1) as f32;
                    let frac = (first / max_top).clamp(0.0, 1.0);
                    let thumb_y = rect.y + 4.0 + frac * (track_h - thumb_h);
                    self.canvas.fill_rgba(
                        Rect::new(rect.right() - 4.0, thumb_y, 3.0, thumb_h),
                        tiles::QUIET,
                        0.55,
                        1.5,
                    );
                }
                self.canvas.unclip();
            }
            Kind::Button => {
                component.toggle = widget.text.starts_with("[x]") || widget.text.starts_with("[ ]");
                component.selected = widget.text.starts_with("[x]");
                if component.toggle {
                    component.label = widget.text[4..].to_string();
                }
                component.selected |= ((180..=185).contains(&widget.id)
                    && widget.id - 180 == self.page)
                    || self.search_selected(widget.id)
                    || self.is_top_bar_shape(widget.id)
                    || ((196..=198).contains(&widget.id) && widget.id - 196 == self.library_filter)
                    || ((INSPECTOR_TAB_BASE..INSPECTOR_TAB_BASE + 4).contains(&widget.id)
                        && self.inspector_tab == widget.id - INSPECTOR_TAB_BASE)
                    || widget.id == SETTINGS_TAB_BASE + self.settings_tab
                    || widget.id == WIDGETS_TAB_BASE + self.widgets_tab
                    || widget.id == layout::SEARCH_TAB_BASE + self.search_tab
                    || (widget.id == DESKTOP_WHEEL_TAB_BUTTON
                        && self.desktop_tab == DESKTOP_TAB_WHEEL)
                    || (tiles::is_screen(widget.id) && self.screen_selected(widget.id))
                    || (widget.id == layout::SCREEN_MODE_BASE && self.monitor_mode == "per-monitor")
                    || (widget.id == layout::SCREEN_MODE_BASE + 1 && self.monitor_mode == "duplicate")
                    || (widget.id == layout::SCREEN_MODE_BASE + 2 && self.monitor_mode == "span")
                    || (widget.id == FIT_FILL && self.fit == "fill")
                    || (widget.id == FIT_FIT && self.fit == "fit")
                    || (widget.id == FIT_STRETCH && self.fit == "stretch")
                    || (widget.id == FIT_CENTER && self.fit == "center")
                    || (widget.id == FPS_CAP_NATIVE && self.settings.fps_cap == 0)
                    || (widget.id == FPS_CAP_30 && self.settings.fps_cap == 30)
                    || (widget.id == FPS_CAP_60 && self.settings.fps_cap == 60)
                    || (widget.id == FPS_CAP_120 && self.settings.fps_cap == 120)
                    || (widget.id == TRANSITION_OFF && self.settings.behavior.transition_ms == 0)
                    || (widget.id == TRANSITION_300 && self.settings.behavior.transition_ms == 300)
                    || (widget.id == TRANSITION_500
                        && self.settings.behavior.transition_ms != 0
                        && self.settings.behavior.transition_ms != 300
                        && self.settings.behavior.transition_ms != 1000)
                    || (widget.id == TRANSITION_1000
                        && self.settings.behavior.transition_ms == 1000)
                    || (widget.id == BTN_RADIAL_TRIGGER && self.recording_radial_trigger)
                    || (widget.id == BTN_RADIAL_MODE_BASE && self.radial.launch_mode == "hover-instant")
                    || (widget.id == BTN_RADIAL_MODE_BASE + 1
                        && self.radial.launch_mode == "hover-dwell")
                    || (widget.id == BTN_RADIAL_MODE_BASE + 2 && self.radial.launch_mode == "click")
                    || (widget.id == BTN_DESKTOP_TAB_TB && self.desktop_tab == DESKTOP_TAB_TASKBAR)
                    || (widget.id == BTN_DESKTOP_TAB_STATS && self.desktop_tab == DESKTOP_TAB_STATS)
                    || (widget.id == BTN_DESKTOP_TAB_SM && self.desktop_tab == DESKTOP_TAB_START_MENU)
                    || REFRESH_RATES
                        .iter()
                        .enumerate()
                        .any(|(i, &(ms, _))| {
                            widget.id == BTN_HUD_RATE_BASE + i as i32
                                && self.taskbar_hud.refresh_ms == ms
                        })
                    || UI_TASKBAR_STYLES
                        .iter()
                        .enumerate()
                        .any(|(i, &(style_id, _))| {
                            widget.id == BTN_TB_STYLE_BASE + i as i32
                                && self.taskbar.style == style_id
                                && !taskbar_is_custom(&self.taskbar)
                        })
                    || START_MENU_THEMES
                        .iter()
                        .enumerate()
                        .any(|(i, &(style_id, _))| {
                            widget.id == BTN_SM_STYLE_BASE + i as i32
                                && self.start_menu.style == style_id
                                && !start_is_custom(&self.start_menu)
                        })
                    || START_MENU_SIZES
                        .iter()
                        .enumerate()
                        .any(|(i, &(size_id, _))| {
                            widget.id == BTN_SM_SIZE_BASE + i as i32
                                && self.start_menu.size == size_id
                        })
                    || (widget.id == TASKBAR_CUSTOM && taskbar_is_custom(&self.taskbar))
                    || (widget.id == START_CUSTOM && start_is_custom(&self.start_menu))
                    || (widget.id == BTN_WGT_LOCK_ALL && all_locked(&self.widgets))
                    || (widget.id == BTN_WGT_CAT_ALL && self.wgt_category_filter == -1)
                    || (0..WGT_CATEGORIES.len() as i32)
                        .any(|i| widget.id == category_button(i) && self.wgt_category_filter == i)
                    || self
                        .selected_widget_index()
                        .and_then(|idx| self.widgets.widgets.get(idx))
                        .is_some_and(|w| {
                            let styles = surfaces_of(&w.kind);
                            (0..styles.len() as i32).any(|i| {
                                widget.id == BTN_WGT_SURF_BASE + i
                                    && w.surface == styles[i as usize].0
                                    && !widget_is_custom(w)
                            }) || (widget.id == WIDGET_CUSTOM && widget_is_custom(w))
                                || param_choice(&w.kind, &w.param)
                                    .is_some_and(|i| widget.id == WIDGET_CHOICE_BASE + i as i32) || (0..WIDGET_ACCENT_PRESETS.len() as i32).any(|i| {
                                widget.id == BTN_WGT_ACCENT_BASE + i
                                    && w.accent_rgb == WIDGET_ACCENT_PRESETS[i as usize].1
                            })
                        });
                if let Some(index) = self.selected_library() {
                    if widget.id == FAVORITE_BUTTON || widget.id == PIN_BUTTON {
                        component.selected = flag(
                            &self.library.entries[index],
                            if widget.id == FAVORITE_BUTTON {
                                "favorite"
                            } else {
                                "pinned"
                            },
                        );
                    }
                }
                component.primary =
                    widget.id == APPLY
                        || widget.id == DESKTOP_APPLY_BUTTON
                        || widget.id == PLAYLIST_START
                        || widget.id == BTN_WGT_ADD
                        || (widget.id == BTN_RADIAL_TRIGGER && self.recording_radial_trigger)
                        || (widget.id == layout::SEARCH_SHORTCUT && self.search.recording);
                let picked = if component.selected { 1.0 } else { 0.0 };
                component.on_t = self.motion.at((widget.id, -1, Part::On), picked);
                if tiles::is_style(widget.id) {
                    component.image = self.desk_look().0;
                }
                if tiles::is_screen(widget.id) {
                    component.image = self.screen_picture(widget.id);
                }
                if tiles::is_screen_mode(widget.id) {
                    let screens = self.screen_bounds();
                    tiles::screen_mode(&mut self.canvas, rect, &component, &screens);
                } else {
                    tiles::button(&mut self.canvas, rect, &component);
                }
            }
        }
    }

    fn paint(&mut self, supplied: Option<HDC>) {
        let mut paint = PAINTSTRUCT::default();
        let dc = match supplied {
            Some(dc) => dc,
            None => unsafe { BeginPaint(self.window, &mut paint) },
        };
        let mut bounds = RECT::default();
        unsafe {
            let _ = GetClientRect(self.window, &mut bounds);
        }
        let whole = supplied.is_some() || paint.rcPaint.right <= paint.rcPaint.left;
        let dirty = if whole { bounds } else { paint.rcPaint };
        let began = self.canvas.begin((bounds.right, bounds.bottom), dirty, self.dpi);
        let paint_ok = if began {
            self.canvas.clip_pixels(dirty);
            self.motion.begin_paint();
            let mut scene = self.scene.clone();
            self.picture_top_bar();
            let mut view = self.view();
            view.stage_w = scene.stage.w;
            if self.page == PAGE_DESKTOP {
                self.follow_with_camera(&mut view);
            }
            let slide = self.slide();
            let panel = self.scene.panel;
            let on_panel = |r: Rect| panel.w > 0.0 && r.x >= panel.x && r.y < panel.bottom();
            scene.stage.w += slide;
            scene.panel.x += slide;
            if self.page == PAGE_DESKTOP {
                scene.preview.w += slide;
            }
            for caption in scene.captions.iter_mut().filter(|one| one.pane == Pane::Shell && on_panel(one.rect)) {
                caption.rect.x += slide;
            }
            render::shell(&mut self.canvas, &scene, &view);
            for placement in &scene.controls {
                if placement.visible && placement.pane == Pane::Shell {
                    if let Some(mut widget) = self.control(placement.id).cloned() {
                        if (TAB_WALLPAPER..=TAB_SEARCH).contains(&widget.id) {
                            let (x, w) = (widget.rect.x, widget.rect.w);
                            widget.rect.x = self.motion.at((widget.id, 0, Part::Slide), x);
                            widget.rect.w = self.motion.at((widget.id, 1, Part::Slide), w);
                        } else if slide != 0.0 && on_panel(widget.rect) {
                            self.canvas.offset(slide, 0.0);
                        }
                        self.paint_widget(&widget);
                        self.canvas.offset(0.0, 0.0);
                    }
                }
            }
            let entered = self.motion.at((0, 0, Part::Enter), 1.0);
            for pane in [Pane::Center, Pane::Right] {
                let mut viewport = self.viewport(pane);
                let right = pane == Pane::Right;
                if on_panel(viewport) {
                    viewport.x += slide;
                }
                let offset = self.drawn_scroll(pane);
                self.canvas.offset(0.0, 0.0);
                self.canvas.clip(viewport);
                self.canvas.offset(viewport.x, viewport.y - offset + (1.0 - entered) * 14.0);
                render::content(&mut self.canvas, &scene, &view, right);
                for placement in &scene.controls {
                    if placement.visible && placement.pane == pane {
                        if let Some(widget) = self.control(placement.id).cloned() {
                            self.paint_widget(&widget);
                        }
                    }
                }
                self.canvas.offset(0.0, 0.0);
                self.canvas.unclip();
                let total = if right {
                    scene.right_height
                } else {
                    scene.center_height
                };
                if total > viewport.h {
                    let thumb = (24.0f32).max(viewport.h * viewport.h / total);
                    let y = viewport.y + (viewport.h - thumb) * offset / (total - viewport.h);
                    self.canvas.fill(
                        Rect::new(viewport.x + viewport.w - 5.0, y, 4.0, thumb),
                        tiles::QUIET,
                        2.0,
                    );
                }
            }
            let popup = if self.popup != 0 {
                let items = self.control(self.popup).map_or(Vec::new(), |list| list.items.clone());
                Some((self.popup, self.popup_rect, items, 1.0))
            } else {
                self.closing_popup.clone().map(|(id, rect, items)| (id, rect, items, 0.0))
            };
            if let Some((id, rect, items, target)) = popup {
                let open = self.motion.at((id, -1, Part::Popup), target);
                if target > 0.0 || open <= 0.0 {
                    self.closing_popup = None;
                }
                if open > 0.0 {
                    self.canvas
                        .clip(Rect::new(rect.x - 4.0, rect.y - 4.0, rect.w + 8.0, (rect.h + 8.0) * open));
                    self.canvas.fill_rgba(
                        Rect::new(rect.x + 2.0, rect.y + 4.0, rect.w, rect.h),
                        0x000000,
                        0.45,
                        14.0,
                    );
                    self.canvas.fill(rect, CARD, 14.0);
                    self.canvas.clip(rect);
                    for index in self.popup_top..items.len() as i32 {
                        if index >= self.popup_top + 8 {
                            break;
                        }
                        let row = Rect::new(
                            rect.x + 4.0,
                            rect.y + 4.0 + (index - self.popup_top) as f32 * 34.0,
                            rect.w - 8.0,
                            32.0,
                        );
                        if index == self.popup_selected {
                            self.canvas.fill(row, WHITE, 11.0);
                        }
                        self.canvas.label(
                            &items[index as usize],
                            Rect::new(row.x + 10.0, row.y, row.w - 20.0, row.h),
                            11.5,
                            if index == self.popup_selected { tiles::INK } else { WHITE },
                            index == self.popup_selected,
                            false,
                        );
                    }
                    self.canvas.unclip();
                    self.canvas.unclip();
                }
            }
            let fade = self.motion.at((0, 0, Part::Fade), 0.0);
            let above = self.control(TAB_WALLPAPER).map_or(scene.height, |button| button.rect.y - 4.0);
            self.canvas.draw_kept(above, fade);
            self.paint_picker();
            if self.update_modal_open {
                let step = self.update_step();
                if let Some(info) = &self.available_update {
                    render::update_modal(
                        &mut self.canvas,
                        self.scene.width,
                        self.scene.height,
                        info,
                        &step,
                        self.update_modal_hover,
                        self.update_modal_pressed,
                    );
                }
            }
            self.canvas.unclip();
            let mut ended = self.canvas.end();
            ended = ended && self.canvas.show(dc, dirty);
            if ended {
                self.paint_retries = 0;
            }
            ended
        } else {
            unsafe {
                let _ = FillRect(dc, &bounds, HBRUSH::default());
            }
            true
        };
        if supplied.is_none() {
            unsafe {
                let _ = EndPaint(self.window, &paint);
            }
        }
        if !paint_ok && self.paint_retries < 2 && supplied.is_none() && !self.window.0.is_null() {
            self.paint_retries = self.paint_retries.saturating_add(1);
            unsafe {
                let _ = InvalidateRect(Some(self.window), None, false);
            }
        }
    }
}

/// Picture in memory for a screenshot of the window.
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut core::ffi::c_void,
}

impl Surface {
    fn new(width: i32, height: i32) -> Option<Self> {
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = std::mem::size_of_val(&info.bmiHeader) as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB.0;
        let mut bits = std::ptr::null_mut();
        unsafe {
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let dc = CreateCompatibleDC(None);
            if dc.0.is_null() || bits.is_null() {
                let _ = DeleteDC(dc);
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                return None;
            }
            let old = SelectObject(dc, HGDIOBJ(bitmap.0));
            Some(Self { dc, bitmap, old, bits })
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
            let _ = DeleteDC(self.dc);
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        OBSERVED.store(std::ptr::null_mut(), Ordering::SeqCst);
        self.accessibility_state
            .app
            .store(std::ptr::null_mut(), Ordering::Release);
        self.accessible = None;
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            if worker.is_finished() {
                let _ = worker.join();
            }
        }
        self.library_bitmaps.clear();
        self.preview_bitmap = None;
        self.thumbnail = None;
        self.brand = None;
        self.canvas.clear_images();
    }
}

/// Points spread over a window, a little inside its edges.
fn look_points(at: RECT) -> impl Iterator<Item = POINT> {
    const SIDE: i32 = 6;
    let along = |from: i32, to: i32, step: i32| from + 12 + (to - from - 24).max(0) * step / (SIDE - 1);
    (0..SIDE * SIDE).map(move |index| POINT {
        x: along(at.left, at.right, index % SIDE),
        y: along(at.top, at.bottom, index / SIDE),
    })
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let pointer = OBSERVED.load(Ordering::Acquire);
    if pointer.is_null() {
        return unsafe { DefWindowProcW(hwnd, message, w, l) };
    }
    if message == WM_NCCREATE {
        return unsafe { DefWindowProcW(hwnd, message, w, l) };
    }
    if UI_ACTIVE.with(|active| active.get()) {
        if message == WM_PAINT {
            let mut paint = PAINTSTRUCT::default();
            unsafe {
                let _ = BeginPaint(hwnd, &mut paint);
                let _ = EndPaint(hwnd, &paint);
            }
            PAINT_DEFERRED.store(true, Ordering::Release);
            return LRESULT(0);
        }
        if message == LAYOUT_MESSAGE {
            return LRESULT(0);
        }
        if message == WM_CLOSE {
            CLOSE_PENDING.store(true, Ordering::Release);
            return LRESULT(0);
        }
        if message == WM_DESTROY {
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        if matches!(
            message,
            WM_SIZE | WM_DPICHANGED | WM_EXITSIZEMOVE | WM_DISPLAYCHANGE | WM_WINDOWPOSCHANGED
        ) && !LAYOUT_PENDING.swap(true, Ordering::AcqRel)
        {
            unsafe {
                let _ = PostMessageW(Some(hwnd), LAYOUT_MESSAGE, WPARAM(0), LPARAM(0));
            }
        }
        if message == WM_ACTIVATE && (w.0 as u32) & 0xFFFF == WA_INACTIVE {
            unsafe { SetTimer(Some(hwnd), TIMER_REST, REST_AFTER_MS, None) };
        }
        if message >= WM_APP {
            DEFERRED_MESSAGES.with(|queue| {
                let mut queue = queue.borrow_mut();
                if queue.len() < 64 {
                    queue.push((message, w, l));
                }
            });
            return LRESULT(0);
        }
        return unsafe { DefWindowProcW(hwnd, message, w, l) };
    }
    let app = unsafe { &mut *pointer };
    let _active = UiGuard::enter();
    let result = app.message(hwnd, message, w, l);
    drop(_active);
    if CLOSE_PENDING.swap(false, Ordering::AcqRel) {
        DEFERRED_MESSAGES.with(|queue| queue.borrow_mut().clear());
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    } else {
        let deferred = DEFERRED_MESSAGES.with(|queue| std::mem::take(&mut *queue.borrow_mut()));
        for (message, w, l) in deferred {
            unsafe {
                let _ = PostMessageW(Some(hwnd), message, w, l);
            }
        }
        if PAINT_DEFERRED.swap(false, Ordering::AcqRel) {
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
    }
    result
}

/// What stays picked in a list after one entry is gone and `left` remain.
fn after_removal(picked: i32, removed: i32, left: i32) -> i32 {
    let moved = if removed < picked { picked - 1 } else { picked };
    moved.min(left - 1)
}

fn taskbar_is_custom(tb: &TaskbarSettings) -> bool {
    tb.opacity != 0 || tb.corner_radius != 0
}

fn start_is_custom(sm: &StartMenuSettings) -> bool {
    sm.opacity != 0 || sm.corner_radius != StartMenuSettings::default().corner_radius
}

fn widget_is_custom(w: &WidgetInstance) -> bool {
    w.opacity_pct != default_opacity(&w.kind, &w.surface)
}

/// Texts from the background program that say something is wrong.
fn is_problem(note: &str) -> bool {
    ["Paused", "locked", "missing", "HRESULT", "clash", "required"]
        .iter()
        .any(|word| note.contains(word))
}

/// Keeps the middle of a widget where it is while its size changes.
#[derive(Clone, Copy)]
struct SizeAnchor {
    index: usize,
    middle: (i32, i32),
    placed: (i32, i32),
}

/// A widget being moved or resized on the preview.
#[derive(Clone, Copy)]
struct DeskDrag {
    index: usize,
    mouse: (f32, f32),
    from: (i32, i32),
    resize: Option<u16>,
    centred: (bool, bool),
    moved: bool,
}

/// Size in percent after its corner was dragged, no larger than fits on the screen.
fn resized_to(from: u16, by: (f32, f32), size: (u16, u16), room: (i32, i32)) -> u16 {
    let (w, h) = (f32::from(size.0).max(1.0), f32::from(size.1).max(1.0));
    let grown = ((w + by.0) / w + (h + by.1) / h) / 2.0;
    let most = (room.0 as f32 / w).min(room.1 as f32 / h).max(0.0);
    let percent = f32::from(from) * grown.min(most);
    percent.round().clamp(70.0, 180.0) as u16
}

/// Pulls a widget onto the middle of the screen when it is `near` it.
fn centred(at: (i32, i32), size: (u16, u16), work: (i32, i32, i32, i32), near: f32) -> ((i32, i32), (bool, bool)) {
    let along = |at: i32, size: u16, start: i32, length: i32| {
        let middle = start + (length - i32::from(size)) / 2;
        if (at - middle).abs() as f32 <= near {
            (middle, true)
        } else {
            (at, false)
        }
    };
    let (x, on_x) = along(at.0, size.0, work.0, work.2);
    let (y, on_y) = along(at.1, size.1, work.1, work.3);
    ((x, y), (on_x, on_y))
}

/// New place of a dragged widget.
fn dragged_to(
    from: (i32, i32),
    by: (f32, f32),
    size: (u16, u16),
    work: (i32, i32, i32, i32),
) -> (i32, i32) {
    let along = |from: i32, by: f32, size: u16, start: i32, length: i32| {
        let last = (start + length - i32::from(size)).max(start);
        (from + by.round() as i32).clamp(start, last)
    };
    (
        along(from.0, by.0, size.0, work.0, work.2),
        along(from.1, by.1, size.1, work.1, work.3),
    )
}

/// Everything that changes how a widget looks, but not where it is.
fn widget_look(w: &WidgetInstance) -> String {
    format!(
        "inst:{}:{}:{}:{}:{}:{}",
        w.kind, w.surface, w.accent_rgb, w.text_mode, w.opacity_pct, w.param
    )
}

/// Widgets can be dragged on the desktop itself.
fn take_desktop_positions(
    draft: &mut WidgetsSettings,
    applied: &mut WidgetsSettings,
    disk: &WidgetsSettings,
) -> bool {
    let mut moved = false;
    for was in &mut applied.widgets {
        let Some(now) = disk.widgets.iter().find(|w| w.uid == was.uid) else {
            continue;
        };
        if (was.x, was.y, &was.monitor) == (now.x, now.y, &now.monitor) {
            continue;
        }
        if let Some(mine) = draft
            .widgets
            .iter_mut()
            .find(|w| w.uid == was.uid && (w.x, w.y, &w.monitor) == (was.x, was.y, &was.monitor))
        {
            (mine.x, mine.y) = (now.x, now.y);
            mine.monitor.clone_from(&now.monitor);
        }
        (was.x, was.y) = (now.x, now.y);
        was.monitor.clone_from(&now.monitor);
        moved = true;
    }
    moved
}

/// Follows "Animation effects" in the Windows settings.
fn animations_wanted() -> bool {
    let mut on = BOOL(1);
    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut BOOL as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    asked.is_err() || on.as_bool()
}

#[test]
fn every_page_command_of_the_search_bar_opens_a_page() {
    let mut pages: Vec<i32> = rutova_core::search::commands::RUTOVA
        .iter()
        .filter_map(|command| command.id.strip_prefix("rutova:page:"))
        .map(|name| asked_page(&["--page".into(), name.into()]).expect(name))
        .collect();
    pages.sort();
    pages.dedup();
    assert_eq!(pages.len() as i32, layout::PAGE_COUNT);
}

/// `--page <name>`:
fn asked_page(args: &[String]) -> Option<i32> {
    let name = args.iter().position(|value| value == "--page").and_then(|at| args.get(at + 1))?;
    Some(match name.to_ascii_lowercase().as_str() {
        "wallpaper" => layout::PAGE_WALLPAPER,
        "desktop" => PAGE_DESKTOP,
        "widgets" => layout::PAGE_WIDGETS,
        "search" => layout::PAGE_SEARCH,
        "playlists" => layout::PAGE_PLAYLISTS,
        "settings" => layout::PAGE_PREFERENCES,
        _ => return None,
    })
}

pub fn run(args: &[String]) -> Result<i32> {
    let capture_mode = args.iter().any(|value| value == "--capture");
    let _instance_mutex = if !capture_mode {
        let mutex_name = to_wide("Local\\RutovaControlSingleInstance");
        let handle = unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) }
            .map_err(|_| Error::new("UI single-instance lock"))?;
        let owned = rutova_win::OwnedHandle::new(handle)
            .ok_or_else(|| Error::new("UI single-instance handle"))?;
        if rutova_win::error::last_error() == 183 {
            let class_name = to_wide("RutovaControl");
            for _ in 0..30 {
                if let Ok(existing) = unsafe { FindWindowW(PCWSTR(class_name.as_ptr()), None) } {
                    if !existing.0.is_null() {
                        unsafe {
                            let cmd = if IsIconic(existing).as_bool() {
                                SW_RESTORE
                            } else {
                                SW_SHOW
                            };
                            let _ = ShowWindow(existing, cmd);
                            let _ = SetForegroundWindow(existing);
                            if cmd == SW_SHOW {
                                let _ = PostMessageW(Some(existing), OPENED, WPARAM(0), LPARAM(0));
                            }
                            if args.iter().any(|value| value == "--update") {
                                let _ = PostMessageW(Some(existing), SHOW_UPDATE, WPARAM(0), LPARAM(0));
                            }
                            if let Some(page) = asked_page(args) {
                                let _ = PostMessageW(Some(existing), OPEN_PAGE, WPARAM(page as usize), LPARAM(0));
                            }
                        }
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            return Ok(0);
        }
        Some(owned)
    } else {
        None
    };
    let mut message = MSG::default();
    let mut app = App::create()?;
    if let Some(index) = args.iter().position(|value| value == "--capture") {
        let path = args
            .get(index + 1)
            .ok_or_else(|| Error::new("--capture requires a PNG path"))?;
        let page = args
            .iter()
            .position(|value| value == "--page")
            .and_then(|position| args.get(position + 1))
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(0)
            .clamp(0, layout::PAGE_COUNT - 1);
        let tab = args
            .iter()
            .position(|value| value == "--tab")
            .and_then(|position| args.get(position + 1))
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(INSPECTOR_CLOSED)
            .clamp(INSPECTOR_CLOSED, 4);
        let size = args
            .iter()
            .position(|value| value == "--size")
            .and_then(|position| args.get(position + 1))
            .and_then(|raw| {
                let (w, h) = raw.split_once('x').or_else(|| raw.split_once('X'))?;
                Some((w.parse::<i32>().ok()?.max(layout::MIN_W as i32), h.parse::<i32>().ok()?.max(layout::MIN_H as i32)))
            });
        app.motion.enabled = false;
        app.prepare_capture(page, tab, size);
        let started = Instant::now();
        let mut message = MSG::default();
        while started.elapsed() < Duration::from_millis(3500) {
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            if started.elapsed() > Duration::from_millis(600) && !app.busy {
                break;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        app.capture_window(Path::new(path))?;
        unsafe {
            let _ = DestroyWindow(app.window);
        }
        return Ok(0);
    }
    let hwnd = app.window;
    if args.iter().any(|value| value == "--update") {
        app.show_update();
    }
    if let Some(page) = asked_page(args) {
        app.activate(TAB_WALLPAPER + page, BN_CLICKED);
    }
    if app.search.settings.enabled {
        search_page::send_to_runtime(app.directory.clone(), app.identity.clone());
    }
    app.motion.enabled = animations_wanted();
    unsafe {
        let _ = SetFocus(Some(hwnd));
    }
    let mut last_frame: Option<Instant> = None;
    loop {
        if app.motion.moving() {
            let mut quit = false;
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                if message.message == WM_QUIT {
                    quit = true;
                    break;
                }
                unsafe {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            if quit {
                break;
            }
            let now = Instant::now();
            let seconds = last_frame.map_or(1.0 / 60.0, |last| (now - last).as_secs_f32().min(0.05));
            last_frame = Some(now);
            {
                let _active = UiGuard::enter();
                app.frame(seconds);
            }
            unsafe {
                let _ = UpdateWindow(hwnd);
                if DwmFlush().is_err() {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            continue;
        }
        last_frame = None;
        let result = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if result.0 <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(0)
}
impl App {
    fn message(&mut self, hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if message == WM_GETOBJECT {
            return self.accessibility_result(hwnd, w, l);
        }
        if message == WM_NCCREATE {
            return unsafe { DefWindowProcW(hwnd, message, w, l) };
        }
        match message {
            WM_GETMINMAXINFO => {
                let limits = unsafe { &mut *(l.0 as *mut MINMAXINFO) };
                let mut bounds = RECT {
                    left: 0,
                    top: 0,
                    right: self.system_px(layout::MIN_W as i32),
                    bottom: self.system_px(layout::MIN_H as i32),
                };
                let style = unsafe { GetWindowLongPtrW(self.window, GWL_STYLE) } as u32;
                let ok = adjust_window_rect_ex_for_dpi(
                    &mut bounds,
                    WINDOW_STYLE(style),
                    false,
                    WINDOW_EX_STYLE(0),
                    self.system_dpi.max(96),
                );
                if ok {
                    limits.ptMinTrackSize.x = bounds.right - bounds.left;
                    limits.ptMinTrackSize.y = bounds.bottom - bounds.top;
                } else {
                    limits.ptMinTrackSize.x = self.system_px(layout::MIN_W as i32) + 16;
                    limits.ptMinTrackSize.y = self.system_px(layout::MIN_H as i32) + 39;
                }
                LRESULT(0)
            }
            WM_SIZE => {
                if w.0 as u32 == SIZE_MINIMIZED {
                    self.on_minimized();
                } else {
                    if self.minimized && self.initialized {
                        self.spawn_update_check(false);
                    }
                    self.minimized = false;
                    self.refresh_zoom();
                    self.place();
                    if self.initialized && self.still_dirty && !self.busy {
                        self.job("preview-still", false);
                    }
                }
                LRESULT(0)
            }
            WM_DROPFILES => {
                self.handle_drop_files(HDROP(w.0 as *mut core::ffi::c_void));
                LRESULT(0)
            }
            LAYOUT_MESSAGE => {
                LAYOUT_PENDING.store(false, Ordering::Release);
                if unsafe { IsIconic(self.window).as_bool() } {
                    if !self.minimized {
                        self.on_minimized();
                    }
                    return LRESULT(0);
                }
                self.minimized = false;
                self.system_dpi = dpi_for_window(self.window);
                self.refresh_zoom();
                self.place();
                self.repaint();
                if self.initialized && self.still_dirty && !self.busy {
                    self.job("preview-still", false);
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                self.system_dpi = ((w.0 as u32) >> 16) & 0xFFFF;
                let rect = unsafe { &*(l.0 as *const RECT) };
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        rect.left,
                        rect.top,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                        SWP_NOZORDER,
                    );
                }
                self.refresh_zoom();
                self.place();
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                self.wheel(w, l);
                LRESULT(0)
            }
            WM_PAINT => {
                if self.holds_its_look() {
                    let _ = unsafe { ValidateRect(Some(hwnd), None) };
                } else {
                    self.paint(None);
                }
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PRINTCLIENT => {
                self.paint(Some(HDC(w.0 as *mut core::ffi::c_void)));
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x = lo_word(l) as f32 * 96.0 / self.dpi as f32;
                let y = hi_word(l) as f32 * 96.0 / self.dpi as f32;
                self.pointer(message, x, y);
                let mut track = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut track);
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                self.touch(self.hovered);
                self.hovered = 0;
                self.hovered_item = -1;
                self.hovered_close = false;
                if self.desk_hover.take().is_some() | self.wheel_hover.take().is_some() {
                    self.repaint_area(self.scene.desk);
                }
                if self.update_modal_hover != 0 {
                    self.update_modal_hover = 0;
                    self.repaint();
                }
                self.picker_left();
                LRESULT(0)
            }
            WM_SETCURSOR if (l.0 & 0xFFFF) as u32 == HTCLIENT => {
                let sizing = match self.desk_drag {
                    Some(drag) => drag.resize.is_some(),
                    None => matches!(self.desk_hover, Some((_, DeskSpot::Corner))),
                };
                unsafe {
                    let shape = if sizing { IDC_SIZENWSE } else { IDC_ARROW };
                    if let Ok(cursor) = LoadCursorW(None, shape) {
                        SetCursor(Some(cursor));
                    }
                }
                LRESULT(1)
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                let x = lo_word(l) as f32 * 96.0 / self.dpi as f32;
                let y = hi_word(l) as f32 * 96.0 / self.dpi as f32;
                if message == WM_LBUTTONDOWN
                    && !matches!(self.hit(x, y), layout::SEARCH_SHORTCUT | layout::SEARCH_CHANGE)
                {
                    self.stop_search_recording();
                }
                if message == WM_LBUTTONDOWN && self.recording_radial_trigger {
                    let (ctrl, alt, shift, win) = self.current_modifiers();
                    if ctrl || alt || shift || win {
                        self.handle_radial_record_mouse(MouseTriggerButton::Left);
                        return LRESULT(0);
                    }
                    if !matches!(self.hit(x, y), BTN_RADIAL_TRIGGER | BTN_RADIAL_CHANGE) {
                        self.stop_radial_recording(true);
                    }
                }
                self.pointer(message, x, y);
                if message == WM_LBUTTONUP
                    && self.radial_pending
                {
                    self.flush_desktop_debounce();
                }
                LRESULT(0)
            }
            WM_MBUTTONDOWN => {
                if self.recording_radial_trigger {
                    self.handle_radial_record_mouse(MouseTriggerButton::Middle);
                    LRESULT(0)
                } else {
                    unsafe { DefWindowProcW(hwnd, message, w, l) }
                }
            }
            WM_RBUTTONDOWN => {
                if self.recording_radial_trigger {
                    self.handle_radial_record_mouse(MouseTriggerButton::Right);
                    LRESULT(0)
                } else {
                    unsafe { DefWindowProcW(hwnd, message, w, l) }
                }
            }
            WM_XBUTTONDOWN => {
                if self.recording_radial_trigger {
                    let xbutton = ((w.0 >> 16) & 0xFFFF) as u16;
                    if let Some(btn) = match xbutton {
                        1 => Some(MouseTriggerButton::X1),
                        2 => Some(MouseTriggerButton::X2),
                        _ => None,
                    } {
                        self.handle_radial_record_mouse(btn);
                    }
                    LRESULT(1)
                } else {
                    unsafe { DefWindowProcW(hwnd, message, w, l) }
                }
            }
            WM_CAPTURECHANGED => {
                self.pressed = 0;
                self.drag_pane = 0;
                self.finish_desk_drag();
                if self.radial_pending {
                    self.flush_desktop_debounce();
                }
                self.repaint();
                LRESULT(0)
            }
            WM_KEYDOWN => {
                if self.recording_radial_trigger {
                    self.handle_radial_record_key(w.0 as u32);
                } else if self.search.recording {
                    let held = self.current_modifiers();
                    self.search_record_key(w.0 as u32, held);
                } else {
                    self.key(w.0 as u32);
                }
                LRESULT(0)
            }
            WM_SYSCHAR if self.recorded_key => LRESULT(0),
            WM_SYSKEYDOWN => {
                self.recorded_key = self.recording_radial_trigger || self.search.recording;
                if self.recording_radial_trigger {
                    self.handle_radial_record_key(w.0 as u32);
                    LRESULT(0)
                } else if self.search.recording {
                    let held = self.current_modifiers();
                    self.search_record_key(w.0 as u32, held);
                    LRESULT(0)
                } else {
                    unsafe { DefWindowProcW(hwnd, message, w, l) }
                }
            }
            WM_CHAR => {
                if !self.recording_radial_trigger && !self.search.recording {
                    self.character(w.0 as u16);
                }
                LRESULT(0)
            }
            WM_SETFOCUS => {
                self.repaint();
                LRESULT(0)
            }
            WM_KILLFOCUS => {
                self.stop_search_recording();
                if self.recording_radial_trigger {
                    self.stop_radial_recording(true);
                }
                self.repaint();
                LRESULT(0)
            }
            WM_ACTIVATE => {
                if (w.0 as u32) & 0xFFFF == WA_INACTIVE {
                    if self.recording_radial_trigger {
                        self.stop_radial_recording(true);
                    }
                    if !self.minimized {
                        self.timer(TIMER_REST, Some(REST_AFTER_MS));
                    }
                } else if self.initialized {
                    self.wake();
                    if self.page == layout::PAGE_SEARCH {
                        self.reload_search();
                    }
                    self.look_at_desk();
                    self.job("status", false);
                }
                LRESULT(0)
            }
            WM_DISPLAYCHANGE => {
                self.mapping_dirty = true;
                self.job("status", true);
                LRESULT(0)
            }
            WM_TIMER if w.0 == TIMER_LOOK => {
                unsafe {
                    let _ = KillTimer(Some(hwnd), TIMER_LOOK);
                    if GetForegroundWindow() == hwnd {
                        self.look_at_desk();
                    }
                }
                LRESULT(0)
            }
            WM_TIMER if w.0 == TIMER_SECOND => {
                self.timer(TIMER_SECOND, None);
                if self.page == PAGE_DESKTOP {
                    self.repaint_area(self.scene.stage);
                }
                LRESULT(0)
            }
            WM_TIMER if w.0 == TIMER_SHOWN => {
                self.timer(TIMER_SHOWN, None);
                self.repaint();
                LRESULT(0)
            }
            WM_TIMER if w.0 == TIMER_REST => {
                self.rest();
                LRESULT(0)
            }
            WM_TIMER if w.0 == TIMER_PEEK => {
                self.timer(TIMER_PEEK, None);
                if self.resting {
                    self.repaint();
                }
                LRESULT(0)
            }
            WM_TIMER if w.0 == TIMER_WAKE => {
                self.awake();
                LRESULT(0)
            }
            WM_TIMER => {
                if w.0 == search_page::TIMER_SEARCH {
                    self.search_timer();
                } else if w.0 == 3 {
                    unsafe {
                        let _ = KillTimer(Some(hwnd), 3);
                    }
                    self.job("status", false);
                } else if w.0 == 2 {
                    unsafe {
                        let _ = KillTimer(Some(hwnd), 2);
                    }
                    if self.live_pending {
                        self.live_pending = false;
                        self.save();
                        self.job("live", false);
                    }
                } else if w.0 == TIMER_DESKTOP_DEBOUNCE {
                    self.flush_desktop_debounce();
                }
                LRESULT(0)
            }
            OPENED => {
                if self.initialized {
                    self.spawn_update_check(false);
                }
                LRESULT(0)
            }
            SHOW_UPDATE => {
                self.show_update();
                LRESULT(0)
            }
            UPDATE_STEP => {
                if self.update_step() == render::UpdateStep::Starting {
                    unsafe {
                        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
                self.repaint();
                LRESULT(0)
            }
            SEEN_MESSAGE => {
                self.take_seen();
                LRESULT(0)
            }
            app_picker::APPS_MESSAGE => {
                self.take_apps();
                LRESULT(0)
            }
            RECORDED_KEY => {
                if self.search.recording {
                    self.search_record_key(w.0 as u32, rutova_win::key_recorder::modifiers(l.0 as usize));
                }
                LRESULT(0)
            }
            OPEN_PAGE => {
                if (0..layout::PAGE_COUNT as usize).contains(&w.0) {
                    self.close_picker();
                    self.activate(TAB_WALLPAPER + w.0 as i32, BN_CLICKED);
                }
                LRESULT(0)
            }
            UPDATE_MESSAGE => {
                let taken = self
                    .update_pending
                    .lock()
                    .ok()
                    .and_then(|mut guard| guard.take());
                let asked = w.0 != 0;
                let mut answer = "You have the newest version";
                match taken {
                    Some(Ok(_)) if self.update_busy() => return LRESULT(0),
                    Some(Ok(info)) => {
                        if info.is_some() {
                            answer = "A new version is ready";
                            self.update_modal_open |= asked;
                        }
                        self.available_update = info;
                        self.sync_update_badge();
                    }
                    Some(Err(_)) => {
                        answer = "No connection. Try again";
                    }
                    None => return LRESULT(0),
                }
                if asked {
                    self.set(UPDATE_CHECK, answer);
                }
                self.repaint();
                LRESULT(0)
            }
            COMPLETED_MESSAGE => {
                self.complete();
                LRESULT(0)
            }
            STILL_MESSAGE => {
                self.still_dirty = true;
                self.job("status", false);
                LRESULT(0)
            }
            UI_REFRESH_MESSAGE => {
                let throttled = self
                    .last_ui_refresh_poll
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(250));
                if self.busy {
                    self.queued_status = true;
                } else if throttled {
                    unsafe {
                        let _ = SetTimer(Some(hwnd), 3, 250, None);
                    }
                } else {
                    self.job("status", false);
                }
                LRESULT(0)
            }
            PROGRESS_MESSAGE => {
                if self.busy
                    && matches!(self.active_job.as_str(), "convert" | "apply" | "apply-playlist")
                    && w.0 as u32 == self.conversion_serial
                {
                    if self.active_job == "convert" {
                        self.set(
                            OPTIMIZATION_INFO,
                            &format!("Making the copy: {}%", l.0),
                        );
                    } else {
                        self.set(
                            OPTIMIZATION_INFO,
                            &format!("Making a lighter copy: {}%", l.0),
                        );
                        self.set(
                            STATUS_DETAIL,
                            &format!("Optimizing video in efficient mode ({}%)…", l.0),
                        );
                    }
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                unsafe {
                    let _ = KillTimer(Some(hwnd), 2);
                    let _ = KillTimer(Some(hwnd), 3);
                    let _ = KillTimer(Some(hwnd), TIMER_DESKTOP_DEBOUNCE);
                }
                if self.live_pending {
                    self.live_pending = false;
                    self.save();
                    self.job("live", false);
                }
                self.flush_desktop_debounce();
                if self.recording_radial_trigger {
                    self.stop_radial_recording(true);
                }
                self.closing = true;
                self.cancel.store(true, Ordering::Relaxed);
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                self.finish_worker(Duration::from_millis(800));
                unsafe {
                    let _ = DestroyWindow(hwnd);
                    PostQuitMessage(0);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, message, w, l) },
        }
    }

    fn notify_accessibility_focus(&self) {
        if self.focused == 0 {
            return;
        }
        let mut child = 0i32;
        for placement in &self.scene.controls {
            if !placement.visible || self.control(placement.id).is_none() {
                continue;
            }
            child += 1;
            if placement.id == self.focused {
                unsafe {
                    NotifyWinEvent(EVENT_OBJECT_FOCUS, self.window, OBJID_CLIENT.0, child);
                }
                return;
            }
        }
    }

    fn accessibility_result(&mut self, hwnd: HWND, w: WPARAM, l: LPARAM) -> LRESULT {
        if l.0 as i32 != OBJID_CLIENT.0 {
            return unsafe { DefWindowProcW(hwnd, WM_GETOBJECT, w, l) };
        }
        if self.accessible.is_none() {
            let object: IAccessible =
                accessibility::Accessible::new(self.accessibility_state.clone()).into();
            self.accessible = Some(object);
        }
        if let Some(object) = &self.accessible {
            if let Ok(unknown) = object.cast::<windows::core::IUnknown>() {
                return unsafe { LresultFromObject(&IAccessible::IID, w, &unknown) };
            }
        }
        LRESULT(0)
    }

    fn edit_commit(&mut self, id: i32) {
        let Some(widget) = self.control(id).cloned() else {
            return;
        };
        match id {
            SPEED_VALUE => {
                if let Ok(rate) = widget.text.parse::<f64>() {
                    if (0.10..=4.0).contains(&rate) {
                        self.settings.rate_milli = (rate * 1000.0).round() as i32;
                        let milli = self.settings.rate_milli;
                        if let Some(slider) = self.control_mut(SPEED_SLIDER) {
                            slider.value = milli;
                        }
                        self.set_controls();
                        self.save();
                        self.live_settings();
                    } else {
                        self.selection_error = "Speed must be 0.10–4.00".into();
                    }
                }
            }
            PAUSE_APPS_EDIT => self.commit_pause_apps(),
            EDT_WGT_PARAM => {
                if let Some(idx) = self.selected_widget_index() {
                    self.widgets.widgets[idx].param = widget.text.trim().to_string();
                    self.wgt_loaded_uid.clear();
                    self.widgets_changed();
                }
            }
            PLAYLIST_NAME => {}
            _ => {}
        }
    }

    fn effective_hotkey_tuple(&self) -> (String, String, String, String) {
        let b = &self.settings.behavior;
        let norm = |raw: &str, def: &str| {
            if raw.trim().is_empty() {
                def.to_string()
            } else {
                parse_hotkey_binding(raw)
                    .map(|h| h.canonical())
                    .unwrap_or_else(|| def.to_string())
            }
        };
        (
            norm(&b.hotkey_pause, "Ctrl+Alt+P"),
            norm(&b.hotkey_mute, "Ctrl+Alt+M"),
            norm(&b.hotkey_next, "Ctrl+Alt+Right"),
            norm(&b.hotkey_prev, "Ctrl+Alt+Left"),
        )
    }

    fn detected_hotkey_scheme(&self) -> i32 {
        let cur = self.effective_hotkey_tuple();
        if cur
            == (
                "Ctrl+Alt+P".into(),
                "Ctrl+Alt+M".into(),
                "Ctrl+Alt+Right".into(),
                "Ctrl+Alt+Left".into(),
            )
        {
            0
        } else if cur
            == (
                "Ctrl+Shift+P".into(),
                "Ctrl+Shift+M".into(),
                "Ctrl+Shift+Right".into(),
                "Ctrl+Shift+Left".into(),
            )
        {
            1
        } else if cur
            == (
                "Alt+Shift+P".into(),
                "Alt+Shift+M".into(),
                "Alt+Shift+Right".into(),
                "Alt+Shift+Left".into(),
            )
        {
            2
        } else if cur
            == (
                "Win+Alt+P".into(),
                "Win+Alt+M".into(),
                "Win+Alt+Right".into(),
                "Win+Alt+Left".into(),
            )
        {
            3
        } else {
            4
        }
    }

    fn apply_hotkey_scheme(&mut self, index: i32) {
        let scheme = match index {
            0 => ("", "", "", ""),
            1 => (
                "Ctrl+Shift+P",
                "Ctrl+Shift+M",
                "Ctrl+Shift+Right",
                "Ctrl+Shift+Left",
            ),
            2 => (
                "Alt+Shift+P",
                "Alt+Shift+M",
                "Alt+Shift+Right",
                "Alt+Shift+Left",
            ),
            3 => (
                "Win+Alt+P",
                "Win+Alt+M",
                "Win+Alt+Right",
                "Win+Alt+Left",
            ),
            _ => return,
        };
        self.settings.behavior.hotkey_pause = scheme.0.into();
        self.settings.behavior.hotkey_mute = scheme.1.into();
        self.settings.behavior.hotkey_next = scheme.2.into();
        self.settings.behavior.hotkey_prev = scheme.3.into();
    }

    fn commit_pause_apps(&mut self) {
        let raw = self
            .control(PAUSE_APPS_EDIT)
            .map(|w| w.text.clone())
            .unwrap_or_default();
        self.settings.behavior.pause_apps = parse_pause_apps_csv(&raw);
        let formatted = format_pause_apps_csv(&self.settings.behavior.pause_apps);
        if let Some(widget) = self.control_mut(PAUSE_APPS_EDIT) {
            widget.text = formatted;
            widget.select_all = false;
        }
        self.set_controls();
        self.enabled();
        self.save();
        if self.running {
            self.job("settings", false);
        }
        self.repaint();
    }

    fn sync_preset_values(&mut self) {
        let selected = self
            .control(PRESET_COMBO)
            .map(|widget| widget.selected)
            .unwrap_or(4);
        if (0..4).contains(&selected) {
            let visual = self.settings.visual;
            let rate = self.settings.rate_milli;
            let fps_cap = self.settings.fps_cap;
            let audio = self.settings.audio.clone();
            let hotkeys = self.settings.behavior.hotkeys;
            let hk_pause = self.settings.behavior.hotkey_pause.clone();
            let hk_mute = self.settings.behavior.hotkey_mute.clone();
            let hk_next = self.settings.behavior.hotkey_next.clone();
            let hk_prev = self.settings.behavior.hotkey_prev.clone();
            let pause_apps = self.settings.behavior.pause_apps.clone();
            let transition_ms = self.settings.behavior.transition_ms;
            let auto_mode = self.settings.behavior.auto_switch_mode.clone();
            let day_path = self.settings.behavior.day_path.clone();
            let day_poster = self.settings.behavior.day_poster.clone();
            let night_path = self.settings.behavior.night_path.clone();
            let night_poster = self.settings.behavior.night_poster.clone();
            let day_hour = self.settings.behavior.day_hour;
            let night_hour = self.settings.behavior.night_hour;
            let name = match selected {
                0 => "balanced",
                1 => "efficiency",
                2 => "quality",
                _ => "always",
            };
            if let Ok(mut preset) = performance_preset(name) {
                preset.visual = visual;
                preset.rate_milli = rate;
                preset.fps_cap = fps_cap;
                preset.audio = audio;
                preset.behavior.hotkeys = hotkeys;
                preset.behavior.hotkey_pause = hk_pause;
                preset.behavior.hotkey_mute = hk_mute;
                preset.behavior.hotkey_next = hk_next;
                preset.behavior.hotkey_prev = hk_prev;
                preset.behavior.pause_apps = pause_apps;
                preset.behavior.transition_ms = transition_ms;
                preset.behavior.auto_switch_mode = auto_mode;
                preset.behavior.day_path = day_path;
                preset.behavior.day_poster = day_poster;
                preset.behavior.night_path = night_path;
                preset.behavior.night_poster = night_poster;
                preset.behavior.day_hour = day_hour;
                preset.behavior.night_hour = night_hour;
                self.settings = preset;
            }
        }
    }

    fn activate(&mut self, id: i32, notification: u32) {
        if id == SPEED_SLIDER
            || id == AUDIO_VOLUME
            || (VISUAL_BRIGHTNESS..=VISUAL_SHARPNESS).contains(&id)
        {
            self.read_controls(false);
            self.set_controls();
            self.live_settings();
            return;
        }
        if self.slide_top_bar(id) {
            return;
        }
        if id == SLD_TB_OPACITY || id == SLD_TB_RADIUS {
            self.taskbar.tint_rgb = 0;
            self.taskbar.use_accent_color = false;
            self.taskbar.start_menu_style = "same".into();
            if let Some(widget) = self.control(SLD_TB_OPACITY) {
                self.taskbar.opacity = widget.value.clamp(0, 100) as u8;
            }
            if let Some(widget) = self.control(SLD_TB_RADIUS) {
                self.taskbar.corner_radius = widget.value.clamp(0, 24) as u16;
            }
            self.desktop_changed();
            return;
        }
        if id == SLD_SM_OPACITY || id == SLD_SM_RADIUS {
            if let Some(widget) = self.control(SLD_SM_OPACITY) {
                self.start_menu.opacity = widget.value.clamp(0, 100) as u8;
            }
            if let Some(widget) = self.control(SLD_SM_RADIUS) {
                self.start_menu.corner_radius = widget.value.clamp(0, 28) as u16;
            }
            self.desktop_changed();
            return;
        }
        if id == SLD_RADIAL_RADIUS || id == SLD_RADIAL_DWELL || id == SLD_RADIAL_GLASS {
            if let Some(widget) = self.control(SLD_RADIAL_GLASS) {
                self.radial.glass_opacity = widget.value.clamp(55, 100) as u8;
            }
            if let Some(widget) = self.control(SLD_RADIAL_RADIUS) {
                self.radial.radius_dip = widget.value.clamp(105, 190) as u16;
            }
            if let Some(widget) = self.control(SLD_RADIAL_DWELL) {
                self.radial.dwell_ms = widget.value.clamp(80, 600) as u16;
            }
            self.set_controls();
            self.radial_pending = true;
            unsafe {
                let _ = SetTimer(Some(self.window), TIMER_DESKTOP_DEBOUNCE, 60, None);
            }
            return;
        }
        if id == SLD_WGT_SCALE {
            let value = self.control(id).map_or(100, |widget| widget.value);
            if let Some(index) = self.selected_widget_index() {
                self.resize_in_place(index, value.clamp(70, 180) as u16);
            }
            return;
        }
        if id == SLD_WGT_OPACITY {
            let value = self.control(id).map_or(85, |widget| widget.value);
            if let Some(idx) = self.selected_widget_index() {
                self.widgets.widgets[idx].opacity_pct = value.clamp(0, 100) as u8;
                self.widgets_changed();
            }
            return;
        }
        if id == LIBRARY_LIST && (notification == LBN_SELCHANGE || notification == LBN_DBLCLK) {
            if let Some(index) = self.selected_library() {
                self.select_library(index, notification == LBN_DBLCLK);
            }
            return;
        }
        if id == PLAYLIST_ITEMS || id == RADIAL_ITEMS_LIST {
            self.enabled();
            return;
        }
        if id == LST_WGT_CATALOG {
            if notification == LBN_DBLCLK {
                self.add_selected_catalog_widget();
            } else {
                self.set_controls();
                self.enabled();
            }
            return;
        }
        if id == LST_WGT_ACTIVE || id == layout::SEARCH_LIST {
            self.set_controls();
            self.enabled();
            return;
        }
        if id == SEARCH_BOX {
            self.refresh_library();
            return;
        }
        if notification == CBN_SELCHANGE {
            let index = self.control(id).map(|widget| widget.selected).unwrap_or(-1);
            match id {
                layout::SEARCH_ENGINE => self.search_engine_picked(index),
                layout::SEARCH_KEEP => self.search_keep_picked(index),
                layout::SEARCH_GAP => self.search_gap_picked(index),
                layout::SEARCH_THEME..=layout::SEARCH_HYPER_TAP | layout::SEARCH_SNOOZE => self.search_tool_picked(id, index),
                OPTIMIZER_PRESET => {
                    self.optimizer_choice = if index == 0 {
                        "efficient"
                    } else if index == 2 {
                        "quality"
                    } else {
                        "balanced"
                    }
                    .into();
                    self.optimization = Json::Null;
                    self.save();
                    self.set(
                        OPTIMIZATION_INFO,
                        "Press Check first to see how big the copy will be.",
                    );
                    self.enabled();
                }
                SORT_COMBO => self.refresh_library(),
                PLAYLIST_COMBO => self.refresh_playlist(),
                PLAYLIST_INTERVAL => {
                    let now = self.selected_playlist().map_or(0, |playlist| playlist.seconds);
                    if let Some(&(seconds, _)) = playlist_paces(now).get(index as usize) {
                        if let Some(playlist) = self.selected_playlist_mut() {
                            playlist.seconds = seconds;
                        }
                        self.save_playlists();
                    }
                }
                PRESET_COMBO => {
                    if (0..4).contains(&index) {
                        self.sync_preset_values();
                        self.set_controls();
                        self.save();
                        if index == 1 {
                            let copy = text(&self.preview, "prepared_path", "");
                            if let Some(prepared) = self.library.find(&copy) {
                                let fps = number(&self.library.entries[prepared], "fps");
                                if fps > 0.0
                                    && fps <= 30.0
                                    && self.library.fresh(&self.library.entries[prepared])
                                {
                                    self.select_library(prepared, false);
                                }
                            }
                        }
                        self.job("settings", false);
                    }
                }
                FULLSCREEN_COMBO | FOCUS_COMBO | COVERED_COMBO | POWER_COMBO => {
                    self.read_controls(true);
                    if let Some(widget) = self.control_mut(PRESET_COMBO) {
                        widget.selected = 4;
                    }
                    self.job("settings", false);
                }
                HOTKEY_SCHEME_COMBO if (0..=3).contains(&index) => {
                    self.apply_hotkey_scheme(index);
                    self.set_controls();
                    self.save();
                    if self.running {
                        self.job("settings", false);
                    }
                }
                AUTO_SWITCH_MODE => {
                    self.settings.behavior.auto_switch_mode = match index {
                        1 => "theme",
                        2 => "schedule",
                        _ => "off",
                    }
                    .into();
                    self.set_controls();
                    self.enabled();
                    self.save();
                    if self.running {
                        self.job("settings", false);
                    }
                }
                AUTO_SWITCH_HOURS if (0..24).contains(&index) => {
                    self.settings.behavior.day_hour = index as u8;
                    self.set_controls();
                    self.save();
                    if self.running {
                        self.job("settings", false);
                    }
                }
                AUTO_SWITCH_NIGHT_HOUR if (0..24).contains(&index) => {
                    self.settings.behavior.night_hour = index as u8;
                    self.set_controls();
                    self.save();
                    if self.running {
                        self.job("settings", false);
                    }
                }
                CMB_RADIAL_ADD_PRESET => {
                    if let Some(&(label, target)) = self.free_presets().get(index.max(0) as usize) {
                        self.add_to_wheel("action", label, target);
                    }
                }
                CMB_RADIAL_ANIM => {
                    self.radial.anim_speed = match index {
                        0 => "instant",
                        2 => "smooth",
                        3 => "cinematic",
                        _ => "snappy",
                    }
                    .into();
                    self.save_radial();
                    self.set_controls();
                    self.job("radial-config", false);
                }
                CMB_HUD_CPU_UNIT => {
                    if let Some(&(u, _)) = CPU_UNITS.get(index as usize) {
                        self.taskbar_hud.cpu_unit = u.into();
                        self.desktop_changed();
                    }
                }
                CMB_HUD_RAM_UNIT => {
                    if let Some(&(u, _)) = RAM_UNITS.get(index as usize) {
                        self.taskbar_hud.ram_unit = u.into();
                        self.desktop_changed();
                    }
                }
                CMB_HUD_GPU_UNIT => {
                    if let Some(&(u, _)) = GPU_UNITS.get(index as usize) {
                        self.taskbar_hud.gpu_unit = u.into();
                        self.desktop_changed();
                    }
                }
                CMB_HUD_NET_UNIT => {
                    if let Some(&(u, _)) = NET_UNITS.get(index as usize) {
                        self.taskbar_hud.net_unit = u.into();
                        self.desktop_changed();
                    }
                }
                CMB_HUD_SSD_UNIT => {
                    if let Some(&(u, _)) = SSD_UNITS.get(index as usize) {
                        self.taskbar_hud.ssd_unit = u.into();
                        self.desktop_changed();
                    }
                }
                CMB_WGT_TEXT_MODE => {
                    if let Some(&(mode, _)) = WIDGET_TEXT_MODES.get(index as usize) {
                        if let Some(idx) = self.selected_widget_index() {
                            self.widgets.widgets[idx].text_mode = mode.into();
                            self.widgets_changed();
                        }
                    }
                }
                CMB_WGT_SNAP if index > 0 => {
                    if let Some(&(preset, _)) = WIDGET_SNAP_PRESETS.get(index as usize) {
                        if let Some(idx) = self.selected_widget_index() {
                            let (wl, wt, ww, wh) = self.primary_work_area_dip();
                            let (sw, sh) = self.widgets.widgets[idx].scaled_size();
                            let (nx, ny) = snap_position(
                                preset,
                                i32::from(sw),
                                i32::from(sh),
                                wl,
                                wt,
                                ww,
                                wh,
                            );
                            self.widgets.widgets[idx].x = nx;
                            self.widgets.widgets[idx].y = ny;
                            self.widgets_changed();
                        }
                    }
                }
                _ => {}
            }
            self.repaint();
            return;
        }
        if notification == BN_CLICKED || notification == 0 {
            if (TAB_WALLPAPER..=TAB_SEARCH).contains(&id) {
                if self.recording_radial_trigger {
                    self.stop_radial_recording(true);
                }
                self.stop_search_recording();
                let other = self.page != id - TAB_WALLPAPER;
                let picture = self.scene.stage.w;
                if other {
                    self.leave();
                }
                self.page = id - TAB_WALLPAPER;
                if self.page == layout::PAGE_SEARCH {
                    self.reload_search();
                }
                self.enabled();
                self.enter();
                if other {
                    self.camera_window = (0.0, 0.0);
                }
                self.place();
                if picture > 0.0 && self.scene.stage.w > 0.0 && picture != self.scene.stage.w {
                    self.motion.jump((0, 0, Part::Enter), 1.0);
                }
                if self.page == layout::PAGE_PREFERENCES && !self.busy {
                    self.job("startup-query", false);
                }
                return;
            }
            if (INSPECTOR_TAB_BASE..INSPECTOR_TAB_BASE + 4).contains(&id) {
                self.inspector_tab = id - INSPECTOR_TAB_BASE;
                self.enter();
                self.place();
                return;
            }
            if (SETTINGS_TAB_BASE..SETTINGS_TAB_BASE + 5).contains(&id) {
                self.settings_tab = id - SETTINGS_TAB_BASE;
                self.enter();
                self.center_scroll[self.page as usize] = 0;
                self.place();
                return;
            }
            if (layout::SEARCH_TAB_BASE..layout::SEARCH_TAB_BASE + 2).contains(&id) {
                self.stop_search_recording();
                self.search_tab = id - layout::SEARCH_TAB_BASE;
                self.enter();
                self.center_scroll[self.page as usize] = 0;
                self.place();
                self.show_search_controls();
                return;
            }
            if (WIDGETS_TAB_BASE..WIDGETS_TAB_BASE + 2).contains(&id) {
                self.widgets_tab = id - WIDGETS_TAB_BASE;
                self.enter();
                self.center_scroll[self.page as usize] = 0;
                self.right_scroll[self.page as usize] = 0;
                self.set_controls();
                self.place();
                return;
            }
            if id == ADJUST_BUTTON {
                self.inspector_tab = if self.inspector_tab == INSPECTOR_CLOSED {
                    INSPECTOR_TAB_DISPLAY
                } else {
                    INSPECTOR_CLOSED
                };
                self.right_scroll[layout::PAGE_WALLPAPER as usize] = 0;
                self.leave();
                self.place();
                return;
            }
            if id == ZOOM_IN_BUTTON || id == ZOOM_OUT_BUTTON {
                self.change_zoom(Some(if id == ZOOM_IN_BUTTON { 1 } else { -1 }));
                return;
            }
            if id == layout::RESET_BUTTON {
                self.reset_section();
                return;
            }
            if self.page == layout::PAGE_WIDGETS && id == DESKTOP_APPLY_BUTTON {
                self.apply_widgets();
                return;
            }
            if self.page == layout::PAGE_WIDGETS && id == DESKTOP_UNDO_BUTTON {
                self.undo_widgets();
                return;
            }
            if id == DESKTOP_APPLY_BUTTON {
                self.apply_desktop();
                return;
            }
            if id == DESKTOP_UNDO_BUTTON {
                self.undo_desktop();
                return;
            }
            if matches!(
                id,
                BTN_DESKTOP_TAB_TB
                    | BTN_DESKTOP_TAB_STATS
                    | BTN_DESKTOP_TAB_SM
                    | DESKTOP_WHEEL_TAB_BUTTON
            ) {
                self.center_scroll[PAGE_DESKTOP as usize] = 0;
                self.right_scroll[PAGE_DESKTOP as usize] = 0;
                self.enter();
                self.desktop_tab = if id == DESKTOP_WHEEL_TAB_BUTTON {
                    DESKTOP_TAB_WHEEL
                } else if id == BTN_DESKTOP_TAB_SM {
                    DESKTOP_TAB_START_MENU
                } else if id == BTN_DESKTOP_TAB_STATS {
                    DESKTOP_TAB_STATS
                } else {
                    DESKTOP_TAB_TASKBAR
                };
                self.place();
                return;
            }
            if id == SPEED_RESET {
                self.settings.rate_milli = 1000;
                if let Some(slider) = self.control_mut(SPEED_SLIDER) {
                    slider.value = 1000;
                }
                self.set_controls();
                self.save();
                self.live_settings();
                self.enabled();
                return;
            }
            if self.product_action(id, notification) {
                return;
            }
        }
        if id == BROWSE {
            self.choose();
        } else if id == APPLY {
            if let Some(blocked) = self.position_blocked_text() {
                let message = format!(
                    "Windows wallpaper is set to 'Span', which blocks per-display wallpapers.\n\nSet the fit to 'Fill' and continue?\n\n{blocked}"
                );
                let title = to_wide("Rutova");
                let message = to_wide(&message);
                let answer = unsafe {
                    MessageBoxW(
                        Some(self.window),
                        PCWSTR(message.as_ptr()),
                        PCWSTR(title.as_ptr()),
                        MB_YESNO | MB_ICONWARNING,
                    )
                };
                if answer == IDYES {
                    self.fix_fit_pending = true;
                }
            }
            self.save();
            self.job("apply", false);
        } else if id == PAUSE_BUTTON {
            self.job(if self.paused_now { "resume" } else { "pause" }, false);
        } else if id == STOP_BUTTON {
            self.job("restore-wallpaper", false);
        } else if id == REMOVE_ITEM {
            if let Some(index) = self.selected_library() {
                let selected = self.library.find(&self.path) == Some(index);
                let own = text(&self.library.entries[index], "path", "");
                self.library.entries.retain(|entry| text(entry, "original_path", "") != own);
                if let Some(index) = self.library.find(&own) {
                    self.library.remove(index);
                }
                if selected {
                    self.path.clear();
                    self.preview = Json::Null;
                    self.preview_bitmap = None;
                    self.thumbnail = None;
                    self.save();
                }
                self.refresh_library();
                self.enabled();
            }
        }
        self.repaint();
    }

    /// Whether the mouse is on the X of a tile in a strip.
    fn on_tile_close(&self, id: i32, row: i32, x: f32, y: f32) -> bool {
        if id != RADIAL_ITEMS_LIST && id != LST_WGT_ACTIVE {
            return false;
        }
        self.control(id).is_some_and(|list| {
            let step = row as f32 - self.list_first(list);
            render::tile_close(strip_tile(self.screen_rect(list), step)).contains(x, y)
        })
    }

    /// Lights up the widget or app under the mouse on the preview.
    fn hover_preview(&mut self, over: i32, x: f32, y: f32) {
        if self.pressed != 0 || self.drag_pane != 0 {
            return;
        }
        let on_widgets = self.page == layout::PAGE_WIDGETS && over == 0;
        let spot = if on_widgets { self.desk_spot(x, y) } else { None };
        let on_wheel = self.page == PAGE_DESKTOP && self.desktop_tab == DESKTOP_TAB_WHEEL;
        let app = if on_wheel && over == 0 {
            let count = self.radial.items.len();
            desktop_preview::wheel_tiles(self.scene.desk, self.radial.radius_dip, count, 1.0)
                .iter()
                .position(|tile| tile.contains(x, y))
        } else {
            None
        };
        if self.desk_hover != spot || self.wheel_hover != app {
            (self.desk_hover, self.wheel_hover) = (spot, app);
            self.repaint_area(self.scene.desk);
        }
    }

    /// The second of two quick clicks.
    fn double_click(&mut self, x: f32, y: f32) {
        let id = self.hit(x, y);
        if self.popup == 0 && !self.update_modal_open && self.picker.is_none() {
            if id == LIBRARY_LIST || id == LST_WGT_CATALOG {
                self.activate(id, LBN_DBLCLK);
                return;
            }
            let on_x = self.hovered_close || matches!(self.desk_hover, Some((_, DeskSpot::Close)));
            if on_x || id == BTN_WGT_REMOVE || id == BTN_RADIAL_ITEM_REMOVE {
                return;
            }
        }
        self.pointer(WM_LBUTTONDOWN, x, y);
    }

    fn pointer(&mut self, message: u32, x: f32, y: f32) {
        if message == WM_LBUTTONDBLCLK {
            self.double_click(x, y);
            return;
        }
        if self.update_modal_open {
            let hit = render::update_modal_hit(x, y, self.scene.width, self.scene.height);
            if message == WM_MOUSEMOVE {
                let hover = hit.max(0);
                if self.update_modal_hover != hover {
                    self.update_modal_hover = hover;
                    self.repaint();
                }
            } else if message == WM_LBUTTONDOWN {
                if hit == -1 {
                    if !self.update_busy() {
                        self.close_update();
                    }
                } else {
                    self.update_modal_pressed = hit;
                }
                self.repaint();
            } else if message == WM_LBUTTONUP {
                let pressed = std::mem::take(&mut self.update_modal_pressed);
                if pressed != 0 && pressed == hit {
                    if pressed == 1 {
                        self.start_update();
                    } else {
                        self.close_update();
                    }
                }
                self.repaint();
            }
            return;
        }
        if self.picker.is_some() {
            self.picker_pointer(message, x, y);
            return;
        }
        if message == WM_MOUSEMOVE {
            if let Some(drag) = self.desk_drag {
                self.drag_on_desk(drag, x, y);
                return;
            }
            if self.popup != 0 && self.popup_rect.contains(x, y) {
                if let Some(widget) = self.control(self.popup) {
                    let item = self.popup_top + ((y - self.popup_rect.y - 4.0) / 34.0) as i32;
                    if item >= 0 && item < widget.items.len() as i32 && item != self.popup_selected
                    {
                        self.popup_selected = item;
                        self.repaint_area(self.popup_rect);
                    }
                }
                return;
            }
            let id = self.hit(x, y);
            self.hover_preview(id, x, y);
            let mut row = -1;
            let mut on_close = false;
            if id == LIBRARY_LIST
                || id == PLAYLIST_ITEMS
                || id == RADIAL_ITEMS_LIST
                || id == LST_WGT_CATALOG
                || id == LST_WGT_ACTIVE
                || id == layout::SEARCH_LIST
            {
                if let Some(widget) = self.control(id) {
                    let rect = self.screen_rect(widget);
                    let candidate = list_entry_at(id, rect, self.list_first(widget), x, y);
                    if candidate >= 0 && candidate < widget.items.len() as i32 {
                        row = candidate;
                        on_close = self.on_tile_close(id, row, x, y);
                    }
                }
            }
            if self.hovered != id || self.hovered_item != row || self.hovered_close != on_close {
                self.hovered_close = on_close;
                self.touch(self.hovered);
                self.hovered = id;
                self.hovered_item = row;
                self.touch(id);
            }
            if self.pressed != 0 {
                if let Some(widget) = self.control(self.pressed).cloned() {
                    if widget.kind == Kind::Slider {
                        let rect = self.screen_rect(&widget);
                        let t = tiles::slider_at(rect, x);
                        let step = if widget.id == SPEED_SLIDER { 10 } else { 1 };
                        let value = if widget.id == SPEED_SLIDER {
                            rutova_core::speed::speed_from_fraction(t as f64)
                        } else {
                            widget.low
                                + ((widget.high - widget.low) as f32 * t / step as f32).round()
                                    as i32
                                    * step
                        };
                        if let Some(slider) = self.control_mut(widget.id) {
                            if slider.value != value {
                                slider.value = value;
                                self.activate(widget.id, 0);
                                self.repaint();
                            }
                        }
                    }
                }
            }
            if self.drag_pane != 0 {
                let viewport = if self.drag_pane == 1 {
                    self.scene.center
                } else {
                    self.scene.right
                };
                let total = if self.drag_pane == 1 {
                    self.scene.center_height
                } else {
                    self.scene.right_height
                };
                let thumb = (24.0f32).max(viewport.h * viewport.h / total);
                let offset = self.drag_offset
                    + (y - self.drag_start) * (total - viewport.h) / (viewport.h - thumb);
                if self.drag_pane == 1 {
                    self.center_scroll[self.page as usize] = offset as i32;
                } else {
                    self.right_scroll[self.page as usize] = offset as i32;
                }
                self.scroll_panes();
                self.scroll_at_once();
            }
            return;
        }
        if message == WM_LBUTTONDOWN {
            self.show_focus = false;
            unsafe {
                let _ = SetFocus(Some(self.window));
            }
            if self.popup != 0 {
                if self.popup_rect.contains(x, y) {
                    let id = self.popup;
                    let item = self.popup_top + ((y - self.popup_rect.y - 4.0) / 34.0) as i32;
                    let count = self
                        .control(id)
                        .map(|widget| widget.items.len() as i32)
                        .unwrap_or(0);
                    self.close_popup();
                    if item >= 0 && item < count {
                        if let Some(widget) = self.control_mut(id) {
                            widget.selected = item;
                        }
                        self.activate(id, CBN_SELCHANGE);
                    }
                    self.repaint();
                    return;
                }
                let open = self.popup;
                self.close_popup();
                if self.hit(x, y) == open {
                    return;
                }
            }
            if self.page == layout::PAGE_WIDGETS && self.hit(x, y) == 0 {
                let typed_in = std::mem::take(&mut self.focused);
                self.edit_commit(typed_in);
                self.pick_on_desk(x, y);
                return;
            }
            if let Some(index) = self.wheel_hover {
                self.pick_in_strip(RADIAL_ITEMS_LIST, index as i32);
                self.repaint();
                return;
            }
            for pane in 1..=2 {
                let viewport = if pane == 1 {
                    self.scene.center
                } else {
                    self.scene.right
                };
                let total = if pane == 1 {
                    self.scene.center_height
                } else {
                    self.scene.right_height
                };
                if total > viewport.h
                    && Rect::new(viewport.right() - 10.0, viewport.y, 10.0, viewport.h)
                        .contains(x, y)
                {
                    self.drag_pane = pane;
                    self.drag_start = y;
                    self.drag_offset = if pane == 1 {
                        self.center_scroll[self.page as usize] as f32
                    } else {
                        self.right_scroll[self.page as usize] as f32
                    };
                    unsafe {
                        SetCapture(self.window);
                    }
                    return;
                }
            }
            let id = self.hit(x, y);
            let Some(widget) = self.control(id).cloned() else {
                return;
            };
            if !widget.enabled {
                return;
            }
            if self.focused != id {
                self.edit_commit(self.focused);
            }
            let focus_changed = self.focused != id;
            self.focused = id;
            if focus_changed {
                self.focus_visible();
                self.notify_accessibility_focus();
            }
            if widget.kind == Kind::Combo {
                self.popup = id;
                self.motion.jump((id, -1, Part::Popup), 0.0);
                self.popup_selected = widget.selected.max(0);
                self.popup_top = (self.popup_selected - 3).max(0);
                self.popup_layout();
                self.repaint();
                return;
            }
            if widget.kind == Kind::List {
                let rect = self.screen_rect(&widget);
                let row = list_entry_at(id, rect, self.list_first(&widget), x, y);
                if row >= 0 && row < widget.items.len() as i32 {
                    if self.on_tile_close(id, row, x, y) {
                        if id == RADIAL_ITEMS_LIST {
                            self.remove_from_wheel(row);
                        } else {
                            self.remove_widget(row as usize);
                        }
                        self.repaint();
                        return;
                    }
                    if let Some(list) = self.control_mut(id) {
                        list.selected = row;
                    }
                    self.activate(id, LBN_SELCHANGE);
                }
                self.repaint();
                return;
            }
            if widget.kind == Kind::Edit {
                if let Some(edit) = self.control_mut(id) {
                    edit.select_all = true;
                }
                self.repaint();
                return;
            }
            self.pressed = id;
            unsafe {
                SetCapture(self.window);
            }
            if widget.kind == Kind::Slider {
                self.pointer(WM_MOUSEMOVE, x, y);
            }
            self.repaint();
            return;
        }
        if message == WM_LBUTTONUP {
            let id = std::mem::take(&mut self.pressed);
            self.drag_pane = 0;
            self.finish_desk_drag();
            unsafe {
                let _ = ReleaseCapture();
            }
            if let Some(widget) = self.control(id).cloned() {
                if widget.enabled && widget.kind == Kind::Button && self.hit(x, y) == id {
                    self.activate(id, BN_CLICKED);
                }
            }
            self.repaint();
        }
    }

    fn key(&mut self, key: u32) {
        self.show_focus = true;
        if self.update_modal_open {
            if key == VK_ESCAPE.0 as u32 {
                self.close_update();
            } else if key == VK_RETURN.0 as u32 {
                self.start_update();
            }
            return;
        }
        if self.picker.is_some() {
            self.picker_key(key);
            return;
        }
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        if ctrl {
            let step = match key {
                0xBB | 0x6B => Some(Some(1)),
                0xBD | 0x6D => Some(Some(-1)),
                0x30 | 0x60 => Some(None),
                _ => None,
            };
            if let Some(step) = step {
                self.change_zoom(step);
                return;
            }
        }
        if key == VK_ESCAPE.0 as u32 {
            if self.popup != 0 {
                self.popup = 0;
                self.repaint();
            } else if self
                .control(self.focused)
                .is_some_and(|widget| widget.kind == Kind::Edit)
            {
                if self.focused == SPEED_VALUE {
                    self.set_controls();
                }
                if let Some(edit) = self.control_mut(self.focused) {
                    edit.select_all = false;
                }
                self.pending_high_surrogate = None;
                self.repaint();
            }
            return;
        }
        if self.popup != 0 {
            let Some(widget) = self.control(self.popup).cloned() else {
                return;
            };
            let len = widget.items.len() as i32;
            if key == VK_UP.0 as u32
                || key == VK_DOWN.0 as u32
                || key == VK_HOME.0 as u32
                || key == VK_END.0 as u32
            {
                self.popup_selected = if key == VK_HOME.0 as u32 {
                    0
                } else if key == VK_END.0 as u32 {
                    len - 1
                } else {
                    (self.popup_selected + if key == VK_UP.0 as u32 { -1 } else { 1 })
                        .clamp(0, (len - 1).max(0))
                };
                if self.popup_selected < self.popup_top {
                    self.popup_top = self.popup_selected;
                }
                if self.popup_selected >= self.popup_top + 8 {
                    self.popup_top = self.popup_selected - 7;
                }
                self.popup_layout();
                self.repaint();
            }
            if key == VK_RETURN.0 as u32 || key == VK_SPACE.0 as u32 {
                let id = self.popup;
                let chosen = self.popup_selected;
                self.popup = 0;
                if let Some(widget) = self.control_mut(id) {
                    widget.selected = chosen;
                }
                self.activate(id, CBN_SELCHANGE);
                self.repaint();
            }
            return;
        }
        if key == VK_TAB.0 as u32 {
            self.edit_commit(self.focused);
            let mut order = Vec::new();
            for placement in &self.scene.controls {
                if let Some(widget) = self.control(placement.id) {
                    if widget.visible && widget.enabled && widget.kind != Kind::Label {
                        order.push(widget.id);
                    }
                }
            }
            if order.is_empty() {
                return;
            }
            let position = order.iter().position(|id| *id == self.focused);
            let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            let next = match position {
                None => 0,
                Some(index) => {
                    (index as i32 + if shift { -1 } else { 1 } + order.len() as i32) as usize
                        % order.len()
                }
            };
            self.focused = order[next];
            self.focus_visible();
            self.repaint();
            self.notify_accessibility_focus();
            return;
        }
        let Some(widget) = self.control(self.focused).cloned() else {
            return;
        };
        if !widget.enabled {
            return;
        }
        if widget.kind == Kind::Edit {
            if ctrl && key == b'A' as u32 {
                if let Some(edit) = self.control_mut(widget.id) {
                    edit.select_all = true;
                }
                self.repaint();
            }
            if ctrl && key == b'C' as u32 {
                set_clipboard_text(self.window, &widget.text);
            }
            if ctrl && key == b'V' as u32 {
                if let Some(raw) = clipboard_text(self.window) {
                    let pasted = clean_pasted_text(&raw, widget.limit);
                    let mut text = widget.text.clone();
                    if widget.select_all {
                        text.clear();
                    }
                    text.push_str(&pasted);
                    if let Some(edit) = self.control_mut(widget.id) {
                        edit.text = text;
                        edit.select_all = false;
                    }
                    if widget.id == SEARCH_BOX {
                        self.refresh_library();
                    }
                    self.repaint();
                }
            }
            if key == VK_RETURN.0 as u32 {
                self.edit_commit(widget.id);
            }
            if key == VK_DELETE.0 as u32 {
                if let Some(edit) = self.control_mut(widget.id) {
                    edit.text.clear();
                }
                if widget.id == SEARCH_BOX {
                    self.refresh_library();
                }
                self.repaint();
            }
            return;
        }
        let (back, forward) = if list_sideways(widget.id) {
            (VK_LEFT.0 as u32, VK_RIGHT.0 as u32)
        } else {
            (VK_UP.0 as u32, VK_DOWN.0 as u32)
        };
        let columns = list_columns(widget.id);
        let step = if key == back {
            -columns
        } else if key == forward {
            columns
        } else if columns > 1 && key == VK_LEFT.0 as u32 {
            -1
        } else {
            i32::from(columns > 1 && key == VK_RIGHT.0 as u32)
        };
        if widget.kind == Kind::List && step != 0 {
            if let Some(list) = self.control_mut(widget.id) {
                let to = if list.selected < 0 { 0 } else { list.selected + step };
                list.selected = to.clamp(0, (list.items.len() as i32 - 1).max(0));
                let rows = list_rows(widget.id, list.rect);
                list.top = list_top(widget.id, list.top, list.selected, list.items.len(), rows);
            }
            self.activate(widget.id, LBN_SELCHANGE);
            self.repaint();
            return;
        }
        if widget.kind == Kind::Slider
            && [
                VK_LEFT.0 as u32,
                VK_RIGHT.0 as u32,
                VK_HOME.0 as u32,
                VK_END.0 as u32,
            ]
            .contains(&key)
        {
            if let Some(slider) = self.control_mut(widget.id) {
                slider.value = if key == VK_HOME.0 as u32 {
                    slider.low
                } else if key == VK_END.0 as u32 {
                    slider.high
                } else {
                    (slider.value
                        + if key == VK_LEFT.0 as u32 { -1 } else { 1 }
                            * if slider.id == SPEED_SLIDER { 10 } else { 1 })
                    .clamp(slider.low, slider.high)
                };
            }
            self.activate(widget.id, 0);
            self.repaint();
            return;
        }
        if key == VK_SPACE.0 as u32
            || key == VK_RETURN.0 as u32
            || (widget.kind == Kind::Combo && key == VK_DOWN.0 as u32)
        {
            if widget.kind == Kind::Combo {
                self.popup = widget.id;
                self.popup_selected = widget.selected.max(0);
                self.popup_top = (self.popup_selected - 3).max(0);
                self.popup_layout();
            } else {
                self.activate(
                    widget.id,
                    if widget.kind == Kind::List {
                        LBN_DBLCLK
                    } else {
                        BN_CLICKED
                    },
                );
            }
            self.repaint();
        }
    }

    fn character(&mut self, unit: u16) {
        if self.picker.is_some() && !self.update_modal_open {
            if unsafe { GetKeyState(VK_CONTROL.0 as i32) } >= 0 {
                if let Some(letter) = decode_char(unit, &mut self.pending_high_surrogate) {
                    self.picker_character(letter);
                }
            }
            return;
        }
        let Some(widget) = self.control(self.focused).cloned() else {
            return;
        };
        if !widget.enabled || !widget.visible || widget.kind != Kind::Edit {
            return;
        }
        if unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0 {
            return;
        }
        let mut text = widget.text.clone();
        if unit == 0x8 {
            self.pending_high_surrogate = None;
            if widget.select_all {
                text.clear();
            } else {
                text.pop();
            }
        } else if let Some(ch) = decode_char(unit, &mut self.pending_high_surrogate) {
            if ch < ' ' {
                return;
            }
            if widget.select_all {
                text.clear();
            }
            if utf16_len(&text) + ch.len_utf16() > widget.limit {
                return;
            }
            text.push(ch);
        } else {
            return;
        }
        if let Some(edit) = self.control_mut(widget.id) {
            edit.text = text;
            edit.select_all = false;
        }
        if widget.id == SEARCH_BOX {
            self.refresh_library();
        }
        self.repaint();
    }

    /// Touchpads send many small steps.
    fn wheel_units(&mut self, raw: i32, per_notch: f32) -> i32 {
        let exact = raw as f32 / WHEEL_DELTA as f32 * per_notch;
        if self.wheel_rest * exact < 0.0 {
            self.wheel_rest = 0.0;
        }
        let total = self.wheel_rest + exact;
        self.wheel_rest = total.fract();
        total.trunc() as i32
    }

    fn wheel(&mut self, w: WPARAM, l: LPARAM) {
        if self.update_modal_open {
            return;
        }
        if self.picker.is_some() {
            self.picker_wheel(i32::from(((w.0 >> 16) & 0xFFFF) as u16 as i16));
            return;
        }
        let mut point = POINT {
            x: lo_word(l),
            y: hi_word(l),
        };
        unsafe {
            let _ = ScreenToClient(self.window, &mut point);
        }
        let x = point.x as f32 * 96.0 / self.dpi as f32;
        let y = point.y as f32 * 96.0 / self.dpi as f32;
        let raw = ((w.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
        if self.popup != 0 {
            let delta = self.wheel_units(raw, 1.0);
            self.popup_top -= delta;
            self.popup_layout();
            self.repaint();
            return;
        }
        if unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0 {
            let delta = self.wheel_units(raw, 1.0);
            if delta != 0 {
                self.change_zoom(Some(delta.signum()));
            }
            return;
        }
        let id = self.hit(x, y);
        if let Some(widget) = self.control(id) {
            if widget.kind == Kind::List {
                let (columns, was) = (list_columns(id), widget.top);
                let lines = (widget.items.len() as i32 + columns - 1) / columns;
                let most = (lines - list_rows(id, widget.rect) / columns).max(0) * columns;
                let top = (was - self.wheel_units(raw, 1.0) * columns).clamp(0, most);
                if top == was {
                    return;
                }
                if let Some(list) = self.control_mut(id) {
                    list.top = top;
                }
                if id == LIBRARY_LIST {
                    self.still_dirty = true;
                    self.job("status", false);
                } else if id == LST_WGT_CATALOG || id == LST_WGT_ACTIVE {
                    self.ensure_wgt_previews();
                }
                self.repaint();
                return;
            }
        }
        let right = self.scene.right.contains(x, y);
        if !right && !self.scene.center.contains(x, y) {
            return;
        }
        let step = self.wheel_units(raw, WHEEL_STEP);
        if right {
            self.right_scroll[self.page as usize] -= step;
        } else {
            self.center_scroll[self.page as usize] -= step;
        }
        self.scroll_panes();
    }

    fn focus_visible(&mut self) {
        let Some(widget) = self.control(self.focused).cloned() else {
            return;
        };
        if widget.pane == Pane::Shell {
            return;
        }
        let viewport = self.viewport(widget.pane);
        let scroll = if widget.pane == Pane::Center {
            &mut self.center_scroll[self.page as usize]
        } else {
            &mut self.right_scroll[self.page as usize]
        };
        if widget.rect.y < *scroll as f32 {
            *scroll = widget.rect.y as i32 - 8;
        } else if widget.rect.bottom() > *scroll as f32 + viewport.h {
            *scroll = (widget.rect.bottom() - viewport.h) as i32 + 8;
        }
        self.scroll_panes();
    }

    fn position_blocked_text(&self) -> Option<String> {
        if text(&self.last_status, "blocker", "") == "wallpaper-position" {
            return Some(text(&self.last_status, "blocker_text", ""));
        }
        if let Some(rows) = self.last_status.get("outputs").and_then(Json::as_array) {
            for row in rows {
                if text(row, "blocker", "") == "wallpaper-position" {
                    return Some(text(row, "blocker_text", ""));
                }
            }
        }
        None
    }

    fn open_external(&mut self, url: &str) {
        if !build::safe_link(url) {
            self.selection_error = "Official HTTPS link is not configured".into();
            return;
        }
        let operation = to_wide("open");
        let file = to_wide(url);
        let result = unsafe {
            ShellExecuteW(
                Some(self.window),
                PCWSTR(operation.as_ptr()),
                PCWSTR(file.as_ptr()),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        if result.0 as isize <= 32 {
            self.selection_error = "Open default browser".into();
        }
    }

    fn current_modifiers(&self) -> (bool, bool, bool, bool) {
        unsafe {
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0
                || GetKeyState(VK_LCONTROL.0 as i32) < 0
                || GetKeyState(VK_RCONTROL.0 as i32) < 0;
            let alt = GetKeyState(VK_MENU.0 as i32) < 0
                || GetKeyState(VK_LMENU.0 as i32) < 0
                || GetKeyState(VK_RMENU.0 as i32) < 0;
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0
                || GetKeyState(VK_LSHIFT.0 as i32) < 0
                || GetKeyState(VK_RSHIFT.0 as i32) < 0;
            let win = GetKeyState(VK_LWIN.0 as i32) < 0 || GetKeyState(VK_RWIN.0 as i32) < 0;
            (ctrl, alt, shift, win)
        }
    }

    fn stop_radial_recording(&mut self, notify_runtime: bool) {
        if !self.recording_radial_trigger {
            return;
        }
        self.recording_radial_trigger = false;
        self.set_controls();
        self.repaint();
        if notify_runtime {
            self.job("radial-capture-off", false);
        }
    }

    fn radial_asks(&mut self, prompt: &str) {
        self.radial_prompt = prompt.into();
        self.set_controls();
        self.repaint();
    }

    fn commit_radial_trigger(&mut self, binding: TriggerBinding) {
        self.recording_radial_trigger = false;
        self.radial.hotkey = binding.canonical();
        self.save_radial();
        self.set_controls();
        self.enabled();
        self.repaint();
        self.job("radial-config-commit", false);
    }

    fn handle_radial_record_key(&mut self, vk: u32) {
        if vk == VK_ESCAPE.0 as u32 {
            self.stop_radial_recording(true);
            return;
        }
        let is_modifier_only = [
            VK_SHIFT.0,
            VK_LSHIFT.0,
            VK_RSHIFT.0,
            VK_CONTROL.0,
            VK_LCONTROL.0,
            VK_RCONTROL.0,
            VK_MENU.0,
            VK_LMENU.0,
            VK_RMENU.0,
            VK_LWIN.0,
            VK_RWIN.0,
        ]
        .iter()
        .any(|&m| u32::from(m) == vk);
        if is_modifier_only {
            self.radial_asks("Now press the other key");
            return;
        }
        let (ctrl, alt, shift, win) = self.current_modifiers();
        if let Some(binding) = TriggerBinding::from_vk(ctrl, alt, shift, win, vk) {
            self.commit_radial_trigger(binding);
        } else {
            self.radial_asks("Hold Ctrl, Alt, Shift or Win with it");
        }
    }

    fn handle_radial_record_mouse(&mut self, button: MouseTriggerButton) {
        let (ctrl, alt, shift, win) = self.current_modifiers();
        if let Some(binding) = TriggerBinding::from_mouse(ctrl, alt, shift, win, button) {
            self.commit_radial_trigger(binding);
        } else {
            self.radial_asks("Hold Ctrl, Alt, Shift or Win with it");
        }
    }

    fn product_action(&mut self, id: i32, _notification: u32) -> bool {
        if tiles::is_screen(id) {
            let monitor = self.outputs.get((id - layout::SCREEN_BASE) as usize).map(|m| m.monitor.clone());
            if let Some(monitor) = monitor.filter(|_| self.monitor_mode == "per-monitor") {
                self.switch_output(&monitor);
                self.repaint();
            }
            return true;
        }
        if (layout::SCREEN_MODE_BASE..layout::SCREEN_MODE_BASE + 3).contains(&id) {
            self.monitor_mode = ["per-monitor", "duplicate", "span"][(id - layout::SCREEN_MODE_BASE) as usize].into();
            self.save();
            if self.running {
                self.job("monitor-mode", false);
            }
            self.repaint();
            return true;
        }
        if id == layout::MUSIC_MOVES {
            self.settings.music = !self.settings.music;
            self.set_controls();
            self.save();
            if self.running {
                self.job("live", false);
            }
            self.repaint();
            return true;
        }
        if id == layout::PHOTO_ENHANCE {
            self.settings.enhance = !self.settings.enhance;
            self.set_controls();
            self.save();
            if self.running {
                self.job("live", false);
            }
            self.refresh_photo();
            self.repaint();
            return true;
        }
        if (FIT_FILL..=FIT_STRETCH).contains(&id) || id == FIT_CENTER {
            self.fit = match id {
                FIT_FILL => "fill",
                FIT_FIT => "fit",
                FIT_STRETCH => "stretch",
                _ => "center",
            }
            .into();
            self.save();
            if self.running {
                self.job("fit", false);
            }
            self.refresh_photo();
            self.repaint();
            return true;
        }
        if (FPS_CAP_NATIVE..=FPS_CAP_120).contains(&id) {
            self.settings.fps_cap = match id {
                FPS_CAP_30 => 30,
                FPS_CAP_60 => 60,
                FPS_CAP_120 => 120,
                _ => 0,
            };
            self.save();
            if self.running {
                self.job("settings", false);
            }
            self.repaint();
            return true;
        }
        if (TRANSITION_OFF..=TRANSITION_1000).contains(&id) {
            self.settings.behavior.transition_ms = match id {
                TRANSITION_OFF => 0,
                TRANSITION_300 => 300,
                TRANSITION_1000 => 1000,
                _ => 500,
            };
            self.save();
            if self.running {
                self.job("settings", false);
            }
            self.repaint();
            return true;
        }
        if id == AUDIO_MUTE || id == AUDIO_AUTO_OTHER || id == AUDIO_AUTO_FS {
            match id {
                AUDIO_MUTE => self.settings.audio.muted = !self.settings.audio.muted,
                AUDIO_AUTO_OTHER => {
                    self.settings.audio.auto_mute_other_audio =
                        !self.settings.audio.auto_mute_other_audio;
                }
                _ => {
                    self.settings.audio.auto_mute_fullscreen =
                        !self.settings.audio.auto_mute_fullscreen;
                }
            }
            self.set_controls();
            self.save();
            self.enabled();
            if self.running {
                self.job("live", false);
            }
            return true;
        }
        if (FILTER_ALL..=FILTER_PINNED).contains(&id) {
            self.library_filter = id - FILTER_ALL;
            self.refresh_library();
            self.repaint();
            return true;
        }
        let source_end = WALLPAPER_SOURCE_BASE + WallpaperSources::all.len() as i32;
        if (WALLPAPER_SOURCE_BASE..source_end).contains(&id) {
            if let Some(source) = WallpaperSources::all.get((id - WALLPAPER_SOURCE_BASE) as usize)
            {
                let url = source.url.to_string();
                self.open_external(&url);
            }
            return true;
        }
        if id == UPDATE_CHECK {
            self.set(UPDATE_CHECK, "Checking…");
            self.spawn_update_check(true);
            self.repaint();
            return true;
        }
        if id == UPDATE_BUTTON {
            self.show_update();
            return true;
        }
        if (APP_FOLDER..=COPIES_FOLDER).contains(&id) {
            self.open_own_folder(id);
            return true;
        }
        if id == BTN_RADIAL_OPEN {
            self.save_radial();
            self.job("radial-toggle", false);
            return true;
        }
        if self.press_top_bar(id) {
            return true;
        }
        if id == CHK_TB_ENABLED {
            self.taskbar.enabled = !self.taskbar.enabled;
            self.taskbar.tint_rgb = 0;
            self.taskbar.use_accent_color = false;
            self.taskbar.start_menu_style = "same".into();
            self.desktop_changed();
            return true;
        }
        if id == CHK_TB_SECONDS || id == CHK_TB_MIDDLE {
            if id == CHK_TB_SECONDS {
                self.taskbar.clock_seconds = !self.taskbar.clock_seconds;
            } else {
                self.taskbar.middle_click_close = !self.taskbar.middle_click_close;
                if self.taskbar.middle_click_close {
                    self.show_for_a_moment(Peek::Close);
                }
            }
            self.desktop_changed();
            return true;
        }
        if id == BTN_TB_RESTORE {
            self.taskbar = TaskbarSettings {
                enabled: false,
                ..TaskbarSettings::default()
            };
            self.top_bar = TopBarSettings::default();
            self.desktop_changed();
            return true;
        }
        if (BTN_TB_STYLE_BASE..BTN_TB_STYLE_BASE + UI_TASKBAR_STYLES.len() as i32).contains(&id) {
            let idx = (id - BTN_TB_STYLE_BASE) as usize;
            if let Some(&(style_id, _)) = UI_TASKBAR_STYLES.get(idx) {
                if taskbar_is_custom(&self.taskbar) {
                    self.own_taskbar = Some((self.taskbar.opacity, self.taskbar.corner_radius));
                }
                self.taskbar.style = style_id.into();
                self.taskbar.opacity = 0;
                self.taskbar.corner_radius = 0;
                self.taskbar.tint_rgb = 0;
                self.taskbar.use_accent_color = false;
                self.taskbar.start_menu_style = "same".into();
                self.desktop_changed();
            }
            return true;
        }
        if id == TASKBAR_CUSTOM {
            if !taskbar_is_custom(&self.taskbar) {
                (self.taskbar.opacity, self.taskbar.corner_radius) =
                    self.own_taskbar.unwrap_or((30, 0));
                self.desktop_changed();
            }
            return true;
        }
        if id == START_CUSTOM {
            if !start_is_custom(&self.start_menu) {
                let corners = StartMenuSettings::default().corner_radius;
                (self.start_menu.opacity, self.start_menu.corner_radius) =
                    self.own_start.unwrap_or((30, corners));
                self.desktop_changed();
            }
            return true;
        }
        if matches!(id, CHK_TB_FLOATING | CHK_TB_HIDE_BORDER | CHK_TB_MAXIMIZED) {
            self.taskbar.tint_rgb = 0;
            self.taskbar.use_accent_color = false;
            self.taskbar.start_menu_style = "same".into();
            match id {
                CHK_TB_FLOATING => self.taskbar.floating = !self.taskbar.floating,
                CHK_TB_HIDE_BORDER => self.taskbar.hide_border = !self.taskbar.hide_border,
                CHK_TB_MAXIMIZED => {
                    self.taskbar.maximized_style = if self.taskbar.maximized_style == "same" {
                        "opaque".into()
                    } else {
                        "same".into()
                    };
                    if self.taskbar.maximized_style != "same" {
                        self.show_for_a_moment(Peek::Solid);
                    }
                }
                _ => {}
            }
            self.desktop_changed();
            return true;
        }
        if id == CHK_SM_ENABLED {
            self.start_menu.enabled = !self.start_menu.enabled;
            self.desktop_changed();
            return true;
        }
        if id == BTN_SM_RESTORE {
            self.start_menu = StartMenuSettings {
                enabled: false,
                ..StartMenuSettings::default()
            };
            self.desktop_changed();
            return true;
        }
        if (BTN_SM_STYLE_BASE..BTN_SM_STYLE_BASE + START_MENU_THEMES.len() as i32).contains(&id) {
            let idx = (id - BTN_SM_STYLE_BASE) as usize;
            if let Some(&(style_id, _)) = START_MENU_THEMES.get(idx) {
                if start_is_custom(&self.start_menu) {
                    self.own_start = Some((self.start_menu.opacity, self.start_menu.corner_radius));
                }
                self.start_menu.style = style_id.into();
                self.start_menu.opacity = 0;
                self.start_menu.corner_radius = StartMenuSettings::default().corner_radius;
                self.desktop_changed();
            }
            return true;
        }
        if (BTN_SM_SIZE_BASE..BTN_SM_SIZE_BASE + START_MENU_SIZES.len() as i32).contains(&id) {
            let idx = (id - BTN_SM_SIZE_BASE) as usize;
            if let Some(&(size_id, _)) = START_MENU_SIZES.get(idx) {
                self.start_menu.size = size_id.into();
                self.desktop_changed();
            }
            return true;
        }
        if matches!(
            id,
            CHK_SM_HIDE_REC | CHK_SM_HIDE_ALL | CHK_SM_HIDE_SEARCH | CHK_SM_HIDE_FOOTER
        ) {
            match id {
                CHK_SM_HIDE_REC => {
                    self.start_menu.hide_recommended = !self.start_menu.hide_recommended;
                }
                CHK_SM_HIDE_ALL => {
                    self.start_menu.hide_all_apps = !self.start_menu.hide_all_apps;
                }
                CHK_SM_HIDE_SEARCH => {
                    self.start_menu.hide_search = !self.start_menu.hide_search;
                }
                CHK_SM_HIDE_FOOTER => {
                    self.start_menu.hide_footer = !self.start_menu.hide_footer;
                }
                _ => {}
            }
            self.desktop_changed();
            return true;
        }
        if id == CHK_HUD_ENABLED {
            self.taskbar_hud.enabled = !self.taskbar_hud.enabled;
            self.desktop_changed();
            return true;
        }
        if id == BTN_HUD_RESET {
            self.taskbar_hud = TaskbarHudSettings::default();
            self.desktop_changed();
            return true;
        }
        if matches!(
            id,
            CHK_HUD_CPU
                | CHK_HUD_RAM
                | CHK_HUD_GPU
                | CHK_HUD_NET
                | CHK_HUD_SSD
                | CHK_HUD_COMPACT
                | CHK_HUD_AVOID_WIDGETS
        ) {
            match id {
                CHK_HUD_CPU => self.taskbar_hud.show_cpu = !self.taskbar_hud.show_cpu,
                CHK_HUD_RAM => self.taskbar_hud.show_ram = !self.taskbar_hud.show_ram,
                CHK_HUD_GPU => self.taskbar_hud.show_gpu = !self.taskbar_hud.show_gpu,
                CHK_HUD_NET => self.taskbar_hud.show_net = !self.taskbar_hud.show_net,
                CHK_HUD_SSD => self.taskbar_hud.show_ssd = !self.taskbar_hud.show_ssd,
                CHK_HUD_COMPACT => self.taskbar_hud.compact = !self.taskbar_hud.compact,
                CHK_HUD_AVOID_WIDGETS => {
                    self.taskbar_hud.avoid_widgets = !self.taskbar_hud.avoid_widgets;
                }
                _ => {}
            }
            self.desktop_changed();
            return true;
        }
        if (BTN_HUD_RATE_BASE..BTN_HUD_RATE_BASE + REFRESH_RATES.len() as i32).contains(&id) {
            let idx = (id - BTN_HUD_RATE_BASE) as usize;
            if let Some(&(ms, _)) = REFRESH_RATES.get(idx) {
                self.taskbar_hud.refresh_ms = ms;
                self.desktop_changed();
            }
            return true;
        }
        if self.search_action(id) {
            return true;
        }
        if id == BTN_RADIAL_TRIGGER || id == BTN_RADIAL_CHANGE {
            if self.recording_radial_trigger {
                self.stop_radial_recording(true);
            } else {
                self.recording_radial_trigger = true;
                self.radial_asks("Press a key or mouse button");
                unsafe {
                    let _ = SetFocus(Some(self.window));
                }
                self.job("radial-capture-on", false);
            }
            return true;
        }
        if matches!(
            id,
            CHK_RADIAL_ENABLED
                | CHK_RADIAL_FLICK
                | CHK_RADIAL_FLOATING_BTN
                | CHK_RADIAL_HIDE_OVERLAP
                | CHK_RADIAL_HIDE_FULLSCREEN
        ) {
            match id {
                CHK_RADIAL_ENABLED => self.radial.enabled = !self.radial.enabled,
                CHK_RADIAL_FLICK => self.radial.outer_flick_launch = !self.radial.outer_flick_launch,
                CHK_RADIAL_FLOATING_BTN => self.radial.floating_button = !self.radial.floating_button,
                CHK_RADIAL_HIDE_OVERLAP => self.radial.hide_on_overlap = !self.radial.hide_on_overlap,
                CHK_RADIAL_HIDE_FULLSCREEN => {
                    self.radial.hide_in_fullscreen = !self.radial.hide_in_fullscreen
                }
                _ => {}
            }
            self.save_radial();
            self.set_controls();
            self.enabled();
            self.job("radial-config", false);
            return true;
        }
        if (BTN_RADIAL_MODE_BASE..BTN_RADIAL_MODE_BASE + 3).contains(&id) {
            self.radial.launch_mode = match id - BTN_RADIAL_MODE_BASE {
                1 => "hover-dwell",
                2 => "click",
                _ => "hover-instant",
            }
            .into();
            self.save_radial();
            self.set_controls();
            self.enabled();
            self.job("radial-config", false);
            return true;
        }
        if id == BTN_RADIAL_ADD_APP {
            self.open_picker(app_picker::Purpose::Wheel);
            return true;
        }
        if id == BTN_RADIAL_ADD_FOLDER {
            if let Some(path) = self.choose_radial_folder() {
                let name = Path::new(&path).file_name().and_then(|s| s.to_str()).unwrap_or("Folder");
                self.add_to_wheel("folder", name, &path);
            }
            return true;
        }
        if id == BTN_RADIAL_ITEM_UP {
            let sel = self.control(RADIAL_ITEMS_LIST).map(|w| w.selected).unwrap_or(-1);
            if sel > 0 && (sel as usize) < self.radial.items.len() {
                let idx = sel as usize;
                self.radial.items.swap(idx - 1, idx);
                if let Some(w) = self.control_mut(RADIAL_ITEMS_LIST) {
                    w.selected = (idx - 1) as i32;
                }
                self.save_radial();
                self.set_controls();
                self.enabled();
                self.job("radial-config", false);
            }
            return true;
        }
        if id == BTN_RADIAL_ITEM_REMOVE {
            let sel = self.control(RADIAL_ITEMS_LIST).map(|w| w.selected).unwrap_or(-1);
            self.remove_from_wheel(sel);
            return true;
        }
        if id == BTN_RADIAL_RESET {
            self.radial = RadialSettings { enabled: self.radial.enabled, ..RadialSettings::default() };
            let _ = fileio::remove_file(&self.directory.join(rutova_win::radial::SPOT_FILE));
            let next_sel = if self.radial.items.is_empty() { -1 } else { 0 };
            if let Some(w) = self.control_mut(RADIAL_ITEMS_LIST) {
                w.selected = next_sel;
            }
            self.save_radial();
            self.set_controls();
            self.enabled();
            self.job("radial-config", false);
            return true;
        }
        if id == CHK_WGT_ENABLED {
            self.widgets.enabled = !self.widgets.enabled;
            self.widgets_changed();
            return true;
        }
        if id == BTN_WGT_LOCK_ALL {
            let lock = !all_locked(&self.widgets);
            lock_all(&mut self.widgets, lock);
            self.apply_locks();
            return true;
        }
        if id == BTN_WGT_CAT_ALL {
            self.wgt_category_filter = -1;
            if let Some(w) = self.control_mut(LST_WGT_CATALOG) {
                w.selected = -1;
                w.top = 0;
            }
            self.set_controls();
            self.enabled();
            return true;
        }
        if let Some(idx) = (0..WGT_CATEGORIES.len() as i32).find(|&index| category_button(index) == id) {
            self.wgt_category_filter = if self.wgt_category_filter == idx { -1 } else { idx };
            if let Some(w) = self.control_mut(LST_WGT_CATALOG) {
                w.selected = -1;
                w.top = 0;
            }
            self.set_controls();
            self.enabled();
            return true;
        }
        if id == BTN_WGT_ADD {
            self.add_selected_catalog_widget();
            return true;
        }
        if id == BTN_WGT_STARTER {
            let (wl, wt, ww, wh) = self.primary_work_area_dip();
            let mut pack = WidgetsSettings::starter_pack(ww, wh);
            pack.widgets.iter_mut().for_each(rutova_win::widgets::follow_windows_clock);
            for w in &mut pack.widgets {
                w.x += wl;
                w.y += wt;
            }
            self.widgets = pack;
            self.wgt_loaded_uid.clear();
            if let Some(w) = self.control_mut(LST_WGT_ACTIVE) {
                w.selected = 0;
                w.top = 0;
            }
            self.widgets_changed();
            return true;
        }
        if id == BTN_WGT_TOGGLE_VIS {
            if let Some(idx) = self.selected_widget_index() {
                self.widgets.widgets[idx].enabled = !self.widgets.widgets[idx].enabled;
                self.widgets_changed();
            }
            return true;
        }
        if id == BTN_WGT_REMOVE {
            if let Some(idx) = self.selected_widget_index() {
                self.remove_widget(idx);
            }
            return true;
        }
        if id == BTN_WGT_CLEAR_ALL {
            self.widgets.widgets.clear();
            self.widgets.enabled = false;
            self.wgt_loaded_uid.clear();
            if let Some(w) = self.control_mut(LST_WGT_ACTIVE) {
                w.selected = -1;
                w.top = 0;
            }
            self.widgets_changed();
            return true;
        }
        if id == CHK_WGT_LOCK_ONE {
            if let Some(idx) = self.selected_widget_index() {
                turn_lock(&mut self.widgets, idx);
                self.apply_locks();
            }
            return true;
        }
        if (BTN_WGT_SURF_BASE..BTN_WGT_SURF_BASE + WGT_UI_SURFACES.len() as i32).contains(&id) {
            let sidx = (id - BTN_WGT_SURF_BASE) as usize;
            if let Some(idx) = self.selected_widget_index() {
                if let Some(&(surface_id, _)) = surfaces_of(&self.widgets.widgets[idx].kind).get(sidx) {
                    let w = &mut self.widgets.widgets[idx];
                    let custom = widget_is_custom(w);
                    w.surface = surface_id.into();
                    if custom {
                        self.own_widgets.insert(w.uid.clone(), w.opacity_pct);
                    }
                    w.opacity_pct = default_opacity(&w.kind, surface_id);
                    self.widgets_changed();
                }
            }
            return true;
        }
        if (BTN_WGT_ACCENT_BASE..BTN_WGT_ACCENT_BASE + WIDGET_ACCENT_PRESETS.len() as i32)
            .contains(&id)
        {
            let aidx = (id - BTN_WGT_ACCENT_BASE) as usize;
            if let Some(&(_, rgb)) = WIDGET_ACCENT_PRESETS.get(aidx) {
                if let Some(idx) = self.selected_widget_index() {
                    self.widgets.widgets[idx].accent_rgb = rgb;
                    self.widgets_changed();
                }
            }
            return true;
        }
        if id == WIDGET_CUSTOM {
            if let Some(idx) = self.selected_widget_index() {
                let w = &mut self.widgets.widgets[idx];
                if !widget_is_custom(w) {
                    let first = if w.opacity_pct == 0 { 40 } else { 50 };
                    w.opacity_pct = self.own_widgets.get(&w.uid).copied().unwrap_or(first);
                    self.widgets_changed();
                }
            }
            return true;
        }
        if (WIDGET_CHOICE_BASE..WIDGET_CHOICE_BASE + WIDGET_CHOICES).contains(&id) {
            if let Some(idx) = self.selected_widget_index() {
                let choices = param_choices(&self.widgets.widgets[idx].kind);
                if let Some(choice) = choices.get((id - WIDGET_CHOICE_BASE) as usize) {
                    self.widgets.widgets[idx].param = choice.0.into();
                    self.wgt_loaded_uid.clear();
                    self.widgets_changed();
                }
            }
            return true;
        }
        if id == BTN_WGT_PARAM_BROWSE {
            if let Some(idx) = self.selected_widget_index() {
                let kind = self.widgets.widgets[idx].kind.clone();
                if kind == "app_dock" {
                    let uid = self.widgets.widgets[idx].uid.clone();
                    self.open_picker(app_picker::Purpose::Dock(uid));
                    return true;
                }
                let picked = if picks_picture(&kind) { self.choose_widget_image() } else { None };
                if let Some(path) = picked {
                    if let Some(w) = self.widgets.widgets.get_mut(idx) {
                        w.param = path;
                        self.wgt_loaded_uid.clear();
                        self.widgets_changed();
                    }
                }
            }
            return true;
        }
        if id == BTN_WGT_PARAM_RESET {
            if let Some(idx) = self.selected_widget_index() {
                let default_param = find_catalog(&self.widgets.widgets[idx].kind)
                    .map(|e| e.default_param)
                    .unwrap_or("");
                self.widgets.widgets[idx].param = default_param.into();
                self.wgt_loaded_uid.clear();
                self.widgets_changed();
            }
            return true;
        }
        if id == HOTKEYS_TOGGLE {
            self.settings.behavior.hotkeys = !self.settings.behavior.hotkeys;
            self.set_controls();
            self.enabled();
            self.save();
            if self.running {
                self.job("settings", false);
            }
            self.repaint();
            return true;
        }
        if id == PAUSE_APPS_SAVE {
            self.commit_pause_apps();
            return true;
        }
        if id == PAUSE_APPS_CYCLE {
            self.commit_pause_apps();
            self.open_picker(app_picker::Purpose::Pause);
            return true;
        }
        if id == SET_DAY_WALLPAPER || id == SET_NIGHT_WALLPAPER {
            if self.path.is_empty() || !Path::new(&self.path).is_file() {
                self.selection_error = "Select a wallpaper from the library first.".into();
                self.repaint();
                return true;
            }
            let mut poster = text(&self.preview, "poster", "");
            if poster.is_empty() {
                poster = self
                    .selected_library()
                    .map(|idx| text(&self.library.entries[idx], "poster", ""))
                    .unwrap_or_default();
            }
            if poster.is_empty() && rutova_core::config::infer_media_kind(&self.path) != "video" {
                poster = self.path.clone();
            }
            if id == SET_DAY_WALLPAPER {
                self.settings.behavior.day_path = self.path.clone();
                self.settings.behavior.day_poster = poster;
            } else {
                self.settings.behavior.night_path = self.path.clone();
                self.settings.behavior.night_poster = poster;
            }
            self.set_controls();
            self.enabled();
            self.save();
            if self.running {
                self.job("settings", false);
            }
            self.repaint();
            return true;
        }
        if id == CLEAR_DAY_WALLPAPER || id == CLEAR_NIGHT_WALLPAPER {
            if id == CLEAR_DAY_WALLPAPER {
                self.settings.behavior.day_path.clear();
                self.settings.behavior.day_poster.clear();
            } else {
                self.settings.behavior.night_path.clear();
                self.settings.behavior.night_poster.clear();
            }
            self.set_controls();
            self.enabled();
            self.save();
            if self.running {
                self.job("settings", false);
            }
            self.repaint();
            return true;
        }
        if id == REFRESH_STATUS {
            self.job("status", true);
            return true;
        }
        if id == STARTUP_BUTTON {
            let target = !self.startup_enabled;
            self.pending_startup_target = Some(target);
            self.job("startup-toggle", false);
            return true;
        }
        if id == FAVORITE_BUTTON || id == PIN_BUTTON {
            if let Some(index) = self.selected_library() {
                let key = if id == FAVORITE_BUTTON {
                    "favorite"
                } else {
                    "pinned"
                };
                let value = flag(&self.library.entries[index], key);
                self.library.entries[index].set(key, !value);
                let _ = self.library.save();
                self.refresh_library();
            }
            return true;
        }
        if id == LIBRARY_UP || id == LIBRARY_DOWN {
            if let Some(index) = self.selected_library() {
                let target = index as i32 + if id == LIBRARY_UP { -1 } else { 1 };
                if target >= 0 && (target as usize) < self.library.entries.len() {
                    self.library.entries.swap(index, target as usize);
                    if let Some(widget) = self.control_mut(SORT_COMBO) {
                        widget.selected = 0;
                    }
                    let _ = self.library.save();
                    self.refresh_library();
                }
            }
            return true;
        }
        if id == PLAYLIST_CREATE {
            if self.playlists.len() >= 16 {
                self.selection_error = "Maximum 16 playlists".into();
                return true;
            }
            let name = self
                .control(PLAYLIST_NAME)
                .map(|widget| widget.text.clone())
                .unwrap_or_default();
            let mut playlist = Playlist::default();
            playlist.id = guid_string();
            playlist.name = if name.is_empty() {
                "New playlist".into()
            } else {
                name
            };
            playlist.looped = true;
            self.playlists.push(playlist.clone());
            self.save_playlists();
            self.refresh_playlists(&playlist.id);
            return true;
        }
        if (PLAYLIST_RENAME..=PLAYLIST_NEXT).contains(&id) {
            let chosen = self.selected_playlist().map(|playlist| playlist.id.clone());
            let Some(chosen_id) = chosen else {
                self.selection_error = "Create or select a playlist first".into();
                return true;
            };
            match id {
                PLAYLIST_RENAME => {
                    let name = self
                        .control(PLAYLIST_NAME)
                        .map(|widget| widget.text.clone())
                        .unwrap_or_default();
                    if name.is_empty() {
                        self.selection_error = "Playlist name is required".into();
                    } else if let Some(playlist) = self.selected_playlist_mut() {
                        playlist.name = name;
                    }
                }
                PLAYLIST_DELETE => {
                    self.playlists.retain(|playlist| playlist.id != chosen_id);
                }
                PLAYLIST_ADD => {
                    if let Some(index) = self.selected_library() {
                        let source = text(&self.library.entries[index], "path", "");
                        if let Some(playlist) = self.selected_playlist_mut() {
                            if playlist.items.len() >= 64 {
                                self.selection_error = "Playlist has 64 items".into();
                            } else if !playlist.items.contains(&source) {
                                playlist.items.push(source);
                            }
                        }
                    }
                }
                PLAYLIST_REMOVE | PLAYLIST_UP | PLAYLIST_DOWN => {
                    let selected = self
                        .control(PLAYLIST_ITEMS)
                        .map(|widget| widget.selected)
                        .unwrap_or(-1);
                    if selected >= 0 {
                        if let Some(playlist) = self.selected_playlist_mut() {
                            let selected = selected as usize;
                            if selected < playlist.items.len() {
                                if id == PLAYLIST_REMOVE {
                                    playlist.items.remove(selected);
                                } else {
                                    let target =
                                        selected as i32 + if id == PLAYLIST_UP { -1 } else { 1 };
                                    if target >= 0 && (target as usize) < playlist.items.len() {
                                        playlist.items.swap(selected, target as usize);
                                    }
                                }
                            }
                        }
                    }
                }
                PLAYLIST_SHUFFLE => {
                    if let Some(playlist) = self.selected_playlist_mut() {
                        playlist.shuffle = !playlist.shuffle;
                    }
                }
                PLAYLIST_LOOP => {
                    if let Some(playlist) = self.selected_playlist_mut() {
                        playlist.looped = !playlist.looped;
                    }
                }
                PLAYLIST_START | PLAYLIST_PREVIOUS | PLAYLIST_NEXT => {
                    self.save_playlists();
                    if id == PLAYLIST_START {
                        if let Some(playlist) = self.selected_playlist().cloned() {
                            if playlist.items.is_empty() {
                                self.selection_error = "Add wallpapers to this playlist".into();
                            } else if self.running {
                                self.job("playlist", false);
                            } else if let Some(index) = self.library.find(&playlist.items[0]) {
                                self.select_library(index, false);
                                self.job("apply-playlist", false);
                            } else {
                                self.selection_error =
                                    "Playlist item is missing from the library".into();
                            }
                        }
                    } else {
                        self.job(
                            if id == PLAYLIST_PREVIOUS {
                                "previous"
                            } else {
                                "next"
                            },
                            false,
                        );
                    }
                    return true;
                }
                _ => {}
            }
            self.save_playlists();
            self.refresh_playlists(&chosen_id);
            return true;
        }
        let optimizer = self.optimizer_state();
        if id == CANCEL_CONVERSION {
            if optimizer.cancel {
                self.cancel.store(true, Ordering::Relaxed);
                self.set(OPTIMIZATION_INFO, "Stopping…");
            }
            return true;
        }
        if id == RELINK_SOURCE {
            if optimizer.relink && optimizer.original >= 0 {
                let index = optimizer.original as usize;
                self.relinking = text(&self.library.entries[index], "path", "");
                self.relink_selection = self.path.clone();
                self.choose();
            }
            return true;
        }
        if id == PLAY_ORIGINAL || id == PLAY_PREPARED {
            let target = if id == PLAY_ORIGINAL {
                optimizer.play_original.then_some(optimizer.original)
            } else {
                optimizer.play_prepared.then_some(optimizer.prepared)
            };
            if let Some(target) = target.filter(|index| *index >= 0) {
                if id == PLAY_ORIGINAL {
                    self.skip_auto_optimize = true;
                }
                self.select_library(target as usize, true);
            }
            return true;
        }
        if id == REMOVE_PREPARED {
            if !optimizer.remove || optimizer.original < 0 {
                return true;
            }
            let index = optimizer.original as usize;
            let copy = text(&self.library.entries[index], "prepared_path", "");
            let prepared_root = std::fs::canonicalize(self.directory.join("Prepared")).ok();
            let target = std::fs::canonicalize(&copy).ok();
            if let (Some(prepared), Some(target)) = (prepared_root, target) {
                if target.parent() == Some(prepared.as_path()) {
                    let _ = std::fs::remove_file(&target);
                    if let Some(entry) = self.library.find(&copy) {
                        self.library.remove(entry);
                    }
                    let own = self.library.own_path(&self.path);
                    if let Some(index) = self.library.find(&own) {
                        self.library.entries[index].set("prepared_path", "");
                        self.library.entries[index].set("prepared_revision", "");
                        let _ = self.library.save();
                    }
                    self.refresh_library();
                    self.set(
                        OPTIMIZATION_INFO,
                        "The lighter copy is deleted. Your own file is still there.",
                    );
                }
            }
            return true;
        }
        if id == OPTIMIZE_BUTTON {
            if optimizer.analyze {
                let original = text(&self.preview, "original_path", "");
                if !original.is_empty() {
                    if let Some(index) = self.library.find(&original) {
                        self.select_library(index, false);
                    }
                }
                self.job("analyze", false);
            }
            return true;
        }
        if id == CONVERT_BUTTON {
            if optimizer.convert {
                self.job("convert", false);
            }
            return true;
        }
        false
    }

    /// Built-in tools that are not on the wheel yet, as name and target.
    fn free_presets(&self) -> Vec<(&'static str, &'static str)> {
        [
            ("This PC", "action:thispc"),
            ("Browser", "action:browser"),
            ("Files", "action:explorer"),
            ("Settings", "action:settings"),
            ("Terminal", "action:terminal"),
            ("Calculator", "action:calc"),
            ("Notepad", "action:notepad"),
            ("Task Manager", "action:taskmgr"),
            ("Drive D", "action:drive_d"),
            ("Rutova", "action:litewall"),
        ]
        .into_iter()
        .filter(|preset| {
            !self.radial.items.iter().any(|item| item.target.eq_ignore_ascii_case(preset.1))
        })
        .collect()
    }

    fn wheel_changed(&mut self) {
        self.save_radial();
        self.set_controls();
        self.enabled();
        self.job("radial-config", false);
    }

    fn add_to_wheel(&mut self, kind: &str, label: &str, target: &str) {
        if self.radial.items.len() >= MAX_RADIAL_ITEMS
            || radial::validate_radial_target(kind, target).is_err()
        {
            return;
        }
        let label = radial::clean_label(label);
        let id = (1..)
            .map(|number| format!("{kind}-{number}"))
            .find(|id| !self.radial.items.iter().any(|item| &item.id == id))
            .unwrap_or_default();
        self.radial.items.push(RadialItem::new(&id, &label, target, "", kind));
        let last = self.radial.items.len() as i32 - 1;
        self.wheel_changed();
        self.pick_in_strip(RADIAL_ITEMS_LIST, last);
    }

    fn remove_from_wheel(&mut self, index: i32) {
        if index < 0 || index as usize >= self.radial.items.len() {
            return;
        }
        let picked = self.control(RADIAL_ITEMS_LIST).map_or(-1, |list| list.selected);
        self.radial.items.remove(index as usize);
        self.wheel_hover = None;
        self.wheel_changed();
        let left = self.radial.items.len() as i32;
        self.pick_in_strip(RADIAL_ITEMS_LIST, after_removal(picked, index, left));
    }

    fn remove_widget(&mut self, index: usize) {
        if index >= self.widgets.widgets.len() {
            return;
        }
        self.widgets.widgets.remove(index);
        self.wgt_loaded_uid.clear();
        self.desk_hover = None;
        let left = self.widgets.widgets.len() as i32;
        if let Some(list) = self.control_mut(LST_WGT_ACTIVE) {
            list.selected = after_removal(list.selected, index as i32, left);
        }
        self.widgets_changed();
    }

    /// Picks an entry of a strip and brings it into view.
    fn pick_in_strip(&mut self, id: i32, index: i32) {
        if let Some(list) = self.control_mut(id) {
            list.selected = index;
            list.top = list_top(id, list.top, index, list.items.len(), list_rows(id, list.rect));
        }
        self.enabled();
    }

    fn add_selected_catalog_widget(&mut self) {
        if self.widgets.widgets.len() >= MAX_WIDGETS {
            return;
        }
        let cat_sel = self
            .control(LST_WGT_CATALOG)
            .map(|w| w.selected)
            .unwrap_or(-1);
        if cat_sel < 0 {
            return;
        }
        let Some(&entry_idx) = self.wgt_catalog_view.get(cat_sel as usize) else {
            return;
        };
        let Some(entry) = WIDGET_CATALOG.get(entry_idx) else {
            return;
        };
        let uid = self.widgets.next_uid(entry.slug);
        let (wl, wt, ww, wh) = self.primary_work_area_dip();
        let (sx, sy) = self.widgets.suggest_position(
            i32::from(entry.default_w),
            i32::from(entry.default_h),
            ww,
            wh,
        );
        self.widgets
            .widgets
            .push(rutova_win::widgets::new_widget(entry, uid, wl + sx, wt + sy));
        self.widgets.enabled = true;
        self.wgt_loaded_uid.clear();
        let next_sel = self.widgets.widgets.len() as i32 - 1;
        if let Some(w) = self.control_mut(LST_WGT_ACTIVE) {
            w.selected = next_sel;
        }
        self.widgets_changed();
    }

    /// Shortcuts lead to their program when `follow` is set.
    fn choose_radial_app(&self, follow: bool) -> Option<String> {
        let mut buffer = vec![0u16; 1024];
        let filter: Vec<u16> =
            "Applications & Shortcuts\0*.exe;*.lnk;*.bat;*.cmd\0All files\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title = to_wide("Choose an app or shortcut");
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.window,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buffer.as_mut_ptr()),
            nMaxFile: buffer.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NODEREFERENCELINKS | OFN_EXPLORER,
            ..Default::default()
        };
        if follow {
            dialog.Flags &= !OFN_NODEREFERENCELINKS;
        }
        if !unsafe { GetOpenFileNameW(&mut dialog) }.as_bool() {
            return None;
        }
        let end = buffer.iter().position(|u| *u == 0).unwrap_or(0);
        let path = String::from_utf16_lossy(&buffer[..end]);
        (!path.is_empty()).then_some(path)
    }

    fn choose_radial_folder(&self) -> Option<String> {
        self.choose_folder("Choose a folder for the app wheel")
    }

    fn choose_folder(&self, title: &str) -> Option<String> {
        unsafe {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let opts = dialog.GetOptions().ok()?;
            dialog
                .SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
                .ok()?;
            let title = to_wide(title);
            let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));
            if dialog.Show(Some(self.window)).is_err() {
                return None;
            }
            let item = dialog.GetResult().ok()?;
            let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let mut len = 0usize;
            while *pwstr.0.add(len) != 0 {
                len += 1;
            }
            let path = String::from_utf16_lossy(std::slice::from_raw_parts(pwstr.0, len));
            CoTaskMemFree(Some(pwstr.0 as *const core::ffi::c_void));
            (!path.is_empty()).then_some(path)
        }
    }

    fn save_playlists(&mut self) {
        self.edit_commit(PLAYLIST_NAME);
        let mut array = Json::array();
        for playlist in &self.playlists {
            array.push(playlist.json());
        }
        let _ = fileio::write_json(&self.directory.join("playlists.json"), &array);
    }

    fn choose(&mut self) {
        let mut buffer = vec![0u16; 32768];
        let filter: Vec<u16> =
            "Media files (Video, GIF, Image)\0*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm;*.gif;*.png;*.jpg;*.jpeg;*.bmp;*.webp\0Video files\0*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm\0GIF & Images\0*.gif;*.png;*.jpg;*.jpeg;*.bmp;*.webp\0All files\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title = to_wide(if self.relinking.is_empty() {
            "Choose a local wallpaper media file"
        } else {
            "Relink the missing wallpaper"
        });
        let default_ext = to_wide("mp4");
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.window,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buffer.as_mut_ptr()),
            nMaxFile: buffer.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            lpstrDefExt: PCWSTR(default_ext.as_ptr()),
            Flags: OFN_ALLOWMULTISELECT | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER,
            ..Default::default()
        };
        let accepted = unsafe { GetOpenFileNameW(&mut dialog) }.as_bool();
        if !accepted {
            self.relinking.clear();
            self.relink_selection.clear();
            return;
        }
        let first_end = buffer.iter().position(|unit| *unit == 0).unwrap_or(0);
        let first = String::from_utf16_lossy(&buffer[..first_end]);
        let mut paths = Vec::new();
        let rest = &buffer[first_end + 1..];
        if rest.first().copied().unwrap_or(0) != 0 {
            let mut start = 0;
            for (index, unit) in rest.iter().enumerate() {
                if *unit == 0 {
                    if index == start {
                        break;
                    }
                    let name = String::from_utf16_lossy(&rest[start..index]);
                    paths.push(Path::new(&first).join(name).to_string_lossy().to_string());
                    start = index + 1;
                }
            }
        } else {
            paths.push(first);
        }
        if paths.is_empty() {
            return;
        }
        let additions = paths
            .iter()
            .filter(|path| self.library.find(path).is_none())
            .count();
        if self.relinking.is_empty() && self.library.entries.len() + additions > LIMIT {
            self.selection_error =
                "Library limit is 64 items; remove items before adding more".into();
            return;
        }
        self.import_queue = paths;
        let first = self.import_queue.remove(0);
        self.path = first.clone();
        let cached = self.library.find(&first);
        if let Some(index) = cached {
            if self.library.fresh(&self.library.entries[index])
                && number(&self.library.entries[index], "compatibility_version") == 7.0
                && self.relinking.is_empty()
            {
                self.select_library(index, false);
                return;
            }
        }
        self.preview = Json::Null;
        if self.relinking.is_empty() {
            self.save();
        }
        self.job("preview", false);
    }

    fn handle_drop_files(&mut self, hdrop: HDROP) {
        let supported = |candidate: &Path| {
            let ext = candidate
                .extension()
                .and_then(|value| value.to_str())
                .map(|value| value.to_ascii_lowercase())
                .unwrap_or_default();
            matches!(
                ext.as_str(),
                "mp4"
                    | "m4v"
                    | "mov"
                    | "wmv"
                    | "avi"
                    | "mkv"
                    | "webm"
                    | "gif"
                    | "png"
                    | "jpg"
                    | "jpeg"
                    | "bmp"
                    | "webp"
                    | "tif"
                    | "tiff"
            )
        };
        let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
        let mut paths = Vec::new();
        for index in 0..count {
            let len = unsafe { DragQueryFileW(hdrop, index, None) };
            if len == 0 {
                continue;
            }
            let mut buffer = vec![0u16; len as usize + 1];
            let copied = unsafe { DragQueryFileW(hdrop, index, Some(&mut buffer)) };
            if copied == 0 {
                continue;
            }
            let raw = String::from_utf16_lossy(&buffer[..copied as usize]);
            let candidate = Path::new(&raw);
            if candidate.is_dir() {
                if let Ok(entries) = std::fs::read_dir(candidate) {
                    for entry in entries.flatten().take(LIMIT) {
                        let child = entry.path();
                        if child.is_file() && supported(&child) {
                            paths.push(child.to_string_lossy().to_string());
                            if paths.len() >= LIMIT {
                                break;
                            }
                        }
                    }
                }
                continue;
            }
            if candidate.is_file() && supported(candidate) {
                paths.push(raw);
                if paths.len() >= LIMIT {
                    break;
                }
            }
        }
        unsafe {
            DragFinish(hdrop);
        }
        if paths.is_empty() {
            self.selection_error =
                "Drop a supported video (.mp4, .mkv, .webm), GIF, or image file.".into();
            self.repaint();
            return;
        }
        let additions = paths
            .iter()
            .filter(|path| self.library.find(path).is_none())
            .count();
        if self.library.entries.len() + additions > LIMIT {
            self.selection_error =
                "Library limit is 64 items; remove items before adding more".into();
            self.repaint();
            return;
        }
        self.import(paths);
    }

    fn import(&mut self, paths: Vec<String>) {
        self.import_queue = paths;
        let first = self.import_queue.remove(0);
        self.path = first.clone();
        if let Some(index) = self.library.find(&first) {
            if self.library.fresh(&self.library.entries[index])
                && number(&self.library.entries[index], "compatibility_version") == 7.0
            {
                self.select_library(index, false);
                return;
            }
        }
        self.preview = Json::Null;
        self.save();
        self.job("preview", false);
    }

    fn flush_desktop_debounce(&mut self) {
        if !self.window.0.is_null() {
            unsafe {
                let _ = KillTimer(Some(self.window), TIMER_DESKTOP_DEBOUNCE);
            }
        }
        if std::mem::take(&mut self.radial_pending) {
            self.save_radial();
            self.job("radial-config", false);
        }
    }

    fn finish_worker(&mut self, wait: Duration) {
        let Some(worker) = self.worker.take() else {
            return;
        };
        let deadline = Instant::now() + wait;
        while !worker.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        if worker.is_finished() {
            let _ = worker.join();
        }
    }

    fn job(&mut self, action: &str, map: bool) {
        if self.closing {
            return;
        }
        if self.busy {
            if map {
                self.mapping_dirty = true;
            }
            match action {
                "status" => {
                    self.queued_status = true;
                }
                "startup-query" => {}
                "startup-toggle" => {
                    let target = self
                        .pending_startup_target
                        .take()
                        .unwrap_or(!self.startup_enabled);
                    self.queued_startup_target = Some(target);
                    self.enabled();
                }
                "taskbar-config" => {
                    self.queued_taskbar_action = Some("taskbar-config");
                }
                "taskbar-restore" => {
                    self.queued_taskbar_action = Some("taskbar-restore");
                }
                "taskbar-hud-config" => {
                    self.queued_hud_action = Some("taskbar-hud-config");
                }
                "taskbar-hud-restore" => {
                    self.queued_hud_action = Some("taskbar-hud-restore");
                }
                "start-menu-config" => {
                    self.queued_start_menu_action = Some("start-menu-config");
                }
                "start-menu-restore" => {
                    self.queued_start_menu_action = Some("start-menu-restore");
                }
                "radial-config" => {
                    if !matches!(
                        self.queued_radial_action,
                        Some("radial-config-commit" | "radial-capture-on" | "radial-capture-off")
                    ) {
                        self.queued_radial_action = Some("radial-config");
                    }
                }
                "radial-config-commit" => {
                    self.queued_radial_action = Some("radial-config-commit");
                }
                "radial-capture-on" => {
                    self.queued_radial_action = Some("radial-capture-on");
                }
                "radial-capture-off" => {
                    self.queued_radial_action = Some("radial-capture-off");
                }
                "radial-toggle" => {
                    self.queued_radial_action = Some("radial-toggle");
                }
                "radial-open" => {
                    self.queued_radial_action = Some("radial-open");
                }
                "widgets-config" => {
                    self.queued_widgets_action = Some("widgets-config");
                }
                "widgets-restore" => {
                    self.queued_widgets_action = Some("widgets-restore");
                }
                _ => {
                    if matches!(action, "apply" | "apply-playlist")
                        || action == "settings"
                        || (self.pending_action != "settings"
                            && !matches!(self.pending_action.as_str(), "apply" | "apply-playlist")
                            && (action == "live"
                                || matches!(
                                    self.active_job.as_str(),
                                    "status"
                                        | "startup-query"
                                        | "repair-preview"
                                        | "preview-still"
                                        | "live"
                                        | "taskbar-config"
                                        | "taskbar-restore"
                                        | "taskbar-hud-config"
                                        | "taskbar-hud-restore"
                                        | "start-menu-config"
                                        | "start-menu-restore"
                                        | "radial-config"
                                        | "radial-config-commit"
                                        | "radial-capture-on"
                                        | "radial-capture-off"
                                        | "radial-toggle"
                                        | "widgets-config"
                                        | "widgets-restore"
                                )))
                    {
                        self.pending_action = action.to_string();
                    }
                }
            }
            return;
        }
        if action == "status" {
            self.last_ui_refresh_poll = Some(Instant::now());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.busy = true;
        self.active_job = action.into();
        self.enabled();
        let map = map || self.mapping_dirty;
        if map {
            self.mapping_dirty = false;
        }
        let skip_auto_optimize = if matches!(action, "apply" | "apply-playlist") {
            std::mem::take(&mut self.skip_auto_optimize)
        } else {
            false
        };
        let is_already_prepared = !text(&self.preview, "original_path", "").is_empty();
        let auto_optimize =
            matches!(action, "apply" | "apply-playlist") && !skip_auto_optimize && !is_already_prepared;
        let (existing_prepared_path, existing_prepared_poster) = if auto_optimize {
            let prepared_path = text(&self.preview, "prepared_path", "");
            let prepared_rev = text(&self.preview, "prepared_revision", "");
            if !prepared_path.is_empty() {
                if let Some(idx) = self.library.find(&prepared_path) {
                    let entry = &self.library.entries[idx];
                    let entry_preset = text(entry, "optimizer_preset", "");
                    if self.library.fresh(entry)
                        && (prepared_rev.is_empty()
                            || text(entry, "revision", "") == prepared_rev)
                        && (entry_preset == self.optimizer_choice
                            || (entry_preset.is_empty()
                                && self.optimizer_choice == "efficient"
                                && number(entry, "fps") <= 30.5))
                    {
                        (prepared_path, text(entry, "poster", ""))
                    } else {
                        (String::new(), String::new())
                    }
                } else {
                    (String::new(), String::new())
                }
            } else {
                (String::new(), String::new())
            }
        } else {
            (String::new(), String::new())
        };
        if !matches!(action, "status" | "startup-query" | "repair-preview") {
            self.selection_error.clear();
            if !matches!(
                action,
                "live"
                    | "taskbar-config"
                    | "taskbar-restore"
                    | "taskbar-hud-config"
                    | "taskbar-hud-restore"
                    | "start-menu-config"
                    | "start-menu-restore"
                    | "radial-config"
                    | "radial-config-commit"
                    | "radial-capture-on"
                    | "radial-capture-off"
                    | "radial-toggle"
                    | "widgets-config"
                    | "widgets-restore"
            ) {
                let title = if action == "preview" {
                    "Reading video…"
                } else if action == "startup-toggle" {
                    "Updating Windows startup…"
                } else if auto_optimize
                    && media_jobs::media_kind_for_path(Path::new(&self.path)) == "video"
                {
                    "Analyzing & applying wallpaper…"
                } else {
                    "Updating wallpaper…"
                };
                self.set(STATUS_TITLE, title);
                self.set(STATUS_DETAIL, "This should only take a moment.");
            }
        }
        let identity = self.identity.clone();
        let repair_path = if action == "repair-preview" {
            std::mem::take(&mut self.repair_target)
        } else {
            String::new()
        };
        let stills = if matches!(action, "status" | "preview-still") {
            let list = self.pending_stills();
            self.still_dirty = false;
            list
        } else {
            Vec::new()
        };
        let startup_target = if action == "startup-toggle" {
            self.pending_startup_target.take()
        } else {
            None
        };
        let context = JobContext {
            path: self.path.clone(),
            repair_path,
            poster: text(&self.preview, "poster", ""),
            output: self.apply_output(),
            identity: self.apply_identity(),
            fit: self.fit.clone(),
            monitor_mode: self.monitor_mode.clone(),
            settings: self.settings.clone(),
            metadata: self.preview.clone(),
            plan: self.optimization.clone(),
            playlist_id: self
                .selected_playlist()
                .map(|playlist| playlist.id.clone())
                .unwrap_or_default(),
            map,
            preset: self.optimizer_choice.clone(),
            choice: self.fit.clone(),
            fix_fit: std::mem::take(&mut self.fix_fit_pending),
            auto_optimize,
            existing_prepared_path,
            existing_prepared_poster,
            display: self.analysis_display(),
            stills,
            taskbar: self.applied_taskbar.clone(),
            taskbar_hud: self.applied_hud.clone(),
            start_menu: self.applied_start_menu.clone(),
            radial: self.radial.clone(),
            widgets: self.applied_widgets.clone(),
            startup_target,
            cancellation: self.cancel.clone(),
        };
        let serial = {
            self.conversion_serial = self.conversion_serial.wrapping_add(1);
            self.conversion_serial
        };
        self.cancel.store(false, Ordering::Relaxed);
        let result = self.result.clone();
        let window = self.window.0 as isize;
        let directory = self.directory.clone();
        let action_owned = action.to_string();
        let worker = std::thread::spawn(move || {
            let outcome = run_job(
                &action_owned,
                &context,
                &identity,
                &directory,
                window,
                serial,
            );
            *result.lock().unwrap() = Some(outcome);
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(window as *mut core::ffi::c_void)),
                    COMPLETED_MESSAGE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
        self.worker = Some(worker);
    }

    fn apply_output(&self) -> String {
        if self.selected_output == PRIMARY_TARGET {
            PRIMARY_TARGET.to_string()
        } else {
            self.selected_output.clone()
        }
    }

    fn apply_identity(&self) -> String {
        let key = if self.selected_output.is_empty() {
            PRIMARY_TARGET.to_string()
        } else {
            self.selected_output.clone()
        };
        if let Some(mapping) = resolve_target(
            &key,
            self.drafts
                .get(&key)
                .map(|draft| draft.identity.as_str())
                .unwrap_or(""),
            &self.outputs,
            true,
        ) {
            return mapping.stable_identity.clone();
        }
        self.drafts
            .get(&key)
            .map(|draft| draft.identity.clone())
            .unwrap_or_default()
    }

    fn analysis_display(&self) -> Option<OutputMapping> {
        if let Some(mapping) = resolve_target(
            &self.apply_output(),
            &self.apply_identity(),
            &self.outputs,
            true,
        ) {
            return Some(mapping.clone());
        }
        self.outputs
            .iter()
            .find(|mapping| mapping.primary)
            .cloned()
            .or_else(|| {
                if self.outputs.len() == 1 {
                    Some(self.outputs[0].clone())
                } else {
                    None
                }
            })
    }

    fn pending_stills(&self) -> Vec<(String, bool)> {
        let mut paths = Vec::new();
        if !self.still_dirty {
            return paths;
        }
        let main = text(&self.preview, "poster", "");
        if !main.is_empty() && Path::new(&main).is_file() && self.preview_path != main {
            paths.push((main.clone(), true));
        }
        let first = self
            .control(LIBRARY_LIST)
            .map(|widget| widget.top.max(0) as usize)
            .unwrap_or(0);
        for index in first.saturating_sub(12)..(first + 16).min(self.library_view.len()) {
            let poster = text(
                &self.library.entries[self.library_view[index]],
                "poster",
                "",
            );
            if poster.is_empty() || poster == main || self.library_bitmaps.contains_key(&poster) {
                continue;
            }
            if !paths.iter().any(|(path, _)| path == &poster) {
                paths.push((poster, false));
            }
        }
        paths
    }

    fn complete(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        let Some(result) = self.result.lock().unwrap().take() else {
            self.busy = false;
            self.enabled();
            return;
        };
        self.busy = false;
        self.cancel.store(false, Ordering::Relaxed);
        if result.mapped {
            self.map_outputs(result.outputs.clone());
        }
        if let Some(enabled) = result.startup_enabled {
            self.startup_enabled = enabled;
        }
        if !result.stills.is_empty() {
            let main = text(&self.preview, "poster", "");
            for (path, still) in &result.stills {
                self.library_bitmaps.insert(path.clone(), still.clone());
                if *path == main {
                    self.preview_bitmap = Some(still.clone());
                    self.thumbnail = Some(still.clone());
                    self.preview_path = path.clone();
                }
            }
            self.canvas.prune_images(|id| {
                self.brand.as_ref().is_some_and(|still| still.id == id)
                    || self.thumbnail.as_ref().is_some_and(|still| still.id == id)
                    || self
                        .wgt_preview_still
                        .as_ref()
                        .is_some_and(|still| still.id == id)
                    || self.wgt_thumbs.values().any(|still| still.id == id)
                    || self.library_bitmaps.values().any(|still| still.id == id)
            });
        }
        if !self.still_dirty {
            self.awake();
        }
        if !result.error.is_empty() {
            if result.repair_preview.is_object() {
                let poster = text(&result.repair_preview, "poster", "");
                if !poster.is_empty() {
                    let _ = std::fs::remove_file(poster);
                }
            }
            if result.action == "repair-preview" {
                self.enabled();
                self.pump_repair_queue();
                return;
            }
            let message = format_control_error(result.error.clone());
            if result.preview.is_object() {
                let poster = text(&result.preview, "poster", "");
                if !poster.is_empty() {
                    let _ = std::fs::remove_file(poster);
                }
            }
            self.selection_error = message.clone();
            if result.action.starts_with("widgets-") {
                self.widgets_error = message.clone();
            }
            if result.action.starts_with("taskbar-") || result.action.starts_with("start-menu-") {
                self.desktop_error = message.clone();
            }
            if result.action == "preview" {
                self.preview = Json::Null;
                self.preview_bitmap = None;
                self.thumbnail = None;
            }
            self.set(STATUS_TITLE, "Could not complete this action");
            self.set(STATUS_DETAIL, &message);
            if !self.relinking.is_empty() {
                if !self.relink_selection.is_empty() {
                    self.path = self.relink_selection.clone();
                }
                self.relinking.clear();
                self.relink_selection.clear();
            }
            if result.action == "startup-toggle" {
                self.queued_startup_target = None;
            }
            self.enabled();
            if !self.import_queue.is_empty() {
                self.path = self.import_queue.remove(0);
                self.preview = Json::Null;
                self.save();
                self.job("preview", false);
            } else if let Some(target) = self.queued_startup_target.take() {
                self.pending_startup_target = Some(target);
                self.job("startup-toggle", false);
            }
            return;
        }
        if matches!(
            result.action.as_str(),
            "analyze" | "apply" | "apply-playlist"
        ) && result.plan.is_object()
        {
            self.optimization = result.plan.clone();
            let description = format_optimization_summary(&self.optimization);
            self.set(OPTIMIZATION_INFO, &description);
        }
        if result.action == "convert" && result.preview.is_object() {
            if let Some(entry) = self.library.find(&self.path) {
                let copy = text(&result.preview, "path", "");
                let revision = text(&result.preview, "revision", "");
                self.library.entries[entry].set("prepared_path", copy);
                self.library.entries[entry].set("prepared_revision", revision);
                let _ = self.library.save();
            }
            self.path = text(&result.preview, "path", "");
            self.save();
        }
        if matches!(result.action.as_str(), "apply" | "apply-playlist") {
            if result.prepared_preview.is_object() {
                let mut item = result.prepared_preview.clone();
                item.remove("error");
                if !result.applied_source_path.is_empty() {
                    if let Some(entry) = self.library.find(&result.applied_source_path) {
                        if flag(&self.library.entries[entry], "favorite") {
                            item.set("favorite", true);
                        }
                        if flag(&self.library.entries[entry], "pinned") {
                            item.set("pinned", true);
                        }
                    }
                }
                let _ = self.library.upsert(item.clone());
                if !result.applied_source_path.is_empty() {
                    if let Some(entry) = self.library.find(&result.applied_source_path) {
                        let rev = text(&result.prepared_preview, "revision", "");
                        self.library.entries[entry]
                            .set("prepared_path", result.applied_path.clone());
                        self.library.entries[entry].set("prepared_revision", rev);
                    }
                }
                self.path = result.applied_path.clone();
                self.preview = item;
                self.still_dirty = true;
            } else if !result.applied_path.is_empty() {
                self.path = result.applied_path.clone();
                if let Some(idx) = self.library.find(&result.applied_path) {
                    self.preview = self.library.entries[idx].clone();
                }
                self.still_dirty = true;
            }
        }
        if result.action == "preview" && !self.relinking.is_empty() && result.preview.is_object() {
            let mut replacement = result.preview.clone();
            let missing = self.relinking.clone();
            if self.library.relink(&missing, &mut replacement).is_ok() {
                for playlist in &mut self.playlists {
                    for item in &mut playlist.items {
                        if *item == missing {
                            *item = self.path.clone();
                        }
                    }
                }
                self.save_playlists();
                for draft in self.drafts.values_mut() {
                    if draft.path == missing {
                        draft.path = self.path.clone();
                        draft.poster = text(&replacement, "poster", "");
                    }
                }
            }
            self.relinking.clear();
            self.relink_selection.clear();
            self.save();
        }
        if result.preview.is_object() {
            self.preview = result.preview.clone();
            let mut item = result.preview.clone();
            item.remove("error");
            let _ = self.library.upsert(item);
            self.refresh_library();
            let poster = text(&self.preview, "poster", "");
            if !poster.is_empty() {
                if let Some(still) = self.library_bitmaps.get(&poster).cloned() {
                    self.preview_bitmap = Some(still.clone());
                    self.thumbnail = Some(still);
                    self.preview_path = poster;
                }
            }
            self.load_thumbnail();
        }
        if result.repair_preview.is_object() {
            let mut item = result.repair_preview.clone();
            item.remove("error");
            let repaired_path = text(&item, "path", "");
            let _ = self.library.upsert(item.clone());
            self.refresh_library();
            self.still_dirty = false;
            if repaired_path == self.path && !self.preview.is_object() {
                self.preview = item;
                self.load_thumbnail();
            }
        }
        self.stay_on_own_file();
        if !result.reply.is_null() {
            self.display_status(&result.reply);
            self.desk_known = true;
            self.follow_desk();
            self.sync_update_badge();
        }
        if matches!(
            result.action.as_str(),
            "apply" | "playlist" | "next" | "previous" | "apply-playlist"
        ) {
            self.library.refresh_recent();
            self.library.last_used = self.current_asset.clone();
            let _ = self.library.save();
            self.save();
            if result.error.is_empty() {
                self.drop_old_copies();
            }
            self.refresh_library();
        }
        self.enabled();
        if (result.action == "apply" || result.action == "settings") && result.error.is_empty() {
            unsafe {
                let _ = SetTimer(Some(self.window), 3, 250, None);
            }
        }
        if result.action == "apply-playlist" {
            self.job("playlist", false);
            return;
        }
        if !self.pending_action.is_empty() {
            let next = std::mem::take(&mut self.pending_action);
            self.job(&next, false);
            return;
        }
        if let Some(next_tb) = self.queued_taskbar_action.take() {
            self.job(next_tb, false);
            return;
        }
        if let Some(next_hud) = self.queued_hud_action.take() {
            self.job(next_hud, false);
            return;
        }
        if let Some(next_sm) = self.queued_start_menu_action.take() {
            self.job(next_sm, false);
            return;
        }
        if let Some(next_rad) = self.queued_radial_action.take() {
            self.job(next_rad, false);
            return;
        }
        if let Some(next_wgt) = self.queued_widgets_action.take() {
            self.job(next_wgt, false);
            return;
        }
        if let Some(target) = self.queued_startup_target.take() {
            self.pending_startup_target = Some(target);
            self.job("startup-toggle", false);
            return;
        }
        if std::mem::take(&mut self.queued_status) {
            self.job("status", false);
            return;
        }
        if self.close_requested {
            unsafe {
                let _ = PostMessageW(Some(self.window), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            return;
        }
        if self.mapping_dirty {
            self.job("status", true);
            return;
        }
        if !self.pending_selection.is_empty() {
            let selected = std::mem::take(&mut self.pending_selection);
            let apply_now = std::mem::take(&mut self.pending_selection_apply);
            if let Some(index) = self.library.find(&selected) {
                self.select_library(index, apply_now);
            }
            return;
        }
        if (result.action == "preview" || result.action == "apply") && !self.import_queue.is_empty()
        {
            self.path = self.import_queue.remove(0);
            self.preview = Json::Null;
            self.save();
            self.job("preview", false);
            return;
        }
        if self.still_dirty && !self.busy {
            self.job("preview-still", false);
            return;
        }
        if !self.busy {
            self.pump_repair_queue();
        }
    }

    fn pump_repair_queue(&mut self) {
        if self.busy || self.closing {
            return;
        }
        while let Some(next_path) = self.repair_queue.first().cloned() {
            self.repair_queue.remove(0);
            if !Path::new(&next_path).is_file() {
                continue;
            }
            let needs_repair = self
                .library
                .find(&next_path)
                .is_some_and(|i| !self.library.fresh(&self.library.entries[i]));
            if needs_repair {
                self.repair_target = next_path;
                self.job("repair-preview", false);
                return;
            }
        }
    }

    /// TranslucentTB styles the same taskbar.
    fn other_taskbar_app_running(&mut self) -> bool {
        let fresh = self
            .other_taskbar_app
            .is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(5));
        if !fresh {
            let running = rutova_win::process::find_process_id("TranslucentTB.exe") != 0;
            self.other_taskbar_app = Some((Instant::now(), running));
        }
        self.other_taskbar_app.is_some_and(|(_, running)| running)
    }

    fn display_status(&mut self, status: &Json) {
        self.last_status = status.clone();
        let shown = |of: &Json| (text(of, "poster", ""), text(of, "fit", "fill"));
        let mut desk_picture = status.get("configuration").map(shown).unwrap_or_default();
        let mut active = if status.contains("configuration") {
            status
                .get("configuration")
                .map(|value| text(value, "path", ""))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let state = text(status, "state", "not-running");
        if matches!(state.as_str(), "not-running" | "stopped" | "desktop-tools") {
            active.clear();
            desk_picture = Default::default();
        }
        if !self.selected_output.is_empty() {
            if let Some(outputs) = status.get("outputs").and_then(Json::as_array) {
                let total = outputs.len();
                for row in outputs {
                    if selected_output_row_in(row, &self.selected_output, total) {
                        if let Some(assignment) = row.get("assignment") {
                            active = text(assignment, "path", "");
                            desk_picture = shown(assignment);
                        }
                    }
                }
            }
        }
        if desk_picture.0.is_empty() || active.is_empty() {
            desk_picture = Default::default();
        }
        self.desk_picture = desk_picture;
        let active = self.library.own_path(&active);
        if self.current_asset != active {
            self.current_asset = active;
            self.library.refresh_recent();
            self.repaint();
        }
        self.running = state != "not-running" && state != "stopped";
        self.paused_now = (number(status, "gates") as u32 & 1) != 0;
        let mut title = if self.running {
            "Starting wallpaper".to_string()
        } else {
            "Stopped · static wallpaper".to_string()
        };
        let mut details = String::new();
        self.playback_active = false;
        let mut selected_status = false;
        if self.running {
            if let Some(outputs) = status.get("outputs").and_then(Json::as_array) {
                let total = outputs.len();
                for row in outputs {
                    let mask = number(row, "gates") as u32;
                    let value = output_status(row, mask, flag(status, "restoring"));
                    let selected = selected_output_row_in(row, &self.selected_output, total);
                    if selected {
                        self.playback_active |= value == "Playing" || value == "Reducing activity";
                        if !selected_status || value != "Playing" {
                            title = value.to_string();
                            selected_status = true;
                        }
                    }
                    if !details.is_empty() {
                        details.push('\n');
                    }
                    details.push_str(&format!("Display · {}", value));
                    if !flag(row, "dynamic") && !text(row, "fallback_reason", "").is_empty() {
                        details.push_str(&format!(" · {}", text(row, "fallback_reason", "")));
                    }
                    if value != "Playing"
                        && value != "Reducing activity"
                        && !text(row, "blocker_text", "").is_empty()
                        && selected
                    {
                        details = text(row, "blocker_text", "");
                    }
                }
            }
            if !selected_status {
                if !text(status, "blocker_text", "").is_empty() {
                    details = text(status, "blocker_text", "");
                } else if !text(status, "error", "").is_empty() {
                    details = text(status, "error", "");
                }
                title = if state == "desktop-tools" {
                    "No wallpaper set".into()
                } else if state == "waiting-desktop" {
                    "Waiting for desktop".into()
                } else if state == "suspended-system" {
                    "Suspended: system".into()
                } else {
                    "Static fallback / display unavailable".into()
                };
                if state == "desktop-tools" {
                    details = "Pick a wallpaper and press Apply.".into();
                } else if details.is_empty() {
                    details = "Waiting for an available display and desktop.".into();
                }
            }
        } else {
            let compatibility = text(&self.preview, "compatibility_reason", "");
            details = if compatibility.is_empty() {
                "Select a wallpaper and click Apply.".to_string()
            } else {
                compatibility
            };
        }
        if details == format!("Display · {title}") {
            details = if self.playback_active {
                format!(
                    "{} display{} · {}",
                    self.outputs.len().max(1),
                    if self.outputs.len() <= 1 { "" } else { "s" },
                    self.monitor_mode
                )
            } else if title == "Suspended: display" {
                "Waiting for active display or desktop".into()
            } else {
                self.monitor_mode.clone()
            };
        }
        let last_exit = status
            .get("last_exit")
            .filter(|value| value.get("commit").and_then(Json::as_str) == Some(build::COMMIT));
        if !self.running {
            if let Some(last_exit) = last_exit {
                details = "Rutova stopped after a terminal media failure".to_string();
                let reason = text(last_exit, "reason", "");
                if !reason.is_empty() {
                    details.push_str(": ");
                    details.push_str(&reason);
                }
            }
        }
        if let Some(restore) = status.get("static_restore") {
            if number(restore, "pending") > 0.0 {
                details = "Some displays could not be restored. Reconnect displays and retry Stop."
                    .into();
            } else {
                details =
                    "Previous static wallpaper restored. Changes made in Windows were preserved."
                        .into();
            }
        }
        if !self.selection_error.is_empty() {
            title = "Error".into();
            details = self.selection_error.clone();
        }
        if let Some(tb) = status.get("taskbar") {
            let note = text(tb, "status_note", "");
            let tap = text(tb, "tap_status", "");
            self.taskbar_status_text = if !self.applied_taskbar.enabled {
                "Default Windows taskbar".into()
            } else if self.other_taskbar_app_running() {
                TRANSLUCENT_TB_NOTE.into()
            } else if !note.is_empty() {
                note
            } else if !tap.is_empty() {
                tap
            } else {
                "Custom taskbar active".into()
            };
        } else {
            self.taskbar_status_text = if self.applied_taskbar.enabled {
                "Custom taskbar active".into()
            } else {
                "Default Windows taskbar".into()
            };
        }
        if !start_menu_supported() {
            self.start_menu_status_text = WIN10_START_MENU_NOTE.into();
        } else if let Some(sm) = status.get("start_menu") {
            let note = text(sm, "status_note", "");
            let tap = text(sm, "tap_status", "");
            self.start_menu_status_text = if !self.applied_start_menu.enabled {
                "Default Windows Start Menu".into()
            } else if !note.is_empty() {
                note
            } else if !tap.is_empty() {
                tap
            } else {
                "Custom Start Menu active".into()
            };
        } else {
            self.start_menu_status_text = if self.applied_start_menu.enabled {
                "Custom Start Menu active".into()
            } else {
                "Default Windows Start Menu".into()
            };
        }
        if self.queued_widgets_action.is_none()
            && !matches!(
                self.active_job.as_str(),
                "widgets-config" | "widgets-restore"
            )
        {
            let w_path = self.directory.join("widgets.json");
            if w_path.is_file() {
                if let Ok(disk) = fileio::read_json(&w_path, fileio::MESSAGE_LIMIT)
                    .and_then(|v| WidgetsSettings::parse(&v))
                {
                    let moved =
                        take_desktop_positions(&mut self.widgets, &mut self.applied_widgets, &disk);
                    if moved {
                        self.set_controls();
                    }
                }
            }
        }
        self.set(STATUS_TITLE, &title);
        self.set(STATUS_DETAIL, &details);
        self.set(
            PAUSE_BUTTON,
            if self.paused_now { "Resume" } else { "Pause" },
        );
        self.enabled();
        self.repaint();
    }
}

fn load_playlists() -> Result<Vec<Playlist>> {
    let file = paths::data_directory()?.join("playlists.json");
    if !file.is_file() {
        return Ok(Vec::new());
    }
    let value = fileio::read_json(&file, 512 * 1024)?;
    let array = value
        .as_array()
        .ok_or_else(|| Error::new("Playlist limit"))?;
    if array.len() > 16 {
        return Err(Error::new("Playlist limit"));
    }
    let mut lists = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    for item in array {
        let playlist = Playlist::parse(item)?;
        if !ids.insert(playlist.id.clone()) {
            return Err(Error::new("Duplicate playlist ID"));
        }
        lists.push(playlist);
    }
    Ok(lists)
}

fn resolve_analysis_display(context: &JobContext) -> (u32, u32, u64, f64, &str) {
    let display = context.display.as_ref();
    let mut width = display
        .map(|mapping| (mapping.bounds.right - mapping.bounds.left) as u32)
        .unwrap_or(0);
    let mut height = display
        .map(|mapping| (mapping.bounds.bottom - mapping.bounds.top) as u32)
        .unwrap_or(0);
    if width == 0 || height == 0 {
        width = 1920;
        height = 1080;
    }
    let refresh = display
        .filter(|mapping| mapping.refresh_denominator != 0)
        .map(|mapping| f64::from(mapping.refresh_numerator) / f64::from(mapping.refresh_denominator))
        .unwrap_or(60.0);
    let adapter = display.map(|mapping| mapping.adapter).unwrap_or(0);
    let monitor = display.map(|mapping| mapping.monitor.as_str()).unwrap_or("");
    (width, height, adapter, refresh, monitor)
}

fn format_optimization_summary(plan: &Json) -> String {
    format!(
        "Your file: {} × {}, {:.0} frames a second, {} MB\nLighter copy: {} × {}, {:.0} frames a second, about {} MB\n{}",
        number(plan, "source_width") as i64,
        number(plan, "source_height") as i64,
        number(plan, "source_fps"),
        (number(plan, "bytes") / 1_048_576.0) as i64,
        number(plan, "width") as i64,
        number(plan, "height") as i64,
        number(plan, "fps"),
        (number(plan, "estimated_bytes") / 1_048_576.0) as i64,
        text(plan, "expected_benefit", "")
    )
}

fn startup_status_after_job<FQuery>(action: &str, mapped: bool, query: FQuery) -> Option<bool>
where
    FQuery: FnOnce() -> bool,
{
    if action == "startup-toggle" || action == "startup-query" || (action == "status" && mapped) {
        Some(query())
    } else {
        None
    }
}

fn apply_startup_toggle<FPath, FConfig>(
    enable: bool,
    resolve_runtime: FPath,
    configure: FConfig,
) -> Result<()>
where
    FPath: FnOnce() -> Result<PathBuf>,
    FConfig: FnOnce(bool, &Path) -> Result<()>,
{
    if enable {
        let runtime = resolve_runtime()?;
        configure(true, &runtime)
    } else {
        configure(false, Path::new(""))
    }
}

fn run_job(
    action: &str,
    context: &JobContext,
    identity: &rutova_win::ipc::Identity,
    directory: &Path,
    window: isize,
    serial: u32,
) -> JobResult {
    let mut result = JobResult {
        action: action.into(),
        error: String::new(),
        preview: Json::Null,
        repair_preview: Json::Null,
        prepared_preview: Json::Null,
        applied_path: String::new(),
        applied_source_path: String::new(),
        reply: Json::Null,
        plan: Json::Null,
        outputs: Vec::new(),
        mapped: false,
        startup_enabled: None,
        stills: Vec::new(),
    };
    let status_value = |identity: &rutova_win::ipc::Identity| {
        status(identity).unwrap_or_else(|_| {
            let mut value = Json::object();
            value.set("state", "not-running");
            value
        })
    };
    let outcome = (|| -> Result<()> {
        let _apartment = JobApartment::new()?;
        if context.map {
            let topology = rutova_win::desktop::inspect_topology(false);
            result.outputs = if !topology.outputs.is_empty() {
                topology.outputs
            } else {
                rutova_win::mapping::inspect_output_mapping(&topology)
            };
            result.mapped = true;
        }
        match action {
            "status" | "preview-still" => {
                for (path, main) in &context.stills {
                    if let Ok(still) = imaging::read_still(
                        Path::new(path),
                        if *main { 1280 } else { 256 },
                        if *main { 720 } else { 144 },
                    ) {
                        let help = *main && wants_enhance(&context.settings, &context.fit, &context.path);
                        let still = if help { imaging::enhanced(still, (1280, 720)) } else { still };
                        result.stills.push((path.clone(), Arc::new(still)));
                    }
                }
                result.startup_enabled =
                    startup_status_after_job(action, context.map, media_jobs::query_startup_status);
                result.reply = status_value(identity);
            }
            "startup-query" => {
                result.startup_enabled =
                    startup_status_after_job(action, context.map, media_jobs::query_startup_status);
            }
            "startup-toggle" => {
                let enable = context
                    .startup_target
                    .unwrap_or_else(|| !media_jobs::query_startup_status());
                let toggle_res = apply_startup_toggle(enable, runtime_executable, |en, path| {
                    startup_task::configure_startup_task(en, path)
                });
                result.startup_enabled =
                    startup_status_after_job(action, context.map, media_jobs::query_startup_status);
                toggle_res?;
                result.reply = status_value(identity);
            }
            "preview" => {
                let cache = directory.join("Library");
                std::fs::create_dir_all(&cache)
                    .map_err(|error| Error::new(format!("preview cache: {error}")))?;
                let image = cache.join(format!("{}.png", guid_string()));
                let preview = media_jobs::make_preview(Path::new(&context.path), &image)?;
                let still_path = text(&preview, "poster", "");
                if let Ok(still) = imaging::read_still(Path::new(&still_path), 1280, 720) {
                    let help = wants_enhance(&context.settings, &context.fit, &context.path);
                    let still = if help { imaging::enhanced(still, (1280, 720)) } else { still };
                    result.stills.push((still_path.clone(), Arc::new(still)));
                }
                result.preview = preview;
                result.reply = status_value(identity);
            }
            "repair-preview" => {
                if !context.repair_path.is_empty() && Path::new(&context.repair_path).is_file() {
                    let cache = directory.join("Library");
                    std::fs::create_dir_all(&cache)
                        .map_err(|error| Error::new(format!("preview cache: {error}")))?;
                    let image = cache.join(format!("{}.png", guid_string()));
                    let preview =
                        media_jobs::make_preview(Path::new(&context.repair_path), &image)?;
                    let still_path = text(&preview, "poster", "");
                    if let Ok(still) = imaging::read_still(Path::new(&still_path), 256, 144) {
                        result.stills.push((still_path.clone(), Arc::new(still)));
                    }
                    result.repair_preview = preview;
                }
            }
            "apply" | "apply-playlist" => {
                let metadata = &context.metadata;
                if metadata.is_object() {
                    let facts = fileio::file_facts(Path::new(&context.path))?;
                    if number(metadata, "bytes") != facts.size as f64
                        || text(metadata, "revision", "") != facts.modified.to_string()
                    {
                        return Err(Error::new("Video changed; choose it again before applying"));
                    }
                }
                let kind = media_jobs::media_kind_for_path(Path::new(&context.path));
                let mut target_path = context.path.clone();
                let mut target_poster = context.poster.clone();
                let mut new_prepared_preview: Option<Json> = None;
                let mut reused_prepared = false;
                if kind == "video" && context.auto_optimize {
                    let (mon_w, mon_h, adapter, mon_hz, target_mon) =
                        resolve_analysis_display(context);
                    if let Ok(plan) = media_jobs::optimization_plan(
                        Path::new(&context.path),
                        mon_w,
                        mon_h,
                        &context.preset,
                        adapter,
                        mon_hz,
                        &context.fit,
                        target_mon,
                        context.outputs_len(),
                    ) {
                        result.plan = plan.clone();
                        if plan.bool_field("conversion_useful") == Some(true)
                            && plan.bool_field("target_device_supported") == Some(true)
                        {
                            if !context.existing_prepared_path.is_empty()
                                && Path::new(&context.existing_prepared_path).is_file()
                            {
                                target_path = context.existing_prepared_path.clone();
                                if !context.existing_prepared_poster.is_empty() {
                                    target_poster = context.existing_prepared_poster.clone();
                                }
                                reused_prepared = true;
                            } else {
                                let prepared = directory.join("Prepared");
                                if std::fs::create_dir_all(&prepared).is_ok() {
                                    let stem = Path::new(&context.path)
                                        .file_stem()
                                        .map(|value| value.to_string_lossy().to_string())
                                        .unwrap_or_default();
                                    let copy_path =
                                        prepared.join(format!("{stem}-lite-{}.mp4", guid_string()));
                                    let poster_path = prepared.join(format!("{}.png", guid_string()));
                                    let window_value = window;
                                    match media_jobs::optimize_copy_with_lock(
                                        Path::new(&context.path),
                                        &copy_path,
                                        &plan,
                                        |percent| unsafe {
                                            let _ = PostMessageW(
                                                Some(HWND(window_value as *mut core::ffi::c_void)),
                                                PROGRESS_MESSAGE,
                                                WPARAM(serial as usize),
                                                LPARAM(percent as isize),
                                            );
                                        },
                                        &context.cancellation,
                                        false,
                                    ) {
                                        Ok(_) => {
                                            if let Ok(mut preview) =
                                                media_jobs::make_preview(&copy_path, &poster_path)
                                            {
                                                preview.set("original_path", context.path.clone());
                                                preview.set("optimizer_preset", context.preset.clone());
                                                target_path =
                                                    copy_path.to_string_lossy().to_string();
                                                target_poster =
                                                    poster_path.to_string_lossy().to_string();
                                                new_prepared_preview = Some(preview);
                                            } else {
                                                let _ = std::fs::remove_file(&copy_path);
                                                let _ = std::fs::remove_file(&poster_path);
                                            }
                                        }
                                        Err(_) => {
                                            let _ = std::fs::remove_file(&copy_path);
                                            if context.cancellation.load(Ordering::Relaxed) {
                                                return Err(Error::new("Cancelled"));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let (cli_flag, ipc_verb) = match kind {
                    "gif" => ("--set-gif", "set-gif"),
                    "image" => ("--set-image", "set-image"),
                    _ => ("--set-video", "set-video"),
                };
                let current = status_value(identity);
                let apply_outcome: Result<()> = if text(&current, "state", "not-running")
                    == "not-running"
                {
                    let engine = runtime_executable()?;
                    let settings_file = directory.join("launch-settings.json");
                    fileio::write_json(&settings_file, &context.settings.json())?;
                    let mut command = std::process::Command::new(&engine);
                    command
                        .arg(cli_flag)
                        .arg(&target_path)
                        .arg("--fit")
                        .arg(&context.fit)
                        .arg("--monitor-mode")
                        .arg(&context.monitor_mode);
                    if kind != "image" && !target_poster.is_empty() {
                        command.arg("--poster").arg(&target_poster);
                    }
                    if !context.output.is_empty() {
                        command.arg("--output").arg(&context.output);
                    }
                    if !context.identity.is_empty() {
                        command.arg("--identity").arg(&context.identity);
                    }
                    if context.fix_fit {
                        command.arg("--fix-fit");
                    }
                    command.arg("--settings-file").arg(&settings_file);
                    use std::os::windows::process::CommandExt;
                    command
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| {
                            Error::new(format!("Launch Rutova runtime: {error}"))
                        })?;
                    for _ in 0..400 {
                        std::thread::sleep(Duration::from_millis(10));
                        let current = status_value(identity);
                        if text(&current, "state", "not-running") != "not-running" {
                            break;
                        }
                    }
                    let current = status_value(identity);
                    if text(&current, "product", "") != "Rutova" {
                        return Err(Error::new("Packaged runtime did not become ready"));
                    }
                    for _ in 0..200 {
                        let polled = status_value(identity);
                        if text(&polled, "state", "not-running") != "video-starting" {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    result.reply = status_value(identity);
                    Ok(())
                } else {
                    if context.fix_fit {
                        let mut fix = Command::default();
                        fix.verb = "fix-fit".into();
                        let reply = send_command(identity, &fix)?;
                        if reply.bool_field("ok") == Some(false) {
                            return Err(Error::new(text(
                                &reply,
                                "error",
                                "Wallpaper fit change failed",
                            )));
                        }
                    }
                    let mut command = Command::default();
                    command.verb = ipc_verb.into();
                    command.path = target_path.clone();
                    if kind != "image" {
                        command.poster = target_poster.clone();
                    }
                    command.fit = context.fit.clone();
                    command.monitor_mode = context.monitor_mode.clone();
                    command.output = context.output.clone();
                    command.identity = context.identity.clone();
                    command.settings = context.settings.clone();
                    let reply = send_command(identity, &command)?;
                    if reply.bool_field("ok") == Some(false) {
                        Err(Error::new(text(&reply, "error", "Runtime command failed")))
                    } else {
                        result.reply = status_value(identity);
                        Ok(())
                    }
                };
                if let Err(err) = apply_outcome {
                    if new_prepared_preview.is_some() {
                        let _ = std::fs::remove_file(&target_path);
                        let _ = std::fs::remove_file(&target_poster);
                    }
                    return Err(err);
                }
                if let Some(preview) = new_prepared_preview {
                    result.prepared_preview = preview;
                    result.applied_path = target_path;
                    result.applied_source_path = context.path.clone();
                } else if reused_prepared {
                    result.applied_path = target_path;
                    result.applied_source_path = context.path.clone();
                }
            }
            "fit" => {
                let current = status_value(identity);
                if text(&current, "state", "not-running") != "not-running" {
                    let mut command = Command::default();
                    command.verb = "fit".into();
                    command.fit = context.fit.clone();
                    command.output = context.output.clone();
                    command.identity = context.identity.clone();
                    let reply = send_command(identity, &command)?;
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Live framing update rejected",
                        )));
                    }
                    result.reply = status_value(identity);
                } else {
                    result.reply = current;
                }
            }
            "monitor-mode" => {
                let current = status_value(identity);
                if text(&current, "state", "not-running") != "not-running" {
                    let mut command = Command::default();
                    command.verb = "monitor-mode".into();
                    command.monitor_mode = context.monitor_mode.clone();
                    let reply = send_command(identity, &command)?;
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Monitor mode update rejected",
                        )));
                    }
                    result.reply = status_value(identity);
                } else {
                    result.reply = current;
                }
            }
            "settings" | "live" => {
                let current = status_value(identity);
                if text(&current, "state", "not-running") != "not-running" {
                    let mut command = Command::default();
                    command.verb = "settings".into();
                    command.output = context.output.clone();
                    command.identity = context.identity.clone();
                    command.settings = context.settings.clone();
                    let reply = send_command(identity, &command)?;
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Live output settings rejected",
                        )));
                    }
                    result.reply = status_value(identity);
                } else {
                    result.reply = current;
                }
            }
            "pause" | "resume" | "restore-wallpaper" => {
                let current = status_value(identity);
                if text(&current, "state", "not-running") != "not-running" {
                    let mut command = Command::default();
                    command.verb = action.into();
                    let reply = send_command(identity, &command)?;
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(&reply, "error", "Runtime command failed")));
                    }
                    if action == "restore-wallpaper" && text(&reply, "state", "") == "stopped" {
                        for _ in 0..60 {
                            if !rutova_win::ipc::pipe_present(identity) {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(25));
                        }
                    }
                    result.reply = status_value(identity);
                } else {
                    result.reply = current;
                }
            }
            "playlist" | "next" | "previous" => {
                let current = status_value(identity);
                if text(&current, "state", "not-running") != "not-running" {
                    let mut command = Command::default();
                    command.verb = action.into();
                    command.output = context.output.clone();
                    command.identity = context.identity.clone();
                    if action == "playlist" {
                        command.playlist = context.playlist_id.clone();
                    }
                    let reply = send_command(identity, &command)?;
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(&reply, "error", "Runtime command failed")));
                    }
                    result.reply = status_value(identity);
                } else {
                    return Err(Error::new("Apply a wallpaper before starting a playlist"));
                }
            }
            "analyze" => {
                let (width, height, adapter, refresh, target_monitor) =
                    resolve_analysis_display(context);
                result.plan = media_jobs::optimization_plan(
                    Path::new(&context.path),
                    width,
                    height,
                    &context.preset,
                    adapter,
                    refresh,
                    &context.choice,
                    target_monitor,
                    context.outputs_len(),
                )?;
                result.reply = status_value(identity);
            }
            "convert" => {
                if !context.plan.is_object() {
                    return Err(Error::new("Analyze this source before conversion"));
                }
                let prepared = directory.join("Prepared");
                std::fs::create_dir_all(&prepared)
                    .map_err(|error| Error::new(format!("Prepared directory: {error}")))?;
                let stem = Path::new(&context.path)
                    .file_stem()
                    .map(|value| value.to_string_lossy().to_string())
                    .unwrap_or_default();
                let copy = prepared.join(format!("{stem}-lite-{}.mp4", guid_string()));
                let window_value = window;
                result.preview = {
                    let copy_path = copy.clone();
                    let info = media_jobs::optimize_copy_with_lock(
                        Path::new(&context.path),
                        &copy_path,
                        &context.plan,
                        |percent| unsafe {
                            let _ = PostMessageW(
                                Some(HWND(window_value as *mut core::ffi::c_void)),
                                PROGRESS_MESSAGE,
                                WPARAM(serial as usize),
                                LPARAM(percent as isize),
                            );
                        },
                        &context.cancellation,
                        false,
                    )?;
                    let mut preview = media_jobs::make_preview(
                        &copy_path,
                        &prepared.join(format!("{}.png", guid_string())),
                    )?;
                    let _ = info;
                    preview.set("original_path", context.path.clone());
                    preview.set("optimizer_preset", context.preset.clone());
                    preview
                };
                result.plan = context.plan.clone();
                result.reply = status_value(identity);
            }
            "taskbar-config" => {
                fileio::write_json(&directory.join("taskbar.json"), &context.taskbar.json())?;
                let mut command = Command::default();
                command.verb = "taskbar-config".into();
                command.payload = context.taskbar.json();
                if let Ok(reply) = send_command(identity, &command) {
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Taskbar update failed",
                        )));
                    }
                    result.reply = reply;
                } else if context.taskbar.enabled {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--start")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Launch desktop runtime: {error}")))?;
                    for _ in 0..200 {
                        std::thread::sleep(Duration::from_millis(10));
                        let current = status_value(identity);
                        if text(&current, "state", "not-running") != "not-running" {
                            break;
                        }
                    }
                    result.reply = status_value(identity);
                } else {
                    rutova_win::taskbar::TaskbarController::new().restore();
                    result.reply = status_value(identity);
                }
            }
            "taskbar-restore" => {
                let mut disabled = context.taskbar.clone();
                disabled.enabled = false;
                fileio::write_json(&directory.join("taskbar.json"), &disabled.json())?;
                let mut command = Command::default();
                command.verb = "taskbar-restore".into();
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    rutova_win::taskbar::TaskbarController::new().restore();
                    result.reply = status_value(identity);
                }
            }
            "taskbar-hud-config" => {
                fileio::write_json(
                    &directory.join("taskbar-hud.json"),
                    &context.taskbar_hud.json(),
                )?;
                let mut command = Command::default();
                command.verb = "taskbar-hud-config".into();
                command.payload = context.taskbar_hud.json();
                if let Ok(reply) = send_command(identity, &command) {
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Taskbar Live Stats update failed",
                        )));
                    }
                    result.reply = reply;
                } else if context.taskbar_hud.enabled {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--start")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Launch desktop runtime: {error}")))?;
                    for _ in 0..200 {
                        std::thread::sleep(Duration::from_millis(10));
                        let current = status_value(identity);
                        if text(&current, "state", "not-running") != "not-running" {
                            break;
                        }
                    }
                    result.reply = status_value(identity);
                } else {
                    result.reply = status_value(identity);
                }
            }
            "taskbar-hud-restore" => {
                let mut disabled = context.taskbar_hud.clone();
                disabled.enabled = false;
                fileio::write_json(&directory.join("taskbar-hud.json"), &disabled.json())?;
                let mut command = Command::default();
                command.verb = "taskbar-hud-restore".into();
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    result.reply = status_value(identity);
                }
            }
            "start-menu-config" => {
                fileio::write_json(&directory.join("start-menu.json"), &context.start_menu.json())?;
                let mut command = Command::default();
                command.verb = "start-menu-config".into();
                command.payload = context.start_menu.json();
                if let Ok(reply) = send_command(identity, &command) {
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Start Menu update failed",
                        )));
                    }
                    result.reply = reply;
                } else if context.start_menu.enabled {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--start")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Launch desktop runtime: {error}")))?;
                    for _ in 0..200 {
                        std::thread::sleep(Duration::from_millis(10));
                        let current = status_value(identity);
                        if text(&current, "state", "not-running") != "not-running" {
                            break;
                        }
                    }
                    result.reply = status_value(identity);
                } else {
                    rutova_win::start_menu::StartMenuController::new().restore();
                    result.reply = status_value(identity);
                }
            }
            "start-menu-restore" => {
                let mut disabled = context.start_menu.clone();
                disabled.enabled = false;
                fileio::write_json(&directory.join("start-menu.json"), &disabled.json())?;
                let mut command = Command::default();
                command.verb = "start-menu-restore".into();
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    rutova_win::start_menu::StartMenuController::new().restore();
                    result.reply = status_value(identity);
                }
            }
            "radial-capture-on" | "radial-capture-off" => {
                let mut payload = Json::object();
                payload.set("capturing", action == "radial-capture-on");
                let mut command = Command::default();
                command.verb = "radial-capture".into();
                command.payload = payload;
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    result.reply = status_value(identity);
                }
            }
            "radial-config" | "radial-config-commit" => {
                fileio::write_json(&directory.join("radial-wheel.json"), &context.radial.json())?;
                if action == "radial-config-commit" {
                    let mut cap_payload = Json::object();
                    cap_payload.set("capturing", false);
                    let mut cap_cmd = Command::default();
                    cap_cmd.verb = "radial-capture".into();
                    cap_cmd.payload = cap_payload;
                    let _ = send_command(identity, &cap_cmd);
                }
                let mut command = Command::default();
                command.verb = "radial-config".into();
                command.payload = context.radial.json();
                if let Ok(reply) = send_command(identity, &command) {
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Radial wheel update failed",
                        )));
                    }
                    result.reply = reply;
                } else if context.radial.enabled && context.radial.floating_button {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--start")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Launch desktop runtime: {error}")))?;
                    for _ in 0..200 {
                        std::thread::sleep(Duration::from_millis(10));
                        let current = status_value(identity);
                        if text(&current, "state", "not-running") != "not-running" {
                            break;
                        }
                    }
                    result.reply = status_value(identity);
                } else {
                    result.reply = status_value(identity);
                }
            }
            "radial-toggle" | "radial-open" => {
                fileio::write_json(&directory.join("radial-wheel.json"), &context.radial.json())?;
                let mut command = Command::default();
                command.verb = action.into();
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--radial-open")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Open the app wheel: {error}")))?;
                    for _ in 0..200 {
                        std::thread::sleep(Duration::from_millis(10));
                        let current = status_value(identity);
                        if text(&current, "state", "not-running") != "not-running" {
                            break;
                        }
                    }
                    result.reply = status_value(identity);
                }
            }
            "widgets-config" => {
                fileio::write_json(&directory.join("widgets.json"), &context.widgets.json())?;
                let mut command = Command::default();
                command.verb = "widgets-config".into();
                command.payload = context.widgets.json();
                if let Ok(reply) = send_command(identity, &command) {
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Desktop Widgets update failed",
                        )));
                    }
                    result.reply = reply;
                } else if context.widgets.any_active() {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--start")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Launch desktop runtime: {error}")))?;
                    for _ in 0..200 {
                        std::thread::sleep(Duration::from_millis(10));
                        let current = status_value(identity);
                        if text(&current, "state", "not-running") != "not-running" {
                            break;
                        }
                    }
                    result.reply = status_value(identity);
                } else {
                    result.reply = status_value(identity);
                }
            }
            "widgets-restore" => {
                let mut disabled = context.widgets.clone();
                disabled.enabled = false;
                fileio::write_json(&directory.join("widgets.json"), &disabled.json())?;
                let mut command = Command::default();
                command.verb = "widgets-restore".into();
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    result.reply = status_value(identity);
                }
            }
            _ => return Err(Error::new("unknown UI action")),
        }
        Ok(())
    })();
    if let Err(error) = outcome {
        result.error = error.to_string();
    }
    result
}

impl JobContext {
    fn outputs_len(&self) -> u32 {
        if self.display.is_some() {
            1
        } else {
            0
        }
    }
}

impl App {
    fn prepare_capture(&mut self, page: i32, tab: i32, size: Option<(i32, i32)>) {
        self.still_capture = true;
        unsafe {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(self.window, false);
        }
        self.refresh_zoom();
        if let Some((w, h)) = size {
            self.size_window_to(None, w, h);
        }
        self.refresh_zoom();
        self.page = page.clamp(0, layout::PAGE_COUNT - 1);
        self.inspector_tab = tab.clamp(INSPECTOR_CLOSED, 3);
        if self.page == PAGE_DESKTOP {
            self.desktop_tab = tab.clamp(0, 3);
        }
        self.settings_tab = tab.clamp(0, 4);
        self.widgets_tab = tab.clamp(0, 1);
        self.search_tab = tab.clamp(0, 1);
        self.set_controls();
        self.enabled();
        if std::env::var_os("RUTOVA_UPDATE_URL").is_some() {
            self.available_update = updates::check_from_app();
            if self.available_update.is_some()
                && std::env::var_os("RUTOVA_CAPTURE_UPDATE_MODAL").is_some()
            {
                self.update_modal_open = true;
            }
        }
        match std::env::var("RUTOVA_CAPTURE_PICKER").as_deref() {
            Ok("wheel") => self.open_picker(app_picker::Purpose::Wheel),
            Ok("pause") => self.open_picker(app_picker::Purpose::Pause),
            _ => {}
        }
        self.place();
    }

    fn capture_window(&mut self, path: &Path) -> Result<()> {
        let mut rect = RECT::default();
        unsafe {
            let _ = GetClientRect(self.window, &mut rect);
        }
        let width = (rect.right - rect.left).max(1);
        let height = (rect.bottom - rect.top).max(1);
        let surface =
            Surface::new(width, height).ok_or_else(|| Error::new("Create screenshot surface"))?;
        self.paint(Some(surface.dc));
        let length = (width as usize) * (height as usize) * 4;
        let mut pixels =
            unsafe { std::slice::from_raw_parts(surface.bits as *const u8, length) }.to_vec();
        for alpha in pixels.iter_mut().skip(3).step_by(4) {
            *alpha = 255;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| Error::new(format!("Screenshot folder: {error}")))?;
        }
        imaging::save_png_from_bgra(
            &pixels,
            width as u32,
            height as u32,
            path,
            width as u32,
            height as u32,
        )?;
        Ok(())
    }
}

/// Test pictures can show more screens than this PC has: `RUTOVA_SCREENS=0,0,1920,1080;1920,0,3000,1920`.
fn pretend_screens(real: Vec<OutputMapping>) -> Vec<OutputMapping> {
    let (Ok(list), Some(first)) = (std::env::var("RUTOVA_SCREENS"), real.first()) else {
        return real;
    };
    if list.is_empty() {
        return real;
    }
    list.split(';')
        .enumerate()
        .filter_map(|(index, one)| {
            let sides: Vec<i32> = one.split(',').filter_map(|side| side.parse().ok()).collect();
            let mut screen = first.clone();
            if index > 0 {
                screen.monitor = format!("screen {index}");
                screen.stable_identity = screen.monitor.clone();
                screen.primary = false;
            }
            let bounds = &mut screen.bounds;
            [bounds.left, bounds.top, bounds.right, bounds.bottom] = sides.try_into().ok()?;
            Some(screen)
        })
        .collect()
}

fn runtime_executable() -> Result<PathBuf> {
    let directory = executable()?
        .parent()
        .map(|value| value.to_path_buf())
        .ok_or_else(|| Error::new("Runtime location"))?;
    for name in ["Rutova.Runtime.exe", "RutovaRuntime.exe"] {
        let candidate = directory.join(name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(Error::new(
        "Rutova.Runtime.exe is missing next to the control app",
    ))
}

// Locks

fn all_locked(settings: &WidgetsSettings) -> bool {
    settings.global_locked || (!settings.widgets.is_empty() && settings.widgets.iter().all(|w| w.locked))
}

fn lock_all(settings: &mut WidgetsSettings, lock: bool) {
    settings.global_locked = lock;
    for w in &mut settings.widgets {
        w.locked = lock;
    }
}

/// Turns the lock of one widget; the others stay as they are.
fn turn_lock(settings: &mut WidgetsSettings, index: usize) {
    if settings.global_locked {
        lock_all(settings, true);
        settings.global_locked = false;
    }
    if let Some(w) = settings.widgets.get_mut(index) {
        w.locked = !w.locked;
    }
}

/// Takes over which widgets are locked, and tells whether that changed anything.
fn copy_locks(from: &WidgetsSettings, to: &mut WidgetsSettings) -> bool {
    let mut changed = to.global_locked != from.global_locked;
    to.global_locked = from.global_locked;
    for w in &mut to.widgets {
        if let Some(new) = from.widgets.iter().find(|new| new.uid == w.uid) {
            changed |= w.locked != new.locked;
            w.locked = new.locked;
        }
    }
    changed
}

const ZOOM_STEP: f32 = 0.08;

/// Smallest, automatic and largest interface zoom for a window of this size in unscaled units.
fn zoom_range(w: f32, h: f32) -> (f32, f32, f32) {
    let high = (w / layout::MIN_W).min(h / layout::MIN_H).clamp(1.0, 2.0);
    let fitting = (w / 1160.0).min(h / 620.0).clamp(1.0, 1.6).min(high);
    let automatic = 1.0 + ((fitting - 1.0) / ZOOM_STEP).floor() * ZOOM_STEP;
    (0.9, automatic, high)
}

#[cfg(test)]
mod zoom_tests {
    use super::{all_locked, layout, lock_all, turn_lock, zoom_range, WidgetsSettings};

    #[test]
    fn the_lock_of_all_and_the_lock_of_one_agree() {
        let mut set = WidgetsSettings::starter_pack(1920, 1080);
        assert!(!all_locked(&set));
        set.global_locked = true;
        turn_lock(&mut set, 1);
        assert!(!all_locked(&set) && !set.widgets[1].locked && set.widgets[0].locked);
        turn_lock(&mut set, 1);
        assert!(all_locked(&set));
        lock_all(&mut set, false);
        assert!(!set.global_locked && set.widgets.iter().all(|w| !w.locked));
        lock_all(&mut set, true);
        assert!(set.widgets.iter().all(|w| w.locked));
    }

    #[test]
    fn a_larger_window_gets_a_larger_interface_that_still_fits() {
        for (w, h) in [
            (1920.0, 1001.0),
            (1420.0, 826.0),
            (1040.0, 580.0),
            (2560.0, 1361.0),
            (1366.0, 689.0),
        ] {
            let (low, automatic, high) = zoom_range(w, h);
            assert!(low < automatic && automatic <= high, "{w}x{h}");
            assert!(layout::MIN_W * high <= w + 0.1 && layout::MIN_H * high <= h + 0.1, "{w}x{h}");
        }
        assert!(zoom_range(1920.0, 1001.0).1 > 1.5);
        assert!((1.1..1.4).contains(&zoom_range(1420.0, 826.0).1));
        assert_eq!(zoom_range(1040.0, 580.0).1, 1.0);
    }
}

#[cfg(test)]
mod unicode_tests {
    use super::{clean_pasted_text, decode_char};

    #[test]
    fn surrogate_pairs_become_one_scalar() {
        let mut pending = None;
        assert_eq!(decode_char(0xD83D, &mut pending), None);
        assert_eq!(decode_char(0xDE00, &mut pending), Some('😀'));
        assert_eq!(pending, None);
    }

    #[test]
    fn lone_low_surrogate_is_rejected() {
        let mut pending = None;
        assert_eq!(decode_char(0xDE00, &mut pending), None);
        assert_eq!(decode_char(0x4E2D, &mut pending), Some('中'));
    }

    #[test]
    fn pasted_text_is_single_line_and_bounded() {
        assert_eq!(clean_pasted_text("one\r\ntwo", 20), "one two");
        assert_eq!(clean_pasted_text("abcdef", 4), "abcd");
    }
}

#[cfg(test)]
mod output_selection_tests {
    use super::{selected_output_row, PRIMARY_TARGET};
    use rutova_core::Json;

    #[test]
    fn primary_target_matches_the_primary_runtime_row() {
        let mut row = Json::object();
        row.set("primary", true)
            .set("monitor", r"\?\display#one")
            .set("target", r"\?\display#one");
        assert!(selected_output_row(&row, PRIMARY_TARGET));
    }

    #[test]
    fn concrete_monitor_and_empty_selection_still_match() {
        let mut row = Json::object();
        row.set("primary", false)
            .set("monitor", r"\?\display#two")
            .set("target", r"\?\display#two");
        assert!(selected_output_row(&row, r"\?\display#two"));
        assert!(selected_output_row(&row, ""));
        assert!(!selected_output_row(&row, r"\?\display#one"));
        let unflagged_single = Json::parse(r#"{"primary":false,"monitor":"DISPLAY1","target":"DISPLAY1"}"#).unwrap();
        assert!(super::selected_output_row_in(&unflagged_single, PRIMARY_TARGET, 1));
        assert!(!super::selected_output_row_in(&unflagged_single, PRIMARY_TARGET, 2));
    }
}

#[cfg(test)]
mod wiring_tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn a_widget_snaps_to_the_middle_and_grows_from_its_corner() {
        let work = (0, 0, 1920, 1040);
        assert_eq!(centred((805, 100), (300, 200), work, 10.0), ((810, 100), (true, false)));
        assert_eq!(centred((700, 425), (300, 200), work, 10.0), ((700, 420), (false, true)));
        assert_eq!(resized_to(100, (30.0, 20.0), (300, 200), (900, 900)), 110);
        assert_eq!(resized_to(100, (900.0, 600.0), (300, 200), (360, 900)), 120);
        assert_eq!(resized_to(100, (-300.0, -200.0), (300, 200), (900, 900)), 70);
    }

    #[test]
    fn a_changed_slider_makes_the_look_custom() {
        let mut tb = TaskbarSettings { opacity: 0, corner_radius: 0, ..Default::default() };
        assert!(!taskbar_is_custom(&tb));
        tb.opacity = 20;
        assert!(taskbar_is_custom(&tb));
        let mut sm = StartMenuSettings { opacity: 0, ..Default::default() };
        assert!(!start_is_custom(&sm));
        sm.corner_radius = 4;
        assert!(start_is_custom(&sm));
        assert_eq!(after_removal(4, 1, 4), 3);
        assert_eq!(after_removal(1, 4, 4), 1);
        assert_eq!(after_removal(4, 4, 4), 3);
        assert_eq!(after_removal(0, 0, 0), -1);
        assert!(is_problem("Paused — another Start Menu styler is active"));
        assert!(!is_problem("Active · Clear · Windows size"));
    }

    #[test]
    fn every_placed_control_is_registered_and_wired() {
        let specs = control_specs();
        let mut by_id: std::collections::BTreeMap<i32, Kind> = specs
            .iter()
            .map(|(kind, _, id)| (*id, *kind))
            .collect();
        for index in 0..WallpaperSources::all.len() as i32 {
            by_id.insert(WALLPAPER_SOURCE_BASE + index, Kind::Button);
        }

        let handled_buttons: HashSet<i32> = [
            TAB_WALLPAPER,
            TAB_PLAYLISTS,
            TAB_TOOLS,
            TAB_DESKTOP,
            TAB_SEARCH,
            INSPECTOR_TAB_BASE,
            INSPECTOR_TAB_BASE + 1,
            INSPECTOR_TAB_BASE + 2,
            INSPECTOR_TAB_BASE + 3,
            ZOOM_OUT_BUTTON,
            ZOOM_IN_BUTTON,
            ADJUST_BUTTON,
            DESKTOP_APPLY_BUTTON,
            DESKTOP_UNDO_BUTTON,
            DESKTOP_WHEEL_TAB_BUTTON,
            SPEED_RESET,
            BROWSE,
            APPLY,
            PAUSE_BUTTON,
            STOP_BUTTON,
            REMOVE_ITEM,
            FAVORITE_BUTTON,
            PIN_BUTTON,
            LIBRARY_UP,
            LIBRARY_DOWN,
            REFRESH_STATUS,
            FILTER_ALL,
            FILTER_FAVORITES,
            FILTER_PINNED,
            FIT_FILL,
            FIT_FIT,
            FIT_STRETCH,
            FIT_CENTER,
            layout::PHOTO_ENHANCE,
            layout::MUSIC_MOVES,
            FPS_CAP_NATIVE,
            FPS_CAP_30,
            FPS_CAP_60,
            FPS_CAP_120,
            TRANSITION_OFF,
            TRANSITION_300,
            TRANSITION_500,
            TRANSITION_1000,
            AUDIO_MUTE,
            AUDIO_AUTO_OTHER,
            AUDIO_AUTO_FS,
            layout::RESET_BUTTON,
            STARTUP_BUTTON,
            HOTKEYS_TOGGLE,
            PAUSE_APPS_SAVE,
            PAUSE_APPS_CYCLE,
            SET_DAY_WALLPAPER,
            CLEAR_DAY_WALLPAPER,
            SET_NIGHT_WALLPAPER,
            CLEAR_NIGHT_WALLPAPER,
            PLAYLIST_CREATE,
            PLAYLIST_RENAME,
            PLAYLIST_DELETE,
            PLAYLIST_ADD,
            PLAYLIST_REMOVE,
            PLAYLIST_UP,
            PLAYLIST_DOWN,
            PLAYLIST_SHUFFLE,
            PLAYLIST_LOOP,
            PLAYLIST_START,
            PLAYLIST_PREVIOUS,
            PLAYLIST_NEXT,
            OPTIMIZE_BUTTON,
            CONVERT_BUTTON,
            CANCEL_CONVERSION,
            PLAY_ORIGINAL,
            PLAY_PREPARED,
            REMOVE_PREPARED,
            RELINK_SOURCE,
            UPDATE_BUTTON,
            UPDATE_CHECK,
            APP_FOLDER,
            SETTINGS_FOLDER,
            COPIES_FOLDER,
            CHK_TB_ENABLED,
            BTN_TB_RESTORE,
            BTN_TB_STYLE_BASE,
            BTN_TB_STYLE_BASE + 1,
            BTN_TB_STYLE_BASE + 2,
            BTN_TB_STYLE_BASE + 3,
            BTN_TB_STYLE_BASE + 4,
            CHK_TB_FLOATING,
            CHK_TB_HIDE_BORDER,
            CHK_TB_MAXIMIZED,
            CHK_TB_SECONDS,
            CHK_TB_MIDDLE,
            layout::TOP_BAR_ON,
            BTN_DESKTOP_TAB_TB,
            BTN_DESKTOP_TAB_STATS,
            BTN_DESKTOP_TAB_SM,
            CHK_HUD_ENABLED,
            BTN_HUD_RESET,
            CHK_HUD_CPU,
            CHK_HUD_RAM,
            CHK_HUD_GPU,
            CHK_HUD_NET,
            CHK_HUD_SSD,
            BTN_HUD_RATE_BASE,
            BTN_HUD_RATE_BASE + 1,
            BTN_HUD_RATE_BASE + 2,
            CHK_HUD_COMPACT,
            CHK_HUD_AVOID_WIDGETS,
            CHK_SM_ENABLED,
            BTN_SM_RESTORE,
            BTN_SM_STYLE_BASE,
            BTN_SM_STYLE_BASE + 1,
            BTN_SM_STYLE_BASE + 2,
            BTN_SM_SIZE_BASE,
            BTN_SM_SIZE_BASE + 1,
            BTN_SM_SIZE_BASE + 2,
            CHK_SM_HIDE_REC,
            CHK_SM_HIDE_ALL,
            CHK_SM_HIDE_SEARCH,
            CHK_SM_HIDE_FOOTER,
            CHK_RADIAL_ENABLED,
            BTN_RADIAL_OPEN,
            BTN_RADIAL_MODE_BASE,
            BTN_RADIAL_MODE_BASE + 1,
            BTN_RADIAL_MODE_BASE + 2,
            CHK_RADIAL_FLICK,
            CHK_RADIAL_FLOATING_BTN,
            CHK_RADIAL_HIDE_OVERLAP,
            CHK_RADIAL_HIDE_FULLSCREEN,
            BTN_RADIAL_TRIGGER,
            BTN_RADIAL_ADD_APP,
            BTN_RADIAL_ADD_FOLDER,
            BTN_RADIAL_ITEM_UP,
            BTN_RADIAL_ITEM_REMOVE,
            BTN_RADIAL_RESET,
            TAB_WIDGETS,
            CHK_WGT_ENABLED,
            BTN_WGT_LOCK_ALL,
            BTN_WGT_CAT_ALL,
            BTN_WGT_CAT_BASE,
            BTN_WGT_CAT_BASE + 1,
            BTN_WGT_CAT_BASE + 2,
            BTN_WGT_CAT_BASE + 3,
            BTN_WGT_CAT_BASE + 4,
            BTN_WGT_CAT_TILES,
            BTN_WGT_ADD,
            SETTINGS_TAB_BASE,
            SETTINGS_TAB_BASE + 1,
            SETTINGS_TAB_BASE + 2,
            SETTINGS_TAB_BASE + 3,
            SETTINGS_TAB_BASE + 4,
            WIDGETS_TAB_BASE,
            WIDGETS_TAB_BASE + 1,
            BTN_WGT_STARTER,
            BTN_WGT_TOGGLE_VIS,
            BTN_WGT_REMOVE,
            BTN_WGT_CLEAR_ALL,
            CHK_WGT_LOCK_ONE,
            BTN_WGT_SURF_BASE,
            BTN_WGT_SURF_BASE + 1,
            BTN_WGT_SURF_BASE + 2,
            BTN_WGT_SURF_BASE + 3,
            BTN_WGT_ACCENT_BASE,
            BTN_WGT_ACCENT_BASE + 1,
            BTN_WGT_ACCENT_BASE + 2,
            BTN_WGT_ACCENT_BASE + 3,
            BTN_WGT_ACCENT_BASE + 4,
            BTN_WGT_ACCENT_BASE + 5,
            TASKBAR_CUSTOM,
            START_CUSTOM,
            WIDGET_CUSTOM,
            WIDGET_CHOICE_BASE,
            WIDGET_CHOICE_BASE + 1,
            WIDGET_CHOICE_BASE + 2,
            WIDGET_CHOICE_BASE + 3,
            BTN_RADIAL_CHANGE,
            BTN_WGT_PARAM_BROWSE,
            BTN_WGT_PARAM_RESET,
        ]
        .into_iter()
        .chain(layout::TOP_BAR_PARTS)
        .chain(layout::TOP_BAR_SHAPES)
        .chain((0..WallpaperSources::all.len() as i32).map(|i| WALLPAPER_SOURCE_BASE + i))
        .chain((layout::SEARCH_ON..=layout::SEARCH_CLEAR).filter(|id| ![603, 611, 612].contains(id)))
        .chain(layout::SCREEN_BASE..layout::SCREEN_BASE + layout::MOST_SCREENS as i32)
        .chain(layout::SCREEN_MODE_BASE..layout::SCREEN_MODE_BASE + 3)
        .chain([618, 619, 624, 625, 627, 628, 629, 630])
        .collect();

        let handled_combos: HashSet<i32> = [
            SORT_COMBO,
            PLAYLIST_COMBO,
            PLAYLIST_INTERVAL,
            PRESET_COMBO,
            FULLSCREEN_COMBO,
            FOCUS_COMBO,
            COVERED_COMBO,
            POWER_COMBO,
            OPTIMIZER_PRESET,
            HOTKEY_SCHEME_COMBO,
            AUTO_SWITCH_MODE,
            AUTO_SWITCH_HOURS,
            AUTO_SWITCH_NIGHT_HOUR,
            CMB_RADIAL_ANIM,
            CMB_RADIAL_ADD_PRESET,
            CMB_HUD_CPU_UNIT,
            CMB_HUD_RAM_UNIT,
            CMB_HUD_GPU_UNIT,
            CMB_HUD_NET_UNIT,
            CMB_HUD_SSD_UNIT,
            CMB_WGT_TEXT_MODE,
            CMB_WGT_SNAP,
            layout::SEARCH_ENGINE,
            layout::SEARCH_KEEP,
            layout::SEARCH_GAP,
            layout::SEARCH_THEME,
            layout::SEARCH_HYPER,
            layout::SEARCH_HYPER_KEYS,
            layout::SEARCH_HYPER_TAP,
            layout::SEARCH_SNOOZE,
        ]
        .into_iter()
        .collect();

        let handled_edits: HashSet<i32> = [
            SEARCH_BOX,
            SPEED_VALUE,
            PLAYLIST_NAME,
            PAUSE_APPS_EDIT,
            EDT_WGT_PARAM,
        ]
        .into_iter()
        .collect();

        let handled_sliders: HashSet<i32> = [
            SPEED_SLIDER,
            AUDIO_VOLUME,
            VISUAL_BRIGHTNESS,
            VISUAL_CONTRAST,
            VISUAL_SATURATION,
            VISUAL_HUE,
            VISUAL_SHARPNESS,
            SLD_TB_OPACITY,
            SLD_TB_RADIUS,
            layout::TOP_BAR_DARK.1,
            layout::TOP_BAR_SIZE.1,
            SLD_SM_OPACITY,
            SLD_SM_RADIUS,
            SLD_RADIAL_RADIUS,
            SLD_RADIAL_DWELL,
            SLD_RADIAL_GLASS,
            SLD_WGT_SCALE,
            SLD_WGT_OPACITY,
        ]
        .into_iter()
        .collect();

        let handled_lists: HashSet<i32> = [
            layout::SEARCH_LIST,
            LIBRARY_LIST,
            PLAYLIST_ITEMS,
            RADIAL_ITEMS_LIST,
            TASKBAR_CUSTOM,
            START_CUSTOM,
            WIDGET_CUSTOM,
            WIDGET_CHOICE_BASE,
            WIDGET_CHOICE_BASE + 1,
            WIDGET_CHOICE_BASE + 2,
            WIDGET_CHOICE_BASE + 3,
            BTN_RADIAL_CHANGE,
            SLD_RADIAL_GLASS,
            LST_WGT_CATALOG,
            LST_WGT_ACTIVE,
        ]
        .into_iter()
        .collect();

        for page in 0..layout::PAGE_COUNT {
            for &tab in layout::page_tabs(page) {
                let scene = layout::layout(1580.0, 900.0, page, tab, &[[0, 0, 100, 100]; 8]);
                for placement in scene.controls {
                    let kind = by_id.get(&placement.id).copied().unwrap_or_else(|| {
                        panic!("Placed control {} is not registered in control_specs()", placement.id)
                    });
                    match kind {
                        Kind::Label => {}
                        Kind::Button => assert!(
                            handled_buttons.contains(&placement.id),
                            "Placed button {} has no click handler",
                            placement.id
                        ),
                        Kind::Combo => assert!(
                            handled_combos.contains(&placement.id),
                            "Placed combo {} has no selection handler",
                            placement.id
                        ),
                        Kind::Edit => assert!(
                            handled_edits.contains(&placement.id),
                            "Placed edit {} has no input/commit handler",
                            placement.id
                        ),
                        Kind::Slider => assert!(
                            handled_sliders.contains(&placement.id),
                            "Placed slider {} has no slide handler",
                            placement.id
                        ),
                        Kind::List => assert!(
                            handled_lists.contains(&placement.id),
                            "Placed list {} has no list handler",
                            placement.id
                        ),
                    }
                }
            }
        }
    }

    #[test]
    fn clamp_list_scroll_restores_upper_wallpapers_after_minimize() {
        let top_while_minimized = clamp_list_scroll(0, 3, 4, 1);
        assert_eq!(top_while_minimized, 3);
        let top_after_restore = clamp_list_scroll(top_while_minimized, 3, 4, 5);
        assert_eq!(top_after_restore, 0);
    }

    #[test]
    fn dragging_on_the_desktop_keeps_the_draft() {
        let applied = WidgetsSettings::starter_pack(1920, 1032);
        let mut disk = applied.clone();
        disk.widgets[0].x += 40;
        disk.widgets[1].x += 40;
        let mut draft = applied.clone();
        draft.widgets[0].x = 7;
        draft.widgets[1].opacity_pct = 33;
        let mut now = applied.clone();
        assert!(take_desktop_positions(&mut draft, &mut now, &disk));
        assert_eq!(now, disk);
        assert_eq!(draft.widgets[0].x, 7);
        assert_eq!(draft.widgets[1].x, disk.widgets[1].x);
        assert_eq!(draft.widgets[1].opacity_pct, 33);
        assert!(!take_desktop_positions(&mut draft, &mut now, &disk));
    }

    #[test]
    fn dragged_widgets_stay_on_the_screen() {
        let work = (10, 20, 1900, 1000);
        assert_eq!(dragged_to((100, 100), (50.4, -30.0), (240, 100), work), (150, 70));
        assert_eq!(dragged_to((100, 100), (9000.0, 9000.0), (240, 100), work), (1670, 920));
        assert_eq!(dragged_to((100, 100), (-9000.0, -9000.0), (240, 100), work), (10, 20));
    }

    #[test]
    fn wallpaper_strip_runs_sideways_and_the_playlist_runs_down() {
        let strip = Rect::new(20.0, 400.0, LIBRARY_TILE_W * 5.0, 84.0);
        assert_eq!(list_rows(LIBRARY_LIST, strip), 5);
        assert_eq!(list_entry_at(LIBRARY_LIST, strip, 1.25, 20.0 + LIBRARY_TILE_W * 2.5, 410.0), 3);
        let column = Rect::new(20.0, 100.0, 220.0, PLAYLIST_ROW_HEIGHT * 4.0);
        assert_eq!(list_rows(PLAYLIST_ITEMS, column), 4);
        assert_eq!(list_entry_at(PLAYLIST_ITEMS, column, 0.0, 200.0, 100.0 + PLAYLIST_ROW_HEIGHT * 1.5), 1);
    }

    #[test]
    fn clamp_list_scroll_tracks_selection_and_bounds() {
        assert_eq!(clamp_list_scroll(10, 1, 10, 4), 1);
        assert_eq!(clamp_list_scroll(0, 7, 10, 4), 4);
        assert_eq!(clamp_list_scroll(4, -1, 0, 5), 0);
        assert_eq!(clamp_list_scroll(5, -1, 6, 4), 2);
    }
}

#[cfg(test)]
mod startup_toggle_tests {
    use super::{apply_startup_toggle, startup_status_after_job};
    use rutova_core::Error;
    use std::path::{Path, PathBuf};

    #[test]
    fn looking_for_what_covers_the_window_reaches_all_of_it() {
        let at = super::RECT { left: -1920, top: 40, right: -500, bottom: 904 };
        let points: Vec<_> = super::look_points(at).collect();
        assert_eq!(points.len(), 36);
        assert!(points.iter().all(|p| p.x > at.left && p.x < at.right && p.y > at.top && p.y < at.bottom));
        assert!(points.iter().any(|p| p.x < at.left + 20 && p.y < at.top + 20));
        assert!(points.iter().any(|p| p.x > at.right - 20 && p.y > at.bottom - 20));
    }

    #[test]
    fn startup_status_updates_after_toggle_and_query_without_map() {
        assert_eq!(
            startup_status_after_job("startup-toggle", false, || true),
            Some(true)
        );
        assert_eq!(
            startup_status_after_job("startup-toggle", false, || false),
            Some(false)
        );
        assert_eq!(
            startup_status_after_job("startup-query", false, || true),
            Some(true)
        );
        assert_eq!(
            startup_status_after_job("status", true, || false),
            Some(false)
        );
        assert_eq!(startup_status_after_job("status", false, || true), None);
        assert_eq!(startup_status_after_job("settings", false, || true), None);
    }

    #[test]
    fn apply_startup_toggle_disables_without_requiring_runtime_exe() {
        let mut called = None;
        let res = apply_startup_toggle(
            false,
            || Err(Error::new("runtime missing")),
            |enable, path| {
                called = Some((enable, path.to_path_buf()));
                Ok(())
            },
        );
        assert!(res.is_ok());
        assert_eq!(called, Some((false, PathBuf::new())));
    }

    #[test]
    fn apply_startup_toggle_enables_with_resolved_runtime_and_propagates_errors() {
        let expected = PathBuf::from(r"C:\Program Files\Rutova\Rutova.Runtime.exe");
        let mut seen = None;
        let ok_res = apply_startup_toggle(
            true,
            || Ok(expected.clone()),
            |enable, path| {
                seen = Some((enable, path.to_path_buf()));
                Ok(())
            },
        );
        assert!(ok_res.is_ok());
        assert_eq!(seen, Some((true, expected)));

        let err_res = apply_startup_toggle(
            true,
            || Err(Error::new("missing runtime")),
            |_, _: &Path| Ok(()),
        );
        assert!(err_res.is_err());
    }
}
