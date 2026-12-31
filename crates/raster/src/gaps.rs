//! The Magic Wand's Close gaps (FireCraft's own; see docs/behavior/magic-wand.md): a region that runs
//! out through narrow openings is cut off at them.
//!
//! Each pixel's distance to the region's edge says how wide the region is there. Its wide parts are
//! rooms, and two of them are kept apart if the way between them is no wider than the gap and they are
//! clearly wider than it: a shape that only narrows somewhere stays whole. The rest goes to the room
//! it is reached from by the widest way. So two rooms meet where the opening between them is
//! narrowest, and a corner, which leads nowhere else, belongs to its room right into the tip.

// Pixel and geometry math: indices come from image sizes and loop bounds, which
// clippy::indexing_slicing can't see, so it would flag nearly every line.
#![allow(clippy::indexing_slicing)]

use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// A pixel to go on from: the widest places first, equally wide ones in the order they were reached,
/// so that two rooms meet halfway along an even passage. (Width as the bits of the distance, which
/// order as positive floats do.)
type Next = (u32, Reverse<u32>, usize);

struct Plane {
    w: usize,
    len: usize,
}

impl Plane {
    /// The pixels beside `i`, without those past the picture's edges.
    fn beside(&self, i: usize) -> impl Iterator<Item = usize> {
        let (w, len, x) = (self.w, self.len, i % self.w);
        let sides = [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (i >= w, i.wrapping_sub(w)), (i + w < len, i + w)];
        sides.into_iter().filter(|s| s.0).map(|s| s.1)
    }

    fn on_edge(&self, i: usize) -> bool {
        self.beside(i).count() < 4
    }
}

/// How wide it is, in pixels from wall to wall, where the nearest wall is `far` away.
fn width(far: f32) -> f32 {
    2.0 * far - 1.0
}

/// Narrower than this (in pixels) is a dent in a wall, not a room.
const ROOM: f32 = 5.0;

struct Room {
    /// The room it was joined to, or itself.
    of: usize,
    /// Its widest place, and the distance to the wall there.
    middle: usize,
    far: f32,
    /// It has pixels wider than the gap.
    wide: bool,
    /// What lies beyond the picture's edges belongs to it.
    outside: bool,
}

struct Rooms(Vec<Room>);

impl Rooms {
    fn add(&mut self, middle: usize, far: f32, wide: bool, outside: bool) -> usize {
        let of = self.0.len();
        self.0.push(Room { of, middle, far, wide, outside });
        of
    }

    fn root(&mut self, mut r: usize) -> usize {
        while self.0[r].of != r {
            let up = self.0[self.0[r].of].of;
            self.0[r].of = up;
            r = up;
        }
        r
    }

    /// Two rooms (roots) meet where the wall is `far` away, no wider than the gap: whether they
    /// stay apart. From outside a shape is told by being only a little wider than its opening;
    /// within one, a part has to be twice as wide as the way to it.
    fn apart(&self, a: usize, b: usize, far: f32) -> bool {
        let (a, b) = (&self.0[a], &self.0[b]);
        let (inner, times) = if a.outside {
            (b.far, 1.2)
        } else if b.outside {
            (a.far, 1.2)
        } else {
            (a.far.min(b.far), 2.0)
        };
        width(inner) >= (times * width(far)).max(ROOM)
    }

    fn join(&mut self, a: usize, b: usize) -> usize {
        let (to, from) = if self.0[a].far >= self.0[b].far { (a, b) } else { (b, a) };
        self.0[to].wide |= self.0[from].wide;
        self.0[to].outside |= self.0[from].outside;
        self.0[from].of = to;
        to
    }
}

