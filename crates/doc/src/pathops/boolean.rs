//! Boolean operations on Bezier paths, keeping their curves ("arrangement and classification"):
//!
//! 1. Collect both operands' segments (open contours closed implicitly for the area).
//! 2. Pairwise intersections: line × line analytically, collinear overlaps included; otherwise
//!    recursive halving with a bounds test (a budget against coincident curves). Every segment
//!    is split at all its intersection parameters.
//! 3. **Placing** new intersection nodes: an original node within 0.015 px is preferred, else a
//!    grid of 0.005 px; the neighbouring handles move by the same amount.
//! 4. Nodes within 10⁻⁶ merge; coincident pieces count once.
//! 5. Classification on the **unsnapped** piece: test points ±10⁻⁴ off its middle, square to it,
//!    their winding numbers from exact curve-ray intersections, each operand by its fill rule.
//! 6. The pieces with the result's inside on their left are kept and chained (the sharpest left
//!    turn where several meet).
//!
//! The result: contours all the same way round, not overlapping (inside on the left, in the
//! mathematical sense).
//!
//! The 0.005 px grid and the 0.015 px snap are FirePixel's measurements of Fireworks' own path
//! operations, not yet checked in FireCraft.

use std::collections::{HashMap, HashSet};

use firecraft_stroke::support::geom::Vec2;

use super::bezier::CubicBez;
use super::geom::{Contour, Node, dline, line_line, quad_roots};

/// Nodes this close merge (document pixels).
pub const SNAP: f64 = 1e-6;
/// Intersection parameters this close to 0 or 1 count as the ends.
pub const T_EPS: f64 = 1e-9;
/// How far the classification's test points are from a piece.
pub const OFFSET: f64 = 1e-4;
/// The grid new intersection nodes are put on.
pub const GRID: f64 = 0.005;
/// How near an original node draws a new one to it (3 × 0.005).
pub const NODE_SNAP: f64 = 0.015;

/// A boolean operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoolOp {
    /// A ∪ B.
    Union,
    /// A ∩ B.
    Intersect,
    /// A − B (B punched out of A).
    Subtract,
    /// A XOR B.
    Xor,
}

impl BoolOp {
    fn apply(self, a: bool, b: bool) -> bool {
        match self {
            BoolOp::Union => a || b,
            BoolOp::Intersect => a && b,
            BoolOp::Subtract => a && !b,
            BoolOp::Xor => a != b,
        }
    }
}

/// What counts as inside a region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FillRule {
    /// Even-odd (`EOFb = 1`).
    EvenOdd,
    /// Winding number not 0.
    NonZero,
    /// Winding number above 0.
    Positive,
}

/// An area: contours and a fill rule (open contours closed implicitly).
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    pub contours: Vec<Contour>,
    pub rule: FillRule,
    segs: Vec<CubicBez>,
    boxes: Vec<[f64; 4]>,
}

fn hull(s: &CubicBez) -> [f64; 4] {
    let b = s.hull_bounds();
    [b.min.x, b.min.y, b.max.x, b.max.y]
}

impl Region {
    /// A region of `contours` (those with fewer than 2 nodes left out).
    pub fn new(contours: Vec<Contour>, rule: FillRule) -> Self {
        let contours: Vec<Contour> = contours.into_iter().filter(|c| c.nodes.len() >= 2).collect();
        let mut segs = Vec::new();
        for c in &contours {
            segs.extend(c.segments());
            if !c.closed
                && let (Some(last), Some(first)) = (c.nodes.last(), c.nodes.first())
            {
                let (a, b) = (last.anchor, first.anchor);
                segs.push(CubicBez::new(a, a, b, b));
            }
        }
        let boxes = segs.iter().map(hull).collect();
        Self {
            contours,
            rule,
            segs,
            boxes,
        }
    }

    /// A region by the even-odd rule, or else the nonzero one (`EOFb`).
    pub fn with_eof(contours: Vec<Contour>, even_odd: bool) -> Self {
        Self::new(contours, if even_odd { FillRule::EvenOdd } else { FillRule::NonZero })
    }

