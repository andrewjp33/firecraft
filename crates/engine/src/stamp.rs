//! The Rubber Stamp: paints pixels copied from another place, through a brush tip.
//!
//! Everything here is measured in Fireworks MX (2026-12-26, docs/behavior/painting.md, "Rubber
//! Stamp"): the tip is the Eraser's round one, its dabs build up one 8-bit cover for the stroke,
//! and the pixels are read as they were before the stroke.

use firecraft_doc::sheet::{Sheet, seen};
use firecraft_raster::{Rgba, RgbaImage};

use crate::paint::{Area, Dab, union};
use crate::symbol_paint::Copied;
use crate::{DocState, PaintOptions};

/// Where the Rubber Stamp copies from. One for all documents, as in Fireworks MX, in canvas
/// pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StampSource {
    /// The pixel picked last (Alt+click, or the first click with none picked yet).
    picked: Option<(i64, i64)>,
    /// From a painted pixel to the one copied there, in the last stroke since the pick.
    offset: Option<(i64, i64)>,
    /// That stroke was a Source Aligned one: the next such stroke keeps its offset. (After one
    /// that wasn't, it starts from the picked pixel.)
    aligned: bool,
}

impl StampSource {
    /// Whether a source was picked: until then a click picks it instead of painting.
    pub fn is_set(&self) -> bool {
        self.picked.is_some()
    }

    /// Copy from the pixel at the canvas point (`x`, `y`) with the next stroke.
    pub fn pick(&mut self, x: f64, y: f64) {
        self.picked = Some(pixel(x, y));
        self.offset = None;
    }

    /// The pixel copied to the one at the canvas point (`x`, `y`), where the source is marked:
    /// with Source Aligned, or while `painting`, it goes along with the pointer once a stroke
    /// has begun; otherwise it waits where it was picked.
    pub fn under(&self, x: f64, y: f64, aligned: bool, painting: bool) -> Option<(i64, i64)> {
        let picked = self.picked?;
        Some(match self.offset {
            Some((dx, dy)) if painting || aligned && self.aligned => {
                let (px, py) = pixel(x, y);
                (px + dx, py + dy)
            }
            _ => picked,
        })
    }

    /// The offset of a stroke pressed at (`x`, `y`): without Source Aligned each one starts
    /// from the picked pixel again.
    fn offset_at(&self, x: f64, y: f64, aligned: bool) -> Option<(i64, i64)> {
        let (sx, sy) = self.picked?;
        let (px, py) = pixel(x, y);
        Some(self.offset.filter(|_| aligned && self.aligned).unwrap_or((sx - px, sy - py)))
    }
}

fn pixel(x: f64, y: f64) -> (i64, i64) {
    (x.floor() as i64, y.floor() as i64)
}

/// The copied pixels of a stroke in progress.
#[derive(Clone, Debug)]
pub(crate) struct CloneInk {
    dab: Dab,
    /// Pixels between dabs.
    step: f64,
    /// How far the stroke has come since the last dab.
    travel: f64,
    /// What is copied from, as it was before the stroke, and where in it the pixel for the
    /// stroke buffer's (0, 0) is.
    source: RgbaImage,
    from: (i64, i64),
    /// Drawn on a [`Sheet`]: from the symbol's pixels to those copied there. `from` is then where the
    /// source's own top-left pixel is.
    through: Option<Copied>,
    /// The stroke's cover of each buffer pixel so far, `width` to a row.
    cover: Vec<u8>,
    width: i64,
}

impl CloneInk {
    pub(crate) fn new(opts: &PaintOptions, source: RgbaImage, from: (i64, i64), (w, h): (u32, u32)) -> Self {
        let (size, edge) = (f64::from(opts.stamp_size.max(1)), f64::from(opts.stamp_edge.min(100)));
        CloneInk {
            dab: Dab::new(size, true, edge),
            step: Self::step(size, edge),
            travel: 0.0,
            source,
            from,
            through: None,
            cover: vec![0; w as usize * h as usize],
            width: i64::from(w),
        }
    }

    pub(crate) fn through(self, way: Copied) -> Self {
        CloneInk { through: Some(way), ..self }
    }

    /// The copied pixels in `area` of a symbol, drawn on `sheet`.
    pub(crate) fn layer_on(&self, sheet: &Sheet, area: Area) -> Option<RgbaImage> {
        let way = self.through.as_ref()?;
        let mut out = seen(&self.source, self.from, |x, y| way.from(x, y), area);
        for (px, cover) in out.pixels_mut().iter_mut().zip(sheet.covers(&self.cover, area)) {
            px.a = ((u32::from(px.a) * u32::from(cover) + 127) / 255) as u8;
        }
        Some(out)
    }

