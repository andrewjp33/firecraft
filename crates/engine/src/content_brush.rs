//! The Content-Aware Brush tool (FireCraft's own; Fireworks has none): what is brushed over is
//! replaced by what continues its surroundings, while the stroke goes on. See
//! docs/behavior/content-aware-fill.md.
//!
//! Finding the pixels takes longer than a screen update, so it is a job the UI can run on another
//! thread: [`DocState::content_job`] gives one for what was brushed since, and
//! [`DocState::content_work_done`] shows what it found.

use firecraft_doc::{Bitmap, Element, ElementKind};
use firecraft_raster::content_fill::{ContentFillOptions, GrowingFill, mix};
use firecraft_raster::{Mask, Rgba, RgbaImage};

use crate::paint::{Area, Dab, union};
use crate::{ContentFilled, DocState, ElementRef, ToolOptions};

/// The step's name in the History panel.
const LABEL: &str = "Content-Aware Brush";

/// A stroke in progress. The picture copied from is the bitmap painted on or, with Use Entire
/// Document, the canvas as it looks; the area and the fill are in its pixels.
#[derive(Clone, Debug)]
pub struct ContentStroke {
    target: ElementRef,
    /// Its pixels before the stroke, and where they are on the canvas.
    base: RgbaImage,
    origin: (i64, i64),
    /// Where the picture's top-left pixel is on the canvas.
    at: (i64, i64),
    /// What was brushed, and how strongly (the tip's soft edge).
    area: Mask,
    /// What of the picture can be brushed: inside the pixel selection, and not the transparent
    /// pixels unless the stroke began on one (they are then what is to be filled).
    clip: Option<Mask>,
    dab: Dab,
    last: (f64, f64),
    /// Counts up as the area grows; the ones the fill has grown to and settled for.
    version: u64,
    grown: u64,
    settled: u64,
    /// `None` while a job has it.
    fill: Option<GrowingFill>,
    /// The picture with the area filled so far, and what that area is.
    filled: RgbaImage,
    done: Option<Mask>,
}

/// Filling what was brushed: [`run`](Self::run) it anywhere.
pub struct ContentJob {
    fill: GrowingFill,
    area: Mask,
    version: u64,
    settle: bool,
}

/// What a [`ContentJob`] found.
pub struct ContentWork {
    fill: GrowingFill,
    area: Mask,
    version: u64,
    settled: bool,
    changed: Option<(u32, u32, u32, u32)>,
}

impl ContentJob {
    pub fn run(mut self) -> ContentWork {
        let changed = if self.settle { self.fill.settle(&self.area) } else { self.fill.grow(&self.area) };
        ContentWork { fill: self.fill, area: self.area, version: self.version, settled: self.settle, changed }
    }
}

impl ContentStroke {
    /// Brush from the last point to `to`; what changed, in the picture's pixels.
    fn brush(&mut self, to: (f64, f64)) -> Option<Area> {
        let (w, h) = (i64::from(self.area.width()), i64::from(self.area.height()));
        let from = self.last;
        self.last = to;
        // Dabs close enough together that the stroke's sides are smooth.
        let apart = (f64::from(self.dab.width()) / 12.0).max(1.0);
        let n = ((to.0 - from.0).hypot(to.1 - from.1) / apart).ceil().max(1.0);
        let mut touched = None;
        for k in 1..=n as u32 {
            let s = f64::from(k) / n;
            let p = (from.0 + (to.0 - from.0) * s - self.at.0 as f64, from.1 + (to.1 - from.1) * s - self.at.1 as f64);
            self.dab.raise(p, self.area.data_mut(), w, h);
            touched = Some(union(touched, self.dab.bounds(p)));
        }
        let (l, t, r, b) = touched?;
        let (l, t, r, b) = (l.max(0), t.max(0), r.min(w), b.min(h));
        if l >= r || t >= b {
            return None;
        }
        if let Some(clip) = &self.clip {
            for y in t..b {
                for x in l..r {
                    let v = self.area.get(x, y).min(clip.get(x, y));
                    self.area.set(x, y, v);
                }
            }
        }
        self.version += 1;
        Some((l, t, r, b))
    }

