//! Tracing a selection mask into smooth closed Bézier contours (Select > Convert Marquee to
//! Path). FireCraft's own tracer, written from the published methods (marching squares,
//! least-squares cubic fitting); docs/behavior/marquee-path.md compares it with Fireworks CS6.
//!
//! 1. **Outline**: marching squares over the pixel centres at the 50% level (Fireworks CS6
//!    selects a pixel from 128). A hard mask gives the pixel edges with corners cut; an
//!    anti-aliased one gives the edge to a fraction of a pixel.
//! 2. **Clean-up**: islands and holes smaller than `min_area` go (wand speckles).
//! 3. **Corners**: points where the outline turns by more than `corner_angle` over a couple of
//!    pixels; a corner between two straight runs moves to where their lines meet, so a
//!    rectangle gets its exact corners back.
//! 4. **Curves**: between corners the points are smoothed (stair steps of hard masks more) and
//!    fitted with cubic Béziers no further than `tolerance` from them, split where they stray.
//!    A cubic that is nearly straight becomes a line (handles on its points).

// Geometry over point lists: indices come from loop bounds over those lists, which
// clippy::indexing_slicing can't see.
#![allow(clippy::indexing_slicing)]

use std::collections::BTreeMap;

use crate::mask::Mask;

/// A point in mask pixels (pixel (x, y) covers x..x+1, y..y+1).
pub type P = (f64, f64);

/// A node of a traced contour: its point and its two control points (absolute positions; a
/// control point on the node is a retracted handle).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    pub pt: P,
    pub pred: P,
    pub succ: P,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceOptions {
    /// How far (pixels) the curves may stray from the outline.
    pub tolerance: f64,
    /// Degrees the outline must turn within a few pixels to make a corner.
    pub corner_angle: f64,
    /// Islands and holes with less area (square pixels) are dropped.
    pub min_area: f64,
    /// How much to smooth the outline before the fit (a third of this many rounds); hard masks
    /// are first reduced to the middles of their runs of stair steps.
    pub smoothing: u32,
}

impl Default for TraceOptions {
    fn default() -> Self {
        Self {
            tolerance: 0.5,
            corner_angle: 60.0,
            min_area: 2.0,
            smoothing: 0,
        }
    }
}

/// The outline of the pixels of `mask` that are at least half selected, as closed contours of
/// cubic Bézier nodes. Holes are contours too, turning the other way; filled with the even-odd
/// rule they give the selection back.
pub fn trace(mask: &Mask, opts: &TraceOptions) -> Vec<Vec<Node>> {
    Outline::new(mask).fit(opts)
}

/// A mask's outline, traced once ([`Outline::new`], the part that grows with the mask's size)
/// and fitted with curves as often as wanted ([`Outline::fit`], which only grows with the
/// outline's length): for a live preview while the options change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    loops: Vec<Vec<P>>,
    binary: bool,
}

impl Outline {
    pub fn new(mask: &Mask) -> Self {
        Self {
            loops: outline(mask, true),
            // (In pieces, each looked at without stopping in between, which is much faster.)
            binary: mask.data().chunks(1024).all(|c| c.iter().fold(true, |a, &v| a & ((v == 0) | (v == 255)))),
        }
    }

    /// The outline's closed polylines (50% level, through pixel edges).
    pub fn loops(&self) -> &[Vec<P>] {
        &self.loops
    }

    /// The outline as Bézier contours with `opts` (see [`trace`]).
    pub fn fit(&self, opts: &TraceOptions) -> Vec<Vec<Node>> {
        self.loops
            .iter()
            .filter(|c| area(c).abs() >= opts.min_area.max(0.0))
            .map(|c| fit_loop(c, self.binary, opts))
            .filter(|c| c.len() >= 2)
            .collect()
    }
}

/// How many pixels of a row [`outline`] looks at in one go.
const STRETCH: usize = 64;

// ---- 1. Outline ------------------------------------------------------------------------------

