//! What this PC really shows on its taskbar and in Start, for the previews.

use crate::imaging::Still;
use crate::shell_icons::item_icon;
use crate::to_wide;
use crate::habits;
use rutova_core::Json;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;
use windows::core::{w, IUnknown, Interface, GUID, HRESULT, PCWSTR, PWSTR};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetSysColor, COLOR_BACKGROUND, HDC, HMONITOR,
};
use windows::Win32::Globalization::{GetDateFormatEx, GetLocaleInfoEx, GetTimeFormatEx, DATE_SHORTDATE, LOCALE_ITIME, TIME_NOSECONDS};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
use windows::Win32::UI::Accessibility::{CUIAutomation8, IUIAutomation, TreeScope_Descendants};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, DesktopWallpaper, FOLDERID_AppsFolder, IDesktopWallpaper, IEnumShellItems, IShellItem,
    SHGetKnownFolderItem, DWPOS_SPAN, KF_FLAG_DEFAULT,
    SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindowRect, SystemParametersInfoW, SPI_GETDESKWALLPAPER,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

const MOST_BUTTONS: usize = 24;
const MOST_PINS: usize = 16;
const MOST_GROUPS: usize = 8;
const MOST_IN_GROUP: usize = 7;
const MOST_NEW: usize = 3;
const MOST_RECENT: usize = 6;
const DAY: u64 = 86_400;
const ICON: u32 = 48;

#[derive(Clone)]
pub struct Named {
    pub name: String,
    /// What Start writes under it.
    pub note: String,
    pub icon: Option<Arc<Still>>,
}

/// A button on the taskbar; `x` and `w` are counted from its left end, in units of 1/96 inch.
#[derive(Clone)]
pub struct BarButton {
    pub start: bool,
    pub x: f32,
    pub w: f32,
    pub icon: Option<Arc<Still>>,
}

#[derive(Clone)]
pub struct Group {
    pub name: &'static str,
    pub apps: Vec<Named>,
}

#[derive(Clone, Default)]
pub struct RealDesk {
    pub bar_wide: f32,
    pub buttons: Vec<BarButton>,
    /// Clock and small icons, on whichever end they are.
    pub tray: Option<(f32, f32)>,
    /// None when Windows does not say what is pinned.
    pub pins: Option<Vec<Named>>,
    /// All apps the way Start sorts them.
    pub groups: Vec<Group>,
    pub user: String,
    pub recent: Vec<Named>,
}

/// The time and the date as the taskbar writes them.
pub fn clock() -> (String, String) {
    let (mut time, mut date) = ([0u16; 64], [0u16; 64]);
    let (time_len, date_len) = unsafe {
        (
            GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, PCWSTR::null(), Some(&mut time)),
            GetDateFormatEx(PCWSTR::null(), DATE_SHORTDATE, None, PCWSTR::null(), Some(&mut date), PCWSTR::null()),
        )
    };
    let text = |of: &[u16], len: i32| String::from_utf16_lossy(&of[..(len.max(1) - 1) as usize]);
    (text(&time, time_len), text(&date, date_len))
}

/// Whether Windows writes 8:15 PM and not 20:15.
pub fn counts_to_12() -> bool {
    let mut said = [0u16; 8];
    let read = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_ITIME, Some(&mut said)) };
    read > 1 && said[0] == u16::from(b'0')
}

pub fn seconds_to_next_minute() -> u16 {
    60 - unsafe { GetLocalTime() }.wSecond.min(59)
}

/// Left, top, right and bottom of every screen that is on.
fn screens() -> Vec<[i32; 4]> {
    unsafe extern "system" fn note(_: HMONITOR, _: HDC, area: *mut RECT, list: LPARAM) -> BOOL {
        let r = unsafe { *area };
        unsafe { (*(list.0 as *mut Vec<[i32; 4]>)).push([r.left, r.top, r.right, r.bottom]) };
        BOOL(1)
    }
    let mut all: Vec<[i32; 4]> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(note), LPARAM(&mut all as *mut Vec<[i32; 4]> as isize));
    }
    all
}

