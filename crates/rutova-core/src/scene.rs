//! Living wallpapers drawn from letters and signs, which answer the mouse.

use crate::playlist::Rng;
use crate::widgets::dot_glyph_5x7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneKind {
    Rain,
    Hole,
    Bats,
}

pub struct SceneInfo {
    pub kind: SceneKind,
    pub slug: &'static str,
    pub name: &'static str,
    pub about: &'static str,
}

pub const SCENES: [SceneInfo; 3] = [
    SceneInfo { kind: SceneKind::Rain, slug: "night-rain", name: "Night Rain", about: "The mouse is your umbrella" },
    SceneInfo { kind: SceneKind::Hole, slug: "black-hole", name: "Black Hole", about: "The mouse drops dust into it" },
    SceneInfo { kind: SceneKind::Bats, slug: "bats", name: "Bats", about: "They scatter from the mouse" },
];

/// A scene is kept as a picture of itself, so everything that shows pictures can show it.
pub const SCENE_ENDING: &str = ".scene.png";
pub const SCENE_FPS: u32 = 30;

pub fn scene_of(path: &str) -> Option<&'static SceneInfo> {
    let file = path.rsplit(['\\', '/']).next()?.to_ascii_lowercase();
    let slug = file.strip_suffix(SCENE_ENDING)?;
    SCENES.iter().find(|one| one.slug == slug)
}

// Signs

const RAMP: &[u8] = b" .:-=+*#%@";

fn glyph(sign: u8) -> [u8; 7] {
    match sign {
        b' ' => [0; 7],
        b'.' => [0, 0, 0, 0, 0, 0x04, 0],
        b':' => [0, 0, 0x04, 0, 0x04, 0, 0],
        b'-' => [0, 0, 0, 0x0E, 0, 0, 0],
        b'=' => [0, 0, 0x0E, 0, 0x0E, 0, 0],
        b'+' => [0, 0x04, 0x04, 0x1F, 0x04, 0x04, 0],
        b'*' => [0, 0x15, 0x0E, 0x1F, 0x0E, 0x15, 0],
        b'#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        b'%' => [0x19, 0x1A, 0x02, 0x04, 0x08, 0x0B, 0x13],
        b'@' => [0x0E, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0E],
        b'|' => [0x04; 7],
        b'/' => [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10],
        b'\\' => [0x10, 0x10, 0x08, 0x04, 0x02, 0x01, 0x01],
        b'_' => [0, 0, 0, 0, 0, 0, 0x1F],
        b'~' => [0, 0, 0x08, 0x15, 0x02, 0, 0],
        b'^' => [0x04, 0x0A, 0x11, 0, 0, 0, 0],
        b'\'' => [0x04, 0x04, 0, 0, 0, 0, 0],
        b'[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        other => dot_glyph_5x7(other as char),
    }
}

/// How much of each point of a cell a sign covers.
fn mask(sign: u8, cw: usize, ch: usize) -> Vec<u8> {
    let rows = glyph(sign);
    let mut out = Vec::with_capacity(cw * ch);
    const FINE: usize = 4;
    for y in 0..ch {
        for x in 0..cw {
            let mut lit = 0;
            for sub in 0..FINE * FINE {
                let fx = (x * FINE + sub % FINE) * 6 / (cw * FINE);
                let fy = (y * FINE + sub / FINE) * 10 / (ch * FINE);
                if fx < 5 && (1..8).contains(&fy) && rows[fy - 1] >> (4 - fx) & 1 == 1 {
                    lit += 1;
                }
            }
            out.push((lit * 255 / (FINE * FINE)) as u8);
        }
    }
    out
}

// The page of cells

type Light = [f32; 3];

const SHINE: f32 = 1.45;
const GLOW: f32 = 0.80;

fn dim(light: Light, by: f32) -> Light {
    light.map(|part| part * by)
}

struct Page {
    cols: usize,
    rows: usize,
    signs: Vec<u8>,
    ink: Vec<Light>,
    glow: Vec<Light>,
    spare: Vec<Light>,
}

/// One cell is this wide when it is 1 high.
const NARROW: f32 = 0.6;

impl Page {
    fn new(cols: usize, rows: usize) -> Self {
        let all = cols * rows;
        Self { cols, rows, signs: vec![b' '; all], ink: vec![[0.0; 3]; all], glow: vec![[0.0; 3]; all], spare: vec![[0.0; 3]; all] }
    }

    fn wide(&self) -> f32 {
        self.cols as f32 * NARROW
    }

    fn tall(&self) -> f32 {
        self.rows as f32
    }

