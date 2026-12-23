//! What each filter does.

use std::f32::consts::{PI, TAU};

use tiny_skia::Pixmap;

use super::canvas::{Canvas, Pixel, blend, cloud, clouds, mix, smooth};
use super::{Effect, Filter as F};
use crate::chance::hash;
use crate::drawing::Clock;
use crate::geometry::Point;
use crate::mark::Colour;
use crate::render::{cores, share};

/// How a picture lies on the plane, and when.
#[derive(Clone, Copy, Debug)]
pub struct Lens {
    /// Pixels in a point.
    pub scale: f32,
    /// The point of the plane in the corner of the picture.
    pub origin: Point,
    /// The colour of the sheet.
    pub paper: Colour,
    /// The picture has its paper in it: it is the sheet, not a layer.
    pub whole: bool,
    pub seed: u64,
    pub clock: Clock,
}

type Rgb = [f32; 3];

/// Applies the effects one after the other.
pub fn apply(picture: &mut Pixmap, effects: &[Effect], lens: &Lens) {
    let last = |e: &Effect| e.value(e.filter.spec().knobs.len()) / 100.0;
    let mut wanted = effects.iter().filter(|e| !e.off && last(e) > 0.0).peekable();
    if wanted.peek().is_none() {
        return;
    }
    let mut canvas = Canvas::of(picture);
    for e in wanted {
        let share = last(e);
        let before = (share < 1.0).then(|| canvas.clone());
        canvas = run(canvas, e, lens);
        if let Some(before) = before {
            let width = canvas.width;
            canvas.each(|x, y, p| blend(before.pixels[y as usize * width + x as usize], p, share));
        }
    }
    canvas.put(picture);
}

fn luma([r, g, b]: Rgb) -> f32 {
    r * 0.299 + g * 0.587 + b * 0.114
}

fn rgb([r, g, b, _]: Pixel) -> Rgb {
    [r, g, b]
}

fn solid([r, g, b]: Rgb) -> Pixel {
    [r, g, b, 1.0]
}

fn mix3(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| mix(a[i], b[i], t))
}

/// From grey (0) to the colour (1), and beyond.
fn saturate(c: Rgb, by: f32) -> Rgb {
    let l = luma(c);
    c.map(|v| l + (v - l) * by)
}

fn contrast(c: Rgb, by: f32) -> Rgb {
    let k = if by >= 0.0 { 1.0 / (1.001 - by) } else { 1.0 + by };
    c.map(|v| (v - 0.5) * k + 0.5)
}

fn warm([r, g, b]: Rgb, by: f32) -> Rgb {
    [r * (1.0 + by * 0.25), g * (1.0 + by * 0.04), b * (1.0 - by * 0.3)]
}

fn colour(hue: f32, saturation: f32, light: f32) -> Rgb {
    let a = saturation * light.min(1.0 - light);
    [0.0, 8.0, 4.0].map(|n| {
        let k = (n + hue.rem_euclid(360.0) / 30.0) % 12.0;
        light - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}

/// Hue in degrees, saturation and light.
fn split([r, g, b]: Rgb) -> (f32, f32, f32) {
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let (light, d) = ((high + low) / 2.0, high - low);
    if d < 1e-5 {
        return (0.0, 0.0, light);
    }
    let saturation = d / (1.0 - (2.0 * light - 1.0).abs()).max(1e-4);
    let hue = if high == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if high == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (hue * 60.0, saturation.min(1.0), light)
}

const PALETTES: [&[u32]; 12] = [
    // Heat, infrared, night, acid, sunset, ice, forest, plum, candy, rust, print, spectrum.
    &[0x05010a, 0x5a0f3c, 0xd23c1e, 0xffb428, 0xfffae0],
    &[0x0a0a50, 0x7814a0, 0xe6285a, 0xffb43c, 0xffffc8],
    &[0x05050f, 0x14285a, 0x2878a0, 0x8cdcd2, 0xf5fff0],
    &[0x1e0050, 0xff0082, 0xffe600, 0x00e6a0, 0x1e0050],
    &[0x1e0f32, 0x82285a, 0xe65a46, 0xffaa50, 0xffebb4],
    &[0x001428, 0x005078, 0x50aac8, 0xbee6f0, 0xffffff],
    &[0x0a140a, 0x1e4628, 0x5a8232, 0xc8be5a, 0xfaf5d2],
    &[0x140519, 0x46195a, 0x965aaa, 0xe6b4d2, 0xfff5fa],
    &[0x501e78, 0xff508c, 0xffaab4, 0xa0e6f0, 0xffffff],
    &[0x140a05, 0x642814, 0xb45a28, 0xdca05a, 0xf5e6c8],
    &[0x1e1e23, 0xe63c32, 0xf5c83c, 0xf5ebd7],
    &[0xff3c3c, 0xffdc3c, 0x3cdc5a, 0x3cb4ff, 0xb43cff, 0xff3c3c],
];

fn palette(which: f32, t: f32) -> Rgb {
    let list = PALETTES[(which as usize).clamp(1, PALETTES.len()) - 1];
    let at = t.clamp(0.0, 1.0) * (list.len() - 1) as f32;
    let i = (at as usize).min(list.len() - 2);
    let c = |v: u32| [v >> 16, v >> 8, v].map(|v| (v & 255) as f32 / 255.0);
    mix3(c(list[i]), c(list[i + 1]), at - i as f32)
}

/// There and back again as `t` goes on.
fn bounce(t: f32) -> f32 {
    let t = t.rem_euclid(2.0);
    if t > 1.0 { 2.0 - t } else { t }
}

struct Set<'a> {
    e: &'a Effect,
    lens: &'a Lens,
    s: f32,
    w: f32,
    h: f32,
}

impl Set<'_> {
    fn v(&self, i: usize) -> f32 {
        self.e.value(i)
    }

    /// A value in hundredths.
    fn p(&self, i: usize) -> f32 {
        self.v(i) / 100.0
    }

    /// A size, in pixels.
    fn px(&self, i: usize) -> f32 {
        self.v(i) * self.s
    }

    fn turn(&self, i: usize) -> (f32, f32) {
        let (sin, cos) = self.v(i).to_radians().sin_cos();
        (cos, sin)
    }

    fn middle(&self, i: usize) -> (f32, f32) {
        (self.w * self.p(i), self.h * self.p(i + 1))
    }

    /// A pixel on the plane, in points.
    fn plane(&self, x: f32, y: f32) -> (f32, f32) {
        (x / self.s + self.lens.origin.x, y / self.s + self.lens.origin.y)
    }

    /// The seed of this moment, new `rate` times in a second.
    fn tick(&self, i: usize) -> u64 {
        let seed = self.lens.seed ^ u64::from(self.e.id) << 40;
        seed ^ (((self.lens.clock.now * self.v(i)) as u64) << 16)
    }

    fn turns(&self, i: usize) -> f32 {
        self.lens.clock.turns(self.v(i)) * TAU
    }

    /// What is seen where there is no ink.
    fn ground(&self) -> Pixel {
        if self.lens.whole { solid(self.paper()) } else { [0.0; 4] }
    }

    fn paper(&self) -> Rgb {
        self.lens.paper.map(|v| f32::from(v) / 255.0)
    }

    fn dark(&self) -> bool {
        luma(self.paper()) < 0.4
    }

    /// The same with a white paper: a printer has nothing to do for its tint.
    fn clean(&self, p: Pixel) -> Pixel {
        if !self.lens.whole || self.dark() {
            return p;
        }
        let paper = self.paper();
        [0, 1, 2, 3].map(|i| if i < 3 { (p[i] / paper[i].max(0.1)).min(1.0) } else { p[3] })
    }

    /// How much ink a pixel has, whatever the paper.
    fn ink(&self, p: Pixel) -> f32 {
        let l = luma(rgb(self.clean(p)));
        if self.dark() { l } else { (p[3] - l).max(0.0) }
    }

    fn grain(&self, x: f32, y: f32, size: f32, seed: u64) -> f32 {
        let cell = (size * self.s).max(1.0);
        hash((x / cell) as i64, (y / cell) as i64, seed) - 0.5
    }
}

