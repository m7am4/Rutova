//! Makes a small photo larger and clearer, once, before it becomes the wallpaper.

// ---- Size ----

const MOST_TIMES: f64 = 4.0;
const MOST_WIDTH: u32 = 3840;
const MOST_HEIGHT: u32 = 2160;

/// The size a photo grows to so it covers the screen, or none when it is large enough.
pub fn target_size(width: u32, height: u32, screen: (u32, u32)) -> Option<(u32, u32)> {
    if width < 2 || height < 2 {
        return None;
    }
    let (w, h) = (f64::from(width), f64::from(height));
    let (mut wide, mut tall) = (screen.0.clamp(1, MOST_WIDTH), screen.1.clamp(1, MOST_WIDTH));
    if u64::from(wide) * u64::from(tall) > u64::from(MOST_WIDTH) * u64::from(MOST_HEIGHT) {
        (wide, tall) = (MOST_WIDTH, MOST_HEIGHT);
    }
    let times = (f64::from(wide) / w).max(f64::from(tall) / h).min(MOST_TIMES);
    let room = f64::from(MOST_WIDTH) * f64::from(MOST_HEIGHT) * 1.5;
    let times = times.min((room / (w * h)).sqrt());
    if times < 1.02 {
        return None;
    }
    Some(((w * times).round() as u32, (h * times).round() as u32))
}

// ---- Threads ----

/// Runs `work` on bands of whole rows, a few at the same time.
fn bands<T: Send>(out: &mut [T], row: usize, work: impl Fn(usize, &mut [T]) + Sync) {
    let rows = out.len() / row;
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).div_ceil(2).clamp(1, 6);
    let each = rows.div_ceil(threads).max(1);
    let work = &work;
    std::thread::scope(|scope| {
        for (index, band) in out.chunks_mut(each * row).enumerate() {
            scope.spawn(move || {
                for (y, line) in band.chunks_mut(row).enumerate() {
                    work(index * each + y, line);
                }
            });
        }
    });
}

// ---- Enlarging ----

const TAPS: usize = 6;

/// For each new pixel: the first old pixel it reads and the share of each of six.
fn shares(from: u32, to: u32) -> Vec<(i32, [f32; TAPS])> {
    let step = f64::from(from) / f64::from(to);
    let sinc = |x: f64| if x.abs() < 1e-9 { 1.0 } else { (x * std::f64::consts::PI).sin() / (x * std::f64::consts::PI) };
    (0..to)
        .map(|at| {
            let centre = (f64::from(at) + 0.5) * step - 0.5;
            let first = centre.floor() as i32 - 2;
            let mut share = [0f64; TAPS];
            for (index, value) in share.iter_mut().enumerate() {
                let x = centre - f64::from(first + index as i32);
                *value = if x.abs() < 3.0 { sinc(x) * sinc(x / 3.0) } else { 0.0 };
            }
            let sum: f64 = share.iter().sum();
            (first, share.map(|value| (value / sum) as f32))
        })
        .collect()
}

/// Keeps a value within its four neighbours, so edges get no halo.
fn within(value: f32, near: [f32; 4]) -> f32 {
    let (low, high) = near.iter().fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
    value.clamp(low, high)
}

/// Enlarges in both directions.
fn enlarge(pixels: &[u8], w: usize, h: usize, nw: usize, nh: usize) -> Vec<u8> {
    let across = shares(w as u32, nw as u32);
    let mut wide = vec![0f32; nw * h * 3];
    bands(&mut wide, nw * 3, |y, line| {
        let old = &pixels[y * w * 4..(y + 1) * w * 4];
        for (out, (first, share)) in line.chunks_exact_mut(3).zip(&across) {
            let at = |tap: usize| (first + tap as i32).clamp(0, w as i32 - 1) as usize * 4;
            for (c, value) in out.iter_mut().enumerate() {
                let sum: f32 = (0..TAPS).map(|tap| f32::from(old[at(tap) + c]) * share[tap]).sum();
                *value = within(sum, std::array::from_fn(|tap| f32::from(old[at(tap + 1) + c])));
            }
        }
    });
    let down = shares(h as u32, nh as u32);
    let mut out = vec![255u8; nw * nh * 4];
    bands(&mut out, nw * 4, |y, line| {
        let (first, share) = &down[y];
        let rows: [&[f32]; TAPS] = std::array::from_fn(|tap| {
            let row = (first + tap as i32).clamp(0, h as i32 - 1) as usize;
            &wide[row * nw * 3..(row + 1) * nw * 3]
        });
        for (x, out) in line.chunks_exact_mut(4).enumerate() {
            for c in 0..3 {
                let i = x * 3 + c;
                let sum: f32 = (0..TAPS).map(|tap| rows[tap][i] * share[tap]).sum();
                out[c] = within(sum, std::array::from_fn(|tap| rows[tap + 1][i])).clamp(0.0, 255.0).round() as u8;
            }
        }
    });
    out
}

// ---- Clearing up ----

fn light(pixel: &[u8]) -> f32 {
    f32::from(pixel[0]) * 0.114 + f32::from(pixel[1]) * 0.587 + f32::from(pixel[2]) * 0.299
}

