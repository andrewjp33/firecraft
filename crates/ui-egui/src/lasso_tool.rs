//! The Lasso and Polygon Lasso on the canvas (Fireworks MX, measured 2026-12-04; see
//! docs/behavior/selection.md). The engine's `DocState::lasso` makes the selection; this keeps
//! the points while they're drawn and shows them.
//!
//! * **Lasso**: a drag draws freehand, closed back to its start when let go. A click deselects.
//! * **Polygon Lasso**: each click adds a corner, a drag adds where it was pressed and where it
//!   was let go. A click on the first corner (within a few screen pixels) or a double-click
//!   closes it; Enter closes it too (FireCraft's addition). Shift snaps each side to 8
//!   directions. Another tool drops it, and so does Escape (the next Escape, in the app's
//!   `escape`, ends bitmap editing and chooses the Pointer).
//! * Both read Shift (add), Alt (subtract) and Shift+Alt (intersect) when they start; a press
//!   inside the selection drags it, a click inside it deselects, as the Marquee does.

use egui::{Painter, Pos2, Shape, Stroke};
use firecraft_engine::{DocState, ToolOptions};
use firecraft_raster::mask::Combine;

use crate::{Viewport, theme};

/// How near the first corner (screen pixels, each way) a click closes the Polygon Lasso.
/// Fireworks MX closed at 5 pixels every way tried and at 6 to the right and up, not left or
/// down; FireCraft takes the same 5 every way.
pub const CLOSE_DISTANCE: f32 = 5.5;

/// A Lasso or Polygon Lasso being drawn on one document.
#[derive(Clone, Debug, Default)]
pub struct Drawing {
    /// Canvas points so far.
    pub points: Vec<(f64, f64)>,
    /// How the finished shape combines with the selection (from the modifiers when it began).
    pub combine: Combine,
}

impl Drawing {
    pub fn new(start: (f64, f64), combine: Combine) -> Self {
        Self {
            points: vec![start],
            combine,
        }
    }

    /// Add `p` unless it's where the last point is.
    pub fn push(&mut self, p: (f64, f64)) {
        if self.points.last() != Some(&p) {
            self.points.push(p);
        }
    }

    /// The corner canvas point `q` makes: with Shift (`snap`), on the nearest of the 8
    /// directions (45-degree steps) from the last corner, keeping the longer of its horizontal
    /// and vertical distances, as Fireworks MX. (Fireworks MX measures from where the last
    /// corner was clicked, not where Shift put it, so after a snapped corner the next side can
    /// come out at any angle; FireCraft measures from the corner, so every Shift side is one of
    /// the 8 directions.)
    pub fn next(&self, q: (f64, f64), snap: bool) -> (f64, f64) {
        match self.points.last() {
            Some(&last) if snap => crate::path_tool::constrain(last, q),
            _ => q,
        }
    }

    /// Whether screen point `at` closes the polygon: on its first corner, once it has another.
    pub fn closes_at(&self, at: Pos2, vp: Viewport, ppp: f32) -> bool {
        let Some(&first) = self.points.first() else {
            return false;
        };
        let d = (at - vp.to_screen(first)) * ppp;
        self.points.len() >= 2 && d.x.abs() <= CLOSE_DISTANCE && d.y.abs() <= CLOSE_DISTANCE
    }

    /// Make the selection (fewer than three corners select nothing).
    pub fn finish(self, d: &mut DocState, opts: &ToolOptions) {
        d.lasso(&self.points, opts, self.combine);
    }

    /// Draw the outline so far in the path blue (Fireworks MX), with the line on to the pointer
    /// at `to` (the Polygon Lasso's next side) when given.
    pub fn draw(&self, p: &Painter, vp: Viewport, to: Option<Pos2>) {
        let mut pts: Vec<Pos2> = self.points.iter().map(|&q| vp.to_screen(q)).collect();
        pts.extend(to);
        if pts.len() >= 2 {
            p.add(Shape::line(pts, Stroke::new(1.0, theme::HANDLE_BLUE)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    /// Measured in Fireworks MX (2026-12-05): from (120, 30), Shift at (70, 110) put the corner
    /// at (40, 110); from (20, 20), Shift at (100, 55) gave (100, 100).
    #[test]
    fn shift_snaps_to_eight_directions_keeping_the_longer_side() {
        let mut l = Drawing::new((20.0, 20.0), Combine::Replace);
        assert_eq!(l.next((100.0, 55.0), true), (100.0, 100.0));
        assert_eq!(l.next((100.0, 55.0), false), (100.0, 55.0));
        l.push((120.0, 30.0));
        assert_eq!(l.next((70.0, 110.0), true), (40.0, 110.0));
        assert_eq!(l.next((200.0, 40.0), true), (200.0, 30.0), "horizontal");
        assert_eq!(l.next((125.0, 0.0), true), (120.0, 0.0), "vertical");
        // From the corner Shift made, not from where it was clicked.
        l.push(l.next((180.0, 45.0), true));
        assert_eq!(l.next((260.0, 30.0), true), (260.0, 30.0));
    }

    #[test]
    fn closes_near_the_first_corner_only_once_there_is_another() {
        let vp = Viewport::IDENTITY;
        let mut l = Drawing::new((20.0, 20.0), Combine::Replace);
        assert!(!l.closes_at(pos2(20.0, 20.0), vp, 1.0), "a single corner can't close");
        l.push((120.0, 30.0));
        l.push((120.0, 30.0));
        assert_eq!(l.points.len(), 2, "a repeated point is added once");
        assert!(l.closes_at(pos2(25.0, 25.0), vp, 1.0));
        assert!(l.closes_at(pos2(15.0, 20.0), vp, 1.0));
        assert!(!l.closes_at(pos2(27.0, 20.0), vp, 1.0));
        // Screen pixels, whatever the zoom.
        let zoomed = Viewport { origin: pos2(0.0, 0.0), zoom: 4.0 };
        assert!(l.closes_at(pos2(85.0, 80.0), zoomed, 1.0));
        assert!(!l.closes_at(pos2(80.0, 90.0), zoomed, 1.0));
    }
}