/// Lightens or darkens without leaving the colours there are.
fn shade(c: Rgb, by: f32) -> Rgb {
    if by < 0.0 { c.map(|v| v * (1.0 + by)) } else { c.map(|v| v + (1.0 - v) * by) }
}

/// Adds light to a pixel, as much as it has opacity to hold.
fn light(p: Pixel, by: Rgb) -> Pixel {
    let on = |v: f32, by: f32| p[3] - (p[3] - v) * (1.0 - by.clamp(0.0, 1.0));
    [on(p[0], by[0]), on(p[1], by[1]), on(p[2], by[2]), p[3]]
}

/// The bright parts, blurred.
fn glow(c: &Canvas, level: f32, radius: f32) -> Canvas {
    let mut bright = c.clone();
    bright.each(|_, _, p| {
        let k = smooth(level - 0.15, level + 0.2, luma(rgb(p)));
        p.map(|v| v * k)
    });
    bright.blur(radius)
}

fn run(mut c: Canvas, e: &Effect, lens: &Lens) -> Canvas {
    let k = Set { e, lens, s: lens.scale, w: c.width as f32, h: c.height as f32 };
    let k = &k;
    let (w, h) = (k.w, k.h);
    match e.filter {
        F::Contrast => {
            let (b, by) = (k.p(0) * 0.5, k.p(1) * 0.98);
            c.tint(|_, _, p| contrast(p.map(|v| v + b), by));
        }
        F::Exposure => {
            let (by, gamma, off) = (k.v(0).exp2(), 1.0 / k.v(1), k.p(2) * 0.5);
            c.tint(|_, _, p| p.map(|v| (v * by + off).max(0.0).powf(gamma)));
        }
        F::Levels => {
            let (low, high) = (k.p(0), k.p(2).max(k.p(0) + 0.01));
            let (gamma, from, to) = (1.0 / k.v(1), k.p(3), k.p(4));
            c.tint(|_, _, p| {
                p.map(|v| mix(from, to, ((v - low) / (high - low)).clamp(0.0, 1.0).powf(gamma)))
            });
        }
        F::Tones => {
            let (low, middle, high) = (k.p(0), k.p(1), k.p(2));
            c.tint(|_, _, p| {
                let l = luma(p).clamp(0.0, 1.0);
                let dark = (1.0 - l).powi(3) * low;
                shade(p, (dark + l.powi(3) * high + 4.0 * l * (1.0 - l) * middle * 0.6) * 0.8)
            });
        }
        F::Hue => {
            let (turn, by, up) = (k.v(0), k.p(1), k.p(2));
            let by = if by > 0.0 { 1.0 + by * 2.0 } else { 1.0 + by };
            c.tint(|_, _, p| {
                let (h, s, l) = split(p.map(|v| v.clamp(0.0, 1.0)));
                shade(colour(h + turn, (s * by).min(1.0), l), up)
            });
        }
        F::Vibrance => {
            let (by, all) = (k.p(0), k.p(1));
            c.tint(|_, _, p| {
                let d = p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]);
                saturate(p, 1.0 + by * (1.0 - d) * 1.6 + all)
            });
        }
        F::Warmth => {
            let (by, tint) = (k.p(0), k.p(1) * 0.25);
            c.tint(|_, _, p| {
                let [r, g, b] = warm(p, by * 1.4);
                [r * (1.0 + tint * 0.5), g * (1.0 - tint), b * (1.0 + tint * 0.5)]
            });
        }
        F::SplitTone => {
            let (low, high) = (colour(k.v(0), 1.0, 0.5), colour(k.v(2), 1.0, 0.5));
            let (a, b, at) = (k.p(1) * 0.7, k.p(3) * 0.7, 0.5 - k.p(4) * 0.4);
            c.tint(|_, _, p| {
                let l = luma(p);
                let side = smooth(at - 0.4, at + 0.4, l);
                // The tint keeps the light of what it colours.
                let toned = |t: Rgb| t.map(|v| (v - luma(t)) * 0.8 + l);
                mix3(mix3(p, toned(low), a * (1.0 - side)), toned(high), b * side)
            });
        }
        F::Mono => {
            let (r, g, b, by) = (k.p(0), k.p(1), k.p(2), k.p(3));
            let all = (r + g + b).max(0.01);
            c.tint(|_, _, p| contrast([(p[0] * r + p[1] * g + p[2] * b) / all; 3], by));
        }
        F::Invert => c.tint(|_, _, p| p.map(|v| 1.0 - v)),
        F::Posterize => {
            let n = k.v(0) - 1.0;
            c.tint(|_, _, p| p.map(|v| (v * n).round() / n));
        }
        F::Threshold => {
            let (at, soft) = (k.p(0), k.p(1) * 0.5 + 0.004);
            c.tint(|_, _, p| [smooth(at - soft, at + soft, luma(p)); 3]);
        }
        F::Colorize => {
            let (hue, s, up) = (k.v(0), k.p(1), k.p(2));
            c.tint(|_, _, p| shade(colour(hue, s, luma(p).clamp(0.0, 1.0)), up));
        }
        F::Duotone => {
            let (a, b) = (colour(k.v(0), k.p(2), 0.16), colour(k.v(1), k.p(2), 0.86));
            c.tint(|_, _, p| mix3(a, b, luma(p).clamp(0.0, 1.0)));
        }
        F::Palette => {
            let (which, shift, times) = (k.v(0), k.p(1), k.v(2));
            // A whole turn there and back, for the loop to close.
            let moves = lens.clock.turns(k.v(3)) * 2.0;
            c.tint(|_, _, p| palette(which, bounce(luma(p) * times + shift * 2.0 + moves)));
        }
        F::Solarize => {
            let at = k.p(0).max(0.02);
            c.tint(|_, _, p| {
                p.map(|v| if v < at { v / at } else { (1.0 - v) / (1.0 - at).max(0.02) })
            });
        }
        F::Channels => {
            let order = [[1, 2, 0], [2, 0, 1], [1, 0, 2], [0, 2, 1], [2, 1, 0]];
            let o = order[(k.v(0) as usize).clamp(1, 5) - 1];
            c.tint(|_, _, p| o.map(|i| p[i]));
        }

        F::Sepia => {
            let (by, fade) = (k.p(0), k.p(1));
            c.tint(|_, _, p| {
                let l = luma(p);
                let old = [l * 1.07 + 0.04, l * 0.92 + 0.02, l * 0.72];
                mix3(p, old, by).map(|v| mix(v, 0.16 + v * 0.8, fade))
            });
        }
        F::Faded => {
            let (fade, by, cast) = (k.p(0), k.p(1), colour(k.v(2), 0.9, 0.6));
            let much = k.p(3);
            c.tint(|_, _, p| {
                let p = saturate(p, 1.0 - fade * 0.55).map(|v| mix(v, 0.2 + v * 0.72, fade));
                mix3(warm(p, by), cast, much * 0.5)
            });
        }
        F::Cross => {
            let (by, more) = (k.p(0), k.p(1));
            c.tint(|_, _, p| {
                let curve = |v: f32, s: f32| v + (v * PI * 2.0).sin() * s;
                let [r, g, b] = p.map(|v| v.clamp(0.0, 1.0));
                let odd = [curve(r, -0.09), curve(g, -0.06) + 0.02, 0.16 + b * 0.62];
                contrast(mix3(p, odd, by), more * by)
            });
        }
        F::Instant => {
            let (wash, by, bright, dark) = (k.p(0), k.p(1), k.p(2), k.p(3));
            let soft = c.blur(14.0 * k.s);
            let width = c.width;
            c.each(|x, y, p| {
                let near = soft.pixels[y as usize * width + x as usize];
                light(p, rgb(near).map(|v| v * v * bright * 0.6))
            });
            c.tint(|x, y, p| {
                let away = ((x / w - 0.5).powi(2) + (y / h - 0.5).powi(2)).sqrt() * 1.42;
                let p = saturate(p, 1.0 - wash * 0.3);
                let [r, g, b] = warm(p.map(|v| mix(v, 0.12 + v * 0.82, wash)), by);
                let p = [r, g + wash * 0.01, b + wash * 0.05 * (1.0 - b)];
                p.map(|v| v * (1.0 - dark * 0.6 * smooth(0.45, 1.05, away)))
            });
        }
        F::Cyanotype => {
            let (depth, by) = (k.p(0), k.p(1));
            let deep = mix3([0.2, 0.42, 0.6], [0.0, 0.1, 0.28], depth);
            c.tint(|_, _, p| {
                let l = contrast([luma(p); 3], by)[0].clamp(0.0, 1.0);
                mix3(deep, [0.93, 0.97, 0.97], l.powf(1.1))
            });
        }
        F::OldFilm => return old_film(c, k),
        F::Grain => {
            let (by, size, low, seed) = (k.p(0) * 0.7, k.v(1), k.p(2), k.tick(3));
            c.tint(|x, y, p| {
                let l = luma(p).clamp(0.0, 1.0);
                // Two sizes together look less like a screen.
                let n = k.grain(x, y, size, seed) * 0.7 + k.grain(x, y, size * 1.9, seed ^ 5) * 0.5;
                let much = by * mix(1.0, (1.0 - l) * 1.3 + 0.15, low);
                p.map(|v| v + n * much)
            });
        }
        F::Vignette => {
            let (by, size, soft, round) = (k.p(0), k.p(1), k.p(2), k.p(3));
            let long = w.max(h);
            c.tint(|x, y, p| {
                let (dx, dy) = (x - w / 2.0, y - h / 2.0);
                let oval = (dx / w * 2.0).hypot(dy / h * 2.0);
                let away = mix(oval, dx.hypot(dy) / long * 2.0, round);
                let from = 0.25 + size;
                shade(p, -by * smooth(from - soft * 0.6, from + soft * 0.9 + 0.01, away))
            });
        }
        F::Leak => {
            let (by, size, hue) = (k.p(0), 0.12 + k.p(2) * 0.9, k.v(3));
            let (dx, dy) = k.turn(1);
            let seed = lens.seed;
            c.each(|x, y, p| {
                let (u, v) = (x / w - 0.5, y / h - 0.5);
                // How far from the side the light comes from.
                let along = 0.5 - (u * dx + v * dy);
                let across = u * dy - v * dx;
                let wave = cloud(across * 3.0 + 9.0, 1.0, seed) * 0.5 - 0.1;
                let near = (1.0 - (along - wave * size) / size).clamp(0.0, 1.0);
                let much = near * near * by;
                let warm = colour(hue + near * 32.0, 1.0, 0.45 + near * 0.3);
                light(p, warm.map(|v| v * much * 1.3))
            });
        }
        F::Halation => {
            let (by, red) = (k.p(0) * 1.5, colour(k.v(3), 1.0, 0.5));
            let near = glow(&c, k.p(2), k.px(1));
            let width = c.width;
            c.each(|x, y, p| {
                let l = luma(rgb(near.pixels[y as usize * width + x as usize]));
                light(p, red.map(|v| v * l * by))
            });
        }
        F::Bloom => {
            let by = k.p(0) * 1.4;
            let near = glow(&c, k.p(2), k.px(1));
            let width = c.width;
            let whole = lens.whole;
            c.each(|x, y, p| {
                let g = near.pixels[y as usize * width + x as usize];
                let lit = light(p, rgb(g).map(|v| v * by));
                if whole {
                    return lit;
                }
                // A layer shines around its ink too.
                let under = 1.0 - lit[3];
                std::array::from_fn(|i| lit[i] + (g[i] * by).min(1.0) * under)
            });
        }
        F::Vhs => return tape(c, k),
        F::Tube => return tube(c, k),

        F::Noise => {
            let (by, size, hue, seed) = (k.p(0), k.v(1), k.p(2), k.tick(3));
            c.tint(|x, y, p| {
                let n = k.grain(x, y, size, seed);
                std::array::from_fn(|i| {
                    let own = k.grain(x, y, size, seed ^ (i as u64 + 1) << 8);
                    p[i] + mix(n, own, hue) * by * 1.4
                })
            });
        }
        F::Paper => {
            let (depth, size, fibers) = (k.p(0), k.v(1), k.p(2));
            let seed = lens.seed;
            c.tint(|x, y, p| {
                let (x, y) = k.plane(x, y);
                let (u, v) = (x / size, y / size);
                let relief = clouds(u, v, seed) - clouds(u + 0.35, v + 0.35, seed);
                // Two families of long thin spots.
                let bend = cloud(u * 0.2, v * 0.2, seed ^ 3) * 6.0;
                let hair =
                    |a: f32, b: f32, s| smooth(0.8, 0.95, cloud(a * 0.14, b * 2.2 + bend, s));
                let hair = hair(u, v, seed ^ 7) - hair(v + u * 0.3, u - v * 0.3, seed ^ 9) * 0.7;
                shade(p, (relief * 0.75 * depth - hair * 0.14 * fibers).clamp(-0.6, 0.5))
            });
        }
        F::Weave => {
            let (depth, size) = (k.p(0), k.v(1));
            c.tint(|x, y, p| {
                let (x, y) = k.plane(x, y);
                let (u, v) = (x / size, y / size);
                let over = (u.floor() + v.floor()).rem_euclid(2.0) < 1.0;
                let (a, b) = if over { (u, v) } else { (v, u) };
                // A thread is round, and dives at both ends of the square.
                let round = ((b.rem_euclid(1.0) - 0.5) * PI).cos();
                let dive = ((a.rem_euclid(1.0) - 0.5) * PI).cos();
                let rough = cloud(a * 0.6, b * 7.0, 5) - 0.5;
                shade(p, ((round * dive - 0.55) * 0.55 + rough * 0.15) * depth)
            });
        }
        F::Halftone => {
            let size = k.px(0).max(2.0);
            let (cos, sin) = k.turn(1);
            let (sharp, own) = (k.p(2), k.p(3));
            let (ground, dark) = (k.ground(), k.dark());
            let ink = if dark { [1.0; 3] } else { [0.07, 0.07, 0.08] };
            return c.make(|x, y| {
                let (u, v) = ((x * cos + y * sin) / size, (y * cos - x * sin) / size);
                let (mu, mv) = (u.floor() + 0.5, v.floor() + 0.5);
                let at = ((mu * cos - mv * sin) * size, (mu * sin + mv * cos) * size);
                let p = c.read(at.0, at.1);
                let much = dot(k.ink(p), (u - mu).hypot(v - mv), sharp, size);
                let tint = if p[3] > 0.0 { rgb(p).map(|v| v / p[3]) } else { ink };
                blend(ground, solid(mix3(ink, tint, own)), much)
            });
        }
        F::Cmyk => return four_colours(&c, k),
        F::Riso => {
            let inks = [colour(k.v(0), 0.85, 0.55), colour(k.v(1), 0.75, 0.42)];
            let (miss, grain) = (k.p(2) * 7.0 * k.s, k.p(3));
            let seed = lens.seed;
            let whole = lens.whole;
            let width = c.width;
            return c.make(|x, y| {
                let near = c.pixels[y as usize * width + x as usize];
                let p = if miss > 0.3 { c.read(x + miss, y - miss * 0.6) } else { near };
                let (near, p) = (k.clean(near), k.clean(p));
                // The first ink prints what is not red, the second what is.
                let much = [near[3] - near[1], p[3] - (p[0] * 0.8 + p[2] * 0.2)];
                let mut out = [1.0; 3];
                let mut most = 0.0f32;
                for (i, (ink, much)) in inks.iter().zip(much).enumerate() {
                    let n = k.grain(x, y, 0.9, seed ^ (i as u64 + 3)) + 0.5;
                    let rough = smooth(n - 0.35, n + 0.35, much * 1.25 - 0.1);
                    let much = mix(much, rough * smooth(0.0, 0.08, much), grain).clamp(0.0, 1.0);
                    out = std::array::from_fn(|k| out[k] * mix(1.0, ink[k], much));
                    most = most.max(much);
                }
                overprint(out, most, whole, k.paper())
            });
        }
        F::Photocopy => {
            let (level, dirt, streaks) = (k.p(0), k.p(1), k.p(2));
            let soft = c.blur(5.0 * k.s);
            let ground = k.ground();
            let ink = if k.dark() { [0.95; 3] } else { [0.06; 3] };
            let seed = lens.seed;
            let width = c.width;
            return c.make(|x, y| {
                let i = y as usize * width + x as usize;
                let (near, around) = (k.ink(c.pixels[i]), k.ink(soft.pixels[i]));
                let (u, v) = k.plane(x, y);
                let n = k.grain(x, y, 0.7, seed);
                // Large blacks lose their middle.
                let v0 = near * 1.25 - around * 0.35 + n * 0.35;
                let mut much = smooth(level - 0.12, level + 0.12, v0 + 0.12);
                let line = smooth(0.8, 0.97, cloud(u / 3.0, v / 900.0, seed ^ 2));
                much = (much + line * streaks * 0.35 * (n + 0.6)).min(1.0);
                much *= 1.0
                    - smooth(0.82, 0.95, cloud(u / 5.0 + 40.0, v / 700.0, seed ^ 4))
                        * streaks
                        * 0.8;
                let spot = hash((u / 1.4) as i64, (v / 1.4) as i64, seed ^ 6);
                if spot > 1.0 - dirt * 0.012 * (0.4 + clouds(u / 60.0, v / 60.0, seed)) * 2.0 {
                    much = much.max(0.85);
                }
                blend(ground, solid(ink), much)
            });
        }
        F::Dither => {
            let size = k.px(0).max(1.0);
            let (n, own) = (k.v(1) - 1.0, k.p(2));
            let whole = lens.whole;
            return c.make(|x, y| {
                let (i, j) = ((x / size) as usize, (y / size) as usize);
                let p = c.read((i as f32 + 0.5) * size, (j as f32 + 0.5) * size);
                let at = bayer(i, j) - 0.5;
                let step = |v: f32| ((v * n + at + 0.5).floor() / n).clamp(0.0, 1.0);
                if whole {
                    let p = rgb(k.clean(p));
                    let l = luma(p);
                    let paper = if k.dark() { [1.0; 3] } else { k.paper() };
                    let p = p.map(|v| step(mix(l, v, own)));
                    return solid(std::array::from_fn(|i| p[i] * paper[i]));
                }
                let a = if p[3] + at > 0.5 { 1.0 } else { 0.0 };
                let tint = if p[3] > 0.0 { rgb(p).map(|v| v / p[3]) } else { [0.0; 3] };
                let l = luma(tint);
                let [r, g, b] = tint.map(|v| step(mix(l, v, own)) * a);
                [r, g, b, a]
            });
        }
        F::Hatch => {
            let size = k.px(0).max(1.5);
            let (from, layers, own) = (k.v(1), k.v(2) as usize, k.p(3));
            let ground = k.ground();
            let base = if k.dark() { [0.95; 3] } else { [0.08, 0.07, 0.07] };
            let width = c.width;
            return c.make(|x, y| {
                let p = c.pixels[y as usize * width + x as usize];
                let ink = k.ink(p);
                let mut much = 0.0f32;
                for i in 0..layers {
                    let need = i as f32 / layers as f32 * 0.85;
                    let (sin, cos) = (from + [0.0, 90.0, 45.0, 135.0][i]).to_radians().sin_cos();
                    let wave = (x / size / 9.0 + i as f32).sin() * 0.25;
                    let at = ((x * sin + y * cos) / size + wave).rem_euclid(1.0) - 0.5;
                    let thick = ((ink - need) * 1.1).clamp(0.0, 0.8) * 0.5;
                    if thick > 0.01 {
                        let soft = 0.6 / size;
                        much = much.max(1.0 - smooth(thick - soft, thick + soft, at.abs()));
                    }
                }
                let tint = if p[3] > 0.0 { rgb(p).map(|v| v / p[3]) } else { base };
                blend(ground, solid(mix3(base, tint, own)), much)
            });
        }
        F::Worn => {
            let (by, size) = (k.p(0), k.v(1));
            let (ground, seed) = (k.ground(), lens.seed);
            c.each(|x, y, p| {
                let (u, v) = k.plane(x, y);
                let n = clouds(u / size, v / size, seed) * 0.75
                    + cloud(u * 0.9, v * 0.9, seed ^ 8) * 0.25;
                let at = by * 0.75;
                blend(ground, p, smooth(at - 0.06, at + 0.05, n))
            });
        }

        F::Blur => return c.blur(k.px(0)),
        F::Motion => {
            let (long, (cos, sin)) = (k.px(0), k.turn(1));
            let count = (long / 1.5).ceil().clamp(2.0, 48.0) as usize;
            return c.trail(count, |x, y, t| (x + cos * long * t, y + sin * long * t));
        }
        F::ZoomBlur => {
            let (by, (mx, my)) = (k.p(0) * 0.7, k.middle(1));
            return c.trail(28, |x, y, t| {
                let z = 1.0 + by * t;
                (mx + (x - mx) * z, my + (y - my) * z)
            });
        }
        F::SpinBlur => {
            let (by, (mx, my)) = (k.p(0) * 1.2, k.middle(1));
            return c.trail(32, |x, y, t| {
                let (sin, cos) = (by * t).sin_cos();
                let (x, y) = (x - mx, y - my);
                (mx + x * cos - y * sin, my + x * sin + y * cos)
            });
        }
        F::Tilt => {
            let (place, wide, (cos, sin)) = (k.p(1) - 0.5, k.p(2) * 0.5, k.turn(3));
            let (some, more) = (c.blur(k.px(0) * 0.4), c.blur(k.px(0)));
            let width = c.width;
            c.each(|x, y, p| {
                let i = y as usize * width + x as usize;
                let across = (y / h - 0.5) * cos - (x / w - 0.5) * sin;
                let far = smooth(wide * 0.6, wide * 0.6 + 0.4, (across - place).abs()) * 2.0;
                if far < 1.0 {
                    blend(p, some.pixels[i], far)
                } else {
                    blend(some.pixels[i], more.pixels[i], far - 1.0)
                }
            });
        }
        F::Sharpen => {
            let by = k.p(0);
            let soft = c.blur(k.px(1).max(0.5));
            let width = c.width;
            c.each(|x, y, p| {
                let s = soft.pixels[y as usize * width + x as usize];
                let a = (p[3] + (p[3] - s[3]) * by).clamp(0.0, 1.0);
                let on = |i: usize| (p[i] + (p[i] - s[i]) * by).clamp(0.0, a);
                [on(0), on(1), on(2), a]
            });
        }
        F::Soft => {
            let by = k.p(0);
            let soft = c.blur(k.px(1));
            let width = c.width;
            c.each(|x, y, p| {
                let s = soft.pixels[y as usize * width + x as usize];
                blend(p, light(s, rgb(p).map(|v| v * 0.35)), by)
            });
        }

        F::Split => {
            let (far, (cos, sin), round) = (k.px(0), k.turn(1), k.p(2));
            return c.make(|x, y| {
                // Along a line, or outwards as in a poor lens.
                let (ox, oy) = ((x / w - 0.5) * 2.4, (y / h - 0.5) * 2.4);
                let (dx, dy) = (mix(cos, ox, round) * far, mix(sin, oy, round) * far);
                let (a, b, d) = (c.read(x - dx, y - dy), c.read(x, y), c.read(x + dx, y + dy));
                let all = a[3].max(b[3]).max(d[3]);
                if lens.whole {
                    return [a[0], b[1], d[2], all];
                }
                // Where a channel has no ink it lets the light through.
                let [r, g, b] = [(a, 0), (b, 1), (d, 2)].map(|(p, i)| p[i] + (all - p[3]).max(0.0));
                [r, g, b, all]
            });
        }
        F::Pixelate => {
            let size = k.px(0).max(2.0);
            let (wide, high) = ((w / size).ceil() as usize, (h / size).ceil() as usize);
            let mut small =
                Canvas { width: wide, height: high, pixels: vec![[0.0; 4]; wide * high] };
            small.each(|x, y, _| {
                let mut sum = [0.0; 4];
                for i in 0..16 {
                    let (u, v) = ((i % 4) as f32 / 4.0 - 0.375, (i / 4) as f32 / 4.0 - 0.375);
                    let p = c.read((x + u) * size, (y + v) * size);
                    (0..4).for_each(|k| sum[k] += p[k] / 16.0);
                }
                sum
            });
            return c.make(|x, y| small.at((x / size) as i64, (y / size) as i64));
        }
        F::Glitch => {
            let (by, size, far, tint) = (k.p(0), k.px(1), k.px(2), k.p(3));
            let seed = k.tick(4);
            return c.make(|x, y| {
                // Rows of uneven heights, then some of them cut in blocks.
                let tall = size * (0.4 + 1.2 * hash((y / size / 3.0) as i64, 1, seed));
                let row = (y / tall) as i64;
                let block = (x / (size * 5.0) + hash(row, 2, seed) * 3.0) as i64;
                let cut = if hash(row, 3, seed) > 0.6 { block } else { 0 };
                if hash(row, cut + 9, seed) > by * 0.8 {
                    return c.read(x, y);
                }
                let dx = (hash(row, cut + 40, seed) - 0.5) * 2.0 * far;
                let apart = tint * size * 0.25 * hash(row, 5, seed);
                let (a, b, d) =
                    (c.read(x + dx - apart, y), c.read(x + dx, y), c.read(x + dx + apart, y));
                let all = a[3].max(b[3]).max(d[3]);
                let [r, g, b] = [(a, 0), (b, 1), (d, 2)].map(|(p, i)| p[i] + (all - p[3]).max(0.0));
                [r, g, b, all]
            });
        }
        F::Wave => {
            let (up, long, (cos, sin), at) = (k.px(0), k.px(1), k.turn(2), k.turns(3));
            return c.warp(|x, y| {
                let d = ((x * cos + y * sin) / long * TAU + at).sin() * up;
                (x - sin * d, y + cos * d)
            });
        }
        F::Ripple => {
            let (up, long, (mx, my), at) = (k.px(0), k.px(1), k.middle(2), k.turns(4));
            return c.warp(|x, y| {
                let (dx, dy) = (x - mx, y - my);
                let r = dx.hypot(dy).max(1e-3);
                let d = (r / long * TAU - at).sin() * up * (1.0 - r / (w + h)).max(0.0);
                (x + dx / r * d, y + dy / r * d)
            });
        }
        F::Twirl => {
            let (by, far) = (k.v(0).to_radians(), (k.p(1) * w.max(h) * 0.75).max(1.0));
            let (mx, my) = k.middle(2);
            return c.warp(|x, y| {
                let (x, y) = (x - mx, y - my);
                let t = (1.0 - x.hypot(y) / far).max(0.0);
                let (sin, cos) = (by * t * t).sin_cos();
                (mx + x * cos - y * sin, my + x * sin + y * cos)
            });
        }
        F::Bulge => {
            let (by, far) = (k.p(0), (k.p(1) * w.max(h) * 0.75).max(1.0));
            let (mx, my) = k.middle(2);
            return c.warp(|x, y| {
                let (dx, dy) = (x - mx, y - my);
                let r = dx.hypot(dy) / far;
                if r >= 1.0 {
                    return (x, y);
                }
                let z = 1.0 - by * 0.8 * (1.0 - r * r).powi(2);
                (mx + dx * z, my + dy * z)
            });
        }
        F::Kaleidoscope => {
            let (n, turn, zoom) = (k.v(0), k.v(1).to_radians(), k.v(2));
            let (mx, my) = k.middle(3);
            let part = PI / n;
            return c.make(|x, y| {
                let (dx, dy) = (x - w / 2.0, y - h / 2.0);
                let a = (dy.atan2(dx) / part).rem_euclid(2.0);
                let a = (if a > 1.0 { 2.0 - a } else { a }) * part + turn;
                let r = dx.hypot(dy) / zoom;
                // Past the edges the picture is folded back.
                let fold = |v: f32, max: f32| bounce(v / max) * max;
                c.read(fold(mx + a.cos() * r, w), fold(my + a.sin() * r, h))
            });
        }
        F::Heat => {
            let (by, size, at) = (k.px(0), k.v(1), k.turns(2));
            let (seed, (sin, cos)) = (lens.seed, at.sin_cos());
            return c.warp(|x, y| {
                let (u, v) = k.plane(x, y);
                // Around a circle in the noise, to come back at the end of the loop.
                let (u, v) = (u / size + cos * 0.9, v / size + sin * 0.9);
                let a = clouds(u, v, seed) - 0.5;
                let b = clouds(u + 31.0, v + 17.0, seed ^ 77) - 0.5;
                (x + a * by * 3.0, y + b * by * 3.0)
            });
        }
        F::Crystal => {
            let (size, by) = (k.px(0).max(2.0), k.p(1));
            let seed = lens.seed;
            return c.make(|x, y| {
                let (i, j) = ((x / size).floor() as i64, (y / size).floor() as i64);
                let mut best = (f32::MAX, 0.0, 0.0);
                for (a, b) in (-1..2).flat_map(|b| (-1..2).map(move |a| (i + a, j + b))) {
                    let place =
                        |v: i64, s| (v as f32 + 0.5 + (hash(a, b, seed ^ s) - 0.5) * by) * size;
                    let (px, py) = (place(a, 1), place(b, 2));
                    let d = (px - x).powi(2) + (py - y).powi(2);
                    if d < best.0 {
                        best = (d, px, py);
                    }
                }
                let lit = 1.0 + (hash(best.1 as i64, best.2 as i64, 3) - 0.5) * 0.12;
                let p = c.read(best.1, best.2);
                [0, 1, 2, 3].map(|i| if i < 3 { (p[i] * lit).min(p[3]) } else { p[3] })
            });
        }
        F::Slices => {
            let (n, far, (cos, sin), seed) = (k.v(0), k.px(1), k.turn(2), k.tick(3));
            return c.warp(|x, y| {
                let across = (y / h - 0.5) * cos - (x / w - 0.5) * sin;
                let d = (hash(((across + 1.0) * n) as i64, 6, seed) - 0.5) * 2.0 * far;
                (x + cos * d, y + sin * d)
            });
        }
        F::Sort => return sorted(c, k),
        F::Tiles => {
            let (n, folds) = (k.v(0), k.v(1) > 0.5);
            let small = if n > 1.0 { c.blur(n * 0.3) } else { c.clone() };
            return c.make(|x, y| {
                let (u, v) = (x / w * n, y / h * n);
                let at = |v: f32| if folds { bounce(v) } else { v.rem_euclid(1.0) };
                small.read(at(u) * w, at(v) * h)
            });
        }

        F::Edges => {
            let (by, d, dark) = (k.p(0) * 5.0, k.px(1).max(0.7), k.p(2));
            let whole = lens.whole;
            return c.make(|x, y| {
                let at = |i: f32, j: f32| c.read(x + i * d, y + j * d);
                let (l, r, u, b) = (at(-1.0, 0.0), at(1.0, 0.0), at(0.0, -1.0), at(0.0, 1.0));
                let e: Pixel = std::array::from_fn(|i| (r[i] - l[i]).hypot(b[i] - u[i]) * by);
                let most = e[0].max(e[1]).max(e[2]).max(e[3]).min(1.0);
                if !whole {
                    // The ink keeps its colour.
                    let p = [l, r, u, b].into_iter().max_by(|a, b| a[3].total_cmp(&b[3]));
                    let p = p.filter(|p| p[3] > 0.0).map_or([0.0; 3], |p| rgb(p).map(|v| v / p[3]));
                    let [r, g, b] = p.map(|v| v * most);
                    return [r, g, b, most];
                }
                let lines = rgb(e).map(|v| v.min(1.0));
                solid(mix3(lines, [1.0 - most; 3], dark))
            });
        }
        F::Emboss => {
            let (by, (cos, sin), d, own) = (k.p(0) * 2.5, k.turn(1), k.px(2).max(0.7), k.p(3));
            let whole = lens.whole;
            return c.make(|x, y| {
                let p = c.read(x, y);
                let level = |p: Pixel| if whole { luma(rgb(p)) } else { p[3] - luma(rgb(p)) * 0.5 };
                let lit = level(c.read(x - cos * d, y - sin * d));
                let v = (level(c.read(x + cos * d, y + sin * d)) - lit) * by;
                let v = if whole { v } else { -v };
                let tint = if p[3] > 0.0 { rgb(p).map(|v| v / p[3]) } else { [0.5; 3] };
                let [r, g, b] = mix3([0.5; 3], tint, own).map(|c| (c + v).clamp(0.0, 1.0) * p[3]);
                [r, g, b, p[3]]
            });
        }
        F::Oil => return oil(&c, k.px(0)),
        F::Rough => {
            let (by, size, seed) = (k.px(0), k.v(1), lens.seed);
            return c.warp(|x, y| {
                let (u, v) = k.plane(x, y);
                let a = clouds(u / size, v / size, seed ^ 21) - 0.5;
                let b = clouds(u / size + 51.0, v / size + 9.0, seed ^ 22) - 0.5;
                (x + a * by * 3.0, y + b * by * 3.0)
            });
        }
        F::Outline => {
            let far = k.px(0);
            let ink = colour(k.v(1), k.p(2), mix(k.p(3), 0.5, k.p(2) * (1.0 - k.p(3)) * 0.9));
            let near = c.blur(far);
            let width = c.width;
            c.each(|x, y, p| {
                let a = near.pixels[y as usize * width + x as usize][3];
                under(p, ink, smooth(0.04, 0.16, a))
            });
        }
        F::Shadow => {
            let (far, (cos, sin), by) = (k.px(0), k.turn(1), k.p(3));
            let soft = c.blur(k.px(2));
            c.each(|x, y, p| {
                let a = soft.read(x - cos * far, y - sin * far)[3];
                under(p, [0.0; 3], a * by)
            });
        }
        F::Halo => {
            let (by, tint) = (k.p(0) * 2.0, colour(k.v(2), k.p(3), 0.6));
            let near = c.blur(k.px(1));
            let width = c.width;
            c.each(|x, y, p| {
                let a = near.pixels[y as usize * width + x as usize][3];
                under(p, tint, (a * by).min(1.0))
            });
        }
    }
    c
}