    /// A fifth of the size, less for a harder edge: 1.6 at 16 with Edge 50.
    fn step(size: f64, edge: f64) -> f64 {
        (size * 0.2 * edge / 100.0).max(1.0)
    }

    /// The stroke goes on somewhere else, with the tip `opts` has now.
    pub(crate) fn start_segment(&mut self, opts: &PaintOptions) {
        let (size, edge) = (f64::from(opts.stamp_size.max(1)), f64::from(opts.stamp_edge.min(100)));
        self.dab = Dab::new(size, true, edge);
        self.step = Self::step(size, edge);
        self.travel = 0.0;
    }

    /// What it copies from, and where in it the pixel for the stroke buffer's (0, 0) is.
    pub(crate) fn source(&self) -> (&RgbaImage, (i64, i64)) {
        (&self.source, self.from)
    }

    /// A dab at the buffer pixel `p`; the area it can have changed.
    pub(crate) fn dab(&mut self, p: (i64, i64)) -> Option<Area> {
        let (w, h) = (self.width, self.cover.len() as i64 / self.width.max(1));
        let at = (p.0 as f64, p.1 as f64);
        self.dab.add(at, &mut self.cover, w, h);
        let (l, t, r, b) = self.dab.bounds(at);
        let area = (l.max(0), t.max(0), r.min(w), b.min(h));
        (area.2 > area.0 && area.3 > area.1).then_some(area)
    }

    /// The dabs of a line from pixel `a` (already dabbed) to `b`: it's walked pixel by pixel
    /// along its longer side, with a dab on each pixel where the distance covered reaches the
    /// step. What's over is kept, from line to line too.
    pub(crate) fn line(&mut self, a: (i64, i64), b: (i64, i64)) -> Option<Area> {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let steps = dx.abs().max(dy.abs());
        let mut area = None;
        if steps == 0 {
            return area;
        }
        let each = (dx as f64).hypot(dy as f64) / steps as f64;
        for n in 1..=steps {
            self.travel += each;
            if self.travel < self.step - 1e-6 {
                continue;
            }
            self.travel -= self.step;
            // Halves go away from zero, as `round` does.
            let along = |d: i64| ((n * d) as f64 / steps as f64).round() as i64;
            if let Some(new) = self.dab((a.0 + along(dx), a.1 + along(dy))) {
                area = Some(union(area, new));
            }
        }
        area
    }

    /// The copied pixels in the buffer area `area`, each as strong as its cover.
    pub(crate) fn layer(&self, area: Area) -> RgbaImage {
        let (l, t, r, b) = area;
        let mut out = RgbaImage::new((r - l).max(0) as u32, (b - t).max(0) as u32, Rgba::TRANSPARENT);
        let w = (r - l).max(1);
        for (i, px) in out.pixels_mut().iter_mut().enumerate() {
            let (x, y) = (l + i as i64 % w, t + i as i64 / w);
            let cover = self.cover.get((y * self.width + x) as usize).copied().unwrap_or(0);
            if cover == 0 {
                continue;
            }
            if let Some(s) = self.source.get(x + self.from.0, y + self.from.1) {
                let a = (u32::from(s.a) * u32::from(cover) + 127) / 255;
                *px = Rgba { a: a as u8, ..s };
            }
        }
        out
    }
}

impl DocState {
    /// Take the Rubber Stamp's source at a canvas point. With no bitmap to work on yet, the one
    /// there is chosen: the following strokes copy from it and paint on it wherever they are
    /// pressed (Fireworks MX).
    pub fn pick_stamp_source(&mut self, source: &mut StampSource, x: f64, y: f64) {
        source.pick(x, y);
        if self.pixels.is_none()
            && let Some(r) = self.pixel_target(x, y)
        {
            self.selection = vec![r];
        }
    }

