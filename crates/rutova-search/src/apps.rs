//! The apps installed on this PC, and their icons.

use rutova_core::search::{Item, ItemKind};
use rutova_core::{Error, Result};
use rutova_win::imaging::Still;
use rutova_win::strings::to_wide;
use std::collections::{BTreeSet, HashMap};
use std::ffi::c_void;
use windows::core::{Interface, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HANDLE, SIZE, WAIT_OBJECT_0};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::Storage::FileSystem::{
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
    FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
};
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, FOLDERID_CommonPrograms, FOLDERID_LocalAppData, FOLDERID_Programs,
    IEnumShellItems, IShellItem, IShellItem2, IShellItemImageFactory, SHCreateItemFromParsingName,
    SHGetKnownFolderItem, SHGetKnownFolderPath, KF_FLAG_DEFAULT, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
    SIIGBF_ICONONLY,
};

const GONE: &str = "This app is no longer there.";

#[derive(Clone, Debug)]
pub struct App {
    pub item: Item,
    pub target: String,
    pub store: bool,
    pub path: Option<String>,
}

/// Ids of the apps that `open` names, in its order.
pub fn open_apps(apps: &[App], open: &[(String, Option<String>)]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for (program, store) in open {
        let fits = |app: &&App| match store {
            Some(name) if app.store => app.target.to_lowercase() == *name,
            _ => !program.is_empty() && app.path.as_ref().is_some_and(|path| path.to_lowercase() == *program),
        };
        if let Some(app) = apps.iter().filter(fits).min_by_key(|app| app.item.title.len()) {
            if !found.contains(&app.item.id) {
                found.push(app.item.id.clone());
            }
        }
    }
    found
}

/// COM for as long as this lives.
pub(crate) struct Com(bool);

impl Com {
    pub(crate) fn new() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Text that Windows handed over, freed here.
pub(crate) fn owned_text(text: PWSTR) -> String {
    if text.is_null() {
        return String::new();
    }
    let out = String::from_utf16_lossy(unsafe { text.as_wide() });
    unsafe { CoTaskMemFree(Some(text.0 as *const c_void)) };
    out
}

/// The item of an app, or an error when the app is gone.
pub(crate) fn app_item(target: &str) -> Result<IShellItem> {
    if target.is_empty() || target.contains('\0') {
        return Err(Error::new(GONE));
    }
    parse(&format!("shell:AppsFolder\\{target}"))
}

pub(crate) fn parse(name: &str) -> Result<IShellItem> {
    let wide = to_wide(name);
    unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) }.map_err(|_| Error::new(GONE))
}