/// Puts a colour behind a pixel.
fn under(p: Pixel, ink: Rgb, much: f32) -> Pixel {
    let much = much * (1.0 - p[3]);
    [p[0] + ink[0] * much, p[1] + ink[1] * much, p[2] + ink[2] * much, p[3] + much]
}

/// How much of a pixel a dot covers, `away` from its middle.
fn dot(ink: f32, away: f32, sharp: f32, size: f32) -> f32 {
    if ink < 0.01 {
        return 0.0;
    }
    // Large dots end up touching each other.
    let radius = ink.min(1.0).sqrt() * 0.74;
    let soft = mix(0.35, 0.7 / size, sharp).max(0.7 / size);
    1.0 - smooth(radius - soft, radius + soft, away)
}

fn bayer(i: usize, j: usize) -> f32 {
    let (mut v, mut x, mut y) = (0, i % 8, (i ^ j) % 8);
    for _ in 0..3 {
        v = v * 4 + (y & 1) * 2 + (x & 1);
        (x, y) = (x >> 1, y >> 1);
    }
    (v as f32 + 0.5) / 64.0
}

/// Inks that were multiplied, on the sheet or alone.
fn overprint(inks: Rgb, most: f32, whole: bool, paper: Rgb) -> Pixel {
    if whole {
        // On a dark sheet the inks would not be seen: they get white under them.
        let ground = if luma(paper) < 0.4 { [0.96, 0.95, 0.92] } else { paper };
        return solid(std::array::from_fn(|i| inks[i] * ground[i]));
    }
    let [r, g, b] = inks.map(|v| (v - (1.0 - most)).max(0.0));
    [r, g, b, most]
}

