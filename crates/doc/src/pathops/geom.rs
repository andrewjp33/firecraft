//! Bezier contours in `f64` for the path operations, and the helpers they share. In and out of
//! the renderer's `f32` contours with [`Contour::from_bezier`] and [`Contour::to_bezier`].

use firecraft_stroke::support::geom::{BezierContour, BezierNode, Point, Vec2};

use super::bezier::CubicBez;

/// A node: anchor, incoming and outgoing handle (as `PBTv` stores them).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Node {
    pub anchor: Vec2,
    /// Incoming handle (the previous segment's, `XPC/YPC`).
    pub ctrl_in: Vec2,
    /// Outgoing handle (the next segment's, `XSC/YSC`).
    pub ctrl_out: Vec2,
}

impl Node {
    pub const fn new(anchor: Vec2, ctrl_in: Vec2, ctrl_out: Vec2) -> Self {
        Self {
            anchor,
            ctrl_in,
            ctrl_out,
        }
    }

    /// A corner (handles on the anchor).
    pub const fn corner(p: Vec2) -> Self {
        Self::new(p, p, p)
    }
}

/// A contour: nodes, and whether it's closed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Contour {
    pub nodes: Vec<Node>,
    pub closed: bool,
}

impl Contour {
    pub fn new(nodes: Vec<Node>, closed: bool) -> Self {
        Self { nodes, closed }
    }

    /// A polygon through `pts`.
    pub fn polygon(pts: &[Vec2], closed: bool) -> Self {
        Self::new(pts.iter().map(|p| Node::corner(*p)).collect(), closed)
    }

    /// Its segments `(A_i, Out_i, In_{i+1}, A_{i+1})`; closed, the last to the first too.
    pub fn segments(&self) -> Vec<CubicBez> {
        let n = self.nodes.len();
        let m = if self.closed { n } else { n.saturating_sub(1) };
        (0..m)
            .map(|i| {
                let (a, b) = (&self.nodes[i], &self.nodes[(i + 1) % n]);
                CubicBez::new(a.anchor, a.ctrl_out, b.ctrl_in, b.anchor)
            })
            .collect()
    }

    /// The other way round (nodes in reverse, handles swapped; a closed one keeps its first node).
    pub fn reversed(&self) -> Contour {
        let mut nodes: Vec<Node> = self.nodes.iter().rev().map(|n| Node::new(n.anchor, n.ctrl_out, n.ctrl_in)).collect();
        if self.closed && !nodes.is_empty() {
            nodes.rotate_right(1);
        }
        Contour::new(nodes, self.closed)
    }

    /// From a renderer's `f32` contour.
    pub fn from_bezier(c: &BezierContour) -> Self {
        Self::new(
            c.nodes
                .iter()
                .map(|n| Node::new(n.pt.into(), n.ctrl_in.into(), n.ctrl_out.into()))
                .collect(),
            c.closed,
        )
    }

    /// To a renderer's `f32` contour.
    pub fn to_bezier(&self) -> BezierContour {
        let p = |v: Vec2| Point::new(v.x as f32, v.y as f32);
        BezierContour::new(
            self.nodes
                .iter()
                .map(|n| BezierNode::new(p(n.anchor), p(n.ctrl_in), p(n.ctrl_out)))
                .collect(),
            self.closed,
        )
    }
}

/// Distance from `p` to the line through `a` and `b` (to `a` where they're within 1e-12).
pub fn dline(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let l = (b.x - a.x).hypot(b.y - a.y);
    if l < 1e-12 {
        return (p.x - a.x).hypot(p.y - a.y);
    }
    ((b.x - a.x) * (a.y - p.y) - (a.x - p.x) * (b.y - a.y)).abs() / l
}

/// The roots of `a·t² + b·t + c` within (0, 1).
pub fn quad_roots(a: f64, b: f64, c: f64) -> Vec<f64> {
    let mut out = Vec::with_capacity(2);
    if a.abs() < 1e-12 {
        if b.abs() > 1e-12 {
            out.push(-c / b);
        }
    } else {
        let disc = b * b - 4.0 * a * c;
        if disc >= 0.0 {
            let s = disc.sqrt();
            out.push((-b + s) / (2.0 * a));
            out.push((-b - s) / (2.0 * a));
        }
    }
    out.retain(|t| *t > 0.0 && *t < 1.0);
    out
}

/// Where segments a–b and c–d cross, as parameters `(u, v)` on each; `None` when parallel or
/// apart.
pub fn line_line(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<(f64, f64)> {
    let (rx, ry) = (b.x - a.x, b.y - a.y);
    let (sx, sy) = (d.x - c.x, d.y - c.y);
    let den = rx * sy - ry * sx;
    if den.abs() < 1e-14 {
        return None;
    }
    let (qx, qy) = (c.x - a.x, c.y - a.y);
    let u = (qx * sy - qy * sx) / den;
    let v = (qx * ry - qy * rx) / den;
    if (-1e-12..=1.0 + 1e-12).contains(&u) && (-1e-12..=1.0 + 1e-12).contains(&v) {
        Some((u.clamp(0.0, 1.0), v.clamp(0.0, 1.0)))
    } else {
        None
    }
}

/// Halved at t = 0.5 until both handles are within `tol` of the chord (at most `maxdepth` deep);
/// the points without the start.
pub fn flatten_seg(seg: &CubicBez, tol: f64, maxdepth: u32, depth: u32, out: &mut Vec<Vec2>) {
    if seg.is_line() || depth >= maxdepth || dline(seg.p1, seg.p0, seg.p3).max(dline(seg.p2, seg.p0, seg.p3)) <= tol {
        out.push(seg.p3);
        return;
    }
    let (a, b) = seg.split(0.5);
    flatten_seg(&a, tol, maxdepth, depth + 1, out);
    flatten_seg(&b, tol, maxdepth, depth + 1, out);
}

/// Contours as polylines (points, closed).
pub fn flatten(contours: &[Contour], tol: f64) -> Vec<(Vec<Vec2>, bool)> {
    let mut out = Vec::new();
    for c in contours {
        let Some(first) = c.nodes.first() else { continue };
        let mut pts = vec![first.anchor];
        for s in c.segments() {
            flatten_seg(&s, tol, 10, 0, &mut pts);
        }
        if c.closed && pts.len() > 1 && pts.last() == pts.first() {
            pts.pop();
        }
        out.push((pts, c.closed));
    }
    out
}

/// Area by the shoelace formula (positive counterclockwise with y up).
pub fn signed_area(pts: &[Vec2]) -> f64 {
    let n = pts.len();
    let mut s = 0.0;
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        s += a.x * b.y - b.x * a.y;
    }
    s / 2.0
}

/// The contours' signed area, flattened to `tol`.
pub fn area(contours: &[Contour], tol: f64) -> f64 {
    flatten(contours, tol).iter().map(|(p, _)| signed_area(p)).sum()
}
