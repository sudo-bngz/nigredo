//! Finds the outline of the space around a point, as wide as its colour goes.

use crate::geometry::{Point, Station, pt, simplify};

/// How far a colour can be from the first one, for each of its three parts. The soft
/// edges of the lines are further.
const NEAR: i16 = 40;
/// Holes that are smaller than this are only dust, in pixels.
const DUST: f32 = 6.0;

/// The outline of what has the colour of the pixel at `from`, in pixels. It goes a
/// little under the edges. The holes are part of the same line, which goes to each of
/// them and comes back the same way: it turns the other way round them, so that they
/// stay empty.
pub fn outline(pixels: &[u8], [width, height]: [usize; 2], from: [usize; 2]) -> Vec<Point> {
    if from[0] >= width || from[1] >= height || pixels.len() < width * height * 4 {
        return Vec::new();
    }
    // The soft edge of a line is up to two pixels wide.
    let mask = grown(&grown(&spread(pixels, width, height, from), width), width);
    let mut loops = loops(&mask, width, height);
    loops.sort_by(|a, b| area(b).total_cmp(&area(a)));
    let mut loops = loops.into_iter().filter(|l| area(l).abs() >= DUST).map(|l| fewer(&l));
    let Some(mut out) = loops.next() else {
        return Vec::new();
    };
    let gate = out[0];
    for hole in loops {
        out.extend(hole);
        out.push(gate);
    }
    out
}

/// The pixels that are reached.
fn spread(pixels: &[u8], width: usize, height: usize, from: [usize; 2]) -> Vec<bool> {
    let at = |i: usize| [0, 1, 2].map(|k| i16::from(pixels[i * 4 + k]));
    let first = from[1] * width + from[0];
    let colour = at(first);
    let same = |i: usize| at(i).iter().zip(colour).all(|(a, b)| (a - b).abs() <= NEAR);
    let mut mask = vec![false; width * height];
    mask[first] = true;
    let mut ahead = vec![first];
    while let Some(i) = ahead.pop() {
        let (x, y) = (i % width, i / width);
        let beside = [
            (x > 0).then(|| i - 1),
            (x + 1 < width).then_some(i + 1),
            (y > 0).then(|| i.wrapping_sub(width)),
            (y + 1 < height).then_some(i + width),
        ];
        for next in beside.into_iter().flatten() {
            if !mask[next] && same(next) {
                mask[next] = true;
                ahead.push(next);
            }
        }
    }
    mask
}

/// One pixel more on each side.
fn grown(mask: &[bool], width: usize) -> Vec<bool> {
    let set = |i: Option<usize>| i.and_then(|i| mask.get(i)).copied().unwrap_or(false);
    (0..mask.len())
        .map(|i| {
            let x = i % width;
            mask[i]
                || (x > 0 && mask[i - 1])
                || (x + 1 < width && mask[i + 1])
                || set(i.checked_sub(width))
                || set(Some(i + width))
        })
        .collect()
}