    /// No area at all.
    pub fn empty() -> Self {
        Self::new(Vec::new(), FillRule::EvenOdd)
    }

    /// The winding number at `p`, from exact curve-ray intersections.
    pub fn winding(&self, p: Vec2) -> i32 {
        let mut w = 0;
        for (s, b) in self.segs.iter().zip(&self.boxes) {
            if p.y < b[1] || p.y > b[3] || b[2] < p.x {
                continue;
            }
            w += ray_crossings(s, p.x, p.y);
        }
        w
    }

    /// Whether `p` is inside.
    pub fn contains(&self, p: Vec2) -> bool {
        let w = self.winding(p);
        match self.rule {
            FillRule::EvenOdd => w & 1 == 1,
            FillRule::NonZero => w != 0,
            FillRule::Positive => w > 0,
        }
    }
}

/// The signed number of times the ray from (x, y) to (+∞, y) crosses the segment (half-open:
/// `[ymin, ymax)`).
fn ray_crossings(seg: &CubicBez, x: f64, y: f64) -> i32 {
    if seg.is_line() {
        let (a, b) = (seg.p0, seg.p3);
        if (a.y <= y && y < b.y) || (b.y <= y && y < a.y) {
            let xi = a.x + (y - a.y) * (b.x - a.x) / (b.y - a.y);
            if xi > x {
                return if b.y > a.y { 1 } else { -1 };
            }
        }
        return 0;
    }
    let (p0, p1, p2, p3) = (seg.p0, seg.p1, seg.p2, seg.p3);
    let a = -p0.y + 3.0 * p1.y - 3.0 * p2.y + p3.y;
    let b = 2.0 * (p0.y - 2.0 * p1.y + p2.y);
    let c = p1.y - p0.y;
    // The curve split where it turns in y, each part crossing the ray once at most.
    let mut ts = vec![0.0];
    ts.extend(quad_roots(a, b, c));
    ts.push(1.0);
    ts.sort_by(f64::total_cmp);
    ts.dedup();
    let mut w = 0;
    for pair in ts.windows(2) {
        let (t0, t1) = (pair[0], pair[1]);
        let ya = seg.eval(t0).y;
        let yb = seg.eval(t1).y;
        if !((ya <= y && y < yb) || (yb <= y && y < ya)) {
            continue;
        }
        let (mut lo, mut hi) = (t0, t1);
        let up = yb > ya;
        for _ in 0..60 {
            let m = (lo + hi) / 2.0;
            if (seg.eval(m).y < y) == up {
                lo = m;
            } else {
                hi = m;
            }
        }
        if seg.eval((lo + hi) / 2.0).x > x {
            w += if up { 1 } else { -1 };
        }
    }
    w
}

/// Where two lines lie on one another: the other's ends as parameters on each.
fn collinear_overlap(s1: &CubicBez, s2: &CubicBez) -> (Vec<f64>, Vec<f64>) {
    let (a, b, c, d) = (s1.p0, s1.p3, s2.p0, s2.p3);
    let (rx, ry) = (b.x - a.x, b.y - a.y);
    let (sx, sy) = (d.x - c.x, d.y - c.y);
    let l1 = rx * rx + ry * ry;
    let l2 = sx * sx + sy * sy;
    if l1 < 1e-18 || l2 < 1e-18 {
        return (Vec::new(), Vec::new());
    }
    for p in [c, d] {
        if ((p.x - a.x) * ry - (p.y - a.y) * rx).abs() / l1.sqrt() > SNAP {
            return (Vec::new(), Vec::new());
        }
    }
    let u: Vec<f64> = [c, d]
        .iter()
        .map(|p| ((p.x - a.x) * rx + (p.y - a.y) * ry) / l1)
        .filter(|t| T_EPS < *t && *t < 1.0 - T_EPS)
        .collect();
    let v: Vec<f64> = [a, b]
        .iter()
        .map(|p| ((p.x - c.x) * sx + (p.y - c.y) * sy) / l2)
        .filter(|t| T_EPS < *t && *t < 1.0 - T_EPS)
        .collect();
    (u, v)
}

