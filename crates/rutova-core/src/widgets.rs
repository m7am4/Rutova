//! Platform-independent configuration, 31-widget catalog metadata, JSON serialization, placement helpers, and pure logic formatters (Word Clock, Calendar, Dot-Matrix, Math, World TZ) for Desktop Widgets.

use crate::config::{field, keys};
use crate::json::Json;
use crate::{Error, Result};

pub const MAX_WIDGETS: usize = 32;

pub const WIDGET_ACCENT_PRESETS: &[(&str, u32)] = &[
    ("Platinum", 0xF5F5F7),
    ("Nothing", 0xD71921),
    ("Silver", 0xA1A1AA),
    ("Steel", 0x94A3B8),
    ("Champagne", 0xD6C3A5),
    ("Sage", 0x86A789),
];

pub const WIDGET_SURFACES: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("glass", "Glass"),
    ("nothing", "Nothing"),
    ("clear", "Clear"),
    ("obsidian", "Obsidian"),
    ("white", "White"),
    ("dark", "Dark"),
];

pub const WIDGET_TEXT_MODES: &[(&str, &str)] = &[
    ("auto", "Automatic"),
    ("light", "Light"),
    ("dark", "Dark"),
];

pub const WIDGET_SNAP_PRESETS: &[(&str, &str)] = &[
    ("custom", "Keep it here"),
    ("top-left", "Top left"),
    ("top-center", "Top middle"),
    ("top-right", "Top right"),
    ("center", "Middle"),
    ("bottom-left", "Bottom left"),
    ("bottom-center", "Bottom middle"),
    ("bottom-right", "Bottom right"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WidgetCatalogEntry {
    pub number: u8,
    pub slug: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub default_w: u16,
    pub default_h: u16,
    pub default_surface: &'static str,
    pub default_accent: u32,
    pub default_param: &'static str,
    pub param_label: &'static str,
    pub summary: &'static str,
    pub interactive: bool,
}

pub const WIDGET_CATALOG: &[WidgetCatalogEntry] = &[
    WidgetCatalogEntry {
        number: 50,
        slug: "tile_clock",
        name: "Clock tile",
        category: "tile",
        default_w: 160,
        default_h: 160,
        default_surface: "white",
        default_accent: 0xF5F5F7,
        default_param: "24h",
        param_label: "Time",
        summary: "The time and the weekday",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 51,
        slug: "tile_weather",
        name: "Weather tile",
        category: "tile",
        default_w: 160,
        default_h: 160,
        default_surface: "white",
        default_accent: 0xF5F5F7,
        default_param: "auto",
        param_label: "City, or auto",
        summary: "How warm it is and what the sky does",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 52,
        slug: "tile_sound",
        name: "Sound tile",
        category: "tile",
        default_w: 160,
        default_h: 160,
        default_surface: "dark",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Name of the sound",
        summary: "Bars that move with what you hear",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 53,
        slug: "tile_rings",
        name: "PC tile",
        category: "tile",
        default_w: 160,
        default_h: 160,
        default_surface: "dark",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Name of the rings",
        summary: "Processor outside, memory, graphics inside",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 54,
        slug: "tile_photo",
        name: "Photo tile",
        category: "tile",
        default_w: 160,
        default_h: 160,
        default_surface: "dark",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Picture or folder",
        summary: "One picture or a slideshow, edge to edge",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 55,
        slug: "greeting_clock",
        name: "Greeting clock",
        category: "clocks",
        default_w: 340,
        default_h: 236,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "12h",
        param_label: "Time",
        summary: "A greeting, the day, the time and your song",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 56,
        slug: "music_card",
        name: "Music card",
        category: "audio",
        default_w: 220,
        default_h: 372,
        default_surface: "dark",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Text when nothing plays",
        summary: "The cover, the song and its buttons",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 57,
        slug: "icon_row",
        name: "Quick icons",
        category: "system",
        default_w: 424,
        default_h: 56,
        default_surface: "dark",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Text at the end",
        summary: "PC, power, screen, web, sound, bin, settings",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 1,
        slug: "mond_clock",
        name: "Big day clock",
        category: "clocks",
        default_w: 340,
        default_h: 116,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "24h",
        param_label: "Time",
        summary: "The weekday in big letters, with the time",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 2,
        slug: "valli_clock",
        name: "Split clock",
        category: "clocks",
        default_w: 244,
        default_h: 104,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "24h",
        param_label: "Time",
        summary: "Hours and minutes side by side, with the date",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 3,
        slug: "glass_pill_clock",
        name: "Glass clock",
        category: "clocks",
        default_w: 274,
        default_h: 66,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "24h",
        param_label: "Time",
        summary: "Time and date on a glass strip",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 4,
        slug: "flip_clock",
        name: "Flip clock",
        category: "clocks",
        default_w: 236,
        default_h: 122,
        default_surface: "nothing",
        default_accent: 0xF5F5F7,
        default_param: "24h",
        param_label: "Time",
        summary: "Flipping number cards",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 5,
        slug: "swiss_analog",
        name: "Round clock",
        category: "clocks",
        default_w: 168,
        default_h: 168,
        default_surface: "clear",
        default_accent: 0xD71921,
        default_param: "",
        param_label: "Small text on the dial",
        summary: "A clock with hands",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 7,
        slug: "world_clock",
        name: "World clock",
        category: "clocks",
        default_w: 332,
        default_h: 82,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "London,Tokyo",
        param_label: "Cities, with a comma between",
        summary: "Your time and the time in other cities",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 8,
        slug: "word_clock",
        name: "Word clock",
        category: "clocks",
        default_w: 256,
        default_h: 224,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Text in front",
        summary: "Tells the time in words",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 9,
        slug: "nothing_clock",
        name: "Dotted clock",
        category: "nothing",
        default_w: 242,
        default_h: 104,
        default_surface: "nothing",
        default_accent: 0xD71921,
        default_param: "24h",
        param_label: "Time",
        summary: "The time in small dots",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 10,
        slug: "nothing_weather",
        name: "Weather",
        category: "nothing",
        default_w: 246,
        default_h: 98,
        default_surface: "nothing",
        default_accent: 0xD71921,
        default_param: "auto",
        param_label: "City, or auto",
        summary: "Temperature and forecast",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 11,
        slug: "nothing_uptime",
        name: "Focus timer",
        category: "nothing",
        default_w: 244,
        default_h: 98,
        default_surface: "nothing",
        default_accent: 0xD71921,
        default_param: "25",
        param_label: "Focus time",
        summary: "A timer, and how long the PC has been on",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 12,
        slug: "nothing_twin_dials",
        name: "Two dials",
        category: "nothing",
        default_w: 244,
        default_h: 120,
        default_surface: "clear",
        default_accent: 0xD71921,
        default_param: "cpu",
        param_label: "Right dial",
        summary: "A clock next to a CPU, GPU or RAM dial",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 13,
        slug: "nothing_ticker",
        name: "Stocks and crypto",
        category: "nothing",
        default_w: 262,
        default_h: 96,
        default_surface: "nothing",
        default_accent: 0xD71921,
        default_param: "BTC,NVDA",
        param_label: "Two symbols, with a comma between",
        summary: "Live prices for two symbols",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 14,
        slug: "nothing_toggles",
        name: "Quick switches",
        category: "nothing",
        default_w: 266,
        default_h: 66,
        default_surface: "nothing",
        default_accent: 0xD71921,
        default_param: "",
        param_label: "Name of the bar",
        summary: "Wi-Fi, mute, mic and sleep",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 15,
        slug: "battery_ring",
        name: "Battery",
        category: "glass",
        default_w: 264,
        default_h: 102,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Name of the device",
        summary: "Charge of your PC and Bluetooth devices",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 16,
        slug: "month_calendar",
        name: "Calendar",
        category: "glass",
        default_w: 256,
        default_h: 228,
        default_surface: "glass",
        default_accent: 0xD71921,
        default_param: "mon",
        param_label: "The week starts on",
        summary: "This month, with arrows",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 18,
        slug: "photo_frame",
        name: "Photo frame",
        category: "glass",
        default_w: 220,
        default_h: 222,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Picture or folder",
        summary: "One picture or a slideshow",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 19,
        slug: "smart_summary",
        name: "Daily greeting",
        category: "glass",
        default_w: 328,
        default_h: 114,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "auto",
        param_label: "City, or auto",
        summary: "A greeting, the time and the weather",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 20,
        slug: "spotlight_pill",
        name: "Search",
        category: "glass",
        default_w: 344,
        default_h: 52,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Text in the empty box",
        summary: "Search apps and do quick maths",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 21,
        slug: "control_center",
        name: "Volume and brightness",
        category: "glass",
        default_w: 280,
        default_h: 152,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Name of the card",
        summary: "Sliders for sound, screen and power",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 22,
        slug: "app_dock",
        name: "App dock",
        category: "glass",
        default_w: 316,
        default_h: 76,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "Explorer=explorer.exe|Browser=https://google.com|Terminal=wt.exe|Notepad=notepad.exe|Calc=calc.exe",
        param_label: "Apps in the dock",
        summary: "Your favourite apps in a row",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 25,
        slug: "vis_bubble",
        name: "Sound bubble",
        category: "audio",
        default_w: 216,
        default_h: 216,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Text when it is quiet",
        summary: "A bubble that moves with the sound",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 26,
        slug: "monstercat_eq",
        name: "Sound bars",
        category: "audio",
        default_w: 344,
        default_h: 112,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Bar mode",
        summary: "Bars that move with the sound",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 27,
        slug: "media_pill",
        name: "Music player",
        category: "audio",
        default_w: 320,
        default_h: 68,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Text when nothing plays",
        summary: "What is playing, with buttons",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 29,
        slug: "orbital_telemetry",
        name: "PC rings",
        category: "system",
        default_w: 284,
        default_h: 114,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Name of the rings",
        summary: "CPU, RAM and GPU as rings",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 30,
        slug: "sparkline_graph",
        name: "PC graph",
        category: "system",
        default_w: 276,
        default_h: 118,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "cpu",
        param_label: "What to show",
        summary: "CPU, RAM or GPU over time",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 31,
        slug: "drive_vaults",
        name: "Disk space",
        category: "system",
        default_w: 280,
        default_h: 126,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Drive letters, such as C,D",
        summary: "How full your drives are",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 32,
        slug: "net_speed_ping",
        name: "Internet speed",
        category: "system",
        default_w: 276,
        default_h: 108,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "1.1.1.1",
        param_label: "Address to ping",
        summary: "Download, upload and ping",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 33,
        slug: "hw_spec_card",
        name: "PC details",
        category: "system",
        default_w: 316,
        default_h: 112,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Name of this PC",
        summary: "Your CPU, GPU and RAM",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 34,
        slug: "thermal_power_pill",
        name: "Power use",
        category: "system",
        default_w: 280,
        default_h: 54,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Name of the card",
        summary: "Battery power and charging",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 35,
        slug: "display_fps_badge",
        name: "Screen info",
        category: "system",
        default_w: 248,
        default_h: 64,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Small note",
        summary: "Size, refresh rate and FPS",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 49,
        slug: "kanji_banner",
        name: "Japanese banner",
        category: "clocks",
        default_w: 196,
        default_h: 136,
        default_surface: "glass",
        default_accent: 0xD71921,
        default_param: "TOKYO",
        param_label: "City on the banner",
        summary: "A tall banner with a city name",
        interactive: false,
    },
];

/// The answers of a widget option that has only a few, as saved value and button text.
pub fn param_choices(slug: &str) -> &'static [(&'static str, &'static str)] {
    match slug {
        "mond_clock" | "valli_clock" | "glass_pill_clock" | "flip_clock" | "nothing_clock" | "tile_clock"
        | "greeting_clock" => {
            &[("24h", "24-hour"), ("12h", "12-hour")]
        }
        "month_calendar" => &[("mon", "Monday"), ("sun", "Sunday")],
        "nothing_twin_dials" => &[("cpu", "Processor"), ("gpu", "Graphics"), ("ram", "Memory")],
        "sparkline_graph" => &[
            ("cpu", "Processor"),
            ("gpu", "Graphics"),
            ("ram", "Memory"),
            ("net", "Internet"),
        ],
        "nothing_uptime" => &[("15", "15 min"), ("25", "25 min"), ("45", "45 min"), ("60", "1 hour")],
        _ => &[],
    }
}

/// The answer that is in use.
pub fn param_choice(slug: &str, param: &str) -> Option<usize> {
    let choices = param_choices(slug);
    let param = param.trim();
    choices.iter().position(|choice| choice.0.eq_ignore_ascii_case(param)).or_else(|| {
        let typed: i32 = param.parse().ok()?;
        let away = |index: &usize| {
            choices[*index].0.parse::<i32>().map_or(i32::MAX, |value| value.saturating_sub(typed).abs())
        };
        (0..choices.len()).min_by_key(away).filter(|index| away(index) < i32::MAX)
    })
}

/// Background strength a style starts with.
pub fn default_opacity(kind: &str, surface: &str) -> u8 {
    let surface = match surface {
        "auto" => find_catalog(kind).map_or("glass", |entry| entry.default_surface),
        other => other,
    };
    match surface {
        "clear" => 0,
        "white" | "dark" => 100,
        _ => 85,
    }
}

pub fn find_catalog(id_or_slug: &str) -> Option<&'static WidgetCatalogEntry> {
    let trimmed = id_or_slug.trim().trim_start_matches('#');
    if let Ok(num) = trimmed.parse::<u8>() {
        if let Some(found) = WIDGET_CATALOG.iter().find(|e| e.number == num) {
            return Some(found);
        }
    }
    WIDGET_CATALOG
        .iter()
        .find(|e| e.slug.eq_ignore_ascii_case(trimmed))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetInstance {
    pub uid: String,
    pub kind: String,
    pub enabled: bool,
    pub locked: bool,
    pub x: i32,
    pub y: i32,
    pub monitor: String,
    pub scale_pct: u16,
    pub opacity_pct: u8,
    pub surface: String,
    pub accent_rgb: u32,
    pub text_mode: String,
    pub param: String,
}

impl WidgetInstance {
    pub fn from_catalog(entry: &WidgetCatalogEntry, uid: String, x: i32, y: i32) -> Self {
        Self {
            uid,
            kind: entry.slug.into(),
            enabled: true,
            locked: false,
            x,
            y,
            monitor: String::new(),
            scale_pct: 100,
            opacity_pct: default_opacity(entry.slug, entry.default_surface),
            surface: entry.default_surface.into(),
            accent_rgb: entry.default_accent,
            text_mode: "auto".into(),
            param: entry.default_param.into(),
        }
    }

    pub fn effective_surface(&self) -> &'static str {
        match self.surface.as_str() {
            "glass" => "glass",
            "nothing" => "nothing",
            "clear" => "clear",
            "obsidian" => "obsidian",
            "white" => "white",
            "dark" => "dark",
            _ => find_catalog(&self.kind)
                .map(|c| c.default_surface)
                .unwrap_or("glass"),
        }
    }

    pub fn scaled_size(&self) -> (u16, u16) {
        let entry = find_catalog(&self.kind);
        let (bw, bh) = entry
            .map(|c| (f32::from(c.default_w), f32::from(c.default_h)))
            .unwrap_or((240.0, 100.0));
        let factor = f32::from(self.scale_pct.clamp(70, 180)) / 100.0;
        (
            (bw * factor).round().max(64.0) as u16,
            (bh * factor).round().max(36.0) as u16,
        )
    }

    pub fn json(&self) -> Json {
        let mut obj = Json::object();
        obj.set("uid", self.uid.clone())
            .set("kind", self.kind.clone())
            .set("enabled", self.enabled)
            .set("locked", self.locked)
            .set("x", f64::from(self.x))
            .set("y", f64::from(self.y))
            .set("monitor", self.monitor.clone())
            .set("scale_pct", f64::from(self.scale_pct))
            .set("opacity_pct", f64::from(self.opacity_pct))
            .set("surface", self.surface.clone())
            .set("accent_rgb", f64::from(self.accent_rgb))
            .set("text_mode", self.text_mode.clone())
            .set("param", self.param.clone());
        obj
    }

    pub fn parse(value: &Json) -> Result<Self> {
        keys(
            value,
            &[
                "uid",
                "kind",
                "enabled",
                "locked",
                "x",
                "y",
                "monitor",
                "scale_pct",
                "opacity_pct",
                "surface",
                "accent_rgb",
                "text_mode",
                "param",
            ],
        )?;
        let kind_raw = field(value, "kind", "")?;
        let entry = find_catalog(&kind_raw)
            .ok_or_else(|| Error::new(format!("unknown widget kind: {kind_raw}")))?;
        let uid = field(value, "uid", "")?;
        if uid.is_empty() || uid.len() > 64 {
            return Err(Error::new("invalid widget uid"));
        }
        let mut out = Self::from_catalog(entry, uid, 48, 48);
        if let Some(v) = value.get("enabled") {
            out.enabled = v
                .as_bool()
                .ok_or_else(|| Error::new("invalid widget enabled"))?;
        }
        if let Some(v) = value.get("locked") {
            out.locked = v
                .as_bool()
                .ok_or_else(|| Error::new("invalid widget locked"))?;
        }
        if let Some(v) = value.get("x") {
            let n = v.as_f64().ok_or_else(|| Error::new("invalid widget x"))?;
            if !n.is_finite() {
                return Err(Error::new("invalid widget x"));
            }
            out.x = n.round().clamp(-32768.0, 32768.0) as i32;
        }
        if let Some(v) = value.get("y") {
            let n = v.as_f64().ok_or_else(|| Error::new("invalid widget y"))?;
            if !n.is_finite() {
                return Err(Error::new("invalid widget y"));
            }
            out.y = n.round().clamp(-32768.0, 32768.0) as i32;
        }
        out.monitor = field(value, "monitor", "")?;
        if let Some(v) = value.get("scale_pct") {
            let n = v
                .as_f64()
                .ok_or_else(|| Error::new("invalid widget scale_pct"))?;
            if !n.is_finite() {
                return Err(Error::new("invalid widget scale_pct"));
            }
            out.scale_pct = n.round().clamp(70.0, 180.0) as u16;
        }
        if let Some(v) = value.get("opacity_pct") {
            let n = v
                .as_f64()
                .ok_or_else(|| Error::new("invalid widget opacity_pct"))?;
            if !n.is_finite() {
                return Err(Error::new("invalid widget opacity_pct"));
            }
            out.opacity_pct = n.round().clamp(0.0, 100.0) as u8;
        }
        let surface = field(value, "surface", "auto")?.to_ascii_lowercase();
        out.surface = if WIDGET_SURFACES.iter().any(|&(s, _)| s == surface) {
            surface
        } else {
            "auto".into()
        };
        if let Some(v) = value.get("accent_rgb") {
            let n = v
                .as_f64()
                .ok_or_else(|| Error::new("invalid widget accent_rgb"))?;
            if !n.is_finite() {
                return Err(Error::new("invalid widget accent_rgb"));
            }
            out.accent_rgb = (n.round().clamp(0.0, 16_777_215.0) as u32) & 0x00FF_FFFF;
        }
        let text_mode = field(value, "text_mode", "auto")?.to_ascii_lowercase();
        out.text_mode = if matches!(text_mode.as_str(), "auto" | "light" | "dark") {
            text_mode
        } else {
            "auto".into()
        };
        out.param = field(value, "param", entry.default_param)?;
        Ok(out)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WidgetsSettings {
    pub enabled: bool,
    pub global_locked: bool,
    pub widgets: Vec<WidgetInstance>,
}

impl WidgetsSettings {
    pub fn starter_pack(work_w: i32, work_h: i32) -> Self {
        let mut out = Self {
            enabled: true,
            global_locked: false,
            widgets: Vec::new(),
        };
        let ww = work_w.max(1024);
        let wh = work_h.max(640);
        let defs = [
            ("w_valli", "valli_clock", (ww - 300).max(48), 52),
            ("w_weather", "nothing_weather", (ww - 300).max(48), 174),
            ("w_orbital", "orbital_telemetry", 48, 52),
            ("w_media", "media_pill", 48, 178),
            ("w_spot", "spotlight_pill", ((ww - 344) / 2).max(48), (wh - 96).max(280)),
        ];
        for (uid, slug, x, y) in defs {
            if let Some(entry) = find_catalog(slug) {
                out.widgets
                    .push(WidgetInstance::from_catalog(entry, uid.into(), x, y));
            }
        }
        out
    }

    pub fn next_uid(&self, slug: &str) -> String {
        for idx in 1..=999u32 {
            let candidate = format!("{slug}_{idx}");
            if !self.widgets.iter().any(|w| w.uid == candidate) {
                return candidate;
            }
        }
        format!("{slug}_x")
    }

    pub fn suggest_position(&self, w: i32, h: i32, work_w: i32, work_h: i32) -> (i32, i32) {
        let ww = work_w.max(640);
        let wh = work_h.max(480);
        let pad = 36;
        let step_x = 44;
        let step_y = 38;
        let slots = 16;
        for i in 0..slots {
            let x = pad + ((i * step_x) % (ww - w - pad * 2).max(120));
            let y = pad + ((i * step_y) % (wh - h - pad * 2).max(120));
            let overlaps = self.widgets.iter().any(|existing| {
                let (ew, eh) = existing.scaled_size();
                let ex = existing.x;
                let ey = existing.y;
                x < ex + i32::from(ew) + 16
                    && x + w + 16 > ex
                    && y < ey + i32::from(eh) + 16
                    && y + h + 16 > ey
            });
            if !overlaps {
                return (x, y);
            }
        }
        let n = self.widgets.len() as i32;
        (
            pad + (n * 32) % (ww - w - pad * 2).max(80),
            pad + (n * 32) % (wh - h - pad * 2).max(80),
        )
    }

    pub fn any_active(&self) -> bool {
        self.enabled && self.widgets.iter().any(|w| w.enabled)
    }

    pub fn json(&self) -> Json {
        let mut obj = Json::object();
        obj.set("schema", 1)
            .set("enabled", self.enabled)
            .set("global_locked", self.global_locked);
        let mut arr = Json::array();
        for w in self.widgets.iter().take(MAX_WIDGETS) {
            arr.push(w.json());
        }
        obj.set("widgets", arr);
        obj
    }

    pub fn parse(value: &Json) -> Result<Self> {
        keys(value, &["schema", "enabled", "global_locked", "widgets"])?;
        if let Some(schema) = value.get("schema").and_then(Json::as_f64) {
            if schema != 1.0 {
                return Err(Error::new("unsupported widgets schema"));
            }
        }
        let mut out = Self::default();
        if let Some(v) = value.get("enabled") {
            out.enabled = v
                .as_bool()
                .ok_or_else(|| Error::new("invalid widgets enabled"))?;
        }
        if let Some(v) = value.get("global_locked") {
            out.global_locked = v
                .as_bool()
                .ok_or_else(|| Error::new("invalid widgets global_locked"))?;
        }
        if let Some(arr) = value.get("widgets") {
            let list = arr
                .as_array()
                .ok_or_else(|| Error::new("invalid widgets list"))?;
            if list.len() > MAX_WIDGETS {
                return Err(Error::new("too many desktop widgets"));
            }
            let mut seen_uids = std::collections::BTreeSet::new();
            for item in list {
                let mut w = WidgetInstance::parse(item)?;
                if !seen_uids.insert(w.uid.clone()) {
                    w.uid = out.next_uid(&w.kind);
                    seen_uids.insert(w.uid.clone());
                }
                out.widgets.push(w);
            }
        }
        Ok(out)
    }
}

pub fn snap_position(
    preset: &str,
    w: i32,
    h: i32,
    work_left: i32,
    work_top: i32,
    work_w: i32,
    work_h: i32,
) -> (i32, i32) {
    let margin = 28;
    let ww = work_w.max(w + margin * 2);
    let wh = work_h.max(h + margin * 2);
    match preset {
        "top-left" => (work_left + margin, work_top + margin),
        "top-center" => (work_left + (ww - w) / 2, work_top + margin),
        "top-right" => (work_left + ww - w - margin, work_top + margin),
        "center" => (work_left + (ww - w) / 2, work_top + (wh - h) / 2),
        "bottom-left" => (work_left + margin, work_top + wh - h - margin),
        "bottom-center" => (work_left + (ww - w) / 2, work_top + wh - h - margin),
        "bottom-right" => (work_left + ww - w - margin, work_top + wh - h - margin),
        _ => (work_left + margin, work_top + margin),
    }
}

// ---------- Pure helper functions for individual widgets ----------

pub const WORD_CLOCK_ROWS: [&str; 10] = [
    "ITLISASAMPM",
    "ACQUARTERDC",
    "TWENTYFIVEX",
    "HALFSTENFTO",
    "PASTERUNINE",
    "ONESIXTHREE",
    "FOURFIVETWO",
    "EIGHTELEVEN",
    "SEVENTWELVE",
    "TENSEOCLOCK",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordClockState {
    pub active: [[bool; 11]; 10],
    pub minute_pips: u8,
}

fn mark_word(grid: &mut [[bool; 11]; 10], row: usize, start: usize, len: usize) {
    for c in start..(start + len).min(11) {
        grid[row][c] = true;
    }
}

pub fn word_clock_state(hour24: u32, minute: u32) -> WordClockState {
    let mut active = [[false; 11]; 10];
    let min = minute % 60;
    let bucket = (min / 5) * 5;
    let rem = (min % 5) as u8;

    mark_word(&mut active, 0, 0, 2);
    mark_word(&mut active, 0, 3, 2);

    match bucket {
        0 => mark_word(&mut active, 9, 5, 6),
        5 => {
            mark_word(&mut active, 2, 6, 4);
            mark_word(&mut active, 4, 0, 4);
        }
        10 => {
            mark_word(&mut active, 3, 5, 3);
            mark_word(&mut active, 4, 0, 4);
        }
        15 => {
            mark_word(&mut active, 1, 2, 7);
            mark_word(&mut active, 4, 0, 4);
        }
        20 => {
            mark_word(&mut active, 2, 0, 6);
            mark_word(&mut active, 4, 0, 4);
        }
        25 => {
            mark_word(&mut active, 2, 0, 10);
            mark_word(&mut active, 4, 0, 4);
        }
        30 => {
            mark_word(&mut active, 3, 0, 4);
            mark_word(&mut active, 4, 0, 4);
        }
        35 => {
            mark_word(&mut active, 2, 0, 10);
            mark_word(&mut active, 3, 9, 2);
        }
        40 => {
            mark_word(&mut active, 2, 0, 6);
            mark_word(&mut active, 3, 9, 2);
        }
        45 => {
            mark_word(&mut active, 1, 2, 7);
            mark_word(&mut active, 3, 9, 2);
        }
        50 => {
            mark_word(&mut active, 3, 5, 3);
            mark_word(&mut active, 3, 9, 2);
        }
        _ => {
            mark_word(&mut active, 2, 6, 4);
            mark_word(&mut active, 3, 9, 2);
        }
    }

    let display_hour24 = if bucket >= 35 {
        (hour24 + 1) % 24
    } else {
        hour24 % 24
    };
    let h12 = match display_hour24 % 12 {
        0 => 12,
        n => n,
    };
    match h12 {
        1 => mark_word(&mut active, 5, 0, 3),
        2 => mark_word(&mut active, 6, 8, 3),
        3 => mark_word(&mut active, 5, 6, 5),
        4 => mark_word(&mut active, 6, 0, 4),
        5 => mark_word(&mut active, 6, 4, 4),
        6 => mark_word(&mut active, 5, 3, 3),
        7 => mark_word(&mut active, 8, 0, 5),
        8 => mark_word(&mut active, 7, 0, 5),
        9 => mark_word(&mut active, 4, 7, 4),
        10 => mark_word(&mut active, 9, 0, 3),
        11 => mark_word(&mut active, 7, 5, 6),
        _ => mark_word(&mut active, 8, 5, 6),
    }

    WordClockState {
        active,
        minute_pips: rem,
    }
}

/// Japanese Kanji weekday string (`0 = Sunday ..
pub fn kanji_weekday(dow: u32) -> &'static str {
    match dow % 7 {
        0 => "日曜日",
        1 => "月曜日",
        2 => "火曜日",
        3 => "水曜日",
        4 => "木曜日",
        5 => "金曜日",
        _ => "土曜日",
    }
}

pub fn days_in_month(year: i32, month: u32) -> u8 {
    let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Sakamoto's algorithm -> `0 = Sunday ..
pub fn day_of_week(year: i32, month: u32, day: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let mut y = year;
    let m = month.clamp(1, 12) as usize;
    if m < 3 {
        y -= 1;
    }
    let d = day.clamp(1, 31) as i32;
    (((y + y / 4 - y / 100 + y / 400 + T[m - 1] + d).rem_euclid(7)) as u32) % 7
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarGrid {
    pub first_col: u8,
    pub days: u8,
    pub cells: [u8; 42],
}

/// Builds a 6x7 calendar grid (`cells[i] == 0` for blank slots, `1..=31` for days).
pub fn month_calendar_grid(year: i32, month: u32, sunday_first: bool) -> CalendarGrid {
    let dow_sun0 = day_of_week(year, month, 1) as u8;
    let first_col = if sunday_first {
        dow_sun0
    } else {
        (dow_sun0 + 6) % 7
    };
    let days = days_in_month(year, month);
    let mut cells = [0u8; 42];
    for d in 1..=days {
        let idx = usize::from(first_col) + usize::from(d - 1);
        if idx < 42 {
            cells[idx] = d;
        }
    }
    CalendarGrid {
        first_col,
        days,
        cells,
    }
}

/// Resolves a city name or `UTC±HH[:MM]` string into UTC offset in minutes (`#7`).
pub fn world_city_utc_offset_min(name: &str) -> Option<i32> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    if let Some(rest) = upper.strip_prefix("UTC").or_else(|| upper.strip_prefix("GMT")) {
        let rest = rest.trim();
        if rest.is_empty() {
            return Some(0);
        }
        let sign = if rest.starts_with('-') { -1 } else { 1 };
        let body = rest.trim_start_matches(['+', '-']);
        if let Some((h, m)) = body.split_once(':') {
            let hh = h.parse::<i32>().ok()?.clamp(0, 14);
            let mm = m.parse::<i32>().ok()?.clamp(0, 59);
            return Some(sign * (hh * 60 + mm));
        }
        let hh = body.parse::<i32>().ok()?.clamp(0, 14);
        return Some(sign * hh * 60);
    }
    let key: String = upper
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    Some(match key.as_str() {
        "UTC" | "GMT" | "LONDON" | "DUBLIN" | "LISBON" | "REYKJAVIK" | "CASABLANCA" => 0,
        "PARIS" | "BERLIN" | "ROME" | "MADRID" | "AMSTERDAM" | "ZURICH" | "VIENNA" | "PRAGUE"
        | "WARSAW" | "STOCKHOLM" | "OSLO" | "LAGOS" => 60,
        "CAIRO" | "ATHENS" | "ISTANBUL" | "BUCHAREST" | "HELSINKI" | "KYIV" | "JERUSALEM"
        | "JOHANNESBURG" | "BEIRUT" => 120,
        "MOSCOW" | "RIYADH" | "DOHA" | "BAGHDAD" | "NAIROBI" | "KUWAIT" | "ANKARA" => 180,
        "TEHRAN" => 210,
        "DUBAI" | "ABUDHABI" | "BAKU" | "TBILISI" | "YEREVAN" | "MUSCAT" => 240,
        "KABUL" => 270,
        "KARACHI" | "LAHORE" | "ISLAMABAD" | "TASHKENT" | "DUSHANBE" | "ASHGABAT" => 300,
        "DELHI" | "NEWDELHI" | "MUMBAI" | "BENGALURU" | "KOLKATA" | "CHENNAI" | "COLOMBO" => 330,
        "KATHMANDU" => 345,
        "DHAKA" | "ALMATY" | "BISHKEK" => 360,
        "YANGON" => 390,
        "BANGKOK" | "JAKARTA" | "HANOI" | "HOCHIMINH" | "PHNOMPENH" => 420,
        "SINGAPORE" | "HONGKONG" | "BEIJING" | "SHANGHAI" | "TAIPEI" | "KUALALUMPUR"
        | "MANILA" | "PERTH" => 480,
        "TOKYO" | "OSAKA" | "SEOUL" | "PYONGYANG" => 540,
        "ADELAIDE" => 570,
        "SYDNEY" | "MELBOURNE" | "BRISBANE" => 600,
        "AUCKLAND" => 720,
        "HONOLULU" => -600,
        "ANCHORAGE" => -540,
        "LOSANGELES" | "SANFRANCISCO" | "SEATTLE" | "VANCOUVER" | "LASVEGAS" | "PHOENIX" => -480,
        "DENVER" | "SALTLAKECITY" | "CALGARY" => -420,
        "CHICAGO" | "DALLAS" | "HOUSTON" | "MEXICOCITY" | "WINNIPEG" => -360,
        "NEWYORK" | "NYC" | "TORONTO" | "MIAMI" | "BOSTON" | "ATLANTA" | "WASHINGTON"
        | "MONTREAL" | "LIMA" | "BOGOTA" => -300,
        "HALIFAX" | "CARACAS" | "SANTIAGO" => -240,
        "SAOPAULO" | "RIODEJANEIRO" | "BUENOSAIRES" => -180,
        _ => return None,
    })
}

/// Parses up to 3 world cities from `World Clock` param.
pub fn parse_world_cities(param: &str) -> Vec<(String, i32)> {
    let mut out = Vec::new();
    for raw in param.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(off) = world_city_utc_offset_min(raw) {
            out.push((raw.to_ascii_uppercase(), off));
            if out.len() >= 3 {
                break;
            }
        }
    }
    if out.is_empty() {
        out.push(("LONDON".into(), 0));
        out.push(("TOKYO".into(), 540));
    }
    out
}

/// 5x7 monochrome dot-matrix bitmap (`[u8; 7]`, low 5 bits `0b10000` = leftmost pixel).
pub fn dot_glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x06, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '%' => [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
        '$' => [0x04, 0x0F, 0x14, 0x0E, 0x05, 0x1E, 0x04],
        '°' => [0x06, 0x09, 0x09, 0x06, 0x00, 0x00, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '▲' => [0x00, 0x04, 0x0E, 0x1F, 0x00, 0x00, 0x00],
        '▼' => [0x00, 0x00, 0x1F, 0x0E, 0x04, 0x00, 0x00],
        '·' => [0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00],
        _ => [0x00; 7],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherGlyphKind {
    Sun,
    PartlyCloudy,
    Cloud,
    Rain,
    Storm,
    Snow,
    Fog,
}

pub fn wmo_weather_info(code: i32) -> (&'static str, WeatherGlyphKind) {
    match code {
        0 => ("CLEAR", WeatherGlyphKind::Sun),
        1 | 2 => ("PARTLY", WeatherGlyphKind::PartlyCloudy),
        3 => ("CLOUDY", WeatherGlyphKind::Cloud),
        45 | 48 => ("FOGGY", WeatherGlyphKind::Fog),
        51 | 53 | 55 | 56 | 57 | 61 | 63 | 65 | 66 | 67 | 80 | 81 | 82 => {
            ("RAIN", WeatherGlyphKind::Rain)
        }
        71 | 73 | 75 | 77 | 85 | 86 => ("SNOW", WeatherGlyphKind::Snow),
        95 | 96 | 99 => ("STORM", WeatherGlyphKind::Storm),
        _ => ("CLEAR", WeatherGlyphKind::Sun),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockEntry {
    pub label: String,
    pub target: String,
}

pub const MAX_DOCK_ENTRIES: usize = 8;

/// The apps of a dock as they are saved, `|` alone for an empty one.
pub fn format_dock_entries(entries: &[DockEntry]) -> String {
    let plain = |label: &str| label.replace(['=', '|'], " ").trim().to_string();
    let parts: Vec<String> = entries.iter().map(|one| format!("{}={}", plain(&one.label), one.target)).collect();
    if parts.is_empty() {
        "|".into()
    } else {
        parts.join("|")
    }
}

pub fn parse_dock_entries(param: &str) -> Vec<DockEntry> {
    let source = if param.trim().is_empty() {
        "Explorer=explorer.exe|Browser=https://google.com|Terminal=wt.exe|Notepad=notepad.exe|Calc=calc.exe"
    } else {
        param
    };
    let mut out = Vec::new();
    for part in source.split('|').map(str::trim).filter(|s| !s.is_empty()) {
        if let Some((label, target)) = part.split_once('=') {
            let l = label.trim();
            let t = target.trim();
            if !t.is_empty() {
                out.push(DockEntry {
                    label: if l.is_empty() { t.into() } else { l.into() },
                    target: t.into(),
                });
            }
        } else {
            let label = part
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or(part)
                .trim_end_matches(".exe")
                .trim_end_matches(".lnk")
                .to_string();
            out.push(DockEntry {
                label: if label.is_empty() { "App".into() } else { label },
                target: part.into(),
            });
        }
        if out.len() >= MAX_DOCK_ENTRIES {
            break;
        }
    }
    out
}

pub fn parse_ticker_symbols(param: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in param.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let sym = raw
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '.')
            .collect::<String>()
            .to_ascii_uppercase();
        if !sym.is_empty() && !out.contains(&sym) {
            out.push(sym);
            if out.len() >= 2 {
                break;
            }
        }
    }
    if out.is_empty() {
        out.push("BTC".into());
        out.push("NVDA".into());
    }
    out
}

pub fn is_known_crypto_symbol(sym: &str) -> Option<&'static str> {
    match sym.to_ascii_uppercase().as_str() {
        "BTC" => Some("bitcoin"),
        "ETH" => Some("ethereum"),
        "SOL" => Some("solana"),
        "BNB" => Some("binancecoin"),
        "XRP" => Some("ripple"),
        "DOGE" => Some("dogecoin"),
        "ADA" => Some("cardano"),
        "TON" => Some("the-open-network"),
        "AVAX" => Some("avalanche-2"),
        "LINK" => Some("chainlink"),
        "LTC" => Some("litecoin"),
        "DOT" => Some("polkadot"),
        "TRX" => Some("tron"),
        "SUI" => Some("sui"),
        "PEPE" => Some("pepe"),
        _ => None,
    }
}

/// Safe recursive-descent math expression evaluator for `#20 Translucent Spotlight Pill`.
pub fn eval_spotlight_math(raw: &str) -> Option<f64> {
    let cleaned: String = raw
        .trim()
        .trim_start_matches('=')
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if cleaned.is_empty()
        || !cleaned
            .bytes()
            .any(|b| matches!(b, b'+' | b'-' | b'*' | b'/' | b'%' | b'('))
    {
        return None;
    }
    let bytes = cleaned.as_bytes();
    let mut pos = 0usize;
    let val = parse_expr(bytes, &mut pos)?;
    if pos != bytes.len() || !val.is_finite() {
        return None;
    }
    Some(val)
}

fn parse_expr(bytes: &[u8], pos: &mut usize) -> Option<f64> {
    let mut acc = parse_term(bytes, pos)?;
    while *pos < bytes.len() {
        match bytes[*pos] {
            b'+' => {
                *pos += 1;
                acc += parse_term(bytes, pos)?;
            }
            b'-' => {
                *pos += 1;
                acc -= parse_term(bytes, pos)?;
            }
            _ => break,
        }
    }
    Some(acc)
}

fn parse_term(bytes: &[u8], pos: &mut usize) -> Option<f64> {
    let mut acc = parse_factor(bytes, pos)?;
    while *pos < bytes.len() {
        match bytes[*pos] {
            b'*' => {
                *pos += 1;
                acc *= parse_factor(bytes, pos)?;
            }
            b'/' => {
                *pos += 1;
                let rhs = parse_factor(bytes, pos)?;
                if rhs.abs() < f64::EPSILON {
                    return None;
                }
                acc /= rhs;
            }
            b'%' => {
                *pos += 1;
                let rhs = parse_factor(bytes, pos)?;
                if rhs.abs() < f64::EPSILON {
                    return None;
                }
                acc %= rhs;
            }
            _ => break,
        }
    }
    Some(acc)
}

fn parse_factor(bytes: &[u8], pos: &mut usize) -> Option<f64> {
    if *pos >= bytes.len() {
        return None;
    }
    if bytes[*pos] == b'+' {
        *pos += 1;
        return parse_factor(bytes, pos);
    }
    if bytes[*pos] == b'-' {
        *pos += 1;
        return Some(-parse_factor(bytes, pos)?);
    }
    if bytes[*pos] == b'(' {
        *pos += 1;
        let inner = parse_expr(bytes, pos)?;
        if *pos >= bytes.len() || bytes[*pos] != b')' {
            return None;
        }
        *pos += 1;
        return Some(inner);
    }
    let start = *pos;
    let mut seen_dot = false;
    while *pos < bytes.len() {
        let b = bytes[*pos];
        if b.is_ascii_digit() {
            *pos += 1;
        } else if b == b'.' && !seen_dot {
            seen_dot = true;
            *pos += 1;
        } else {
            break;
        }
    }
    if *pos == start {
        return None;
    }
    let slice = std::str::from_utf8(&bytes[start..*pos]).ok()?;
    slice.parse::<f64>().ok()
}

pub fn format_math_result(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 && v.abs() < 1e15 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dock_is_read_back_as_it_was_saved() {
        let one = |label: &str, target: &str| DockEntry { label: label.into(), target: target.into() };
        let apps = vec![one("Code", "shell:AppsFolder\\Microsoft.Code"), one("Site", "https://a.com/?q=1")];
        assert_eq!(parse_dock_entries(&format_dock_entries(&apps)), apps);
        assert_eq!(format_dock_entries(&[one("a=b|c", "x.exe")]), "a b c=x.exe");
        assert!(parse_dock_entries(&format_dock_entries(&[])).is_empty());
    }

    #[test]
    fn choices_include_what_the_widget_starts_with() {
        for entry in WIDGET_CATALOG {
            let choices = param_choices(entry.slug);
            assert!(
                choices.is_empty() || choices.iter().any(|c| c.0 == entry.default_param),
                "{}",
                entry.slug
            );
            assert!(choices.len() <= 4);
        }
        assert_eq!(param_choice("nothing_uptime", "30"), Some(1));
        assert_eq!(param_choice("mond_clock", "12H"), Some(1));
        assert_eq!(param_choice("mond_clock", "7"), None);
        assert_eq!(default_opacity("mond_clock", "glass"), 85);
        assert_eq!(default_opacity("mond_clock", "clear"), 0);
        assert_eq!((default_opacity("tile_clock", "auto"), default_opacity("tile_clock", "glass")), (100, 85));
    }

    #[test]
    fn catalog_contains_all_selected_widgets() {
        let expected: [u8; 39] = [
            1, 2, 3, 4, 5, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 19, 20, 21, 22, 25, 26, 27, 29,
            30, 31, 32, 33, 34, 35, 49, 50, 51, 52, 53, 54, 55, 56, 57,
        ];
        let mut actual: Vec<u8> = WIDGET_CATALOG.iter().map(|e| e.number).collect();
        actual.sort_unstable();
        assert_eq!(actual.len(), 39);
        assert_eq!(actual.as_slice(), &expected);
        for e in WIDGET_CATALOG {
            assert_eq!(find_catalog(e.slug).map(|c| c.number), Some(e.number));
            assert_eq!(
                find_catalog(&format!("#{}", e.number)).map(|c| c.slug),
                Some(e.slug)
            );
        }
    }

    #[test]
    fn default_widgets_settings_are_empty_and_disabled() {
        let def = WidgetsSettings::default();
        assert!(!def.enabled);
        assert!(!def.global_locked);
        assert!(def.widgets.is_empty());
        assert!(!def.any_active());
    }

    #[test]
    fn settings_json_roundtrip_and_starter_pack() {
        let mut s = WidgetsSettings::starter_pack(1920, 1080);
        assert!(s.enabled);
        assert_eq!(s.widgets.len(), 5);
        s.global_locked = true;
        s.widgets[0].accent_rgb = 0xEF4444;
        s.widgets[0].scale_pct = 135;
        s.widgets[0].opacity_pct = 42;
        s.widgets[0].surface = "glass".into();
        let parsed = WidgetsSettings::parse(&Json::parse(&s.json().dump()).unwrap()).unwrap();
        assert_eq!(parsed, s);
    }

    #[test]
    fn word_clock_highlights_accurate_phrases() {
        let s0 = word_clock_state(16, 0);
        assert!(s0.active[0][0] && s0.active[0][1]);
        assert!(s0.active[0][3] && s0.active[0][4]);
        assert!(s0.active[6][0] && s0.active[6][3]);
        assert!(s0.active[9][5] && s0.active[9][10]);
        assert_eq!(s0.minute_pips, 0);

        let s42 = word_clock_state(16, 42);
        assert!(s42.active[2][0] && s42.active[2][5]);
        assert!(s42.active[3][9] && s42.active[3][10]);
        assert!(s42.active[6][4] && s42.active[6][7]);
        assert_eq!(s42.minute_pips, 2);
    }

    #[test]
    fn month_calendar_grid_handles_leap_feb_and_dec_2026() {
        let feb24 = month_calendar_grid(2024, 2, false);
        assert_eq!(feb24.days, 29);
        assert_eq!(feb24.first_col, 3);
        assert_eq!(feb24.cells[3], 1);
        assert_eq!(feb24.cells[3 + 28], 29);

        let dec26 = month_calendar_grid(2026, 12, false);
        assert_eq!(dec26.days, 31);
        assert_eq!(dec26.first_col, 1);
        assert_eq!(dec26.cells[14], 14);
    }

    #[test]
    fn math_eval_world_tz_and_dots_work() {
        assert_eq!(eval_spotlight_math("=24*365"), Some(8760.0));
        assert_eq!(eval_spotlight_math("(12 + 8) / 4"), Some(5.0));
        assert_eq!(eval_spotlight_math("10 / 0"), None);
        assert_eq!(eval_spotlight_math("notepad"), None);

        assert_eq!(world_city_utc_offset_min("London"), Some(0));
        assert_eq!(world_city_utc_offset_min("Tokyo"), Some(540));
        assert_eq!(world_city_utc_offset_min("Kabul"), Some(270));
        assert_eq!(world_city_utc_offset_min("UTC-5:30"), Some(-330));

        assert_eq!(dot_glyph_5x7('0')[0], 0x0E);
        assert_eq!(kanji_weekday(1), "月曜日");
    }

    #[test]
    fn snap_position_stays_inside_work_area() {
        let (x, y) = snap_position("bottom-right", 240, 100, 100, 50, 1920, 1040);
        assert_eq!(x, 100 + 1920 - 240 - 28);
        assert_eq!(y, 50 + 1040 - 100 - 28);
    }
}
