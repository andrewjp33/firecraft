//! Content-Aware Fill: replaces an area with pixels that continue its surroundings.
//!
//! Fireworks has nothing like it. This is FireCraft's own design, from published ideas of texture
//! synthesis: a pixel is chosen by comparing its neighborhood with those of the picture's other
//! pixels (best-fit re-synthesis, as in Harrison's 2001 paper), the places its neighbors came from
//! (continued by one pixel) are tried first, a few random places after them, and the whole is
//! solved on a small copy of the picture first, then refined at each larger size. No other
//! program's code was consulted, and it deliberately isn't PatchMatch, which is patented. See
//! `docs/behavior/content-aware-fill.md`.
//!
//! Every filled pixel is a copy of one pixel of the surroundings, so grain and sharpness match;
//! only slight steps in color where the copied parts meet are evened out. The result depends only
//! on the picture, the area and the seed, not on the number of threads.

// Pixel math: indices come from image sizes and loop bounds, which clippy::indexing_slicing can't
// see, so it would flag nearly every line.
#![allow(clippy::indexing_slicing)]

use crate::image::{Rgba, RgbaImage};
use crate::mask::Mask;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContentFillOptions {
    /// Another seed gives another variation.
    pub seed: u64,
    /// Even out slight steps in color where the copied parts meet. Without it every pixel is an
    /// exact copy, so no new colors appear.
    pub even_out: bool,
    /// The part of the image that is the picture (left, top, right, bottom): what lies around it
    /// may be filled but isn't copied. `None`: all of it.
    pub picture: Option<(i64, i64, i64, i64)>,
}

impl Default for ContentFillOptions {
    fn default() -> Self {
        Self { seed: 0, even_out: true, picture: None }
    }
}

/// The pixels to copy lie at most this far around the area, or as far as its shorter side is long:
/// what lies near fits best. Only when that is less than what is to be filled, farther.
const NEAR: u32 = 100;
/// How many neighbors are compared.
const NEIGHBORS: usize = 32;
/// The room around a level's pixels, so that a neighbor's index never leaves the buffer.
const PAD: usize = 8;
/// Color difference at which a neighbor starts to count as "something else": beyond it the cost
/// grows ever more slowly, so that one odd pixel doesn't rule a place out.
const SOFT: f32 = 8.0;
/// How much more a pixel of the picture counts than one already filled in.
const ORIGINAL: u32 = 3;
/// Places looked at in one pass over the smallest level, shared among its pixels: enough to look
/// everywhere unless the area is large and there is too little around it to go smaller.
const LOOKS: usize = 3_000_000;
/// The most levels, each half the size of the one before.
const MAX_LEVELS: usize = 7;
/// Fewer pixels than this to copy from at a level: no use going smaller.
const MIN_SOURCES: usize = 200;
/// Pixels decided at the same time (from the same state) are split into this many turns a pass.
const TURNS: usize = 8;

/// A larger step in color than this at a join is taken for an edge of the picture and kept.
const JOIN: f32 = 24.0;
/// The most a pixel's color is changed to even out joins.
const MOST: f32 = 48.0;
/// Pixels gone over while evening out, all rounds together: what bounds its time.
const EVEN_WORK: usize = 40_000_000;

/// What a pixel of a level is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Outside the picture, or transparent where transparency is to be filled: not compared.
    Nothing,
    Source,
    Target,
    /// Filled before and staying as it is ([`GrowingFill`]): compared with, but never copied.
    Kept,
}

/// The picture around the area at one size, with [`PAD`] pixels of nothing around it.
struct Level {
    /// Pixels per row, padding included.
    stride: usize,
    /// Size without the padding.
    w: usize,
    h: usize,
    /// Straight colors, transparent ones all zero.
    px: Vec<[u8; 4]>,
    kind: Vec<Kind>,
    sources: Vec<u32>,
    targets: Vec<u32>,
    /// The kept pixels, and where each was copied from ([`UNSET`]: not at this level).
    kept: Vec<(u32, u32)>,
}

impl Level {
    fn new(w: usize, h: usize, at: impl Fn(usize, usize) -> ([u8; 4], Kind)) -> Self {
        let stride = w + 2 * PAD;
        let n = stride * (h + 2 * PAD);
        let mut l = Self {
            stride,
            w,
            h,
            px: vec![[0; 4]; n],
            kind: vec![Kind::Nothing; n],
            sources: Vec::new(),
            targets: Vec::new(),
            kept: Vec::new(),
        };
        for y in 0..h {
            for x in 0..w {
                let i = l.index(x, y);
                (l.px[i], l.kind[i]) = at(x, y);
                match l.kind[i] {
                    Kind::Source => l.sources.push(i as u32),
                    Kind::Target => l.targets.push(i as u32),
                    Kind::Kept => l.kept.push((i as u32, UNSET)),
                    Kind::Nothing => {}
                }
            }
        }
        l
    }

    fn index(&self, x: usize, y: usize) -> usize {
        (y + PAD) * self.stride + x + PAD
    }

    fn position(&self, i: usize) -> (usize, usize) {
        (i % self.stride - PAD, i / self.stride - PAD)
    }

