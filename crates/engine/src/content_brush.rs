//! The Content-Aware Brush tool (FireCraft's own; Fireworks has none): what is brushed over is
//! replaced by what continues its surroundings, while the stroke goes on. See
//! docs/behavior/content-aware-fill.md.
//!
//! Finding the pixels takes longer than a screen update, so it is a job the UI can run on another
//! thread: [`DocState::content_job`] gives one for what was brushed since, and
//! [`DocState::content_work_done`] shows what it found. The stroke can wait for one itself
//! ([`DocState::await_content_work`]), so that nothing is lost whatever ends it.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

use firecraft_doc::retouch::Way;
use firecraft_doc::{Bitmap, Element, ElementKind};
use firecraft_raster::content_fill::{ContentFillOptions, GrowingFill, mix};
use firecraft_raster::{Mask, Rgba, RgbaImage};

use crate::paint::{Area, Dab, union};
use crate::symbol_paint::SymbolStroke;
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
    /// The same on the sheet, on a Bitmap symbol that needs one ([`firecraft_doc::sheet`]).
    drawn: Vec<u8>,
    /// The pixel selection: only inside it can be brushed.
    clip: Option<Mask>,
    /// Without Fill Transparent Pixels, the picture's transparent pixels, which stay as they are;
    /// and whether the brush went over one.
    clear: Option<Mask>,
    over_clear: bool,
    fill_transparent: bool,
    /// Whether the whole area is filled again at once when the brush rests or the stroke ends.
    refine: bool,
    dab: Dab,
    last: (f64, f64),
    /// The canvas point it is at, and on a Bitmap symbol the way from there into it: the picture is
    /// then the symbol's, and so are the points.
    pointer: (f64, f64),
    pub(crate) symbol: Option<Box<SymbolStroke>>,
    /// Paused (P): it goes on with the next press.
    pub(crate) paused: bool,
    /// The job out on another thread.
    out: Option<Arc<Mutex<Receiver<ContentWork>>>>,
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

/// The transparent pixels of `picture`, if there are any and they aren't to be filled.
fn clear_in(picture: &RgbaImage, fill_transparent: bool) -> Option<Mask> {
    if fill_transparent || picture.pixels().iter().all(|p| p.a > 0) {
        return None;
    }
    let mut clear = Mask::new(picture.width(), picture.height());
    for (m, p) in clear.data_mut().iter_mut().zip(picture.pixels()) {
        *m = if p.a == 0 { 255 } else { 0 };
    }
    Some(clear)
}

