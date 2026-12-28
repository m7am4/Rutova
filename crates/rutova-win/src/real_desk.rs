//! What this PC really shows on its taskbar and in Start, for the previews.

use crate::imaging::Still;
use crate::shell_icons::item_icon;
use crate::to_wide;
use rutova_core::Json;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Arc;
use windows::core::{w, IUnknown, Interface, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, DATE_SHORTDATE, TIME_NOSECONDS};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Accessibility::{CUIAutomation8, IUIAutomation, TreeScope_Descendants};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, SHGetKnownFolderItem, KF_FLAG_DEFAULT,
    SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindowRect, SystemParametersInfoW, SPI_GETDESKWALLPAPER,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

const MOST_BUTTONS: usize = 24;
const MOST_PINS: usize = 16;
const MOST_APPS: usize = 32;
const MOST_RECENT: usize = 6;
const ICON: u32 = 48;

#[derive(Clone)]
pub struct Named {
    pub name: String,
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

#[derive(Clone, Default)]
pub struct RealDesk {
    pub bar_wide: f32,
    pub buttons: Vec<BarButton>,
    /// Clock and small icons, on whichever end they are.
    pub tray: Option<(f32, f32)>,
    /// None when Windows does not say what is pinned.
    pub pins: Option<Vec<Named>>,
    pub apps: Vec<Named>,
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

/// The picture Windows itself shows on the desktop.
pub fn windows_wallpaper() -> Option<PathBuf> {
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

struct Com(bool);

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Takes a moment, so it belongs on a thread of its own.
pub fn read() -> RealDesk {
    let _com = Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok());
    let mut desk = RealDesk::default();
    taskbar(&mut desk);
    desk.pins = pinned();
    desk.apps = apps();
    desk.recent = recent();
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
    Named { name, icon: item_icon(id, ICON).map(Arc::new) }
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

/// Some of the installed apps, by name.
fn apps() -> Vec<Named> {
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
    found.retain(|(name, id)| !name.is_empty() && !id.contains("://") && !name.to_lowercase().contains("uninstall"));
    found.sort_by_cached_key(|(name, _)| name.to_lowercase());
    let step = (found.len() / MOST_APPS).max(1);
    let some = found.into_iter().step_by(step).take(MOST_APPS);
    some.map(|(name, id)| Named { name, icon: app_icon(&id) }).collect()
}

/// The files opened last.
fn recent() -> Vec<Named> {
    let Some(folder) = std::env::var_os("APPDATA").map(PathBuf::from) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(folder.join("Microsoft\\Windows\\Recent")) else {
        return Vec::new();
    };
    let mut links: Vec<_> = entries
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|end| end.eq_ignore_ascii_case("lnk")))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    links.sort_by_key(|link| std::cmp::Reverse(link.0));
    links
        .into_iter()
        .map(|(_, path)| (path.file_stem().unwrap_or_default().to_string_lossy().to_string(), path))
        .filter(|(name, _)| name.contains('.') && !name.contains("--"))
        .take(MOST_RECENT)
        .map(|(name, path)| Named { icon: item_icon(&path.to_string_lossy(), ICON).map(Arc::new), name })
        .collect()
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
        assert!(!full_path("%APPDATA%\\a.lnk").contains('%'));
        assert_eq!(full_path("C:\\100%\\a.lnk"), "C:\\100%\\a.lnk");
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
        println!("apps {} with icons {}", desk.apps.len(), desk.apps.iter().filter(|a| a.icon.is_some()).count());
        println!("recent {} with icons {}", desk.recent.len(), desk.recent.iter().filter(|a| a.icon.is_some()).count());
    }
}
