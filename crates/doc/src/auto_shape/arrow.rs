//! Arrow: a block arrow pointing right: a tail block as wide as the shaft is thick, the shaft, and
//! a head; its tail's top left corner optionally rounded. Measured in Fireworks CS6, by script
//! (its thickness's control point with the mouse, as the script call refuses it).

use super::{KAPPA, Keys, Point, Pt, Shape, Stored, Style, Template, Tip, drag_box, node, num, value};
use crate::{Contour, Element};

/// An arrow, in its own coordinates.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Arrow {
    /// The tail's left side.
    x: f64,
    /// The shaft's (and the tail's) top.
    top: f64,
    /// From the tail's left to the shaft's end (where the head starts).
    width: f64,
    /// The tail's height.
    height: f64,
    /// The shaft's height, and the tail's width.
    thickness: f64,
    roundness: f64,
    /// The head's height.
    head: f64,
    /// How far the tip is from the shaft's end.
    tip: f64,
    /// How far the head's back is pulled back over the shaft.
    back: f64,
}

impl Arrow {
    /// A click's box: 300 by 200 from the click.
    const SIZE: (f64, f64) = (300.0, 200.0);

    /// A new one filling the drag's box (Shift: square, Alt: around the start), or 300 by 200 from
    /// a click: the head a third of the length and the box's height, the shaft half as high.
    pub(super) fn new(from: Pt, to: Pt, keys: Keys) -> (Self, Template) {
        let (mut x, mut y, mut w, mut h) = drag_box(from, to, keys);
        if w < 1.0 && h < 1.0 {
            (x, y, w, h) = (from.0, from.1, Self::SIZE.0, Self::SIZE.1);
        }
        let (w, h) = (w.max(3.0), h.max(2.0));
        let (tip, t) = (w / 3.0, h / 2.0);
        let a = Self { x, top: y + (h - t) / 2.0, width: w - tip, height: t, thickness: t, roundness: 0.0, head: h, tip, back: 0.0 };
        let points = ["Roundness", "Thickness", "Length (up or down: the shaft)", "Tail", "Head size", "Tip"]
            .map(|t| (t, false, true))
            .to_vec();
        let fixed = vec![("shapeName", "arrow".to_owned()), ("awMin", "100".to_owned()), ("atMin", "0".to_owned())];
        (a, Template { points, fixed, constants: Vec::new(), paths: vec![Style::Filled], scale: None })
    }

    pub(super) fn read(el: &Element, stored: &[Stored]) -> Option<Self> {
        let roundness = value(el, "roundness")?;
        let corner = stored.first()?.at;
        Some(Self {
            x: corner.0 - roundness,
            top: corner.1,
            width: value(el, "width")?,
            height: value(el, "height")?,
            thickness: value(el, "thickness")?,
            roundness,
            head: value(el, "arrowWidth")?,
            tip: value(el, "arrowTip")?,
            back: value(el, "arrowLength")?,
        })
    }

    /// The shaft's end, and the middle of its height (the head's).
    fn end(&self) -> Pt {
        (self.x + self.width, self.top + self.thickness / 2.0)
    }
}

impl Shape for Arrow {
    fn drag(&mut self, i: usize, p: Pt, keys: Keys) -> bool {
        let from = self.points().get(i).map_or(p, |q| q.at);
        self.drag_from(i, from, p, keys)
    }

