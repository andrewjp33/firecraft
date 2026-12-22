//! Cubic Bezier segments in `f64`, as the path operations use them.
//!
//! As in FirePixel's model of Fireworks' path code: a segment whose handles sit on its anchors
//! (`p1 == p0` and `p2 == p3`) is a **straight line** and parametrized **linearly** (evaluation,
//! derivative, splitting). The cubic form would spread the parameter unevenly there, and the
//! intersection parameters of lines wouldn't fit it.

use firecraft_stroke::support::geom::Vec2;

/// Gauss-Legendre nodes and weights (5 points).
const GL5: [(f64, f64); 5] = [
    (-0.906_179_845_938_664, 0.236_926_885_056_189_1),
    (-0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
    (0.0, 0.568_888_888_888_888_9),
    (0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
    (0.906_179_845_938_664, 0.236_926_885_056_189_1),
];

/// Below this a derivative counts as vanished ([`CubicBez::tangent`]).
const EPS: f64 = 1e-9;

/// Axis-aligned `f64` bounds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min: Vec2,
    pub max: Vec2,
}

impl Bounds {
    fn from_point(p: Vec2) -> Bounds {
        Bounds { min: p, max: p }
    }

    fn include(&mut self, p: Vec2) {
        self.min.x = self.min.x.min(p.x);
        self.min.y = self.min.y.min(p.y);
        self.max.x = self.max.x.max(p.x);
        self.max.y = self.max.y.max(p.y);
    }
}

/// The point of a curve nearest another ([`CubicBez::nearest`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Nearest {
    /// Parameter on the curve (0..=1).
    pub t: f64,
    /// Distance to the point searched from.
    pub distance: f64,
}

/// Cubic Bezier segment `p0, p1, p2, p3` (anchor, outgoing handle, incoming handle, anchor).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CubicBez {
    pub p0: Vec2,
    pub p1: Vec2,
    pub p2: Vec2,
    pub p3: Vec2,
}

impl CubicBez {
    pub const fn new(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2) -> Self {
        Self { p0, p1, p2, p3 }
    }

    /// Straight line from `a` to `b` (handles on the anchors).
    pub fn line(a: Vec2, b: Vec2) -> Self {
        Self::new(a, a, b, b)
    }

    /// A straight line (both handles on their anchors)?
    #[inline]
    pub fn is_line(&self) -> bool {
        self.p1 == self.p0 && self.p2 == self.p3
    }

    /// All four points (nearly) the same? (|Δ| < 1e-12 per coordinate.)
    pub fn is_degenerate(&self) -> bool {
        let p = self.p0;
        [self.p0, self.p1, self.p2, self.p3]
            .iter()
            .all(|q| (q.x - p.x).abs() < 1e-12 && (q.y - p.y).abs() < 1e-12)
    }

    /// The point at `t` (lines linearly).
    pub fn eval(&self, t: f64) -> Vec2 {
        let (p0, p1, p2, p3) = (self.p0, self.p1, self.p2, self.p3);
        if self.is_line() {
            return Vec2::new(p0.x + (p3.x - p0.x) * t, p0.y + (p3.y - p0.y) * t);
        }
        let mt = 1.0 - t;
        let a = mt * mt * mt;
        let b = 3.0 * mt * mt * t;
        let c = 3.0 * mt * t * t;
        let d = t * t * t;
        Vec2::new(
            a * p0.x + b * p1.x + c * p2.x + d * p3.x,
            a * p0.y + b * p1.y + c * p2.y + d * p3.y,
        )
    }

    /// First derivative by `t` (lines: the constant `p3 − p0`).
    pub fn deriv(&self, t: f64) -> Vec2 {
        let (p0, p1, p2, p3) = (self.p0, self.p1, self.p2, self.p3);
        if self.is_line() {
            return p3 - p0;
        }
        let mt = 1.0 - t;
        let a = 3.0 * mt * mt;
        let b = 6.0 * mt * t;
        let c = 3.0 * t * t;
        Vec2::new(
            a * (p1.x - p0.x) + b * (p2.x - p1.x) + c * (p3.x - p2.x),
            a * (p1.y - p0.y) + b * (p2.y - p1.y) + c * (p3.y - p2.y),
        )
    }

    /// Second derivative by `t` (the cubic form, for lines too).
    pub fn deriv2(&self, t: f64) -> Vec2 {
        let (p0, p1, p2, p3) = (self.p0, self.p1, self.p2, self.p3);
        let f = |a: f64, b: f64, c: f64, d: f64| 6.0 * (1.0 - t) * (c - 2.0 * b + a) + 6.0 * t * (d - 2.0 * c + b);
        Vec2::new(f(p0.x, p1.x, p2.x, p3.x), f(p0.y, p1.y, p2.y, p3.y))
    }