    /// Half the size. A pixel is part of the area if any of the four it stands for is, and can be
    /// copied from if all four can.
    fn half(&self) -> Self {
        let mut half = Self::new(self.w.div_ceil(2), self.h.div_ceil(2), |x, y| {
            let mut sum = [0u32; 4];
            let mut sources = 0;
            let mut kept = false;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let i = self.index(2 * x + dx, 2 * y + dy);
                match self.kind[i] {
                    Kind::Target => return ([0; 4], Kind::Target),
                    Kind::Source | Kind::Kept => {
                        kept |= self.kind[i] == Kind::Kept;
                        sources += 1;
                        for (s, v) in sum.iter_mut().zip(self.px[i]) {
                            *s += u32::from(v);
                        }
                    }
                    Kind::Nothing => {}
                }
            }
            if sources < 4 {
                return ([0; 4], Kind::Nothing);
            }
            (sum.map(|s| ((s + 2) / 4) as u8), if kept { Kind::Kept } else { Kind::Source })
        });
        // A small pixel comes from where one of its four came from, if that can be copied from.
        let from: Vec<(usize, u32)> = self
            .kept
            .iter()
            .filter(|(_, from)| *from != UNSET)
            .map(|&(i, from)| {
                let ((x, y), (sx, sy)) = (self.position(i as usize), self.position(from as usize));
                (half.index(x / 2, y / 2), half.index(sx / 2, sy / 2) as u32)
            })
            .filter(|&(_, from)| half.kind[from as usize] == Kind::Source)
            .collect();
        for (i, from) in from {
            if let Ok(k) = half.kept.binary_search_by_key(&(i as u32), |&(i, _)| i) {
                half.kept[k].1 = from;
            }
        }
        half
    }

    /// The area's pixels in rings, from its border inward.
    fn inward(&self) -> Vec<Vec<u32>> {
        let mut reached = vec![false; self.kind.len()];
        let around = [-1, 1, -(self.stride as isize), self.stride as isize];
        let beside = |i: u32, d: isize| (i as usize).wrapping_add_signed(d);
        let mut ring: Vec<u32> = self
            .targets
            .iter()
            .copied()
            .filter(|&t| around.iter().any(|&d| matches!(self.kind[beside(t, d)], Kind::Source | Kind::Kept)))
            .collect();
        ring.iter().for_each(|&t| reached[t as usize] = true);
        let mut rings = Vec::new();
        while !ring.is_empty() {
            let mut next = Vec::new();
            for &t in &ring {
                for d in around {
                    let j = beside(t, d);
                    if self.kind[j] == Kind::Target && !reached[j] {
                        reached[j] = true;
                        next.push(j as u32);
                    }
                }
            }
            rings.push(std::mem::replace(&mut ring, next));
        }
        // Parts that touch nothing to copy from (cut off by transparency) come last.
        let rest: Vec<u32> = self.targets.iter().copied().filter(|&t| !reached[t as usize]).collect();
        if !rest.is_empty() {
            rings.push(rest);
        }
        rings
    }
}

/// A small, fast pseudorandom sequence (SplitMix64).
struct Random(u64);

impl Random {
    fn new(seed: u64, a: u64, b: u64) -> Self {
        let mut r = Self(seed ^ a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b.wrapping_mul(0xC2B2_AE3D_27D4_EB4F));
        r.next();
        r
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        ((u128::from(self.next()) * n as u128) >> 64) as usize
    }
}

/// The fill of one level while it is worked out.
struct Solver<'a> {
    level: &'a Level,
    /// The pixels as filled so far.
    px: Vec<[u8; 4]>,
    /// Where each pixel comes from: a source is itself, a target the source it copies
    /// ([`UNSET`]: not decided yet).
    from: Vec<u32>,
    /// How much each pixel counts as a neighbor: [`ORIGINAL`] for the picture's own, and for those
    /// settled while going inward.
    weight: Vec<u32>,
    /// Neighbors as index offsets, nearest first.
    around: Vec<isize>,
    /// Cost by color difference, for each channel.
    cost: [u32; 256],
}

const UNSET: u32 = u32::MAX;

impl<'a> Solver<'a> {
    fn new(level: &'a Level) -> Self {
        let r = PAD as isize;
        let mut around: Vec<(isize, isize)> =
            (-r..=r).flat_map(|y| (-r..=r).map(move |x| (x, y))).filter(|&p| p != (0, 0)).collect();
        around.sort_by_key(|&(x, y)| (x * x + y * y, y, x));
        let mut from: Vec<u32> = level
            .kind
            .iter()
            .enumerate()
            .map(|(i, k)| if *k == Kind::Source { i as u32 } else { UNSET })
            .collect();
        level.kept.iter().for_each(|&(i, f)| from[i as usize] = f);
        Self {
            level,
            px: level.px.clone(),
            from,
            weight: level.kind.iter().map(|k| if *k == Kind::Source { ORIGINAL } else { 1 }).collect(),
            around: around.iter().map(|&(x, y)| y * level.stride as isize + x).collect(),
            cost: std::array::from_fn(|d| (256.0 * (d as f32 / SOFT).powi(2).ln_1p()) as u32),
        }
    }