    /// The target's pixels in the picture's box `area`, as they are now, and where they go in it.
    fn render(&self, (l, t, r, b): Area) -> Option<(RgbaImage, (i64, i64))> {
        // From the picture's pixels to the target's.
        let (dx, dy) = (self.at.0 - self.origin.0, self.at.1 - self.origin.1);
        let (w, h) = (i64::from(self.base.width()), i64::from(self.base.height()));
        let (l, t, r, b) = (l.max(-dx), t.max(-dy), r.min(w - dx), b.min(h - dy));
        if l >= r || t >= b {
            return None;
        }
        let mut out = RgbaImage::new((r - l) as u32, (b - t) as u32, Rgba::TRANSPARENT);
        for y in t..b {
            for x in l..r {
                let Some(old) = self.base.get(x + dx, y + dy) else { continue };
                let share = if self.done.as_ref().is_some_and(|d| d.get(x, y) > 0) { self.area.get(x, y) } else { 0 };
                let new = self.filled.get(x, y).filter(|_| share > 0);
                out.set(x - l, y - t, new.map_or(old, |new| mix(old, new, share)));
            }
        }
        Some((out, (l + dx, t + dy)))
    }
}

impl DocState {
    /// Start a Content-Aware Brush stroke at a canvas point. On a bitmap it copies from that bitmap;
    /// with Use Entire Document from the picture as it looks, and what is brushed goes into a new
    /// bitmap where there is none to take it ([`content_aware_fill`](Self::content_aware_fill)'s
    /// rules). `Err`: there is no bitmap to brush on.
    pub fn begin_content_stroke(&mut self, x: f64, y: f64, opts: &ToolOptions) -> Result<(), ContentFilled> {
        if self.is_painting() {
            return Ok(());
        }
        let paint = &opts.paint;
        let (cw, ch) = (i64::from(self.doc.width), i64::from(self.doc.height));
        let whole = paint.aware_entire_document;
        let (target, layer) = if whole { self.lay_into(x, y) } else { (self.paint_target(x, y), None) };
        let own = match target.and_then(|t| self.element(t)).map(|e| &e.kind) {
            Some(ElementKind::Bitmap(b)) => Some(b.clone()),
            _ if whole => None,
            _ => return Err(ContentFilled::NoBitmap),
        };
        let (picture, at) = match &own {
            Some(b) if !whole => (b.image.clone(), (b.x, b.y)),
            _ => (self.doc.render(self.frame()), (0, 0)),
        };
        // With Use Entire Document a stroke can go past the bitmap's edge: it covers the canvas
        // meanwhile.
        let (base, origin) = match &own {
            Some(b) if !whole => (b.image.clone(), (b.x, b.y)),
            Some(b) => {
                let (l, t) = (b.x.min(0), b.y.min(0));
                let r = (b.x + i64::from(b.image.width())).max(cw);
                let e = (b.y + i64::from(b.image.height())).max(ch);
                let mut image = RgbaImage::new((r - l) as u32, (e - t) as u32, Rgba::TRANSPARENT);
                image.copy_from(&b.image, b.x - l, b.y - t);
                (image, (l, t))
            }
            None => (RgbaImage::new(cw.max(1) as u32, ch.max(1) as u32, Rgba::TRANSPARENT), (0, 0)),
        };
        let (w, h) = (picture.width(), picture.height());
        let mut clip = self.pixels.as_ref().map(|p| p.local(at.0, at.1, w, h));
        let pressed = picture.get(x.floor() as i64 - at.0, y.floor() as i64 - at.1);
        let fill_clear = pressed.is_some_and(|p| p.a == 0);
        if !fill_clear && picture.pixels().iter().any(|p| p.a == 0) {
            let clip = clip.get_or_insert_with(|| {
                let mut all = Mask::new(w, h);
                all.data_mut().fill(255);
                all
            });
            for (m, p) in clip.data_mut().iter_mut().zip(picture.pixels()) {
                if p.a == 0 {
                    *m = 0;
                }
            }
        }

        let layer = layer.unwrap_or_else(|| self.writable_layer());
        self.begin_live_edit(LABEL);
        let target = match target.filter(|_| own.is_some()) {
            Some(t) => {
                self.selection = vec![t];
                self.set_paint_buffer(t, origin, &base);
                t
            }
            None => {
                let new = Bitmap { x: origin.0, y: origin.1, image: base.clone() };
                let Some(r) = self.push_new(layer, vec![Element::new(ElementKind::Bitmap(new))]).pop() else {
                    self.discard_live_edit();
                    return Err(ContentFilled::NoBitmap);
                };
                self.selection = vec![r];
                if let Some(p) = self.pixels.as_mut() {
                    p.target = Some(r);
                }
                r
            }
        };
        if let Some(e) = self.element_mut(target) {
            e.live = true;
        }
        let fill = ContentFillOptions { seed: self.content_fills, even_out: paint.aware_match_colors, picture: None };
        self.content_stroke = Some(Box::new(ContentStroke {
            target,
            base,
            origin,
            at,
            area: Mask::new(w, h),
            clip,
            dab: Dab::new(f64::from(paint.aware_size.max(1)), true, f64::from(paint.aware_edge)),
            last: (x, y),
            version: 0,
            grown: 0,
            settled: 0,
            filled: picture.clone(),
            fill: Some(GrowingFill::new(picture, fill_clear, fill)),
            done: None,
        }));
        self.extend_content_stroke(x, y);
        Ok(())
    }