/// The part of one picture laid over all screens that the main screen shows: x, y, width, height.
fn main_part(picture: (u32, u32), screens: &[[i32; 4]]) -> Option<[u32; 4]> {
    let main = screens.iter().find(|one| one[0] == 0 && one[1] == 0)?;
    let left = screens.iter().map(|one| one[0]).min()?;
    let top = screens.iter().map(|one| one[1]).min()?;
    let wide = (screens.iter().map(|one| one[2]).max()? - left) as f32;
    let tall = (screens.iter().map(|one| one[3]).max()? - top) as f32;
    let (w, h) = (picture.0 as f32, picture.1 as f32);
    if wide < 1.0 || tall < 1.0 || w < 1.0 || h < 1.0 {
        return None;
    }
    let scale = (wide / w).max(tall / h);
    let x = ((w - wide / scale) / 2.0 + (main[0] - left) as f32 / scale).round().clamp(0.0, w - 1.0) as u32;
    let y = ((h - tall / scale) / 2.0 + (main[1] - top) as f32 / scale).round().clamp(0.0, h - 1.0) as u32;
    let part_w = (((main[2] - main[0]) as f32 / scale).round() as u32).clamp(1, picture.0 - x);
    let part_h = (((main[3] - main[1]) as f32 / scale).round() as u32).clamp(1, picture.1 - y);
    Some([x, y, part_w, part_h])
}

fn cut(still: &Still, [x, y, w, h]: [u32; 4]) -> Still {
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for row in y..y + h {
        let from = ((row * still.width + x) * 4) as usize;
        pixels.extend_from_slice(&still.pixels[from..from + (w * 4) as usize]);
    }
    Still::new(w, h, pixels)
}

/// A wallpaper as the main screen shows it. `over_all` means one picture lies over all screens.
pub fn on_main_screen(path: &Path, over_all: bool, most: (u32, u32)) -> Option<Still> {
    let screens = screens();
    if !over_all || screens.len() < 2 {
        return crate::imaging::read_still(path, most.0, most.1).ok();
    }
    let whole = crate::imaging::read_still(path, most.0 * 3, most.1 * 3).ok()?;
    match main_part((whole.width, whole.height), &screens) {
        Some(part) => Some(cut(&whole, part)),
        None => Some(whole),
    }
}

/// The picture Windows shows on the main screen, and whether it lies over all screens.
pub fn windows_wallpaper() -> Option<(PathBuf, bool)> {
    if screens().len() < 2 {
        return known_wallpaper().map(|path| (path, false));
    }
    match main_wallpaper() {
        Some((Some(path), over_all)) if path.is_file() => Some((path, over_all)),
        Some((None, _)) => None,
        // Windows keeps one picture with what all screens show.
        _ => known_wallpaper().map(|path| (path, true)),
    }
}

/// Outer `None`: Windows did not say. Inner `None`: the main screen has a plain colour.
fn main_wallpaper() -> Option<(Option<PathBuf>, bool)> {
    let take = |text: PWSTR| {
        let said = unsafe { text.to_string() }.unwrap_or_default();
        unsafe { CoTaskMemFree(Some(text.0 as *const c_void)) };
        said
    };
    unsafe {
        let api: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).ok()?;
        let over_all = api.GetPosition().is_ok_and(|how| how == DWPOS_SPAN);
        for index in 0..api.GetMonitorDevicePathCount().ok()? {
            let Ok(id) = api.GetMonitorDevicePathAt(index) else { continue };
            let area = api.GetMonitorRECT(PCWSTR(id.0));
            let main = area.is_ok_and(|r| r.left == 0 && r.top == 0 && r.right > 0);
            let picture = if main { api.GetWallpaper(PCWSTR(id.0)).ok() } else { None };
            CoTaskMemFree(Some(id.0 as *const c_void));
            if main {
                let path = take(picture?);
                return Some(((!path.is_empty()).then(|| PathBuf::from(path)), over_all));
            }
        }
    }
    None
}

