//! Where a document's canvas is on screen: the conversions between canvas (document) pixels and
//! screen points that every tool on the canvas needs.

use egui::{Pos2, pos2};

/// A document window's canvas on screen: where canvas (0, 0) is and how many screen points a
/// canvas pixel takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// The screen point of canvas (0, 0).
    pub origin: Pos2,
    /// Screen points per canvas pixel.
    pub zoom: f32,
}

impl Viewport {
    /// Canvas pixels are screen points (tests and previews drawn at 100%).
    #[cfg(test)]
    pub const IDENTITY: Self = Self {
        origin: Pos2::ZERO,
        zoom: 1.0,
    };

    /// The screen point of canvas point (`x`, `y`).
    pub fn to_screen(self, (x, y): (f64, f64)) -> Pos2 {
        pos2(self.origin.x + x as f32 * self.zoom, self.origin.y + y as f32 * self.zoom)
    }

    /// The canvas point under screen point `p`.
    pub fn to_doc(self, p: Pos2) -> (f64, f64) {
        (((p.x - self.origin.x) / self.zoom) as f64, ((p.y - self.origin.y) / self.zoom) as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let vp = Viewport {
            origin: pos2(100.0, 40.0),
            zoom: 2.0,
        };
        assert_eq!(vp.to_screen((10.0, 5.0)), pos2(120.0, 50.0));
        assert_eq!(vp.to_doc(pos2(120.0, 50.0)), (10.0, 5.0));
    }
}
