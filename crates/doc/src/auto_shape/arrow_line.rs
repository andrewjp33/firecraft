//! Arrow Line: a straight line between two control points, each end with a head of its own: none,
//! an open or a filled arrowhead, a tail or a box. Clicking an end's control point switches its
//! head to the next. All its paths take the tool's stroke (a black 1-pixel line without one).

use super::{Keys, Paint, Point, Pt, Shape, Stored, Style, Template, Tip, node, num, text};
use crate::{Contour, Element};

/// An end's head, in the order a click goes through them (Fireworks CS6's names in the file).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Head {
    None,
    Head1,
    Head2,
    Tail,
    Box,
}

impl Head {
    const ALL: [Self; 5] = [Self::None, Self::Head1, Self::Head2, Self::Tail, Self::Box];

    fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Head1 => "Head1",
            Self::Head2 => "Head2",
            Self::Tail => "Tail",
            Self::Box => "Box",
        }
    }

    /// From a value like `Head1,None,Head1,Head2,Tail,Box`: its first name.
    fn parse(v: &str) -> Option<Self> {
        let first = v.split(',').next()?.trim();
        Self::ALL.into_iter().find(|h| h.name() == first)
    }

    fn number(self) -> usize {
        Self::ALL.iter().position(|h| *h == self).unwrap_or(0)
    }

    fn next(self) -> Self {
        Self::ALL.get((self.number() + 1) % Self::ALL.len()).copied().unwrap_or(Self::None)
    }

    /// The value Fireworks writes: the head, then the list to choose from.
    fn value(self) -> String {
        format!("{},None,Head1,Head2,Tail,Box", self.name())
    }
}

/// `p` from `from` in steps of 45 degrees, keeping the larger of its distances across and down:
/// Fireworks MX's Line tool with Shift (measured: 80, 20 gave a level line 80 long; 80, 60 gave
/// 80, 80).
fn snap(from: Pt, p: Pt) -> Pt {
    let (dx, dy) = (p.0 - from.0, p.1 - from.1);
    let far = dx.abs().max(dy.abs());
    if far == 0.0 {
        return from;
    }
    let step = (dy.atan2(dx) / std::f64::consts::FRAC_PI_4).round() * std::f64::consts::FRAC_PI_4;
    let unit = |v: f64| if v > 0.5 { 1.0 } else if v < -0.5 { -1.0 } else { 0.0 };
    (from.0 + unit(step.cos()) * far, from.1 + unit(step.sin()) * far)
}

/// An arrow line, in its own coordinates.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ArrowLine {
    ends: [Pt; 2],
    heads: [Head; 2],
}

// `ends` and `heads` are indexed 0 (the start) or 1 (the end) only.
#[allow(clippy::indexing_slicing)]
impl ArrowLine {
    /// A click's length: 100 to the right.
    const LENGTH: f64 = 100.0;