/// Closed polylines along the 127.5 level of the mask, sampled at pixel centres (outside the
/// mask counts as 0). The selected side is always on the same hand, so holes turn the other way.
/// `skip`: pass over the parts without an edge a stretch at a time, which changes nothing but the
/// time it takes (off only to test that).
fn outline(mask: &Mask, skip: bool) -> Vec<Vec<P>> {
    let (w, h) = (i64::from(mask.width()), i64::from(mask.height()));
    let val = |x: i64, y: i64| f64::from(mask.get(x, y));
    let inside = |x: i64, y: i64| mask.get(x, y) >= 128;
    // Edges between neighbouring pixel centres: horizontal ones (x, y)-(x+1, y), vertical ones
    // (x, y)-(x, y+1), for x in -1..=w and y in -1..=h.
    let cols = w + 3;
    let hid = |x: i64, y: i64| (((y + 1) * cols + (x + 1)) * 2) as u64;
    let vid = |x: i64, y: i64| hid(x, y) + 1;
    let cross = |(ax, ay): (i64, i64), (bx, by): (i64, i64)| -> P {
        let (va, vb) = (val(ax, ay), val(bx, by));
        let t = if va == vb { 0.5 } else { ((127.5 - va) / (vb - va)).clamp(0.0, 1.0) };
        (
            ax as f64 + 0.5 + t * (bx - ax) as f64,
            ay as f64 + 0.5 + t * (by - ay) as f64,
        )
    };
    let mut next: BTreeMap<u64, u64> = BTreeMap::new();
    let mut pos: BTreeMap<u64, P> = BTreeMap::new();
    // For each stretch of a row, whether any of its pixels are inside, and whether all are; with the
    // next one's first pixel, which its last corners reach.
    let stretches = |y: i64, out: &mut Vec<(bool, bool)>| {
        out.clear();
        let from = usize::try_from(y).ok().map(|y| y * w as usize);
        let row = from.and_then(|f| mask.data().get(f..f + w as usize)).unwrap_or(&[]);
        out.extend((0..w as usize).step_by(STRETCH).map(|x| {
            let part = row.get(x..(x + STRETCH + 1).min(row.len())).unwrap_or(&[]);
            let (any, all) = part.iter().fold((0u8, 255u8), |(any, all), &v| (any | v, all & v));
            (any >= 128, all >= 128 && part.len() == STRETCH + 1)
        }));
    };
    let (mut above, mut below) = (Vec::new(), Vec::new());
    stretches(-1, &mut above);
    for y in -1..h {
        stretches(y + 1, &mut below);
        let mut x = -2;
        loop {
            x += 1;
            if skip && x >= 0 && x % STRETCH as i64 == 0 {
                // Stretches of the two rows that are all inside or all outside have no edge.
                let plain = |k: usize| match (above.get(k), below.get(k)) {
                    (Some(a), Some(b)) => !(a.0 || b.0) || (a.1 && b.1),
                    _ => false,
                };
                while x < w && plain(x as usize / STRETCH) {
                    x += STRETCH as i64;
                }
            }
            if x >= w {
                break;
            }
            // Corners clockwise from the top left; edge k runs from corner k to corner k + 1.
            let c = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
            let ins = c.map(|(cx, cy)| inside(cx, cy));
            let bits = ins.iter().enumerate().fold(0u8, |a, (k, &b)| a | (u8::from(b) << k));
            if bits == 0 || bits == 15 {
                continue;
            }
            let ids = [hid(x, y), vid(x + 1, y), hid(x, y + 1), vid(x, y)];
            let pairs: Vec<(usize, usize)> = match bits {
                // Saddles: the middle (average of the four) decides which corners join.
                0b0101 | 0b1010 => {
                    let mid = c.iter().map(|&(cx, cy)| val(cx, cy)).sum::<f64>() / 4.0 >= 127.5;
                    if (bits == 0b0101) == mid { vec![(0, 1), (2, 3)] } else { vec![(0, 3), (1, 2)] }
                }
                _ => {
                    let e: Vec<usize> = (0..4).filter(|&k| ins[k] != ins[(k + 1) % 4]).collect();
                    match e.as_slice() {
                        [a, b] => vec![(*a, *b)],
                        _ => Vec::new(),
                    }
                }
            };
            for (a, b) in pairs {
                let pa = cross(c[a], c[(a + 1) % 4]);
                let pb = cross(c[b], c[(b + 1) % 4]);
                // A corner on the selected side: corner a + 1 lies between the two edges.
                let k = (a + 1) % 4;
                let r = if ins[k] { c[k] } else { c[(b + 1) % 4] };
                let r = (r.0 as f64 + 0.5, r.1 as f64 + 0.5);
                let side = (pb.0 - pa.0) * (r.1 - pa.1) - (pb.1 - pa.1) * (r.0 - pa.0);
                let (from, to, pf, pt) = if side > 0.0 { (ids[a], ids[b], pa, pb) } else { (ids[b], ids[a], pb, pa) };
                next.insert(from, to);
                pos.insert(from, pf);
                pos.insert(to, pt);
            }
        }
        std::mem::swap(&mut above, &mut below);
    }
    let mut loops = Vec::new();
    while let Some((&start, _)) = next.first_key_value() {
        let mut pts = Vec::new();
        let mut at = start;
        while let Some(to) = next.remove(&at) {
            if let Some(&p) = pos.get(&at) {
                pts.push(p);
            }
            at = to;
            if at == start {
                break;
            }
        }
        if pts.len() >= 3 {
            loops.push(pts);
        }
    }
    loops
}

/// Signed area of a closed polygon.
fn area(pts: &[P]) -> f64 {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum::<f64>()
        / 2.0
}

// ---- Vector helpers --------------------------------------------------------------------------

fn sub(a: P, b: P) -> P {
    (a.0 - b.0, a.1 - b.1)
}
fn add(a: P, b: P) -> P {
    (a.0 + b.0, a.1 + b.1)
}
fn mul(a: P, s: f64) -> P {
    (a.0 * s, a.1 * s)
}
fn dot(a: P, b: P) -> f64 {
    a.0 * b.0 + a.1 * b.1
}
fn len(a: P) -> f64 {
    a.0.hypot(a.1)
}
fn dist(a: P, b: P) -> f64 {
    len(sub(a, b))
}
fn unit(a: P) -> P {
    let l = len(a);
    if l > 1e-12 { mul(a, 1.0 / l) } else { (0.0, 0.0) }
}

