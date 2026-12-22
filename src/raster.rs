//! Fills outlines, fast enough for films.
//!
//! A mark is thousands of small outlines, and nearly all of them are crossed only
//! twice by a horizontal line. So each is painted into a mask as one run of bits
//! per line, without sorting anything, and where outlines overlap the bits merge.
//! A pixel is four lines of four bits. The ink then goes only where bits are set.

use crate::geometry::{Contour, Point, Step, pt};

/// Lines per pixel, and bits per pixel on a line.
pub const FINE: f32 = 4.0;
const LINES: usize = 4;
/// Pixels in a word of the mask.
const RUN: usize = 16;

/// An outline ready to be filled, in fine units: four to a pixel.
pub struct Outline {
    /// Where its points are in the pool.
    from: usize,
    to: usize,
    pub top: f32,
    pub bottom: f32,
    /// A level line crosses it twice at most.
    simple: bool,
    /// Twice its area, positive or negative as it turns.
    area: f32,
}

/// The outlines of many shapes. Their points share one list.
#[derive(Default)]
pub struct Pool {
    points: Vec<Point>,
    pub outlines: Vec<Outline>,
    /// The line being outlined.
    line: Vec<Point>,
    ribbon: Vec<(Point, Point)>,
}

/// From the plane to fine units.
#[derive(Clone, Copy)]
pub struct Fit {
    pub origin: Point,
    pub scale: f32,
    /// The size of the picture.
    pub width: f32,
    pub height: f32,
}

impl Fit {
    fn apply(&self, p: Point) -> Point {
        pt((p.x - self.origin.x) * self.scale, (p.y - self.origin.y) * self.scale)
    }
}

/// Points closer than this add nothing to an outline.
const NEAR: f32 = 0.35;

impl Pool {
    /// Adds a filled contour.
    pub fn fill(&mut self, contour: &Contour, fit: &Fit) {
        let from = self.points.len();
        flatten(contour, fit, &mut self.points);
        self.seal(from, fit);
    }

    /// Adds the line along a contour, `width` in fine units.
    pub fn stroke(&mut self, contour: &Contour, width: f32, fit: &Fit) {
        let mut line = std::mem::take(&mut self.line);
        line.clear();
        flatten(contour, fit, &mut line);
        let half = width / 2.0;
        let mut kept = 0;
        for i in 0..line.len() {
            if kept == 0 || line[kept - 1].distance(line[i]) > NEAR {
                line[kept] = line[i];
                kept += 1;
            }
        }
        line.truncate(kept);
        if contour.closed
            && let Some(&first) = line.first()
        {
            line.push(first);
        }
        // A ribbon goes on while the line keeps climbing, or falling, and turns
        // little: one long outline instead of one for each side.
        let mut ribbon = std::mem::take(&mut self.ribbon);
        let mut before: Option<Point> = None;
        for w in line.windows(2) {
            let length = w[0].distance(w[1]);
            if length <= 0.0 {
                continue;
            }
            let along = pt((w[1].x - w[0].x) / length, (w[1].y - w[0].y) / length);
            let mut edge = pt(-along.y * half, along.x * half);
            match before {
                None => self.disc(w[0], half, fit),
                Some(b) => {
                    let sin = b.x * along.y - b.y * along.x;
                    let cos = b.x * along.x + b.y * along.y;
                    if cos > 0.0 && sin.abs() * half < 0.8 && b.y * along.y > 0.0 {
                        // Both sides share the middle of the turn.
                        edge = pt(-(b.y + along.y) / 2.0 * half, (b.x + along.x) / 2.0 * half);
                    } else {
                        let end = pt(-b.y * half, b.x * half);
                        self.ribbon(&mut ribbon, w[0], end, fit);
                        self.joint(w[0], b, along, half, fit);
                    }
                }
            }
            ribbon.push((w[0], edge));
            before = Some(along);
        }
        if let (Some(b), Some(&last)) = (before, line.last()) {
            self.ribbon(&mut ribbon, last, pt(-b.y * half, b.x * half), fit);
        }
        self.ribbon = ribbon;
        if let Some(&last) = line.last() {
            self.disc(last, half, fit);
        }
        self.line = line;
    }

