//! The menu bar at the top of the screen: its settings and its menus.

use crate::json::Json;
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopBarSettings {
    pub enabled: bool,
    pub darkness: u8,
    pub menus: bool,
    pub signs: bool,
    pub every_screen: bool,
}

impl Default for TopBarSettings {
    fn default() -> Self {
        Self { enabled: false, darkness: 40, menus: true, signs: true, every_screen: true }
    }
}

impl TopBarSettings {
    pub fn parse(value: &Json) -> Result<Self> {
        if !value.is_object() {
            return Err(Error::new("top bar settings must be an object"));
        }
        let new = Self::default();
        let on = |key: &str, other: bool| value.bool_field(key).unwrap_or(other);
        Ok(Self {
            enabled: on("enabled", new.enabled),
            darkness: value.num_field("darkness").map_or(new.darkness, |part| part.clamp(0.0, 100.0) as u8),
            menus: on("menus", new.menus),
            signs: on("signs", new.signs),
            every_screen: on("every_screen", new.every_screen),
        })
    }

    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("schema", 1)
            .set("enabled", self.enabled)
            .set("darkness", f64::from(self.darkness))
            .set("menus", self.menus)
            .set("signs", self.signs)
            .set("every_screen", self.every_screen);
        value
    }
}

// Menus

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    Rutova,
    App,
    File,
    Edit,
    View,
    Window,
}

pub const CTRL: u8 = 1;
pub const SHIFT: u8 = 2;
pub const WIN: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Held keys and the key to press in the app in front.
    Keys(u8, u16),
    Open(&'static str),
    Rutova,
    Taskbar,
    TaskManager,
    Sleep,
    Restart,
    ShutDown,
    SignOut,
    Lock,
    Hide,
    HideOthers,
    Quit,
    Zoom,
    Front(isize),
}

impl Act {
    /// These end what the user is doing, so they ask first.
    pub fn asks(self) -> bool {
        matches!(self, Act::Restart | Act::ShutDown | Act::SignOut)
    }

