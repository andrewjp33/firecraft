//! Doughnut and Pie: a circle cut into sectors at control points on its edge. The Doughnut is one
//! sector of a ring (all of it while its two cuts are together), its hole set by a control point;
//! the Pie is two slices, from the first cut to the second and from the second to the third, or
//! one whole disk once reset. Measured in Fireworks CS6 with the mouse (its script call fails for
//! both) and by moving the cuts and redrawing.

use super::{KAPPA, Keys, Point, Pt, Shape, ShapeKind, Stored, Style, Template, Tip, node, num, value};
use crate::{BezierPoint, Contour, Element};

/// A doughnut or a pie, in its own coordinates.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Ring {
    pie: bool,
    center: Pt,
    radius: f64,
    /// The hole's radius (a doughnut's; a pie's is always 0).
    hole: f64,
    /// The cuts, degrees clockwise from straight up: a doughnut's two, a pie's three (two once
    /// reset).
    cuts: Vec<f64>,
}

/// Degrees clockwise from straight up of `p` around `c`.
fn angle(c: Pt, p: Pt) -> f64 {
    (p.0 - c.0).atan2(c.1 - p.1).to_degrees().rem_euclid(360.0)
}

impl Ring {
    /// A new one, its radius half the drag's longer side (as the Star), or 100 from a click. A
    /// doughnut's hole is 0.4 of its radius and its cuts together at the top; a pie is cut at the
    /// top and at the right.
    pub(super) fn new(kind: ShapeKind, from: Pt, to: Pt, keys: Keys) -> (Self, Template) {
        let (cx, cy, r) = super::star::Star::placed(from, to, keys.alt);
        let pie = kind == ShapeKind::Pie;
        let ring = Self {
            pie,
            center: (cx, cy),
            radius: r,
            hole: if pie { 0.0 } else { 0.4 * r },
            cuts: if pie { vec![0.0, 90.0, 0.0] } else { vec![0.0, 0.0] },
        };
        let cut = ("Cut (drag around the edge; Alt: add a cut)", false, true);
        let mut points = vec![("Click to reset", false, true), ("Inner radius", false, true), cut, cut];
        if pie {
            points.push(cut);
        }
        let fixed = vec![("shapeName", if pie { "pie" } else { "doughnut" }.to_owned())];
        let paths = vec![Style::Filled; if pie { 2 } else { 1 }];
        (ring, Template { points, fixed, constants: Vec::new(), paths, scale: None })
    }

    pub(super) fn read(kind: ShapeKind, el: &Element, stored: &[Stored]) -> Option<Self> {
        let pie = kind == ShapeKind::Pie;
        let center = stored.first()?.at;
        let cuts: Vec<f64> = stored.iter().skip(2).map(|s| angle(center, s.at)).collect();
        // Two at least: Alt-drags add more.
        (cuts.len() >= 2).then_some(())?;
        Some(Self {
            pie,
            center,
            radius: value(el, "radius0")?,
            hole: if pie { 0.0 } else { value(el, "radius1")?.clamp(0.0, value(el, "radius0")?) },
            cuts,
        })
    }

    fn on(&self, far: f64, deg: f64) -> Pt {
        let a = deg.to_radians();
        (self.center.0 + far * a.sin(), self.center.1 - far * a.cos())
    }

    /// The way along the edge, clockwise, at `deg`.
    fn clockwise(deg: f64) -> Pt {
        let a = deg.to_radians();
        (a.cos(), a.sin())
    }

    /// A circle at `far`, from the top, clockwise.
    fn circle(&self, far: f64) -> Contour {
        let h = KAPPA * far;
        let points = (0..4)
            .map(|k| {
                let deg = f64::from(k) * 90.0;
                let (p, w) = (self.on(far, deg), Self::clockwise(deg));
                node(p, (p.0 - w.0 * h, p.1 - w.1 * h), (p.0 + w.0 * h, p.1 + w.1 * h))
            })
            .collect();
        Contour { points, closed: true }
    }

    /// The sector from `from` clockwise to `to` (all the way round where they meet): the hole's
    /// edge from `from` to `to`, then the outer edge back, each in as many equal parts as it
    /// takes quarter turns, with handles of Fireworks' circle's length for that part.
    fn sector(&self, from: f64, to: f64) -> Contour {
        let mut span = (to - from).rem_euclid(360.0);
        if span < 1e-9 {
            span = 360.0;
        }
        let parts = (span / 90.0 - 1e-9).ceil().max(1.0) as usize;
        let part = span / parts as f64;
        let edge = |far: f64, forward: bool| -> Vec<BezierPoint> {
            let h = KAPPA * far * part / 90.0;
            let way = if forward { 1.0 } else { -1.0 };
            (0..=parts)
                .map(|j| {
                    let deg = if forward { from + j as f64 * part } else { to - j as f64 * part };
                    let (p, w) = (self.on(far, deg), Self::clockwise(deg));
                    let (back, ahead) = (if j == 0 { 0.0 } else { h }, if j == parts { 0.0 } else { h });
                    node(p, (p.0 - way * w.0 * back, p.1 - way * w.1 * back), (p.0 + way * w.0 * ahead, p.1 + way * w.1 * ahead))
                })
                .collect()
        };
        let mut points = edge(self.hole, true);
        points.extend(edge(self.radius, false));
        Contour { points, closed: true }
    }