    fn wipe(&mut self) {
        self.signs.fill(b' ');
        self.ink.fill([0.0; 3]);
    }

    fn at(&self, x: f32, y: f32) -> Option<usize> {
        let (col, row) = ((x / NARROW).floor(), y.floor());
        (col >= 0.0 && row >= 0.0 && (col as usize) < self.cols && (row as usize) < self.rows)
            .then(|| row as usize * self.cols + col as usize)
    }

    fn put(&mut self, x: f32, y: f32, sign: u8, light: Light) {
        if let Some(at) = self.at(x, y) {
            self.set(at, sign, light);
        }
    }

    /// The brighter one of two signs in a cell stays.
    fn set(&mut self, at: usize, sign: u8, light: Light) {
        let sum = |light: &Light| light.iter().sum::<f32>();
        if sum(&light) >= sum(&self.ink[at]) {
            self.signs[at] = sign;
            self.ink[at] = light;
        }
    }

    fn shade(&mut self, at: usize, amount: f32, light: Light) {
        let step = (amount.clamp(0.0, 1.0) * (RAMP.len() - 1) as f32).round() as usize;
        if step > 0 {
            self.set(at, RAMP[step], dim(light, 0.25 + 0.75 * amount.min(1.3)));
        }
    }

    fn spread_glow(&mut self) {
        const REACH: usize = 5;
        let (cols, rows) = (self.cols, self.rows);
        let part = 1.0 / (2 * REACH + 1) as f32;
        let blur = |from: &[Light], to: &mut [Light], lines: usize, length: usize, along: usize, across: usize, reach: usize| {
            for line in 0..lines {
                let start = line * across;
                let mut sum = [0.0f32; 3];
                for step in 0..reach.min(length) {
                    for k in 0..3 {
                        sum[k] += from[start + step * along][k];
                    }
                }
                for step in 0..length {
                    for k in 0..3 {
                        if step + reach < length {
                            sum[k] += from[start + (step + reach) * along][k];
                        }
                        if step > reach {
                            sum[k] -= from[start + (step - reach - 1) * along][k];
                        }
                        to[start + step * along][k] = (sum[k] * part).max(0.0);
                    }
                }
            }
        };
        blur(&self.ink, &mut self.spare, rows, cols, 1, cols, REACH);
        blur(&self.spare, &mut self.glow, cols, rows, cols, 1, 3);
        blur(&self.glow, &mut self.spare, rows, cols, 1, cols, REACH);
        blur(&self.spare, &mut self.glow, cols, rows, cols, 1, 3);
    }
}

// Chance and noise

fn chance(rng: &mut Rng) -> f32 {
    (rng.next_u64() >> 40) as f32 / (1u64 << 24) as f32
}

fn between(rng: &mut Rng, least: f32, most: f32) -> f32 {
    least + chance(rng) * (most - least)
}

fn speck(x: i32, y: i32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    n = (n ^ (n >> 15)).wrapping_mul(0xC2B2_AE3D);
    (n ^ (n >> 13)) as f32 / u32::MAX as f32
}

fn cloud(x: f32, y: f32) -> f32 {
    let (left, top) = (x.floor(), y.floor());
    let ease = |part: f32| part * part * (3.0 - 2.0 * part);
    let (u, v) = (ease(x - left), ease(y - top));
    let (i, j) = (left as i32, top as i32);
    let upper = speck(i, j) * (1.0 - u) + speck(i + 1, j) * u;
    let lower = speck(i, j + 1) * (1.0 - u) + speck(i + 1, j + 1) * u;
    upper * (1.0 - v) + lower * v
}

// A town at night

struct House {
    from: usize,
    to: usize,
    top: usize,
    near: bool,
}

struct Town {
    houses: Vec<House>,
    seed: i32,
}

const WARM: Light = [1.0, 0.66, 0.28];
const STONE: Light = [0.26, 0.31, 0.44];

impl Town {
    fn new(page: &Page, rng: &mut Rng, share: f32) -> Self {
        let mut houses = Vec::new();
        for near in [false, true] {
            let mut col = 0;
            while col < page.cols {
                let wide = between(rng, 9.0, if near { 26.0 } else { 18.0 }) as usize;
                let tall = page.tall() * share * if near { between(rng, 0.25, 0.72) } else { between(rng, 0.55, 1.0) };
                houses.push(House { from: col, to: (col + wide).min(page.cols), top: page.rows - tall as usize - 1, near });
                col += wide + between(rng, 0.0, 3.0) as usize;
            }
        }
        Self { houses, seed: (rng.next_u64() & 0xFFFF) as i32 }
    }