/// Keep of the connected `region` (`w` pixels wide) what is on `seed`'s side of the openings up to
/// `gap` pixels wide.
pub(crate) fn close_gaps(region: &mut [bool], w: u32, h: u32, seed: usize, gap: u32) {
    let plane = Plane { w: w as usize, len: region.len() };
    if gap == 0 || !region.get(seed).copied().unwrap_or(false) || plane.len != w as usize * h as usize {
        return;
    }
    let walls: Vec<bool> = region.iter().map(|r| !r).collect();
    if !walls.contains(&true) {
        return;
    }
    let far = crate::effects::distance_to_pub(&walls, w, h);
    // Once with the picture's edges leading outside, so that an opening near them is told from the
    // shape it leads into; and once as if there were nothing beyond them, for shapes they cut off,
    // which would be connected around the outside.
    for outside in [true, false] {
        let kept = room_of(&plane, region, &far, seed, gap, outside);
        for (r, k) in region.iter_mut().zip(kept) {
            *r &= k;
        }
    }
}

/// The part of `region` that belongs to `seed`'s room.
fn room_of(plane: &Plane, region: &[bool], far: &[f32], seed: usize, gap: u32, outside: bool) -> Vec<bool> {
    const NONE: usize = usize::MAX;
    // In the middle of an opening `gap` pixels wide the next wall is this far, or half a pixel less
    // (an even width can't be told from the odd one below it: 10 pixels are closed by 9 too).
    let narrow = (gap as f32 + 1.0) / 2.0;
    let mut rooms = Rooms(Vec::new());
    let out = outside.then(|| rooms.add(NONE, f32::INFINITY, true, true));

    // The parts wider than the gap.
    let mut room = vec![NONE; plane.len];
    let mut todo = Vec::new();
    for i in 0..plane.len {
        if !region[i] || room[i] != NONE || far[i] <= narrow {
            continue;
        }
        let r = rooms.add(i, far[i], true, false);
        let mut edge = false;
        room[i] = r;
        todo.push(i);
        while let Some(at) = todo.pop() {
            edge |= plane.on_edge(at);
            if far[at] > rooms.0[r].far {
                (rooms.0[r].middle, rooms.0[r].far) = (at, far[at]);
            }
            for n in plane.beside(at) {
                if region[n] && room[n] == NONE && far[n] > narrow {
                    room[n] = r;
                    todo.push(n);
                }
            }
        }
        if let Some(out) = out.filter(|_| edge) {
            let (a, b) = (rooms.root(out), rooms.root(r));
            rooms.join(a, b);
        }
    }

    // Which of them, and of the narrower ones, stay apart: from the widest place down, where they
    // meet.
    let wide = room.clone();
    let mut rest: Vec<usize> = (0..plane.len).filter(|&i| region[i] && room[i] == NONE).collect();
    rest.sort_by(|&a, &b| far[b].total_cmp(&far[a]));
    for &i in &rest {
        let edge = out.filter(|_| plane.on_edge(i));
        let mut here = NONE;
        for n in plane.beside(i).map(|n| room[n]).chain(edge) {
            if n == NONE {
                continue;
            }
            let n = rooms.root(n);
            here = if here == NONE || here == n {
                n
            } else if rooms.apart(here, n, far[i]) {
                here
            } else {
                rooms.join(here, n)
            };
        }
        room[i] = if here == NONE { rooms.add(i, far[i], false, false) } else { here };
    }

    // The narrower parts again, from the rooms outward, so that each gets what is nearer to it by the
    // widest way.
    let mut room: Vec<usize> = wide.iter().map(|&r| if r == NONE { NONE } else { rooms.root(r) }).collect();
    for r in 0..rooms.0.len() {
        if rooms.0[r].of == r && !rooms.0[r].wide {
            room[rooms.0[r].middle] = r;
        }
    }
    let out = out.map(|o| rooms.root(o));
    if let Some(out) = out {
        for &i in &rest {
            if room[i] == NONE && plane.on_edge(i) {
                room[i] = out;
            }
        }
    }
    let mut order = 0;
    let mut next: BinaryHeap<Next> = BinaryHeap::new();
    let mut reach = |next: &mut BinaryHeap<Next>, i: usize| {
        next.push((far[i].to_bits(), Reverse(order), i));
        order += 1;
    };
    for i in 0..plane.len {
        if room[i] != NONE && plane.beside(i).any(|n| region[n] && room[n] == NONE) {
            reach(&mut next, i);
        }
    }
    while let Some((_, _, i)) = next.pop() {
        for n in plane.beside(i) {
            if region[n] && room[n] == NONE {
                room[n] = room[i];
                reach(&mut next, n);
            }
        }
    }
    // (The pixels along the edge belong to what lies beyond it; a shape that reaches them has them.)
    let here = if room[seed] == NONE { return region.to_vec() } else { room[seed] };
    let has = |i: usize| room[i] == here || out == Some(room[i]) && plane.on_edge(i) && plane.beside(i).any(|n| room[n] == here && !plane.on_edge(n));
    (0..plane.len).map(has).collect()
}

