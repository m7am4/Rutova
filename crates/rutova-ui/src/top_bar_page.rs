//! The top bar on the Taskbar tab:

use super::*;
use crate::layout::{TOP_BAR_MENUS, TOP_BAR_ON, TOP_BAR_SIGNS};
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
        ] {
            self.set(id, &format!("[{}] {name}", if on { "x" } else { " " }));
        }
    }

    pub(super) fn enable_top_bar(&mut self) {
        let on = self.top_bar.enabled;
        for (id, usable) in [
            (TOP_BAR_ON, true),
            (TOP_BAR_MENUS, on),
            (TOP_BAR_SIGNS, on),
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
            _ => return false,
        }
        self.desktop_changed();
        true
    }
}