    /// The best source found for the target `t`, from its neighbors as they are now.
    fn choose(&self, t: usize, probes: usize, random: &mut Random) -> u32 {
        let mut near = [(0isize, [0u8; 4], 0u32); NEIGHBORS];
        let mut n = 0;
        // The places to try: where the pixel is from now, then what continues its neighbors'.
        let mut tried = [UNSET; 13];
        let mut count = 0;
        if self.from[t] != UNSET {
            tried[0] = self.from[t];
            count = 1;
        }
        for &d in &self.around {
            let i = t.wrapping_add_signed(d);
            let from = self.from[i];
            if from == UNSET && self.level.kind[i] != Kind::Kept {
                continue;
            }
            near[n] = (d, self.px[i], self.weight[i]);
            n += 1;
            let c = (from as usize).wrapping_add_signed(-d);
            if from != UNSET
                && count < tried.len()
                && self.level.kind.get(c) == Some(&Kind::Source)
                && !tried[..count].contains(&(c as u32))
            {
                tried[count] = c as u32;
                count += 1;
            }
            if n == NEIGHBORS {
                break;
            }
        }
        let near = &near[..n];
        let mut best = (u32::MAX, UNSET);
        for &c in &tried[..count] {
            self.compare(c, near, &mut best);
        }
        let sources = &self.level.sources;
        if probes >= sources.len() {
            for &c in sources {
                self.compare(c, near, &mut best);
            }
            return best.1;
        }
        for _ in 0..probes {
            if best.0 == 0 {
                break;
            }
            self.compare(sources[random.below(sources.len())], near, &mut best);
        }
        best.1
    }

    /// Make `c` the best place if its surroundings are closer to `near` than the best one's.
    fn compare(&self, c: u32, near: &[(isize, [u8; 4], u32)], best: &mut (u32, u32)) {
        let mut sum = 0;
        for &(d, p, weight) in near {
            let i = (c as usize).wrapping_add_signed(d);
            if self.level.kind[i] == Kind::Source {
                let q = self.level.px[i];
                let differs: u32 = (0..4).map(|k| self.cost[usize::from(p[k].abs_diff(q[k]))]).sum();
                sum += weight * differs;
            } else {
                // Nothing to compare with there: as bad as quite another color.
                sum += weight * 3 * self.cost[128];
            }
            if sum >= best.0 {
                return;
            }
        }
        *best = (sum, c);
    }

    /// Decide `targets` all from the same state, then put them down.
    fn settle(&mut self, targets: &[u32], probes: usize, seed: u64, pass: u64) {
        let mut chosen = vec![UNSET; targets.len()];
        let this = &*self;
        in_parallel(&mut chosen, |first, part| {
            for (c, &t) in part.iter_mut().zip(&targets[first..]) {
                *c = this.choose(t as usize, probes, &mut Random::new(seed, u64::from(t), pass));
            }
        });
        for (&t, &c) in targets.iter().zip(&chosen) {
            if c != UNSET {
                self.from[t as usize] = c;
                self.px[t as usize] = self.level.px[c as usize];
            }
        }
    }

    /// Go over the area ring by ring from its border. What is settled counts as much as the
    /// picture itself for the next ring, so that a regular pattern is carried on in step.
    fn go_inward(&mut self, probes: usize, seed: u64) {
        for ring in self.level.inward() {
            // Few at a time where nothing is decided yet: a ring's pixels then see each other.
            let undecided = ring.first().is_some_and(|&t| self.from[t as usize] == UNSET);
            let turns = if undecided { 4 } else { 1 };
            for turn in ring.chunks(ring.len().div_ceil(turns).max(1)) {
                self.settle(turn, probes, seed, 0);
                turn.iter().for_each(|&t| self.weight[t as usize] = ORIGINAL);
            }
        }
        for &t in &self.level.targets {
            self.weight[t as usize] = 1;
        }
    }

    /// Go over the whole area again, `TURNS` turns of scattered pixels.
    fn refine(&mut self, probes: usize, seed: u64, pass: u64) {
        let mut turns: Vec<Vec<u32>> = vec![Vec::new(); TURNS];
        for &t in &self.level.targets {
            turns[Random::new(seed, u64::from(t), pass ^ 0x5555).below(TURNS)].push(t);
        }
        for turn in &turns {
            self.settle(turn, probes, seed, pass);
        }
    }
}