    /// A new one from where the drag began to where it ended (Shift: in steps of 45 degrees, as the
    /// Line tool), or 100 long to the right from a click; an open arrowhead at the end.
    pub(super) fn new(from: Pt, to: Pt, keys: Keys) -> (Self, Template) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let to = if dx.hypot(dy) < 1.0 {
            (from.0 + Self::LENGTH, from.1)
        } else if keys.shift {
            snap(from, to)
        } else {
            to
        };
        let line = Self { ends: [from, to], heads: [Head::None, Head::Head1] };
        let points = vec![("Head: 1 of 5", true, true), ("Head: 2 of 5", true, true)];
        let fixed = vec![("shapeName", "arrowtool".to_owned())];
        let template = Template { points, fixed, constants: Vec::new(), paths: vec![Style::Line; 3], scale: None };
        (line, template)
    }

    pub(super) fn read(el: &Element, stored: &[Stored]) -> Option<Self> {
        let head = |k: &str| text(el, k).and_then(|t| Head::parse(&t));
        Some(Self { ends: [stored.first()?.at, stored.get(1)?.at], heads: [head("t1")?, head("t2")?] })
    }

    /// End `i`'s head, its nodes.
    fn head(&self, i: usize) -> (Vec<Pt>, bool) {
        let (p, other) = (self.ends[i], self.ends[1 - i]);
        let far = (p.0 - other.0).hypot(p.1 - other.1).max(1e-9);
        // Toward this end, and across.
        let u = ((p.0 - other.0) / far, (p.1 - other.1) / far);
        let n = (-u.1, u.0);
        let at = |a: f64, b: f64| (p.0 + a * u.0 + b * n.0, p.1 + a * u.1 + b * n.1);
        match self.heads[i] {
            Head::None => (vec![p, p, p], false),
            Head::Head1 => (vec![at(-8.66, -5.0), p, at(-8.66, 5.0)], false),
            Head::Head2 => (vec![at(-8.66, -5.0), p, at(-8.66, 5.0)], true),
            Head::Tail => (vec![at(7.071, 7.071), p, at(7.071, -7.071), at(-7.929, -7.071), at(-20.0, 0.0), at(-7.929, 7.071)], true),
            Head::Box => {
                // Square to the line from the start to the end, at either end.
                let (s, e) = (self.ends[0], self.ends[1]);
                let len = (e.0 - s.0).hypot(e.1 - s.1).max(1e-9);
                let v = ((e.0 - s.0) / len, (e.1 - s.1) / len);
                let turn = |a: f64, b: f64| (p.0 + a * v.0 - b * v.1, p.1 + a * v.1 + b * v.0);
                let h = 3.536;
                (vec![turn(-h, -h), turn(-h, h), turn(h, h), turn(h, -h)], true)
            }
        }
    }
}

#[allow(clippy::indexing_slicing)]
impl Shape for ArrowLine {
    /// An end's control point moves that end (measured); Shift keeps it in steps of 45 degrees
    /// from the other end, as the Line tool.
    fn drag(&mut self, i: usize, p: Pt, keys: Keys) -> bool {
        if i > 1 {
            return false;
        }
        self.ends[i] = if keys.shift { snap(self.ends[1 - i], p) } else { p };
        true
    }

    /// An end's control point switches its head to the next (measured).
    fn click(&mut self, i: usize, _keys: Keys) -> bool {
        if i > 1 {
            return false;
        }
        self.heads[i] = self.heads[i].next();
        true
    }

    /// The line, the start's head and the end's.
    fn paths(&self) -> Vec<Vec<Contour>> {
        let at = |p: Pt| node(p, p, p);
        let line = Contour { points: self.ends.iter().map(|p| at(*p)).collect(), closed: false };
        let heads = (0..2).map(|i| {
            let (nodes, closed) = self.head(i);
            vec![Contour { points: nodes.into_iter().map(at).collect(), closed }]
        });
        std::iter::once(vec![line]).chain(heads).collect()
    }

    fn paint(&self, path: usize) -> Paint {
        match path.checked_sub(1).and_then(|i| self.heads.get(i)) {
            None => Paint::Line,
            Some(Head::None) => Paint::Hidden,
            Some(Head::Head1) => Paint::Line,
            Some(_) => Paint::Filled,
        }
    }

    fn points(&self) -> Vec<Point> {
        self.ends.iter().zip(self.heads).map(|(p, h)| Point { tip_count: Some(h.number() as i64 + 1), ..Point::at(p.0, p.1) }).collect()
    }

    fn values(&self) -> Vec<(&'static str, String)> {
        let [a, b] = self.ends;
        vec![
            ("x1", num(a.0)),
            ("y1", num(a.1)),
            ("x2", num(b.0)),
            ("y2", num(b.1)),
            ("t1", self.heads[0].value()),
            ("t2", self.heads[1].value()),
        ]
    }

    fn tip(&self, i: usize) -> Tip {
        Tip { text: "Head: {n} of 5 (click for the next)", n: Some(self.heads[i.min(1)].number() as i64 + 1) }
    }
}