/// The halvings left before giving up (coincident curves never stop overlapping).
struct Budget(i64);

/// The intersections of `s1` and `s2` (the parts `t1` and `t2` of the original segments) into
/// `out` by halving the larger until both are lines or tiny. `Err` when the budget runs out.
fn curve_x(
    (s1, t1): (&CubicBez, (f64, f64)),
    (s2, t2): (&CubicBez, (f64, f64)),
    out: &mut Vec<(f64, f64)>,
    depth: u32,
    budget: &mut Budget,
) -> Result<(), ()> {
    budget.0 -= 1;
    if budget.0 < 0 {
        return Err(());
    }
    let (b1, b2) = (hull(s1), hull(s2));
    let tol = 1e-9;
    if b1[0] > b2[2] + tol || b2[0] > b1[2] + tol || b1[1] > b2[3] + tol || b2[1] > b1[3] + tol {
        return Ok(());
    }
    let (l1, l2) = (s1.is_line(), s2.is_line());
    // Line × curve: a curve piece whose control points all lie on one side of the line can't
    // cross it (the bounds test alone lets almost everything through for slanted lines and
    // exhausts the budget).
    if l1 != l2 {
        let (line, curve) = if l1 { (s1, s2) } else { (s2, s1) };
        let (a, b) = (line.p0, line.p3);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let len = (dx * dx + dy * dy).sqrt();
        if len > 0.0 {
            let side = |p: Vec2| ((p.x - a.x) * dy - (p.y - a.y) * dx) / len;
            let d = [side(curve.p0), side(curve.p1), side(curve.p2), side(curve.p3)];
            if d.iter().all(|&v| v > tol) || d.iter().all(|&v| v < -tol) {
                return Ok(());
            }
        }
    }
    if l1 && l2 {
        if let Some((u, v)) = line_line(s1.p0, s1.p3, s2.p0, s2.p3) {
            out.push((t1.0 + (t1.1 - t1.0) * u, t2.0 + (t2.1 - t2.0) * v));
        }
        return Ok(());
    }
    let size1 = (b1[2] - b1[0]).max(b1[3] - b1[1]);
    let size2 = (b2[2] - b2[0]).max(b2[3] - b2[1]);
    let small1 = !l1 && size1 < 1e-7;
    let small2 = !l2 && size2 < 1e-7;
    if ((small1 || l1) && (small2 || l2)) || depth > 60 {
        let param = |s: &CubicBez, t: (f64, f64), small: bool, other: Vec2| -> Option<f64> {
            if !small && s.is_line() {
                let (a, b) = (s.p0, s.p3);
                let (dx, dy) = (b.x - a.x, b.y - a.y);
                let mut l2 = dx * dx + dy * dy;
                if l2 == 0.0 {
                    l2 = 1.0;
                }
                let u = ((other.x - a.x) * dx + (other.y - a.y) * dy) / l2;
                if !(-1e-9..=1.0 + 1e-9).contains(&u) {
                    return None;
                }
                return Some(t.0 + (t.1 - t.0) * u.clamp(0.0, 1.0));
            }
            Some((t.0 + t.1) / 2.0)
        };
        let p1 = (!l1).then(|| s1.eval(0.5));
        let p2 = (!l2).then(|| s2.eval(0.5));
        let Some(rf) = p1.or(p2) else { return Ok(()) };
        if let (Some(q), None) = (p1, p2)
            && dline(q, s2.p0, s2.p3) > 1e-6
        {
            return Ok(());
        }
        if let (None, Some(q)) = (p1, p2)
            && dline(q, s1.p0, s1.p3) > 1e-6
        {
            return Ok(());
        }
        if let (Some(u), Some(v)) = (param(s1, t1, small1, rf), param(s2, t2, small2, rf)) {
            out.push((u, v));
        }
        return Ok(());
    }
    if !l1 && (l2 || size1 >= size2) {
        let (a, b) = s1.split(0.5);
        let m = (t1.0 + t1.1) / 2.0;
        curve_x((&a, (t1.0, m)), (s2, t2), out, depth + 1, budget)?;
        curve_x((&b, (m, t1.1)), (s2, t2), out, depth + 1, budget)?;
    } else {
        let (a, b) = s2.split(0.5);
        let m = (t2.0 + t2.1) / 2.0;
        curve_x((s1, t1), (&a, (t2.0, m)), out, depth + 1, budget)?;
        curve_x((s1, t1), (&b, (m, t2.1)), out, depth + 1, budget)?;
    }
    Ok(())
}