    /// Ends a ribbon here and makes an outline of it: down one edge, back up the other.
    fn ribbon(&mut self, ribbon: &mut Vec<(Point, Point)>, at: Point, edge: Point, fit: &Fit) {
        ribbon.push((at, edge));
        let from = self.points.len();
        self.points.extend(ribbon.iter().map(|(p, e)| pt(p.x - e.x, p.y - e.y)));
        self.points.extend(ribbon.iter().rev().map(|(p, e)| pt(p.x + e.x, p.y + e.y)));
        ribbon.clear();
        let known = self.outlines.len();
        self.seal(from, fit);
        // An edge may step back a hair in a turn, which is no reason to count.
        self.outlines[known..].iter_mut().for_each(|o| o.simple = true);
    }

    /// Closes the gap outside a turn.
    fn joint(&mut self, at: Point, before: Point, along: Point, half: f32, fit: &Fit) {
        let sin = before.x * along.y - before.y * along.x;
        let cos = before.x * along.x + before.y * along.y;
        if cos > 0.0 && sin.abs() * half < 0.2 {
            return;
        }
        // How far a straight cut would be from the round corner.
        if half * (1.0 - ((1.0 + cos) / 2.0).max(0.0).sqrt()) > 0.4 {
            return self.disc(at, half, fit);
        }
        let out = -half * sin.signum();
        let corner = |d: Point| pt(at.x - d.y * out, at.y + d.x * out);
        let from = self.points.len();
        let (a, b) = (corner(before), corner(along));
        self.points.extend(if sin > 0.0 { [at, a, b] } else { [at, b, a] });
        self.seal(from, fit);
    }

    fn disc(&mut self, c: Point, r: f32, fit: &Fit) {
        let from = self.points.len();
        let sides = (r.sqrt() * 4.5).ceil().clamp(6.0, 200.0) as u32;
        // It turns the way the sides of the line do, to merge with them.
        let step = std::f32::consts::TAU / sides as f32;
        self.points.extend((0..sides).map(|i| c.polar(step * i as f32, r)));
        self.seal(from, fit);
    }

    /// Makes an outline of the points added since `from`, if it can be seen.
    fn seal(&mut self, from: usize, fit: &Fit) {
        let points = &self.points[from..];
        let (Some(&last), true) = (points.last(), points.len() > 1) else {
            return self.points.truncate(from);
        };
        let (mut low, mut high) = (last, last);
        let mut area = 0.0;
        let (mut before, mut first, mut way, mut turns) = (last, 0i8, 0i8, 0u32);
        for &p in points {
            low = pt(low.x.min(p.x), low.y.min(p.y));
            high = pt(high.x.max(p.x), high.y.max(p.y));
            // From the last point, so that large coordinates cost no precision.
            area += (before.x - last.x) * (p.y - last.y) - (p.x - last.x) * (before.y - last.y);
            let now = i8::from(p.y > before.y) - i8::from(p.y < before.y);
            if now != 0 {
                turns += u32::from(way == -now);
                if first == 0 {
                    first = now;
                }
                way = now;
            }
            before = p;
        }
        turns += u32::from(way != first);
        // Neither do endless numbers pass.
        let seen = low.x < fit.width * FINE
            && high.x > 0.0
            && low.y < fit.height * FINE
            && high.y > 0.0
            && (high.x - low.x + high.y - low.y).is_finite();
        if !seen || !area.is_finite() {
            return self.points.truncate(from);
        }
        let (top, bottom) = (low.y, high.y);
        let to = self.points.len();
        self.outlines.push(Outline { from, to, top, bottom, simple: turns <= 2, area });
    }
}

/// The points of a contour, its curves cut into sides too short to tell.
fn flatten(contour: &Contour, fit: &Fit, out: &mut Vec<Point>) {
    if !contour.smooth {
        return out.extend(contour.points.iter().map(|&p| fit.apply(p)));
    }
    let mut at = Point::default();
    for step in contour.steps() {
        match step {
            Step::Move(p) | Step::Line(p) => {
                at = fit.apply(p);
                out.push(at);
            }
            Step::Curve(c, to) => {
                let (c, to) = (fit.apply(c), fit.apply(to));
                let bow = pt(at.x - 2.0 * c.x + to.x, at.y - 2.0 * c.y + to.y);
                // A tenth of a pixel off the curve at most.
                let sides = (bow.x.hypot(bow.y) / 1.6).sqrt().ceil().clamp(1.0, 64.0);
                out.extend((1..=sides as u32).map(|i| {
                    let t = i as f32 / sides;
                    at.lerp(c, t).lerp(c.lerp(to, t), t)
                }));
                at = to;
            }
            Step::Close => {}
        }
    }
}

