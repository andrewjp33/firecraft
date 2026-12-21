//! Measure Tool: a dimension line between two points, an arrowhead and a tick at each end, and its
//! length in a label in a gap in the middle (inside the ends when there's room, else outside).
//! Measured in Fireworks CS6 with the mouse (its script call fails for this shape).

use super::{Keys, Label, Paint, Point, Pt, Shape, Stored, Style, Template, Tip, matrix, node, num, shape_node, snap};
use crate::{Contour, Element, ElementKind};

/// A measure, in its own coordinates.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Measure {
    ends: [Pt; 2],
    /// How far the line was moved across itself from the points it measures (along the line's
    /// left-hand normal): the ticks reach from those points to the line. Fireworks keeps it only
    /// in the ticks.
    offset: f64,
}

/// The label's gap in the middle of the line, the arrowheads' length and half width, the ticks'
/// half length.
const GAP: f64 = 60.0;
const HEAD: f64 = 6.928;
const HALF: f64 = 4.0;
const TICK: f64 = 15.0;

// `ends` is indexed 0 and 1 only.
#[allow(clippy::indexing_slicing)]
impl Measure {
    /// A new one from where the drag began to where it ended (Shift: in steps of 45 degrees, as the
    /// Line tool), or 100 to the right from a click.
    pub(super) fn new(from: Pt, to: Pt, keys: Keys) -> (Self, Template) {
        let to = if (to.0 - from.0).hypot(to.1 - from.1) < 1.0 {
            (from.0 + 100.0, from.1)
        } else if keys.shift {
            snap(from, to)
        } else {
            to
        };
        let m = Self { ends: [from, to], offset: 0.0 };
        let ends = ("Length: 100 px", true, true);
        let points = vec![ends, ends, ("Drag to move it across", true, true), ("Drag to move it across", true, true)];
        let fixed = vec![("shapeName", "measure".to_owned())];
        let template = Template { points, fixed, constants: Vec::new(), paths: vec![Style::Line], scale: None };
        (m, template)
    }

    pub(super) fn read(el: &Element, stored: &[Stored]) -> Option<Self> {
        let mut m = Self { ends: [stored.first()?.at, stored.get(1)?.at], offset: 0.0 };
        // The start's tick: 15 past the line one way and past the measured point the other.
        let ElementKind::Group(children) = &el.kind else { return None };
        let back = shape_node(&el.raw).map(matrix)?.invert()?;
        if let Some(ElementKind::Path(p)) = children.iter().map(|c| &c.kind).find(|k| matches!(k, ElementKind::Path(_)))
            && let Some([t0, t1]) = p.contours.get(4).map(|c| c.points.as_slice())
        {
            let (_, n) = m.axes();
            let a = m.ends[0];
            let across = |q: &crate::BezierPoint| {
                let q = back.apply(q.x, q.y);
                (q.0 - a.0) * n.0 + (q.1 - a.1) * n.1
            };
            m.offset = -(across(t0) + across(t1));
        }
        Some(m)
    }

    fn length(&self) -> f64 {
        let [a, b] = self.ends;
        (b.0 - a.0).hypot(b.1 - a.1)
    }

    /// Along the line from the start, and across it.
    fn axes(&self) -> (Pt, Pt) {
        let [a, b] = self.ends;
        let far = self.length().max(1e-9);
        let v = ((b.0 - a.0) / far, (b.1 - a.1) / far);
        (v, (-v.1, v.0))
    }

    /// How far the line's parts reach from each end toward the middle: up to the gap, or, with
    /// less room than an arrowhead (measured between 6.1 and 11.9 pixels), 15 outward.
    fn reach(&self) -> f64 {
        let room = (self.length() - GAP) / 2.0;
        if room > HEAD { room } else { -TICK }
    }

    /// The length as the label and the tips show it.
    fn rounded(&self) -> i64 {
        (self.length() + 0.5).floor() as i64
    }
}