fn four_colours(c: &Canvas, k: &Set) -> Canvas {
    let size = k.px(0).max(2.0);
    let (black, miss, whole) = (k.p(1), k.p(2) * 5.0 * k.s, k.lens.whole);
    let screens: [(f32, Rgb); 4] = [
        (15.0, [0.0, 0.66, 0.92]),
        (75.0, [0.92, 0.05, 0.5]),
        (0.0, [1.0, 0.93, 0.0]),
        (45.0, [0.08, 0.08, 0.09]),
    ];
    let turns = screens.map(|(a, _)| a.to_radians().sin_cos());
    c.make(|x, y| {
        let (mut out, mut most) = ([1.0; 3], 0.0f32);
        for (i, ((_, ink), (sin, cos))) in screens.iter().zip(turns).enumerate() {
            // Each plate is a little beside the others.
            let off = miss * [0.0, 1.0, -0.7, 0.3][i];
            let (px, py) = (x + off, y + off * 0.5);
            let (u, v) = ((px * cos + py * sin) / size, (py * cos - px * sin) / size);
            let (mu, mv) = (u.floor() + 0.5, v.floor() + 0.5);
            let p = k.clean(c.read((mu * cos - mv * sin) * size, (mu * sin + mv * cos) * size));
            let inks = rgb(p).map(|v| (p[3] - v).max(0.0));
            let gray = inks[0].min(inks[1]).min(inks[2]) * black;
            let much = if i == 3 { gray } else { inks[i] - gray };
            let much = dot(much, (u - mu).hypot(v - mv), 0.9, size);
            out = std::array::from_fn(|k| out[k] * mix(1.0, ink[k], much));
            most = most.max(much);
        }
        overprint(out, most, whole, k.paper())
    })
}

