//! The Lasso and Polygon Lasso (Fireworks MX, measured 2026-12-04; docs/behavior/selection.md).
//!
//! Both select the inside of a polygon: the points a Lasso drag passed through, or the corners a
//! Polygon Lasso was clicked at, closed back to the first. Fireworks MX fills it with the
//! nonzero winding rule (a loop drawn twice around stays selected) and, as for vector paths:
//! * **Hard**: pixels whose centre is inside (`coverage_lasso_hard`);
//! * **Anti-alias**: 4 x 4 samples per pixel (`coverage_lasso`);
//! * **Feather**: the anti-aliased mask, feathered.
//!
//! Then, as a marquee, it is cut to the canvas (feather first) and recorded as "Select Pixels".

use std::sync::Arc;

use firecraft_raster::mask::Combine;
use firecraft_raster::{Edge, Mask};
use firecraft_stroke::coverage::{coverage_lasso, coverage_lasso_hard};
use firecraft_stroke::support::geom::{IRect, Vec2};

use crate::{DocState, ToolOptions, live_marquee};

/// The most pixels a lasso mask may cover past the canvas (a feather's reach and a pixel).
fn pad(edge: Edge) -> i64 {
    let feather = match edge {
        Edge::Feather(r) => i64::from(r.min(250)),
        _ => 0,
    };
    feather + 1
}

impl DocState {
    /// Select the inside of the polygon through `points` (canvas coordinates; closed back to the
    /// first) with the Lasso's Edge, combined with the selection as `combine` says. Fewer than
    /// three points select nothing and change nothing. Undo step "Select Pixels".
    pub fn lasso(&mut self, points: &[(f64, f64)], opts: &ToolOptions, combine: Combine) {
        let points: Vec<(f64, f64)> = points.iter().copied().filter(|(x, y)| x.is_finite() && y.is_finite()).collect();
        if points.len() < 3 {
            return;
        }
        let Some((ml, mt, mask)) = self.lasso_mask(&points, opts.lasso_edge) else {
            return;
        };
        // The bitmap being edited, else one under the lasso; on empty canvas, none (filling or
        // painting in it then makes a new bitmap), as for a marquee.
        let target = match &self.pixels {
            Some(p) => p.target,
            None => self.lasso_target(&points),
        };
        let base = self.pixels.clone();
        let next = Self::combined(base.clone(), target, ml, mt, mask, combine);
        self.select_step("Select Pixels", |s| s.apply_pixels(next, target));
        self.remember_live(live_marquee::LiveOp::Lasso { points: points.into() }, target, base, combine);
    }