    /// Whether a Content-Aware Brush stroke is being drawn.
    pub fn is_content_brushing(&self) -> bool {
        self.content_stroke.is_some()
    }

    /// Brush on to a canvas point.
    pub fn extend_content_stroke(&mut self, x: f64, y: f64) {
        let Some(s) = self.content_stroke.as_mut() else { return };
        if s.version > 0 && s.last == (x, y) {
            return;
        }
        // Where it's filled already only the tip's soft edge changes.
        if let Some(touched) = s.brush((x, y))
            && s.done.is_some()
        {
            self.show_content(touched);
        }
    }

    /// The area brushed so far, cut to its box, with its canvas position; and a number that changes
    /// when it does.
    pub fn content_area(&self) -> Option<(Mask, (i64, i64))> {
        let s = self.content_stroke.as_ref()?;
        let (l, t, w, h) = s.area.bounds()?;
        let (l, t) = (i64::from(l), i64::from(t));
        let mut part = Mask::new(w, h);
        for y in 0..i64::from(h) {
            for x in 0..i64::from(w) {
                part.set(x, y, s.area.get(l + x, t + y));
            }
        }
        Some((part, (s.at.0 + l, s.at.1 + t)))
    }

    /// Counts up as the area brushed grows.
    pub fn content_version(&self) -> u64 {
        self.content_stroke.as_ref().map_or(0, |s| s.version)
    }

    /// What there is to fill now, if no job is out already: with `settle` the whole area at once,
    /// for a brush at rest, else only what is new, so that the picture stays steady meanwhile.
    pub fn content_job(&mut self, settle: bool) -> Option<ContentJob> {
        let s = self.content_stroke.as_mut()?;
        if s.version == if settle { s.settled } else { s.grown } {
            return None;
        }
        let fill = s.fill.take()?;
        Some(ContentJob { fill, area: s.area.clone(), version: s.version, settle })
    }

    /// Show what a job of this stroke found.
    pub fn content_work_done(&mut self, work: ContentWork) {
        let Some(s) = self.content_stroke.as_mut() else { return };
        let ContentWork { fill, area, version, settled, changed } = work;
        s.grown = version;
        if settled {
            s.settled = version;
        }
        if let Some((l, t, r, b)) = changed {
            s.filled = fill.filled().clone();
            s.done = Some(area);
            s.fill = Some(fill);
            self.show_content((l.into(), t.into(), r.into(), b.into()));
        } else {
            s.fill = Some(fill);
        }
    }

    /// Bring the bitmap up to date in the picture's box `area`.
    fn show_content(&mut self, area: Area) {
        let Some(s) = &self.content_stroke else { return };
        let (target, (ox, oy)) = (s.target, s.origin);
        let Some((part, (x, y))) = s.render(area) else { return };
        if let Some(Element { kind: ElementKind::Bitmap(b), .. }) = self.element_mut(target) {
            b.image.copy_from(&part, x, y);
        }
        let (l, t) = (x + ox, y + oy);
        self.touch_part(Some((l, t, l + i64::from(part.width()), t + i64::from(part.height()))));
    }