impl Solver<'_> {
    /// How much the color changes too much or too little from the filled pixel `p` to its
    /// neighbor at `d`, against the change where they were copied from. `None`: no telling, or
    /// so much that it is an edge of the picture's own.
    fn jump(&self, p: usize, d: isize) -> Option<[f32; 3]> {
        let q = p.wrapping_add_signed(d);
        let (sp, sq) = (self.from[p], self.from[q]);
        if sp == UNSET || sq == UNSET {
            return None;
        }
        let (sp, sq) = (sp as usize, sq as usize);
        let (beyond, before) = (sp.wrapping_add_signed(d), sq.wrapping_add_signed(-d));
        // (A kept pixel's color was evened out before: that is the step to it.)
        if beyond == sq && self.level.kind[q] != Kind::Kept {
            return Some([0.0; 3]);
        }
        let (a, b) = (self.px[p], self.px[q]);
        let mut expected = [0.0f32; 3];
        let mut n = 0.0;
        for (from, to) in [(sp, beyond), (before, sq)] {
            if self.level.kind.get(from) == Some(&Kind::Source) && self.level.kind.get(to) == Some(&Kind::Source) {
                let (f, t) = (self.level.px[from], self.level.px[to]);
                if f[3] != a[3] || t[3] != a[3] {
                    return None;
                }
                for k in 0..3 {
                    expected[k] += f32::from(t[k]) - f32::from(f[k]);
                }
                n += 1.0;
            }
        }
        if n == 0.0 || a[3] != b[3] {
            return None;
        }
        let jump = std::array::from_fn(|k| f32::from(b[k]) - f32::from(a[k]) - expected[k] / n);
        jump.iter().all(|j: &f32| j.abs() <= JOIN).then_some(jump)
    }

    /// Even out the joins: where copied parts meet each other or the picture around them with a
    /// slight step in color, spread it over the pixels around, so that it can't be seen (after
    /// Poisson image editing, Perez and others 2003). Parts that fit exactly stay exact copies.
    fn even_out(&mut self) {
        let targets = &self.level.targets;
        let stride = self.level.stride as isize;
        let around = [-stride, -1, 1, stride];
        // Per filled pixel: which neighbors it is tied to, and the sum of the steps to them.
        let mut ties: Vec<(u8, [f32; 3])> = Vec::with_capacity(targets.len());
        for &t in targets {
            let (mut tied, mut sum) = (0u8, [0.0; 3]);
            for (bit, d) in around.into_iter().enumerate() {
                if let Some(j) = self.jump(t as usize, d) {
                    tied |= 1 << bit;
                    for k in 0..3 {
                        sum[k] += j[k];
                    }
                }
            }
            ties.push((tied, sum));
        }
        if ties.iter().all(|(_, sum)| *sum == [0.0; 3]) {
            return;
        }
        // Each pixel's correction is the mean of its neighbors', plus the steps to them (none for
        // the picture around): over and over, overshooting a little to get there sooner.
        let mut add = vec![[0.0f32; 3]; self.px.len()];
        let rounds = (EVEN_WORK / targets.len()).clamp(20, 300);
        let over = 2.0 / (1.0 + (std::f32::consts::PI / rounds as f32).sin());
        for round in 0..rounds {
            let mut go = |k: usize| {
                let (tied, sum) = ties[k];
                let n = tied.count_ones();
                if n == 0 {
                    return;
                }
                let t = targets[k] as usize;
                let mut mean = sum;
                for (bit, d) in around.into_iter().enumerate() {
                    if tied & (1 << bit) != 0 {
                        let a = add[t.wrapping_add_signed(d)];
                        for c in 0..3 {
                            mean[c] += a[c];
                        }
                    }
                }
                for c in 0..3 {
                    add[t][c] += over * (mean[c] / n as f32 - add[t][c]);
                }
            };
            // Back and forth, so that no direction is favored.
            if round % 2 == 0 {
                (0..targets.len()).for_each(&mut go);
            } else {
                (0..targets.len()).rev().for_each(&mut go);
            }
        }
        for &t in targets {
            let t = t as usize;
            for (v, a) in self.px[t].iter_mut().zip(add[t]) {
                *v = (f32::from(*v) + a.clamp(-MOST, MOST)).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Run `f(first index, chunk)` over chunks of `out`, on several threads where the platform has
/// them and it's worth it.
fn in_parallel(out: &mut [u32], f: impl Fn(usize, &mut [u32]) + Sync) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get).min(16);
        if threads > 1 && out.len() > 256 {
            let per = out.len().div_ceil(threads);
            let f = &f;
            std::thread::scope(|scope| {
                for (k, chunk) in out.chunks_mut(per).enumerate() {
                    scope.spawn(move || f(k * per, chunk));
                }
            });
            return;
        }
    }
    f(0, out);
}

/// Fill the pixels `mask` (image-sized) selects with pixels copied from around them, so that they
/// continue the picture; partly selected ones are mixed with what was there. Returns false,
/// leaving the image alone, if there is nothing to fill or nothing to copy.
///
/// Where the area has fully transparent pixels, filling those is the point: transparency then
/// counts as missing. Otherwise it is part of the picture, and can be continued like a color.
pub fn content_fill(image: &mut RgbaImage, mask: &Mask, opts: ContentFillOptions) -> bool {
    if (mask.width(), mask.height()) != (image.width(), image.height()) {
        return false;
    }
    let Some((mx, my, mw, mh)) = mask.bounds() else {
        return false;
    };
    let row = image.width() as usize;
    let clear_is_missing = image.pixels().iter().zip(mask.data()).any(|(p, &m)| m > 0 && p.a == 0);
    let kind_at = |x: usize, y: usize| {
        let (i, ix, iy) = (y * row + x, x as i64, y as i64);
        let outside = opts.picture.is_some_and(|(l, t, r, b)| ix < l || iy < t || ix >= r || iy >= b);
        if mask.data()[i] > 0 {
            Kind::Target
        } else if outside || image.pixels()[i].a == 0 && clear_is_missing {
            Kind::Nothing
        } else {
            Kind::Source
        }
    };
    let Some(filled) = solve((image.width(), image.height()), (mx, my, mw, mh), kind_at, |i| image.pixels()[i], |_| UNSET, opts)
    else {
        return false;
    };
    let pixels = image.pixels_mut();
    for (i, color, _) in filled {
        pixels[i] = mix(pixels[i], color, mask.data()[i]);
    }
    true
}