fn known_wallpaper() -> Option<PathBuf> {
    let mut path = [0u16; 1024];
    unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            path.len() as u32,
            Some(path.as_mut_ptr() as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .ok()?;
    let end = path.iter().position(|unit| *unit == 0)?;
    let path = PathBuf::from(String::from_utf16_lossy(&path[..end]));
    path.is_file().then_some(path)
}

/// How Windows lays its own picture on the desktop.
pub fn windows_fit() -> &'static str {
    let mut said = [0u16; 8];
    let mut size = std::mem::size_of_val(&said) as u32;
    let place = Some(said.as_mut_ptr() as *mut c_void);
    let (key, value) = (w!("Control Panel\\Desktop"), w!("WallpaperStyle"));
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, value, RRF_RT_REG_SZ, None, place, Some(&mut size)) };
    let end = said.iter().position(|unit| *unit == 0).unwrap_or(0);
    fit_name(if read.is_ok() { &said[..end] } else { &[] })
}

fn fit_name(style: &[u16]) -> &'static str {
    match String::from_utf16_lossy(style).as_str() {
        "6" => "fit",
        "2" => "stretch",
        _ => "fill",
    }
}

/// The plain colour behind the picture, red first.
pub fn windows_colour() -> Option<u32> {
    let colour = unsafe { GetSysColor(COLOR_BACKGROUND) };
    Some(colour.swap_bytes() >> 8)
}

/// Windows reads pictures only on a thread that holds this.
pub struct Com(bool);

