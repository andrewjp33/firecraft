//! The Marquee Brush tool (FireCraft's own; Fireworks has none): painting makes the pixel
//! selection. See docs/behavior/selection.md, "Marquee Brush".
//!
//! A stroke adds to the selection, or with Alt at the press takes away from it. The document stays
//! as it is until the stroke is finished: [`DocState::marquee_stroke_shown`] gives what the
//! selection would be meanwhile, for the marching ants. One undo step, "Select Pixels", as the
//! other marquee tools'.

use firecraft_raster::Mask;
use firecraft_raster::mask::Combine;

use crate::paint::{Area, Dab, constrained, union};
use crate::{DocState, PixelSelection, ToolOptions};

/// A stroke being drawn.
#[derive(Clone, Debug)]
pub struct MarqueeStroke {
    /// Canvas-sized: how strongly each pixel was brushed (the tip's soft edge).
    area: Mask,
    /// Where anything was brushed, on the canvas.
    touched: Option<Area>,
    dab: Dab,
    /// How far it may go between two dabs, and how far both across and down (see `brush`).
    apart: (f64, f64),
    /// Where it was pressed, and where it is.
    start: (f64, f64),
    last: (f64, f64),
    /// It is one straight line at the moment (Shift).
    straight: bool,
    subtract: bool,
    /// Counts up as it changes.
    version: u32,
}

impl MarqueeStroke {
    /// Brush on to a canvas point. `straight` (Shift): the stroke is one horizontal, vertical or
    /// diagonal line from the press, as the Brush's.
    pub fn extend(&mut self, x: f64, y: f64, straight: bool) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        let to = if straight { constrained(self.start, (x, y)) } else { (x, y) };
        if to == self.last && straight == self.straight {
            return;
        }
        if straight {
            // The line so far, or what was drawn before Shift, goes.
            self.clear();
            self.last = self.start;
        }
        self.straight = straight;
        self.brush(to);
    }

    /// Whether it takes away from the selection.
    pub fn subtracts(&self) -> bool {
        self.subtract
    }

    /// Counts up as it changes.
    pub fn version(&self) -> u32 {
        self.version
    }

    fn clear(&mut self) {
        let Some((l, t, r, b)) = self.touched.take() else { return };
        let w = self.area.width() as usize;
        for y in t..b {
            let row = y as usize * w;
            if let Some(cells) = self.area.data_mut().get_mut(row + l as usize..row + r as usize) {
                cells.fill(0);
            }
        }
    }

    /// From the last point to `to`, with dabs close enough together that its sides are smooth.
    fn brush(&mut self, to: (f64, f64)) {
        let (w, h) = (i64::from(self.area.width()), i64::from(self.area.height()));
        let from = std::mem::replace(&mut self.last, to);
        let (dx, dy) = ((to.0 - from.0).abs(), (to.1 - from.1).abs());
        let n = (dx.hypot(dy) / self.apart.0).max(dx.min(dy) / self.apart.1).ceil().max(1.0) as u32;
        for k in 0..=n {
            let s = f64::from(k) / f64::from(n);
            let p = (from.0 + (to.0 - from.0) * s, from.1 + (to.1 - from.1) * s);
            self.dab.raise(p, self.area.data_mut(), w, h);
            let (l, t, r, b) = self.dab.bounds(p);
            let (l, t, r, b) = (l.max(0), t.max(0), r.min(w), b.min(h));
            if l < r && t < b {
                self.touched = Some(union(self.touched, (l, t, r, b)));
            }
        }
        self.version = self.version.wrapping_add(1);
    }

    /// What was brushed, cut to its box, and where that is on the canvas.
    fn brushed(&self) -> Option<(i64, i64, Mask)> {
        let (l, t, r, b) = self.touched?;
        let (w, h) = ((r - l) as usize, (b - t) as usize);
        let mut part = Mask::new(w as u32, h as u32);
        let rows = self.area.data().chunks_exact(self.area.width().max(1) as usize).skip(t as usize);
        for (to, from) in part.data_mut().chunks_exact_mut(w).zip(rows) {
            if let Some(from) = from.get(l as usize..r as usize) {
                to.copy_from_slice(from);
            }
        }
        Some((l, t, part))
    }
}