/// The pixels [`solve`] filled: each one's index in the image, its color, and the index of the one
/// it was copied from.
type Filled = Vec<(usize, Rgba, u32)>;

/// Find what to put into the targets, which all lie in the box (left, top, width, height), in an
/// image of `size`. `kind_at(x, y)` says what a pixel is, `color_at` its color, and `kept_from` where
/// a kept one was copied from (the last two by its index in the image). `None`: nothing to copy.
fn solve(
    (width, height): (u32, u32),
    (mx, my, mw, mh): (u32, u32, u32, u32),
    kind_at: impl Fn(usize, usize) -> Kind,
    color_at: impl Fn(usize) -> Rgba,
    kept_from: impl Fn(usize) -> u32,
    opts: ContentFillOptions,
) -> Option<Filled> {
    let row = width as usize;
    let mut reach = NEAR.max(mw.min(mh));
    let (left, top, right, bottom) = loop {
        let (l, t) = (mx.saturating_sub(reach), my.saturating_sub(reach));
        let r = (mx + mw).saturating_add(reach).min(width);
        let b = (my + mh).saturating_add(reach).min(height);
        let (mut sources, mut targets) = (0usize, 0usize);
        for y in t..b {
            for x in l..r {
                match kind_at(x as usize, y as usize) {
                    Kind::Source => sources += 1,
                    Kind::Target => targets += 1,
                    Kind::Nothing | Kind::Kept => {}
                }
            }
        }
        if sources >= targets || (l, t, r, b) == (0, 0, width, height) {
            break (l, t, r, b);
        }
        reach = reach.saturating_mul(2);
    };
    let at = |x: usize, y: usize| (y + top as usize) * row + x + left as usize;
    let mut whole = Level::new((right - left) as usize, (bottom - top) as usize, |x, y| {
        let p = color_at(at(x, y));
        let color = if p.a == 0 { [0; 4] } else { [p.r, p.g, p.b, p.a] };
        (color, kind_at(x + left as usize, y + top as usize))
    });
    if whole.sources.is_empty() {
        return None;
    }
    for k in 0..whole.kept.len() {
        let i = whole.kept[k].0 as usize;
        let (x, y) = whole.position(i);
        let from = kept_from(at(x, y));
        if from == UNSET {
            continue;
        }
        let (sx, sy) = (from as usize % row, from as usize / row);
        if (left as usize..right as usize).contains(&sx) && (top as usize..bottom as usize).contains(&sy) {
            let c = whole.index(sx - left as usize, sy - top as usize);
            if whole.kind[c] == Kind::Source {
                whole.kept[k].1 = c as u32;
            }
        }
    }

    // Smaller and smaller, until the area is only a few pixels deep.
    let mut levels = vec![whole];
    while let Some(last) = levels.last()
        && levels.len() < MAX_LEVELS
        && last.inward().len() > 3
    {
        let half = last.half();
        if half.sources.len() < MIN_SOURCES {
            break;
        }
        levels.push(half);
    }

    let mut above: Option<Solver> = None;
    for (k, level) in levels.iter().enumerate().rev() {
        let seed = opts.seed.wrapping_add((k as u64) << 32);
        let mut s = Solver::new(level);
        let first = above.is_none();
        let full = (LOOKS / level.targets.len().max(1)).max(30);
        match above.take() {
            None => s.go_inward(full, seed),
            // Each pixel from where the one it was part of came from.
            Some(small) => {
                for &t in &level.targets {
                    let (x, y) = level.position(t as usize);
                    let from = small.from[small.level.index(x / 2, y / 2)];
                    if from != UNSET {
                        let (sx, sy) = small.level.position(from as usize);
                        let c = level.index(2 * sx + x % 2, 2 * sy + y % 2);
                        s.from[t as usize] = c as u32;
                        s.px[t as usize] = level.px[c];
                    }
                }
            }
        }
        if !first {
            s.go_inward(4, seed);
        }
        let (passes, probes) = match (first, k) {
            (true, _) => (4, full),
            (_, 0) => (2, 12),
            (_, 1) => (3, 30),
            _ => (5, 80),
        };
        for pass in 1..=passes {
            s.refine(probes, seed, pass);
        }
        above = Some(s);
    }

    let mut s = above?;
    if opts.even_out {
        s.even_out();
    }
    let place = |i: u32| {
        let (x, y) = s.level.position(i as usize);
        at(x, y)
    };
    let filled = s.level.targets.iter().filter(|&&t| s.from[t as usize] != UNSET).map(|&t| {
        let [r, g, b, a] = s.px[t as usize];
        (place(t), Rgba::new(r, g, b, a), place(s.from[t as usize]) as u32)
    });
    Some(filled.collect())
}

