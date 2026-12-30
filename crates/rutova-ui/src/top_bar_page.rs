//! The top bar on the Taskbar tab:

use super::*;
use crate::layout::{TOP_BAR_DARK, TOP_BAR_ON, TOP_BAR_PARTS, TOP_BAR_SHAPES, TOP_BAR_SIZE};
use rutova_core::top_bar::{TopBarSettings, SHAPES, SIZES};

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

/// The switches in the order of `TOP_BAR_PARTS`.
fn parts(set: &mut TopBarSettings) -> [&mut bool; 12] {
    [
        &mut set.logo,
        &mut set.name,
        &mut set.menus,
        &mut set.date,
        &mut set.battery,
        &mut set.network,
        &mut set.sound,
        &mut set.search,
        &mut set.controls,
        &mut set.seconds,
        &mut set.clock_middle,
        &mut set.every_screen,
    ]
}

impl App {
    /// The Taskbar tab shows other options while the top bar is on.
    pub(super) fn placed_tab(&self) -> i32 {
        let top = self.page == PAGE_DESKTOP && self.desktop_tab == DESKTOP_TAB_TASKBAR && self.top_bar.enabled;
        if top { layout::DESKTOP_TAB_TOP } else { self.page_tab() }
    }

    pub(super) fn is_top_bar_shape(&self, id: i32) -> bool {
        TOP_BAR_SHAPES.iter().position(|one| *one == id).is_some_and(|index| SHAPES[index] == self.top_bar.shape)
    }

    /// True when a slider of the top bar moved.
    pub(super) fn slide_top_bar(&mut self, id: i32) -> bool {
        let value = self.control(id).map_or(0, |widget| widget.value);
        match id {
            _ if id == TOP_BAR_DARK.1 => self.top_bar.darkness = value.clamp(0, 100) as u8,
            _ if id == TOP_BAR_SIZE.1 => self.top_bar.size = value.clamp(i32::from(SIZES.0), i32::from(SIZES.1)) as u8,
            _ => return false,
        }
        self.desktop_changed();
        true
    }

    pub(super) fn apply_top_bar(&mut self) {
        self.applied_top_bar = self.top_bar.clone();
        if fileio::write_json(&self.directory.join("top-bar.json"), &self.top_bar.json()).is_err() {
            self.desktop_error = "The top bar could not be saved. Check that the disk has room.".into();
            return;
        }
        send(self.directory.clone(), self.identity.clone());
    }

    pub(super) fn set_top_bar_controls(&mut self) {
        let mut set = self.top_bar.clone();
        let named = |on: bool, name: &str| format!("[{}] {name}", if on { "x" } else { " " });
        self.set(TOP_BAR_ON, &named(set.enabled, "Top bar"));
        self.set(TOP_BAR_DARK.0, &format!("Darkness {}%", set.darkness));
        self.set(TOP_BAR_SIZE.0, &format!("Size {}%", set.size));
        for (id, on) in TOP_BAR_PARTS.into_iter().zip(parts(&mut set)) {
            let name = self.control(id).map_or(String::new(), |widget| widget.text.chars().skip(4).collect());
            self.set(id, &named(*on, &name));
        }
        for (id, value, (low, high)) in [(TOP_BAR_DARK.1, set.darkness, (0, 100)), (TOP_BAR_SIZE.1, set.size, SIZES)] {
            if let Some(widget) = self.control_mut(id) {
                (widget.low, widget.high, widget.value) = (i32::from(low), i32::from(high), i32::from(value));
            }
        }
    }

    pub(super) fn enable_top_bar(&mut self) {
        let ids = [TOP_BAR_ON, TOP_BAR_DARK.1, TOP_BAR_SIZE.1].into_iter().chain(TOP_BAR_SHAPES).chain(TOP_BAR_PARTS);
        for id in ids {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = true;
            }
        }
    }

    /// True when the press was meant for the top bar.
    pub(super) fn press_top_bar(&mut self, id: i32) -> bool {
        if id == TOP_BAR_ON {
            self.top_bar.enabled = !self.top_bar.enabled;
        } else if let Some(index) = TOP_BAR_SHAPES.iter().position(|one| *one == id) {
            self.top_bar.shape = SHAPES[index].into();
            // A clear pill has no shape to see.
            if index > 0 && self.top_bar.darkness < 25 {
                self.top_bar.darkness = 60;
            }
        } else if let Some(index) = TOP_BAR_PARTS.iter().position(|one| *one == id) {
            let on = parts(&mut self.top_bar).into_iter().nth(index).unwrap();
            *on = !*on;
        } else {
            return false;
        }
        self.desktop_changed();
        true
    }
}
