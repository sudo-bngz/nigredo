//! Reduces a picture to a few colours.

use std::collections::HashMap;

type Rgb = [u8; 3];

pub struct Palette {
    pub colours: Vec<Rgb>,
    /// The entry that stands for nothing at all.
    pub clear: Option<u8>,
    /// Where each colour of the palette is.
    exact: HashMap<Rgb, u8>,
    /// The nearest entry for the other colours, by their six upper bits.
    known: Vec<u16>,
}

const UNKNOWN: u16 = u16::MAX;

impl Palette {
    /// Chooses at most `most` colours, including the clear one if any.
    pub fn of(pictures: &[&[u8]], most: usize, clear: bool) -> Self {
        let mut counts: HashMap<Rgb, u32> = HashMap::new();
        for picture in pictures {
            // A large picture is only sampled, on a prime step to avoid columns.
            let step = if picture.len() > 8_000_000 { 7 } else { 1 };
            for p in picture.as_chunks::<4>().0.iter().step_by(step).filter(|p| p[3] >= 128) {
                *counts.entry([p[0], p[1], p[2]]).or_default() += 1;
            }
        }
        let room = most.clamp(2, 256) - usize::from(clear);
        let mut colours = median_cut(counts.into_iter().collect(), room);
        if colours.is_empty() {
            colours.push([255; 3]);
        }
        let exact = colours.iter().enumerate().map(|(i, c)| (*c, i as u8)).collect();
        let clear = clear.then(|| {
            colours.push([0; 3]);
            (colours.len() - 1) as u8
        });
        Self { colours, clear, exact, known: vec![UNKNOWN; 1 << 18] }
    }

    fn nearest(&mut self, c: Rgb) -> u8 {
        if let Some(&entry) = self.exact.get(&c) {
            return entry;
        }
        let part = |v: u8| usize::from(v >> 2);
        let key = part(c[0]) << 12 | part(c[1]) << 6 | part(c[2]);
        if self.known[key] == UNKNOWN {
            // Judged by the middle of the group, not by whichever colour came
            // first: frames of a film must agree whatever came before them.
            let middle = c.map(|v| (v & !3) | 2);
            let solid = self.colours.len() - usize::from(self.clear.is_some());
            let best = (0..solid).min_by_key(|&i| distance(self.colours[i], middle)).unwrap_or(0);
            self.known[key] = best as u16;
        }
        self.known[key] as u8
    }

    /// One entry per pixel. Dithering passes each error on to its neighbours.
    pub fn index(&mut self, rgba: &[u8], width: usize, dither: bool) -> Vec<u8> {
        // Two rows of errors, with a margin on each side.
        let mut errors = [vec![[0i32; 3]; width + 2], vec![[0i32; 3]; width + 2]];
        let mut out = Vec::with_capacity(rgba.len() / 4);
        for (i, p) in rgba.as_chunks::<4>().0.iter().enumerate() {
            let x = i % width;
            if x == 0 && i > 0 {
                errors.swap(0, 1);
                errors[1].fill([0; 3]);
            }
            if let (Some(clear), true) = (self.clear, p[3] < 128) {
                out.push(clear);
                continue;
            }
            if !dither {
                out.push(self.nearest([p[0], p[1], p[2]]));
                continue;
            }
            let carried = errors[0][x + 1];
            let wanted: [i32; 3] =
                std::array::from_fn(|k| (i32::from(p[k]) + carried[k] / 16).clamp(0, 255));
            let entry = self.nearest(wanted.map(|v| v as u8));
            let got = self.colours[usize::from(entry)];
            for k in 0..3 {
                let missed = wanted[k] - i32::from(got[k]);
                errors[0][x + 2][k] += missed * 7;
                errors[1][x][k] += missed * 3;
                errors[1][x + 1][k] += missed * 5;
                errors[1][x + 2][k] += missed;
            }
            out.push(entry);
        }
        out
    }
}

fn distance(a: Rgb, b: Rgb) -> i32 {
    let d: [i32; 3] = std::array::from_fn(|k| i32::from(a[k]) - i32::from(b[k]));
    // The eye is more sensitive to green, and less to blue.
    2 * d[0] * d[0] + 4 * d[1] * d[1] + 3 * d[2] * d[2]
}

/// Cuts the box of colours that holds the most, until there are enough boxes.
fn median_cut(mut colours: Vec<(Rgb, u32)>, room: usize) -> Vec<Rgb> {
    // The map gives them in no fixed order, and the result must be repeatable.
    colours.sort_unstable();
    if colours.len() <= room {
        return colours.into_iter().map(|c| c.0).collect();
    }
    let spread = |b: &[(Rgb, u32)]| -> (usize, u32) {
        (0..3)
            .map(|k| {
                let values = b.iter().map(|c| c.0[k]);
                let range = values.clone().max().unwrap_or(0) - values.min().unwrap_or(0);
                (k, u32::from(range))
            })
            .max_by_key(|r| r.1)
            .unwrap_or((0, 0))
    };
    let mut boxes = vec![colours];
    while boxes.len() < room {
        // Weighs how many pixels a box has against how different they are.
        // Pixels alone would spend the whole palette on the paper.
        let Some((i, axis)) = boxes
            .iter()
            .enumerate()
            .filter(|(_, b)| b.len() > 1)
            .map(|(i, b)| {
                let (axis, range) = spread(b);
                let pixels: f64 = b.iter().map(|c| f64::from(c.1)).sum();
                (i, axis, pixels.powf(0.4) * f64::from(range))
            })
            .max_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(i, axis, _)| (i, axis))
        else {
            break;
        };
        let mut lower = boxes.swap_remove(i);
        lower.sort_unstable_by_key(|c| (c.0[axis], c.0));
        let half = lower.iter().map(|c| u64::from(c.1)).sum::<u64>() / 2;
        let mut seen = 0;
        let cut = lower
            .iter()
            .position(|c| {
                seen += u64::from(c.1);
                seen > half
            })
            .unwrap_or(0)
            .clamp(1, lower.len() - 1);
        let upper = lower.split_off(cut);
        boxes.push(lower);
        boxes.push(upper);
    }
    boxes
        .iter()
        .map(|b| {
            let pixels: u64 = b.iter().map(|c| u64::from(c.1)).sum();
            // A colour that rules its box is kept exact: black ink stays black.
            if let Some(ruler) = b.iter().max_by_key(|c| c.1)
                && u64::from(ruler.1) * 2 > pixels
            {
                return ruler.0;
            }
            std::array::from_fn(|k| {
                let sum: u64 = b.iter().map(|c| u64::from(c.0[k]) * u64::from(c.1)).sum();
                (sum / pixels.max(1)) as u8
            })
        })
        .collect()
}
