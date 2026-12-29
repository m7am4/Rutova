//! The Top Bar tab of the Desktop page:

use super::*;
use crate::layout::{TOP_BAR_DARK, TOP_BAR_DARK_LABEL, TOP_BAR_EVERY, TOP_BAR_MENUS, TOP_BAR_ON, TOP_BAR_RESET, TOP_BAR_SIGNS};
use rutova_core::top_bar::TopBarSettings;

pub(super) fn saved(folder: &Path) -> TopBarSettings {
    fileio::read_json(&folder.join("top-bar.json"), fileio::MESSAGE_LIMIT)
        .and_then(|value| TopBarSettings::parse(&value))
        .unwrap_or_default()
}

/// Gives the saved settings to the background program, and starts it when the bar needs it.
fn send(folder: PathBuf, identity: rutova_win::ipc::Identity) {
    static ONE: Mutex<()> = Mutex::new(());
    std::thread::spawn(move || {
        let _turn = ONE.lock();
        let settings = saved(&folder);
        let command = Command { verb: "top-bar-config".into(), payload: settings.json(), ..Default::default() };
        if rutova_win::ipc::send_command(&identity, &command).is_err() && settings.enabled {
            search_page::start_runtime(&identity);
        }
    });
}

impl App {
    pub(super) fn apply_top_bar(&mut self) {
        self.applied_top_bar = self.top_bar.clone();
        if fileio::write_json(&self.directory.join("top-bar.json"), &self.top_bar.json()).is_err() {
            self.desktop_error = "The top bar could not be saved. Check that the disk has room.".into();
            return;
        }
        send(self.directory.clone(), self.identity.clone());
    }

    pub(super) fn set_top_bar_controls(&mut self) {
        let set = self.top_bar.clone();
        for (id, on, name) in [
            (TOP_BAR_ON, set.enabled, "Top bar"),
            (TOP_BAR_MENUS, set.menus, "Menus"),
            (TOP_BAR_SIGNS, set.signs, "Icons"),
            (TOP_BAR_EVERY, set.every_screen, "Every screen"),
        ] {
            self.set(id, &format!("[{}] {name}", if on { "x" } else { " " }));
        }
        self.set(TOP_BAR_DARK_LABEL, &format!("Darkness {}%", set.darkness));
        if let Some(slider) = self.control_mut(TOP_BAR_DARK) {
            (slider.low, slider.high, slider.value) = (0, 100, i32::from(set.darkness));
        }
    }

    pub(super) fn enable_top_bar(&mut self) {
        let on = self.top_bar.enabled;
        for (id, usable) in [
            (TOP_BAR_ON, true),
            (TOP_BAR_RESET, true),
            (TOP_BAR_MENUS, on),
            (TOP_BAR_SIGNS, on),
            (TOP_BAR_EVERY, on),
            (TOP_BAR_DARK, on),
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = usable;
            }
        }
    }

    /// True when the press was meant for the top bar.
    pub(super) fn press_top_bar(&mut self, id: i32) -> bool {
        let set = &mut self.top_bar;
        match id {
            TOP_BAR_ON => set.enabled = !set.enabled,
            TOP_BAR_MENUS => set.menus = !set.menus,
            TOP_BAR_SIGNS => set.signs = !set.signs,
            TOP_BAR_EVERY => set.every_screen = !set.every_screen,
            TOP_BAR_RESET => *set = TopBarSettings { enabled: set.enabled, ..Default::default() },
            TOP_BAR_DARK => {
                let value = self.control(TOP_BAR_DARK).map_or(0, |slider| slider.value);
                self.top_bar.darkness = value.clamp(0, 100) as u8;
            }
            _ => return false,
        }
        self.desktop_changed();
        true
    }
}
