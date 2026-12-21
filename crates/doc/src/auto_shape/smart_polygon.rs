//! Smart Polygon: a regular polygon, 3 to 25 sides, its first corner where it is turned to; it may
//! have a polygon cut out of its middle, and it may be drawn only partly (sections), closed through
//! its center.

use super::{Keys, Point, Pt, Shape, Stored, Style, Template, Tip, node, num, text, value};
use crate::{Contour, Element};

/// A polygon, in its own coordinates.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SmartPolygon {
    center: Pt,
    radius: f64,
    /// The hole's radius; 0: none.
    inner: f64,
    sides: u32,
    /// How many of the sides are drawn.
    sections: u32,
    /// Degrees, clockwise from straight up, of the first corner.
    rotation: f64,
    /// Where the sides' and the sections' control points are, up and down the polygon's height.
    sides_at: f64,
    sections_at: f64,
    /// Cut into a piece per side, each from two corners to the center (Alt with the sides'
    /// control point).
    split: bool,
}

/// JavaScript's `Math.round`: halves up.
fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

impl SmartPolygon {
    const MIN: u32 = 3;
    const MAX: u32 = 25;
    /// A click's sides.
    const SIDES: u32 = 7;

    /// A new one: 7 sides, its radius half the drag's longer side (as the Star), or 100 from a
    /// click.
    pub(super) fn new(from: Pt, to: Pt, keys: Keys) -> (Self, Template) {
        let (cx, cy, r) = super::star::Star::placed(from, to, keys.alt);
        let p = Self {
            center: (cx, cy),
            radius: r,
            inner: 0.0,
            sides: Self::SIDES,
            sections: Self::SIDES,
            rotation: 0.0,
            // Fireworks CS6 starts the sides' control point at 0.6 of the radius below the center.
            sides_at: cy + 0.6 * r,
            sections_at: cy - r,
            split: false,
        };
        let points = vec![
            ("Inner polygon", false, true),
            ("Inner polygon", true, true),
            ("Size and rotation (Alt: rotation only)", true, true),
            ("Sides: 7", true, true),
            ("Sections: 7", true, true),
        ];
        let fixed = vec![
            ("shapeName", "polygon".to_owned()),
            ("maxNodes", Self::MAX.to_string()),
            ("minNodes", Self::MIN.to_string()),
        ];
        (p, Template { points, fixed, constants: Vec::new(), paths: vec![Style::Filled], scale: None })
    }

    pub(super) fn read(el: &Element, stored: &[Stored]) -> Option<Self> {
        // Fireworks CS6 may write the number of sides followed by a tip ("6; Alt/Opt-drag...").
        let leading = |k: &str| -> Option<f64> {
            let t = text(el, k)?;
            let end = t.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(t.len());
            t.get(..end)?.parse().ok()
        };
        let sides = (leading("nodes")?.round() as u32).clamp(Self::MIN, Self::MAX);
        Some(Self {
            center: stored.first()?.at,
            radius: value(el, "radius0")?,
            inner: value(el, "radius1")?,
            sides,
            sections: (leading("sides")?.round() as u32).clamp(1, sides),
            rotation: value(el, "rotation")?,
            sides_at: stored.get(3)?.at.1,
            sections_at: stored.get(4)?.at.1,
            split: text(el, "split").is_some_and(|s| s == "true"),
        })
    }

    /// `far` from the center at corner `i`'s angle.
    fn corner(&self, far: f64, i: u32) -> Pt {
        let a = (self.rotation + f64::from(i) * 360.0 / f64::from(self.sides)).to_radians();
        (self.center.0 + far * a.sin(), self.center.1 - far * a.cos())
    }

    /// The sections where their control point is: 1 at the bottom of the polygon's height to all
    /// at its top.
    fn sections_there(&self) -> u32 {
        let step = 2.0 * self.radius / f64::from(self.sides - 1);
        let n = js_round((self.center.1 + self.radius - self.sections_at) / step) + 1.0;
        (n.max(0.0) as u32).clamp(1, self.sides)
    }

    /// Up and down the polygon's height.
    fn on_height(&self, y: f64) -> f64 {
        y.clamp(self.center.1 - self.radius, self.center.1 + self.radius)
    }
}