/// What a pixel gets.
#[derive(Clone)]
pub enum Ink {
    /// For each count of bits from 0 to 16: what is added, and the share of 255
    /// that is kept of what is there.
    Flat([(u32, u32); 17]),
    /// The same colour with an opacity that changes across the plane.
    Fading { colour: [f32; 3], erases: bool, slope: Slope },
}

/// An opacity along a line: `start` until `from`, then a straight way to `end`.
#[derive(Clone, Copy)]
pub struct Slope {
    pub start: f32,
    pub end: f32,
    /// How far along a pixel is: `at.0 * x + at.1 * y + at.2`, from 0 to 1.
    pub at: [f32; 3],
}

fn one(colour: [f32; 3], alpha: f32, erases: bool) -> (u32, u32) {
    let byte = |v: f32| (v * 255.0 + 0.5) as u32;
    let kept = 255 - byte(alpha);
    if erases {
        return (0, kept);
    }
    let [r, g, b] = colour.map(|c| byte(c * alpha));
    (u32::from_le_bytes([r as u8, g as u8, b as u8, byte(alpha) as u8]), kept)
}

impl Ink {
    pub fn flat(colour: [f32; 3], alpha: f32, erases: bool) -> Self {
        Self::Flat(std::array::from_fn(|n| one(colour, alpha * n as f32 / 16.0, erases)))
    }
}

/// Puts one colour over another. Four bytes at once, two by two.
#[inline(always)]
fn over(pixel: &mut [u8; 4], (add, kept): (u32, u32)) {
    const HALF: u32 = 0x00ff_00ff;
    let under = u32::from_le_bytes(*pixel);
    let share = |v: u32| {
        let v = v * kept + 0x0080_0080;
        ((v + ((v >> 8) & HALF)) >> 8) & HALF
    };
    let mixed = add + (share(under & HALF) | share((under >> 8) & HALF) << 8);
    *pixel = mixed.to_le_bytes();
}

/// The same on a whole run, written so that the processor takes many bytes at once.
#[inline(always)]
fn over_all(run: &mut [[u8; 4]], shade: (u32, u32)) {
    let Ok(whole) = <&mut [[u8; 4]; RUN]>::try_from(&mut *run) else {
        return run.iter_mut().for_each(|p| over(p, shade));
    };
    let (add, kept) = (shade.0.to_le_bytes(), shade.1 as u16);
    for four in whole.as_chunks_mut::<4>().0 {
        let bytes = four.as_flattened_mut();
        for (i, v) in bytes.iter_mut().enumerate() {
            let under = u16::from(*v) * kept + 128;
            *v = (((under + (under >> 8)) >> 8) as u8).wrapping_add(add[i % 4]);
        }
    }
}

/// Lays a picture over another. Most of a layer is empty, and is passed over.
pub fn lay(onto: &mut [u8], from: &[u8], opacity: f32) {
    let share = (opacity.clamp(0.0, 1.0) * 255.0).round() as u16;
    let part = |v: u8| {
        let v = u16::from(v) * share + 128;
        ((v + (v >> 8)) >> 8) as u8
    };
    let (onto, from) = (onto.as_chunks_mut::<64>(), from.as_chunks::<64>());
    let mix = |onto: &mut [u8], from: &[u8]| {
        for (p, q) in onto.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<4>().0) {
            let add = q.map(part);
            let kept = u16::from(255 - add[3]);
            for (v, add) in p.iter_mut().zip(add) {
                let under = u16::from(*v) * kept + 128;
                *v = (((under + (under >> 8)) >> 8) as u8).wrapping_add(add);
            }
        }
    };
    for (onto, from) in onto.0.iter_mut().zip(from.0) {
        if *from != [0; 64] {
            mix(onto, from);
        }
    }
    mix(onto.1, from.1);
}