/// A fill whose area grows bit by bit, as under a brush. What is filled already stays as it is,
/// so the picture is steady and a step takes only as long as what is new; but pixels copied from a
/// place that has come to belong to the area since, and those beside new ones, are found again.
#[derive(Clone, Debug)]
pub struct GrowingFill {
    picture: RgbaImage,
    /// With the filled pixels in place.
    filled: RgbaImage,
    /// Where each filled pixel was copied from ([`UNSET`]: not in the area so far).
    from: Vec<u32>,
    /// Transparent pixels in the area are missing ones to fill, not part of the picture.
    fill_clear: bool,
    opts: ContentFillOptions,
}

/// How far around new pixels those filled before are found again.
const MARGIN: usize = 6;

impl GrowingFill {
    pub fn new(picture: RgbaImage, fill_clear: bool, opts: ContentFillOptions) -> Self {
        let from = vec![UNSET; picture.pixels().len()];
        Self { filled: picture.clone(), picture, from, fill_clear, opts }
    }

    /// The picture with the area as filled so far, at full strength.
    pub fn filled(&self) -> &RgbaImage {
        &self.filled
    }

    /// Fill what `area` (image-sized; never less than before) has more than so far. Returns the box
    /// that changed (left, top, right, bottom), or `None` if nothing did: there is nothing new, or
    /// nothing left to copy.
    pub fn grow(&mut self, area: &Mask) -> Option<(u32, u32, u32, u32)> {
        let (w, h) = (self.picture.width(), self.picture.height());
        if (area.width(), area.height()) != (w, h) {
            return None;
        }
        let (l, t, bw, bh) = area.bounds()?;
        let row = w as usize;
        let (l, t, bw, bh) = (l as usize, t as usize, bw as usize, bh as usize);
        let inside = |i: usize| area.data()[i] > 0;
        // What to find again, in the area's box.
        let mut again = vec![false; bw * bh];
        for y in 0..bh {
            for x in 0..bw {
                let i = (t + y) * row + l + x;
                again[y * bw + x] = inside(i) && (self.from[i] == UNSET || inside(self.from[i] as usize));
            }
        }
        spread(&mut again, bw, MARGIN);
        let again = |x: usize, y: usize| {
            (l..l + bw).contains(&x) && (t..t + bh).contains(&y) && again[(y - t) * bw + x - l]
        };
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        for y in t..t + bh {
            for x in l..l + bw {
                if again(x, y) && inside(y * row + x) {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
                }
            }
        }
        if x0 >= x1 {
            return None;
        }
        let kind_at = |x: usize, y: usize| match self.kind(area, x, y) {
            Kind::Target if !again(x, y) => Kind::Kept,
            kind => kind,
        };
        let filled = solve(
            (w, h),
            (x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32),
            kind_at,
            |i| self.filled.pixels()[i],
            |i| self.from[i],
            self.opts,
        )?;
        let pixels = self.filled.pixels_mut();
        for (i, color, from) in filled {
            pixels[i] = color;
            self.from[i] = from;
        }
        Some((x0 as u32, y0 as u32, x1 as u32, y1 as u32))
    }

    /// Fill the whole area again at once, as [`content_fill`] would if it had been selected from
    /// the start. For when the area has stopped growing: decisions made while little of it was
    /// known are made again. (It fitted together better than what grew on every stroke tried, 15
    /// of them.) Returns the box that changed.
    pub fn settle(&mut self, area: &Mask) -> Option<(u32, u32, u32, u32)> {
        let (w, h) = (self.picture.width(), self.picture.height());
        if (area.width(), area.height()) != (w, h) {
            return None;
        }
        let (l, t, bw, bh) = area.bounds()?;
        let pixels = self.picture.pixels();
        let filled = solve((w, h), (l, t, bw, bh), |x, y| self.kind(area, x, y), |i| pixels[i], |_| UNSET, self.opts)?;
        let out = self.filled.pixels_mut();
        for (i, color, from) in filled {
            out[i] = color;
            self.from[i] = from;
        }
        Some((l, t, l + bw, t + bh))
    }

    fn kind(&self, area: &Mask, x: usize, y: usize) -> Kind {
        let (i, ix, iy) = (y * self.picture.width() as usize + x, x as i64, y as i64);
        let outside = self.opts.picture.is_some_and(|(l, t, r, b)| ix < l || iy < t || ix >= r || iy >= b);
        if area.data()[i] > 0 {
            Kind::Target
        } else if outside || self.fill_clear && self.picture.pixels()[i].a == 0 {
            Kind::Nothing
        } else {
            Kind::Source
        }
    }
}

/// Set what lies within `n` rows and columns of a set cell, in rows of `w`.
fn spread(cells: &mut [bool], w: usize, n: usize) {
    let h = cells.len() / w.max(1);
    let mut line = |start: usize, step: usize, len: usize| {
        let set: Vec<usize> = (0..len).filter(|k| cells[start + step * k]).collect();
        let mut next = 0;
        for k in set {
            for j in next.max(k.saturating_sub(n))..(k + n + 1).min(len) {
                cells[start + step * j] = true;
                next = j + 1;
            }
        }
    };
    (0..h).for_each(|y| line(y * w, 1, w));
    (0..w).for_each(|x| line(x, w, h));
}