fn old_film(c: Canvas, k: &Set) -> Canvas {
    let (grain, dust, scratches, flicker) = (k.p(0), k.p(1), k.p(2), k.p(3));
    let seed = k.tick(5);
    let chance = |n: i64| hash(n, 0, seed);
    let shake = k.p(4) * 5.0 * k.s;
    let (dx, dy) = ((chance(1) - 0.5) * shake * 0.6, (chance(2) - 0.5) * shake);
    let mut out = if shake > 0.2 { c.warp(|x, y| (x + dx, y + dy)) } else { c };
    let lamp = 1.0 + (chance(3) - 0.6) * flicker * 0.5;
    let w = k.w;
    // Some lines stay for a while, others for one frame.
    let lines: Vec<(f32, f32, f32)> = (0..6)
        .map(|i| {
            let slow = if i < 2 { k.lens.seed } else { seed };
            let there = hash(i, 11, seed) < scratches * 0.9;
            let x = hash(i, 12, slow) * w + (hash(i, 13, seed) - 0.5) * 3.0 * k.s;
            let sign = if hash(i, 14, slow) > 0.35 { 1.0 } else { -1.0 };
            (x, if there { sign * (0.25 + hash(i, 15, seed) * 0.5) } else { 0.0 }, i as f32)
        })
        .collect();
    out.tint(|x, y, p| {
        let n = k.grain(x, y, 1.0, seed) * 0.7 + k.grain(x, y, 2.0, seed ^ 5) * 0.5;
        let mut p = p.map(|v| v * lamp + n * grain * 0.55);
        for (at, much, i) in &lines {
            let sway = (y / k.s / 170.0 + i).sin() * 1.5 * k.s;
            let near = 1.0 - ((x - at - sway).abs() / (0.8 * k.s).max(0.6)).min(1.0);
            if near > 0.0 {
                let worn = smooth(0.25, 0.5, cloud(y / k.s / 60.0, *i, seed));
                p = shade(p, much * near * worn);
            }
        }
        // One speck at most in each square.
        let cell = 46.0;
        let (u, v) = (x / k.s, y / k.s);
        let (i, j) = ((u / cell).floor() as i64, (v / cell).floor() as i64);
        if hash(i, j, seed ^ 31) < dust * 0.3 {
            let at = |s| 0.2 + hash(i, j, seed ^ s) * 0.6;
            let (dx, dy) = (u - (i as f32 + at(32)) * cell, v - (j as f32 + at(33)) * cell);
            let bend = 1.0 + 0.9 * (cloud(u / 1.7, v / 1.7, seed) - 0.5);
            let long = 1.0 + 3.0 * hash(i, j, seed ^ 34);
            let away = dx.hypot(dy * long) * bend;
            let size = 0.6 + hash(i, j, seed ^ 35).powi(3) * 4.5;
            let much = 1.0 - smooth(size * 0.7, size, away);
            let sign = if hash(i, j, seed ^ 36) > 0.4 { 0.85 } else { -0.85 };
            p = shade(p, sign * much);
        }
        p
    });
    out
}

