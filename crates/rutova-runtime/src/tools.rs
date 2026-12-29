//! Which of Rutova's desktop tools are on, and what that means for the runtime.

use rutova_core::radial::RadialSettings;
use rutova_core::start_menu::StartMenuSettings;
use rutova_core::taskbar::TaskbarSettings;
use rutova_core::taskbar_hud::TaskbarHudSettings;
use rutova_core::top_bar::TopBarSettings;
use rutova_core::widgets::WidgetsSettings;
use rutova_core::{Json, Result};
use rutova_win::fileio;
use std::path::Path;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DesktopTools {
    pub taskbar: bool,
    pub start_menu: bool,
    pub live_stats: bool,
    pub app_wheel: bool,
    pub widgets: bool,
    pub search: bool,
    pub top_bar: bool,
}

impl DesktopTools {
    /// Reads the saved settings.
    pub fn saved(directory: &Path) -> Self {
        fn on<T>(path: &Path, parse: fn(&Json) -> Result<T>, enabled: fn(&T) -> bool) -> bool {
            path.is_file()
                && fileio::read_json(path, fileio::MESSAGE_LIMIT)
                    .and_then(|value| parse(&value))
                    .is_ok_and(|settings| enabled(&settings))
        }
        let file = |name: &str| directory.join(name);
        Self {
            taskbar: on(&file("taskbar.json"), TaskbarSettings::parse, |s| s.enabled),
            start_menu: on(&file("start-menu.json"), StartMenuSettings::parse, |s| s.enabled),
            live_stats: on(&file("taskbar-hud.json"), TaskbarHudSettings::parse, |s| s.enabled),
            app_wheel: on(&file("radial-wheel.json"), RadialSettings::parse, |s| s.enabled),
            widgets: on(&file("widgets.json"), WidgetsSettings::parse, |s| s.any_active()),
            search: crate::search_host::saved_settings(directory).enabled,
            top_bar: on(&file("top-bar.json"), TopBarSettings::parse, |s| s.enabled),
        }
    }

    pub fn any(self) -> bool {
        self.taskbar
            || self.start_menu
            || self.live_stats
            || self.app_wheel
            || self.widgets
            || self.search
            || self.top_bar
    }
}

/// After signing in the runtime stays only when it has something to do.
pub fn stays_after_sign_in(wallpaper: bool, tools: DesktopTools) -> bool {
    wallpaper || tools.any()
}

/// "restore-wallpaper" leaves the tools running.
pub fn stays_after(verb: &str, tools: DesktopTools) -> bool {
    verb == "restore-wallpaper" && tools.any()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn each_tool() -> [DesktopTools; 7] {
        let off = DesktopTools::default();
        [
            DesktopTools { taskbar: true, ..off },
            DesktopTools { start_menu: true, ..off },
            DesktopTools { live_stats: true, ..off },
            DesktopTools { app_wheel: true, ..off },
            DesktopTools { widgets: true, ..off },
            DesktopTools { search: true, ..off },
            DesktopTools { top_bar: true, ..off },
        ]
    }

    #[test]
    fn sign_in_needs_a_wallpaper_or_one_tool() {
        assert!(!stays_after_sign_in(false, DesktopTools::default()));
        assert!(stays_after_sign_in(true, DesktopTools::default()));
        for tools in each_tool() {
            assert!(stays_after_sign_in(false, tools), "{tools:?}");
        }
    }

    #[test]
    fn restoring_the_wallpaper_keeps_the_tools() {
        assert!(!stays_after("restore-wallpaper", DesktopTools::default()));
        for tools in each_tool() {
            assert!(stays_after("restore-wallpaper", tools), "{tools:?}");
            assert!(!stays_after("restore", tools));
            assert!(!stays_after("stop", tools));
        }
    }

    #[test]
    fn only_search_is_on_without_files() {
        let directory =
            std::env::temp_dir().join(format!("rutova-tools-test-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let search_only = DesktopTools {
            search: true,
            ..DesktopTools::default()
        };
        assert_eq!(DesktopTools::saved(&directory), search_only);
        std::fs::write(directory.join("search.json"), "{ half a fi").unwrap();
        assert_eq!(DesktopTools::saved(&directory), search_only);
        std::fs::write(directory.join("search.json"), r#"{"enabled":false}"#).unwrap();
        assert_eq!(DesktopTools::saved(&directory), DesktopTools::default());
        std::fs::remove_dir_all(&directory).unwrap();
    }
}