impl Com {
    pub fn start() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Takes a moment, so it belongs on a thread of its own.
pub fn read() -> RealDesk {
    let _com = Com::start();
    let mut desk = RealDesk::default();
    taskbar(&mut desk);
    desk.pins = pinned();
    let apps = apps();
    desk.groups = groups(&apps);
    desk.recent = recent(&apps);
    desk.user = user();
    desk
}

// Taskbar

fn app_icon(id: &str) -> Option<Arc<Still>> {
    item_icon(&format!("shell:AppsFolder\\{id}"), ICON).or_else(|| item_icon(id, ICON)).map(Arc::new)
}

fn taskbar(desk: &mut RealDesk) -> Option<()> {
    unsafe {
        let bar = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
        let unit = GetDpiForWindow(bar).max(96) as f32 / 96.0;
        let mut whole = RECT::default();
        GetWindowRect(bar, &mut whole).ok()?;
        desk.bar_wide = (whole.right - whole.left) as f32 / unit;
        let place = |at: RECT| ((at.left - whole.left) as f32 / unit, (at.right - at.left) as f32 / unit);
        if let Ok(tray) = FindWindowExW(Some(bar), None, w!("TrayNotifyWnd"), None) {
            let mut at = RECT::default();
            if GetWindowRect(tray, &mut at).is_ok() && at.right > at.left {
                desk.tray = Some(place(at));
            }
        }
        let island: HWND =
            FindWindowExW(Some(bar), None, w!("Windows.UI.Composition.DesktopWindowContentBridge"), None).ok()?;
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
        let all = automation
            .ElementFromHandle(island)
            .and_then(|root| root.FindAll(TreeScope_Descendants, &automation.CreateTrueCondition()?))
            .ok()?;
        for index in 0..all.Length().ok()? {
            let Ok(element) = all.GetElement(index) else { continue };
            let id = element.CurrentAutomationId().map(|id| id.to_string()).unwrap_or_default();
            let start = id == "StartButton";
            let app = id.strip_prefix("Appid: ").map(str::trim);
            if !start && app.is_none() {
                continue;
            }
            let (x, w) = place(element.CurrentBoundingRectangle().unwrap_or_default());
            if w <= 0.0 || desk.buttons.iter().any(|other| (other.x - x).abs() < 4.0) {
                continue;
            }
            desk.buttons.push(BarButton { start, x, w, icon: app.and_then(app_icon) });
            if desk.buttons.len() >= MOST_BUTTONS {
                break;
            }
        }
        desk.buttons.sort_by(|a, b| a.x.total_cmp(&b.x));
        Some(())
    }
}

// Start

const LAYOUT_CLASS: GUID = GUID::from_u128(0x75ab852c_0441_46d4_a205_ef0a33f98255);

const LAYOUT_FACE: GUID = GUID::from_u128(0x0bac4102_61e9_48a5_93dd_d295aba65369);

/// The start of the interface that Windows' own Export-StartLayout uses.
#[repr(C)]
struct LayoutCalls {
    _unknown: [usize; 3],
    export: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
}

fn export(path: PCWSTR) -> Option<()> {
    unsafe {
        let maker: IUnknown = CoCreateInstance(&LAYOUT_CLASS, None, CLSCTX_ALL).ok()?;
        let mut face = std::ptr::null_mut();
        maker.query(&LAYOUT_FACE, &mut face).ok().ok()?;
        let _held = IUnknown::from_raw(face);
        let calls = &**(face as *const *const LayoutCalls);
        (calls.export)(face, path).ok().ok()
    }
}

fn pinned() -> Option<Vec<Named>> {
    let file = std::env::temp_dir().join(format!("rutova-start-{}.json", std::process::id()));
    let wide = to_wide(&file.to_string_lossy());
    let written = export(PCWSTR(wide.as_ptr()));
    let text = std::fs::read_to_string(&file);
    let _ = std::fs::remove_file(&file);
    written?;
    let ids = pinned_ids(&text.ok()?)?;
    Some(ids.iter().take(MOST_PINS).map(|id| named(id)).collect())
}

fn pinned_ids(text: &str) -> Option<Vec<String>> {
    let layout = Json::parse(text.trim_start_matches('\u{feff}')).ok()?;
    let list = layout.array_field("pinnedList")?;
    Some(
        list.iter()
            .filter_map(|pin| {
                let app = pin.str_field("packagedAppId").or_else(|| pin.str_field("desktopAppId"));
                app.map(|id| format!("shell:AppsFolder\\{id}")).or_else(|| pin.str_field("desktopAppLink").map(full_path))
            })
            .collect(),
    )
}

/// Puts the real folders in for names such as %APPDATA%.
fn full_path(path: &str) -> String {
    let Some((name, rest)) = path.strip_prefix('%').and_then(|path| path.split_once('%')) else {
        return path.to_string();
    };
    std::env::var(name).map_or(path.to_string(), |folder| folder + rest)
}

fn named(id: &str) -> Named {
    let wide = to_wide(id);
    let item = unsafe {
        windows::Win32::UI::Shell::SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide.as_ptr()), None)
    };
    let name = item.ok().map(|item| shown_name(&item, true)).unwrap_or_default();
    Named { name, note: String::new(), icon: item_icon(id, ICON).map(Arc::new) }
}

fn shown_name(item: &IShellItem, nice: bool) -> String {
    let which = if nice { SIGDN_NORMALDISPLAY } else { SIGDN_PARENTRELATIVEPARSING };
    let text: PWSTR = match unsafe { item.GetDisplayName(which) } {
        Ok(text) if !text.is_null() => text,
        _ => return String::new(),
    };
    let out = String::from_utf16_lossy(unsafe { text.as_wide() });
    unsafe { CoTaskMemFree(Some(text.0 as *const c_void)) };
    out
}

/// Name and id of the installed apps.
fn apps() -> Vec<(String, String)> {
    let all = || -> windows::core::Result<Vec<(String, String)>> {
        let folder: IShellItem = unsafe { SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) }?;
        let list: IEnumShellItems = unsafe { folder.BindToHandler(None, &BHID_EnumItems) }?;
        let mut found = Vec::new();
        loop {
            let mut some: [Option<IShellItem>; 16] = Default::default();
            let mut got = 0u32;
            unsafe { list.Next(&mut some, Some(&mut got)) }?;
            found.extend(some.iter().flatten().map(|item| (shown_name(item, true), shown_name(item, false))));
            if (got as usize) < some.len() {
                break;
            }
        }
        Ok(found)
    };
    let mut found = all().unwrap_or_default();
    found.retain(|(name, _)| !name.is_empty());
    found.sort_by_cached_key(|(name, _)| name.to_lowercase());
    found
}