    /// Start a Rubber Stamp stroke at the canvas point, extended and ended as the other tools'
    /// ([`extend_paint`](Self::extend_paint)). `false` with no source picked, or no bitmap to
    /// paint on.
    pub fn begin_stamp(&mut self, source: &mut StampSource, x: f64, y: f64, opts: &crate::ToolOptions) -> bool {
        let Some(offset) = source.offset_at(x, y, opts.paint.stamp_aligned) else {
            return false;
        };
        let began = self.begin_stroke(crate::PaintTool::RubberStamp, x, y, opts, Some(offset), None);
        if began {
            source.offset = Some(offset);
            source.aligned = opts.paint.stamp_aligned;
        }
        began
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ElementRef, PaintTool, ToolOptions};
    use firecraft_doc::{Bitmap, Document, Element, ElementKind};
    use firecraft_raster::mask::Combine;

    const WHITE: Rgba = Rgba::WHITE;
    const BLACK: Rgba = Rgba::BLACK;

    /// A 200 x 60 canvas covered by a bitmap: white left of x 100, black right of it.
    fn halves() -> DocState {
        let mut d = DocState::new(Document::new(200, 60, 72.0, None));
        let mut image = RgbaImage::new(200, 60, BLACK);
        for y in 0..60 {
            for x in 0..100 {
                image.set(x, y, WHITE);
            }
        }
        add(&mut d, 0, 0, image);
        d
    }

    /// The same, its left half colored by position.
    fn coded() -> DocState {
        let mut d = halves();
        if let Some(ElementKind::Bitmap(b)) = d.element_mut(d.selection[0]).map(|e| &mut e.kind) {
            for y in 0..60 {
                for x in 0..100 {
                    b.image.set(x, y, code(x, y));
                }
            }
        }
        d
    }

    fn code(x: i64, y: i64) -> Rgba {
        Rgba::new(x as u8, y as u8, 200, 255)
    }

