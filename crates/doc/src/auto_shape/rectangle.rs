//! Rounded, Beveled and Chamfer Rectangle: one shape, a rectangle whose four corners are cut by a
//! size each, in one of three ways: rounded, beveled (straight) or chamfered (rounded inward). The
//! three tools differ only in the corners they start with; clicking a corner's control point
//! switches the type.

use super::{KAPPA, Keys, Point, Pt, Shape, ShapeKind, Stored, Style, Template, Tip, drag_box, node, num, text, value};
use crate::{Contour, Element};

/// How a corner is cut, as its control point's name has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Corner {
    Beveled = 0,
    Rounded = 1,
    Chamfer = 2,
}

impl Corner {
    fn parse(name: &str) -> Option<Self> {
        match name.trim() {
            "0" => Some(Self::Beveled),
            "1" => Some(Self::Rounded),
            "2" => Some(Self::Chamfer),
            _ => None,
        }
    }

    fn of(kind: ShapeKind) -> Self {
        match kind {
            ShapeKind::BeveledRectangle => Self::Beveled,
            ShapeKind::ChamferRectangle => Self::Chamfer,
            _ => Self::Rounded,
        }
    }

    /// The next type a click gives.
    fn next(self) -> Self {
        match self {
            Self::Beveled => Self::Rounded,
            Self::Rounded => Self::Chamfer,
            Self::Chamfer => Self::Beveled,
        }
    }
}

/// A rectangle with cut corners, in its own coordinates.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Rectangle {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    /// Each corner's size, clockwise from the top left.
    corner: [f64; 4],
    cut: [Corner; 4],
    /// The corners change together.
    locked: bool,
}

// The corners are indexed 0 to 3 only.
#[allow(clippy::indexing_slicing)]
impl Rectangle {
    /// A click's size.
    const SIZE: (f64, f64) = (200.0, 150.0);
    /// The resize control point's distance from the bottom right corner, both ways.
    const GAP: f64 = 10.0;
    const CORNER_TIP: &str = "Corner size (click: next corner type; Alt: this corner only)";

    /// A new one: the drag's box, or 200 by 150 from a click; corners a quarter of the shorter side.
    pub(super) fn new(kind: ShapeKind, from: Pt, to: Pt, keys: Keys) -> (Self, Template) {
        let (mut x, mut y, mut w, mut h) = drag_box(from, to, keys);
        if w < 1.0 && h < 1.0 {
            (x, y, w, h) = (from.0, from.1, Self::SIZE.0, Self::SIZE.1);
        }
        let (w, h) = (w.max(1.0), h.max(1.0));
        let c = w.min(h) / 4.0;
        let rect = Self { x, y, width: w, height: h, corner: [c; 4], cut: [Corner::of(kind); 4], locked: true };
        let corner = (Self::CORNER_TIP, false, true);
        let points = vec![corner, corner, corner, corner, ("Size", false, true)];
        let fixed = vec![("shapeName", "rectangle".to_owned())];
        (rect, Template { points, fixed, constants: Vec::new(), paths: vec![Style::Filled], scale: None })
    }

    pub(super) fn read(kind: ShapeKind, el: &Element, stored: &[Stored]) -> Option<Self> {
        let (width, height) = (value(el, "width")?, value(el, "height")?);
        let corner = [value(el, "corner0")?, value(el, "corner1")?, value(el, "corner2")?, value(el, "corner3")?];
        let size = stored.get(4)?.at;
        let mut cut = [Corner::of(kind); 4];
        for (c, s) in cut.iter_mut().zip(stored) {
            *c = Corner::parse(&s.name).unwrap_or(*c);
        }
        Some(Self {
            x: size.0 - width - Self::GAP,
            y: size.1 - height - Self::GAP,
            width,
            height,
            corner,
            cut,
            locked: text(el, "locked").is_none_or(|t| t != "false"),
        })
    }

    /// A corner's largest size: half the shorter side.
    fn most(&self) -> f64 {
        self.width.min(self.height).max(0.0) / 2.0
    }

