//! The Reset button of each section:

use super::*;

impl App {
    pub(super) fn reset_section(&mut self) {
        match self.page {
            layout::PAGE_WALLPAPER => self.reset_adjust(),
            layout::PAGE_WIDGETS => self.reset_widgets(),
            layout::PAGE_SEARCH => self.reset_search(self.search_tab),
            layout::PAGE_PLAYLISTS => self.reset_playlist(),
            _ => self.reset_settings(),
        }
    }

    fn reset_adjust(&mut self) {
        let new = PlaybackSettings::default();
        let mut jobs = vec!["live"];
        match self.inspector_tab {
            layout::INSPECTOR_TAB_MOTION => {
                self.settings.rate_milli = new.rate_milli;
                self.settings.fps_cap = new.fps_cap;
                self.settings.behavior.transition_ms = new.behavior.transition_ms;
                jobs = vec!["settings"];
            }
            layout::INSPECTOR_TAB_PICTURE => {
                self.settings.visual = new.visual;
                self.settings.enhance = new.enhance;
            }
            layout::INSPECTOR_TAB_SOUND => {
                self.settings.audio = new.audio;
                self.settings.music = new.music;
            }
            _ => {
                let other_mode = self.monitor_mode != "per-monitor";
                self.fit = "fill".into();
                self.monitor_mode = "per-monitor".into();
                jobs = if other_mode { vec!["fit", "monitor-mode"] } else { vec!["fit"] };
            }
        }
        self.set_controls();
        self.save();
        self.enabled();
        if self.running {
            for job in jobs {
                self.job(job, false);
            }
        }
        self.refresh_photo();
        self.repaint();
    }

    /// The look and size of your widgets, not their places or what they show.
    fn reset_widgets(&mut self) {
        for w in &mut self.widgets.widgets {
            first_look(w);
        }
        self.own_widgets.clear();
        self.size_anchor = None;
        self.widgets_changed();
    }

    fn reset_playlist(&mut self) {
        let chosen = self.selected_playlist().map(|playlist| playlist.id.clone()).unwrap_or_default();
        if let Some(playlist) = self.selected_playlist_mut() {
            (playlist.shuffle, playlist.looped, playlist.seconds) = (false, true, 0);
        }
        self.save_playlists();
        self.refresh_playlists(&chosen);
        self.repaint();
    }

    fn reset_settings(&mut self) {
        let new = rutova_core::settings::BehaviorSettings::default();
        let now = &mut self.settings.behavior;
        match self.settings_tab {
            layout::SETTINGS_TAB_PAUSE => {
                now.fullscreen = new.fullscreen;
                now.focus = new.focus;
                now.covered = new.covered;
                now.power = new.power;
                now.pause_apps = new.pause_apps;
            }
            layout::SETTINGS_TAB_DAY => {
                now.auto_switch_mode = new.auto_switch_mode;
                (now.day_path, now.day_poster) = (new.day_path, new.day_poster);
                (now.night_path, now.night_poster) = (new.night_path, new.night_poster);
                (now.day_hour, now.night_hour) = (new.day_hour, new.night_hour);
            }
            layout::SETTINGS_TAB_LIGHTER => {
                self.optimizer_choice = "balanced".into();
                self.optimization = Json::Null;
            }
            _ => {
                now.hotkeys = new.hotkeys;
                (now.hotkey_pause, now.hotkey_mute) = (new.hotkey_pause, new.hotkey_mute);
                (now.hotkey_next, now.hotkey_prev) = (new.hotkey_next, new.hotkey_prev);
                (now.fullscreen, now.focus) = (new.fullscreen, new.focus);
                (now.covered, now.power) = (new.covered, new.power);
                now.adaptive_mode = new.adaptive_mode;
            }
        }
        self.focused = 0;
        self.set_controls();
        self.sync_preset();
        self.set_controls();
        self.enabled();
        self.save();
        if self.running {
            self.job("settings", false);
        }
        self.repaint();
    }
}

/// How a widget looks when it is new.
fn first_look(w: &mut WidgetInstance) {
    if let Some(entry) = find_catalog(&w.kind) {
        let fresh = rutova_win::widgets::new_widget(entry, String::new(), 0, 0);
        w.surface = fresh.surface;
        w.accent_rgb = fresh.accent_rgb;
        w.text_mode = fresh.text_mode;
        w.opacity_pct = fresh.opacity_pct;
        w.scale_pct = fresh.scale_pct;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reset_widget_keeps_its_place_and_what_it_shows() {
        let mut w = WidgetsSettings::starter_pack(1920, 1032).widgets.remove(0);
        let first = w.clone();
        (w.x, w.y, w.scale_pct, w.opacity_pct, w.accent_rgb) = (7, 9, 170, 3, 1);
        w.surface = "glass".into();
        w.param = "mine".into();
        first_look(&mut w);
        assert_eq!((w.x, w.y, w.param.as_str()), (7, 9, "mine"));
        assert_eq!((w.scale_pct, w.accent_rgb, &w.surface), (first.scale_pct, first.accent_rgb, &first.surface));
    }
}