const OTHER: &str = "Other";

/// Start's own number for the kind of an app.
fn group_name(kind: Option<u32>) -> &'static str {
    match kind {
        Some(1) => "Accessibility",
        Some(2 | 13) => "Productivity",
        Some(3) => "Games",
        Some(5) => "Security",
        Some(6) => "Personalization",
        Some(7) => "Photo & Video",
        Some(8) => "Social",
        Some(9) => "Utilities & Tools",
        Some(15) => "Developer Tools",
        Some(16) => "Entertainment",
        Some(17) => "Music",
        _ => OTHER,
    }
}

fn kind_of(id: &str) -> Option<u32> {
    let sort = if id.contains('!') { 'P' } else { 'W' };
    let path = to_wide(&format!("Software\\Microsoft\\Windows\\CurrentVersion\\Start\\TileProperties\\{sort}~{id}"));
    let (mut kind, mut size) = (0u32, 4u32);
    let place = Some(&mut kind as *mut u32 as *mut c_void);
    let read = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()), w!("Category"), RRF_RT_REG_DWORD, None, place, Some(&mut size))
    };
    read.is_ok().then_some(kind)
}

/// How much an app was used lately, and how long ago in days.
#[derive(Clone, Copy)]
struct Use(f64, f64);

const NEVER: Use = Use(0.0, f64::INFINITY);

impl Use {
    fn weight(self) -> f64 {
        (self.0 + 0.01) / (1.0 + self.1 / 7.0)
    }
}

/// Puts every app in its group; groups of one or two apps join the others, as in Start.
fn sorted<'a>(apps: impl Iterator<Item = (&'a str, Use, &'static str)>) -> Vec<(&'static str, Vec<&'a str>)> {
    let mut groups: Vec<(&'static str, Vec<(&str, Use)>)> = Vec::new();
    for (id, used, name) in apps {
        match groups.iter_mut().find(|group| group.0 == name) {
            Some(group) => group.1.push((id, used)),
            None => groups.push((name, vec![(id, used)])),
        }
    }
    let (mut groups, small): (Vec<_>, Vec<_>) = groups.into_iter().partition(|(name, apps)| *name == OTHER || apps.len() > 2);
    let left: Vec<_> = small.into_iter().flat_map(|(_, apps)| apps).collect();
    match groups.iter_mut().find(|group| group.0 == OTHER) {
        Some(other) => other.1.extend(left),
        None if !left.is_empty() => groups.push((OTHER, left)),
        None => {}
    }
    for (_, apps) in &mut groups {
        apps.sort_by(|a, b| b.1.weight().total_cmp(&a.1.weight()));
    }
    let last = |apps: &[(&str, Use)]| apps.iter().map(|app| app.1 .1).fold(f64::INFINITY, f64::min);
    groups.sort_by(|a, b| last(&a.1).total_cmp(&last(&b.1)).then(b.1.len().cmp(&a.1.len())));
    groups.into_iter().map(|(name, apps)| (name, apps.into_iter().map(|app| app.0).collect())).collect()
}

fn groups(apps: &[(String, String)]) -> Vec<Group> {
    let used = habits::seen(apps.iter().map(|(_, id)| (&**id, &**id)));
    let now = SystemTime::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_secs()) as i64;
    let known = |id: &str| used.get(id).map_or(NEVER, |used| Use(used.count, (now - used.last).max(0) as f64 / DAY as f64));
    let kinds = apps.iter().map(|(_, id)| (&**id, known(id), group_name(kind_of(id))));
    sorted(kinds)
        .into_iter()
        .take(MOST_GROUPS)
        .map(|(name, ids)| Group {
            name,
            apps: ids
                .into_iter()
                .take(MOST_IN_GROUP)
                .map(|id| Named { name: String::new(), note: String::new(), icon: app_icon(id) })
                .collect(),
        })
        .collect()
}