    /// Measured: the roundness is the control point's distance from the left, up to the thickness;
    /// the shaft's end moves the length across and the shaft and the head up or down (the tail's
    /// bottom stays, the tail no lower than the shaft); the tail's moves its left side and its bottom; the
    /// head's size, its height (both ways) and its back (only back over the shaft); the tip, its
    /// length; the thickness grows both ways from the head's middle, the tail with it, no thicker
    /// than the tail is high. Nothing gets shorter than the thickness.
    fn drag_from(&mut self, i: usize, from: Pt, p: Pt, _keys: Keys) -> bool {
        let (dx, dy) = (p.0 - from.0, p.1 - from.1);
        let (right, bottom, t) = (self.x + self.width, self.top + self.height, self.thickness);
        match i {
            // Up to the thickness; from there on (a second drag), up to the length and the tail's
            // height, the inner corner rounding too (as the L-Shape's, measured).
            0 => {
                let most = if self.roundness >= t { self.width.min(self.height) } else { t.min(self.height) };
                self.roundness = (p.0 - self.x).clamp(0.0, most);
            }
            1 => {
                let d = dx.min(self.height - t).max((1.0 - t) / 2.0);
                self.x -= d;
                self.top -= d;
                self.width += d;
                self.height += d;
                self.thickness += 2.0 * d;
                // A roundness up to the thickness stays within it (measured: 100 of 100, made 60
                // thick, is 60).
                if self.roundness <= t {
                    self.roundness = self.roundness.min(self.thickness);
                }
            }
            2 => {
                self.width = (self.width + dx).max(t);
                let top = (self.top + dy).min(bottom - t);
                self.height = bottom - top;
                self.top = top;
            }
            3 => {
                self.x = (self.x + dx).min(right - t);
                self.width = right - self.x;
                self.height = (self.height + dy).max(t);
            }
            4 => {
                self.head = (self.head - 2.0 * dy).max(0.0);
                self.back = (self.back - dx).clamp(0.0, self.width);
            }
            5 => self.tip = (self.tip + dx).max(0.0),
            _ => return false,
        }
        true
    }

    /// From the top left (after its rounding), clockwise: the shaft's top, the head's back, tip
    /// and back, the shaft's bottom, the tail's corner (twice) and bottom, the tail's left.
    fn paths(&self) -> Vec<Vec<Contour>> {
        let (x, top, t, r) = (self.x, self.top, self.thickness, self.roundness);
        let (end, mid) = self.end();
        let (back, half) = (end - self.back, self.head / 2.0);
        let corner = |p: Pt| node(p, p, p);
        // Rounded further than the shaft is thick, the inner corner rounds too, by the rest
        // (Fireworks CS6's own arrow: roundness 129, thickness 26).
        let ri = (r - t).max(0.0);
        let points = vec![
            node((x + r, top), (x + r - KAPPA * r, top), (x + r, top)),
            corner((end, top)),
            corner((back, mid - half)),
            corner((end + self.tip, mid)),
            corner((back, mid + half)),
            corner((end, top + t)),
            node((x + t + ri, top + t), (x + t + ri, top + t), (x + t + ri - KAPPA * ri, top + t)),
            node((x + t, top + t + ri), (x + t, top + t + ri - KAPPA * ri), (x + t, top + t + ri)),
            corner((x + t, top + self.height)),
            corner((x, top + self.height)),
            node((x, top + r), (x, top + r), (x, top + r - KAPPA * r)),
        ];
        vec![vec![Contour { points, closed: true }]]
    }

    fn points(&self) -> Vec<Point> {
        let (x, top, t) = (self.x, self.top, self.thickness);
        let (end, mid) = self.end();
        vec![
            Point::at(x + self.roundness, top),
            Point::at(x + t, top + self.height),
            Point::at(end, mid),
            Point::at(x + t / 2.0, top + self.height),
            Point::at(end - self.back, mid - self.head / 2.0),
            Point::at(end + self.tip, mid),
        ]
    }

    fn values(&self) -> Vec<(&'static str, String)> {
        vec![
            ("width", num(self.width)),
            ("height", num(self.height)),
            ("thickness", num(self.thickness)),
            ("roundness", num(self.roundness)),
            ("arrowWidth", num(self.head)),
            ("arrowTip", num(self.tip)),
            ("arrowLength", num(self.back)),
        ]
    }

    fn tip(&self, i: usize) -> Tip {
        Tip::of(match i {
            0 => "Roundness",
            1 => "Thickness",
            2 => "Length (up or down: the shaft)",
            3 => "Tail",
            4 => "Head size",
            _ => "Tip",
        })
    }
}