impl Shape for SmartPolygon {
    /// Measured: the center's control point makes a hole its distance from the center plus 1; the
    /// hole's own sets its radius, if it has one; the first corner's sizes and turns it, the hole with it; the
    /// sides' control point picks 3 sides at the bottom of the polygon's height to 25 at its top, the
    /// sections' 1 to all (kept where it is when the sides change: CS6's measured case is the
    /// same either way, and FirePixel drew them all).
    fn drag(&mut self, i: usize, p: Pt, keys: Keys) -> bool {
        let (dx, dy) = (p.0 - self.center.0, p.1 - self.center.1);
        let far = dx.hypot(dy);
        let bottom = self.center.1 + self.radius;
        match i {
            0 => self.inner = (far + 1.0).min(self.radius),
            // Without a hole it lies on the center and does nothing.
            1 if self.inner > 0.0 => self.inner = far.min(self.radius),
            1 => {}
            2 => {
                // Alt: turned only (FirePixel's reading; not measured).
                let r = if keys.alt { self.radius } else { far.max(1.0) };
                self.inner *= r / self.radius.max(1e-9);
                self.radius = r;
                self.rotation = dx.atan2(-dy).to_degrees().rem_euclid(360.0);
                let bottom = self.center.1 + r;
                let steps = f64::from(Self::MAX - Self::MIN);
                self.sides_at = self.on_height(bottom - js_round(2.0 * r * f64::from(self.sides - Self::MIN) / steps));
                let all = f64::from(self.sides - 1);
                self.sections_at = self.on_height(bottom - js_round(2.0 * r * f64::from(self.sections - 1) / all));
            }
            3 => {
                // Alt splits it into pieces; without, it's whole again (measured with Alt; FirePixel's
                // reading without).
                self.split = keys.alt;
                self.sides_at = self.on_height(p.1);
                let steps = f64::from(Self::MAX - Self::MIN);
                let n = js_round(f64::from(Self::MIN) + steps * (bottom - self.sides_at) / (2.0 * self.radius));
                self.sides = (n.max(0.0) as u32).clamp(Self::MIN, Self::MAX);
                // The sections stay where their control point is, counted in the new sides.
                self.sections = self.sections_there();
            }
            4 => {
                self.sections_at = self.on_height(p.1);
                self.sections = self.sections_there();
            }
            _ => return false,
        }
        true
    }

    /// The center's control point, clicked, fills the hole in again (CS6 does so with Alt; without,
    /// it makes a hole of 1 it doesn't draw).
    fn click(&mut self, i: usize, _keys: Keys) -> bool {
        if i != 0 || self.inner <= 0.0 {
            return false;
        }
        self.inner = 0.0;
        true
    }

    /// Its corners from the first, clockwise; the hole's the other way round. Drawn in part, its
    /// sections' corners, then back through the hole's (or the center).
    fn paths(&self) -> Vec<Vec<Contour>> {
        let at = |p: Pt| node(p, p, p);
        let (n, s) = (self.sides, self.sections);
        if self.split {
            // A path per drawn section: two corners and the center twice (measured), or the hole's
            // two corners (not measured).
            return (0..s.min(n))
                .map(|i| {
                    let (a, b) = (self.corner(self.radius, i), self.corner(self.radius, i + 1));
                    let (c, d) = if self.inner > 0.0 {
                        (self.corner(self.inner, i + 1), self.corner(self.inner, i))
                    } else {
                        (self.center, self.center)
                    };
                    vec![Contour { points: vec![at(a), at(b), at(c), at(d)], closed: true }]
                })
                .collect();
        }
        if s >= n {
            let mut contours = vec![Contour { points: (0..n).map(|i| at(self.corner(self.radius, i))).collect(), closed: true }];
            if self.inner > 0.0 {
                let hole = (0..n).rev().map(|i| at(self.corner(self.inner, i))).collect();
                contours.push(Contour { points: hole, closed: true });
            }
            return vec![contours];
        }
        let mut points: Vec<_> = (0..=s).map(|i| at(self.corner(self.radius, i))).collect();
        if self.inner > 0.0 {
            points.extend((0..=s).rev().map(|i| at(self.corner(self.inner, i))));
        } else {
            points.push(at(self.center));
        }
        vec![vec![Contour { points, closed: true }]]
    }

    fn points(&self) -> Vec<Point> {
        let (c, r) = (self.center, self.radius);
        let hole = if self.inner > 0.0 { self.corner(self.inner, 0) } else { c };
        let first = self.corner(r, 0);
        vec![
            Point::at(c.0, c.1),
            Point::at(hole.0, hole.1),
            Point::at(first.0, first.1),
            Point { tip_count: Some(i64::from(self.sides)), ..Point::named(c.0 - r, self.sides_at, if self.split { "split" } else { "single" }) },
            Point { tip_count: Some(i64::from(self.sections)), ..Point::named(c.0 + r, self.sections_at, format!("{},{}", self.sides, self.sections)) },
        ]
    }

    fn values(&self) -> Vec<(&'static str, String)> {
        vec![
            ("radius0", num(self.radius)),
            ("radius1", num(self.inner)),
            ("nodes", self.sides.to_string()),
            ("sides", self.sections.to_string()),
            ("rotation", num(self.rotation)),
            ("split", self.split.to_string()),
        ]
    }

    fn tip(&self, i: usize) -> Tip {
        match i {
            0 => Tip::of("Inner polygon (drag from the center)"),
            1 => Tip::of("Inner polygon"),
            2 => Tip::of("Size and rotation (Alt: rotation only)"),
            3 => Tip { text: "Sides: {n} (Alt: split)", n: Some(i64::from(self.sides)) },
            _ => Tip { text: "Sections: {n}", n: Some(i64::from(self.sections)) },
        }
    }

    /// The circle through its corners.
    fn bounds(&self) -> (f64, f64, f64, f64) {
        let r = self.radius;
        (self.center.0 - r, self.center.1 - r, 2.0 * r, 2.0 * r)
    }
}