fn user() -> String {
    let mut name = [0u16; 256];
    let mut size = name.len() as u32;
    let known = unsafe { GetUserNameExW(NameDisplay, Some(PWSTR(name.as_mut_ptr())), &mut size) };
    if known && size > 0 {
        return String::from_utf16_lossy(&name[..size as usize]);
    }
    std::env::var("USERNAME").unwrap_or_default()
}

/// How long ago, as Start says it.
fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => "Just now".into(),
        60..3600 => format!("{}m ago", seconds / 60),
        3600..DAY => format!("{}h ago", seconds / 3600),
        _ if seconds < 2 * DAY => "Yesterday".into(),
        _ => format!("{}d ago", seconds / DAY),
    }
}

fn age(time: std::io::Result<SystemTime>) -> Option<u64> {
    Some(time.ok()?.elapsed().unwrap_or_default().as_secs())
}

fn shortcuts(folder: &Path, deep: u8, found: &mut Vec<(String, u64)>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            if deep > 0 {
                shortcuts(&path, deep - 1, found);
            }
        } else if let Some(age) = entry.metadata().ok().and_then(|about| age(about.created())) {
            found.push((path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase(), age));
        }
    }
}

/// The apps that came last.
fn new_apps(apps: &[(String, String)]) -> Vec<Named> {
    let folder = |name: &str| std::env::var_os(name).map(PathBuf::from).unwrap_or_default();
    let mut links = Vec::new();
    for start in ["APPDATA", "ProgramData"] {
        shortcuts(&folder(start).join("Microsoft\\Windows\\Start Menu\\Programs"), 3, &mut links);
    }
    let packages = folder("LOCALAPPDATA").join("Packages");
    let mut new: Vec<_> = apps
        .iter()
        .filter_map(|(name, id)| {
            let came = match id.split_once('!') {
                Some((family, _)) => age(std::fs::metadata(packages.join(family)).ok()?.created())?,
                None => links.iter().filter(|link| link.0 == name.to_lowercase()).map(|link| link.1).min()?,
            };
            (came < 7 * DAY).then_some((came, name, id))
        })
        .collect();
    new.sort_by_key(|app| app.0);
    new.into_iter()
        .take(MOST_NEW)
        .map(|(_, name, id)| Named { name: name.clone(), note: "Recently added".into(), icon: app_icon(id) })
        .collect()
}