/// Where two segments meet, as parameters `(u, v)` on each; `None` where only the other one is
/// split (coincident pieces).
pub fn intersections(s1: &CubicBez, s2: &CubicBez) -> Vec<(Option<f64>, Option<f64>)> {
    // The same curve, either way round (an emoji's layers often share outlines): they meet only
    // at their ends, and halving them would only run out the budget.
    if same_curve(s1, s2) || same_curve(s1, &s2.reversed()) {
        return Vec::new();
    }
    if s1.is_line() && s2.is_line() {
        let (u, v) = collinear_overlap(s1, s2);
        if !u.is_empty() || !v.is_empty() {
            return u
                .into_iter()
                .map(|t| (Some(t), None))
                .chain(v.into_iter().map(|t| (None, Some(t))))
                .collect();
        }
    }
    let mut out = Vec::new();
    let mut budget = Budget(20000);
    if curve_x((s1, (0.0, 1.0)), (s2, (0.0, 1.0)), &mut out, 0, &mut budget).is_err() {
        // Coincident curves: split each where the other ends on it.
        let mut res = Vec::new();
        for p in [s2.p0, s2.p3] {
            let n = s1.nearest(p, 16);
            if n.distance < 1e-5 {
                res.push((Some(n.t), None));
            }
        }
        for p in [s1.p0, s1.p3] {
            let n = s2.nearest(p, 16);
            if n.distance < 1e-5 {
                res.push((None, Some(n.t)));
            }
        }
        return res;
    }
    out.into_iter().map(|(u, v)| (Some(u), Some(v))).collect()
}

/// Whether `a` and `b` have the same control points (within [`SNAP`]).
fn same_curve(a: &CubicBez, b: &CubicBez) -> bool {
    let near = |p: Vec2, q: Vec2| (p.x - q.x).abs() <= SNAP && (p.y - q.y).abs() <= SNAP;
    near(a.p0, b.p0) && near(a.p1, b.p1) && near(a.p2, b.p2) && near(a.p3, b.p3)
}

/// `ts` sorted, those within 10⁻⁷ of the one before left out.
fn cluster(ts: &mut [f64]) -> Vec<f64> {
    ts.sort_by(f64::total_cmp);
    let mut out: Vec<f64> = Vec::new();
    for &t in ts.iter() {
        if out.last().is_none_or(|l| t - l > 1e-7) {
            out.push(t);
        }
    }
    out
}

/// Rounded half to even, as a grid cell.
fn round_cell(v: f64) -> i64 {
    let r = v.round_ties_even();
    if r.is_finite() { r.clamp(-9e15, 9e15) as i64 } else { 0 }
}

fn floor_cell(v: f64) -> i64 {
    let r = v.floor();
    if r.is_finite() { r.clamp(-9e15, 9e15) as i64 } else { 0 }
}

/// `p` put on a grid of `grid`: `floor(p / grid + 0.5) · grid`.
pub fn snap_to_grid(p: Vec2, grid: f64) -> Vec2 {
    Vec2::new(
        floor_cell(p.x / grid + 0.5) as f64 * grid,
        floor_cell(p.y / grid + 0.5) as f64 * grid,
    )
}