    pub fn needs_app(self) -> bool {
        matches!(self, Act::Keys(..) | Act::Hide | Act::HideOthers | Act::Quit | Act::Zoom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub keys: &'static str,
    pub act: Act,
}

/// The menus in the bar. The desktop has only the ones that make sense there.
pub fn menus(app: bool, all: bool) -> &'static [Menu] {
    match (all, app) {
        (false, _) => &[Menu::Rutova, Menu::App],
        (true, true) => &[Menu::Rutova, Menu::App, Menu::File, Menu::Edit, Menu::View, Menu::Window],
        (true, false) => &[Menu::Rutova, Menu::App, Menu::Window],
    }
}

/// `None` is a line between two groups.
pub fn lines(menu: Menu, app: Option<&str>, open: &[(isize, String)]) -> Vec<Option<Line>> {
    let line = |text: &str, keys: &'static str, act: Act| Some(Line { text: text.into(), keys, act });
    let key = |text: &str, keys: &'static str, held: u8, sign: char| line(text, keys, Act::Keys(held, sign as u16));
    match menu {
        Menu::Rutova => vec![
            line("About This PC", "", Act::Open("ms-settings:about")),
            line("Windows Settings…", "Win+I", Act::Open("ms-settings:")),
            line("Microsoft Store…", "", Act::Open("ms-windows-store:")),
            None,
            line("Open Rutova", "", Act::Rutova),
            line("Show Taskbar", "", Act::Taskbar),
            line("Force Quit…", "", Act::TaskManager),
            None,
            line("Sleep", "", Act::Sleep),
            line("Restart…", "", Act::Restart),
            line("Shut Down…", "", Act::ShutDown),
            None,
            line("Lock Screen", "Win+L", Act::Lock),
            line("Sign Out…", "", Act::SignOut),
        ],
        Menu::App => match app {
            Some(name) => vec![
                line(&format!("Hide {name}"), "", Act::Hide),
                line("Hide Others", "", Act::HideOthers),
                None,
                line(&format!("Quit {name}"), "Alt+F4", Act::Quit),
            ],
            None => vec![
                line("Open Files", "Win+E", Act::Open("explorer.exe")),
                line("Change Wallpaper…", "", Act::Rutova),
                line("Display Settings…", "", Act::Open("ms-settings:display")),
            ],
        },
        Menu::File => vec![
            key("New", "Ctrl+N", CTRL, 'N'),
            key("Open…", "Ctrl+O", CTRL, 'O'),
            None,
            key("Save", "Ctrl+S", CTRL, 'S'),
            key("Save As…", "Ctrl+Shift+S", CTRL | SHIFT, 'S'),
            None,
            key("Print…", "Ctrl+P", CTRL, 'P'),
            key("Close Tab", "Ctrl+W", CTRL, 'W'),
        ],
        Menu::Edit => vec![
            key("Undo", "Ctrl+Z", CTRL, 'Z'),
            key("Redo", "Ctrl+Y", CTRL, 'Y'),
            None,
            key("Cut", "Ctrl+X", CTRL, 'X'),
            key("Copy", "Ctrl+C", CTRL, 'C'),
            key("Paste", "Ctrl+V", CTRL, 'V'),
            key("Select All", "Ctrl+A", CTRL, 'A'),
            None,
            key("Find…", "Ctrl+F", CTRL, 'F'),
        ],
        Menu::View => vec![
            line("Zoom In", "Ctrl++", Act::Keys(CTRL, 0xBB)),
            line("Zoom Out", "Ctrl+-", Act::Keys(CTRL, 0xBD)),
            key("Actual Size", "Ctrl+0", CTRL, '0'),
            None,
            line("Full Screen", "F11", Act::Keys(0, 0x7A)),
        ],
        Menu::Window => {
            let mut all = Vec::new();
            if app.is_some() {
                all.extend([
                    line("Minimize", "", Act::Hide),
                    line("Zoom", "", Act::Zoom),
                    None,
                    line("Left Half", "Win+Left", Act::Keys(WIN, 0x25)),
                    line("Right Half", "Win+Right", Act::Keys(WIN, 0x27)),
                ]);
            }
            if !open.is_empty() && !all.is_empty() {
                all.push(None);
            }
            all.extend(open.iter().map(|(window, title)| line(title, "", Act::Front(*window))));
            if all.is_empty() {
                all.push(line("Show Desktop", "Win+D", Act::Keys(WIN, 'D' as u16)));
            }
            all
        }
    }
}

/// Cuts a long title and marks the cut.
pub fn shorter(text: &str, most: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= most {
        return text.into();
    }
    let cut: String = text.chars().take(most.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_as_they_were_saved() {
        let set = TopBarSettings { enabled: true, darkness: 75, menus: false, signs: false, every_screen: false };
        assert_eq!(TopBarSettings::parse(&set.json()).unwrap(), set);
        assert_eq!(TopBarSettings::parse(&Json::object()).unwrap(), TopBarSettings::default());
        assert!(TopBarSettings::parse(&Json::Null).is_err() && !TopBarSettings::default().enabled);
    }

    #[test]
    fn menus_fit_what_is_in_front() {
        assert_eq!(menus(true, true).len(), 6);
        assert!(!menus(false, true).contains(&Menu::Edit) && menus(true, false).len() == 2);
        for menu in menus(true, true) {
            for app in [None, Some("Notes")] {
                let all = lines(*menu, app, &[(5, "Notes".into())]);
                assert!(!all.is_empty() && all[0].is_some() && all[all.len() - 1].is_some(), "{menu:?}");
                assert!(all.windows(2).all(|two| two[0].is_some() || two[1].is_some()), "{menu:?}");
            }
        }
        let quit = lines(Menu::App, Some("Notes"), &[]).pop().flatten().unwrap();
        assert_eq!((quit.text.as_str(), quit.act), ("Quit Notes", Act::Quit));
    }

    #[test]
    fn ending_the_day_asks_first() {
        let all = lines(Menu::Rutova, None, &[]);
        let asking: Vec<_> = all.iter().flatten().filter(|line| line.act.asks()).map(|line| line.text.as_str()).collect();
        assert_eq!(asking, ["Restart…", "Shut Down…", "Sign Out…"]);
    }

    #[test]
    fn long_titles_are_cut() {
        assert_eq!(shorter(" Notes ", 10), "Notes");
        assert_eq!(shorter("A very long title", 8), "A very…");
    }
}
