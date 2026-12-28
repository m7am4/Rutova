//! The apps installed on this PC.

use crate::strings::to_wide;
use rutova_core::{Error, Result};
use std::collections::BTreeSet;
use std::ffi::c_void;
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2, SHCreateItemFromParsingName,
    SHGetKnownFolderItem, KF_FLAG_DEFAULT, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};

const GONE: &str = "This app is no longer there.";

/// How an app of the Start menu's list is written where a path is expected.
pub const START_APP: &str = "shell:AppsFolder\\";

#[derive(Clone, Debug)]
pub struct Installed {
    pub title: String,
    pub target: String,
    pub store: bool,
    pub path: Option<String>,
}

/// COM for as long as this lives.
pub struct Com(bool);

impl Com {
    pub fn new() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok())
    }
}

impl Default for Com {
    fn default() -> Self {
        Self::new()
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
pub fn owned_text(text: PWSTR) -> String {
    if text.is_null() {
        return String::new();
    }
    let out = String::from_utf16_lossy(unsafe { text.as_wide() });
    unsafe { CoTaskMemFree(Some(text.0 as *const c_void)) };
    out
}

/// The item of an app, or an error when the app is gone.
pub fn app_item(target: &str) -> Result<IShellItem> {
    if target.is_empty() || target.contains('\0') {
        return Err(Error::new(GONE));
    }
    parse(&format!("shell:AppsFolder\\{target}"))
}

pub fn parse(name: &str) -> Result<IShellItem> {
    let wide = to_wide(name);
    unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) }.map_err(|_| Error::new(GONE))
}

/// Starts with a drive or a network share.
pub fn is_file_path(text: &str) -> bool {
    let bytes = text.as_bytes();
    text.starts_with("\\\\") || (bytes.len() > 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\')
}

/// Store apps are named `Name_publisher!App`, with 13 letters and digits for the publisher.
pub fn is_store(target: &str) -> bool {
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
pub fn stem(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase();
    match file.rsplit_once('.') {
        Some((name, _)) if !name.is_empty() => name.to_string(),
        _ => file,
    }
}

/// Uninstallers, readme files, help and links to websites are not apps.
pub fn is_clutter(title: &str, target: &str, path: Option<&str>) -> bool {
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

fn read(item: &IShellItem) -> Option<Installed> {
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
    Some(Installed { title, target, store, path })
}

/// Every app of the Start menu's list, sorted by name.
pub fn list() -> Result<Vec<Installed>> {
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
    apps.sort_by_cached_key(|app| (app.title.to_lowercase(), app.target.clone()));
    Ok(apps)
}
