//! A picture as numbers, and what most filters are made of.

use tiny_skia::Pixmap;

use crate::chance::hash;
use crate::render::{cores, share};

/// Red, green and blue already multiplied by the last one, the opacity.
pub type Pixel = [f32; 4];

#[derive(Clone)]
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Pixel>,
}

/// How many rows a thread takes at once.
const ROWS: usize = 16;

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn blend(a: Pixel, b: Pixel, t: f32) -> Pixel {
    std::array::from_fn(|i| mix(a[i], b[i], t))
}

/// From 0 to 1 between two values, without a corner.
pub fn smooth(low: f32, high: f32, v: f32) -> f32 {
    let t = ((v - low) / (high - low).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Chance that changes slowly from place to place, from 0 to 1.
pub fn cloud(x: f32, y: f32, seed: u64) -> f32 {
    let (cx, cy) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (ease(x - cx), ease(y - cy));
    let at = |i: i64, j: i64| hash(cx as i64 + i, cy as i64 + j, seed);
    mix(mix(at(0, 0), at(1, 0), fx), mix(at(0, 1), at(1, 1), fx), fy)
}

/// The same at three sizes.
pub fn clouds(x: f32, y: f32, seed: u64) -> f32 {
    cloud(x, y, seed) * 0.55
        + cloud(x * 2.1, y * 2.1, seed ^ 11) * 0.3
        + cloud(x * 4.3, y * 4.3, seed ^ 23) * 0.15
}

impl Canvas {
    pub fn of(p: &Pixmap) -> Self {
        let (width, height) = (p.width() as usize, p.height() as usize);
        let mut pixels = vec![[0.0; 4]; width * height];
        let from = p.data().as_chunks::<4>().0;
        let work = pixels.chunks_mut(width * ROWS).zip(from.chunks(width * ROWS));
        share(work, cores(), |(to, from)| {
            for (to, from) in to.iter_mut().zip(from) {
                *to = from.map(|v| f32::from(v) / 255.0);
            }
        });
        Self { width, height, pixels }
    }

    pub fn put(&self, p: &mut Pixmap) {
        let row = self.width * ROWS;
        let to = p.data_mut().as_chunks_mut::<4>().0;
        share(to.chunks_mut(row).zip(self.pixels.chunks(row)), cores(), |(to, from)| {
            for (to, [r, g, b, a]) in to.iter_mut().zip(from) {
                let a = a.clamp(0.0, 1.0);
                // A colour can never be more than its opacity.
                let byte = |v: f32| (v.clamp(0.0, a) * 255.0 + 0.5) as u8;
                *to = [byte(*r), byte(*g), byte(*b), byte(a)];
            }
        });
    }

    pub fn at(&self, x: i64, y: i64) -> Pixel {
        let x = x.clamp(0, self.width as i64 - 1) as usize;
        let y = y.clamp(0, self.height as i64 - 1) as usize;
        self.pixels[y * self.width + x]
    }

    /// Between four pixels. The middle of the first one is at 0.5.
    pub fn read(&self, x: f32, y: f32) -> Pixel {
        let (x, y) = (x - 0.5, y - 0.5);
        let (cx, cy) = (x.floor(), y.floor());
        let (i, j) = (cx as i64, cy as i64);
        let top = blend(self.at(i, j), self.at(i + 1, j), x - cx);
        let low = blend(self.at(i, j + 1), self.at(i + 1, j + 1), x - cx);
        blend(top, low, y - cy)
    }

    /// Changes each pixel by itself.
    pub fn each(&mut self, work: impl Fn(f32, f32, Pixel) -> Pixel + Sync) {
        let width = self.width;
        share(self.pixels.chunks_mut(width * ROWS).enumerate(), cores(), |(i, rows)| {
            for (k, p) in rows.iter_mut().enumerate() {
                let (x, y) = (k % width, i * ROWS + k / width);
                *p = work(x as f32 + 0.5, y as f32 + 0.5, *p);
            }
        });
    }

    /// Changes the colour of each pixel, which has nothing to do with its opacity.
    pub fn tint(&mut self, work: impl Fn(f32, f32, [f32; 3]) -> [f32; 3] + Sync) {
        self.each(|x, y, [r, g, b, a]| {
            if a <= 0.0 {
                return [0.0; 4];
            }
            let [r, g, b] = work(x, y, [r / a, g / a, b / a]).map(|v| v.clamp(0.0, 1.0) * a);
            [r, g, b, a]
        });
    }

    /// Makes another picture, of which each pixel may look at all of this one.
    pub fn make(&self, work: impl Fn(f32, f32) -> Pixel + Sync) -> Self {
        let mut out = Self { pixels: vec![[0.0; 4]; self.pixels.len()], ..*self };
        out.each(|x, y, _| work(x, y));
        out
    }

    /// Moves pixels: `from` says where each comes from.
    pub fn warp(&self, from: impl Fn(f32, f32) -> (f32, f32) + Sync) -> Self {
        self.make(|x, y| {
            let (x, y) = from(x, y);
            self.read(x, y)
        })
    }

    /// Each square of `by` pixels becomes one.
    pub fn shrink(&self, by: usize) -> Self {
        let by = by.max(1);
        let (width, height) = (self.width.div_ceil(by), self.height.div_ceil(by));
        let mut out = Self { width, height, pixels: vec![[0.0; 4]; width * height] };
        out.each(|x, y, _| {
            let (x, y) = (x as usize * by, y as usize * by);
            let mut sum = [0.0; 4];
            let mut n = 0.0;
            for j in y..(y + by).min(self.height) {
                for p in &self.pixels[j * self.width + x..][..by.min(self.width - x)] {
                    (0..4).for_each(|k| sum[k] += p[k]);
                    n += 1.0;
                }
            }
            sum.map(|v| v / n)
        });
        out
    }

    /// A soft blur, whose radius is in pixels.
    pub fn blur(&self, radius: f32) -> Self {
        if radius < 0.2 {
            return self.clone();
        }
        // A wide blur has no detail: it is made small, then enlarged.
        let by = (radius / 8.0).floor().clamp(1.0, 16.0) as usize;
        if by > 1 {
            let small = self.shrink(by).blur(radius / by as f32);
            let by = by as f32;
            return self.make(|x, y| small.read(x / by, y / by));
        }
        // Three averages in a row are close to a bell.
        let half = radius * 0.86;
        let mut out = self.clone();
        for _ in 0..3 {
            out = out.average(half).turned();
        }
        for _ in 0..3 {
            // The three turns before left it on its side.
            out = out.average(half).turned();
        }
        out
    }

    /// Averages each row over `half` pixels on both sides, which may be a part.
    fn average(&self, half: f32) -> Self {
        let mut out = Self { pixels: vec![[0.0; 4]; self.pixels.len()], ..*self };
        let (whole, part) = (half.floor() as i64, half.fract());
        let over = 1.0 / (2.0 * half + 1.0);
        let width = self.width;
        let work = out.pixels.chunks_mut(width * ROWS).zip(self.pixels.chunks(width * ROWS));
        share(work, cores(), |(to, from)| {
            for (to, from) in to.chunks_exact_mut(width).zip(from.chunks_exact(width)) {
                let at = |i: i64| from[i.clamp(0, width as i64 - 1) as usize];
                let mut sum = [0.0f32; 4];
                for i in -whole..=whole {
                    let p = at(i);
                    (0..4).for_each(|k| sum[k] += p[k]);
                }
                for (i, to) in to.iter_mut().enumerate() {
                    let i = i as i64;
                    let (a, b) = (at(i - whole - 1), at(i + whole + 1));
                    *to =
                        std::array::from_fn(|k| ((sum[k] + (a[k] + b[k]) * part) * over).max(0.0));
                    let gone = at(i - whole);
                    (0..4).for_each(|k| sum[k] += b[k] - gone[k]);
                }
            }
        });
        out
    }

    /// Rows become columns.
    fn turned(&self) -> Self {
        let (width, height) = (self.height, self.width);
        let mut out = Self { width, height, pixels: vec![[0.0; 4]; self.pixels.len()] };
        share(out.pixels.chunks_mut(width * ROWS).enumerate(), cores(), |(i, rows)| {
            // By small squares, for the memory to follow.
            for start in (0..width).step_by(ROWS) {
                for (j, row) in rows.chunks_exact_mut(width).enumerate() {
                    let x = i * ROWS + j;
                    let end = (start + ROWS).min(width);
                    for (y, to) in row[start..end].iter_mut().enumerate() {
                        *to = self.pixels[(start + y) * self.width + x];
                    }
                }
            }
        });
        out
    }

    /// The average of `count` places along a way.
    pub fn trail(&self, count: usize, at: impl Fn(f32, f32, f32) -> (f32, f32) + Sync) -> Self {
        self.make(|x, y| {
            let mut sum = [0.0; 4];
            for i in 0..count {
                let t = (i as f32 + 0.5) / count as f32 - 0.5;
                let (x, y) = at(x, y, t);
                let p = self.at(x as i64, y as i64);
                (0..4).for_each(|k| sum[k] += p[k]);
            }
            sum.map(|v| v / count as f32)
        })
    }
}
