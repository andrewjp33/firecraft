//! Spiral: a logarithmic spiral from half a pixel out to its radius, a node every quarter turn; how
//! tightly it winds is set by a control point up and down its left side. Closed, it comes back in
//! along the turn inside its last and down to the center.

use super::{KAPPA, Keys, Point, Pt, Shape, Stored, Style, Template, Tip, node, num, text, value};
use crate::{BezierPoint, Contour, Element};

const QUARTER: f64 = std::f64::consts::FRAC_PI_2;

/// A spiral, in its own coordinates.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Spiral {
    center: Pt,
    radius: f64,
    /// Where its winding's control point is, from -1 at the top of its left side (tight) to 1 at
    /// the bottom (loose).
    wind: f64,
    closed: bool,
    clockwise: bool,
}

impl Spiral {
    /// The radius it starts at, and a new one's (it is drawn at this size and scaled).
    const START: f64 = 0.5;
    const RADIUS: f64 = 100.0;
    /// A new one's winding (Fireworks CS6's; its turns' control point 0.54 up its side).
    const WIND: f64 = -7.0 / 13.0;

    /// A new one, drawn at a radius of 100 and scaled to half the drag's longer side (as the Star),
    /// so that it has the same turns at any size.
    pub(super) fn new(from: Pt, to: Pt, keys: Keys) -> (Self, Template) {
        let (cx, cy, r) = super::star::Star::placed(from, to, keys.alt);
        let s = Self { center: (cx, cy), radius: Self::RADIUS, wind: Self::WIND, closed: false, clockwise: true };
        let points = vec![("Open or close the spiral", false, true), ("", false, false), ("Turns: 6", true, true)];
        let fixed = vec![("shapeName", "spiral".to_owned())];
        let scale = Some(((cx, cy), r / Self::RADIUS));
        (s, Template { points, fixed, constants: Vec::new(), paths: vec![Style::Line], scale })
    }

    pub(super) fn read(el: &Element, stored: &[Stored]) -> Option<Self> {
        let center = stored.first()?;
        Some(Self {
            center: center.at,
            radius: value(el, "radius")?.max(1.0),
            wind: value(el, "c2y")?.clamp(-1.0, 1.0),
            closed: center.name == "closed",
            clockwise: text(el, "clockwise").is_none_or(|t| t != "false"),
        })
    }

    /// The angle (radians) between its curve and the line to the center.
    fn pitch(&self) -> f64 {
        let t = (1.0 - self.wind) / 2.0 * 9.0;
        ((t + 1.0).ln() / 12f64.ln() * 39.0 + 50.0).to_radians()
    }

    /// How far round it goes, in radians.
    fn length(&self) -> f64 {
        (self.radius / Self::START).ln() * self.pitch().tan()
    }

    fn turns(&self) -> i64 {
        (self.length() / std::f64::consts::TAU).round() as i64
    }
}

impl Shape for Spiral {
    /// The winding's control point, up and down the left side (measured); the end's is hidden and
    /// does nothing, the center's is clicked.
    fn drag(&mut self, i: usize, p: Pt, _keys: Keys) -> bool {
        match i {
            1 => {}
            2 => self.wind = ((p.1 - self.center.1) / self.radius).clamp(-1.0, 1.0),
            _ => return false,
        }
        true
    }

    /// The center's control point opens or closes it (Fireworks CS6 does so on any drag of it).
    fn click(&mut self, i: usize, _keys: Keys) -> bool {
        self.closed ^= i == 0;
        i == 0
    }

    /// A node every quarter turn from the right of the center, clockwise (in the file's sense), the
    /// handles along the curve as long as Fireworks' circle's; the last, part of a turn, ends at the
    /// radius with handles of that part of the radius's. Closed: straight in to one turn inside the
    /// end, then back along the spiral to the center.
    fn paths(&self) -> Vec<Vec<Contour>> {
        let b = self.pitch();
        let grow = 1.0 / b.tan();
        let way = if self.clockwise { 1.0 } else { -1.0 };
        let (c, end) = (self.center, self.length());
        let far = |t: f64| Self::START * (t * grow).exp();
        let on = |t: f64| (c.0 + far(t) * t.cos(), c.1 + way * far(t) * t.sin());
        let along = |t: f64| ((t + b).cos(), way * (t + b).sin());
        // Handles `back` before and `on` after along the curve at angle `t`.
        let at = |t: f64, back: f64, ahead: f64| {
            let (p, f) = (on(t), along(t));
            node(p, (p.0 - f.0 * back, p.1 - f.1 * back), (p.0 + f.0 * ahead, p.1 + f.1 * ahead))
        };
        let quarters = (end / QUARTER - 1e-9).ceil().max(1.0) as usize;
        let part = end / QUARTER - (quarters - 1) as f64;
        let last = KAPPA * part * self.radius;
        let mut points: Vec<BezierPoint> = (0..quarters)
            .map(|k| {
                let t = k as f64 * QUARTER;
                let back = if k == 0 { 0.0 } else { KAPPA * far(t) };
                at(t, back, if k + 1 == quarters { last } else { KAPPA * far(t) })
            })
            .collect();
        points.push(at(end, last, 0.0));
        let inside = end - std::f64::consts::TAU;
        if self.closed && inside > 0.0 {
            // Fireworks CS6's handles on the way in: the last part's, a turn smaller (and a quarter
            // turn more at the next node).
            let q = (QUARTER * grow).exp();
            points.push(at(inside, 0.0, 0.0));
            if let Some(n) = points.last_mut() {
                let f = along(inside);
                n.succ = (-f.0 * last / q.powi(4), -f.1 * last / q.powi(4));
            }
            let from = (0..quarters).rev().find(|k| (*k as f64) * QUARTER < inside - 1e-9).unwrap_or(0);
            for k in (0..=from).rev() {
                let t = k as f64 * QUARTER;
                let back = if k == from { last / q.powi(5) } else { KAPPA * far(t) };
                let ahead = if k == 0 { 0.0 } else { KAPPA * far(t) };
                // Run backwards: the handle toward the outside comes first.
                points.push(at(t, -back, -ahead));
            }
        }
        vec![vec![Contour { points, closed: self.closed }]]
    }

    fn points(&self) -> Vec<Point> {
        let (c, r) = (self.center, self.radius);
        let end = self.paths().into_iter().flatten().next().and_then(|k| {
            let open = (self.length() / QUARTER - 1e-9).ceil().max(1.0) as usize;
            k.points.get(open).map(|n| (n.x, n.y))
        });
        let end = end.unwrap_or(c);
        vec![
            Point::named(c.0, c.1, if self.closed { "closed" } else { "open" }),
            Point::at(end.0, end.1),
            Point { tip_count: Some(self.turns()), ..Point::at(c.0 - r, c.1 + r * self.wind) },
        ]
    }

    fn values(&self) -> Vec<(&'static str, String)> {
        vec![("radius", num(self.radius)), ("c2y", num(self.wind)), ("clockwise", self.clockwise.to_string())]
    }

    fn tip(&self, i: usize) -> Tip {
        match i {
            0 => Tip::of("Click to open or close the spiral"),
            _ => Tip { text: "Turns: {n}", n: Some(self.turns()) },
        }
    }
}
