//! Connector Line: a line from a start to an end in three straight legs, across, along a middle
//! line and across again, its two corners optionally rounded. Clicking the middle's control point
//! turns it a quarter turn about that point. Measured in Fireworks CS6 with the mouse (its script
//! call fails for this shape).

use super::{KAPPA, Keys, Point, Pt, Shape, Stored, Style, Template, Tip, node, num, value};
use crate::{BezierPoint, Contour, Element};

/// A connector, in its own coordinates.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Connector {
    start: Pt,
    end: Pt,
    /// How many quarter turns from the first: even, the legs go across, down the middle line and
    /// across (the middle line upright); odd, the other way round.
    mode: u8,
    /// Where the middle line is: an x (even modes) or a y (odd).
    middle: f64,
    /// The corners' radii, at the start's leg and at the end's.
    corner: [f64; 2],
}

/// JavaScript's `Math.round`: halves up.
fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

fn sign(v: f64) -> f64 {
    if v < 0.0 { -1.0 } else { 1.0 }
}

impl Connector {
    /// A click's size: 200 by 200 from the click.
    const SIZE: f64 = 200.0;

    /// A new one from where the drag began to where it ended (or 200 by 200 down and right from a
    /// click), its middle line halfway.
    pub(super) fn new(from: Pt, to: Pt, _keys: Keys) -> (Self, Template) {
        let to = if (to.0 - from.0).hypot(to.1 - from.1) < 1.0 { (from.0 + Self::SIZE, from.1 + Self::SIZE) } else { to };
        let c = Self { start: from, end: to, mode: 0, middle: (from.0 + to.0) / 2.0, corner: [0.0; 2] };
        let corner = "Corners (Alt: one corner)";
        let points = vec![("Click to turn", false, true), ("Start", false, true), ("End", false, true), (corner, false, true), (corner, false, true)];
        let fixed = vec![("shapeName", "connector".to_owned())];
        (c, Template { points, fixed, constants: Vec::new(), paths: vec![Style::Line], scale: None })
    }

    pub(super) fn read(el: &Element, stored: &[Stored]) -> Option<Self> {
        let mode = (value(el, "mode")?.round() as i64).rem_euclid(4) as u8;
        let mid = stored.first()?.at;
        Some(Self {
            start: stored.get(1)?.at,
            end: stored.get(2)?.at,
            mode,
            middle: if mode.is_multiple_of(2) { mid.0 } else { mid.1 },
            corner: [value(el, "corner1")?.abs(), value(el, "corner2")?.abs()],
        })
    }

    fn across(&self) -> bool {
        self.mode.is_multiple_of(2)
    }

    /// A point given along the legs' axis (`a`) and the middle line's (`b`).
    fn at(&self, a: f64, b: f64) -> Pt {
        if self.across() { (a, b) } else { (b, a) }
    }

    /// The start's and the end's coordinates along the legs (`.0`) and the middle line (`.1`).
    fn split(&self, p: Pt) -> (f64, f64) {
        if self.across() { p } else { (p.1, p.0) }
    }

    /// The largest corner: the shortest of the two legs and half the middle one.
    fn most(&self) -> f64 {
        let (s, e) = (self.split(self.start), self.split(self.end));
        (s.0 - self.middle).abs().min((e.0 - self.middle).abs()).min((e.1 - s.1).abs() / 2.0)
    }

    /// The middle's control point: on the middle line, halfway between the ends (rounded).
    fn center(&self) -> Pt {
        let (s, e) = (self.split(self.start), self.split(self.end));
        self.at(self.middle, js_round((s.1 + e.1) / 2.0))
    }

    /// The corners' signed offsets from the middle line, toward the start and the end.
    fn corners(&self) -> (f64, f64) {
        let (s, e) = (self.split(self.start), self.split(self.end));
        let [r1, r2] = self.corner;
        (sign(s.0 - self.middle) * r1, sign(e.0 - self.middle) * r2)
    }
}

