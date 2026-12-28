//! Lets a wallpaper move with the sound the computer plays.

use rutova_win::widget_providers::AudioSpectrumWorker;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::DirectComposition::{IDCompositionDevice, IDCompositionMatrixTransform};

/// How much larger the picture gets on the strongest beat.
const MOST: f32 = 0.05;
const STEP: Duration = Duration::from_millis(13);

// Place of one wallpaper on its screen

pub struct Placed {
    pub device: IDCompositionDevice,
    pub transform: IDCompositionMatrixTransform,
    pub scale: (f32, f32),
    pub size: (f32, f32),
}

// DirectComposition objects may be used from any thread; the lock in `Place` keeps it to one at a time.
unsafe impl Send for Placed {}

/// Scale and offset that keep the middle of the screen in place.
fn matrix(scale: (f32, f32), size: (f32, f32), zoom: f32) -> [f32; 4] {
    [scale.0 * zoom, scale.1 * zoom, size.0 * (1.0 - zoom) / 2.0, size.1 * (1.0 - zoom) / 2.0]
}

impl Placed {
    pub fn zoom(&self, zoom: f32) {
        let [x, y, left, top] = matrix(self.scale, self.size, zoom);
        unsafe {
            let _ = self.transform.SetMatrixElement2(0, 0, x);
            let _ = self.transform.SetMatrixElement2(1, 1, y);
            let _ = self.transform.SetMatrixElement2(2, 0, left);
            let _ = self.transform.SetMatrixElement2(2, 1, top);
            let _ = self.device.Commit();
        }
    }
}

pub type Place = Arc<Mutex<Option<Placed>>>;

// From sound to movement

/// Fits quiet and loud music alike: a beat is measured against the loudest one lately.
#[derive(Default)]
struct Beat {
    loudest: f32,
    level: f32,
}

impl Beat {
    fn next(&mut self, bass: f32, seconds: f32) -> f32 {
        self.loudest = (self.loudest * (-seconds / 6.0).exp()).max(bass).max(0.004);
        let wanted = (bass / self.loudest).powi(2) * (bass / 0.004).min(1.0);
        let pace = if wanted > self.level { 0.035 } else { 0.22 };
        self.level += (wanted - self.level) * (1.0 - (-seconds / pace).exp());
        self.level
    }
}

/// Runs only while a wallpaper that moves with music is on screen.
#[derive(Default)]
pub struct Mover {
    stop: Option<Arc<AtomicBool>>,
    places: Vec<Weak<Mutex<Option<Placed>>>>,
}

impl Mover {
    pub fn sync(&mut self, places: &[&Place]) {
        let same = self.places.len() == places.len()
            && self.places.iter().zip(places).all(|(old, new)| old.as_ptr() == Arc::as_ptr(new));
        if same {
            return;
        }
        self.stop();
        self.places = places.iter().map(|place| Arc::downgrade(place)).collect();
        if self.places.is_empty() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (ended, places) = (stop.clone(), self.places.clone());
        let started = std::thread::Builder::new().name("rutova-music".into()).spawn(move || run(&ended, &places));
        self.stop = started.is_ok().then_some(stop);
    }

    fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.store(true, Ordering::Release);
        }
    }
}

impl Drop for Mover {
    fn drop(&mut self) {
        self.stop();
    }
}

fn zoom_all(places: &[Weak<Mutex<Option<Placed>>>], zoom: f32) {
    for place in places.iter().filter_map(Weak::upgrade) {
        if let Some(placed) = place.lock().unwrap().as_ref() {
            placed.zoom(zoom);
        }
    }
}

fn run(stop: &AtomicBool, places: &[Weak<Mutex<Option<Placed>>>]) {
    let mut sound = AudioSpectrumWorker::new();
    sound.set_enabled(true);
    let mut beat = Beat::default();
    let mut last = Instant::now();
    let mut moved = false;
    while !stop.load(Ordering::Acquire) {
        if !sound.is_active() && !moved {
            std::thread::sleep(Duration::from_millis(80));
            last = Instant::now();
            continue;
        }
        if unsafe { DwmFlush() }.is_err() {
            std::thread::sleep(STEP);
        }
        let passed = last.elapsed();
        if passed < STEP {
            continue;
        }
        last = Instant::now();
        let level = beat.next(sound.bass(), passed.as_secs_f32().min(0.1));
        moved = level > 0.002;
        zoom_all(places, if moved { 1.0 + MOST * level } else { 1.0 });
    }
    if moved {
        zoom_all(places, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_of_the_screen_stays_in_place() {
        let [x, _, left, _] = matrix((2.0, 2.0), (1920.0, 1080.0), 1.05);
        assert!((480.0 * x + left - 960.0).abs() < 0.01);
        assert!(left < 0.0 && 960.0 * x + left > 1920.0);
    }

    #[test]
    fn beats_move_the_same_for_quiet_and_loud_music_and_silence_rests() {
        for loud in [0.02, 0.4] {
            let mut beat = Beat::default();
            let mut most: f32 = 0.0;
            let mut least: f32 = 1.0;
            for step in 0..300 {
                let level = beat.next(if step % 30 < 5 { loud } else { loud * 0.2 }, 0.0166);
                if step > 100 {
                    (most, least) = (most.max(level), least.min(level));
                }
            }
            assert!(most > 0.7 && least < 0.4, "{most} {least}");
            for _ in 0..200 {
                beat.next(0.0, 0.0166);
            }
            assert!(beat.level < 0.002);
        }
    }
}