impl DocState {
    /// Start a Marquee Brush stroke at a canvas point; `subtract` (Alt) takes away from the
    /// selection.
    pub fn begin_marquee_stroke(&self, x: f64, y: f64, opts: &ToolOptions, subtract: bool) -> MarqueeStroke {
        let (size, edge) = (f64::from(opts.marquee_brush_size.max(1)), f64::from(opts.marquee_brush_edge));
        let apart = (size / 12.0).max(1.0);
        // Going aslant, a square tip's corners draw a stair of as many pixels as the dabs are apart:
        // a pixel at a time, or as much more as its soft edge hides.
        let aslant = if opts.marquee_brush_round { apart } else { (apart * edge.min(100.0) / 200.0).max(1.0) };
        let mut s = MarqueeStroke {
            area: Mask::new(self.doc.width.max(1), self.doc.height.max(1)),
            touched: None,
            dab: Dab::new(size, opts.marquee_brush_round, edge),
            apart: (apart, aslant),
            start: (x, y),
            last: (x, y),
            straight: false,
            subtract,
            version: 0,
        };
        s.brush((x, y));
        s
    }

    /// The pixel selection as it would be with the stroke `s` finished now.
    pub fn marquee_stroke_shown(&self, s: &MarqueeStroke) -> Option<PixelSelection> {
        let target = match &self.pixels {
            Some(p) => p.target,
            None => self.pixel_target(s.start.0, s.start.1).or_else(|| self.pixel_target(s.last.0, s.last.1)),
        };
        let combine = if s.subtract { Combine::Subtract } else { Combine::Add };
        match s.brushed() {
            // Nothing is left of nothing.
            _ if s.subtract && self.pixels.is_none() => None,
            Some((x, y, mask)) => Self::combined(self.pixels.clone(), target, x, y, mask, combine),
            None => self.pixels.clone(),
        }
    }

    /// Finish the stroke `s`: the selection takes it. Undo step "Select Pixels", unless nothing
    /// changes.
    pub fn end_marquee_stroke(&mut self, s: &MarqueeStroke) {
        let next = self.marquee_stroke_shown(s);
        if next == self.pixels {
            return;
        }
        let target = match (&next, &self.pixels) {
            (Some(p), _) | (None, Some(p)) => p.target,
            (None, None) => None,
        };
        self.select_step("Select Pixels", |d| d.apply_pixels(next, target));
    }
}

#[cfg(test)]
mod tests {
    use firecraft_doc::Document;
    use firecraft_raster::{Rgba, RgbaImage};

    use crate::{DocState, ToolOptions};

    fn doc() -> DocState {
        DocState::new(Document::from_image(RgbaImage::new(200, 150, Rgba::new(204, 51, 51, 255)), None))
    }

    fn opts(size: u32, edge: u8) -> ToolOptions {
        ToolOptions { marquee_brush_size: size, marquee_brush_edge: edge, ..Default::default() }
    }

    fn at(d: &DocState, x: i64, y: i64) -> u8 {
        d.pixels.as_ref().map_or(0, |p| p.mask.get(x - p.x, y - p.y))
    }

    fn stroke(d: &mut DocState, points: &[(f64, f64)], o: &ToolOptions, subtract: bool) {
        let mut s = d.begin_marquee_stroke(points[0].0, points[0].1, o, subtract);
        for &(x, y) in &points[1..] {
            s.extend(x, y, false);
        }
        let shown = d.marquee_stroke_shown(&s);
        d.end_marquee_stroke(&s);
        assert_eq!(d.pixels, shown, "the ants showed what it became");
    }

    #[test]
    fn strokes_add_up_and_alt_takes_away() {
        let (mut d, o) = (doc(), opts(20, 0));
        stroke(&mut d, &[(30.0, 40.0), (90.0, 40.0)], &o, false);
        assert_eq!([at(&d, 30, 40), at(&d, 60, 45), at(&d, 90, 40), at(&d, 60, 55)], [255, 255, 255, 0]);
        // A second one, apart from the first: both stay. A click is a dab.
        stroke(&mut d, &[(150.0, 100.0)], &o, false);
        assert_eq!([at(&d, 60, 40), at(&d, 150, 100), at(&d, 120, 70)], [255, 255, 0]);
        // Taking a piece out of the first.
        stroke(&mut d, &[(60.0, 20.0), (60.0, 60.0)], &o, true);
        assert_eq!([at(&d, 60, 40), at(&d, 35, 40), at(&d, 85, 40), at(&d, 150, 100)], [0, 255, 255, 255]);
        // An undo step each.
        for left in [255, 255, 0] {
            d.undo();
            assert_eq!(at(&d, 35, 40), left);
        }
        assert!(d.pixels.is_none());
    }

    #[test]
    fn it_applies_to_the_bitmap_under_it() {
        let (mut d, o) = (doc(), opts(10, 0));
        stroke(&mut d, &[(30.0, 40.0)], &o, false);
        assert_eq!(d.pixels.as_ref().and_then(|p| p.target), Some(crate::ElementRef::new(0, 0)));
        assert_eq!(d.selection, [crate::ElementRef::new(0, 0)]);
    }