// ---- 3. Corners ------------------------------------------------------------------------------

/// How far (pixels along the outline) to look either side of a point for its turn.
const CORNER_REACH: f64 = 2.0;

/// The index `steps` points on from `i` round a loop of `n`.
fn wrap(i: usize, steps: isize, n: usize) -> usize {
    (i as isize + steps).rem_euclid(n as isize) as usize
}

/// The first point at least `d` pixels along the loop from `i` (`dir` +1 forwards, -1 back),
/// as a number of steps; `None` if the loop is too short.
fn reach(pts: &[P], i: usize, d: f64, dir: isize) -> Option<isize> {
    let n = pts.len();
    let mut walked = 0.0;
    let mut k = 0isize;
    while walked < d {
        let a = wrap(i, k, n);
        k += dir;
        if k.unsigned_abs() >= n / 2 {
            return None;
        }
        walked += dist(pts[a], pts[wrap(i, k, n)]);
    }
    Some(k)
}

/// The corners of a loop: indices, in order.
fn corners(pts: &[P], max_turn: f64) -> Vec<usize> {
    let n = pts.len();
    let turn: Vec<f64> = (0..n)
        .map(|i| {
            let (Some(b), Some(f)) = (reach(pts, i, CORNER_REACH, -1), reach(pts, i, CORNER_REACH, 1)) else {
                return 0.0;
            };
            let u = unit(sub(pts[i], pts[wrap(i, b, n)]));
            let v = unit(sub(pts[wrap(i, f, n)], pts[i]));
            dot(u, v).clamp(-1.0, 1.0).acos().to_degrees()
        })
        .collect();
    (0..n)
        .filter(|&i| {
            if turn[i] <= max_turn {
                return false;
            }
            // The sharpest point within reach (the first of equals).
            let (Some(b), Some(f)) = (reach(pts, i, CORNER_REACH, -1), reach(pts, i, CORNER_REACH, 1)) else {
                return false;
            };
            (b..=f).all(|k| {
                let j = wrap(i, k, n);
                turn[j] < turn[i] || (turn[j] == turn[i] && k >= 0)
            })
        })
        .collect()
}

/// Least-squares line through points: a point on it and its direction.
fn fit_line(pts: &[P]) -> Option<(P, P, f64)> {
    if pts.len() < 2 {
        return None;
    }
    let n = pts.len() as f64;
    let c = mul(pts.iter().fold((0.0, 0.0), |a, &p| add(a, p)), 1.0 / n);
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for &p in pts {
        let d = sub(p, c);
        sxx += d.0 * d.0;
        sxy += d.0 * d.1;
        syy += d.1 * d.1;
    }
    let angle = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let dir = (angle.cos(), angle.sin());
    let normal = (-dir.1, dir.0);
    let rms = (pts.iter().map(|&p| dot(sub(p, c), normal).powi(2)).sum::<f64>() / n).sqrt();
    Some((c, dir, rms))
}

/// Where the straight runs either side of the corner at `i` meet, when both are straight and
/// they meet close to it (between corners `prev` and `next`).
fn sharpen(pts: &[P], i: usize, room_back: f64, room_fwd: f64) -> Option<P> {
    let n = pts.len();
    let side = |dir: isize, room: f64| -> Vec<P> {
        let mut out = Vec::new();
        let mut walked = 0.0;
        let mut k = 0isize;
        let limit = room.min(8.0);
        while walked < limit && k.unsigned_abs() < n {
            let a = wrap(i, k, n);
            k += dir;
            walked += dist(pts[a], pts[wrap(i, k, n)]);
            if walked > 0.8 && walked < limit {
                out.push(pts[wrap(i, k, n)]);
            }
        }
        out
    };
    let back = side(-1, room_back);
    let fwd = side(1, room_fwd);
    if back.len() < 2 || fwd.len() < 2 {
        return None;
    }
    let (c1, d1, r1) = fit_line(&back)?;
    let (c2, d2, r2) = fit_line(&fwd)?;
    if r1 > 0.3 || r2 > 0.3 {
        return None;
    }
    let den = d1.0 * d2.1 - d1.1 * d2.0;
    if den.abs() < 0.3 {
        return None;
    }
    let w = sub(c2, c1);
    let t = (w.0 * d2.1 - w.1 * d2.0) / den;
    let q = add(c1, mul(d1, t));
    (dist(q, pts[i]) < 1.5).then_some(q)
}

// ---- 4. Curves -------------------------------------------------------------------------------

/// The direction class of a step of a hard mask's outline (one of eight: across, down,
/// diagonal), for [`run_midpoints_open`].
fn step_class(a: P, b: P) -> (i8, i8) {
    let d = sub(b, a);
    let sign = |v: f64| if v > 1e-9 { 1 } else if v < -1e-9 { -1 } else { 0 };
    (sign(d.0), sign(d.1))
}