fn tape(c: Canvas, k: &Set) -> Canvas {
    let (smear, shift, lines, noise, lost) = (k.p(0), k.p(1), k.p(2), k.p(3), k.p(4));
    let seed = k.tick(5);
    let s = k.s;
    let line = (1.6 * s).max(1.0);
    // The band where the head lost the track.
    let band = hash(1, 1, seed);
    let long = smear * 26.0 * s;
    let whole = k.lens.whole;
    let mut out = c.make(|x, y| {
        let row = (y / line) as i64;
        let near = 1.0 - smooth(0.0, 0.09, (y / k.h - band).abs());
        let near = near * lost;
        let wobble =
            (cloud(y / s / 24.0, 3.0, seed) - 0.5) * 9.0 + (hash(row, 4, seed) - 0.5) * 2.0;
        let dx = (wobble * shift + (hash(row, 5, seed) - 0.3) * near * 70.0) * s;
        let p = c.read(x + dx, y);
        if long < 0.5 {
            return p;
        }
        // The light is sharp, the colour arrives late.
        let mut late = [0.0; 4];
        for i in 0..10 {
            let q = c.read(x + dx - long * (i as f32 + 0.5) / 10.0, y);
            (0..4).for_each(|k| late[k] += q[k] / 10.0);
        }
        let a = if whole { 1.0 } else { p[3].max(late[3] * 0.6) };
        let gap = if whole { 0.0 } else { 1.0 };
        let (l, m) = (luma(rgb(p)) - p[3] * gap, luma(rgb(late)) - late[3] * gap);
        let on = |i: usize| (late[i] + l - m + (a - late[3]) * gap).clamp(0.0, a);
        [on(0), on(1), on(2), a]
    });
    out.tint(|x, y, p| {
        let row = (y / line) as i64;
        let dark = if row % 2 == 0 { lines * 0.3 } else { 0.0 };
        let n = hash((x / line / 2.5) as i64, row, seed ^ 9) - 0.5;
        let near = (1.0 - smooth(0.0, 0.05, (y / k.h - band).abs())) * lost;
        let snow = if near > 0.0 && hash((x / line / 6.0) as i64, row, seed ^ 10) < near * 0.5 {
            0.7
        } else {
            0.0
        };
        let p = [p[0] + n * noise * 0.5, p[1] + n * noise * 0.35, p[2] - n * noise * 0.5];
        shade(shade(p, -dark), snow)
    });
    out
}