/// `a op b` (new nodes on a grid of `grid`; 0: none): closed contours with the inside on their
/// left (mathematically).
pub fn boolean(a: &Region, b: &Region, op: BoolOp, grid: f64) -> Vec<Contour> {
    boolean_with(a, b, &|x, y| op.apply(x, y), grid)
}

/// The union of `shapes`, each one by its own fill rule, however they're drawn round: contours
/// with the inside on their left. (Each shape is made one way round first, so that they all
/// count alike, then the lot is united at once.)
pub fn union_all(shapes: Vec<(Vec<Contour>, FillRule)>, grid: f64) -> Vec<Contour> {
    let empty = Region::empty();
    let all: Vec<Contour> = shapes
        .into_iter()
        .flat_map(|(contours, rule)| boolean(&Region::new(contours, rule), &empty, BoolOp::Union, grid))
        .collect();
    boolean(&Region::new(all, FillRule::NonZero), &empty, BoolOp::Union, grid)
}

/// Where each of `segs` meets the others, as parameters on it (its ends left out).
fn crossings(segs: &[CubicBez]) -> Vec<Vec<f64>> {
    let n = segs.len();
    let mut cuts: Vec<Vec<f64>> = vec![Vec::new(); n];
    let boxes: Vec<[f64; 4]> = segs.iter().map(hull).collect();
    // Swept left to right: only segments whose boxes overlap are tested.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| boxes[i][0].total_cmp(&boxes[j][0]));
    let inner = |t: f64| T_EPS < t && t < 1.0 - T_EPS;
    for (ii, &i) in order.iter().enumerate() {
        let bi = boxes[i];
        for &j in &order[ii + 1..] {
            let bj = boxes[j];
            if bj[0] > bi[2] + SNAP {
                break;
            }
            if bj[1] > bi[3] + SNAP || bi[1] > bj[3] + SNAP {
                continue;
            }
            for (u, v) in intersections(&segs[i], &segs[j]) {
                cuts[i].extend(u.filter(|&u| inner(u)));
                cuts[j].extend(v.filter(|&v| inner(v)));
            }
        }
    }
    cuts
}