/// A hard mask's outline between two ends with each run of steps in one direction replaced by
/// its middle (the ends stay). A stair step lies up to half a pixel off the edge it stands for;
/// the middles of the runs lie on it, whatever its slope.
fn run_midpoints_open(pts: &[P]) -> Vec<P> {
    let n = pts.len();
    if n < 4 {
        return pts.to_vec();
    }
    let mut out = vec![pts[0]];
    let mut start = 0;
    for i in 1..n {
        let last = i == n - 1;
        if last || step_class(pts[i], pts[i + 1]) != step_class(pts[start], pts[start + 1]) {
            out.push(mul(add(pts[start], pts[i]), 0.5));
            start = i;
        }
    }
    out.push(pts[n - 1]);
    out
}

/// [`run_midpoints_open`] for a whole loop (no ends): starts at a change of direction.
fn run_midpoints_closed(pts: &[P]) -> Vec<P> {
    let n = pts.len();
    let class = |i: usize| step_class(pts[i % n], pts[(i + 1) % n]);
    let Some(first) = (0..n).find(|&i| class(i) != class(i + n - 1)) else {
        return pts.to_vec();
    };
    let mut out = Vec::new();
    let mut start = first;
    for k in 1..=n {
        let i = first + k;
        if k == n || class(i) != class(start) {
            out.push(mul(add(pts[start % n], pts[i % n]), 0.5));
            start = i;
        }
    }
    out
}

/// Smooth the points between the ends of `pts` (the ends stay), `rounds` times.
fn smooth_open(pts: &mut [P], rounds: usize) {
    let n = pts.len();
    for _ in 0..rounds {
        if n < 3 {
            return;
        }
        let old = pts.to_vec();
        for i in 1..n - 1 {
            pts[i] = mul(add(add(old[i - 1], old[i + 1]), mul(old[i], 2.0)), 0.25);
        }
    }
}

/// Smooth every point of a loop, `rounds` times.
fn smooth_closed(pts: &mut [P], rounds: usize) {
    let n = pts.len();
    for _ in 0..rounds {
        let old = pts.to_vec();
        for i in 0..n {
            pts[i] = mul(add(add(old[(i + n - 1) % n], old[(i + 1) % n]), mul(old[i], 2.0)), 0.25);
        }
    }
}

/// The direction from the end of `pts` into it: towards the point about two pixels in.
fn end_tangent(pts: &[P], from_end: bool) -> P {
    let n = pts.len();
    let at = |k: usize| if from_end { pts[n - 1 - k] } else { pts[k] };
    let start = at(0);
    let mut best = at(n - 1);
    for k in 1..n {
        if dist(at(k), start) >= CORNER_REACH {
            best = at(k);
            break;
        }
    }
    unit(sub(best, start))
}

type Cubic = [P; 4];

fn bezier(c: &Cubic, t: f64) -> P {
    let s = 1.0 - t;
    let (b0, b1, b2, b3) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
    (
        b0 * c[0].0 + b1 * c[1].0 + b2 * c[2].0 + b3 * c[3].0,
        b0 * c[0].1 + b1 * c[1].1 + b2 * c[2].1 + b3 * c[3].1,
    )
}

fn bezier_d1(c: &Cubic, t: f64) -> P {
    let s = 1.0 - t;
    let d = |a: P, b: P| sub(b, a);
    add(
        add(mul(d(c[0], c[1]), 3.0 * s * s), mul(d(c[1], c[2]), 6.0 * s * t)),
        mul(d(c[2], c[3]), 3.0 * t * t),
    )
}

fn bezier_d2(c: &Cubic, t: f64) -> P {
    let a = add(sub(c[2], mul(c[1], 2.0)), c[0]);
    let b = add(sub(c[3], mul(c[2], 2.0)), c[1]);
    add(mul(a, 6.0 * (1.0 - t)), mul(b, 6.0 * t))
}

/// Parameters by distance along the points.
fn chord_params(d: &[P]) -> Vec<f64> {
    let mut u = vec![0.0; d.len()];
    for i in 1..d.len() {
        u[i] = u[i - 1] + dist(d[i], d[i - 1]);
    }
    let total = u.last().copied().unwrap_or(0.0);
    if total > 0.0 {
        u.iter_mut().for_each(|v| *v /= total);
    }
    u
}