    fn draw(&self, page: &mut Page, time: f32, flash: f32) {
        for house in &self.houses {
            let stone = dim(STONE, if house.near { 1.0 } else { 0.55 } + flash * 2.2);
            for row in house.top..page.rows {
                for col in house.from..house.to {
                    let at = row * page.cols + col;
                    let edge = col == house.from || col + 1 == house.to;
                    // A house hides what stands behind it.
                    (page.signs[at], page.ink[at]) = (b' ', [0.0; 3]);
                    if row == house.top {
                        page.set(at, b'_', dim(stone, 1.5));
                    } else if edge {
                        page.set(at, b'|', stone);
                    } else if (row - house.top) % 3 == 2 && (col - house.from) % 3 == 2 {
                        let place = (col as i32 + self.seed, row as i32 * 7 + self.seed);
                        let slow = (time / 40.0 + speck(place.1, place.0) * 9.0).floor() as i32;
                        let lit = speck(place.0 + slow * 131, place.1) > 0.66;
                        let light = if lit { dim(WARM, if house.near { 0.85 } else { 0.45 }) } else { dim(stone, 0.6) };
                        page.set(at, if lit { b'#' } else { b'.' }, light);
                    }
                }
            }
        }
    }
}

// Night Rain

struct Drop {
    x: f32,
    y: f32,
    speed: f32,
    far: f32,
}

struct Spark {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    left: f32,
}

struct Rain {
    town: Town,
    drops: Vec<Drop>,
    sparks: Vec<Spark>,
    bolt: Vec<(f32, f32)>,
    flash: f32,
    next_bolt: f32,
}

const RAIN: Light = [0.52, 0.72, 1.0];
const SLANT: f32 = 0.10;
const UMBRELLA: f32 = 9.0;

impl Rain {
    fn new(page: &Page, rng: &mut Rng) -> Self {
        let drops = (0..page.cols * 13 / 5)
            .map(|_| {
                let far = chance(rng);
                Drop { x: chance(rng) * page.wide(), y: chance(rng) * page.tall(), speed: 78.0 - 40.0 * far, far }
            })
            .collect();
        Self { town: Town::new(page, rng, 0.42), drops, sparks: Vec::new(), bolt: Vec::new(), flash: 0.0, next_bolt: 4.0 }
    }

    fn step(&mut self, page: &Page, rng: &mut Rng, dt: f32, mouse: Option<(f32, f32)>) {
        let (wide, tall) = (page.wide(), page.tall());
        for drop in &mut self.drops {
            drop.y += drop.speed * dt;
            drop.x += drop.speed * SLANT * dt;
            if let Some((mx, my)) = mouse {
                let (dx, dy) = (drop.x - mx, drop.y - my);
                let off = (dx * dx + dy * dy).sqrt();
                if off < UMBRELLA && drop.far < 0.8 {
                    let side = if dx >= 0.0 { 1.0 } else { -1.0 };
                    let edge = (UMBRELLA * UMBRELLA - dy * dy).max(0.0).sqrt();
                    if dy < 0.0 && self.sparks.len() < 260 && chance(rng) < 0.5 {
                        let (vx, vy) = (side * between(rng, 4.0, 15.0), between(rng, -13.0, -3.0));
                        self.sparks.push(Spark { x: drop.x, y: drop.y, vx, vy, left: 0.35 });
                    }
                    drop.x = mx + side * (edge + 0.4);
                }
            }
            if drop.y >= tall - 1.0 - drop.far * 5.0 {
                if self.sparks.len() < 260 && drop.far < 0.6 {
                    let vx = between(rng, -7.0, 7.0);
                    self.sparks.push(Spark { x: drop.x, y: drop.y - 0.5, vx, vy: between(rng, -9.0, -4.0), left: 0.22 });
                }
                (drop.x, drop.y) = (chance(rng) * wide * 1.1 - wide * 0.1, between(rng, -14.0, 0.0));
            }
        }
        for spark in &mut self.sparks {
            spark.vy += 40.0 * dt;
            spark.x += spark.vx * dt;
            spark.y += spark.vy * dt;
            spark.left -= dt;
        }
        self.sparks.retain(|spark| spark.left > 0.0);

        self.flash = (self.flash - dt * 2.6).max(0.0);
        self.next_bolt -= dt;
        if self.next_bolt <= 0.0 {
            self.next_bolt = between(rng, 7.0, 18.0);
            self.flash = 1.0;
            self.bolt.clear();
            let mut roots = vec![(between(rng, 0.15, 0.85) * wide, 0.0, tall * 0.62)];
            while let Some((mut x, mut y, end)) = roots.pop() {
                let lean = between(rng, -0.5, 0.5);
                while y < end && self.bolt.len() < 600 {
                    self.bolt.push((x, y));
                    x += lean * 0.6 + between(rng, -0.9, 0.9);
                    y += 1.0;
                    if chance(rng) < 0.05 && roots.len() < 5 {
                        roots.push((x, y, (y + between(rng, 6.0, 18.0)).min(end)));
                    }
                }
            }
        }
    }