    fn add(d: &mut DocState, x: i64, y: i64, image: RgbaImage) -> ElementRef {
        d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x, y, image })), "Add");
        d.selection[0]
    }

    fn bitmap(d: &DocState, r: ElementRef) -> &Bitmap {
        match d.element(r).map(|e| &e.kind) {
            Some(ElementKind::Bitmap(b)) => b,
            other => panic!("not a bitmap: {other:?}"),
        }
    }

    fn stroke(d: &mut DocState, s: &mut StampSource, points: &[(f64, f64)], o: &ToolOptions) -> bool {
        let began = d.begin_stamp(s, points[0].0, points[0].1, o);
        for p in &points[1..] {
            d.extend_paint(p.0, p.1, false);
            d.flush_paint();
        }
        d.end_paint();
        began
    }

    /// Red along row `y`, from `x0` to `x1`.
    fn row(d: &DocState, y: i64, x0: i64, x1: i64) -> Vec<u8> {
        let image = d.doc.render(0);
        (x0..x1).map(|x| image.get(x, y).unwrap().r).collect()
    }

    #[test]
    fn strokes_cover_as_in_fireworks_mx() {
        let o = ToolOptions::default();
        let (mut d, mut s) = (halves(), StampSource::default());
        d.pick_stamp_source(&mut s, 20.0, 30.0);
        stroke(&mut d, &mut s, &[(120.0, 30.0)], &o);
        let click = [0, 20, 61, 158, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 158, 61, 20, 5, 0];
        assert_eq!(row(&d, 30, 111, 130), click);
        // Two more clicks on the spot build up.
        stroke(&mut d, &mut s, &[(120.0, 30.0)], &o);
        assert_eq!(row(&d, 30, 111, 116), [0, 38, 107, 218, 255]);

        // A drag 13 pixels long: dabs 1.6 apart, none added where it ends.
        let (mut d, mut s) = (halves(), StampSource::default());
        d.pick_stamp_source(&mut s, 10.0, 30.0);
        stroke(&mut d, &mut s, &[(110.0, 30.0), (123.0, 30.0)], &o);
        assert_eq!(row(&d, 30, 101, 106), [0, 20, 61, 166, 255]);
        assert_eq!(row(&d, 30, 127, 133), [255, 183, 76, 25, 5, 0]);

        // Opacity is the whole stroke's: 127 at 50% however many dabs lie on each other.
        let mut half = o.clone();
        half.paint.opacity = 50;
        let (mut d, mut s) = (halves(), StampSource::default());
        d.pick_stamp_source(&mut s, 10.0, 30.0);
        stroke(&mut d, &mut s, &[(120.0, 30.0), (160.0, 30.0)], &half);
        assert_eq!(row(&d, 30, 111, 117), [0, 10, 30, 83, 127, 127]);
    }

    #[test]
    fn slanted_strokes_walk_pixel_by_pixel() {
        let o = ToolOptions::default();
        let mut ink = CloneInk::new(&o.paint, RgbaImage::new(1, 1, WHITE), (0, 0), (80, 80));
        // The dabs of a drag 31 across and 21 down, solved from Fireworks MX's pixels: each on
        // the line's pixel where the distance reaches the next step.
        let mut at = vec![(10, 10)];
        let mut walk = ink.clone();
        for n in 1..=31i64 {
            walk.travel += 31f64.hypot(21.0) / 31.0;
            if walk.travel >= walk.step - 1e-6 {
                walk.travel -= walk.step;
                at.push((10 + n, 10 + ((n * 21) as f64 / 31.0).round() as i64));
            }
        }
        assert_eq!(at[..9], [(10, 10), (12, 11), (13, 12), (14, 13), (16, 14), (17, 15), (18, 15), (20, 17), (21, 17)]);
        let mut dabs = ink.clone();
        at.iter().for_each(|p| {
            dabs.dab(*p);
        });
        ink.dab((10, 10));
        ink.line((10, 10), (41, 31));
        assert!(ink.cover == dabs.cover);
    }

    #[test]
    fn dabs_lie_closer_with_a_harder_edge() {
        let mut p = PaintOptions::default();
        let mut step = |size, edge| {
            (p.stamp_size, p.stamp_edge) = (size, edge);
            CloneInk::new(&p, RgbaImage::new(1, 1, WHITE), (0, 0), (1, 1)).step
        };
        for (size, edge, want) in [(16, 50, 1.6), (25, 100, 5.0), (40, 80, 6.4), (100, 50, 10.0), (13, 0, 1.0), (5, 100, 1.0)] {
            assert!((step(size, edge) - want).abs() < 1e-9, "size {size}, edge {edge}");
        }
    }

    #[test]
    fn an_aligned_source_goes_along_and_a_fixed_one_starts_again() {
        let mut o = ToolOptions::default();
        let (mut d, mut s) = (coded(), StampSource::default());
        let at = |d: &DocState, x, y| d.doc.render(0).get(x, y).unwrap();
        assert!(!s.is_set());
        assert!(!stroke(&mut d, &mut s, &[(120.0, 20.0)], &o), "no source yet");
        d.pick_stamp_source(&mut s, 20.0, 20.0);
        assert_eq!(s.under(150.0, 40.0, true, false), Some((20, 20)), "waits for the first stroke");
        stroke(&mut d, &mut s, &[(120.0, 20.0)], &o);
        assert_eq!(s.under(150.0, 40.0, true, false), Some((50, 40)));
        stroke(&mut d, &mut s, &[(150.0, 40.0)], &o);
        assert_eq!((at(&d, 120, 20), at(&d, 150, 40)), (code(20, 20), code(50, 40)));

        o.paint.stamp_aligned = false;
        d.pick_stamp_source(&mut s, 30.0, 30.0);
        stroke(&mut d, &mut s, &[(120.0, 40.0)], &o);
        stroke(&mut d, &mut s, &[(170.0, 20.0), (180.0, 20.0)], &o);
        assert_eq!(at(&d, 120, 40), code(30, 30));
        assert_eq!((at(&d, 170, 20), at(&d, 180, 20)), (code(30, 30), code(40, 30)));
        assert_eq!(s.under(150.0, 40.0, false, false), Some((30, 30)));
        // Aligned again: from the picked pixel, not where the last stroke got to (measured).
        o.paint.stamp_aligned = true;
        stroke(&mut d, &mut s, &[(150.0, 10.0)], &o);
        assert_eq!(at(&d, 150, 10), code(30, 30));
    }

    #[test]
    fn copies_the_pixels_from_before_the_stroke() {
        let o = ToolOptions::default();
        let (mut d, mut s) = (coded(), StampSource::default());
        d.pick_stamp_source(&mut s, 20.0, 30.0);
        stroke(&mut d, &mut s, &[(30.0, 30.0), (60.0, 30.0)], &o);
        // Read as painted, it would repeat its first 10 pixels.
        assert_eq!(row(&d, 30, 30, 60), (20..50).collect::<Vec<u8>>());
    }

    #[test]
    fn stays_inside_a_marquee_but_copies_from_outside_it() {
        let mut o = ToolOptions::default();
        o.marquee_edge = firecraft_raster::Edge::Hard;
        let (mut d, mut s) = (coded(), StampSource::default());
        d.marquee((100.0, 0.0, 200.0, 60.0), false, &o, Combine::Replace);
        d.pick_stamp_source(&mut s, 20.0, 30.0);
        stroke(&mut d, &mut s, &[(90.0, 30.0), (120.0, 30.0)], &o);
        assert_eq!(row(&d, 30, 95, 105), [95, 96, 97, 98, 99, 30, 31, 32, 33, 34]);
    }

    #[test]
    fn grows_the_bitmap_and_undoes_in_one_step() {
        let o = ToolOptions::default();
        let mut d = DocState::new(Document::new(100, 60, 72.0, None));
        let r = add(&mut d, 0, 0, RgbaImage::new(40, 40, WHITE));
        let steps = d.history.labels().count();
        let mut s = StampSource::default();
        d.pick_stamp_source(&mut s, 20.0, 20.0);
        assert!(stroke(&mut d, &mut s, &[(60.0, 20.0), (62.0, 20.0)], &o));
        let b = bitmap(&d, r);
        assert_eq!((b.x, b.y, b.image.height()), (0, 0, 40));
        assert!(b.image.width() > 60, "{}", b.image.width());
        assert_eq!(b.image.get(60, 20), Some(WHITE));
        assert_eq!(d.history.labels().count(), steps + 1);
        d.undo();
        assert_eq!(bitmap(&d, r).image.width(), 40);
        // Nothing there to copy: no undo step.
        let steps = d.history.labels().count();
        d.pick_stamp_source(&mut s, 90.0, 50.0);
        stroke(&mut d, &mut s, &[(20.0, 20.0)], &o);
        assert_eq!(d.history.labels().count(), steps);
    }

    #[test]
    fn entire_document_copies_what_is_seen() {
        let mut o = ToolOptions::default();
        let red = Rgba::new(255, 0, 0, 255);
        let green = Rgba::new(0, 192, 64, 255);
        let mut d = DocState::new(Document::new(120, 60, 72.0, Some(green)));
        let below = add(&mut d, 0, 0, RgbaImage::new(80, 60, BLACK));
        add(&mut d, 0, 0, RgbaImage::new(30, 60, red));
        d.selection = vec![below];
        let mut s = StampSource::default();
        d.pick_stamp_source(&mut s, 15.0, 15.0);
        assert_eq!(d.selection, [below], "the selected bitmap stays the one worked on");
        stroke(&mut d, &mut s, &[(60.0, 15.0)], &o);
        assert_eq!(bitmap(&d, below).image.get(60, 15), Some(BLACK), "its own pixels");
        o.paint.stamp_entire_document = true;
        d.pick_stamp_source(&mut s, 15.0, 15.0);
        stroke(&mut d, &mut s, &[(60.0, 15.0)], &o);
        assert_eq!(bitmap(&d, below).image.get(60, 15), Some(red));
        d.pick_stamp_source(&mut s, 100.0, 45.0);
        stroke(&mut d, &mut s, &[(60.0, 45.0)], &o);
        assert_eq!(bitmap(&d, below).image.get(60, 45), Some(green), "the canvas color too");
    }

    #[test]
    fn picking_chooses_the_bitmap_to_work_on() {
        let o = ToolOptions::default();
        let mut d = halves();
        let below = d.selection[0];
        let above = add(&mut d, 120, 10, RgbaImage::new(40, 40, Rgba::new(255, 0, 0, 255)));
        d.selection.clear();
        let mut s = StampSource::default();
        d.pick_stamp_source(&mut s, 50.0, 30.0);
        assert_eq!(d.selection, [below]);
        stroke(&mut d, &mut s, &[(140.0, 30.0)], &o);
        assert_eq!(bitmap(&d, below).image.get(140, 30), Some(WHITE), "painted below");
        assert_eq!(bitmap(&d, above).image.get(20, 20), Some(Rgba::new(255, 0, 0, 255)));
        assert!(!d.begin_paint(PaintTool::RubberStamp, 140.0, 30.0, &o), "only with a source");
    }

    #[test]
    fn shift_does_not_straighten_it() {
        let o = ToolOptions::default();
        let (mut d, mut s) = (halves(), StampSource::default());
        d.pick_stamp_source(&mut s, 20.0, 15.0);
        d.begin_stamp(&mut s, 120.0, 15.0, &o);
        d.extend_paint(160.0, 40.0, true);
        d.end_paint();
        assert_eq!(d.doc.render(0).get(160, 40), Some(WHITE));
    }
}