impl Shape for Connector {
    /// The middle's control point moves the middle line, between the ends; an end's moves that end;
    /// a corner's sizes it, along its leg from the middle line, and the other by as much (Alt: its
    /// own only).
    fn drag(&mut self, i: usize, p: Pt, keys: Keys) -> bool {
        let (s, e) = (self.split(self.start), self.split(self.end));
        let along = self.split(p).0;
        match i {
            0 => self.middle = along.clamp(s.0.min(e.0), s.0.max(e.0)),
            1 => self.start = p,
            2 => self.end = p,
            3 | 4 => {
                let (k, leg) = if i == 3 { (0, s.0) } else { (1, e.0) };
                let to = (along - self.middle) * sign(leg - self.middle);
                let most = self.most().max(0.0);
                // Alt: this corner only; else both by as much (measured).
                let by = to - self.corner.get(k).copied().unwrap_or(0.0);
                for (j, r) in self.corner.iter_mut().enumerate() {
                    if !keys.alt || j == k {
                        *r = (*r + by).clamp(0.0, most);
                    }
                }
            }
            _ => return false,
        }
        true
    }

    /// The middle's control point turns the connector a quarter turn clockwise about itself.
    fn click(&mut self, i: usize, _keys: Keys) -> bool {
        if i != 0 {
            return false;
        }
        let c = self.center();
        let turn = |p: Pt| (c.0 - (p.1 - c.1), c.1 + (p.0 - c.0));
        (self.start, self.end) = (turn(self.start), turn(self.end));
        self.mode = (self.mode + 1) % 4;
        self.middle = if self.across() { c.0 } else { c.1 };
        true
    }

    /// The start, two nodes at each corner (on top of each other without rounding), the end; the
    /// rounded corners' handles toward the corner, rounded to whole pixels.
    fn paths(&self) -> Vec<Vec<Contour>> {
        let (s, e) = (self.split(self.start), self.split(self.end));
        let (c1, c2) = self.corners();
        let (m, [r1, r2]) = (self.middle, self.corner);
        let way = sign(e.1 - s.1);
        let at = |a: f64, b: f64| self.at(a, b);
        // Handles of Fireworks' circle's length, rounded to whole pixels.
        let toward = |p: Pt, q: Pt, r: f64| {
            let (far, h) = ((q.0 - p.0).hypot(q.1 - p.1), js_round(KAPPA * r));
            if far < 1e-9 { p } else { (p.0 + (q.0 - p.0) / far * h, p.1 + (q.1 - p.1) / far * h) }
        };
        let (k1, k2) = (at(m, s.1), at(m, e.1));
        let a = at(m + c1, s.1);
        let b = at(m, s.1 + way * r1);
        let c = at(m, e.1 - way * r2);
        let d = at(m + c2, e.1);
        let corner = |p: Pt| node(p, p, p);
        let points: Vec<BezierPoint> = vec![
            corner(self.start),
            node(a, a, toward(a, k1, r1)),
            node(b, toward(b, k1, r1), b),
            node(c, c, toward(c, k2, r2)),
            node(d, toward(d, k2, r2), d),
            corner(self.end),
        ];
        vec![vec![Contour { points, closed: false }]]
    }

    fn points(&self) -> Vec<Point> {
        let (s, e) = (self.split(self.start), self.split(self.end));
        let (c1, c2) = self.corners();
        let mid = self.center();
        let (a, d) = (self.at(self.middle + c1, s.1), self.at(self.middle + c2, e.1));
        vec![
            Point::named(mid.0, mid.1, self.mode),
            Point::at(self.start.0, self.start.1),
            Point::at(self.end.0, self.end.1),
            Point::at(a.0, a.1),
            Point::at(d.0, d.1),
        ]
    }

    fn values(&self) -> Vec<(&'static str, String)> {
        let (s, e) = (self.split(self.start), self.split(self.end));
        let (c1, c2) = self.corners();
        // The span across the middle line, as the first mode sees it.
        let span = match self.mode {
            0 => e.1 - s.1,
            1 => s.1 - e.1,
            2 => s.1 - e.1,
            _ => e.1 - s.1,
        };
        let (height, width) = if self.across() { (num(span), "-1".to_owned()) } else { ("-1".to_owned(), num(span)) };
        vec![
            ("mode", self.mode.to_string()),
            ("offset1", num(s.0 - self.middle)),
            ("offset2", num(e.0 - self.middle)),
            ("corner1", num(c1)),
            ("corner2", num(c2)),
            ("height", height),
            ("width", width),
        ]
    }

    fn tip(&self, i: usize) -> Tip {
        Tip::of(match i {
            0 => "Click to turn (drag: the middle)",
            1 => "Start",
            2 => "End",
            _ => "Corners (Alt: one corner)",
        })
    }
}