#[cfg(test)]
mod tests {
    use super::close_gaps;

    /// `#` is a wall, `s` where it's clicked; the result has `+` for what is kept.
    fn closed(picture: &[&str], gap: u32) -> Vec<String> {
        let (w, h) = (picture[0].len(), picture.len());
        let cells: Vec<u8> = picture.concat().into_bytes();
        let seed = cells.iter().position(|&c| c == b's').unwrap();
        let mut region: Vec<bool> = cells.iter().map(|&c| c != b'#').collect();
        close_gaps(&mut region, w as u32, h as u32, seed, gap);
        let show = |(i, &c): (usize, &u8)| if region[i] { '+' } else if c == b's' { '.' } else { c as char };
        let shown: Vec<char> = cells.iter().enumerate().map(show).collect();
        shown.chunks(w).map(|r| r.iter().collect()).collect()
    }

    const ROOM: [&str; 11] = [
        ".....................",
        ".....................",
        "..#############......",
        "..#...........#......",
        "..#...........#......",
        "..#..................",
        "..#..................",
        "..#..................",
        "..#.s.........#......",
        "..#############......",
        ".....................",
    ];

    fn room() -> Vec<&'static str> {
        ROOM.to_vec()
    }

    #[test]
    fn an_opening_up_to_the_gap_is_closed() {
        // Three pixels wide: 2 leaves it open.
        let all = closed(&room(), 2);
        assert!(all.iter().all(|r| !r.contains('.')), "{all:#?}");
        let inside = closed(&room(), 3);
        for (y, r) in inside.iter().enumerate() {
            let walled = [3, 4, 8].contains(&y);
            assert!(!r[..2].contains('+') && !r[16..].contains('+'), "{inside:#?}");
            if walled {
                assert_eq!(&r[3..14], "+++++++++++", "into the corners: {inside:#?}");
            }
        }
        assert_eq!(&inside[5][3..13], "++++++++++");
    }

    /// The room with much around it, clicked in or outside it.
    fn in_a_field(inside: bool) -> Vec<String> {
        let mut rows: Vec<String> = (0..60).map(|_| ".".repeat(80)).collect();
        for (to, from) in rows.iter_mut().skip(20).zip(ROOM) {
            *to = format!("{:.<80}", if inside { from.to_owned() } else { from.replace('s', ".") });
        }
        if !inside {
            rows[0].replace_range(..1, "s");
        }
        rows
    }

    /// The room is only 6 pixels high: with a gap wider than that it is still one.
    #[test]
    fn a_room_smaller_than_the_gap_stays_closed() {
        let closed = |inside, gap| closed(&in_a_field(inside).iter().map(String::as_str).collect::<Vec<_>>(), gap);
        for gap in [3, 5, 7, 12, 20, 200] {
            let r = closed(true, gap);
            assert_eq!(&r[28][3..14], "+++++++++++", "{gap}");
            assert!(!r[0].contains('+') && !r[28][20..].contains('+'), "{gap}");
        }
        for gap in [3, 12] {
            let (inside, outside) = (closed(true, gap), closed(false, gap));
            assert!(inside.concat().bytes().zip(outside.concat().bytes()).all(|(i, o)| i == b'#' || (i == b'+') != (o == b'+')));
        }
    }

    /// What `inside` says of a `w` x `h` picture, clicked at `seed`: how many pixels are kept of all that
    /// `shape` says are the shape's, and how many others.
    fn kept(w: u32, h: u32, seed: (u32, u32), gap: u32, wall: impl Fn(u32, u32) -> bool, shape: impl Fn(u32, u32) -> bool) -> (usize, usize, usize) {
        let at = |i: usize| (i as u32 % w, i as u32 / w);
        let mut region: Vec<bool> = (0..(w * h) as usize).map(at).map(|(x, y)| !wall(x, y)).collect();
        let whole = (0..region.len()).filter(|&i| region[i] && shape(at(i).0, at(i).1)).count();
        close_gaps(&mut region, w, h, (seed.1 * w + seed.0) as usize, gap);
        let of = |yes: bool| (0..region.len()).filter(|&i| region[i] && shape(at(i).0, at(i).1) == yes).count();
        (whole, of(true), of(false))
    }

    /// A shape 40 wide that narrows to 28 and widens again to 32, with an opening of 11 to the outside: it
    /// stays whole with any gap, also about as wide as the narrow part (reported by the user, 2026-12-31).
    #[test]
    fn a_shape_that_only_narrows_stays_whole() {
        let half = |x: u32| match x {
            20..=79 => 20,
            80..=99 => 14,
            100..=130 => 16,
            _ => 0,
        };
        let shape = |x: u32, y: u32| y.abs_diff(50) < half(x);
        let wall = |x: u32, y: u32| {
            let near = (x.saturating_sub(1)..=x + 1).any(|x| (y.saturating_sub(1)..=y + 1).any(|y| shape(x, y)));
            near && !shape(x, y) && !((40..51).contains(&x) && y < 50)
        };
        for gap in 11..60 {
            for seed in [(50, 50), (90, 50), (125, 40)] {
                let (whole, inside, beyond) = kept(160, 100, seed, gap, wall, shape);
                assert!(inside == whole && beyond <= 11, "gap {gap} from {seed:?}: {inside} of {whole}, {beyond} beyond");
            }
        }
    }

    /// A frame with an opening of 11 at the top, only 4 pixels from the picture's edge: cut off at the
    /// opening, not up to the edge.
    #[test]
    fn an_opening_near_the_edge() {
        let shape = |x: u32, y: u32| (10..90).contains(&x) && (5..60).contains(&y);
        let wall = |x: u32, y: u32| (9..91).contains(&x) && (4..61).contains(&y) && !shape(x, y) && !((40..51).contains(&x) && y == 4);
        for gap in [11, 15, 30, 80] {
            let (whole, inside, beyond) = kept(100, 100, (50, 30), gap, wall, shape);
            assert!(inside == whole && beyond <= 11, "{gap}: {inside} of {whole}, {beyond} beyond");
        }
    }

    /// A line across the picture with an opening: each side is a shape the picture's edges cut off.
    #[test]
    fn a_shape_cut_off_by_the_edges() {
        let wall = |x: u32, y: u32| y == 40 && !(50..59).contains(&x);
        for gap in [9, 20, 35] {
            let (whole, inside, beyond) = kept(120, 100, (30, 20), gap, wall, |_, y| y < 40);
            assert!(inside == whole && beyond <= 9, "{gap}: {inside} of {whole}, {beyond} beyond");
        }
    }

    #[test]
    fn nothing_to_close() {
        // No gap, no walls, and nowhere as wide as the gap: as it was.
        for (picture, gap) in [(room(), 0), (vec!["s....", "....."], 3), (vec!["#####", "#s..#", "#####"], 9)] {
            let kept = closed(&picture, gap);
            assert!(kept.iter().all(|r| !r.contains('.')), "{kept:#?}");
        }
    }
}