    fn draw(&self, page: &mut Page, time: f32) {
        for at in 0..page.cols * page.rows * 2 / 5 {
            let (col, row) = (at % page.cols, at / page.cols);
            let thick = cloud(col as f32 * 0.035 + time * 0.12, row as f32 * 0.11) * (1.0 - row as f32 / (page.tall() * 0.4));
            page.shade(at, (thick - 0.28) * (0.75 + self.flash), dim([0.24, 0.30, 0.44], 1.0 + self.flash * 1.6));
        }
        if self.flash > 0.0 {
            for (index, (x, y)) in self.bolt.iter().enumerate() {
                let sign = match self.bolt.get(index + 1) {
                    Some((next, below)) if *below > *y && next - x > 0.3 => b'\\',
                    Some((next, below)) if *below > *y && x - next > 0.3 => b'/',
                    _ => b'|',
                };
                page.put(*x, *y, sign, dim([1.5, 1.6, 2.0], self.flash));
            }
        }
        self.town.draw(page, time, self.flash);
        for drop in &self.drops {
            let near = 1.0 - drop.far;
            let length = 2 + (near * 6.0) as usize;
            for back in 0..length {
                let light = (0.20 + 0.70 * near) * (1.0 - back as f32 / length as f32);
                page.put(drop.x - back as f32 * SLANT, drop.y - back as f32, if near > 0.45 { b'|' } else { b'\'' }, dim(RAIN, light));
            }
        }
        for spark in &self.sparks {
            page.put(spark.x, spark.y, if spark.left > 0.18 { b'*' } else { b'.' }, dim([0.8, 0.9, 1.0], (spark.left * 4.0).min(1.0)));
        }
    }
}

// Black Hole

struct Dust {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    left: f32,
}

struct Hole {
    stars: Vec<(f32, f32, f32)>,
    dust: Vec<Dust>,
    x: f32,
    y: f32,
    last: Option<(f32, f32)>,
}

const FLAT: f32 = 0.27;

impl Hole {
    fn new(page: &Page, rng: &mut Rng) -> Self {
        let stars = (0..page.cols * 2).map(|_| (chance(rng) * page.wide(), chance(rng) * page.tall(), chance(rng))).collect();
        Self { stars, dust: Vec::new(), x: page.wide() / 2.0, y: page.tall() / 2.0, last: None }
    }

    fn size(page: &Page) -> f32 {
        page.tall() * 0.115
    }

    fn step(&mut self, page: &Page, rng: &mut Rng, dt: f32, mouse: Option<(f32, f32)>) {
        let middle = (page.wide() / 2.0, page.tall() / 2.0);
        let aim = mouse.map_or(middle, |(x, y)| (middle.0 + (x - middle.0) * 0.10, middle.1 + (y - middle.1) * 0.10));
        let ease = 1.0 - (-dt * 1.6).exp();
        self.x += (aim.0 - self.x) * ease;
        self.y += (aim.1 - self.y) * ease;
        let size = Self::size(page);

        if let (Some((x, y)), Some((ox, oy))) = (mouse, self.last) {
            let moved = ((x - ox).powi(2) + (y - oy).powi(2)).sqrt();
            for _ in 0..(moved * 1.6).min(14.0) as usize {
                if self.dust.len() >= 500 {
                    break;
                }
                let (dx, dy) = (x - self.x, y - self.y);
                let off = (dx * dx + dy * dy).sqrt().max(1.0);
                let round = (size * 900.0 / off).sqrt() * between(rng, 0.65, 0.95);
                self.dust.push(Dust {
                    x: x + between(rng, -1.2, 1.2),
                    y: y + between(rng, -1.2, 1.2),
                    vx: dy / off * round,
                    vy: -dx / off * round,
                    left: between(rng, 4.0, 9.0),
                });
            }
        }
        self.last = mouse;
        for one in &mut self.dust {
            let (dx, dy) = (self.x - one.x, self.y - one.y);
            let off = (dx * dx + dy * dy).sqrt().max(size * 0.5);
            let pull = size * 900.0 / (off * off);
            one.vx += (dx / off * pull - one.vx * 0.10) * dt;
            one.vy += (dy / off * pull - one.vy * 0.10) * dt;
            one.x += one.vx * dt;
            one.y += one.vy * dt;
            one.left -= dt;
            if off < size * 1.02 {
                one.left = 0.0;
            }
        }
        self.dust.retain(|one| one.left > 0.0);
    }