    /// A bitmap under the lasso for a new selection: under the middle of its part on the canvas,
    /// else under its first point or one of its corners.
    pub(crate) fn lasso_target(&self, points: &[(f64, f64)]) -> Option<crate::ElementRef> {
        let (cw, ch) = (f64::from(self.doc.width), f64::from(self.doc.height));
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(x, y) in points {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let (x0, y0, x1, y1) = (x0.clamp(0.0, cw), y0.clamp(0.0, ch), x1.clamp(0.0, cw), y1.clamp(0.0, ch));
        std::iter::once(((x0 + x1) / 2.0, (y0 + y1) / 2.0))
            .chain(points.iter().copied())
            .find_map(|(x, y)| self.pixel_target(x, y))
    }

    /// The mask of the polygon through `points` with `edge`, cut to the canvas: its canvas
    /// position and the mask. `None` if it lies wholly off the canvas.
    pub(crate) fn lasso_mask(&self, points: &[(f64, f64)], edge: Edge) -> Option<(i64, i64, Mask)> {
        let pad = pad(edge);
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(x, y) in points {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        // Only what can reach the canvas: the part past it is cut anyway, and a feather reaches
        // in from at most `pad` pixels out.
        let (cw, ch) = (i64::from(self.doc.width), i64::from(self.doc.height));
        let ml = (x0.floor() as i64 - pad).max(-pad);
        let mt = (y0.floor() as i64 - pad).max(-pad);
        let mr = (x1.ceil() as i64 + pad).min(cw + pad);
        let mb = (y1.ceil() as i64 + pad).min(ch + pad);
        if mr <= ml || mb <= mt {
            return None;
        }
        let poly: Vec<Vec2> = points.iter().map(|&(x, y)| Vec2::new(x, y)).collect();
        let polys = [poly.as_slice()];
        let rect = IRect::new(ml as i32, mt as i32, mr as i32, mb as i32);
        let cov = match edge {
            Edge::Hard => coverage_lasso_hard(&polys, rect),
            Edge::AntiAlias | Edge::Feather(_) => coverage_lasso(&polys, rect),
        };
        let (w, h) = ((mr - ml) as u32, (mb - mt) as u32);
        let mut mask = Mask::new(w, h);
        if mask.data().len() != cov.data.len() {
            return None;
        }
        mask.data_mut().copy_from_slice(&cov.data);
        if let Edge::Feather(r) = edge {
            mask.feather(r);
        }
        self.cut_to_canvas(ml, mt, &mut mask);
        Some((ml, mt, mask))
    }
}

/// The points of a lasso, kept for Live marquee.
pub(crate) type LassoPoints = Arc<[(f64, f64)]>;

#[cfg(test)]
mod tests {
    use firecraft_doc::Document;
    use firecraft_raster::mask::Combine;
    use firecraft_raster::{Edge, Rgba, RgbaImage};

    use crate::{DocState, ToolOptions};

    fn doc() -> DocState {
        DocState::new(Document::from_image(RgbaImage::new(200, 150, Rgba::new(204, 51, 51, 255)), None))
    }

    fn opts(edge: Edge) -> ToolOptions {
        ToolOptions {
            lasso_edge: edge,
            ..Default::default()
        }
    }

    fn selected(d: &DocState, x: i64, y: i64) -> u8 {
        d.pixels.as_ref().map_or(0, |p| p.mask.get(x - p.x, y - p.y))
    }

    fn count(d: &DocState) -> usize {
        d.pixels.as_ref().map_or(0, |p| p.mask.data().iter().filter(|&&v| v > 0).count())
    }

    /// Fireworks MX's Hard lasso through (20,20) (53,23) (120,30) (83,66) (60,110) selected
    /// 3917 pixels, exactly the pixels whose centres are inside.
    const POLY: [(f64, f64); 5] = [(20.0, 20.0), (53.0, 23.0), (120.0, 30.0), (83.0, 66.0), (60.0, 110.0)];

    #[test]
    fn hard_lasso_selects_pixel_centres_inside_as_fireworks_mx() {
        let mut d = doc();
        d.lasso(&POLY, &opts(Edge::Hard), Combine::Replace);
        assert_eq!(count(&d), 3917);
        assert!(d.pixels.as_ref().is_some_and(|p| p.mask.data().iter().all(|&v| v == 0 || v == 255)));
        assert_eq!(selected(&d, 20, 20), 255, "the first corner's pixel");
        assert_eq!(selected(&d, 19, 20), 0);
        assert_eq!(d.history.labels().last(), Some("Select Pixels"));
        assert!(d.pixels.as_ref().is_some_and(|p| p.target.is_some()), "applies to the bitmap under it");
    }

    #[test]
    fn anti_aliased_lasso_matches_fireworks_mx_samples() {
        let mut d = doc();
        d.lasso(&POLY, &opts(Edge::AntiAlias), Combine::Replace);
        // Values read from Fireworks MX's result (255 minus the alpha left after Delete).
        for (x, y, v) in [(21, 23, 111), (21, 24, 15), (20, 21, 95), (60, 109, 63), (21, 20, 223), (40, 60, 255)] {
            assert_eq!(selected(&d, x, y), v, "pixel {x},{y}");
        }
    }

    /// A pentagram drawn as one loop: its middle (wound twice) stays selected in Fireworks MX.
    #[test]
    fn a_loop_drawn_twice_around_stays_selected() {
        let mut d = doc();
        let star = [(43.0, 56.0), (157.0, 56.0), (65.0, 124.0), (100.0, 15.0), (135.0, 124.0)];
        d.lasso(&star, &opts(Edge::AntiAlias), Combine::Replace);
        assert_eq!(selected(&d, 100, 75), 255);
    }

    #[test]
    fn lasso_is_cut_to_the_canvas_and_combines() {
        let mut d = doc();
        // Fireworks MX: a polygon from -30,40 to 38,100 gave 0,40 38x60.
        d.lasso(&[(-30.0, 40.0), (38.0, 40.0), (38.0, 100.0), (-30.0, 100.0)], &opts(Edge::Hard), Combine::Replace);
        let b = d.pixels.as_ref().and_then(|p| p.mask.bounds().map(|(x, y, w, h)| (p.x + i64::from(x), p.y + i64::from(y), w, h)));
        assert_eq!(b, Some((0, 40, 38, 60)));
        d.lasso(&[(100.0, 0.0), (110.0, 0.0), (110.0, 10.0)], &opts(Edge::Hard), Combine::Add);
        assert_eq!(selected(&d, 10, 50), 255, "kept");
        assert_eq!(selected(&d, 108, 3), 255, "added");
        d.lasso(&[(0.0, 0.0), (20.0, 0.0), (20.0, 150.0), (0.0, 150.0)], &opts(Edge::Hard), Combine::Subtract);
        assert_eq!(selected(&d, 10, 50), 0, "subtracted");
        assert_eq!(selected(&d, 30, 50), 255);
    }

    #[test]
    fn too_few_points_or_off_canvas_change_nothing() {
        let mut d = doc();
        d.lasso(&[(10.0, 10.0), (50.0, 50.0)], &opts(Edge::Hard), Combine::Replace);
        assert!(d.pixels.is_none());
        assert_eq!(d.history.labels().last(), None);
        d.lasso(&[(-50.0, -50.0), (-10.0, -50.0), (-10.0, -10.0)], &opts(Edge::Feather(5)), Combine::Replace);
        assert!(d.pixels.is_none());
    }

    #[test]
    fn feathered_lasso_fades_out() {
        let mut d = doc();
        d.lasso(&[(50.0, 50.0), (150.0, 50.0), (150.0, 120.0), (50.0, 120.0)], &opts(Edge::Feather(10)), Combine::Replace);
        assert_eq!(selected(&d, 100, 85), 255, "the middle");
        let edge = selected(&d, 50, 85);
        assert!(edge > 60 && edge < 200, "about half at the edge: {edge}");
        assert_eq!(selected(&d, 30, 85), 0, "nothing a feather's reach outside");
    }

    #[test]
    fn live_marquee_redoes_the_lasso_with_a_new_edge() {
        let mut d = doc();
        d.lasso(&POLY, &opts(Edge::Hard), Combine::Replace);
        assert!(d.live_reselect(crate::LiveTool::Lasso, &opts(Edge::AntiAlias), false));
        assert_eq!(selected(&d, 21, 24), 15);
        assert!(!d.live_reselect(crate::LiveTool::Marquee, &opts(Edge::Hard), false), "only the tool that made it");
    }
}