/// Starts with a drive or a network share.
fn is_file_path(text: &str) -> bool {
    let bytes = text.as_bytes();
    text.starts_with("\\\\") || (bytes.len() > 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\')
}

/// Store apps are named `Name_publisher!App`, with 13 letters and digits for the publisher.
fn is_store(target: &str) -> bool {
    let Some((family, app)) = target.split_once('!') else {
        return false;
    };
    let Some((name, publisher)) = family.rsplit_once('_') else {
        return false;
    };
    !name.is_empty()
        && !app.is_empty()
        && !family.contains('\\')
        && publisher.len() == 13
        && publisher.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// File name without folders and ending, in small letters.
fn stem(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase();
    match file.rsplit_once('.') {
        Some((name, _)) if !name.is_empty() => name.to_string(),
        _ => file,
    }
}

/// Uninstallers, readme files, help and links to websites are not apps.
fn is_clutter(title: &str, target: &str, path: Option<&str>) -> bool {
    if is_store(target) {
        return false;
    }
    let target = target.to_lowercase();
    if target.starts_with("http://") || target.starts_with("https://") {
        return true;
    }
    let title = title.to_lowercase();
    if title.starts_with("uninstall") || title.ends_with(" uninstall") {
        return true;
    }
    let file = path.map(str::to_lowercase).unwrap_or(target);
    let ending = file.rsplit(['\\', '/']).next().and_then(|f| f.rsplit_once('.')).map_or("", |(_, e)| e);
    if ["url", "htm", "html", "mht", "txt", "pdf", "chm", "hlp", "rtf", "md", "xps"].contains(&ending) {
        return true;
    }
    let program = stem(&file);
    let numbered = program.strip_prefix("unins").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if numbered || ["uninstall", "uninstaller", "uninst", "hh"].contains(&program.as_str()) {
        return true;
    }
    if title.contains("read me") || title.contains("release notes") {
        return true;
    }
    let words: Vec<&str> = title.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    words.iter().any(|w| ["readme", "website", "documentation", "manual", "manuals", "docs"].contains(w))
        || words.last() == Some(&"help")
}

/// Adds the program's file name as a word that finds the app, unless several apps share it.
fn add_file_names(apps: &mut [App]) {
    let mut count: HashMap<String, u32> = HashMap::new();
    let names: Vec<Option<String>> = apps
        .iter()
        .map(|app| app.path.as_deref().filter(|p| p.to_lowercase().ends_with(".exe")).map(stem))
        .collect();
    for name in names.iter().flatten() {
        *count.entry(name.clone()).or_default() += 1;
    }
    for (app, name) in apps.iter_mut().zip(names) {
        if let Some(name) = name {
            if count[&name] == 1 && !app.item.title.to_lowercase().contains(&name) {
                app.item.words.push(name);
            }
        }
    }
}

fn read(item: &IShellItem) -> Option<App> {
    let title = owned_text(unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY) }.ok()?).trim().to_string();
    let target = owned_text(unsafe { item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) }.ok()?);
    if title.is_empty() || target.is_empty() {
        return None;
    }
    let store = is_store(&target);
    let path = if store {
        None
    } else {
        item.cast::<IShellItem2>()
            .and_then(|more| unsafe { more.GetString(&PKEY_Link_TargetParsingPath) })
            .ok()
            .map(owned_text)
            .filter(|path| is_file_path(path))
    };
    if is_clutter(&title, &target, path.as_deref()) {
        return None;
    }
    let item = Item { id: format!("app:{target}"), title, kind: ItemKind::App, words: Vec::new() };
    Some(App { item, target, store, path })
}

/// Every app of the Start menu's list, sorted by name.
pub fn list() -> Result<Vec<App>> {
    let _com = Com::new();
    let failed = |_| Error::new("Windows did not give the list of apps.");
    let folder: IShellItem =
        unsafe { SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) }.map_err(failed)?;
    let all: IEnumShellItems = unsafe { folder.BindToHandler(None, &BHID_EnumItems) }.map_err(failed)?;
    let mut seen = BTreeSet::new();
    let mut apps = Vec::new();
    loop {
        let mut some: [Option<IShellItem>; 16] = Default::default();
        let mut got = 0u32;
        unsafe { all.Next(&mut some, Some(&mut got)) }.map_err(failed)?;
        for app in some.iter().flatten().filter_map(read) {
            if seen.insert(app.target.clone()) {
                apps.push(app);
            }
        }
        if (got as usize) < some.len() {
            break;
        }
    }
    add_file_names(&mut apps);
    apps.sort_by_cached_key(|app| (app.item.title.to_lowercase(), app.target.clone()));
    Ok(apps)
}

pub(crate) struct Bitmap(pub(crate) HBITMAP);

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}

/// Makes the picture ready for drawing:
fn premultiply(pixels: &mut [u8]) {
    if pixels.chunks_exact(4).all(|px| px[3] == 0) {
        for px in pixels.chunks_exact_mut(4) {
            px[3] = 255;
        }
        return;
    }
    let straight = pixels.chunks_exact(4).any(|px| px[..3].iter().any(|c| *c > px[3]));
    if straight {
        for px in pixels.chunks_exact_mut(4) {
            let alpha = u16::from(px[3]);
            for colour in &mut px[..3] {
                *colour = ((u16::from(*colour) * alpha + 127) / 255) as u8;
            }
        }
    }
}

pub(crate) fn to_still(bitmap: &Bitmap) -> Option<Still> {
    let mut about = BITMAP::default();
    let got = unsafe {
        GetObjectW(bitmap.0.into(), size_of::<BITMAP>() as i32, Some(&mut about as *mut BITMAP as *mut c_void))
    };
    let (width, height) = (about.bmWidth, about.bmHeight.abs());
    if got == 0 || !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let lines = unsafe {
        let screen = GetDC(None);
        let lines = GetDIBits(
            screen,
            bitmap.0,
            0,
            height as u32,
            Some(pixels.as_mut_ptr() as *mut c_void),
            &mut info,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, screen);
        lines
    };
    if lines != height {
        return None;
    }
    premultiply(&mut pixels);
    Some(Still::new_premultiplied(width as u32, height as u32, pixels))
}

