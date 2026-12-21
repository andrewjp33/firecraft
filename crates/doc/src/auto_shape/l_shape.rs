//! L-Shape: an arm along the top and a leg down the left, both as thick as each other; its outer
//! corner optionally rounded.

use super::{KAPPA, Keys, Point, Pt, Shape, Stored, Style, Template, Tip, drag_box, node, num, value};
use crate::{Contour, Element};

/// An L, in its own coordinates.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct LShape {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    thickness: f64,
    /// The outer (top left) corner's radius.
    roundness: f64,
}

impl LShape {
    /// A click's size and thickness.
    const SIZE: f64 = 200.0;
    const THICKNESS: f64 = 100.0;

    /// A new one: the drag's box, as thick as a third of its shorter side, or 200 by 200 and 100
    /// thick from a click.
    pub(super) fn new(from: Pt, to: Pt, keys: Keys) -> (Self, Template) {
        let (mut x, mut y, mut w, mut h) = drag_box(from, to, keys);
        let mut t = w.min(h) / 3.0;
        if w < 1.0 && h < 1.0 {
            (x, y, w, h, t) = (from.0, from.1, Self::SIZE, Self::SIZE, Self::THICKNESS);
        }
        let t = t.max(1.0);
        let l = Self { x, y, width: w.max(t), height: h.max(t), thickness: t, roundness: 0.0 };
        let points = ["Roundness", "Thickness", "Width", "Height"].map(|t| (t, false, true)).to_vec();
        let fixed = vec![("shapeName", "lshape".to_owned())];
        (l, Template { points, fixed, constants: Vec::new(), paths: vec![Style::Filled], scale: None })
    }

    pub(super) fn read(el: &Element, stored: &[Stored]) -> Option<Self> {
        let roundness = value(el, "roundness")?;
        let corner = stored.first()?.at;
        Some(Self {
            x: corner.0 - roundness,
            y: corner.1,
            width: value(el, "width")?,
            height: value(el, "height")?,
            thickness: value(el, "thickness")?,
            roundness,
        })
    }
}

impl Shape for LShape {
    /// Measured: the roundness is the control point's distance from the left, up to the thickness
    /// (from there, a second drag goes on to the shorter side, the inner corner rounding too);
    /// the arm's end takes the arm (width, and the top with it); the leg's end the leg (the left
    /// side, and the height). Neither gets shorter than the thickness.
    fn drag(&mut self, i: usize, p: Pt, _keys: Keys) -> bool {
        let (right, bottom, t) = (self.x + self.width, self.y + self.height, self.thickness);
        match i {
            // Up to the thickness; from there on (a second drag), up to the shorter side.
            0 => {
                let most = if self.roundness >= t { self.width.min(self.height) } else { t.min(self.width).min(self.height) };
                self.roundness = (p.0 - self.x).clamp(0.0, most);
            }
            // Measured with the mouse: the L grows out to the top and left by the drag (its right
            // and bottom stay), twice as thick, no thicker than it is wide or high.
            1 => {
                let d = (p.0 - (self.x + t)).min(self.width - t).min(self.height - t).max((1.0 - t) / 2.0);
                self.x -= d;
                self.y -= d;
                self.width += d;
                self.height += d;
                self.thickness += 2.0 * d;
                if self.roundness <= t {
                    self.roundness = self.roundness.min(self.thickness);
                }
            }
            2 => {
                self.width = (p.0 - self.x).max(t);
                self.y = (p.1 - t / 2.0).min(bottom - t);
                self.height = bottom - self.y;
            }
            3 => {
                self.x = (p.0 - t / 2.0).min(right - t);
                self.width = right - self.x;
                self.height = (p.1 - self.y).max(t);
            }
            _ => return false,
        }
        true
    }

    /// Eight nodes from the top left (after its rounding), clockwise; the inner corner twice.
    fn paths(&self) -> Vec<Vec<Contour>> {
        let (x, y, t, r) = (self.x, self.y, self.thickness, self.roundness);
        let (x1, y1) = (x + self.width, y + self.height);
        let corner = |p: Pt| node(p, p, p);
        // Rounded further than it is thick, the inner corner rounds too, by the rest (as the
        // Arrow's, measured).
        let ri = (r - t).max(0.0);
        let points = vec![
            node((x + r, y), (x + r - KAPPA * r, y), (x + r, y)),
            corner((x1, y)),
            corner((x1, y + t)),
            node((x + t + ri, y + t), (x + t + ri, y + t), (x + t + ri - KAPPA * ri, y + t)),
            node((x + t, y + t + ri), (x + t, y + t + ri - KAPPA * ri), (x + t, y + t + ri)),
            corner((x + t, y1)),
            corner((x, y1)),
            node((x, y + r), (x, y + r), (x, y + r - KAPPA * r)),
        ];
        vec![vec![Contour { points, closed: true }]]
    }

    fn points(&self) -> Vec<Point> {
        let (x, y, t) = (self.x, self.y, self.thickness);
        let (x1, y1) = (x + self.width, y + self.height);
        vec![Point::at(x + self.roundness, y), Point::at(x + t, y1), Point::at(x1, y + t / 2.0), Point::at(x + t / 2.0, y1)]
    }

    fn values(&self) -> Vec<(&'static str, String)> {
        vec![
            ("width", num(self.width)),
            ("height", num(self.height)),
            ("thickness", num(self.thickness)),
            ("roundness", num(self.roundness)),
        ]
    }

    fn tip(&self, i: usize) -> Tip {
        Tip::of(match i {
            0 => "Roundness",
            1 => "Thickness",
            2 => "Width",
            _ => "Height",
        })
    }
}