/// New apps and the files opened last.
fn recent(apps: &[(String, String)]) -> Vec<Named> {
    let mut shown = new_apps(apps);
    let folder = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
    let mut links: Vec<_> = std::fs::read_dir(folder.join("Microsoft\\Windows\\Recent"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|end| end.eq_ignore_ascii_case("lnk")))
        .filter_map(|entry| Some((age(entry.metadata().ok()?.modified())?, entry.path())))
        .collect();
    links.sort_by_key(|link| link.0);
    let files = links
        .into_iter()
        .map(|(age, path)| (path.file_stem().unwrap_or_default().to_string_lossy().to_string(), age, path))
        .filter(|(name, ..)| name.contains('.') && !name.contains("--"))
        .take(MOST_RECENT - shown.len());
    shown.extend(files.map(|(name, age, path)| Named {
        icon: item_icon(&path.to_string_lossy(), ICON).map(Arc::new),
        note: ago(age),
        name,
    }));
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_apps_are_read_from_what_windows_writes() {
        let text = r#"{"pinnedList":[{"packagedAppId":"A_b!App"},{"desktopAppId":"Code"},{"desktopAppLink":"C:\\x.lnk"},{"new":1}]}"#;
        assert_eq!(pinned_ids(text).unwrap(), ["shell:AppsFolder\\A_b!App", "shell:AppsFolder\\Code", "C:\\x.lnk"]);
        assert_eq!(pinned_ids(r#"{"pinnedList":[]}"#).unwrap().len(), 0);
        assert!(pinned_ids("nothing").is_none());
        let fit = |style: &str| fit_name(&style.encode_utf16().collect::<Vec<_>>());
        assert_eq!([fit("10"), fit("6"), fit("2"), fit("22"), fit("")], ["fill", "fit", "stretch", "fill", "fill"]);
        assert!(!full_path("%APPDATA%\\a.lnk").contains('%'));
        assert_eq!(full_path("C:\\100%\\a.lnk"), "C:\\100%\\a.lnk");
    }

    #[test]
    fn two_screens_do_not_share_one_preview() {
        let side_by_side = [[0, 0, 1920, 1080], [1920, 0, 3840, 1080]];
        assert_eq!(main_part((3840, 1080), &side_by_side), Some([0, 0, 1920, 1080]));
        let main_on_the_right = [[-1920, 0, 0, 1080], [0, 0, 1920, 1080]];
        assert_eq!(main_part((1920, 540), &main_on_the_right), Some([960, 0, 960, 540]));
        // A picture taller than the screens together loses the same above and below.
        assert_eq!(main_part((3840, 2160), &side_by_side), Some([0, 540, 1920, 1080]));
        assert_eq!(main_part((100, 100), &[]), None);

        let two = Still::new(2, 1, vec![1, 1, 1, 255, 9, 9, 9, 255]);
        let right = cut(&two, [1, 0, 1, 1]);
        assert_eq!((right.width, right.height, right.pixels), (1, 1, vec![9, 9, 9, 255]));
    }

    #[test]
    fn a_picture_can_be_read_on_a_thread_of_its_own() {
        let path = std::env::temp_dir().join(format!("rutova-thread-{}.png", std::process::id()));
        let read = {
            let path = path.clone();
            std::thread::spawn(move || {
                let _com = Com::start();
                crate::imaging::save_png_from_bgra(&[200; 16], 2, 2, &path, 2, 2).unwrap();
                crate::imaging::read_still(&path, 64, 64).map(|still| (still.width, still.height)).unwrap()
            })
            .join()
        };
        let _ = std::fs::remove_file(&path);
        assert_eq!(read.unwrap(), (2, 2));
    }

    #[test]
    fn apps_are_grouped_the_way_start_does_it() {
        let app = |id, used, kind| (id, if used > 0.0 { Use(used, 10.0 - used) } else { NEVER }, group_name(kind));
        let all = [
            app("word", 1.0, Some(13)),
            app("brave", 9.0, Some(2)),
            app("files", 4.0, Some(13)),
            app("chat", 2.0, Some(8)),
            app("odd", 1.0, None),
            app("snip", 1.0, Some(9)),
            app("clock", 0.0, Some(9)),
            app("sums", 0.0, Some(9)),
        ];
        let groups = sorted(all.into_iter());
        assert_eq!(groups[0], ("Productivity", vec!["brave", "files", "word"]));
        assert_eq!(groups[1], ("Other", vec!["chat", "odd"]));
        assert_eq!(groups[2].0, "Utilities & Tools");
        assert_eq!((ago(5), ago(7300), ago(100_000)), ("Just now".into(), "2h ago".into(), "Yesterday".into()));
    }

    #[test]
    #[ignore = "reads this PC"]
    fn live_what_this_pc_shows() {
        let started = std::time::Instant::now();
        let desk = read();
        println!("in {:?}, bar {} tray {:?}", started.elapsed(), desk.bar_wide, desk.tray);
        for b in &desk.buttons {
            println!("{} {:.0} {:.0} icon {}", b.start, b.x, b.w, b.icon.is_some());
        }
        println!("pins {:?}", desk.pins.as_ref().map(Vec::len));
        println!("user {}", desk.user);
        for group in &desk.groups {
            println!("{}: {} with icons {}", group.name, group.apps.len(), group.apps.iter().filter(|a| a.icon.is_some()).count());
        }
        for one in &desk.recent {
            println!("recent {} ({})", one.name, one.note);
        }
        let apps = apps();
        let used = habits::read(apps.iter().map(|(_, id)| (&**id, &**id)));
        for (name, id) in &apps {
            println!("app {:?} {:.1} {name} [{id}]", kind_of(id), used.get(id).map_or(0.0, |u| u.count));
        }
        println!("recent {} with icons {}", desk.recent.len(), desk.recent.iter().filter(|a| a.icon.is_some()).count());
    }
}