    fn draw(&self, page: &mut Page, time: f32) {
        let size = Self::size(page);
        for (index, (x, y, kind)) in self.stars.iter().enumerate() {
            let (dx, dy) = (x - self.x, y - self.y);
            let off = (dx * dx + dy * dy).sqrt().max(0.1);
            // Light bends round the hole.
            let bent = off + (size * 1.5).powi(2) / off;
            let blink = 0.7 + 0.3 * (time * (0.6 + kind * 1.7) + index as f32).sin();
            let sign = if *kind > 0.93 { b'+' } else if *kind > 0.7 { b'*' } else { b'.' };
            let light = dim([0.72 + 0.28 * kind, 0.82, 1.0], (0.10 + kind * kind * 0.55) * blink);
            page.put(self.x + dx / off * bent, self.y + dy / off * bent, sign, light);
        }
        let reach = size * 6.2;
        for row in 0..page.rows {
            let dy = row as f32 + 0.5 - self.y;
            if dy.abs() > reach {
                continue;
            }
            for col in 0..page.cols {
                let dx = (col as f32 + 0.5) * NARROW - self.x;
                if dx.abs() > reach {
                    continue;
                }
                let at = row * page.cols + col;
                let off = (dx * dx + dy * dy).sqrt();
                let toward = 1.0 - 0.75 * dx / reach.max(1.0);
                let mut light = 0.0f32;

                let flat = dy / FLAT;
                let round = (dx * dx + flat * flat).sqrt() / size;
                let hidden = dy < 0.0 && off < size * 1.25;
                if (1.9..6.0).contains(&round) && !hidden {
                    let turn = flat.atan2(dx);
                    let speed = 5.2 / round.powf(1.5);
                    let bands = 0.70 + 0.30 * (round * 9.0 + (turn - time * speed * 0.25).sin() * 1.6).sin();
                    let knots = 0.72 + 0.28 * (turn * 3.0 - time * speed + round * 4.0).sin();
                    let fade = ((round - 1.9) * 3.0).min(1.0) * ((6.0 - round) / 4.1).powf(1.05);
                    light = bands * knots * fade * toward * 1.75;
                }
                // The far side of the disc, seen over and under the hole.
                let ring = off / size;
                if (1.22..2.1).contains(&ring) {
                    let over = if dy < 0.0 { 1.0 } else { 0.42 };
                    let turn = dy.atan2(dx);
                    let waves = 0.74 + 0.26 * (ring * 16.0 - time * 1.6 + turn * 2.0).sin();
                    light = light.max(over * waves * toward * (1.0 - (ring - 1.55).abs() / 0.55).max(0.0) * 1.1);
                }
                light = light.max((1.0 - (ring - 1.13).abs() * 11.0) * 1.15);
                if ring < 1.04 && (dy < 0.0 || light < 0.05) {
                    (page.signs[at], page.ink[at]) = (b' ', [0.0; 3]);
                } else if light > 0.05 {
                    let hot = light.min(1.4);
                    page.shade(at, hot * 0.92, [1.0, 0.46 + 0.42 * hot, 0.16 + 0.62 * hot * hot]);
                }
            }
        }
        for one in &self.dust {
            let near = (1.0 - ((one.x - self.x).powi(2) + (one.y - self.y).powi(2)).sqrt() / (size * 7.0)).clamp(0.0, 1.0);
            let light = (one.left * 0.8).min(1.0);
            page.put(one.x, one.y, if near > 0.5 { b'*' } else { b'+' }, dim([0.65 + 0.45 * near, 0.85, 1.15 - 0.6 * near], light));
        }
    }
}

// Bats

struct Bat {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    size: f32,
    beat: f32,
    scared: f32,
}

struct Bats {
    town: Town,
    bats: Vec<Bat>,
}