fn tube(c: Canvas, k: &Set) -> Canvas {
    let (lines, mask, bulge, bright, size) = (k.p(0), k.p(1), k.p(2), k.p(3), k.px(4).max(2.0));
    let (w, h) = (k.w, k.h);
    let whole = k.lens.whole;
    let mut out = if bulge > 0.0 {
        let by = bulge * 0.16;
        c.make(|x, y| {
            let (u, v) = (x / w * 2.0 - 1.0, y / h * 2.0 - 1.0);
            let (a, b) = (u * (1.0 + v * v * by), v * (1.0 + u * u * by));
            let edge = a.abs().max(b.abs());
            let p = c.read((a + 1.0) * w / 2.0, (b + 1.0) * h / 2.0);
            // Behind the glass there is nothing.
            let there = 1.0 - smooth(0.985, 1.0, edge);
            let black = if whole { [0.0, 0.0, 0.0, 1.0] } else { [0.0; 4] };
            blend(black, p, there)
        })
    } else {
        c
    };
    let near = if bright > 0.0 { Some(out.blur(size * 2.5)) } else { None };
    let width = out.width;
    out.each(|x, y, p| {
        let wave = (y / size * TAU).cos() * 0.5 + 0.5;
        let dark = 1.0 - wave * lines * 0.75;
        let third = ((x / size * 3.0) as usize) % 3;
        let mut p = p;
        for (i, v) in p.iter_mut().take(3).enumerate() {
            let own = if i == third { 1.0 + mask * 0.35 } else { 1.0 - mask * 0.6 };
            *v = *v * dark * own;
        }
        (0..3).for_each(|i| p[i] = p[i].min(p[3]));
        match &near {
            Some(g) => {
                let g = g.pixels[y as usize * width + x as usize];
                light(p, rgb(g).map(|v| v * bright * 0.7))
            }
            None => p,
        }
    });
    out
}