/// Like [`boolean`] with any combination `f(inside a, inside b)`.
pub fn boolean_with(a: &Region, b: &Region, f: &dyn Fn(bool, bool) -> bool, grid: f64) -> Vec<Contour> {
    let segs: Vec<CubicBez> = a.segs.iter().chain(&b.segs).filter(|s| !s.is_degenerate()).copied().collect();
    let mut cuts = crossings(&segs);
    // The original nodes (segment ends), for new ones to snap to.
    let mut origs: HashMap<(i64, i64), Vec<Vec2>> = HashMap::new();
    for s in &segs {
        for p in [s.p0, s.p3] {
            origs
                .entry((round_cell(p.x / NODE_SNAP), round_cell(p.y / NODE_SNAP)))
                .or_default()
                .push(p);
        }
    }
    let place = |p: Vec2| -> Vec2 {
        let (kx, ky) = (round_cell(p.x / NODE_SNAP), round_cell(p.y / NODE_SNAP));
        let mut best: Option<(f64, Vec2)> = None;
        for dx in [-1, 0, 1] {
            for dy in [-1, 0, 1] {
                for q in origs.get(&(kx + dx, ky + dy)).into_iter().flatten() {
                    if (q.x - p.x).abs() <= NODE_SNAP && (q.y - p.y).abs() <= NODE_SNAP {
                        let d = (q.x - p.x).abs() + (q.y - p.y).abs();
                        if best.is_none_or(|(bd, _)| d < bd) {
                            best = Some((d, *q));
                        }
                    }
                }
            }
        }
        match best {
            Some((_, q)) => q,
            None => snap_to_grid(p, grid),
        }
    };
    // Each segment in pieces: as placed, and as it was (for classifying).
    let mut pieces: Vec<(CubicBez, CubicBez)> = Vec::new();
    for (k, s) in segs.iter().enumerate() {
        let mut ts = vec![0.0];
        ts.extend(cluster(&mut cuts[k]));
        ts.push(1.0);
        for w in ts.windows(2) {
            let (t0, t1) = (w[0], w[1]);
            if t1 - t0 < 1e-12 {
                continue;
            }
            let q = s.subsegment(t0, t1);
            let mut placed = q;
            if grid != 0.0 {
                let (mut p0, mut p1, mut p2, mut p3) = (q.p0, q.p1, q.p2, q.p3);
                if t0 > 0.0 {
                    let n0 = place(p0);
                    let d = n0 - p0;
                    p1 = if p1 == p0 { n0 } else { p1 + d };
                    p0 = n0;
                }
                if t1 < 1.0 {
                    let n3 = place(p3);
                    let d = n3 - p3;
                    p2 = if p2 == p3 { n3 } else { p2 + d };
                    p3 = n3;
                }
                placed = CubicBez::new(p0, p1, p2, p3);
            }
            pieces.push((placed, q));
        }
    }
    // Merge the nodes.
    let mut verts: Vec<Vec2> = Vec::new();
    let mut vgrid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut vid = |p: Vec2, verts: &mut Vec<Vec2>| -> usize {
        let (kx, ky) = (floor_cell(p.x / (SNAP * 4.0)), floor_cell(p.y / (SNAP * 4.0)));
        for dx in [-1, 0, 1] {
            for dy in [-1, 0, 1] {
                for &v in vgrid.get(&(kx + dx, ky + dy)).into_iter().flatten() {
                    let q = verts[v];
                    if (q.x - p.x).abs() <= SNAP && (q.y - p.y).abs() <= SNAP {
                        return v;
                    }
                }
            }
        }
        verts.push(p);
        vgrid.entry((kx, ky)).or_default().push(verts.len() - 1);
        verts.len() - 1
    };
    let mut edges: Vec<(usize, usize, CubicBez, CubicBez)> = Vec::new();
    let mut seen: HashSet<(usize, usize, i64, i64)> = HashSet::new();
    for (s, s_orig) in &pieces {
        let a = vid(s.p0, &mut verts);
        let bb = vid(s.p3, &mut verts);
        let m = s_orig.eval(0.5);
        if a == bb && s.length() < 10.0 * SNAP {
            continue;
        }
        // Coincident pieces once.
        let key = (a.min(bb), a.max(bb), round_cell(m.x / (SNAP * 10.0)), round_cell(m.y / (SNAP * 10.0)));
        if !seen.insert(key) {
            continue;
        }
        let s2 = CubicBez::new(
            verts[a],
            if s.p1 != s.p0 { s.p1 } else { verts[a] },
            if s.p2 != s.p3 { s.p2 } else { verts[bb] },
            verts[bb],
        );
        edges.push((a, bb, s2, *s_orig));
    }
    // Classify on the unsnapped piece.
    let mut kept: Vec<(usize, usize, CubicBez)> = Vec::new();
    for (ea, eb, s, s_orig) in &edges {
        let m = s_orig.eval(0.5);
        let t = s_orig.tangent(0.5);
        let nrm = Vec2::new(-t.y, t.x);
        let l = Vec2::new(m.x + nrm.x * OFFSET, m.y + nrm.y * OFFSET);
        let r = Vec2::new(m.x - nrm.x * OFFSET, m.y - nrm.y * OFFSET);
        let in_l = f(a.contains(l), b.contains(l));
        let in_r = f(a.contains(r), b.contains(r));
        if in_l == in_r {
            continue;
        }
        if in_l {
            kept.push((*ea, *eb, *s));
        } else {
            kept.push((*eb, *ea, s.reversed()));
        }
    }
    chain(&kept)
}

