//! How the taskbar and Start menu styles look.

/// Blurred glass with a film of colour over it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glass {
    pub blur: f32,
    pub saturation: f32,
    pub rgb: u32,
    pub film: f32,
}

const DARK: u32 = 0x101010;

/// `None` for styles without glass, such as Clear.
pub fn taskbar_glass(style: &str) -> Option<Glass> {
    let (blur, saturation, film) = match style {
        "pill" => (9.0, 1.24, 0.04),
        "islands" => (10.0, 1.26, 0.03),
        "shelf" => (15.0, 1.36, 0.24),
        "prism" => (18.0, 1.44, 0.22),
        _ => return None,
    };
    Some(Glass { blur, saturation, rgb: DARK, film })
}

pub fn start_glass(style: &str) -> Option<Glass> {
    match style {
        "glass" => Some(Glass { blur: 12.0, saturation: 1.22, rgb: 0xD6D6D6, film: 0.12 }),
        "prism" => Some(Glass { blur: 16.0, saturation: 1.42, rgb: DARK, film: 0.18 }),
        _ => None,
    }
}

impl Glass {
    /// The film with black laid over it, as one colour and its strength.
    pub fn film(&self, darkness: f32) -> (u32, f32) {
        let dark = darkness.clamp(0.0, 1.0);
        let left = self.film * (1.0 - dark);
        let alpha = dark + left;
        if alpha <= 0.0 {
            return (0, 0.0);
        }
        let part = |shift: u32| {
            let value = ((self.rgb >> shift) & 0xFF) as f32 * left / alpha;
            (value.round() as u32) << shift
        };
        (part(16) | part(8) | part(0), alpha)
    }
}

/// The shape behind the live stats.
pub fn stats_film(style: &str, darkness: f32) -> Option<(u32, f32)> {
    let film = match style {
        "islands" => 0.36,
        "shelf" => 0.48,
        _ => return None,
    };
    Some(Glass { blur: 0.0, saturation: 1.0, rgb: DARK, film }.film(darkness))
}

pub const PRISM_EDGE: [(u32, f32); 3] = [(0x5CE6FF, 0.80), (0xEBF7FF, 0.90), (0x9B7BFF, 0.78)];

/// Place of a taskbar style, in pixels of a taskbar that is 48 high.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarFrame {
    pub side: u32,
    pub top: u32,
    pub bottom: u32,
    pub radius: u32,
    pub pad: u32,
}

/// `corner` 0 picks the corners that suit the style.
pub fn bar_frame(style: &str, floating: bool, corner: u32, margin_x: u32, margin_y: u32) -> BarFrame {
    let or = |own: u32| if corner > 0 { corner } else { own };
    let (side, top, bottom, radius, pad) = match style {
        "pill" => {
            let wide = margin_y > 4;
            let gap = |own: u32| if wide { margin_y.min(12) } else { own };
            (margin_x.clamp(12, 120), gap(3), gap(5), or(20), 0)
        }
        "islands" => (12, 3, 5, or(15), 12),
        "shelf" => (12, 2, 0, or(20), 18),
        "prism" => (10, 2, 4, or(14), 0),
        "clear" if floating => {
            let y = margin_y.clamp(2, 12);
            (margin_x.clamp(2, 120), y, y, or(12), 0)
        }
        _ => (0, 0, 0, 0, 0),
    };
    BarFrame { side, top, bottom, radius, pad }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn darkness_reaches_solid_black_and_never_gets_lighter() {
        let styles = ["pill", "islands", "shelf", "prism"].map(taskbar_glass);
        for glass in styles.into_iter().chain(["glass", "prism"].map(start_glass)) {
            let glass = glass.unwrap();
            assert_eq!(glass.film(0.0), (glass.rgb, glass.film));
            assert_eq!(glass.film(1.0), (0, 1.0));
            let seen = |step: u32| {
                let (rgb, alpha) = glass.film(step as f32 / 100.0);
                (rgb & 0xFF) as f32 * alpha + 255.0 * (1.0 - alpha)
            };
            for step in 1..=100 {
                assert!(seen(step) <= seen(step - 1) + 0.6, "step {step}");
            }
        }
        assert!(taskbar_glass("clear").is_none() && start_glass("clear").is_none());
    }

    #[test]
    fn automatic_corners_are_round_for_every_shape() {
        for style in ["pill", "islands", "shelf", "prism"] {
            assert!(bar_frame(style, false, 0, 12, 4).radius > 0, "{style}");
            assert_eq!(bar_frame(style, false, 7, 12, 4).radius, 7, "{style}");
        }
        assert_eq!(bar_frame("clear", false, 9, 12, 4), bar_frame("normal", true, 0, 0, 0));
    }
}