/// The cubic from the first point to the last, leaving along `t1` and arriving against `t2`,
/// closest to the points at parameters `u` (least squares for the two handle lengths).
fn fit_handles(d: &[P], u: &[f64], t1: P, t2: P) -> Cubic {
    let (first, last) = (d[0], d[d.len() - 1]);
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (&p, &t) in d.iter().zip(u) {
        let s = 1.0 - t;
        let (b0, b1, b2, b3) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
        let a0 = mul(t1, b1);
        let a1 = mul(t2, b2);
        c00 += dot(a0, a0);
        c01 += dot(a0, a1);
        c11 += dot(a1, a1);
        let rest = sub(p, add(mul(first, b0 + b1), mul(last, b2 + b3)));
        x0 += dot(a0, rest);
        x1 += dot(a1, rest);
    }
    let det = c00 * c11 - c01 * c01;
    let span = dist(first, last);
    let (mut al, mut ar) = if det.abs() > 1e-12 {
        ((x0 * c11 - x1 * c01) / det, (c00 * x1 - c01 * x0) / det)
    } else {
        (0.0, 0.0)
    };
    let eps = 1e-6 * span;
    if al < eps || ar < eps || al > 2.0 * span || ar > 2.0 * span {
        al = span / 3.0;
        ar = span / 3.0;
    }
    [first, add(first, mul(t1, al)), add(last, mul(t2, ar)), last]
}

/// The largest squared distance from a point to the curve at its parameter, and its index.
fn worst(d: &[P], c: &Cubic, u: &[f64]) -> (f64, usize) {
    let mut out = (0.0, d.len() / 2);
    for i in 1..d.len().saturating_sub(1) {
        let e = sub(bezier(c, u[i]), d[i]);
        let e = dot(e, e);
        if e >= out.0 {
            out = (e, i);
        }
    }
    out
}

/// Better parameters: one Newton step each towards the closest point of the curve.
fn reparameterize(d: &[P], c: &Cubic, u: &mut [f64]) {
    for (p, t) in d.iter().zip(u.iter_mut()) {
        let q = sub(bezier(c, *t), *p);
        let q1 = bezier_d1(c, *t);
        let q2 = bezier_d2(c, *t);
        let num = dot(q, q1);
        let den = dot(q1, q1) + dot(q, q2);
        if den.abs() > 1e-12 {
            *t = (*t - num / den).clamp(0.0, 1.0);
        }
    }
}

/// The most one cubic may turn (degrees between its end directions).
const MAX_TURN: f64 = 100.0;

/// Cubics through the points `d` (ends fixed), within `tol` of each, appended to `out`.
fn fit_cubics(d: &[P], t1: P, t2: P, tol: f64, depth: u32, out: &mut Vec<Cubic>) {
    let n = d.len();
    if n < 2 {
        return;
    }
    let (first, last) = (d[0], d[n - 1]);
    if n == 2 {
        let l = dist(first, last) / 3.0;
        out.push([first, add(first, mul(t1, l)), add(last, mul(t2, l)), last]);
        return;
    }
    // One cubic turns at most about a quarter circle, so curves stay easy to edit (a circle
    // gets four points, as Fireworks' ellipses have); past that, split in the middle.
    let turn = dot(t1, mul(t2, -1.0)).clamp(-1.0, 1.0).acos().to_degrees();
    if turn > MAX_TURN && n >= 5 && depth <= 40 {
        let mid = n / 2;
        let mut tc = unit(sub(d[mid - 1], d[mid + 1]));
        if tc == (0.0, 0.0) {
            tc = unit(sub(d[mid - 1], d[mid]));
        }
        fit_cubics(&d[..=mid], t1, tc, tol, depth + 1, out);
        fit_cubics(&d[mid..], mul(tc, -1.0), t2, tol, depth + 1, out);
        return;
    }
    let mut u = chord_params(d);
    let mut c = fit_handles(d, &u, t1, t2);
    let (mut err, mut split) = worst(d, &c, &u);
    let limit = tol * tol;
    if err > limit && err < 16.0 * limit {
        for _ in 0..6 {
            reparameterize(d, &c, &mut u);
            c = fit_handles(d, &u, t1, t2);
            (err, split) = worst(d, &c, &u);
            if err <= limit {
                break;
            }
        }
    }
    if err <= limit || depth > 40 {
        out.push(c);
        return;
    }
    let split = split.clamp(1, n - 2);
    let mut tc = unit(sub(d[split - 1], d[split + 1]));
    if tc == (0.0, 0.0) {
        tc = unit(sub(d[split - 1], d[split]));
    }
    fit_cubics(&d[..=split], t1, tc, tol, depth + 1, out);
    fit_cubics(&d[split..], mul(tc, -1.0), t2, tol, depth + 1, out);
}

/// A cubic that keeps close to its chord becomes a straight line.
fn straighten(c: &mut Cubic) {
    let chord = sub(c[3], c[0]);
    let l = len(chord);
    if l < 1e-9 {
        return;
    }
    let dir = mul(chord, 1.0 / l);
    let off = |p: P| {
        let v = sub(p, c[0]);
        let along = dot(v, dir);
        let across = (v.0 * dir.1 - v.1 * dir.0).abs();
        across < 0.15 && along > -0.1 * l && along < 1.1 * l
    };
    if off(c[1]) && off(c[2]) {
        c[1] = c[0];
        c[2] = c[3];
    }
}

