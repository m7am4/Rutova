//! The colours of everything the search program draws.

use rutova_core::search::book::THEMES;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colors {
    pub light: bool,
    pub ground: u32,
    pub front: u32,
    pub raised: u32,
    pub line: u32,
    pub edge: u32,
    pub text: u32,
    pub soft: u32,
    pub faint: u32,
    pub warn: u32,
    pub main: u32,
    pub on_main: u32,
    pub button: u32,
    pub shine: u32,
}

const DARK: Colors = Colors {
    light: false,
    ground: 0x1D1D1D,
    front: 0x262626,
    raised: 0x252525,
    line: 0x343434,
    edge: 0x4A4A4A,
    text: 0xFFFFFF,
    soft: 0xA4A4A4,
    faint: 0x787878,
    warn: 0xFFB4A8,
    main: 0xEDEDED,
    on_main: 0x161616,
    button: 0x3C3C3C,
    shine: 0xFFFFFF,
};

const LIGHT: Colors = Colors {
    light: true,
    ground: 0xF6F6F6,
    front: 0xFFFFFF,
    raised: 0xEAEAEA,
    line: 0xDADADA,
    edge: 0xBEBEBE,
    text: 0x161616,
    soft: 0x5A5A5A,
    faint: 0x6E6E6E,
    warn: 0xB3261E,
    main: 0x222222,
    on_main: 0xFFFFFF,
    button: 0xDEDEDE,
    shine: 0x000000,
};

const BLACK: Colors = Colors { ground: 0x000000, front: 0x141414, raised: 0x121212, line: 0x262626, edge: 0x3E3E3E, ..DARK };

const PAPER: Colors = Colors {
    ground: 0xF5EFE3,
    front: 0xFCF8EF,
    raised: 0xEBE3D3,
    line: 0xDCD2BE,
    edge: 0xC0B49C,
    text: 0x2B2418,
    soft: 0x62573F,
    faint: 0x71664F,
    main: 0x3A3020,
    on_main: 0xFCF8EF,
    button: 0xE2D8C4,
    ..LIGHT
};

const FOREST: Colors = Colors {
    ground: 0x17201B,
    front: 0x1F2A24,
    raised: 0x1E2923,
    line: 0x2D3A33,
    edge: 0x43544B,
    soft: 0xA2B3A9,
    faint: 0x7A8C82,
    main: 0xDDEBE2,
    on_main: 0x122019,
    button: 0x33433A,
    ..DARK
};

const PLUM: Colors = Colors {
    ground: 0x211A22,
    front: 0x2B222C,
    raised: 0x2A212B,
    line: 0x3B303D,
    edge: 0x56475A,
    soft: 0xB4A5B7,
    faint: 0x8D7D90,
    main: 0xEFE2F1,
    on_main: 0x221823,
    button: 0x443647,
    ..DARK
};

const ALL: [Colors; THEMES.len() - 1] = [DARK, BLACK, LIGHT, PAPER, FOREST, PLUM];

static NOW: AtomicUsize = AtomicUsize::new(0);

pub fn now() -> &'static Colors {
    &ALL[NOW.load(Relaxed)]
}

/// `windows_light` is asked only for the theme that follows Windows.
pub fn choose(theme: &str, windows_light: impl Fn() -> bool) -> bool {
    let at = match THEMES.iter().position(|known| known.0 == theme) {
        Some(0) => usize::from(windows_light()) * 2,
        Some(at) => at - 1,
        None => 0,
    };
    NOW.swap(at, Relaxed) != at
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bright(rgb: u32) -> f64 {
        let part = |shift: u32| {
            let c = f64::from((rgb >> shift) & 0xFF) / 255.0;
            if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (a, b) = (bright(a), bright(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn every_theme_can_be_read() {
        for (at, c) in ALL.iter().enumerate() {
            for ground in [c.ground, c.front, c.raised] {
                assert!(contrast(c.text, ground) > 10.0, "{at}");
                assert!(contrast(c.soft, ground) > 4.5, "{at}");
                assert!(contrast(c.faint, ground) > 3.0, "{at}");
                assert!(contrast(c.warn, ground) > 4.5, "{at}");
            }
            assert!(contrast(c.on_main, c.main) > 7.0 && contrast(c.text, c.button) > 7.0, "{at}");
            assert_eq!(c.light, bright(c.ground) > 0.5);
        }
    }
}
