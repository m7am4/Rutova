//! The menu bar at the top of the screen: its settings and its menus.

use crate::json::Json;
use crate::{Error, Result};

/// Shapes of the bar: over the whole edge, one floating pill, or a pill at each side.
pub const SHAPES: [&str; 3] = ["full", "pill", "islands"];
pub const SIZES: (u8, u8) = (85, 150);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopBarSettings {
    pub enabled: bool,
    pub shape: String,
    pub darkness: u8,
    /// Percent of the usual size.
    pub size: u8,
    pub logo: bool,
    pub name: bool,
    pub menus: bool,
    pub battery: bool,
    pub network: bool,
    pub sound: bool,
    pub search: bool,
    pub controls: bool,
    pub date: bool,
    pub seconds: bool,
    pub clock_middle: bool,
    pub every_screen: bool,
}

impl Default for TopBarSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            shape: "full".into(),
            darkness: 40,
            size: 100,
            logo: true,
            name: true,
            menus: true,
            battery: true,
            network: true,
            sound: true,
            search: true,
            controls: true,
            date: true,
            seconds: false,
            clock_middle: false,
            every_screen: true,
        }
    }
}

impl TopBarSettings {
    pub fn parse(value: &Json) -> Result<Self> {
        if !value.is_object() {
            return Err(Error::new("top bar settings must be an object"));
        }
        let new = Self::default();
        let on = |key: &str, other: bool| value.bool_field(key).unwrap_or(other);
        let number = |key: &str, other: u8, (least, most): (u8, u8)| {
            value.num_field(key).map_or(other, |part| part.clamp(f64::from(least), f64::from(most)) as u8)
        };
        // One switch hid all icons before 3.2.2.
        let icons = on("signs", true);
        let shape = value.str_field("shape").filter(|shape| SHAPES.contains(shape)).unwrap_or(&new.shape);
        Ok(Self {
            enabled: on("enabled", new.enabled),
            shape: shape.into(),
            darkness: number("darkness", new.darkness, (0, 100)),
            size: number("size", new.size, SIZES),
            logo: on("logo", new.logo),
            name: on("name", new.name),
            menus: on("menus", new.menus),
            battery: on("battery", icons),
            network: on("network", icons),
            sound: on("sound", icons),
            search: on("search", icons),
            controls: on("controls", icons),
            date: on("date", new.date),
            seconds: on("seconds", new.seconds),
            clock_middle: on("clock_middle", new.clock_middle),
            every_screen: on("every_screen", new.every_screen),
        })
    }

    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("schema", 2)
            .set("enabled", self.enabled)
            .set("shape", self.shape.clone())
            .set("darkness", f64::from(self.darkness))
            .set("size", f64::from(self.size))
            .set("logo", self.logo)
            .set("name", self.name)
            .set("menus", self.menus)
            .set("battery", self.battery)
            .set("network", self.network)
            .set("sound", self.sound)
            .set("search", self.search)
            .set("controls", self.controls)
            .set("date", self.date)
            .set("seconds", self.seconds)
            .set("clock_middle", self.clock_middle)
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
pub fn menus(set: &TopBarSettings, app: bool) -> Vec<Menu> {
    let more: &[Menu] = match (set.menus, app) {
        (false, _) => &[],
        (true, true) => &[Menu::File, Menu::Edit, Menu::View, Menu::Window],
        (true, false) => &[Menu::Window],
    };
    let own = [(set.logo, Menu::Rutova), (set.name, Menu::App)];
    own.into_iter().filter(|menu| menu.0).map(|menu| menu.1).chain(more.iter().copied()).collect()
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
        let set = TopBarSettings { enabled: true, shape: "pill".into(), darkness: 75, size: 120, menus: false, date: false, ..Default::default() };
        assert_eq!(TopBarSettings::parse(&set.json()).unwrap(), set);
        assert_eq!(TopBarSettings::parse(&Json::object()).unwrap(), TopBarSettings::default());
        assert!(TopBarSettings::parse(&Json::Null).is_err() && !TopBarSettings::default().enabled);
        let old = TopBarSettings::parse(&Json::parse(r#"{"signs":false,"size":900,"shape":"star"}"#).unwrap()).unwrap();
        assert!(!old.battery && !old.search && old.date && old.size == 150 && old.shape == "full");
    }

    #[test]
    fn menus_fit_what_is_in_front() {
        let all = TopBarSettings::default();
        let few = TopBarSettings { menus: false, logo: false, ..all.clone() };
        assert_eq!((menus(&all, true).len(), menus(&all, false).len(), menus(&few, true)), (6, 3, vec![Menu::App]));
        for menu in menus(&all, true) {
            for app in [None, Some("Notes")] {
                let all = lines(menu, app, &[(5, "Notes".into())]);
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