/// The mask of a band, used again for every shape.
pub struct Mask {
    /// Words on a line.
    words: usize,
    width: usize,
    /// The first line of the band, and how many it has.
    top: i32,
    lines: i32,
    bits: Vec<u64>,
    /// The words that have bits on any line of each row, one bit for each.
    used: Vec<u64>,
    /// The two sides of an outline on each line.
    sides: Vec<(f32, f32)>,
    crossings: Vec<Vec<(i32, i32)>>,
}

impl Mask {
    pub fn new(width: usize, top: usize, rows: usize) -> Self {
        let (words, lines) = (width.div_ceil(RUN), rows * LINES);
        Self {
            words,
            width,
            top: (top * LINES) as i32,
            lines: lines as i32,
            bits: vec![0; words * lines],
            used: vec![0; words.div_ceil(64) * rows],
            sides: vec![(f32::INFINITY, f32::NEG_INFINITY); lines],
            crossings: Vec::new(),
        }
    }

    /// Fills these outlines as one shape and puts its ink on the band.
    pub fn paint(&mut self, pool: &Pool, outlines: &[Outline], ink: &Ink, band: &mut [u8]) {
        let mut touched = (self.lines, 0);
        // Outlines that turn both ways cut holes in each other, and need counting.
        let mut ways = (false, false);
        for o in outlines {
            ways.0 |= o.area > 0.0;
            ways.1 |= o.area < 0.0;
        }
        let merges = !(ways.0 && ways.1) && outlines.iter().all(|o| o.simple);
        for o in outlines {
            // The lines whose middle is within the outline.
            let first = (line(o.top) - self.top).max(0);
            let last = (line(o.bottom) - self.top).min(self.lines);
            if first >= last {
                continue;
            }
            touched = (touched.0.min(first), touched.1.max(last));
            let points = &pool.points[o.from..o.to];
            if merges {
                self.merge(points, first as usize..last as usize);
            } else {
                self.count(points);
            }
        }
        if touched.0 >= touched.1 {
            return;
        }
        if !merges {
            self.settle(touched.0 as usize..touched.1 as usize);
        }
        let rows = touched.0 as usize / LINES..(touched.1 as usize).div_ceil(LINES);
        for row in rows {
            self.ink(row, ink, band);
        }
    }

    /// Calls `each` with every line that a side crosses, and where.
    #[inline(always)]
    fn cross(top: i32, lines: i32, a: Point, b: Point, mut each: impl FnMut(usize, f32)) {
        let (up, down) = if a.y < b.y { (a, b) } else { (b, a) };
        let first = (line(up.y) - top).max(0);
        let last = (line(down.y) - top).min(lines);
        if first >= last {
            return;
        }
        let slope = (down.x - up.x) / (down.y - up.y);
        for i in first..last {
            each(i as usize, up.x + ((i + top) as f32 + 0.5 - up.y) * slope);
        }
    }

    /// An outline crossed twice: each line has one run, between the two.
    fn merge(&mut self, points: &[Point], range: std::ops::Range<usize>) {
        let Some(&(mut before)) = points.last() else {
            return;
        };
        let sides = &mut self.sides;
        for &p in points {
            Self::cross(self.top, self.lines, before, p, |i, x| {
                let side = &mut sides[i];
                side.0 = if x < side.0 { x } else { side.0 };
                side.1 = if x > side.1 { x } else { side.1 };
            });
            before = p;
        }
        for i in range {
            let (from, to) =
                std::mem::replace(&mut self.sides[i], (f32::INFINITY, f32::NEG_INFINITY));
            if from < to {
                self.set(i, line(from), line(to));
            }
        }
    }

    /// Notes where any outline crosses each line, and which way.
    fn count(&mut self, points: &[Point]) {
        let Some(&(mut before)) = points.last() else {
            return;
        };
        self.crossings.resize_with(self.lines as usize, Vec::new);
        let crossings = &mut self.crossings;
        for &p in points {
            let way = if before.y < p.y { 1 } else { -1 };
            Self::cross(self.top, self.lines, before, p, |i, x| {
                crossings[i].push((line(x), way));
            });
            before = p;
        }
    }

