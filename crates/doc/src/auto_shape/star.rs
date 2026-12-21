//! Star: points around a center, their tips and the corners between them each at a radius, each
//! optionally rounded.

use super::{Keys, Point, Pt, Shape, Stored, Style, Template, Tip, num, value};
use crate::{BezierPoint, Contour, Element};

/// A star, in its own coordinates.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Star {
    center: Pt,
    /// How far the points and the corners between them are from the center.
    radius: [f64; 2],
    /// How far their anchors are drawn; other than `radius`: rounded.
    round: [f64; 2],
    points: u32,
}

// `radius` and `round` are only indexed 0 (the points) or 1 (the corners between them).
#[allow(clippy::indexing_slicing)]
impl Star {
    const MIN: f64 = 3.0;
    const MAX: f64 = 50.0;
    /// A click's radius.
    const RADIUS: f64 = 100.0;

    /// Center and radius for a drag: the radius half the longer side, the star growing from where
    /// the drag began toward the pointer; around it with Alt.
    pub(super) fn placed(from: Pt, to: Pt, centered: bool) -> (f64, f64, f64) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let side = dx.abs().max(dy.abs());
        if side < 1.0 {
            return (from.0 + Self::RADIUS, from.1 + Self::RADIUS, Self::RADIUS);
        }
        if centered {
            return (from.0, from.1, side);
        }
        // A level or upright drag goes the same way on both axes.
        let way = |d: f64, other: f64| if d == 0.0 { other.signum() } else { d.signum() };
        (from.0 + way(dx, dy) * side / 2.0, from.1 + way(dy, dx) * side / 2.0, side / 2.0)
    }

    /// A new star: 5 points, the inner radius and roundness half the outer.
    pub(super) fn new(from: Pt, to: Pt, keys: Keys) -> (Self, Template) {
        let (cx, cy, radius) = Self::placed(from, to, keys.alt);
        let star = Self { center: (cx, cy), radius: [radius, radius / 2.0], round: [radius, radius / 2.0], points: 5 };
        // Fireworks' flags: the number of points' tip follows the drag; the center is hidden.
        let points = vec![
            ("Radius 1", false, true),
            ("Radius 2", false, true),
            ("Roundness 1", true, true),
            ("Roundness 2", true, true),
            ("Points: 5", true, true),
            ("", false, false),
        ];
        let limits = vec![("maxNodes", num(Self::MAX)), ("minNodes", num(Self::MIN))];
        let fixed = vec![("shapeName", "star".to_owned())];
        (star, Template { points, fixed, constants: limits, paths: vec![Style::Filled], scale: None })
    }

    pub(super) fn read(el: &Element, stored: &[Stored]) -> Option<Self> {
        Some(Self {
            center: stored.get(5)?.at,
            radius: [value(el, "radius0")?, value(el, "radius1")?],
            round: [value(el, "round0")?, value(el, "round1")?],
            points: value(el, "nodes")?.clamp(Self::MIN, Self::MAX) as u32,
        })
    }

    /// The longer radius: the points' control point runs along it.
    fn reach(&self) -> f64 {
        self.radius[0].max(self.radius[1]).max(1e-3)
    }

    fn step(&self) -> f64 {
        std::f64::consts::PI / f64::from(self.points)
    }

    /// `far` from the center, `angle` clockwise from straight up.
    fn on(&self, far: f64, angle: f64) -> Pt {
        (self.center.0 + far * angle.sin(), self.center.1 - far * angle.cos())
    }
}

#[allow(clippy::indexing_slicing)]
impl Shape for Star {
    /// Control point `i` dragged to `p` (measured: only where it is let go counts, and Shift, Ctrl
    /// and Alt change nothing in a drag run by script).
    fn drag(&mut self, i: usize, p: Pt, _keys: Keys) -> bool {
        let far = (p.0 - self.center.0).hypot(p.1 - self.center.1);
        match i {
            // The roundness keeps its distance from the radius.
            0 | 1 => {
                let far = if i == 0 { far.max(1.0) } else { far };
                self.round[i] += far - self.radius[i];
                self.radius[i] = far;
            }
            2 | 3 => self.round[i - 2] = far,
            // 3 points at the bottom of the star's height, 50 at its top, rounded down.
            4 => {
                let up = self.center.1 + self.reach() - p.1;
                let n = Self::MIN + up * (Self::MAX - Self::MIN) / (2.0 * self.reach()) + 1e-6;
                self.points = n.floor().clamp(Self::MIN, Self::MAX) as u32;
            }
            _ => return false,
        }
        true
    }

    /// The outline, its first node at the top, clockwise.
    fn paths(&self) -> Vec<Vec<Contour>> {
        let step = self.step();
        let [r, q] = [self.radius, self.round];
        let points = (0..2 * self.points)
            .map(|i| {
                let (k, a) = ((i % 2) as usize, f64::from(i) * step);
                let other = r[1 - k];
                // A rounded corner's handles end on the sharp star's sides.
                let mut h = 0.0;
                if (q[k] - r[k]).abs() > 1e-5 {
                    let side = if k == 0 { r[0] - other * step.cos() } else { other * step.cos() - r[1] };
                    let way = if k == 0 { 1.0 } else { -1.0 };
                    // A flat corner (3 points, one radius half the other) has no sides to end
                    // on: it stays sharp, where Fireworks CS6 draws spikes 3000 pixels long.
                    if side.abs() > 1e-3 * self.reach() {
                        h = (q[k] - r[k]) * other * step.sin() / side * way;
                    }
                }
                let (x, y) = self.on(q[k], a);
                BezierPoint { x, y, pred: (h * a.cos(), h * a.sin()), succ: (-h * a.cos(), -h * a.sin()) }
            })
            .collect();
        vec![vec![Contour { points, closed: true }]]
    }

    fn points(&self) -> Vec<Point> {
        let (step, big) = (self.step(), self.reach());
        let up = (f64::from(self.points) - Self::MIN) * 2.0 * big / (Self::MAX - Self::MIN);
        let n = i64::from(self.points);
        let at = |p: Pt| Point::at(p.0, p.1);
        vec![
            at(self.on(self.radius[0], 0.0)),
            at(self.on(self.radius[1], step)),
            at(self.on(self.round[0], 2.0 * step)),
            at(self.on(self.round[1], 3.0 * step)),
            // Its name is the number of points, which ends its tip too.
            Point { tip_count: Some(n), ..Point::named(self.center.0 - big, self.center.1 + big - up, n) },
            at(self.center),
        ]
    }

    fn values(&self) -> Vec<(&'static str, String)> {
        vec![
            ("radius0", num(self.radius[0])),
            ("radius1", num(self.radius[1])),
            ("round0", num(self.round[0])),
            ("round1", num(self.round[1])),
            ("nodes", num(f64::from(self.points))),
        ]
    }

    fn tip(&self, i: usize) -> Tip {
        match i {
            0 => Tip::of("Outer radius"),
            1 => Tip::of("Inner radius"),
            2 => Tip::of("Outer roundness"),
            3 => Tip::of("Inner roundness"),
            _ => Tip { text: "Points: {n}", n: Some(i64::from(self.points)) },
        }
    }

    /// The circle through its points.
    fn bounds(&self) -> (f64, f64, f64, f64) {
        let r = self.radius[0];
        (self.center.0 - r, self.center.1 - r, 2.0 * r, 2.0 * r)
    }
}