/// The kept pieces (from node, to node, curve) joined into closed contours.
fn chain(kept: &[(usize, usize, CubicBez)]) -> Vec<Contour> {
    let mut out_of: HashMap<usize, Vec<usize>> = HashMap::new();
    for (k, (a, _, _)) in kept.iter().enumerate() {
        out_of.entry(*a).or_default().push(k);
    }
    let mut used = vec![false; kept.len()];
    let mut contours = Vec::new();
    for start in 0..kept.len() {
        if used[start] {
            continue;
        }
        let mut ring: Vec<CubicBez> = Vec::new();
        let mut k = start;
        loop {
            used[k] = true;
            ring.push(kept[k].2);
            let (_, b, s) = kept[k];
            if b == kept[start].0 {
                break;
            }
            let cand: Vec<usize> = out_of
                .get(&b)
                .map(|v| v.iter().copied().filter(|c| !used[*c]).collect())
                .unwrap_or_default();
            match cand.as_slice() {
                [] => break,
                [c] => k = *c,
                _ => {
                    // The sharpest left turn.
                    let din = s.tangent(1.0);
                    let mut best: Option<(f64, usize)> = None;
                    for c in cand {
                        let dout = kept[c].2.tangent(0.0);
                        let ang = (din.x * dout.y - din.y * dout.x).atan2(din.x * dout.x + din.y * dout.y);
                        if best.is_none_or(|(ba, _)| ang > ba) {
                            best = Some((ang, c));
                        }
                    }
                    if let Some((_, c)) = best {
                        k = c;
                    }
                }
            }
        }
        if ring.len() >= 2 || (ring.len() == 1 && !ring[0].is_line()) {
            contours.push(ring_to_contour(&ring));
        }
    }
    contours
}

fn ring_to_contour(ring: &[CubicBez]) -> Contour {
    let n = ring.len();
    let nodes = (0..n)
        .map(|k| {
            let prev = &ring[(k + n - 1) % n];
            let cur = &ring[k];
            Node::new(cur.p0, prev.p2, cur.p1)
        })
        .collect();
    Contour::new(nodes, true)
}