/// One loop of the outline as Bézier nodes.
fn fit_loop(raw: &[P], binary: bool, opts: &TraceOptions) -> Vec<Node> {
    let n = raw.len();
    if n < 3 {
        return Vec::new();
    }
    // A third of the rounds: the runs' middles already lie on a hard mask's edge, and an
    // anti-aliased outline is accurate as it is.
    let rounds = (opts.smoothing.min(1000) as usize).div_ceil(3);
    let tol = opts.tolerance.max(0.05);
    let cs = corners(raw, opts.corner_angle);
    let mut cubics: Vec<Cubic> = Vec::new();
    if cs.is_empty() {
        // A smooth loop: two halves, joined smoothly at both ends.
        let mut pts = if binary { run_midpoints_closed(raw) } else { raw.to_vec() };
        if pts.len() < 3 {
            pts = raw.to_vec();
        }
        let n = pts.len();
        smooth_closed(&mut pts, rounds);
        let half = n / 2;
        let tangent = |i: usize| unit(sub(pts[(i + 1) % n], pts[(i + n - 1) % n]));
        let (ta, tb) = (tangent(0), tangent(half));
        let first: Vec<P> = pts[..=half].to_vec();
        let second: Vec<P> = pts[half..].iter().copied().chain(std::iter::once(pts[0])).collect();
        fit_cubics(&first, ta, mul(tb, -1.0), tol, 0, &mut cubics);
        fit_cubics(&second, tb, mul(ta, -1.0), tol, 0, &mut cubics);
    } else {
        // Arc length to the next and previous corner, for how far a corner may look.
        let along = |a: usize, b: usize| {
            let mut s = 0.0;
            let mut i = a;
            while i != b {
                s += dist(raw[i], raw[(i + 1) % n]);
                i = (i + 1) % n;
            }
            s
        };
        let m = cs.len();
        let gaps: Vec<f64> = (0..m)
            .map(|k| {
                let (a, b) = (cs[k], cs[(k + 1) % m]);
                if m == 1 { perimeter(raw) } else { along(a, b) }
            })
            .collect();
        let sharp: Vec<Option<P>> = (0..m)
            .map(|k| sharpen(raw, cs[k], gaps[(k + m - 1) % m] / 2.0, gaps[k] / 2.0))
            .collect();
        for k in 0..m {
            let (a, b) = (cs[k], cs[(k + 1) % m]);
            let mut seg = vec![sharp[k].unwrap_or(raw[a])];
            let mut i = (a + 1) % n;
            let mut walked = 0.0;
            let gap = gaps[k];
            while i != b {
                walked += dist(raw[(i + n - 1) % n], raw[i]);
                // A sharpened corner replaces the cut corner points next to it.
                let near_a = sharp[k].is_some() && walked < 0.8;
                let near_b = sharp[(k + 1) % m].is_some() && gap - walked < 0.8;
                if !near_a && !near_b {
                    seg.push(raw[i]);
                }
                i = (i + 1) % n;
            }
            seg.push(sharp[(k + 1) % m].unwrap_or(raw[b]));
            if binary {
                seg = run_midpoints_open(&seg);
            }
            smooth_open(&mut seg, rounds);
            let t1 = end_tangent(&seg, false);
            let t2 = end_tangent(&seg, true);
            fit_cubics(&seg, t1, t2, tol, 0, &mut cubics);
        }
    }
    cubics.iter_mut().for_each(straighten);
    let k = cubics.len();
    (0..k)
        .map(|j| Node {
            pt: cubics[j][0],
            succ: cubics[j][1],
            pred: cubics[(j + k - 1) % k][2],
        })
        .collect()
}