/// Smooths faint grain and JPEG marks in flat places, and leaves real edges alone.
fn calm(pixels: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![255u8; pixels.len()];
    bands(&mut out, w * 4, |y, line| {
        for x in 0..w {
            let own = &pixels[(y * w + x) * 4..][..4];
            let mut sum = [f32::from(own[0]) * 2.0, f32::from(own[1]) * 2.0, f32::from(own[2]) * 2.0];
            let mut weight = 2.0;
            for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
                let nx = (x as i32 + dx).clamp(0, w as i32 - 1) as usize;
                let ny = (y as i32 + dy).clamp(0, h as i32 - 1) as usize;
                let other = &pixels[(ny * w + nx) * 4..][..4];
                let far = (0..3).map(|c| own[c].abs_diff(other[c])).max().unwrap_or(0);
                let share = (1.0 - f32::from(far) / 9.0).max(0.0);
                for c in 0..3 {
                    sum[c] += f32::from(other[c]) * share;
                }
                weight += share;
            }
            for c in 0..3 {
                line[x * 4 + c] = (sum[c] / weight).round() as u8;
            }
        }
    });
    out
}

/// Light of the picture, blurred over `reach` pixels each way.
fn blurred(source: &[f32], w: usize, h: usize, reach: usize) -> Vec<f32> {
    let size = (reach * 2 + 1) as f32;
    let mut across = vec![0f32; source.len()];
    bands(&mut across, w, |y, line| {
        let row = &source[y * w..(y + 1) * w];
        for (x, out) in line.iter_mut().enumerate() {
            let near = |d: usize| row[x.saturating_sub(d)] + row[(x + d).min(w - 1)];
            *out = (row[x] + (1..=reach).map(near).sum::<f32>()) / size;
        }
    });
    let mut out = vec![0f32; source.len()];
    bands(&mut out, w, |y, line| {
        let row = |at: usize| &across[at * w..(at + 1) * w];
        line.copy_from_slice(row(y));
        for d in 1..=reach {
            let (up, down) = (row(y.saturating_sub(d)), row((y + d).min(h - 1)));
            for ((out, a), b) in line.iter_mut().zip(up).zip(down) {
                *out += a + b;
            }
        }
        line.iter_mut().for_each(|value| *value /= size);
    });
    out
}

/// Smooths along each line but never across it, so slanted lines lose their stairs.
fn straighten(pixels: &[u8], w: usize, h: usize, times: f32) -> Vec<u8> {
    let own: Vec<f32> = pixels.chunks_exact(4).map(light).collect();
    let soft = blurred(&own, w, h, times.ceil().clamp(1.0, 3.0) as usize);
    let soft = &soft;
    let mut out = pixels.to_vec();
    bands(&mut out, w * 4, |y, line| {
        let (up, down) = (y.saturating_sub(1) * w, (y + 1).min(h - 1) * w);
        for x in 0..w {
            let (left, right) = (x.saturating_sub(1), (x + 1).min(w - 1));
            let gx = soft[y * w + right] - soft[y * w + left] + 0.5 * (soft[up + right] - soft[up + left] + soft[down + right] - soft[down + left]);
            let gy = soft[down + x] - soft[up + x] + 0.5 * (soft[down + left] - soft[up + left] + soft[down + right] - soft[up + right]);
            let steep = (gx * gx + gy * gy).sqrt();
            let sure = ((steep - 3.0) / 9.0).clamp(0.0, 1.0);
            if sure == 0.0 {
                continue;
            }
            let (dx, dy) = (-gy / steep * times * 0.75, gx / steep * times * 0.75);
            let mut sum = [0f32; 3];
            for (step, share) in [(-2.0f32, 0.12f32), (-1.0, 0.23), (0.0, 0.30), (1.0, 0.23), (2.0, 0.12)] {
                let px = (x as f32 + dx * step).clamp(0.0, (w - 1) as f32);
                let py = (y as f32 + dy * step).clamp(0.0, (h - 1) as f32);
                let (x0, y0) = (px as usize, py as usize);
                let (fx, fy) = (px - x0 as f32, py - y0 as f32);
                let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
                let corners = [
                    (y0 * w + x0, (1.0 - fx) * (1.0 - fy)),
                    (y0 * w + x1, fx * (1.0 - fy)),
                    (y1 * w + x0, (1.0 - fx) * fy),
                    (y1 * w + x1, fx * fy),
                ];
                for (at, part) in corners {
                    for c in 0..3 {
                        sum[c] += f32::from(pixels[at * 4 + c]) * part * share;
                    }
                }
            }
            for (value, smooth) in line[x * 4..x * 4 + 3].iter_mut().zip(sum) {
                let old = f32::from(*value);
                *value = (old + (smooth - old) * sure).round() as u8;
            }
        }
    });
    out
}