/// The calmest of the four squares around each pixel.
fn oil(c: &Canvas, radius: f32) -> Canvas {
    // Beyond a few pixels, a smaller picture gives the same strokes.
    let by = (radius / 4.0).floor().max(1.0) as usize;
    let small = c.shrink(by);
    let r = (radius / by as f32).round().max(1.0) as i64;
    let calm = small.make(|x, y| {
        let (x, y) = (x as i64, y as i64);
        let mut best = (f32::MAX, [0.0; 4]);
        for (sx, sy) in [(-r, -r), (0, -r), (-r, 0), (0, 0)] {
            let (mut sum, mut square, mut n) = ([0.0f32; 4], 0.0, 0.0);
            for j in 0..=r {
                for i in 0..=r {
                    // A quarter of a disc: squares would show.
                    let (a, b) = (x + sx + i - x, y + sy + j - y);
                    if a * a + b * b > r * r + 1 {
                        continue;
                    }
                    let p = small.at(x + sx + i, y + sy + j);
                    (0..4).for_each(|k| sum[k] += p[k]);
                    let l = luma(rgb(p)) + p[3];
                    square += l * l;
                    n += 1.0;
                }
            }
            let mean = sum.map(|v| v / n);
            let l = luma(rgb(mean)) + mean[3];
            let spread = square / n - l * l;
            if spread < best.0 {
                best = (spread, mean);
            }
        }
        best.1
    });
    if by == 1 {
        return calm;
    }
    let by = by as f32;
    c.make(|x, y| calm.read(x / by, y / by))
}

fn sorted(c: Canvas, k: &Set) -> Canvas {
    let (low, high) = (k.p(0), k.p(1).max(k.p(0)));
    let long = (k.px(2) as usize).max(2);
    let down = k.v(3) > 0.5;
    let (wide, high_side) = if down { (c.height, c.width) } else { (c.width, c.height) };
    // Each line in turn, from its first pixel to its last.
    let lines = share(0..high_side, cores(), |j| {
        let at = |i: usize| if down { i * c.width + j } else { j * c.width + i };
        let mut line: Vec<Pixel> = (0..wide).map(|i| c.pixels[at(i)]).collect();
        let level = |p: &Pixel| luma(rgb(*p));
        let mut from = 0;
        while from < wide {
            let inside = |p: &Pixel| p[3] > 0.02 && (low..=high).contains(&level(p));
            if !inside(&line[from]) {
                from += 1;
                continue;
            }
            // Runs of uneven lengths, or their ends would draw a line.
            let most = (long as f32 * (0.4 + 0.6 * hash(j as i64, from as i64, 4))) as usize;
            let end = (from..(from + most.max(2)).min(wide)).find(|i| !inside(&line[*i]));
            let end = end.unwrap_or((from + most.max(2)).min(wide));
            line[from..end].sort_unstable_by(|a, b| level(a).total_cmp(&level(b)));
            from = end;
        }
        line
    });
    let mut out = c;
    out.each(|x, y, _| {
        let (x, y) = (x as usize, y as usize);
        if down { lines[x][y] } else { lines[y][x] }
    });
    out
}