#[allow(clippy::indexing_slicing)]
impl Shape for Measure {
    fn drag(&mut self, i: usize, p: Pt, keys: Keys) -> bool {
        let from = self.points().get(i).map_or(p, |q| q.at);
        self.drag_from(i, from, p, keys)
    }

    /// An end's control point moves that end (Shift: in steps of 45 degrees from the other, as the
    /// Line tool; FireCraft's, CS6's not measured); the others move the whole line across itself
    /// (measured: a level line dragged by 17, 11 goes 11 down).
    fn drag_from(&mut self, i: usize, from: Pt, p: Pt, keys: Keys) -> bool {
        match i {
            0 | 1 => self.ends[i] = if keys.shift { snap(self.ends[1 - i], p) } else { p },
            2 | 3 => {
                let (_, n) = self.axes();
                let across = (p.0 - from.0) * n.0 + (p.1 - from.1) * n.1;
                for e in &mut self.ends {
                    *e = (e.0 + across * n.0, e.1 + across * n.1);
                }
                self.offset += across;
            }
            _ => return false,
        }
        true
    }

    /// One path: the line's two parts, from each end; the arrowheads at the ends (pointing out
    /// when the parts are inside, in when they are out); the ticks across the ends, from the
    /// measured points to 15 past the line.
    fn paths(&self) -> Vec<Vec<Contour>> {
        let [a, b] = self.ends;
        let (v, n) = self.axes();
        let at = |p: Pt, along: f64, across: f64| (p.0 + along * v.0 + across * n.0, p.1 + along * v.1 + across * n.1);
        let open = |pts: Vec<Pt>| Contour { points: pts.into_iter().map(|p| node(p, p, p)).collect(), closed: false };
        let (r, inward) = (self.reach(), if self.reach() > 0.0 { 1.0 } else { -1.0 });
        let h = HEAD * inward;
        vec![vec![
            open(vec![a, at(a, r, 0.0)]),
            open(vec![b, at(b, -r, 0.0)]),
            open(vec![at(a, h, HALF * inward), a, at(a, h, -HALF * inward)]),
            open(vec![at(b, -h, -HALF * inward), b, at(b, -h, HALF * inward)]),
            // From the far side of the line or the measured point, to the near side of the other.
            open(vec![at(a, 0.0, TICK.max(TICK - self.offset)), at(a, 0.0, (-TICK).min(-TICK - self.offset))]),
            open(vec![at(b, 0.0, TICK.max(TICK - self.offset)), at(b, 0.0, (-TICK).min(-TICK - self.offset))]),
        ]]
    }

    /// A line, no fill: a fill given to the shape colors its length instead.
    fn paint(&self, _path: usize) -> Paint {
        Paint::Line
    }

    fn labels(&self) -> Vec<Label> {
        let [a, b] = self.ends;
        let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let (x, y) = ((mid.0 - 30.0 + 0.5).floor(), (mid.1 - 8.0 + 0.5).floor());
        vec![Label { text: format!("{} px", self.rounded()), rect: (x, y, x + 58.0, y + 13.0) }]
    }

    fn points(&self) -> Vec<Point> {
        let [a, b] = self.ends;
        let (v, _) = self.axes();
        let r = self.reach();
        let n = self.rounded();
        let end = |p: Pt| Point { tip_count: Some(n), ..Point::at(p.0, p.1) };
        vec![
            end(a),
            end(b),
            Point::at(a.0 + r * v.0, a.1 + r * v.1),
            Point::at(b.0 - r * v.0, b.1 - r * v.1),
        ]
    }

    fn values(&self) -> Vec<(&'static str, String)> {
        let [a, b] = self.ends;
        vec![("x1", num(a.0)), ("y1", num(a.1)), ("x2", num(b.0)), ("y2", num(b.1))]
    }

    fn tip(&self, i: usize) -> Tip {
        match i {
            0 | 1 => Tip { text: "Length: {n} px", n: Some(self.rounded()) },
            _ => Tip::of("Drag to move it across"),
        }
    }
}