/// Length of a closed polyline.
fn perimeter(pts: &[P]) -> f64 {
    let n = pts.len();
    (0..n).map(|i| dist(pts[i], pts[(i + 1) % n])).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask(w: u32, h: u32, f: impl Fn(f64, f64) -> u8) -> Mask {
        let mut m = Mask::new(w, h);
        for y in 0..h {
            for x in 0..w {
                m.set(x as i64, y as i64, f(x as f64 + 0.5, y as f64 + 0.5));
            }
        }
        m
    }

    /// Fill traced contours back into a hard mask (pixel centres, even-odd), by sampling each
    /// cubic finely.
    fn refill(cs: &[Vec<Node>], w: u32, h: u32) -> Mask {
        let polys: Vec<Vec<P>> = cs
            .iter()
            .map(|c| {
                let k = c.len();
                let mut out = Vec::new();
                for j in 0..k {
                    let (a, b) = (c[j], c[(j + 1) % k]);
                    let cubic = [a.pt, a.succ, b.pred, b.pt];
                    for s in 0..32 {
                        out.push(bezier(&cubic, s as f64 / 32.0));
                    }
                }
                out
            })
            .collect();
        mask(w, h, |x, y| {
            let mut inside = false;
            for p in &polys {
                let n = p.len();
                for i in 0..n {
                    let (a, b) = (p[i], p[(i + 1) % n]);
                    if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0) {
                        inside = !inside;
                    }
                }
            }
            if inside { 255 } else { 0 }
        })
    }

    fn differ(a: &Mask, b: &Mask) -> usize {
        a.data().iter().zip(b.data()).filter(|(x, y)| (**x >= 128) != (**y >= 128)).count()
    }

    /// Passing over the plain parts finds the same outline, also where stretches meet.
    #[test]
    fn plain_parts_are_skipped_without_a_trace() {
        let mut seed = 7u32;
        let mut random = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed >> 8
        };
        for w in [1, 2, 63, 64, 65, 66, 128, 129, 200] {
            for kind in 0..6 {
                let mut m = Mask::new(w, 40);
                let (cx, cy, r) = (f64::from(random() % w), f64::from(random() % 40), f64::from(random() % 90) + 3.0);
                for y in 0..40 {
                    for x in 0..i64::from(w) {
                        let d = (x as f64 - cx).hypot(y as f64 - cy);
                        let v = match kind {
                            0 => 255,
                            // Soft and hard discs, a hole, stripes, and a few single pixels.
                            1 => ((r - d) * 60.0).clamp(0.0, 255.0) as u8,
                            2 => if d < r { 255 } else { 0 },
                            3 => if d < r { 0 } else { 255 },
                            4 => if x % 64 < 32 { 200 } else { 100 },
                            _ => if random() % 97 == 0 { 255 } else { 0 },
                        };
                        m.set(x, y, v);
                    }
                }
                assert!(outline(&m, true) == outline(&m, false), "{w} wide, kind {kind}");
            }
        }
        assert!(outline(&Mask::new(0, 0), true).is_empty());
    }

    #[test]
    fn rectangle_gives_four_exact_corners() {
        let m = mask(30, 20, |x, y| if (5.0..25.0).contains(&x) && (4.0..16.0).contains(&y) { 255 } else { 0 });
        let cs = trace(&m, &TraceOptions::default());
        assert_eq!(cs.len(), 1);
        let mut pts: Vec<(f64, f64)> = cs[0].iter().map(|n| n.pt).collect();
        pts.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(pts.len(), 4, "{:?}", cs[0]);
        for (p, q) in pts.iter().zip([(5.0, 4.0), (5.0, 16.0), (25.0, 4.0), (25.0, 16.0)]) {
            assert!(dist(*p, q) < 1e-6, "{p:?} vs {q:?}");
        }
        // Straight sides: retracted handles.
        assert!(cs[0].iter().all(|n| n.pred == n.pt && n.succ == n.pt));
        assert_eq!(differ(&m, &refill(&cs, 30, 20)), 0);
    }

    #[test]
    fn hard_circle_is_a_few_smooth_nodes() {
        let m = mask(60, 60, |x, y| if (x - 30.0).hypot(y - 30.0) <= 20.0 { 255 } else { 0 });
        let cs = trace(&m, &TraceOptions::default());
        assert_eq!(cs.len(), 1);
        let c = &cs[0];
        assert!(c.len() >= 4 && c.len() <= 10, "{} nodes", c.len());
        // Every node smooth: handles on one line through the node.
        for n in c {
            let (a, b) = (sub(n.pt, n.pred), sub(n.succ, n.pt));
            let cr = (a.0 * b.1 - a.1 * b.0) / (len(a) * len(b)).max(1e-9);
            assert!(cr.abs() < 0.05, "corner at {:?}", n.pt);
        }
        // Points close to the true circle (radius 20 at the pixel edge, within a pixel).
        for n in c {
            assert!((dist(n.pt, (30.0, 30.0)) - 20.0).abs() < 0.8, "{:?}", n.pt);
        }
        assert!(differ(&m, &refill(&cs, 60, 60)) < 20);
    }

    #[test]
    fn anti_aliased_circle_follows_the_edge_closely() {
        // 4 x 4 coverage of a circle of radius 15.3 at (25.2, 24.7).
        let m = mask(50, 50, |x, y| {
            let mut n = 0;
            for j in 0..4 {
                for i in 0..4 {
                    let (sx, sy) = (x - 0.5 + (i as f64 + 0.5) / 4.0, y - 0.5 + (j as f64 + 0.5) / 4.0);
                    if (sx - 25.2).hypot(sy - 24.7) <= 15.3 {
                        n += 1;
                    }
                }
            }
            (n * 255 / 16) as u8
        });
        let cs = trace(&m, &TraceOptions::default());
        assert_eq!(cs.len(), 1);
        for n in &cs[0] {
            let r = dist(n.pt, (25.2, 24.7));
            assert!((r - 15.3).abs() < 0.3, "{:?} at radius {r}", n.pt);
        }
        for j in 0..cs[0].len() {
            let (a, b) = (cs[0][j], cs[0][(j + 1) % cs[0].len()]);
            let mid = bezier(&[a.pt, a.succ, b.pred, b.pt], 0.5);
            assert!((dist(mid, (25.2, 24.7)) - 15.3).abs() < 0.4);
        }
    }

    #[test]
    fn holes_and_islands_are_contours_and_specks_go() {
        let m = mask(60, 40, |x, y| {
            let ring = (6.0..=15.0).contains(&(x - 20.0).hypot(y - 20.0));
            let island = (40.0..55.0).contains(&x) && (5.0..30.0).contains(&y);
            let speck = x > 57.0 && x < 58.0 && y > 35.0 && y < 36.0;
            if ring || island || speck { 255 } else { 0 }
        });
        let cs = trace(&m, &TraceOptions::default());
        assert_eq!(cs.len(), 3, "outer ring, hole, island");
        let refilled = refill(&cs, 60, 40);
        // All but the dropped speck comes back.
        assert!(differ(&m, &refilled) <= 1 + 30, "{}", differ(&m, &refilled));
        assert_eq!(refilled.get(20, 20), 0, "the hole stays open");
    }

    #[test]
    fn half_selected_pixels_count_from_128() {
        let m = mask(20, 20, |x, y| if (5.0..15.0).contains(&x) && (5.0..15.0).contains(&y) { 128 } else { 0 });
        assert_eq!(trace(&m, &TraceOptions::default()).len(), 1);
        let m = mask(20, 20, |x, y| if (5.0..15.0).contains(&x) && (5.0..15.0).contains(&y) { 127 } else { 0 });
        assert!(trace(&m, &TraceOptions::default()).is_empty());
    }

    #[test]
    fn diagonal_staircase_becomes_one_straight_side() {
        // A right triangle with a 45-degree hypotenuse of pixel steps.
        let m = mask(40, 40, |x, y| if x > 4.0 && y > 4.0 && x + y < 40.0 { 255 } else { 0 });
        let cs = trace(&m, &TraceOptions::default());
        assert_eq!(cs.len(), 1);
        assert!(cs[0].len() <= 5, "{} nodes: {:?}", cs[0].len(), cs[0]);
    }

    #[test]
    fn options_trade_points_for_closeness() {
        let m = mask(120, 120, |x, y| {
            let (dx, dy) = (x - 60.0, y - 60.0);
            let a = dy.atan2(dx);
            if dx.hypot(dy) < 40.0 + 8.0 * (3.0 * a).sin() { 255 } else { 0 }
        });
        let o = Outline::new(&m);
        let count = |opts: TraceOptions| o.fit(&opts).iter().map(Vec::len).sum::<usize>();
        let fine = count(TraceOptions { tolerance: 0.15, ..Default::default() });
        let normal = count(TraceOptions::default());
        let coarse = count(TraceOptions { tolerance: 2.0, ..Default::default() });
        assert!(fine > normal && normal > coarse, "{fine} {normal} {coarse}");
        // Every turn a corner: more points than none.
        let cornery = count(TraceOptions { corner_angle: 10.0, ..Default::default() });
        assert!(cornery > normal, "{cornery} {normal}");
        assert_eq!(o.fit(&TraceOptions::default()), trace(&m, &TraceOptions::default()));
        // A big enough speck size drops everything.
        assert!(o.fit(&TraceOptions { min_area: 1e6, ..Default::default() }).is_empty());
    }

    #[test]
    fn extreme_options_still_give_paths() {
        let m = mask(80, 80, |x, y| if (x - 40.0).hypot(y - 30.0) < 25.0 || (10.0..70.0).contains(&x) && (50.0..60.0).contains(&y) { 255 } else { 0 });
        let o = Outline::new(&m);
        for opts in [
            TraceOptions { tolerance: 100.0, ..Default::default() },
            TraceOptions { smoothing: 200, ..Default::default() },
            TraceOptions { corner_angle: 1.0, ..Default::default() },
            TraceOptions { tolerance: 0.05, corner_angle: 180.0, smoothing: 0, min_area: 0.0 },
        ] {
            let cs = o.fit(&opts);
            assert_eq!(cs.len(), 1, "{opts:?}");
            assert!(cs[0].iter().all(|n| [n.pt, n.pred, n.succ].iter().all(|p| p.0.is_finite() && p.1.is_finite())), "{opts:?}");
        }
    }

    #[test]
    fn shallow_stair_steps_make_no_close_pairs() {
        // A wide blob whose flat bottom is a long, shallow staircase: no node at every step.
        let m = mask(300, 220, |x, y| {
            let (dx, dy) = ((x - 150.0) / 110.0, (y - 110.0) / 80.0);
            if dx.hypot(dy) < 0.8 + 0.12 * (3.0 * dy.atan2(dx)).sin() { 255 } else { 0 }
        });
        let cs = trace(&m, &TraceOptions::default());
        assert_eq!(cs.len(), 1);
        let c = &cs[0];
        assert!(c.len() <= 16, "{} nodes", c.len());
        for j in 0..c.len() {
            let gap = dist(c[j].pt, c[(j + 1) % c.len()].pt);
            assert!(gap > 8.0, "nodes {:?} and {:?} only {gap:.1} px apart", c[j].pt, c[(j + 1) % c.len()].pt);
        }
    }

    #[test]
    fn empty_mask_traces_nothing() {
        assert!(trace(&Mask::new(10, 10), &TraceOptions::default()).is_empty());
        assert!(trace(&Mask::new(0, 0), &TraceOptions::default()).is_empty());
    }
}
