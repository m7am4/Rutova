//! Eases what is drawn towards what is true, so the interface glides instead of jumping.

use std::collections::HashMap;

/// What is moving on a control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Hover,
    Press,
    On,
    Knob,
    List,
    Scroll,
    Popup,
    Enter,
    Camera,
    Rise,
    /// The picture making room for the panel, and the page buttons:
    Slide,
    /// The last page over the new one:
    Fade,
}

impl Part {
    /// Seconds in which about two thirds of the way is done.
    fn pace(self) -> f32 {
        match self {
            Self::Press | Self::Knob => 0.025,
            Self::Hover => 0.040,
            Self::Fade => 0.035,
            Self::On | Self::Popup | Self::Slide => 0.050,
            Self::Enter => 0.060,
            Self::List | Self::Scroll => 0.065,
            Self::Rise => 0.075,
            Self::Camera => 0.100,
        }
    }

    /// Distance that no longer shows.
    fn close_enough(self) -> f32 {
        match self {
            Self::Scroll | Self::Camera | Self::Slide => 0.4,
            Self::Rise => 0.002,
            Self::List => 0.006,
            _ => 0.012,
        }
    }
}

pub type Key = (i32, i32, Part);

struct Track {
    value: f32,
    target: f32,
    speed: f32,
    seen: u32,
}

pub struct Motion {
    tracks: HashMap<Key, Track>,
    paints: u32,
    pub enabled: bool,
}

impl Motion {
    pub fn new() -> Self {
        Self {
            tracks: HashMap::new(),
            paints: 0,
            enabled: true,
        }
    }

    /// Call once before each time the window is drawn.
    pub fn begin_paint(&mut self) {
        self.paints = self.paints.wrapping_add(1);
        let now = self.paints;
        self.tracks
            .retain(|key, track| key.2 == Part::Scroll || now.wrapping_sub(track.seen) < 4);
    }

    /// Where the part is drawn now, on its way to `target`.
    pub fn at(&mut self, key: Key, target: f32) -> f32 {
        let paints = self.paints;
        let track = self.tracks.entry(key).or_insert(Track {
            value: target,
            target,
            speed: 0.0,
            seen: paints,
        });
        let hidden = key.2 != Part::Scroll && paints.wrapping_sub(track.seen) > 1;
        track.seen = paints;
        track.target = target;
        if hidden || !self.enabled {
            track.value = target;
            track.speed = 0.0;
        }
        track.value
    }

    /// Puts the part there at once.
    pub fn jump(&mut self, key: Key, value: f32) {
        let seen = self.paints;
        self.tracks.insert(
            key,
            Track {
                value,
                target: value,
                speed: 0.0,
                seen,
            },
        );
    }

    pub fn value(&self, key: Key) -> Option<f32> {
        self.tracks.get(&key).map(|track| track.value)
    }

    pub fn moving(&self) -> bool {
        self.tracks.values().any(|track| track.value != track.target)
    }

    /// Moves everything on by `seconds` and returns what changed.
    pub fn step(&mut self, seconds: f32) -> Vec<Key> {
        let mut changed = Vec::new();
        for (key, track) in &mut self.tracks {
            if track.value == track.target {
                continue;
            }
            let seconds = seconds.max(0.0);
            let left = (-seconds / key.2.pace()).exp();
            let away = track.value - track.target;
            if matches!(key.2, Part::Camera | Part::Rise | Part::Slide) {
                let push = track.speed + away / key.2.pace();
                track.value = track.target + (away + push * seconds) * left;
                track.speed = (track.speed - push * seconds / key.2.pace()) * left;
            } else {
                track.value = track.target + away * left;
            }
            if !self.enabled || (track.target - track.value).abs() <= key.2.close_enough() {
                track.value = track.target;
                track.speed = 0.0;
            }
            changed.push(*key);
        }
        changed
    }
}

/// Colour between two colours.
pub fn mix(from: u32, to: u32, share: f32) -> u32 {
    let share = share.clamp(0.0, 1.0);
    [16, 8, 0].into_iter().fold(0, |rgb, shift| {
        let a = ((from >> shift) & 0xFF) as f32;
        let b = ((to >> shift) & 0xFF) as f32;
        rgb | (((a + (b - a) * share).round() as u32) << shift)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOVER: Key = (100, -1, Part::Hover);

    #[test]
    fn a_change_glides_and_then_stops() {
        let mut motion = Motion::new();
        motion.begin_paint();
        assert_eq!(motion.at(HOVER, 0.0), 0.0);
        assert!(!motion.moving());
        motion.begin_paint();
        assert_eq!(motion.at(HOVER, 1.0), 0.0);
        let mut last = 0.0;
        let mut frames = 0;
        while motion.moving() {
            assert_eq!(motion.step(1.0 / 60.0), vec![HOVER]);
            let now = motion.value(HOVER).unwrap();
            assert!(now > last && now <= 1.0);
            last = now;
            frames += 1;
            assert!(frames < 30, "takes too long");
        }
        assert_eq!(last, 1.0);
        assert!(frames >= 4, "too sudden");
        assert!(motion.step(1.0).is_empty());
    }

    #[test]
    fn the_camera_starts_gently_and_never_overshoots() {
        const VIEW: Key = (0, 0, Part::Camera);
        let mut motion = Motion::new();
        motion.at(VIEW, 0.0);
        motion.at(VIEW, 900.0);
        let (mut last, mut steps) = (0.0, Vec::new());
        while motion.moving() {
            motion.step(1.0 / 60.0);
            let now = motion.value(VIEW).unwrap();
            assert!(now >= last && now <= 900.0);
            steps.push(now - last);
            last = now;
            assert!(steps.len() < 80, "takes too long");
        }
        assert!(steps[0] < steps[3], "no gentle start");
        assert_eq!(last, 900.0);
    }

    #[test]
    fn frame_rate_does_not_change_the_speed() {
        let after = |frames: i32| {
            let mut motion = Motion::new();
            motion.at(HOVER, 0.0);
            motion.at(HOVER, 1.0);
            for _ in 0..frames {
                motion.step(0.05 / frames as f32);
            }
            motion.value(HOVER).unwrap()
        };
        assert!((after(3) - after(12)).abs() < 0.001);
    }

    #[test]
    fn nothing_glides_when_new_hidden_or_switched_off() {
        let mut motion = Motion::new();
        motion.begin_paint();
        assert_eq!(motion.at(HOVER, 1.0), 1.0);
        motion.begin_paint();
        motion.begin_paint();
        assert_eq!(motion.at(HOVER, 0.0), 0.0);
        motion.enabled = false;
        motion.begin_paint();
        assert_eq!(motion.at(HOVER, 1.0), 1.0);
        assert!(!motion.moving());
    }

    #[test]
    fn colours_mix_per_channel() {
        assert_eq!(mix(0x000000, 0xFFFFFF, 0.0), 0x000000);
        assert_eq!(mix(0x000000, 0xFFFFFF, 1.0), 0xFFFFFF);
        assert_eq!(mix(0x100000, 0x200010, 0.5), 0x180008);
    }
}