/// The lines between what is in and what is out, with the inside on their right.
fn loops(mask: &[bool], width: usize, height: usize) -> Vec<Vec<Point>> {
    /// Right, down, left, up.
    const WAYS: [(isize, isize); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    let wide = width + 1;
    let mut leaves = vec![0_u8; wide * (height + 1)];
    let set = |x: isize, y: isize| {
        x >= 0
            && y >= 0
            && (x as usize) < width
            && (y as usize) < height
            && mask[y as usize * width + x as usize]
    };
    for y in 0..height {
        for x in 0..width {
            if !mask[y * width + x] {
                continue;
            }
            let (a, b) = (x as isize, y as isize);
            for (out, corner, way) in [
                (!set(a, b - 1), y * wide + x, 0),
                (!set(a + 1, b), y * wide + x + 1, 1),
                (!set(a, b + 1), (y + 1) * wide + x + 1, 2),
                (!set(a - 1, b), (y + 1) * wide + x, 3),
            ] {
                if out {
                    leaves[corner] |= 1 << way;
                }
            }
        }
    }
    let mut out = Vec::new();
    for start in 0..leaves.len() {
        while leaves[start] != 0 {
            let mut way = leaves[start].trailing_zeros() as usize;
            let (mut corner, mut points) = (start, Vec::new());
            // Two pixels that only touch by a corner stay apart: it turns right first.
            while leaves[corner] & (1 << way) != 0 {
                leaves[corner] &= !(1 << way);
                let (dx, dy) = WAYS[way];
                let (x, y) = ((corner % wide) as f32, (corner / wide) as f32);
                // The middle of each side makes slopes of the stairs.
                points.push(pt(x + dx as f32 / 2.0, y + dy as f32 / 2.0));
                corner = corner.wrapping_add_signed(dx + dy * wide as isize);
                let turns = [1, 0, 3].map(|t| (way + t) % 4);
                match turns.into_iter().find(|w| leaves[corner] & (1 << w) != 0) {
                    Some(next) => way = next,
                    None => break,
                }
            }
            out.push(points);
        }
    }
    out
}

/// Twice nothing for a line, more than nothing when it turns with the clock.
fn area(points: &[Point]) -> f32 {
    let next = points.iter().cycle().skip(1);
    points.iter().zip(next).map(|(a, b)| a.x * b.y - b.x * a.y).sum::<f32>() / 2.0
}

/// The same line with the points that matter, closed.
fn fewer(points: &[Point]) -> Vec<Point> {
    let closed = points.iter().chain(points.first());
    let trail: Vec<Station> = closed.map(|at| Station { at: *at, ..Station::default() }).collect();
    simplify(&trail, 0.0, 0.6).into_iter().map(|s| s.at).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// White where there is a dot, black elsewhere.
    fn sheet(rows: &[&str]) -> (Vec<u8>, [usize; 2]) {
        let pixel = |c: char| if c == '.' { [255; 4] } else { [0, 0, 0, 255] };
        let pixels = rows.iter().flat_map(|r| r.chars().flat_map(pixel)).collect();
        (pixels, [rows[0].len(), rows.len()])
    }

    /// Whether a point is in it, by how many times the line turns round it.
    fn inside(line: &[Point], x: f32, y: f32) -> bool {
        let next = line.iter().cycle().skip(1);
        let turns: i32 = (line.iter().zip(next))
            .map(|(a, b)| {
                let side = (b.x - a.x) * (y - a.y) - (x - a.x) * (b.y - a.y);
                match (a.y <= y, b.y <= y) {
                    (true, false) if side > 0.0 => 1,
                    (false, true) if side < 0.0 => -1,
                    _ => 0,
                }
            })
            .sum();
        turns != 0
    }

    #[test]
    fn it_fills_a_room_and_not_the_next() {
        let (pixels, size) = sheet(&[
            "............",
            "............",
            "...#########",
            "...#..##...#",
            "...#..##...#",
            "...#########",
            "............",
            "............",
        ]);
        let line = outline(&pixels, size, [4, 4]);
        assert!(inside(&line, 5.0, 5.0));
        assert!(!inside(&line, 9.5, 5.0) && !inside(&line, 5.0, 0.5));
    }

    #[test]
    fn what_is_in_the_way_stays() {
        let rows = ["....................."; 5];
        let mut all: Vec<String> = rows.iter().map(|r| (*r).to_string()).collect();
        // Two islands, too big to be dust.
        all.extend(vec!["..#######...#######..".to_owned(); 8]);
        all.extend(rows.iter().map(|r| (*r).to_string()));
        let (pixels, size) = sheet(&all.iter().map(String::as_str).collect::<Vec<_>>());
        let line = outline(&pixels, size, [0, 0]);
        assert!(inside(&line, 1.0, 1.0) && inside(&line, 10.5, 9.0) && inside(&line, 20.5, 17.0));
        assert!(!inside(&line, 5.5, 9.0) && !inside(&line, 15.5, 9.0));
    }

    #[test]
    fn it_stays_on_the_sheet() {
        let (pixels, size) = sheet(&["...", "...", "..."]);
        assert_eq!(outline(&pixels, size, [3, 0]), vec![]);
        let line = outline(&pixels, size, [1, 1]);
        assert!(line.iter().all(|p| (0.0..=3.0).contains(&p.x) && (0.0..=3.0).contains(&p.y)));
        assert!(inside(&line, 1.5, 1.5) && line.len() < 12);
    }
}