    /// Fills wherever the outlines go around at least once.
    fn settle(&mut self, range: std::ops::Range<usize>) {
        for i in range {
            let mut row = std::mem::take(&mut self.crossings[i]);
            row.sort_unstable_by_key(|c| c.0);
            let (mut around, mut from) = (0, 0);
            for &(x, way) in &row {
                if around == 0 {
                    from = x;
                }
                around += way;
                if around == 0 {
                    self.set(i, from, x);
                }
            }
            row.clear();
            self.crossings[i] = row;
        }
    }

    #[inline(always)]
    fn set(&mut self, i: usize, from: i32, to: i32) {
        let end = (self.width * LINES) as i32;
        let (from, to) = (from.clamp(0, end) as usize, to.clamp(0, end) as usize);
        if from >= to {
            return;
        }
        let (a, b) = (from / 64, (to - 1) / 64);
        let used = &mut self.used[i / LINES * self.words.div_ceil(64)..];
        if a / 64 == b / 64 {
            used[a / 64] |= (!0 << (a % 64)) & (!0 >> (63 - b % 64));
        } else {
            (a..=b).for_each(|w| used[w / 64] |= 1 << (w % 64));
        }
        let bits = &mut self.bits[i * self.words..][..self.words];
        let (head, tail) = (!0 << (from % 64), !0 >> (63 - (to - 1) % 64));
        if a == b {
            bits[a] |= head & tail;
        } else {
            bits[a] |= head;
            bits[a + 1..b].fill(!0);
            bits[b] |= tail;
        }
    }

    /// Inks a row of pixels and leaves its lines empty.
    fn ink(&mut self, row: usize, ink: &Ink, band: &mut [u8]) {
        let first = row * LINES;
        let (pixels, _) = band.as_chunks_mut::<4>();
        let pixels = &mut pixels[row * self.width..][..self.width];
        let y = (row + self.top as usize / LINES) as f32 + 0.5;
        let (a, rest) =
            self.bits[first * self.words..][..LINES * self.words].split_at_mut(self.words);
        let (b, rest) = rest.split_at_mut(self.words);
        let (c, d) = rest.split_at_mut(self.words);
        let marks = self.words.div_ceil(64);
        for (group, used) in self.used[row * marks..][..marks].iter_mut().enumerate() {
            let mut used = std::mem::take(used);
            while used != 0 {
                let w = group * 64 + used.trailing_zeros() as usize;
                used &= used - 1;
                let lines = [&mut a[w], &mut b[w], &mut c[w], &mut d[w]].map(std::mem::take);
                let from = w * RUN;
                let run = &mut pixels[from..(from + RUN).min(self.width)];
                let full = lines == [!0; LINES];
                match ink {
                    Ink::Flat(shades) if full => {
                        let shade = shades[16];
                        if shade.1 == 0 {
                            run.fill(shade.0.to_le_bytes());
                        } else {
                            over_all(run, shade);
                        }
                    }
                    Ink::Flat(shades) => {
                        let counts = counts(lines);
                        each(lines, |i| {
                            if let Some(p) = run.get_mut(i) {
                                over(p, shades[usize::from(counts[i % RUN])]);
                            }
                        });
                    }
                    Ink::Fading { colour, erases, slope } => {
                        let counts = counts(lines);
                        each(lines, |i| {
                            let Some(p) = run.get_mut(i) else { return };
                            let x = (from + i) as f32 + 0.5;
                            let t = slope.at[0] * x + slope.at[1] * y + slope.at[2];
                            let alpha = slope.start + (slope.end - slope.start) * t.clamp(0.0, 1.0);
                            let share = f32::from(counts[i % RUN]) / 16.0;
                            over(p, one(*colour, alpha * share, *erases));
                        });
                    }
                }
            }
        }
    }
}

/// Goes through the pixels that have a bit on any of the lines.
#[inline(always)]
fn each(lines: [u64; LINES], mut work: impl FnMut(usize)) {
    let mut left = lines[0] | lines[1] | lines[2] | lines[3];
    while left != 0 {
        let i = left.trailing_zeros() as usize / LINES;
        left &= !(0xf << (i * LINES));
        work(i);
    }
}

/// The first line, or bit, whose middle is not before this.
#[inline(always)]
fn line(v: f32) -> i32 {
    // Rounding up by hand: not every processor does it in one go.
    let v = (v - 0.5).clamp(-1e8, 1e8);
    let down = v as i32;
    down + i32::from(v > down as f32)
}

