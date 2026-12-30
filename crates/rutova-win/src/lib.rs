//! Windows platform layer.

pub mod app_list;
pub mod coverage;
pub mod d2d_shared;
pub mod desktop;
pub mod dpi;
pub mod error;
pub mod event_hooks;
pub mod fileio;
pub mod handles;
pub mod hotkeys;
pub mod icon;
pub mod habits;
pub mod imaging;
pub mod ipc;
pub mod mapping;
pub mod media;
pub mod paths;
pub mod process;
pub mod qos;
pub mod radial;
pub mod key_recorder;
pub mod real_desk;
pub mod session;
pub mod shell_icons;
pub mod start_menu;
pub mod startup_task;
pub mod stats_panel;
pub mod strings;
pub mod taskbar;
pub mod taskbar_away;
pub mod taskbar_extras;
pub mod taskbar_hud;
pub mod telemetry;
pub mod tray;
pub mod top_bar;
pub mod trigger;
pub mod updates;
pub mod usage;
pub mod video_picture;
pub mod wallpaper;
pub mod web;
pub mod widget_providers;
pub mod widget_render;
pub mod widgets;

pub use error::{check_hr, hr, last_error, require, win32_error};
pub use handles::{Event, OwnedHandle};
pub use strings::{to_utf8, to_wide};

/// Ends the program.
pub fn exit_process(code: i32) -> ! {
    widgets::release_widget_preview_canvas();
    d2d_shared::release_all();
    std::process::exit(code)
}