impl ContentStroke {
    /// Brush from the last point to `to`; what changed, in the picture's pixels.
    fn brush(&mut self, to: (f64, f64)) -> Option<Area> {
        let on = self.symbol.as_ref().filter(|on| on.sheet.is_some());
        let (at, (w, h)) = on.map_or((self.at, (self.area.width(), self.area.height())), |on| on.board());
        let (w, h) = (i64::from(w), i64::from(h));
        let from = self.last;
        self.last = to;
        // Dabs close enough together that the stroke's sides are smooth.
        let apart = (f64::from(self.dab.width()) / 12.0).max(1.0);
        let n = ((to.0 - from.0).hypot(to.1 - from.1) / apart).ceil().max(1.0);
        let mut touched = None;
        for k in 1..=n as u32 {
            let s = f64::from(k) / n;
            let p = (from.0 + (to.0 - from.0) * s - at.0 as f64, from.1 + (to.1 - from.1) * s - at.1 as f64);
            self.dab.raise(p, if on.is_some() { &mut self.drawn } else { self.area.data_mut() }, w, h);
            touched = Some(union(touched, self.dab.bounds(p)));
        }
        let (l, t, r, b) = touched?;
        let (l, t, r, b) = (l.max(0), t.max(0), r.min(w), b.min(h));
        if l >= r || t >= b {
            return None;
        }
        let (l, t, r, b) = match on.and_then(|on| Some((on, on.sheet.as_ref()?))) {
            Some((on, sheet)) => {
                let (l, t, r, b) = on.changed_by((l, t, r, b))?;
                let covers = sheet.covers(&self.drawn, on.in_symbol((l, t, r, b)));
                for (i, v) in covers.into_iter().enumerate() {
                    self.area.set(l + i as i64 % (r - l), t + i as i64 / (r - l), v);
                }
                (l, t, r, b)
            }
            None => (l, t, r, b),
        };
        if let Some(clip) = &self.clip {
            for y in t..b {
                for x in l..r {
                    let v = self.area.get(x, y).min(clip.get(x, y));
                    self.area.set(x, y, v);
                }
            }
        }
        if let Some(clear) = &self.clear {
            for y in t..b {
                for x in l..r {
                    if clear.get(x, y) > 0 && self.area.get(x, y) > 0 {
                        self.area.set(x, y, 0);
                        self.over_clear = true;
                    }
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
        let (target, layer) = if whole { self.lay_into(x, y) } else { (self.brush_target(x, y), None) };
        if let Some(r) = target.filter(|r| self.paints_on_symbol(*r)) {
            return self.begin_content_on_symbol(r, (x, y), opts);
        }
        let own = match target.and_then(|t| self.element(t)).map(|e| &e.kind) {
            Some(ElementKind::Bitmap(b)) => Some(b.clone()),
            _ if whole => None,
            _ => return Err(ContentFilled::NoBitmap),
        };
        let has_bitmap = own.is_some();
        // With Use Entire Document or Fill Transparent Pixels a stroke can go past the bitmap's edge
        // (which can't be seen: a bitmap is cut to what isn't transparent): it covers the canvas
        // meanwhile.
        let (base, origin) = match own {
            Some(b) if !whole && !paint.aware_fill_transparent => (b.image, (b.x, b.y)),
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
        let (picture, at) = if whole { (self.doc.render_shown(self.frame()), (0, 0)) } else { (base.clone(), origin) };
        let (w, h) = (picture.width(), picture.height());
        let clip = self.pixels.as_ref().map(|p| p.local(at.0, at.1, w, h));
        let clear = clear_in(&picture, paint.aware_fill_transparent);

        self.begin_live_edit(LABEL);
        let target = match target.filter(|_| has_bitmap) {
            Some(t) => {
                self.selection = vec![t];
                self.set_paint_buffer(t, origin, &base);
                t
            }
            None => {
                let new = ElementKind::Bitmap(Bitmap { x: origin.0, y: origin.1, image: base.clone() });
                let (layer, new) = match layer {
                    Some(l) => (l, Element::new(new)),
                    None => self.place_for_pixels(new),
                };
                let Some(r) = self.push_new(layer, vec![new]).pop() else {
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
            drawn: Vec::new(),
            clip,
            clear,
            over_clear: false,
            fill_transparent: paint.aware_fill_transparent,
            refine: paint.aware_refine,
            dab: Dab::new(f64::from(paint.aware_size.max(1)), true, f64::from(paint.aware_edge)),
            last: (x, y),
            pointer: (x, y),
            symbol: None,
            paused: false,
            out: None,
            version: 0,
            grown: 0,
            settled: 0,
            filled: picture.clone(),
            fill: Some(GrowingFill::new(picture, paint.aware_fill_transparent, fill)),
            done: None,
        }));
        self.extend_content_stroke(x, y);
        Ok(())
    }

    /// [`begin_content_stroke`](Self::begin_content_stroke) on the Bitmap symbol that `target` is an
    /// instance of, in the symbol's own pixels.
    fn begin_content_on_symbol(&mut self, target: ElementRef, at: (f64, f64), opts: &ToolOptions) -> Result<(), ContentFilled> {
        let paint = &opts.paint;
        let mut on = self.symbol_stroke(target, Way::Replace).ok_or(ContentFilled::NoBitmap)?;
        on.take_sheet(f64::from(paint.aware_size));
        let point = on.press(at);
        let whole = paint.aware_entire_document;
        let base = on.work.before().clone();
        let picture = if whole { on.laid(self.doc.render_shown(self.frame())) } else { base.clone() };
        let origin = on.work.origin;
        let (w, h) = on.work.size();
        let fill = ContentFillOptions {
            seed: self.content_fills,
            even_out: paint.aware_match_colors,
            // What lies around the symbol's picture is only room.
            picture: on.work.held().filter(|_| !whole),
        };
        self.begin_live_edit(LABEL);
        self.selection = vec![target];
        let clip = self.pixels.as_ref().map(|p| on.selection(&p.mask, (p.x, p.y)));
        self.show_on_symbol(target, &mut on, None);
        self.content_stroke = Some(Box::new(ContentStroke {
            target,
            base,
            origin,
            at: origin,
            area: Mask::new(w, h),
            drawn: on.sheet.as_ref().map_or_else(Vec::new, |s| vec![0; s.size.0 as usize * s.size.1 as usize]),
            clip,
            clear: clear_in(&picture, paint.aware_fill_transparent),
            over_clear: false,
            fill_transparent: paint.aware_fill_transparent,
            refine: paint.aware_refine,
            dab: Dab::new(on.tip(f64::from(paint.aware_size.max(1))), true, f64::from(paint.aware_edge)),
            last: point,
            pointer: at,
            symbol: Some(Box::new(on)),
            paused: false,
            out: None,
            version: 0,
            grown: 0,
            settled: 0,
            filled: picture.clone(),
            // (Turned, the canvas leaves empty corners in the buffer, which are nothing to copy.)
            fill: Some(GrowingFill::new(picture, paint.aware_fill_transparent || whole, fill)),
            done: None,
        }));
        self.brush_content(at.0, at.1);
        Ok(())
    }

    /// The bitmap a stroke pressed at a canvas point changes: the Rubber Stamp's, or where nothing
    /// is drawn the nearest one (the topmost of several), so that a stroke can begin beside a
    /// cut-out.
    fn brush_target(&self, x: f64, y: f64) -> Option<ElementRef> {
        let target = self.paint_target(x, y);
        if target.is_some() || self.pixels.is_some() || self.works_on_painting() || self.hit_test(x, y).is_some() {
            return target;
        }
        let f = self.frame();
        let mut nearest: Option<(f64, ElementRef)> = None;
        for (li, layer) in self.doc.layers.iter().enumerate().rev() {
            if !layer.visible_in(f) || layer.locked || layer.web {
                continue;
            }
            for (ei, e) in layer.elements(f).iter().enumerate().rev() {
                if !e.visible || e.locked || !self.has_pixels(ElementRef::new(li, ei)) {
                    continue;
                }
                let Some((bx, by, bw, bh)) = e.bounds() else { continue };
                let beside = |v: f64, from: f64, size: f64| (from - v).max(v - from - size).max(0.0);
                let away = beside(x, bx, bw).hypot(beside(y, by, bh));
                if nearest.is_none_or(|(best, _)| away < best) {
                    nearest = Some((away, ElementRef::new(li, ei)));
                }
            }
        }
        nearest.map(|(_, r)| r)
    }

    /// Whether a Content-Aware Brush stroke is being drawn.
    pub fn is_content_brushing(&self) -> bool {
        self.content_stroke.is_some()
    }

    /// Brush on to a canvas point.
    pub fn extend_content_stroke(&mut self, x: f64, y: f64) {
        let Some(s) = self.content_stroke.as_mut() else { return };
        if s.version > 0 && s.pointer == (x, y) {
            return;
        }
        self.brush_content(x, y);
    }

    /// Go on with a paused stroke at a canvas point, with the tip `opts` has now. (What it fills
    /// with, and what it copies from, stay as they were at the press.)
    pub(crate) fn resume_content_stroke(&mut self, x: f64, y: f64, opts: &ToolOptions) {
        let Some(s) = self.content_stroke.as_mut() else { return };
        let paint = &opts.paint;
        let size = f64::from(paint.aware_size.max(1));
        let (size, at) = match &mut s.symbol {
            Some(on) => {
                let at = on.press((x, y));
                (on.tip(size), at)
            }
            None => (size, (x, y)),
        };
        s.dab = Dab::new(size, true, f64::from(paint.aware_edge));
        s.refine = paint.aware_refine;
        s.last = at;
        s.paused = false;
        self.brush_content(x, y);
    }

    fn brush_content(&mut self, x: f64, y: f64) {
        let Some(s) = self.content_stroke.as_mut() else { return };
        s.pointer = (x, y);
        let to = s.symbol.as_ref().map_or((x, y), |on| on.place((x, y)));
        // Where it's filled already only the tip's soft edge changes.
        if let Some(touched) = s.brush(to)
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
        if let Some(on) = &s.symbol {
            return Some(on.mask_on_canvas(&s.area, (l, t, l + i64::from(w), t + i64::from(h))));
        }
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
    /// for a brush at rest (if the stroke is to be refined), else only what is new, so that the
    /// picture stays steady meanwhile.
    pub fn content_job(&mut self, settle: bool) -> Option<ContentJob> {
        let s = self.content_stroke.as_mut()?;
        let settle = settle && s.refine;
        if s.version == if settle { s.settled } else { s.grown } {
            return None;
        }
        let fill = s.fill.take()?;
        Some(ContentJob { fill, area: s.area.clone(), version: s.version, settle })
    }

    /// The stroke's job runs elsewhere; what it finds will come here.
    pub fn await_content_work(&mut self, out: Receiver<ContentWork>) {
        if let Some(s) = self.content_stroke.as_mut() {
            s.out = Some(Arc::new(Mutex::new(out)));
        }
    }

    /// Show what the job out has found, if it has (`wait`: wait for it). Whether one is still out.
    pub fn take_content_work(&mut self, wait: bool) -> bool {
        let Some(s) = self.content_stroke.as_mut() else { return false };
        let Some(out) = s.out.take() else { return false };
        let work = match out.lock() {
            Ok(out) if wait => out.recv().ok(),
            Ok(work) => match work.try_recv() {
                Ok(work) => Some(work),
                Err(TryRecvError::Disconnected) => None,
                Err(TryRecvError::Empty) => {
                    s.out = Some(Arc::clone(&out));
                    return true;
                }
            },
            Err(_) => None,
        };
        if let Some(work) = work {
            self.content_work_done(work);
        }
        false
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
        if let Some(mut on) = self.content_stroke.as_mut().and_then(|s| s.symbol.take()) {
            let area = (x, y, x + i64::from(part.width()), y + i64::from(part.height()));
            on.work.paint(area, &part);
            self.show_on_symbol(target, &mut on, Some(area));
            if let Some(s) = self.content_stroke.as_mut() {
                s.symbol = Some(on);
            }
            return;
        }
        if let Some(Element { kind: ElementKind::Bitmap(b), .. }) = self.element_mut(target) {
            b.image.copy_from(&part, x, y);
        }
        let (l, t) = (x + ox, y + oy);
        self.touch_part(Some((l, t, l + i64::from(part.width()), t + i64::from(part.height()))));
    }

    /// Finish the stroke: one undo step.
    pub fn end_content_stroke(&mut self) -> ContentFilled {
        // What is still out comes first, then what is left to fill.
        self.take_content_work(true);
        if let Some(job) = self.content_job(true) {
            self.content_work_done(job.run());
        }
        let Some(s) = self.content_stroke.take() else { return ContentFilled::Done };
        if let Some(e) = self.element_mut(s.target) {
            e.live = false;
        }
        if s.done.is_none() {
            self.cancel_live_edit();
            let (x, y) = (s.pointer.0.floor() as i64, s.pointer.1.floor() as i64);
            let selected = self.pixels.as_ref().is_none_or(|p| p.mask.get(x - p.x, y - p.y) > 0);
            let on_canvas = (0..i64::from(self.doc.width)).contains(&x) && (0..i64::from(self.doc.height)).contains(&y);
            return if !s.area.is_empty() {
                ContentFilled::NothingAround
            } else if s.over_clear {
                ContentFilled::OnlyTransparent
            } else if !selected {
                ContentFilled::OutsideSelection
            } else if on_canvas && !s.fill_transparent {
                // Beside the bitmap.
                ContentFilled::OnlyTransparent
            } else {
                ContentFilled::Done
            };
        }
        self.content_fills += 1;
        if let Some(on) = &s.symbol {
            self.end_symbol_stroke(s.target, on, false);
            return ContentFilled::Done;
        }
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
        let shown = d.doc.render(0);
        assert_eq!(d.end_content_stroke(), ContentFilled::Done);
        assert!(!d.is_painting());
        assert!(d.doc.render(0) == shown, "what was shown is what stays");
        let after = bitmap(&d, r);
        assert!((0..60).all(|y| (0..100).all(|x| after.image.get(x, y) == Some(stripes(y)))));
        assert_eq!(d.history.labels().count(), steps + 1);
        d.undo();
        assert!(bitmap(&d, r) == before);
    }

    /// Paused on the scratch and gone on with elsewhere on it. Another command ends it, with a job
    /// out on another thread: it is waited for.
    #[test]
    fn a_paused_stroke_goes_on_and_ends_with_all_of_it_filled() {
        let run = |elsewhere: bool| {
            let (mut d, r) = doc();
            let before = bitmap(&d, r);
            let steps = d.history.labels().count();
            let mut o = options();
            drag(&mut d, &o, 42);
            d.pause_stroke();
            assert!(d.stroke_paused());
            assert_eq!(d.stroke_tool(), Some(crate::Tool::ContentBrush));
            o.paint.aware_size = 15;
            d.resume_stroke(77.5, 34.5, &o);
            assert!(!d.stroke_paused());
            d.extend_content_stroke(102.5, 34.5);
            let (area, at) = d.content_area().unwrap();
            let brushed = |x: i64, y: i64| area.get(x - at.0, y - at.1) > 0;
            assert!(brushed(40, 34) && !brushed(60, 34) && brushed(75, 34));
            assert!(!brushed(30, 28) && brushed(90, 28), "larger after the pause");
            d.pause_stroke();
            let job = d.content_job(false).expect("something new");
            if elsewhere {
                let (tell, out) = std::sync::mpsc::channel();
                d.await_content_work(out);
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(30));
                    let _ = tell.send(job.run());
                });
                assert!(d.take_content_work(false), "not there yet");
            } else {
                d.content_work_done(job.run());
            }
            d.duplicate(false);
            assert!(!d.is_painting());
            assert_eq!(d.history.labels().nth(steps), Some(LABEL));
            d.undo();
            let after = bitmap(&d, r);
            assert_ne!(after.image.get(80, 28), before.image.get(80, 28));
            d.undo();
            assert!(bitmap(&d, r) == before);
            after
        };
        assert!(run(true) == run(false));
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
        d.toggle_object_visible(r);
        d.deselect();
        assert_eq!(d.begin_content_stroke(125.5, 75.5, &o), Err(ContentFilled::NoBitmap));
        d.undo();
        d.deselect();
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

    /// Fill Transparent Pixels decides, not where the stroke begins.
    #[test]
    fn transparency_is_filled_only_if_asked_for() {
        for (fill, starts) in [(false, [20.5, 32.5]), (true, [20.5, 32.5])] {
            for start in starts {
                let mut d = DocState::new(Document::new(80, 60, 72.0, None));
                let mut image = RgbaImage::new(80, 60, Rgba::new(20, 60, 160, 255));
                for y in 30..36 {
                    (30..50).for_each(|x| image.set(x, y, Rgba::TRANSPARENT));
                }
                d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x: 0, y: 0, image })), "Add");
                let r = d.selection[0];
                let mut o = options();
                o.paint.aware_fill_transparent = fill;
                assert_eq!(d.begin_content_stroke(40.5, start, &o), Ok(()));
                d.extend_content_stroke(40.5, 52.5 - start);
                assert_eq!(d.end_content_stroke(), ContentFilled::Done);
                assert_eq!(bitmap(&d, r).image.get(40, 32).map(|p| p.a), Some(if fill { 255 } else { 0 }));
            }
        }
    }

    /// A speck beside a cut-out goes, also when the stroke begins next to it.
    #[test]
    fn a_speck_on_transparency_becomes_transparent() {
        let mut d = DocState::new(Document::new(80, 60, 72.0, None));
        let mut image = RgbaImage::new(80, 60, Rgba::TRANSPARENT);
        for y in 0..60 {
            (0..20).for_each(|x| image.set(x, y, RED));
        }
        let clean = image.clone();
        for y in 28..31 {
            (58..62).for_each(|x| image.set(x, y, Rgba::new(0, 0, 0, 255)));
        }
        d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x: 0, y: 0, image })), "Add");
        let r = d.selection[0];
        let mut o = options();
        o.paint.aware_fill_transparent = false;
        // Not even selected.
        d.deselect();
        assert_eq!(d.begin_content_stroke(50.5, 29.5, &o), Ok(()));
        d.extend_content_stroke(68.5, 29.5);
        assert_eq!(d.end_content_stroke(), ContentFilled::Done);
        let b = bitmap(&d, r);
        let alpha = |i: &RgbaImage, x: i64, y: i64| i.get(x, y).map_or(0, |p| p.a);
        assert!((0..60).all(|y| (0..80).all(|x| alpha(&b.image, x - b.x, y - b.y) == alpha(&clean, x, y))));
        // Nothing but transparency brushed: nothing happens, and there is a reason.
        let steps = d.history.labels().count();
        assert_eq!(d.begin_content_stroke(40.5, 29.5, &o), Ok(()));
        assert_eq!(d.end_content_stroke(), ContentFilled::OnlyTransparent);
        assert_eq!(d.history.labels().count(), steps);
        // Asked for, it is filled there too, though the bitmap ends at the red.
        o.paint.aware_fill_transparent = true;
        assert_eq!(d.begin_content_stroke(20.5, 29.5, &o), Ok(()));
        d.extend_content_stroke(40.5, 29.5);
        assert_eq!(d.end_content_stroke(), ContentFilled::Done);
        let b = bitmap(&d, r);
        assert_eq!(b.image.get(40 - b.x, 29 - b.y), Some(RED));
    }

    #[test]
    fn without_refining_what_the_drag_showed_stays() {
        let (mut d, _) = doc();
        let mut o = options();
        o.paint.aware_refine = false;
        drag(&mut d, &o, 102);
        let shown = d.doc.render(0);
        assert!(d.content_job(true).is_none(), "nothing more to do at rest");
        assert_eq!(d.end_content_stroke(), ContentFilled::Done);
        assert!(d.doc.render(0) == shown);
        // What came since the last update is still filled when the button goes up.
        let (mut d, r) = doc();
        assert_eq!(d.begin_content_stroke(17.5, 34.5, &o), Ok(()));
        d.extend_content_stroke(102.5, 34.5);
        assert_eq!(d.end_content_stroke(), ContentFilled::Done);
        assert_eq!(red(&bitmap(&d, r)), 0);
    }
}