    #[test]
    fn nothing_selected_leaves_no_step() {
        let (mut d, o) = (doc(), opts(20, 0));
        let steps = d.history.serial();
        // Taking away from nothing, and brushing beside the canvas.
        stroke(&mut d, &[(30.0, 40.0), (60.0, 40.0)], &o, true);
        stroke(&mut d, &[(-50.0, 40.0), (-40.0, 90.0)], &o, false);
        assert!(d.pixels.is_none() && d.history.serial() == steps);
        // Over what is selected already; then taking all of it away.
        stroke(&mut d, &[(30.0, 40.0)], &o, false);
        let steps = d.history.serial();
        stroke(&mut d, &[(30.0, 40.0)], &o, false);
        assert_eq!(d.history.serial(), steps);
        stroke(&mut d, &[(20.0, 40.0), (40.0, 40.0)], &opts(40, 0), true);
        assert!(d.pixels.is_none());
        d.undo();
        assert_eq!(at(&d, 30, 40), 255);
    }

    /// Shift, also pressed during the stroke, makes it one line from the press; let go, it goes on
    /// from the line's end.
    #[test]
    fn shift_draws_a_straight_line() {
        let (d, o) = (doc(), opts(10, 0));
        let on = |s: &super::MarqueeStroke, x, y| s.area.get(x, y) > 0;
        let mut s = d.begin_marquee_stroke(50.0, 50.0, &o, false);
        s.extend(60.0, 90.0, false);
        assert!(on(&s, 60, 88));
        s.extend(120.0, 58.0, true);
        assert!(on(&s, 100, 50) && on(&s, 118, 50) && !on(&s, 60, 88) && !on(&s, 118, 58));
        s.extend(80.0, 84.0, true);
        assert!(on(&s, 80, 80) && !on(&s, 100, 50), "a diagonal in its place");
        s.extend(84.0, 120.0, false);
        assert!(on(&s, 65, 65) && on(&s, 84, 118));
    }

    #[test]
    fn a_soft_edge_selects_softly_and_going_over_it_adds_nothing() {
        let (mut d, o) = (doc(), opts(40, 100));
        stroke(&mut d, &[(80.0, 70.0)], &o, false);
        let edge = at(&d, 95, 70);
        assert!(at(&d, 80, 70) > 240 && (1..200).contains(&edge), "{edge}");
        stroke(&mut d, &[(80.0, 70.0), (80.0, 70.0)], &o, false);
        assert_eq!(at(&d, 95, 70), edge);
    }

    /// The part past the canvas isn't selected, and the stroke can begin there.
    #[test]
    fn it_can_come_in_from_outside() {
        let (mut d, o) = (doc(), opts(20, 0));
        stroke(&mut d, &[(-30.0, 75.0), (230.0, 75.0)], &o, false);
        let p = d.pixels.as_ref().expect("a selection");
        assert_eq!(p.mask.bounds().map(|b| (p.x + i64::from(b.0), b.2)), Some((0, 200)));
    }

    /// A click selects just the square; slanted sides go down a pixel at a time, however large the
    /// tip and quick the stroke.
    #[test]
    fn a_square_tip() {
        let square = |size, edge| ToolOptions { marquee_brush_round: false, ..opts(size, edge) };
        let (mut d, o) = (doc(), square(21, 0));
        stroke(&mut d, &[(80.0, 70.0)], &o, false);
        let p = d.pixels.as_ref().expect("a selection");
        assert_eq!(p.mask.data().iter().filter(|&&v| v == 255).count(), 21 * 21);
        assert_eq!([(70, 60), (90, 80), (69, 60), (91, 80)].map(|(x, y)| at(&d, x, y)), [255, 255, 0, 0]);
        let mut d = doc();
        stroke(&mut d, &[(40.0, 40.0), (150.0, 100.0)], &square(60, 0), false);
        let top = |x| (0..150).find(|&y| at(&d, x, y) == 255).expect("selected");
        let tops: Vec<i64> = (70..179).map(top).collect();
        assert!(tops.windows(2).all(|t| (0..=1).contains(&(t[1] - t[0]))), "{tops:?}");
    }

    /// The masks' edges at the default Edge are anti-aliased, not stepped.
    #[test]
    fn the_default_tip_is_round_and_smooth() {
        let mut d = doc();
        stroke(&mut d, &[(80.0, 70.0)], &ToolOptions::default(), false);
        let row: Vec<u8> = (60..100).map(|x| at(&d, x, 62)).collect();
        assert!(row.iter().any(|v| (1..255).contains(v)) && row.contains(&255), "{row:?}");
    }
}