impl Bats {
    fn new(page: &Page, rng: &mut Rng) -> Self {
        let bats = (0..46)
            .map(|index| Bat {
                x: chance(rng) * page.wide(),
                y: between(rng, 0.1, 0.6) * page.tall(),
                vx: between(rng, -14.0, 14.0),
                vy: between(rng, -4.0, 4.0),
                size: 1.7 + 6.6 * (index as f32 / 45.0).powi(4),
                beat: chance(rng) * 6.0,
                scared: 0.0,
            })
            .collect();
        Self { town: Town::new(page, rng, 0.24), bats }
    }

    fn moon(page: &Page) -> (f32, f32, f32) {
        (page.wide() * 0.68, page.tall() * 0.34, page.tall() * 0.21)
    }

    fn step(&mut self, page: &Page, rng: &mut Rng, dt: f32, time: f32, mouse: Option<(f32, f32)>) {
        let (wide, tall) = (page.wide(), page.tall());
        let places: Vec<(f32, f32)> = self.bats.iter().map(|bat| (bat.x, bat.y)).collect();
        for (index, bat) in self.bats.iter_mut().enumerate() {
            let own = index as f32 * 0.9;
            let aim_x = wide * (0.5 + 0.42 * (time * 0.13 + own * 0.21).sin());
            let aim_y = tall * (0.36 + 0.22 * (time * 0.19 + own * 0.37).sin());
            let (mut ax, mut ay) = ((aim_x - bat.x) * 0.35, (aim_y - bat.y) * 0.55);
            for (other, (x, y)) in places.iter().enumerate() {
                let (dx, dy) = (bat.x - x, bat.y - y);
                let off = dx * dx + dy * dy;
                if other != index && off < 30.0 {
                    ax += dx * 14.0 / (off + 1.0);
                    ay += dy * 14.0 / (off + 1.0);
                }
            }
            bat.scared = (bat.scared - dt * 0.9).max(0.0);
            if let Some((mx, my)) = mouse {
                let (dx, dy) = (bat.x - mx, bat.y - my);
                let off = (dx * dx + dy * dy).sqrt().max(0.5);
                if off < 17.0 {
                    let push = (17.0 - off) * 26.0;
                    ax += dx / off * push;
                    ay += dy / off * push;
                    bat.scared = 1.0;
                }
            }
            bat.vx += (ax + between(rng, -22.0, 22.0)) * dt;
            bat.vy += (ay + between(rng, -22.0, 22.0)) * dt;
            let speed = (bat.vx * bat.vx + bat.vy * bat.vy).sqrt().max(0.01);
            let keep = speed.clamp(7.0, 17.0 + 34.0 * bat.scared) / speed;
            (bat.vx, bat.vy) = (bat.vx * keep, bat.vy * keep);
            bat.x += bat.vx * dt;
            bat.y = (bat.y + bat.vy * dt).clamp(1.0, tall * 0.86);
            bat.beat += dt * (9.0 + 11.0 * bat.scared + (6.0 - bat.size));
        }
    }