/// The icon of an app, or of a file when `target` is a path.
pub fn icon(target: &str, size: u32) -> Option<Still> {
    let _com = Com::new();
    let item = match app_item(target) {
        Ok(item) => item,
        Err(_) if is_file_path(target) => parse(target).ok()?,
        Err(_) => return None,
    };
    let side = size.clamp(16, 256) as i32;
    let maker: IShellItemImageFactory = item.cast().ok()?;
    let bitmap = Bitmap(unsafe { maker.GetImage(SIZE { cx: side, cy: side }, SIIGBF_ICONONLY) }.ok()?);
    to_still(&bitmap)
}

/// Tells when apps may have been added or removed.
pub struct Watch(Vec<HANDLE>);

// Any thread may wait on these handles
unsafe impl Send for Watch {}

impl Watch {
    pub fn new() -> Self {
        let mut handles = Vec::new();
        let mut add = |id: &GUID, more: &str, deep: bool| {
            let Ok(folder) = (unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }) else {
                return;
            };
            let folder = to_wide(&(owned_text(folder) + more));
            let mut what = FILE_NOTIFY_CHANGE_DIR_NAME;
            if deep {
                what = what | FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
            }
            if let Ok(handle) = unsafe { FindFirstChangeNotificationW(PCWSTR(folder.as_ptr()), deep, what) } {
                handles.push(handle);
            }
        };
        add(&FOLDERID_Programs, "", true);
        add(&FOLDERID_CommonPrograms, "", true);
        add(&FOLDERID_LocalAppData, "\\Packages", false);
        Self(handles)
    }

    /// True once after something changed.
    pub fn changed(&mut self) -> bool {
        let mut any = false;
        self.0.retain(|handle| unsafe {
            if WaitForSingleObject(*handle, 0) != WAIT_OBJECT_0 {
                return true;
            }
            any = true;
            let goes_on = FindNextChangeNotification(*handle).is_ok();
            if !goes_on {
                let _ = FindCloseChangeNotification(*handle);
            }
            goes_on
        });
        any
    }
}

