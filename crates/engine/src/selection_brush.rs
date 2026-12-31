//! The Selection Brush tool (FireCraft's own; Fireworks has none): painting makes the pixel
//! selection. See docs/behavior/selection.md, "Selection Brush".
//!
//! A stroke adds to the selection, or with Alt at the press takes away from it. The document stays
//! as it is until the stroke is finished: [`DocState::marquee_stroke_shown`] gives what the
//! selection would be meanwhile, for the marching ants. One undo step, "Select Pixels", as the
//! other marquee tools'.
//!
//! A paused stroke is already the selection, with its undo step, so that every command finds what
//! the ants show. Going on with it changes that step's outcome instead of making another.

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
    /// What was brushed before the last pause, which a Shift line leaves alone.
    kept: Option<(i64, i64, Mask)>,
    /// It was paused: what it goes on from.
    paused: Option<Paused>,
}

/// What a paused stroke needs to go on as the same one.
#[derive(Clone, Debug)]
struct Paused {
    /// The selection before the stroke.
    base: Option<PixelSelection>,
    /// The stroke's undo step is there already.
    step: bool,
    /// The history and frame it was paused at: with others, something else was done since.
    serial: u64,
    frame: usize,
    /// Where the selection was then (x, y, width, height).
    place: Option<(i64, i64, u32, u32)>,
}

fn place(p: Option<&PixelSelection>) -> Option<(i64, i64, u32, u32)> {
    p.map(|p| (p.x, p.y, p.mask.width(), p.mask.height()))
}