/// `share` (of 255) of `new`, the rest `old`; colors weighted by their opacity.
pub fn mix(old: Rgba, new: Rgba, share: u8) -> Rgba {
    if share == 255 {
        return new;
    }
    let (n, o) = (u32::from(share) * u32::from(new.a), u32::from(255 - share) * u32::from(old.a));
    let total = n + o;
    if total == 0 {
        return Rgba::TRANSPARENT;
    }
    let channel = |a: u8, b: u8| ((u32::from(a) * o + u32::from(b) * n + total / 2) / total) as u8;
    Rgba::new(channel(old.r, new.r), channel(old.g, new.g), channel(old.b, new.b), ((total + 127) / 255) as u8)
}


#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: u32, h: u32, f: impl Fn(u32, u32) -> Rgba) -> RgbaImage {
        let mut image = RgbaImage::new(w, h, Rgba::TRANSPARENT);
        for y in 0..h {
            for x in 0..w {
                image.set(x.into(), y.into(), f(x, y));
            }
        }
        image
    }

    fn area(image: &RgbaImage, (x, y, w, h): (i64, i64, i64, i64)) -> Mask {
        let mut m = Mask::new(image.width(), image.height());
        for j in y..y + h {
            for i in x..x + w {
                m.set(i, j, 255);
            }
        }
        m
    }

    fn blot(image: &mut RgbaImage, mask: &Mask, c: Rgba) {
        for (p, &m) in image.pixels_mut().iter_mut().zip(mask.data()) {
            if m > 0 {
                *p = c;
            }
        }
    }

    const RED: Rgba = Rgba::new(255, 0, 0, 255);
    const OPTIONS: ContentFillOptions = ContentFillOptions { seed: 1, even_out: true, picture: None };

    #[test]
    fn a_pattern_is_continued_exactly() {
        let bricks = |x: u32, y: u32| {
            let row = y / 6;
            if y % 6 == 0 || (x + row % 2 * 5) % 10 == 0 { Rgba::new(200, 200, 190, 255) } else { Rgba::new(150, 60, 40, 255) }
        };
        let clean = picture(90, 80, bricks);
        let mut image = clean.clone();
        let mask = area(&image, (32, 30, 24, 18));
        blot(&mut image, &mask, RED);
        assert!(content_fill(&mut image, &mask, OPTIONS));
        assert_eq!(image, clean);
    }

    #[test]
    fn only_the_area_changes_and_nothing_of_it_is_copied() {
        let grain = |x: u32, y: u32| {
            let v = (Random::new(7, x.into(), y.into()).next() % 60) as u8;
            Rgba::new(40 + v, 90 + v, 30 + v / 2, 255)
        };
        let before = picture(80, 70, grain);
        let mut image = before.clone();
        let mask = area(&image, (0, 25, 30, 20));
        blot(&mut image, &mask, RED);
        assert!(content_fill(&mut image, &mask, OPTIONS));
        for ((p, q), &m) in image.pixels().iter().zip(before.pixels()).zip(mask.data()) {
            if m == 0 {
                assert_eq!(p, q);
            } else {
                assert!(p.r < 160 && p.g > 50, "{p:?}");
            }
        }
    }

    #[test]
    fn a_smooth_sky_shows_no_step_at_the_border() {
        let sky = |x: u32, y: u32| Rgba::new((60 + y) as u8, (100 + y / 2 + x / 8) as u8, 220, 255);
        let mut image = picture(160, 120, sky);
        let mask = area(&image, (50, 40, 60, 40));
        blot(&mut image, &mask, RED);
        assert!(content_fill(&mut image, &mask, OPTIONS));
        for y in 39..81 {
            for x in 49..111 {
                let (a, b, c) = (image.get(x, y), image.get(x + 1, y), image.get(x, y + 1));
                let (Some(a), Some(b), Some(c)) = (a, b, c) else { unreachable!("inside") };
                for o in [b, c] {
                    assert!(a.r.abs_diff(o.r) <= 5 && a.g.abs_diff(o.g) <= 5, "{x},{y}: {a:?} {o:?}");
                }
            }
        }
    }

    #[test]
    fn without_evening_out_no_new_colors_appear() {
        let sky = |x: u32, y: u32| Rgba::new((60 + y) as u8, (100 + x / 2) as u8, 220, 255);
        let clean = picture(160, 120, sky);
        let mask = area(&clean, (40, 30, 80, 60));
        let new_colors = |even_out| {
            let mut image = clean.clone();
            blot(&mut image, &mask, RED);
            assert!(content_fill(&mut image, &mask, ContentFillOptions { even_out, ..OPTIONS }));
            let around: std::collections::HashSet<[u8; 3]> =
                clean.pixels().iter().zip(mask.data()).filter(|(_, m)| **m == 0).map(|(p, _)| [p.r, p.g, p.b]).collect();
            image.pixels().iter().filter(|p| !around.contains(&[p.r, p.g, p.b])).count()
        };
        assert_eq!(new_colors(false), 0);
        assert!(new_colors(true) > 0);
    }

    #[test]
    fn looks_farther_when_little_is_near() {
        // The only picture is far from the area, beyond a transparent gap.
        let blue = Rgba::new(20, 40, 200, 255);
        let mut image = picture(400, 20, |x, _| if x < 40 { blue } else { Rgba::TRANSPARENT });
        let mask = area(&image, (370, 5, 10, 10));
        assert!(content_fill(&mut image, &mask, OPTIONS));
        assert_eq!(image.get(375, 10), Some(blue));
    }

    #[test]
    fn the_seed_decides_the_result() {
        let grain = |x: u32, y: u32| Rgba::new((Random::new(3, x.into(), y.into()).next() % 200) as u8, 90, 90, 255);
        let fill = |seed| {
            let mut image = picture(70, 70, grain);
            let mask = area(&image, (20, 20, 25, 25));
            assert!(content_fill(&mut image, &mask, ContentFillOptions { seed, ..OPTIONS }));
            image
        };
        assert_eq!(fill(1), fill(1));
        assert_ne!(fill(1), fill(2));
    }

    #[test]
    fn transparency_is_filled_where_selected_and_continued_elsewhere() {
        // A transparent hole in blue: filled, though more transparency lies beside it.
        let blue = Rgba::new(20, 40, 200, 255);
        let mut image = picture(60, 60, |x, _| if x < 8 { Rgba::TRANSPARENT } else { blue });
        let hole = area(&image, (30, 25, 12, 12));
        blot(&mut image, &hole, Rgba::TRANSPARENT);
        assert!(content_fill(&mut image, &hole, OPTIONS));
        assert_eq!(image.get(35, 30), Some(blue));
        assert_eq!(image.get(3, 30), Some(Rgba::TRANSPARENT));
        // A red spot on a transparent background goes, and leaves no color behind.
        let mut image = picture(60, 60, |x, _| if x < 30 { blue } else { Rgba::TRANSPARENT });
        let spot = area(&image, (42, 25, 8, 8));
        blot(&mut image, &spot, RED);
        assert!(content_fill(&mut image, &spot, OPTIONS));
        assert_eq!(image.get(45, 28), Some(Rgba::TRANSPARENT));
    }

    #[test]
    fn a_soft_selection_mixes_with_what_was_there() {
        let mut image = picture(40, 40, |_, _| Rgba::BLACK);
        let mut mask = area(&image, (15, 15, 8, 8));
        blot(&mut image, &mask, Rgba::WHITE);
        mask.set(18, 18, 128);
        assert!(content_fill(&mut image, &mask, OPTIONS));
        assert_eq!(image.get(17, 18), Some(Rgba::BLACK));
        assert_eq!(image.get(18, 18), Some(Rgba::new(127, 127, 127, 255)));
    }

    #[test]
    fn with_nothing_to_copy_the_picture_stays() {
        let mut image = picture(20, 20, |_, _| RED);
        let all = area(&image, (0, 0, 20, 20));
        assert!(!content_fill(&mut image, &all, OPTIONS));
        assert!(!content_fill(&mut image, &Mask::new(20, 20), OPTIONS));
        assert!(!content_fill(&mut image, &Mask::new(5, 5), OPTIONS));
        assert_eq!(image, picture(20, 20, |_, _| RED));
        // Tiny pictures and areas at the edge.
        let mut image = picture(3, 1, |_, _| Rgba::BLACK);
        let end = area(&image, (2, 0, 1, 1));
        blot(&mut image, &end, RED);
        assert!(content_fill(&mut image, &end, OPTIONS));
        assert_eq!(image.get(2, 0), Some(Rgba::BLACK));
    }

    /// A growing area leaves nothing of a scratch, though the first steps could only copy more of
    /// it, keeps still where it is done, and settles to the same as filling it at once.
    #[test]
    fn a_growing_fill_drops_what_it_copied_too_early() {
        let clean = picture(160, 60, |_, y| if y % 8 < 4 { Rgba::new(20, 60, 160, 255) } else { Rgba::new(230, 230, 210, 255) });
        let mut image = clean.clone();
        let scratch = area(&image, (10, 28, 140, 3));
        blot(&mut image, &scratch, RED);
        let mut fill = GrowingFill::new(image.clone(), false, OPTIONS);
        let mut steady = 0;
        for x in (0..=148).step_by(6) {
            let before = fill.filled().clone();
            let changed = fill.grow(&area(&image, (4, 24, x + 6, 11)));
            assert!(changed.is_some());
            if x > 60 && (0..60).all(|y| (0..x - 40).all(|x| before.get(x, y) == fill.filled().get(x, y))) {
                steady += 1;
            }
        }
        let whole = area(&image, (4, 24, 150, 11));
        assert_eq!(fill.grow(&whole), None, "nothing new");
        assert!(*fill.filled() == clean, "all of the scratch is gone");
        assert!(steady > 8, "{steady} of 14 steps left the far end alone");
        assert!(fill.settle(&whole).is_some());
        assert!(content_fill(&mut image, &whole, OPTIONS));
        assert!(*fill.filled() == image);
    }

    #[test]
    fn a_growing_fill_with_nothing_left_to_copy_stays() {
        let image = picture(20, 20, |_, _| RED);
        let mut fill = GrowingFill::new(image.clone(), false, OPTIONS);
        let all = area(&image, (0, 0, 20, 20));
        assert_eq!((fill.grow(&all), fill.settle(&all)), (None, None));
        assert_eq!((fill.grow(&Mask::new(20, 20)), fill.grow(&Mask::new(3, 3))), (None, None));
        assert!(*fill.filled() == image);
    }
}