    /// Finish the stroke (its job, if one is out, handed in before): one undo step.
    pub fn end_content_stroke(&mut self) -> ContentFilled {
        if let Some(job) = self.content_job(true) {
            self.content_work_done(job.run());
        }
        let Some(s) = self.content_stroke.take() else { return ContentFilled::Done };
        if let Some(e) = self.element_mut(s.target) {
            e.live = false;
        }
        if s.done.is_none() {
            self.cancel_live_edit();
            return match (s.area.is_empty(), self.pixels.is_some()) {
                (false, _) => ContentFilled::NothingAround,
                (true, true) => ContentFilled::OutsideSelection,
                (true, false) => ContentFilled::NoBitmap,
            };
        }
        self.content_fills += 1;
        self.shrink_bitmap(s.target);
        self.touch();
        self.commit_live_edit();
        ContentFilled::Done
    }
}

#[cfg(test)]
mod tests {
    use firecraft_doc::Document;
    use firecraft_raster::mask::Combine;

    use super::*;

    const RED: Rgba = Rgba::new(255, 0, 0, 255);

    fn stripes(y: i64) -> Rgba {
        if y % 8 < 4 { Rgba::new(20, 60, 160, 255) } else { Rgba::new(230, 230, 210, 255) }
    }

    /// Stripes with a red scratch (10,28 to 90,31), at 10,5 on the canvas.
    fn doc() -> (DocState, ElementRef) {
        let mut d = DocState::new(Document::new(130, 80, 72.0, Some(Rgba::WHITE)));
        let mut image = RgbaImage::new(100, 60, Rgba::WHITE);
        for y in 0..60 {
            for x in 0..100 {
                let scratch = (10..90).contains(&x) && (28..31).contains(&y);
                image.set(x, y, if scratch { RED } else { stripes(y) });
            }
        }
        d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x: 10, y: 5, image })), "Add");
        let r = d.selection[0];
        (d, r)
    }

    fn bitmap(d: &DocState, r: ElementRef) -> Bitmap {
        match d.element(r).map(|e| &e.kind) {
            Some(ElementKind::Bitmap(b)) => b.clone(),
            other => panic!("not a bitmap: {other:?}"),
        }
    }

    fn options() -> ToolOptions {
        let mut o = ToolOptions::default();
        o.paint.aware_size = 11;
        o.paint.aware_edge = 0;
        o
    }

    fn red(b: &Bitmap) -> usize {
        b.image.pixels().iter().filter(|p| **p == RED).count()
    }

    fn step(d: &mut DocState, settle: bool) -> bool {
        let job = d.content_job(settle);
        let any = job.is_some();
        if let Some(job) = job {
            d.content_work_done(job.run());
        }
        any
    }

    /// Along the scratch, from its left end to canvas column `to`.
    fn drag(d: &mut DocState, o: &ToolOptions, to: i32) {
        assert_eq!(d.begin_content_stroke(17.5, 34.5, o), Ok(()));
        step(d, false);
        for x in (22..=to).step_by(5) {
            d.extend_content_stroke(f64::from(x) + 0.5, 34.5);
            step(d, false);
        }
    }

    #[test]
    fn a_scratch_goes_while_it_is_brushed_in_one_undo_step() {
        let (mut d, r) = doc();
        let before = bitmap(&d, r);
        let steps = d.history.labels().count();
        drag(&mut d, &options(), 102);
        assert!(d.is_painting());
        assert_eq!(red(&bitmap(&d, r)), 0, "gone before the button is up");
        assert!(step(&mut d, true), "at rest it is filled at once");
        assert!(!step(&mut d, true) && !step(&mut d, false), "and then there is nothing to do");
        let shown = bitmap(&d, r);
        assert_eq!(d.end_content_stroke(), ContentFilled::Done);
        assert!(!d.is_painting());
        assert!(bitmap(&d, r) == shown, "what was shown is what stays");
        assert!((0..60).all(|y| (0..100).all(|x| shown.image.get(x, y) == Some(stripes(y)))));
        assert_eq!(d.history.labels().count(), steps + 1);
        d.undo();
        assert!(bitmap(&d, r) == before);
    }

    #[test]
    fn escape_puts_everything_back() {
        let (mut d, r) = doc();
        let before = bitmap(&d, r);
        let steps = d.history.labels().count();
        drag(&mut d, &options(), 60);
        // A job still out when the stroke is cancelled comes to nothing.
        d.extend_content_stroke(80.5, 34.5);
        let late = d.content_job(false).map(ContentJob::run);
        d.cancel_paint();
        if let Some(late) = late {
            d.content_work_done(late);
        }
        assert!(!d.is_painting());
        assert!(bitmap(&d, r) == before);
        assert_eq!(d.history.labels().count(), steps);
    }

    #[test]
    fn stays_inside_the_pixel_selection() {
        let (mut d, r) = doc();
        let o = options();
        d.marquee((10.0, 5.0, 60.0, 65.0), false, &o, Combine::Replace);
        drag(&mut d, &o, 102);
        let (area, at) = d.content_area().unwrap();
        assert_eq!((at.0, at.0 + i64::from(area.width())), (12, 60), "as far as the selection");
        assert_eq!(d.end_content_stroke(), ContentFilled::Done);
        let (b, before) = (bitmap(&d, r), bitmap(&doc().0, r));
        assert!((0..60).all(|y| (50..100).all(|x| b.image.get(x, y) == before.image.get(x, y))));
        // All of it outside: nothing happens, and there is a reason.
        let steps = d.history.labels().count();
        assert_eq!(d.begin_content_stroke(90.5, 34.5, &o), Ok(()));
        assert_eq!(d.end_content_stroke(), ContentFilled::OutsideSelection);
        assert_eq!(d.history.labels().count(), steps);
    }

    #[test]
    fn needs_a_bitmap_or_the_entire_document() {
        let (mut d, r) = doc();
        let mut o = options();
        d.deselect();
        assert_eq!(d.begin_content_stroke(125.5, 75.5, &o), Err(ContentFilled::NoBitmap));
        assert!(!d.is_painting());
        // Faded, the bitmap can't take what is brushed: a new one above it does.
        o.paint.aware_entire_document = true;
        d.edit("Opacity", |s| {
            if let Some(e) = s.element_mut(r) {
                e.opacity = 50.0;
            }
        });
        let count = |d: &DocState| d.doc.layers.iter().map(|l| l.elements(0).len()).sum::<usize>();
        assert_eq!(count(&d), 1);
        let clean = d.doc.render(0).get(15, 34);
        drag(&mut d, &o, 102);
        assert_eq!(d.end_content_stroke(), ContentFilled::Done);
        assert_eq!(count(&d), 2);
        let shown = d.doc.render(0);
        assert!((15..105).all(|x| shown.get(x, 34) == clean));
        assert_eq!(red(&bitmap(&d, r)), 240, "it is still there underneath");
        d.undo();
        assert_eq!(count(&d), 1);
    }

    /// Beside a cut-out shape the brush leaves the transparency alone, unless it begins there.
    #[test]
    fn transparency_is_filled_only_from_a_press_on_it() {
        for (y, filled) in [(20.5, false), (32.5, true)] {
            let mut d = DocState::new(Document::new(80, 60, 72.0, None));
            let mut image = RgbaImage::new(80, 60, Rgba::new(20, 60, 160, 255));
            for y in 30..36 {
                (30..50).for_each(|x| image.set(x, y, Rgba::TRANSPARENT));
            }
            d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x: 0, y: 0, image })), "Add");
            let r = d.selection[0];
            assert_eq!(d.begin_content_stroke(40.5, y, &options()), Ok(()));
            d.extend_content_stroke(40.5, 32.5);
            assert_eq!(d.end_content_stroke(), ContentFilled::Done);
            assert_eq!(bitmap(&d, r).image.get(40, 32).map(|p| p.a), Some(if filled { 255 } else { 0 }));
        }
    }
}