    /// Whether a pie's cut `i` may go to `deg`: not past the cuts on either side of it, going
    /// round clockwise (measured: such a drag changes nothing).
    fn between(&self, i: usize, deg: f64) -> bool {
        let n = self.cuts.len();
        let (prev, next) = (self.cut((i + n - 1) % n), self.cut((i + 1) % n));
        let room = (next - prev).rem_euclid(360.0);
        room < 1e-9 || (deg - prev).rem_euclid(360.0) <= room
    }

    fn cut(&self, i: usize) -> f64 {
        self.cuts.get(i).copied().unwrap_or(0.0)
    }
}

impl Shape for Ring {
    /// Measured: a doughnut's center makes a hole of the drag to the right plus 1 (none to the
    /// left); the hole's control point sets it, its distance to the right; a cut follows the
    /// pointer around the edge. A pie's center resets it, its hole's control point does nothing.
    fn drag(&mut self, i: usize, p: Pt, keys: Keys) -> bool {
        let right = p.0 - self.center.0;
        // Alt on a cut adds one where the pointer is, in order round from the first (measured);
        // the cut dragged stays.
        if keys.alt && i >= 2 && i - 2 < self.cuts.len() {
            let to = angle(self.center, p);
            let first = self.cut(0);
            let past = |d: f64| (d - first).rem_euclid(360.0);
            let at = self.cuts.iter().skip(1).position(|c| past(*c) > past(to) || past(*c) < 1e-9).map_or(self.cuts.len(), |k| k + 1);
            self.cuts.insert(at, to);
            return true;
        }
        match i {
            0 if self.pie => {
                self.cuts = vec![0.0, 0.0];
            }
            0 => self.hole = if right > 0.0 { (right + 1.0).min(self.radius) } else { 0.0 },
            1 if self.pie => {}
            1 => self.hole = right.clamp(0.0, self.radius),
            _ if i - 2 < self.cuts.len() => {
                let to = angle(self.center, p);
                if (!self.pie || self.between(i - 2, to))
                    && let Some(c) = self.cuts.get_mut(i - 2)
                {
                    *c = to;
                }
            }
            _ => return false,
        }
        true
    }

    /// The center resets: a doughnut loses its hole and the cuts past its first two, a pie
    /// becomes one whole disk.
    fn click(&mut self, i: usize, _keys: Keys) -> bool {
        if i != 0 {
            return false;
        }
        if self.pie {
            self.cuts = vec![0.0, 0.0];
        } else {
            self.hole = 0.0;
            self.cuts.truncate(2);
        }
        true
    }

    /// A slice from each cut to the next. A doughnut with its two cuts together is the whole ring.
    /// (CS6's pie draws only two slices after an Alt-drag, losing the last; FireCraft draws them
    /// all.)
    fn paths(&self) -> Vec<Vec<Contour>> {
        let (a, b) = (self.cut(0), self.cut(1));
        if self.pie || self.cuts.len() > 2 {
            return self.cuts.windows(2).filter_map(|w| if let [x, y] = w { Some(vec![self.sector(*x, *y)]) } else { None }).collect();
        }
        if (b - a).rem_euclid(360.0) < 1e-9 {
            let mut whole = vec![self.circle(self.radius)];
            if self.hole > 0.0 {
                whole.push(self.circle(self.hole));
            }
            return vec![whole];
        }
        vec![vec![self.sector(a, b)]]
    }

    fn points(&self) -> Vec<Point> {
        let c = self.center;
        let mut points = vec![Point::at(c.0, c.1), Point::at(c.0 + self.hole, c.1)];
        points.extend(self.cuts.iter().map(|d| {
            let p = self.on(self.radius, *d);
            Point::at(p.0, p.1)
        }));
        points
    }

    fn values(&self) -> Vec<(&'static str, String)> {
        vec![("radius0", num(self.radius)), ("radius1", num(self.hole))]
    }

    fn tip(&self, i: usize) -> Tip {
        Tip::of(match i {
            0 => "Click to reset",
            1 if self.pie => "Center",
            1 => "Inner radius",
            _ => "Cut (drag around the edge; Alt: add a cut)",
        })
    }

    /// Its circle.
    fn bounds(&self) -> (f64, f64, f64, f64) {
        let r = self.radius;
        (self.center.0 - r, self.center.1 - r, 2.0 * r, 2.0 * r)
    }
}
