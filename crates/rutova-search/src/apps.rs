//! The apps installed on this PC, and their icons.

use rutova_core::search::{Item, ItemKind};
use rutova_core::Result;
use rutova_win::imaging::Still;
use rutova_win::strings::to_wide;
use std::collections::HashMap;
use windows::core::{Interface, GUID, PCWSTR};
use windows::Win32::Foundation::{HANDLE, SIZE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
    FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_LocalAppData, FOLDERID_Programs, IShellItemImageFactory, SHGetKnownFolderPath,
    KF_FLAG_DEFAULT, SIIGBF_ICONONLY,
};

pub(crate) use rutova_win::app_list::{self, app_item, is_file_path, owned_text, parse, stem, Com};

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

/// Every app of the Start menu's list, sorted by name.
pub fn list() -> Result<Vec<App>> {
    let mut apps: Vec<App> = app_list::list()?
        .into_iter()
        .map(|app| App {
            item: Item { id: format!("app:{}", app.target), title: app.title, kind: ItemKind::App, words: Vec::new() },
            target: app.target,
            store: app.store,
            path: app.path,
        })
        .collect();
    add_file_names(&mut apps);
    Ok(apps)
}

pub(crate) use rutova_win::shell_icons::{to_still, Bitmap};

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
    use rutova_win::app_list::{is_clutter, is_store};
    use std::collections::BTreeSet;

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