/// Consecutive collinear line segments joined into one (Fireworks doesn't, after its boolean
/// operations, as FirePixel describes them).
pub fn merge_collinear(contours: &[Contour], tol: f64) -> Vec<Contour> {
    let mut out = Vec::new();
    for c in contours {
        let mut nodes = c.nodes.clone();
        let mut changed = true;
        while changed && nodes.len() > 3 {
            changed = false;
            let n = nodes.len();
            for k in 0..n {
                let (prv, cur, nxt) = (nodes[(k + n - 1) % n], nodes[k], nodes[(k + 1) % n]);
                if cur.ctrl_in == cur.anchor
                    && cur.ctrl_out == cur.anchor
                    && prv.ctrl_out == prv.anchor
                    && nxt.ctrl_in == nxt.anchor
                    && dline(cur.anchor, prv.anchor, nxt.anchor) < tol
                {
                    let d1 = cur.anchor - prv.anchor;
                    let d2 = nxt.anchor - cur.anchor;
                    if d1.x * d2.x + d1.y * d2.y >= 0.0 {
                        nodes.remove(k);
                        changed = true;
                        break;
                    }
                }
            }
        }
        out.push(Contour::new(nodes, c.closed));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::geom::area;
    use super::*;

    fn sq(x0: f64, y0: f64, x1: f64, y1: f64) -> Contour {
        Contour::polygon(
            &[Vec2::new(x0, y0), Vec2::new(x1, y0), Vec2::new(x1, y1), Vec2::new(x0, y1)],
            true,
        )
    }

    #[test]
    fn squares() {
        let a = Region::with_eof(vec![sq(0.0, 0.0, 10.0, 10.0)], true);
        let b = Region::with_eof(vec![sq(5.0, 5.0, 15.0, 15.0)], true);
        let u = boolean(&a, &b, BoolOp::Union, GRID);
        assert_eq!(u.len(), 1);
        assert!((area(&u, 0.01) - 175.0).abs() < 1e-9);
        let i = boolean(&a, &b, BoolOp::Intersect, GRID);
        assert!((area(&i, 0.01) - 25.0).abs() < 1e-9);
        let s = boolean(&a, &b, BoolOp::Subtract, GRID);
        assert!((area(&s, 0.01) - 75.0).abs() < 1e-9);
        let x = boolean(&a, &b, BoolOp::Xor, GRID);
        assert!((area(&x, 0.01) - 150.0).abs() < 1e-9);
        // A shared edge: one rectangle of 6 nodes (the collinear original nodes stay).
        let c = Region::with_eof(vec![sq(10.0, 0.0, 20.0, 10.0)], true);
        let u2 = boolean(&a, &c, BoolOp::Union, GRID);
        assert_eq!(u2.len(), 1);
        assert_eq!(merge_collinear(&u2, 1e-6).first().map(|c| c.nodes.len()), Some(4));
        assert!((area(&u2, 0.01) - 200.0).abs() < 1e-9);
    }

    #[test]
    fn holes_and_rules() {
        let outer = sq(0.0, 0.0, 10.0, 10.0);
        let inner = sq(3.0, 3.0, 7.0, 7.0);
        let eo = Region::with_eof(vec![outer.clone(), inner.clone()], true);
        let r = boolean(&eo, &Region::empty(), BoolOp::Union, GRID);
        assert!((area(&r, 0.01) - 84.0).abs() < 1e-9);
        let nz = Region::with_eof(vec![outer, inner], false);
        let r = boolean(&nz, &Region::empty(), BoolOp::Union, GRID);
        assert!((area(&r, 0.01) - 100.0).abs() < 1e-9);
        let g = snap_to_grid(Vec2::new(-2.487488, 3.986328), GRID);
        assert!((g.x + 2.485).abs() < 1e-12 && (g.y - 3.985).abs() < 1e-12);
    }

    /// A circle of four curves (κ = 0.5523), the given way round.
    fn circle(cx: f64, cy: f64, r: f64, clockwise: bool) -> Contour {
        let k = 0.552_284_75 * r;
        let p = |x: f64, y: f64| Vec2::new(cx + x, cy + y);
        let c = Contour::new(
            vec![
                Node::new(p(r, 0.0), p(r, -k), p(r, k)),
                Node::new(p(0.0, r), p(k, r), p(-k, r)),
                Node::new(p(-r, 0.0), p(-r, k), p(-r, -k)),
                Node::new(p(0.0, -r), p(-k, -r), p(k, -r)),
            ],
            true,
        );
        if clockwise { c.reversed() } else { c }
    }

    #[test]
    fn shapes_unite_whichever_way_round_and_keep_their_curves() {
        // Two overlapping circles, opposite ways round, and a third inside the first with a hole
        // (even-odd): one outline, curved, its area the two circles' less their overlap.
        let (r, d): (f64, f64) = (10.0, 12.0);
        let overlap = 2.0 * r * r * (d / (2.0 * r)).acos() - d / 2.0 * (4.0 * r * r - d * d).sqrt();
        let expected = 2.0 * std::f64::consts::PI * r * r - overlap;
        let shapes = vec![
            (vec![circle(0.0, 0.0, r, false)], FillRule::NonZero),
            (vec![circle(d, 0.0, r, true)], FillRule::NonZero),
            (vec![circle(0.0, 0.0, 6.0, false), circle(0.0, 0.0, 3.0, false)], FillRule::EvenOdd),
        ];
        let u = union_all(shapes, GRID);
        assert_eq!(u.len(), 1);
        // (Four curves are a circle to within 0.03% of its radius.)
        assert!((area(&u, 0.001).abs() - expected).abs() < 0.2, "{} vs {expected}", area(&u, 0.001));
        // Curves kept: the original nodes and the two crossings, with handles off their anchors.
        let nodes = u.first().map_or(0, |c| c.nodes.len());
        assert!((6..=10).contains(&nodes), "{nodes} nodes");
        assert!(u.iter().flat_map(|c| &c.nodes).any(|n| n.ctrl_out != n.anchor));
    }
}