/// How many bits each of 16 pixels has on four lines.
#[inline(always)]
fn counts(lines: [u64; LINES]) -> [u8; RUN] {
    const LOW: u64 = 0x0f0f_0f0f_0f0f_0f0f;
    let (mut even, mut odd) = (0, 0);
    for v in lines {
        let v = v - ((v >> 1) & 0x5555_5555_5555_5555);
        let v = (v & 0x3333_3333_3333_3333) + ((v >> 2) & 0x3333_3333_3333_3333);
        even += v & LOW;
        odd += (v >> 4) & LOW;
    }
    let (even, odd) = (even.to_le_bytes(), odd.to_le_bytes());
    std::array::from_fn(|i| if i % 2 == 0 { even[i / 2] } else { odd[i / 2] })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: usize = 40;

    /// How much of each pixel is covered, from 0 to 255.
    fn cover(contours: &[Contour], line: Option<f32>) -> Vec<u8> {
        let side = SIDE as f32;
        let fit = Fit { origin: pt(0.0, 0.0), scale: FINE, width: side, height: side };
        let mut pool = Pool::default();
        for c in contours {
            match line {
                Some(width) => pool.stroke(c, width * FINE, &fit),
                None => pool.fill(c, &fit),
            }
        }
        let mut band = vec![0; SIDE * SIDE * 4];
        let ink = Ink::flat([0.0; 3], 1.0, false);
        Mask::new(SIDE, 0, SIDE).paint(&pool, &pool.outlines, &ink, &mut band);
        band.chunks(4).map(|p| p[3]).collect()
    }

    fn square(from: f32, to: f32, turned: bool) -> Contour {
        let mut points = vec![pt(from, from), pt(to, from), pt(to, to), pt(from, to)];
        if turned {
            points.reverse();
        }
        Contour { points, smooth: false, closed: true }
    }

    fn sum(cover: &[u8]) -> f32 {
        cover.iter().map(|v| f32::from(*v) / 255.0).sum()
    }

    #[test]
    fn a_shape_covers_its_surface() {
        assert_eq!(sum(&cover(&[square(4.0, 14.0, false)], None)), 100.0);
        assert!((sum(&cover(&[square(4.25, 14.75, true)], None)) - 110.25).abs() < 0.5);
        // Outlines that turn alike merge, the others cut holes.
        let two = |turned| [square(4.0, 24.0, false), square(8.0, 18.0, turned)];
        assert_eq!(sum(&cover(&two(false), None)), 400.0);
        assert_eq!(sum(&cover(&two(true), None)), 300.0);
        // Out of the picture, or endless.
        assert_eq!(sum(&cover(&[square(-90.0, -50.0, false)], None)), 0.0);
        assert_eq!(sum(&cover(&[square(-1e9, 1e9, false)], None)), 1600.0);
        assert_eq!(sum(&cover(&[square(f32::NAN, f32::INFINITY, false)], None)), 0.0);
    }

    #[test]
    fn a_line_is_as_wide_as_it_should_be_everywhere() {
        let ring: Vec<Point> =
            (0..40).map(|i| pt(20.0, 20.0).polar(i as f32 * 0.157, 12.0)).collect();
        for smooth in [false, true] {
            let ring = Contour { points: ring.clone(), smooth, closed: true };
            let cover = cover(&[ring], Some(4.0));
            for y in 0..SIDE {
                for x in 0..SIDE {
                    let off = pt(20.0, 20.0).distance(pt(x as f32 + 0.5, y as f32 + 0.5)) - 12.0;
                    let here = cover[y * SIDE + x];
                    assert!(off.abs() > 1.2 || here == 255, "a gap at {x}, {y}");
                    assert!(off.abs() < 2.8 || here == 0, "ink out of the line at {x}, {y}");
                }
            }
        }
        // Round at both ends.
        let line =
            Contour { points: vec![pt(10.0, 20.0), pt(30.0, 20.0)], smooth: false, closed: false };
        let round = 80.0 + std::f32::consts::PI * 4.0;
        assert!((sum(&cover(&[line], Some(4.0))) - round).abs() < 1.0);
    }
}