/// Sharpens edges by how much the photo grew, without rims around them or new grain.
fn sharpen(pixels: &mut [u8], w: usize, h: usize, times: f32) {
    let own: Vec<f32> = pixels.chunks_exact(4).map(light).collect();
    let reach = (times * 0.75).round().clamp(1.0, 3.0) as usize;
    let soft = blurred(&blurred(&own, w, h, reach), w, h, reach);
    let strength = (0.55 + 0.25 * (times - 1.0)).clamp(0.55, 1.1);
    let (own, soft) = (&own, &soft);
    bands(pixels, w * 4, |y, line| {
        for x in 0..w {
            let at = y * w + x;
            let edge = own[at] - soft[at];
            let sure = ((edge.abs() - 1.0) / 3.0).clamp(0.0, 1.0);
            if sure == 0.0 {
                continue;
            }
            let (mut low, mut high) = (own[at], own[at]);
            for ny in [y.saturating_sub(reach), y, (y + reach).min(h - 1)] {
                for nx in [x.saturating_sub(reach), x, (x + reach).min(w - 1)] {
                    low = low.min(own[ny * w + nx]);
                    high = high.max(own[ny * w + nx]);
                }
            }
            let change = (own[at] + edge * strength * sure).clamp(low - 1.0, high + 1.0) - own[at];
            for value in &mut line[x * 4..x * 4 + 3] {
                *value = (f32::from(*value) + change).clamp(0.0, 255.0).round() as u8;
            }
        }
    });
}

/// The photo made ready for a screen of that size, or none when it needs no help.
/// Pixels are blue, green, red and one unused byte.
pub fn enhance(pixels: &[u8], width: u32, height: u32, screen: (u32, u32)) -> Option<(Vec<u8>, u32, u32)> {
    let (nw, nh) = target_size(width, height, screen)?;
    let (w, h) = (width as usize, height as usize);
    if pixels.len() < w * h * 4 {
        return None;
    }
    let clean = calm(&pixels[..w * h * 4], w, h);
    let times = nw as f32 / width as f32;
    let (w2, h2) = (nw as usize, nh as usize);
    let mut large = straighten(&enlarge(&clean, w, h, w2, h2), w2, h2, times);
    sharpen(&mut large, w2, h2, times);
    Some((large, nw, nh))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo(w: usize, h: usize, at: impl Fn(usize, usize) -> u8) -> Vec<u8> {
        (0..w * h).flat_map(|i| { let v = at(i % w, i / w); [v, v, v, 255] }).collect()
    }

    #[test]
    fn only_photos_smaller_than_the_screen_grow() {
        let full = (1920, 1080);
        assert_eq!(target_size(1920, 1080, full), None);
        assert_eq!(target_size(3000, 2000, full), None);
        assert_eq!(target_size(1900, 1070, full), None);
        assert_eq!(target_size(1280, 720, full), Some((1920, 1080)));
        assert_eq!(target_size(1000, 1000, full), Some((1920, 1920)));
        assert_eq!(target_size(1920, 1080, (3840, 2160)), Some((3840, 2160)));
    }

    #[test]
    fn a_photo_never_grows_more_than_four_times_or_without_limit() {
        assert_eq!(target_size(100, 100, (1920, 1080)), Some((400, 400)));
        let (w, h) = target_size(500, 9000, (3840, 2160)).unwrap_or((500, 9000));
        assert!(u64::from(w) * u64::from(h) <= 3840 * 2160 * 3 / 2 + 20_000);
        assert_eq!(target_size(0, 50, (1920, 1080)), None);
        assert_eq!(target_size(1, 50, (1920, 1080)), None);
    }

    #[test]
    fn flat_colour_stays_the_same() {
        let (out, w, h) = enhance(&photo(64, 40, |_, _| 90), 64, 40, (128, 80)).unwrap();
        assert_eq!((w, h, out.len()), (128, 80, 128 * 80 * 4));
        assert!(out.chunks_exact(4).all(|p| p[0] == 90 && p[1] == 90 && p[2] == 90 && p[3] == 255));
    }

    #[test]
    fn faint_grain_in_flat_places_gets_calmer() {
        let (out, ..) = enhance(&photo(64, 40, |x, y| 100 + ((x * 7 + y * 13) % 5) as u8), 64, 40, (192, 120)).unwrap();
        let (low, high) = out.chunks_exact(4).fold((255, 0), |(l, h), p| (p[0].min(l), p[0].max(h)));
        assert!(high - low <= 4, "{low} to {high}");
    }

    #[test]
    fn an_edge_is_steeper_than_plain_stretching_and_has_no_rim() {
        let (out, w, _) = enhance(&photo(64, 40, |x, _| if x < 32 { 60 } else { 190 }), 64, 40, (192, 120)).unwrap();
        let row: Vec<i32> = out[60 * w as usize * 4..][..w as usize * 4].chunks_exact(4).map(|p| i32::from(p[0])).collect();
        let steepest = row.windows(2).map(|p| p[1] - p[0]).max().unwrap();
        assert!(steepest > 130 / 3, "{steepest}");
        assert!(row.iter().all(|v| (48..=202).contains(v)), "{row:?}");
    }

    #[test]
    fn odd_sizes_and_short_data_are_safe() {
        assert!(enhance(&photo(3, 2, |x, _| x as u8), 3, 2, (1920, 1080)).is_some());
        assert!(enhance(&[0; 10], 64, 64, (1920, 1080)).is_none());
    }
}