    /// Corner `i` itself, and the corners its cut runs between: on the side before it and after
    /// it, going clockwise.
    fn ends(&self, i: usize, r: f64) -> (Pt, Pt, Pt) {
        let (x0, y0, x1, y1) = (self.x, self.y, self.x + self.width, self.y + self.height);
        match i {
            0 => ((x0, y0), (x0, y0 + r), (x0 + r, y0)),
            1 => ((x1, y0), (x1 - r, y0), (x1, y0 + r)),
            2 => ((x1, y1), (x1, y1 - r), (x1 - r, y1)),
            _ => ((x0, y1), (x0 + r, y1), (x0, y1 - r)),
        }
    }
}

#[allow(clippy::indexing_slicing)]
impl Shape for Rectangle {
    /// A corner's control point sizes it, its distance along the top or bottom side from the
    /// corner, and the other corners by as much (Alt: its own only; `locked` stays); the last one
    /// resizes, keeping the top left (measured with the mouse: only where it is let go counts).
    fn drag(&mut self, i: usize, p: Pt, keys: Keys) -> bool {
        match i {
            0..=3 => {
                let along = if i == 0 || i == 3 { p.0 - self.x } else { self.x + self.width - p.0 };
                // Not moved along the side: a click, when let go there (CS6, with the mouse too).
                if along == self.corner[i] {
                    return false;
                }
                let most = self.most();
                if keys.alt || !self.locked {
                    self.corner[i] = along.clamp(0.0, most);
                } else {
                    // Every corner by as much (measured: unequal corners stay unequal).
                    let by = along - self.corner[i];
                    for c in &mut self.corner {
                        *c = (*c + by).clamp(0.0, most);
                    }
                }
            }
            4 => {
                self.width = (p.0 - self.x - Self::GAP).max(1.0);
                self.height = (p.1 - self.y - Self::GAP).max(1.0);
            }
            _ => return false,
        }
        true
    }

    /// A corner's control point switches the corners' type to the one after its own (Alt: its own
    /// only, measured).
    fn click(&mut self, i: usize, keys: Keys) -> bool {
        if i > 3 {
            return false;
        }
        let next = self.cut[i].next();
        if self.locked && !keys.alt {
            self.cut = [next; 4];
        } else {
            self.cut[i] = next;
        }
        true
    }

    /// Eight nodes, two per corner (on top of each other where it has no size), from the top
    /// left's left one, clockwise.
    fn paths(&self) -> Vec<Vec<Contour>> {
        let mut points = Vec::with_capacity(8);
        for i in 0..4 {
            let r = self.corner[i].clamp(0.0, self.most());
            let (c, a, b) = self.ends(i, r);
            // Rounded: handles toward the corner; chamfered: toward the corner mirrored inward.
            let toward = match self.cut[i] {
                Corner::Beveled => None,
                Corner::Rounded => Some(c),
                Corner::Chamfer => Some((a.0 + b.0 - c.0, a.1 + b.1 - c.1)),
            };
            let pull = |p: Pt| toward.map_or(p, |t| (p.0 + (t.0 - p.0) * KAPPA, p.1 + (t.1 - p.1) * KAPPA));
            points.push(node(a, a, pull(a)));
            points.push(node(b, pull(b), b));
        }
        vec![vec![Contour { points, closed: true }]]
    }

    fn points(&self) -> Vec<Point> {
        let (x0, y0, x1, y1) = (self.x, self.y, self.x + self.width, self.y + self.height);
        let c = self.corner;
        let at = [(x0 + c[0], y0), (x1 - c[1], y0), (x1 - c[2], y1), (x0 + c[3], y1)];
        let mut points: Vec<Point> = at.iter().zip(self.cut).map(|(p, t)| Point::named(p.0, p.1, t as u8)).collect();
        points.push(Point::at(x1 + Self::GAP, y1 + Self::GAP));
        points
    }

    fn values(&self) -> Vec<(&'static str, String)> {
        let c = self.corner;
        vec![
            ("width", num(self.width)),
            ("height", num(self.height)),
            ("corner0", num(c[0])),
            ("corner1", num(c[1])),
            ("corner2", num(c[2])),
            ("corner3", num(c[3])),
            ("locked", self.locked.to_string()),
        ]
    }

    fn tip(&self, i: usize) -> Tip {
        match i {
            0..=3 => Tip::of(Self::CORNER_TIP),
            _ => Tip::of("Size"),
        }
    }
}