    /// Unit tangent at `t`. Where the derivative vanishes (a handle on its anchor), the direction
    /// to the next different control point stands in.
    pub fn tangent(&self, t: f64) -> Vec2 {
        let (p0, p1, p2, p3) = (self.p0, self.p1, self.p2, self.p3);
        let mut d = self.deriv(t);
        let mut l = d.x.hypot(d.y);
        if l < EPS {
            if t < 0.5 {
                let q = if p1 == p0 { p2 } else { p1 };
                d = if q != p0 { q - p0 } else { p3 - p0 };
            } else {
                let q = if p2 == p3 { p1 } else { p2 };
                d = if q != p3 { p3 - q } else { p3 - p0 };
            }
            l = d.x.hypot(d.y);
            if l == 0.0 {
                l = 1.0;
            }
        }
        Vec2::new(d.x / l, d.y / l)
    }

    /// Split at `t` by de Casteljau (lines linearly, their handles staying on the anchors).
    pub fn split(&self, t: f64) -> (CubicBez, CubicBez) {
        let (p0, p1, p2, p3) = (self.p0, self.p1, self.p2, self.p3);
        if self.is_line() {
            let m = self.eval(t);
            return (CubicBez::new(p0, p0, m, m), CubicBez::new(m, m, p3, p3));
        }
        let a = p0.lerp(p1, t);
        let b = p1.lerp(p2, t);
        let c = p2.lerp(p3, t);
        let d = a.lerp(b, t);
        let e = b.lerp(c, t);
        let f = d.lerp(e, t);
        (CubicBez::new(p0, a, d, f), CubicBez::new(f, e, c, p3))
    }

    /// The piece from `t0` to `t1`. Lines stay lines.
    pub fn subsegment(&self, t0: f64, t1: f64) -> CubicBez {
        if self.is_line() {
            return CubicBez::line(self.eval(t0), self.eval(t1));
        }
        let mut seg = *self;
        let mut t1 = t1;
        if t0 > 0.0 {
            seg = seg.split(t0).1;
            t1 = if t0 < 1.0 { (t1 - t0) / (1.0 - t0) } else { 1.0 };
        }
        if t1 < 1.0 {
            seg = seg.split(t1).0;
        }
        seg
    }

    /// The other way round (p3, p2, p1, p0).
    pub fn reversed(&self) -> CubicBez {
        CubicBez::new(self.p3, self.p2, self.p1, self.p0)
    }

    /// The bounds of the control points (anchors and handles).
    pub fn hull_bounds(&self) -> Bounds {
        let mut b = Bounds::from_point(self.p0);
        b.include(self.p1);
        b.include(self.p2);
        b.include(self.p3);
        b
    }

    fn gl_length(&self, a: f64, b: f64) -> f64 {
        let h = (b - a) / 2.0;
        let m = (a + b) / 2.0;
        let mut s = 0.0;
        for &(x, w) in &GL5 {
            let d = self.deriv(m + h * x);
            s += w * d.x.hypot(d.y);
        }
        s * h
    }

    fn length_rec(&self, t0: f64, t1: f64, depth: u32) -> f64 {
        let whole = self.gl_length(t0, t1);
        let mid = (t0 + t1) / 2.0;
        let halves = self.gl_length(t0, mid) + self.gl_length(mid, t1);
        if depth > 8 || (whole - halves).abs() < 1e-7 {
            return halves;
        }
        self.length_rec(t0, mid, depth + 1) + self.length_rec(mid, t1, depth + 1)
    }

    /// Arc length (5-point Gauss-Legendre, halved adaptively).
    pub fn length(&self) -> f64 {
        self.length_rec(0.0, 1.0, 0)
    }

    /// The point of the curve nearest `p`: sampled at `samples + 1` places, refined by Newton's
    /// method (8 steps at most), then compared with the ends.
    pub fn nearest(&self, p: Vec2, samples: u32) -> Nearest {
        let samples = samples.max(1);
        let mut best_t = 0.0;
        let mut best_d = f64::INFINITY;
        for i in 0..=samples {
            let t = f64::from(i) / f64::from(samples);
            let q = self.eval(t);
            let d = (q.x - p.x).powi(2) + (q.y - p.y).powi(2);
            if d < best_d || i == 0 {
                best_t = t;
                best_d = d;
            }
        }
        let mut t = best_t;
        for _ in 0..8 {
            let q = self.eval(t);
            let d1 = self.deriv(t);
            let d2 = self.deriv2(t);
            let (fx, fy) = (q.x - p.x, q.y - p.y);
            let num = fx * d1.x + fy * d1.y;
            let den = d1.x * d1.x + d1.y * d1.y + fx * d2.x + fy * d2.y;
            if den.abs() < 1e-12 {
                break;
            }
            let nt = (t - num / den).clamp(0.0, 1.0);
            if (nt - t).abs() < 1e-10 {
                t = nt;
                break;
            }
            t = nt;
        }
        let mut q = self.eval(t);
        for te in [0.0, 1.0] {
            let qe = self.eval(te);
            if (qe.x - p.x).hypot(qe.y - p.y) < (q.x - p.x).hypot(q.y - p.y) {
                t = te;
                q = qe;
            }
        }
        Nearest {
            t,
            distance: (q.x - p.x).hypot(q.y - p.y),
        }
    }
}
