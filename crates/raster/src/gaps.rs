//! The Magic Wand's Close gaps (FireCraft's own; see docs/behavior/magic-wand.md): a region that runs
//! out through narrow openings is cut off at them.
//!
//! Each pixel's distance to the region's edge says how wide the region is there. The parts wider than
//! the gap are the rooms; what is narrower goes to the room it is reached from by the widest way. So
//! two rooms meet where the opening between them is narrowest, and a corner, which leads nowhere else,
//! belongs to its room right into the tip.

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
}

/// Keep of the connected `region` (`w` pixels wide) what is on `seed`'s side of the openings up to
/// `gap` pixels wide. The picture's edges are no walls: a room can reach them.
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
    // In the middle of an opening `gap` pixels wide the next wall is this far, or half a pixel less
    // (an even width can't be told from the odd one below it: 10 pixels are closed by 9 too).
    let narrow = (gap as f32 + 1.0) / 2.0;

    // The rooms, numbered from 1.
    let mut room = vec![0u32; plane.len];
    let mut rooms = 0;
    let mut todo = Vec::new();
    for i in 0..plane.len {
        if room[i] != 0 || far[i] <= narrow {
            continue;
        }
        rooms += 1;
        room[i] = rooms;
        todo.push(i);
        while let Some(at) = todo.pop() {
            for n in plane.beside(at) {
                if room[n] == 0 && far[n] > narrow {
                    room[n] = rooms;
                    todo.push(n);
                }
            }
        }
    }
    if rooms == 0 {
        // Nowhere wider than the gap.
        return;
    }
    if let Some(peak) = small_room(&plane, &far, seed, narrow) {
        rooms += 1;
        room[peak] = rooms;
    }

    // The rest, from the rooms outward.
    let mut order = 0;
    let mut next: BinaryHeap<Next> = BinaryHeap::new();
    let mut reach = |next: &mut BinaryHeap<Next>, i: usize| {
        next.push((far[i].to_bits(), Reverse(order), i));
        order += 1;
    };
    for i in 0..plane.len {
        if room[i] != 0 && plane.beside(i).any(|n| region[n] && room[n] == 0) {
            reach(&mut next, i);
        }
    }
    while let Some((_, _, i)) = next.pop() {
        for n in plane.beside(i) {
            if region[n] && room[n] == 0 {
                room[n] = room[i];
                reach(&mut next, n);
            }
        }
    }
    let here = room[seed];
    for (r, &of) in region.iter_mut().zip(&room) {
        *r = *r && of == here;
    }
}

/// The middle of the room `seed` is in, if it is one although no wider than the gap: clearly wider
/// than its widest way out. (A room elsewhere that small counts as a corner of the one it opens to.)
fn small_room(plane: &Plane, far: &[f32], seed: usize, narrow: f32) -> Option<usize> {
    // In pixels from wall to wall.
    let width = |far: f32| 2.0 * far - 1.0;
    // Out by the widest way, to where it's wider than the gap.
    let mut seen = std::collections::HashSet::from([seed]);
    let mut next: BinaryHeap<(u32, usize)> = BinaryHeap::from([(far[seed].to_bits(), seed)]);
    // The widest place so far, its middle, and the narrowest place since.
    let (mut widest, mut middle, mut opening) = (0.0, seed, f32::INFINITY);
    let mut room = None;
    while let Some((_, i)) = next.pop() {
        if far[i] > widest {
            // What came before was a room if it's half as wide again as the way here, and more than a
            // dent in a wall. The last one counts.
            if widest >= 2.0 && width(widest) >= 1.5 * width(opening) {
                room = Some(middle);
            }
            (widest, middle, opening) = (far[i], i, f32::INFINITY);
        }
        if far[i] > narrow {
            return room;
        }
        opening = opening.min(far[i]);
        for n in plane.beside(i) {
            if far[n] > 0.0 && seen.insert(n) {
                next.push((far[n].to_bits(), n));
            }
        }
    }
    None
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

    /// The room is only 6 pixels high: with a gap wider than that it is still one. From outside, it is
    /// then only a corner of the field.
    #[test]
    fn a_room_smaller_than_the_gap_stays_closed() {
        let closed = |inside, gap| closed(&in_a_field(inside).iter().map(String::as_str).collect::<Vec<_>>(), gap);
        for gap in [3, 5, 7, 12, 20] {
            let r = closed(true, gap);
            assert_eq!(&r[28][3..14], "+++++++++++", "{gap}");
            assert!(!r[0].contains('+') && !r[28][20..].contains('+'), "{gap}");
        }
        let (inside, outside) = (closed(true, 3), closed(false, 3));
        assert!(inside.concat().bytes().zip(outside.concat().bytes()).all(|(i, o)| i == b'#' || (i == b'+') != (o == b'+')));
        assert!(closed(false, 12).iter().all(|r| !r.contains('.')));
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