    fn draw(&self, page: &mut Page, time: f32) {
        let (mx, my, moon) = Self::moon(page);
        for row in 0..page.rows {
            for col in 0..page.cols {
                let at = row * page.cols + col;
                let (x, y) = ((col as f32 + 0.5) * NARROW, row as f32 + 0.5);
                let off = ((x - mx).powi(2) + (y - my).powi(2)).sqrt() / moon;
                if off < 1.0 {
                    let marks = cloud(x * 0.16 + 9.0, y * 0.16) * 0.6 + cloud(x * 0.42, y * 0.42 + 3.0) * 0.4;
                    let light = 0.98 - (marks - 0.42).max(0.0) * 1.35 - off.powi(6) * 0.25;
                    page.shade(at, light.max(0.22), [1.0, 0.95, 0.82]);
                } else if speck(col as i32, row as i32) > 0.9935 {
                    let blink = 0.6 + 0.4 * (time * 1.3 + col as f32).sin();
                    page.set(at, b'.', dim([0.7, 0.8, 1.0], 0.5 * blink));
                }
                let band = 1.0 - ((y / page.tall() - 0.47).abs() * 3.4).min(1.0);
                let mist = cloud(x * 0.045 + time * 0.10, y * 0.16) * 0.65 + cloud(x * 0.13 + time * 0.16, y * 0.33) * 0.35;
                let thick = (mist * band - 0.30) * 1.7;
                if thick > 0.08 {
                    if off < 1.0 {
                        page.ink[at] = dim(page.ink[at], 1.0 - (thick * 0.9).min(0.62));
                    } else {
                        let lit = (1.7 - off * 0.5).clamp(0.35, 1.0);
                        page.shade(at, thick * 0.8, dim([0.30, 0.34, 0.48], lit));
                    }
                }
            }
        }
        self.town.draw(page, time, 0.0);
        for bat in &self.bats {
            let flap = bat.beat.sin();
            let near = (bat.size - 1.0) / 7.0;
            let light = dim([0.74, 0.72, 0.98], 0.42 + 0.46 * near);
            let mut mark = |x: f32, y: f32, sign: u8| {
                if let Some(at) = page.at(x, y) {
                    let over_moon = (x - mx).powi(2) + (y - my).powi(2) < moon * moon;
                    (page.signs[at], page.ink[at]) = if over_moon { (sign, [0.02, 0.02, 0.05]) } else { (sign, light) };
                }
            };
            let steps = (bat.size * 1.25 / NARROW).round() as i32;
            for side in [-1.0f32, 1.0] {
                for step in 1..=steps {
                    let part = step as f32 / steps as f32;
                    let x = bat.x + side * step as f32 * NARROW;
                    let edge = |part: f32| flap * bat.size * 0.55 * part + (part * 3.1).sin() * bat.size * 0.34;
                    let (top, next) = (bat.y - edge(part), bat.y - edge((part + 0.12).min(1.0)));
                    let sign = match next - top {
                        fall if fall > 0.16 => if side > 0.0 { b'\\' } else { b'/' },
                        fall if fall < -0.16 => if side > 0.0 { b'/' } else { b'\\' },
                        _ => b'=',
                    };
                    mark(x, top, sign);
                    if bat.size > 2.4 {
                        let folds = 0.55 + 0.45 * (part * 9.4).cos().abs();
                        let deep = (1.0 - part * 0.75) * bat.size * 0.42 * folds;
                        for down in 1..=deep.round() as i32 {
                            mark(x, top + down as f32, b'#');
                        }
                    }
                }
            }
            mark(bat.x, bat.y, b'@');
            if bat.size > 3.0 {
                for ear in [-NARROW, NARROW] {
                    mark(bat.x + ear, bat.y - 1.0, b'^');
                    mark(bat.x + ear, bat.y, b'@');
                }
                mark(bat.x, bat.y + 1.0, b'V');
            }
        }
    }
}

// The whole scene

enum Play {
    Rain(Rain),
    Hole(Hole),
    Bats(Bats),
}

pub struct Scene {
    width: usize,
    height: usize,
    cw: usize,
    ch: usize,
    page: Page,
    masks: Vec<Option<Vec<u8>>>,
    rng: Rng,
    time: f32,
    play: Play,
}