impl Default for Watch {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        for handle in &self.0 {
            unsafe {
                let _ = FindCloseChangeNotification(*handle);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_pc_has_apps_with_unique_ids() {
        let started = std::time::Instant::now();
        let apps = list().unwrap();
        println!("{} apps in {:?}", apps.len(), started.elapsed());
        assert!(apps.len() > 20);
        let ids: BTreeSet<&str> = apps.iter().map(|a| a.item.id.as_str()).collect();
        assert_eq!(ids.len(), apps.len());
        assert!(apps.iter().all(|a| a.item.id == format!("app:{}", a.target) && a.item.kind == ItemKind::App));
        assert!(apps.iter().any(|a| a.store) && apps.iter().any(|a| !a.store && a.path.is_some()));
        assert!(apps.iter().filter(|a| a.store).all(|a| a.path.is_none()));
        let _com = Com::new();
        assert!(apps.iter().all(|a| app_item(&a.target).is_ok()));
        assert!(apps.windows(2).all(|two| two[0].item.title.to_lowercase() <= two[1].item.title.to_lowercase()));
    }

    #[test]
    fn icons_have_the_asked_size_and_are_ready_to_draw() {
        let apps = list().unwrap();
        let store = apps.iter().filter(|a| a.store).take(4);
        for app in apps.iter().filter(|a| a.path.is_some()).take(4).chain(store) {
            let started = std::time::Instant::now();
            let still = icon(&app.target, 48).unwrap();
            println!("icon in {:?}", started.elapsed());
            assert_eq!((still.width, still.height, still.premultiplied), (48, 48, true));
            assert_eq!(still.pixels.len(), 48 * 48 * 4);
            assert!(still.pixels.chunks_exact(4).any(|px| px[3] > 0));
            assert!(still.pixels.chunks_exact(4).all(|px| px[..3].iter().all(|c| *c <= px[3])));
        }
        let program = std::env::current_exe().unwrap();
        assert!(icon(&program.to_string_lossy(), 32).is_some());
        for missing in ["", "Nothing.Here!App", "C:\\nothing here\\at all.exe", "a\0b"] {
            assert!(icon(missing, 32).is_none());
        }
    }

    #[test]
    fn store_names_are_told_from_others() {
        assert!(is_store("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
        for other in ["Chrome", "C:\\a_8wekyb3d8bbwe!b\\x.exe", "Some!App", "steam://rungameid/1", "_8wekyb3d8bbwe!App"] {
            assert!(!is_store(other), "{other}");
        }
    }

    #[test]
    fn clutter_is_left_out_and_apps_stay() {
        let program = Some("C:\\Apps\\thing.exe");
        for (title, target, path) in [
            ("Uninstall Node.js", "x", Some("C:\\Windows\\msiexec.exe")),
            ("Remove Thing", "x", Some("C:\\Thing\\unins000.exe")),
            ("Thing on the Web", "https://thing.com/", None),
            ("Thing Release Notes", "x", Some("C:\\Thing\\ReleaseNotes.html")),
            ("Python Manuals", "x", Some("C:\\Windows\\hh.exe")),
            ("Readme", "x", program),
            ("Thing Help", "x", program),
        ] {
            assert!(is_clutter(title, target, path), "{title}");
        }
        for (title, target, path) in [
            ("Revo Uninstaller", "x", Some("C:\\Revo\\RevoUnin.exe")),
            ("Get Help", "Microsoft.GetHelp_8wekyb3d8bbwe!App", None),
            ("ROB RUN", "steam://rungameid/4262460", None),
            ("Services", "x", Some("C:\\Windows\\system32\\services.msc")),
            ("Help Desk", "x", program),
            ("Uni", "x", Some("C:\\Users\\me\\Documents\\Uni")),
        ] {
            assert!(!is_clutter(title, target, path), "{title}");
        }
    }

    #[test]
    fn only_a_file_name_of_one_app_becomes_a_word() {
        let app = |title: &str, path: &str| App {
            item: Item { id: title.into(), title: title.into(), kind: ItemKind::App, words: Vec::new() },
            target: title.into(),
            store: false,
            path: Some(path.into()),
        };
        let mut apps = [
            app("Word", "C:\\Office\\WINWORD.EXE"),
            app("Prompt One", "C:\\cmd.exe"),
            app("Prompt Two", "C:\\cmd.exe"),
            app("Zen", "C:\\zen.exe"),
        ];
        add_file_names(&mut apps);
        assert_eq!(apps[0].item.words, ["winword"]);
        assert!(apps[1..].iter().all(|a| a.item.words.is_empty()));
    }

    #[test]
    fn pictures_are_multiplied_once() {
        let mut straight = [200, 100, 0, 128, 10, 10, 10, 0];
        premultiply(&mut straight);
        assert_eq!(straight, [100, 50, 0, 128, 0, 0, 0, 0]);
        let mut ready = [100, 50, 0, 128];
        premultiply(&mut ready);
        assert_eq!(ready, [100, 50, 0, 128]);
        let mut solid = [9, 8, 7, 0];
        premultiply(&mut solid);
        assert_eq!(solid, [9, 8, 7, 255]);
    }

    #[test]
    fn a_new_watch_is_quiet_and_lives_on() {
        let mut watch = Watch::new();
        assert!(watch.0.len() >= 2);
        let before = watch.0.len();
        watch.changed();
        assert_eq!(watch.0.len(), before);
    }

    #[test]
    fn open_programs_are_matched_with_their_app() {
        let app = |title: &str, target: &str, store, path: Option<&str>| App {
            item: Item { id: format!("app:{target}"), title: title.into(), kind: ItemKind::App, words: vec![] },
            target: target.into(),
            store,
            path: path.map(String::from),
        };
        let apps = [
            app("Steam Support Center", "s2", false, Some("C:\\Steam\\steam.exe")),
            app("Steam", "s1", false, Some("C:\\Steam\\Steam.exe")),
            app("Claude", "Claude_pzs8sxrjxfjjc!Claude", true, None),
        ];
        let open = [
            ("c:\\apps\\claude.exe".to_string(), Some("claude_pzs8sxrjxfjjc!claude".to_string())),
            ("c:\\steam\\steam.exe".to_string(), None),
            ("c:\\steam\\steam.exe".to_string(), None),
            ("c:\\other.exe".to_string(), None),
            (String::new(), None),
        ];
        assert_eq!(open_apps(&apps, &open), ["app:Claude_pzs8sxrjxfjjc!Claude", "app:s1"]);
        assert!(open_apps(&[], &open).is_empty());
    }
}