/// The tip `opts` asks for, and how far apart its dabs are.
fn tip(opts: &ToolOptions) -> (Dab, (f64, f64)) {
    let (size, edge) = (f64::from(opts.selection_brush_size.max(1)), f64::from(opts.selection_brush_edge));
    let apart = (size / 12.0).max(1.0);
    // Going aslant, a square tip's corners draw a stair of as many pixels as the dabs are apart:
    // a pixel at a time, or as much more as its soft edge hides.
    let aslant = if opts.selection_brush_round { apart } else { (apart * edge.min(100.0) / 200.0).max(1.0) };
    (Dab::new(size, opts.selection_brush_round, edge), (apart, aslant))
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
            // The line so far, or what was drawn before Shift (since the last pause), goes.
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
        let Some((x, y, mask)) = &self.kept else { return };
        self.area.combine_at(*x, *y, mask, Combine::Add);
        self.touched = Some((*x, *y, x + i64::from(mask.width()), y + i64::from(mask.height())));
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
    /// Start a Selection Brush stroke at a canvas point; `subtract` (Alt) takes away from the
    /// selection.
    pub fn begin_marquee_stroke(&self, x: f64, y: f64, opts: &ToolOptions, subtract: bool) -> MarqueeStroke {
        let (dab, apart) = tip(opts);
        let mut s = MarqueeStroke {
            area: Mask::new(self.doc.width.max(1), self.doc.height.max(1)),
            touched: None,
            dab,
            apart,
            start: (x, y),
            last: (x, y),
            straight: false,
            subtract,
            version: 0,
            kept: None,
            paused: None,
        };
        s.brush((x, y));
        s
    }

    /// The pixel selection as it would be with the stroke `s` finished now.
    pub fn marquee_stroke_shown(&self, s: &MarqueeStroke) -> Option<PixelSelection> {
        let base = match self.goes_on(s) {
            Some(p) => &p.base,
            None => &self.pixels,
        };
        let target = match base {
            Some(p) => p.target,
            None => self.pixel_target(s.start.0, s.start.1).or_else(|| self.pixel_target(s.last.0, s.last.1)),
        };
        let combine = if s.subtract { Combine::Subtract } else { Combine::Add };
        match s.brushed() {
            // Nothing is left of nothing.
            _ if s.subtract && base.is_none() => None,
            Some((x, y, mask)) => Self::combined(base.clone(), target, x, y, mask, combine),
            None => base.clone(),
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
        if self.goes_on(s).is_some_and(|p| p.step) {
            // Its step is there from the pause.
            self.apply_pixels(next, target);
            self.revision = self.revision.wrapping_add(1);
        } else {
            self.select_step("Select Pixels", |d| d.apply_pixels(next, target));
        }
    }

    /// What the stroke `s` goes on from, if it was paused and nothing else was done since.
    fn goes_on<'a>(&self, s: &'a MarqueeStroke) -> Option<&'a Paused> {
        s.paused.as_ref().filter(|p| {
            p.serial == self.history.serial() && p.frame == self.doc.current_frame && p.place == place(self.pixels.as_ref())
        })
    }

    /// Pause the stroke `s`: the selection takes what there is of it, and
    /// [`resume_marquee_stroke`](Self::resume_marquee_stroke) goes on with it.
    pub fn pause_marquee_stroke(&mut self, s: &mut MarqueeStroke) {
        let (base, step) = match self.goes_on(s) {
            Some(p) => (p.base.clone(), p.step),
            None => (self.pixels.clone(), false),
        };
        let before = self.history.serial();
        self.end_marquee_stroke(s);
        let serial = self.history.serial();
        s.paused = Some(Paused {
            base,
            step: step || serial != before,
            serial,
            frame: self.doc.current_frame,
            place: place(self.pixels.as_ref()),
        });
    }

    /// Whether the paused stroke `s` can go on: not once anything else was done, Undo included.
    pub fn marquee_stroke_goes_on(&self, s: &MarqueeStroke) -> bool {
        self.goes_on(s).is_some()
    }

    /// Go on with the paused stroke `s` at a canvas point, not joined to where it was paused, with
    /// the tip `opts` has now. It stays one stroke and one undo step: where its parts cross, a soft
    /// edge takes nothing away twice.
    pub fn resume_marquee_stroke(&self, s: &mut MarqueeStroke, x: f64, y: f64, opts: &ToolOptions) {
        s.kept = s.brushed();
        (s.dab, s.apart) = tip(opts);
        (s.start, s.last, s.straight) = ((x, y), (x, y), false);
        s.brush((x, y));
    }

    /// Give the stroke `s` up, with the parts before a pause.
    pub fn cancel_marquee_stroke(&mut self, s: &MarqueeStroke) {
        if self.goes_on(s).is_some_and(|p| p.step) {
            self.undo();
        }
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
        ToolOptions { selection_brush_size: size, selection_brush_edge: edge, ..Default::default() }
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

    /// Paused twice on the way, with other tips: one step, which has all of it; Shift leaves the
    /// parts before alone.
    #[test]
    fn a_paused_stroke_goes_on_as_the_same_one() {
        let (mut d, o) = (doc(), opts(10, 0));
        stroke(&mut d, &[(20.0, 20.0)], &o, false);
        let steps = d.history.serial();
        let mut s = d.begin_marquee_stroke(50.0, 50.0, &o, false);
        s.extend(80.0, 50.0, false);
        d.pause_marquee_stroke(&mut s);
        let paused = d.history.serial();
        assert!(paused != steps && d.marquee_stroke_goes_on(&s));
        assert_eq!([at(&d, 20, 20), at(&d, 65, 50)], [255, 255], "selected already");
        d.resume_marquee_stroke(&mut s, 50.0, 100.0, &opts(30, 0));
        s.extend(90.0, 130.0, false);
        s.extend(120.0, 104.0, true);
        assert_eq!(at(&d, 100, 100), 0, "not before the next pause");
        d.pause_marquee_stroke(&mut s);
        assert_eq!([(65, 50), (100, 112), (88, 128), (60, 75)].map(|(x, y)| at(&d, x, y)), [255, 255, 0, 0]);
        d.resume_marquee_stroke(&mut s, 150.0, 20.0, &o);
        let shown = d.marquee_stroke_shown(&s);
        d.end_marquee_stroke(&s);
        assert!(d.pixels == shown && d.history.serial() == paused);
        assert_eq!([(20, 20), (65, 50), (100, 100), (150, 20)].map(|(x, y)| at(&d, x, y)), [255; 4]);
        d.undo();
        assert_eq!([(20, 20), (65, 50), (100, 100), (150, 20)].map(|(x, y)| at(&d, x, y)), [255, 0, 0, 0]);
        d.redo();
        assert_eq!(at(&d, 150, 20), 255);
    }

    /// A soft tip takes away as much where the parts cross as one that goes over it without a pause.
    #[test]
    fn parts_that_cross_take_away_once() {
        let soft = opts(40, 100);
        let selected = || {
            let mut d = doc();
            stroke(&mut d, &[(20.0, 70.0), (180.0, 70.0)], &opts(60, 0), false);
            d
        };
        let (mut once, mut twice) = (selected(), selected());
        stroke(&mut once, &[(80.0, 70.0)], &soft, true);
        let mut s = twice.begin_marquee_stroke(80.0, 70.0, &soft, true);
        for _ in 0..2 {
            twice.pause_marquee_stroke(&mut s);
            twice.resume_marquee_stroke(&mut s, 80.0, 70.0, &soft);
        }
        twice.end_marquee_stroke(&s);
        assert!((1..255).contains(&at(&once, 95, 70)));
        assert_eq!(once.pixels, twice.pixels);
    }

    #[test]
    fn what_ends_or_gives_up_a_paused_stroke() {
        let o = opts(10, 0);
        let paused = |d: &mut DocState| {
            let mut s = d.begin_marquee_stroke(50.0, 50.0, &o, false);
            d.pause_marquee_stroke(&mut s);
            assert!(d.marquee_stroke_goes_on(&s));
            s
        };
        // Undo gives it up, Redo finishes it.
        let mut d = doc();
        let s = paused(&mut d);
        d.undo();
        assert!(d.pixels.is_none() && !d.marquee_stroke_goes_on(&s));
        d.redo();
        assert_eq!(at(&d, 50, 50), 255);
        // Another command works on what was selected so far, as a step of its own.
        let mut d = doc();
        let s = paused(&mut d);
        d.select_inverse();
        assert!(!d.marquee_stroke_goes_on(&s) && at(&d, 50, 50) == 0 && at(&d, 90, 90) == 255);
        d.undo();
        assert_eq!([at(&d, 50, 50), at(&d, 90, 90)], [255, 0]);
        // Given up while its second part is drawn: the first goes too.
        let mut d = doc();
        let mut s = paused(&mut d);
        d.resume_marquee_stroke(&mut s, 90.0, 90.0, &o);
        d.cancel_marquee_stroke(&s);
        assert!(d.pixels.is_none());
        // One that has done nothing so far leaves no step, and its next part makes one.
        let mut d = doc();
        let steps = d.history.serial();
        let mut s = d.begin_marquee_stroke(-50.0, 50.0, &o, false);
        d.pause_marquee_stroke(&mut s);
        assert_eq!(d.history.serial(), steps);
        d.resume_marquee_stroke(&mut s, 90.0, 90.0, &o);
        d.end_marquee_stroke(&s);
        assert_eq!(at(&d, 90, 90), 255);
        d.undo();
        assert!(d.pixels.is_none());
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
        let square = |size, edge| ToolOptions { selection_brush_round: false, ..opts(size, edge) };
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