impl Scene {
    /// `width` and `height` are in points of the screen.
    pub fn new(kind: SceneKind, width: u32, height: u32, seed: u64) -> Self {
        let (width, height) = (width.clamp(320, 7680) as usize, height.clamp(180, 4320) as usize);
        let ch = (height as f32 / 108.0).round().max(6.0) as usize;
        let cw = (ch as f32 * NARROW).round().max(4.0) as usize;
        let page = Page::new(width.div_ceil(cw), height.div_ceil(ch));
        let mut rng = Rng::new(seed);
        let play = match kind {
            SceneKind::Rain => Play::Rain(Rain::new(&page, &mut rng)),
            SceneKind::Hole => Play::Hole(Hole::new(&page, &mut rng)),
            SceneKind::Bats => Play::Bats(Bats::new(&page, &mut rng)),
        };
        Self { width, height, cw, ch, page, masks: vec![None; 128], rng, time: 0.0, play }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width as u32, self.height as u32)
    }

    /// `mouse` is counted from the top left corner, as parts of the whole width and height.
    pub fn step(&mut self, seconds: f32, mouse: Option<(f32, f32)>) {
        let dt = seconds.clamp(0.0, 0.1);
        self.time = (self.time + dt) % 36_000.0;
        let mouse = mouse.map(|(x, y)| (x * self.page.wide(), y * self.page.tall()));
        match &mut self.play {
            Play::Rain(rain) => rain.step(&self.page, &mut self.rng, dt, mouse),
            Play::Hole(hole) => hole.step(&self.page, &mut self.rng, dt, mouse),
            Play::Bats(bats) => bats.step(&self.page, &mut self.rng, dt, self.time, mouse),
        }
    }

    /// Draws into blue, green, red and alpha.
    pub fn draw(&mut self, out: &mut Vec<u8>) {
        self.page.wipe();
        match &self.play {
            Play::Rain(rain) => rain.draw(&mut self.page, self.time),
            Play::Hole(hole) => hole.draw(&mut self.page, self.time),
            Play::Bats(bats) => bats.draw(&mut self.page, self.time),
        }
        self.page.spread_glow();
        out.resize(self.width * self.height * 4, 255);
        let (cols, stride) = (self.page.cols, self.width * 4);
        let byte = |light: f32| (light.clamp(0.0, 1.0) * 255.0) as u32;
        for row in 0..self.page.rows {
            let top = row * self.ch;
            let lines = self.ch.min(self.height - top);
            for col in 0..cols {
                let at = row * cols + col;
                let left = col * self.cw;
                let wide = self.cw.min(self.width - left);
                let glow = self.page.glow[at];
                let back = [0.016 + glow[2] * GLOW, 0.010 + glow[1] * GLOW, 0.008 + glow[0] * GLOW].map(byte);
                let plain = [back[0] as u8, back[1] as u8, back[2] as u8, 255];
                let sign = self.page.signs[at];
                if sign == b' ' {
                    for line in 0..lines {
                        let from = (top + line) * stride + left * 4;
                        for point in out[from..from + wide * 4].chunks_exact_mut(4) {
                            point.copy_from_slice(&plain);
                        }
                    }
                    continue;
                }
                let ink = self.page.ink[at];
                let front = [ink[2], ink[1], ink[0]].map(|part| byte(part * SHINE));
                let (cw, ch) = (self.cw, self.ch);
                let mask = self.masks[sign as usize & 127].get_or_insert_with(|| mask(sign, cw, ch));
                for line in 0..lines {
                    let from = (top + line) * stride + left * 4;
                    let cover = &mask[line * cw..line * cw + wide];
                    for (point, cover) in out[from..from + wide * 4].chunks_exact_mut(4).zip(cover) {
                        let cover = u32::from(*cover);
                        for k in 0..3 {
                            point[k] = ((back[k] * (255 - cover) + front[k] * cover) / 255) as u8;
                        }
                        point[3] = 255;
                    }
                }
            }
        }
    }

    /// The picture that stands for a scene where nothing moves.
    pub fn poster(kind: SceneKind, width: u32, height: u32) -> (Vec<u8>, u32, u32) {
        let mut scene = Self::new(kind, width, height, 7);
        for _ in 0..SCENE_FPS * 4 + 3 {
            scene.step(1.0 / SCENE_FPS as f32, None);
        }
        let mut pixels = Vec::new();
        scene.draw(&mut pixels);
        (pixels, scene.width as u32, scene.height as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scene_is_known_by_its_file() {
        assert_eq!(scene_of(r"C:\Users\A B\Scenes\Night-Rain.scene.PNG").unwrap().name, "Night Rain");
        assert!(scene_of(r"C:\x\holiday.scene.png").is_none() && scene_of(r"C:\x\bats.png").is_none());
    }

    #[test]
    fn every_scene_moves_answers_the_mouse_and_fits_any_screen() {
        for info in &SCENES {
            for (w, h) in [(1920, 1080), (1366, 768), (1080, 1920), (3440, 1440), (320, 180)] {
                let mut calm = Scene::new(info.kind, w, h, 3);
                let mut touched = Scene::new(info.kind, w, h, 3);
                let (mut first, mut last, mut other) = (Vec::new(), Vec::new(), Vec::new());
                calm.draw(&mut first);
                for step in 0..20 {
                    calm.step(1.0 / 30.0, None);
                    touched.step(1.0 / 30.0, Some((0.3 + step as f32 * 0.02, 0.4)));
                }
                calm.draw(&mut last);
                touched.draw(&mut other);
                assert_eq!(last.len(), (w * h * 4) as usize);
                assert!(first != last && last != other, "{} {w}x{h}", info.slug);
                assert!(last.chunks_exact(4).all(|point| point[3] == 255));
                assert!(last.chunks_exact(4).filter(|point| point[1] > 90).count() > 40, "{} is dark", info.slug);
            }
        }
    }

    #[test]
    fn the_umbrella_keeps_the_rain_away() {
        let mut scene = Scene::new(SceneKind::Rain, 1920, 1080, 5);
        for _ in 0..60 {
            scene.step(1.0 / 30.0, Some((0.5, 0.5)));
        }
        let (mx, my) = (scene.page.wide() / 2.0, scene.page.tall() / 2.0);
        let Play::Rain(rain) = &scene.play else { unreachable!() };
        let inside = |drop: &&Drop| drop.far < 0.8 && (drop.x - mx).powi(2) + (drop.y - my).powi(2) < (UMBRELLA - 0.5).powi(2);
        assert_eq!(rain.drops.iter().filter(inside).count(), 0);
    }
}
