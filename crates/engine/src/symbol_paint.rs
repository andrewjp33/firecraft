//! Painting on Bitmap symbols right on the canvas: a stroke of the Brush, Pencil, Eraser, Rubber
//! Stamp or Content-Aware Brush pressed on an instance work in the symbol, at its resolution ([`firecraft_doc::retouch`]). The
//! stroke itself is [`crate::paint`]'s; here are the way from the canvas into the symbol, what the
//! canvas shows meanwhile, and what the symbol gets in the end.

use std::sync::Arc;

use firecraft_doc::retouch::{Way, Work, mask_in_symbol, unchanged_from};
use firecraft_doc::route::Route;
use firecraft_doc::sheet::{Sheet, seen};
use firecraft_doc::{Bitmap, EffectEntry, Element, ElementKind, RenderCtx, SymbolKind};
use firecraft_raster::transform::Resample;
use firecraft_raster::{Mask, RgbaImage};

use crate::paint::Area;
use crate::symbols::refresh_instances;
use crate::{DocState, ElementRef, PaintOptions};

/// The biggest tip in the symbol's own pixels.
const MAX_TIP: f64 = 2000.0;
/// The biggest tip on a sheet, for a stroke that goes on with a bigger one.
const MAX_SHEET_TIP: f64 = 4000.0;

/// A stroke's place in a Bitmap symbol.
#[derive(Clone, Debug)]
pub(crate) struct SymbolStroke {
    pub symbol: u32,
    /// Symbol space to canvas, as the instance is drawn, and back.
    pub route: Route,
    /// Symbol pixels to a canvas pixel (sliced or in a perspective: where the stroke was pressed).
    per_pixel: f64,
    /// A canvas point the picture's middle is at.
    middle: (f64, f64),
    /// What a stroke is drawn on first if the instance is distorted, skewed, sliced, or not
    /// evenly scaled.
    pub sheet: Option<Sheet>,
    /// The canvas point the stroke (or its part) was pressed at.
    pub pressed: (f64, f64),
    /// The canvas point it has come to.
    last: (f64, f64),
    pub work: Work,
    /// How the instance shows its picture; in a perspective `None`: warped as a whole.
    method: Option<Resample>,
    /// Interpolation is Nearest Neighbor.
    nearest: bool,
    /// The size of the canvas.
    canvas: (u32, u32),
    effects: Vec<EffectEntry>,
    /// The instance's picture on the canvas before its effects, and the canvas area it covers.
    shown: RgbaImage,
    window: Area,
    /// Sliced in Classic, the instance rests otherwise than strokes are drawn on it: how it was shown at
    /// the press (like `shown`), which stays where the stroke changes nothing.
    pub resting: Option<RgbaImage>,
    /// And the picture strokes are drawn on, as it was then.
    before: Option<RgbaImage>,
    /// The part of the buffer the picture had pixels in when `shown` was drawn.
    held: Option<Area>,
}

/// The way from a symbol's pixels to those the Rubber Stamp copies there.
#[derive(Clone, Debug)]
pub(crate) struct Copied {
    route: Route,
    /// How far off on the canvas.
    by: (f64, f64),
    /// They are the canvas' own, not the symbol's.
    canvas: bool,
}

impl Copied {
    pub fn from(&self, x: f64, y: f64) -> (f64, f64) {
        let (x, y) = self.route.apply(x, y);
        let (x, y) = (x + self.by.0, y + self.by.1);
        if self.canvas { (x, y) } else { self.route.back(x, y) }
    }
}

impl SymbolStroke {
    /// A canvas point in symbol space.
    pub fn point(&self, at: (f64, f64)) -> (f64, f64) {
        self.route.back_in_front(at, self.middle)
    }

    /// The points a stroke gets, where it's drawn, that goes straight on to the canvas point `to`.
    pub fn go_on(&mut self, to: (f64, f64)) -> Vec<(f64, f64)> {
        let from = std::mem::replace(&mut self.last, to);
        self.line(from, to)
    }

    /// The points of a stroke that goes straight from where it was pressed to `to`, without the first.
    pub fn straight_to(&mut self, to: (f64, f64)) -> Vec<(f64, f64)> {
        self.last = to;
        self.line(self.pressed, to)
    }

    /// A straight line on the canvas where strokes are drawn, without its first point.
    fn line(&self, from: (f64, f64), to: (f64, f64)) -> Vec<(f64, f64)> {
        let mut out = if self.sheet.is_some() { Vec::new() } else { self.route.bends(from, to, self.middle) };
        out.push(self.place(to));
        out
    }

    /// A canvas point where strokes are drawn: on the sheet if there is one, else in symbol space.
    pub fn place(&self, (x, y): (f64, f64)) -> (f64, f64) {
        self.sheet.as_ref().map_or_else(|| self.point((x, y)), |s| (x * s.scale, y * s.scale))
    }

    /// Where the top-left pixel of what strokes are drawn on is, and its size.
    pub fn board(&self) -> ((i64, i64), (u32, u32)) {
        self.sheet.as_ref().map_or_else(|| (self.work.origin, self.work.size()), |s| (s.origin, s.size))
    }

    /// Take a sheet for strokes with a tip of `size` canvas pixels, if the instance needs one.
    pub fn take_sheet(&mut self, size: f64) {
        let (ox, oy) = self.work.origin;
        let (w, h) = self.work.size();
        let own = self.work.held().unwrap_or((0, 0, i64::from(w), i64::from(h)));
        let own = (own.0 + ox, own.1 + oy, own.2 + ox, own.3 + oy);
        // (A big tip's edge needs no finer one than the canvas shows, and takes long to draw.)
        let finest = (300.0 / size.max(1.0)).max(1.5);
        self.sheet = Sheet::new(&self.route, own, self.canvas, finest);
    }

    /// The stroke goes on from this canvas point; it where it's drawn.
    pub fn press(&mut self, at: (f64, f64)) -> (f64, f64) {
        (self.pressed, self.last) = (at, at);
        if !self.route.is_affine() {
            let (least, most) = self.route.stretch(self.point(at));
            self.per_pixel = 1.0 / (least * most).sqrt().clamp(1e-6, 1e6);
        }
        self.place(at)
    }

    /// The buffer's pixels that what is drawn in `area` of the board can change.
    pub fn changed_by(&self, area: Area) -> Option<Area> {
        let Some(sheet) = &self.sheet else { return Some(area) };
        let (l, t, r, b) = sheet.on_symbol(area)?;
        let ((ox, oy), (w, h)) = (self.work.origin, self.work.size());
        let out = ((l - ox).max(0), (t - oy).max(0), (r - ox).min(i64::from(w)), (b - oy).min(i64::from(h)));
        (out.2 > out.0 && out.3 > out.1).then_some(out)
    }

    /// The buffer's `area` in symbol space.
    pub fn in_symbol(&self, (l, t, r, b): Area) -> Area {
        let (ox, oy) = self.work.origin;
        (l + ox, t + oy, r + ox, b + oy)
    }

    /// The way from the symbol's pixels to those the Rubber Stamp copies there, `way` off on the
    /// canvas: to the canvas' own (`canvas`), or to the symbol's.
    pub fn copied(&self, way: (i64, i64), canvas: bool) -> Copied {
        Copied { route: self.route.clone(), by: (way.0 as f64, way.1 as f64), canvas }
    }

    /// A way on the canvas in whole symbol pixels.
    pub fn vector(&self, (dx, dy): (i64, i64)) -> (i64, i64) {
        let (dx, dy) = self.route.back_vector((dx as f64, dy as f64));
        (dx.round() as i64, dy.round() as i64)
    }

    /// The size of a tip `size` canvas pixels big where it's drawn. At least about a pixel of the
    /// symbol's, which would hardly be covered otherwise.
    pub fn tip(&self, size: f64) -> f64 {
        match &self.sheet {
            Some(s) => (size.max(1.0 / self.per_pixel) * s.scale).round().clamp(1.0, MAX_SHEET_TIP),
            None => self.amount(size),
        }
    }

    /// `size` canvas pixels in the symbol's.
    pub fn amount(&self, size: f64) -> f64 {
        (size * self.per_pixel).round().clamp(1.0, MAX_TIP)
    }

    /// The tools' settings with their tips as big as they are drawn.
    pub fn tips(&self, paint: &PaintOptions) -> PaintOptions {
        let mut out = paint.clone();
        for size in [&mut out.eraser_size, &mut out.stamp_size] {
            *size = self.tip(f64::from((*size).max(1))) as _;
        }
        out
    }

    /// A pixel selection of the canvas (`mask` with its top-left at `at`) in the stroke's buffer.
    pub fn selection(&self, mask: &Mask, at: (i64, i64)) -> Mask {
        mask_in_symbol(mask, at, |x, y| self.route.apply(x, y), self.work.origin, self.work.size())
    }

    /// The box in the buffer that holds the canvas box `area`.
    pub fn in_buffer(&self, (l, t, r, b): Area) -> Area {
        const EPS: f64 = 1e-6;
        let found = self.route.box_back((l as f64, t as f64, r as f64, b as f64), self.middle);
        // (All beyond a perspective's horizon: nothing.)
        let Some((x, y, right, bottom)) = found else { return (0, 0, 0, 0) };
        let ((ox, oy), (bw, bh)) = (self.work.origin, self.work.size());
        let at = |v: f64, o: i64, most: u32| (v as i64 - o).clamp(0, i64::from(most));
        (
            at((x + EPS).floor(), ox, bw),
            at((y + EPS).floor(), oy, bh),
            at((right - EPS).ceil(), ox, bw),
            at((bottom - EPS).ceil(), oy, bh),
        )
    }

    /// The part `area` of the buffer's `mask` as the canvas sees it, with its canvas position.
    pub fn mask_on_canvas(&self, mask: &Mask, area: Area) -> (Mask, (i64, i64)) {
        let (l, t, r, b) = self.on_canvas(area);
        let size = ((r - l).max(0) as u32, (b - t).max(0) as u32);
        (mask_in_symbol(mask, self.work.origin, |x, y| self.route.back(x, y), (l, t), size), (l, t))
    }

    /// The canvas' picture in symbol space, within `window`.
    pub fn symbol_part(&self, picture: RgbaImage, window: Area) -> Option<Bitmap> {
        let Some(method) = self.method.filter(|_| self.route.is_affine()) else {
            let image = seen(&picture, (0, 0), |x, y| self.route.apply(x, y), window);
            return Some(Bitmap { x: window.0, y: window.1, image });
        };
        let made = firecraft_raster::transform::transform_image_in(
            &picture,
            0,
            0,
            &self.route.rest().invert()?,
            method,
            Some(window),
        )?;
        Some(Bitmap { x: made.1, y: made.2, image: made.0 })
    }

    /// The canvas area the buffer's `area` shows in, with what resampling spreads it.
    fn on_canvas(&self, area: Area) -> Area {
        let (ox, oy) = self.work.origin;
        let (x, y, w, h) = self.route.map_rect(
            (ox + area.0) as f64,
            (oy + area.1) as f64,
            (area.2 - area.0) as f64,
            (area.3 - area.1) as f64,
        );
        let mut pixel = 1.0 / self.per_pixel;
        if !self.route.is_affine() {
            pixel = self.route.most_stretch(self.in_symbol(area));
        }
        let m = 3.0 + 2.0 * pixel;
        let out = |v: f64| v.clamp(-1e9, 1e9) as i64;
        let (l, t) = (out((x - m).floor()), out((y - m).floor()));
        let (r, b) = (out((x + w + m).ceil()), out((y + h + m).ceil()));
        let win = self.window;
        (l.max(win.0), t.max(win.1), r.min(win.2), b.min(win.3))
    }

    /// What a further part of the stroke starts from, where the instance rests otherwise than it is
    /// painted on: what is shown now.
    pub fn at_rest_now(&self) -> Option<RgbaImage> {
        self.resting.is_some().then(|| self.shown.clone())
    }

    /// Bring `shown` up to date after the buffer's `area` changed (`None`: all of it); the canvas
    /// area that did.
    fn update(&mut self, area: Option<Area>) -> Area {
        // A picture that reaches further has other edges: all of it is drawn again.
        let same = self.held == self.work.held();
        self.held = self.work.held();
        let part = match area {
            Some(a) if same => self.on_canvas(a),
            _ => self.window,
        };
        let (w, h) = ((part.2 - part.0).max(0) as u32, (part.3 - part.1).max(0) as u32);
        if w == 0 || h == 0 {
            return part;
        }
        let mut out = RgbaImage::new(w, h, firecraft_raster::Rgba::TRANSPARENT);
        if let Some(b) = self.work.on_canvas(&self.route, self.method, self.nearest, part) {
            out.copy_from(&b.image, b.x - part.0, b.y - part.1);
        }
        let at = (part.0 - self.window.0, part.1 - self.window.1);
        if let Some(rest) = &self.resting {
            match &self.before {
                Some(before) => unchanged_from(&mut out, at, before, rest),
                // (The press: all of the window, nothing changed yet.)
                None => self.before = Some(std::mem::replace(&mut out, rest.clone())),
            }
        }
        self.shown.copy_from(&out, part.0 - self.window.0, part.1 - self.window.1);
        part
    }
}

impl DocState {
    fn symbol_ctx(&self) -> RenderCtx<'_> {
        RenderCtx {
            mx_perspective: self.doc.mx_perspective,
            symbols: &self.doc.symbols,
            frame: self.frame(),
            math: self.doc.color_math,
            interpolation: self.doc.interpolation,
            ..RenderCtx::EMPTY
        }
    }

    /// Whether the bitmap tools can paint on `r`: an instance of a Bitmap symbol, however it's
    /// transformed or sliced. (Only animation symbols play, whatever settings the instance has.) In a
    /// Symbol Editor too: [`Session::sync_symbols`](crate::Session::sync_symbols) passes the work on.
    pub(crate) fn paints_on_symbol(&self, r: ElementRef) -> bool {
        let Some(ElementKind::Instance { symbol, matrix, .. }) = self.element(r).map(|e| &e.kind) else {
            return false;
        };
        let sym = self.doc.symbols.iter().find(|s| s.id == *symbol);
        sym.is_some_and(|s| s.kind == SymbolKind::Bitmap) && matrix.invert().is_some()
    }

    /// Whether a stroke on a Bitmap symbol is being drawn, or paused.
    pub(crate) fn strokes_on_symbol(&self) -> bool {
        let live = self.live_paint.as_ref().is_some_and(|l| l.symbol.is_some());
        live || self.content_stroke.as_ref().is_some_and(|s| s.symbol.is_some())
    }

    /// The Bitmap symbol's instance a stroke pressed at (`x`, `y`) paints on: the selected one, else
    /// the one under the press. What the pixel selection is on goes first, then a selected bitmap.
    pub(crate) fn symbol_paint_target(&self, x: f64, y: f64) -> Option<ElementRef> {
        if let Some(t) = self.pixels.as_ref().and_then(|p| p.target) {
            return Some(t).filter(|r| self.paints_on_symbol(*r));
        }
        let is_bitmap = |r: &ElementRef| matches!(self.element(*r).map(|e| &e.kind), Some(ElementKind::Bitmap(_)));
        if self.selection.iter().any(is_bitmap) {
            return None;
        }
        let selected = self.selection.iter().copied().find(|r| self.paints_on_symbol(*r));
        // (On the Painting layer whatever is under the pointer isn't what is worked on.)
        let under = || self.hit_test(x, y).filter(|r| self.paints_on_symbol(*r) && !self.works_on_painting());
        selected.or_else(under)
    }

    /// What a stroke on instance `r` works with.
    pub(crate) fn symbol_stroke(&self, r: ElementRef, way: Way) -> Option<SymbolStroke> {
        let el = self.element(r)?;
        let ElementKind::Instance { symbol, .. } = &el.kind else { return None };
        let sym = self.doc.symbols.iter().find(|s| s.id == *symbol)?;
        let route = el.route(&self.symbol_ctx())?;
        let inner = self.symbol_ctx().deeper(el);
        let canvas = (self.doc.width, self.doc.height);
        let (w, h) = (i64::from(canvas.0), i64::from(canvas.1));
        let work = Work::new(sym, self.frame() % sym.frames.max(1), &route, canvas, way, &inner)?;
        let held = work.held().unwrap_or((0, 0, i64::from(work.size().0), i64::from(work.size().1)));
        let at = |from: i64, to: i64, origin: i64| (from + to) as f64 / 2.0 + origin as f64;
        let middle = (at(held.0, held.2, work.origin.0), at(held.1, held.3, work.origin.1));
        // (Sliced, it is warped in either setting.)
        let warped = !route.rest().is_affine() && (!self.doc.mx_perspective || route.slices().is_some());
        // What effects draw at the canvas' edge depends on what is just outside it.
        let m = el.effect_margin().clamp(0, 500);
        let window = (-m, -m, w + m, h + m);
        Some(SymbolStroke {
            symbol: *symbol,
            per_pixel: 1.0 / route.rest().scale().max(1e-6),
            middle: route.apply(middle.0, middle.1),
            sheet: None,
            route,
            pressed: (0.0, 0.0),
            last: (0.0, 0.0),
            work,
            method: (!warped).then_some(inner.interpolation),
            nearest: inner.interpolation == Resample::NearestNeighbor,
            canvas,
            effects: el.effects.clone(),
            shown: RgbaImage::new((w + 2 * m) as u32, (h + 2 * m) as u32, firecraft_raster::Rgba::TRANSPARENT),
            window,
            resting: None,
            before: None,
            held: None,
        })
    }

    /// Show the stroke on its instance, the buffer's `area` having changed (`None`: all of it). The
    /// symbol itself, and so its other instances, get it when the stroke ends.
    pub(crate) fn show_symbol_stroke(&mut self, area: Option<Area>) {
        let Some(live) = self.live_paint.as_mut() else { return };
        let target = live.target;
        let Some(mut on) = live.symbol.take() else { return };
        self.show_on_symbol(target, &mut on, area);
        if let Some(live) = self.live_paint.as_mut() {
            live.symbol = Some(on);
        }
    }

    /// [`show_symbol_stroke`](Self::show_symbol_stroke) for the stroke `on` instance `target`.
    pub(crate) fn show_on_symbol(&mut self, target: ElementRef, on: &mut SymbolStroke, area: Option<Area>) {
        // (Text and paths rest sharp; the stroke works on the one picture.)
        let sharp = || self.element(target).is_some_and(|e| e.shows_sharp_art(&self.symbol_ctx()));
        if on.resting.is_none() && (self.doc.mx_perspective && on.route.slices().is_some() || sharp()) {
            on.resting = self.element(target).map(|e| self.at_rest(e, on.window));
        }
        // (The picture shown so far shares its pixels: let go of it, or all of a big canvas would be
        // copied to change a few.)
        if let Some(e) = self.element_mut(target) {
            e.preview = None;
        }
        let part = on.update(area);
        let (x, y) = (on.window.0, on.window.1);
        let picture = Bitmap { x, y, image: on.shown.clone() };
        let effects = on.effects.clone();
        let plain = effects.iter().all(|e| e.active().is_none());
        let shown = if plain {
            picture
        } else {
            let ctx = self.symbol_ctx();
            let mut e = Element::new(ElementKind::Bitmap(picture.clone()));
            e.effects = effects;
            let (w, h) = (picture.image.width(), picture.image.height());
            match e.pixels(x, y, w, h, &ctx) {
                Some((image, dx, dy)) => Bitmap { x: x + dx, y: y + dy, image },
                None => picture,
            }
        };
        if let Some(e) = self.element_mut(target) {
            e.live = true;
            e.preview = Some(Arc::new(shown));
        }
        self.touch_part((plain && area.is_some()).then_some(part));
    }

    /// Instance `e` as the document draws it in the canvas area `window`, before its effects.
    fn at_rest(&self, e: &Element, (l, t, r, b): Area) -> RgbaImage {
        let (w, h) = ((r - l).max(0) as u32, (b - t).max(0) as u32);
        let mut out = RgbaImage::new(w, h, firecraft_raster::Rgba::TRANSPARENT);
        let mut e = e.clone();
        e.effects.clear();
        e.preview = None;
        if let Some((image, x, y)) = e.pixels(l, t, w, h, &self.symbol_ctx()) {
            out.copy_from(&image, x, y);
        }
        out
    }

    /// Put what the stroke has painted so far into the symbol; whether it changed anything.
    pub(crate) fn store_symbol_stroke(&mut self, on: &SymbolStroke) -> bool {
        let changed = on.work.changed();
        if changed
            && let Some(s) = Arc::make_mut(&mut self.doc.symbols).iter_mut().find(|s| s.id == on.symbol)
        {
            on.work.store(&mut s.retouch);
        }
        changed
    }

    /// The stroke is done: one undo step, unless it (and the parts before, `changed`) did nothing.
    pub(crate) fn end_symbol_stroke(&mut self, target: ElementRef, on: &SymbolStroke, changed: bool) {
        if !(self.store_symbol_stroke(on) || changed) {
            self.cancel_live_edit();
            return;
        }
        if let Some(e) = self.element_mut(target) {
            e.preview = None;
        }
        refresh_instances(&mut self.doc, on.symbol);
        self.touch();
        self.commit_live_edit();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{PaintTool, Session, StampSource, ToolOptions};
    use firecraft_doc::retouch::drawn_matrix;
    use firecraft_raster::transform::Affine;
    use firecraft_doc::{Document, Placing, Retouch};
    use firecraft_raster::{BlendMode, Rgba};

    const RED: Rgba = Rgba::new(220, 30, 20, 255);

    /// A picture with a different color at every pixel, see-through in its lower right quarter.
    pub(crate) fn art(w: u32, h: u32) -> RgbaImage {
        let mut image = RgbaImage::new(w, h, Rgba::TRANSPARENT);
        for (i, p) in image.pixels_mut().iter_mut().enumerate() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            let a = if x > w / 2 && y > h / 2 { 90 } else { 255 };
            *p = Rgba::new((x * 2 % 256) as u8, (y * 3 % 256) as u8, ((x + y) % 256) as u8, a);
        }
        image
    }

    /// A 200 x 160 canvas with the picture at (40, 30), 120 x 90.
    pub(crate) fn flat() -> DocState {
        let mut d = DocState::new(Document::new(200, 160, 72.0, None));
        d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x: 40, y: 30, image: art(120, 90) })), "Add");
        d
    }

    /// The same as a Bitmap symbol, its instance scaled and turned by `m` about its middle.
    pub(crate) fn symbol(m: Affine) -> (DocState, u32) {
        let mut d = flat();
        let id = d.convert_to_symbol("S", SymbolKind::Bitmap).expect("a symbol");
        let r = d.selection[0];
        if let Some(ElementKind::Instance { matrix, .. }) = d.element_mut(r).map(|e| &mut e.kind) {
            *matrix = matrix.then(&m);
        }
        refresh_instances(&mut d.doc, id);
        (d, id)
    }

    pub(crate) fn scaled(s: f64) -> Affine {
        Affine { a: s, d: s, ..Affine::IDENTITY }
    }

    pub(crate) fn retouch(d: &DocState, id: u32) -> &Retouch {
        &d.doc.symbols.iter().find(|s| s.id == id).expect("the symbol").retouch
    }

    pub(crate) fn options() -> ToolOptions {
        ToolOptions { stroke: Some(RED), stroke_size: 6, stroke_softness: 0, ..Default::default() }
    }

    pub(crate) fn stroke(d: &mut DocState, tool: PaintTool, points: &[(f64, f64)], o: &ToolOptions) {
        assert!(d.begin_paint(tool, points[0].0, points[0].1, o));
        for p in &points[1..] {
            d.extend_paint(p.0, p.1, false);
            d.flush_paint();
        }
        d.end_paint();
    }

    pub(crate) fn worst(a: &RgbaImage, b: &RgbaImage) -> u8 {
        assert_eq!((a.width(), a.height()), (b.width(), b.height()));
        let far = |a: &Rgba, b: &Rgba| {
            // (The color of what can't be seen doesn't matter.)
            if a.a <= 1 && b.a <= 1 {
                return a.a.abs_diff(b.a);
            }
            [(a.r, b.r), (a.g, b.g), (a.b, b.b), (a.a, b.a)].iter().map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0)
        };
        a.pixels().iter().zip(b.pixels()).map(|(a, b)| far(a, b)).max().unwrap_or(0)
    }

    /// How different two pixels look: a color counts as much as it shows.
    fn seen_off(a: &Rgba, b: &Rgba) -> i32 {
        let seen = |p: &Rgba| [p.r, p.g, p.b, 255].map(|c| i32::from(c) * i32::from(p.a) / 255);
        seen(a).iter().zip(seen(b)).map(|(a, b)| (a - b).abs()).max().unwrap_or(0)
    }

    pub(crate) const LINE: [(f64, f64); 3] = [(50.5, 40.5), (90.5, 70.5), (150.5, 110.5)];

    #[test]
    fn at_full_size_it_paints_as_on_a_flat_bitmap() {
        let mut soft = options();
        soft.stroke_softness = 80;
        soft.paint.opacity = 60;
        let mut multiply = options();
        multiply.paint.blend = BlendMode::Multiply;
        let mut keep = options();
        keep.paint.preserve_transparency = true;
        let mut half = options();
        half.paint.eraser_opacity = 50;
        half.paint.eraser_edge = 40;
        let steps = [
            (PaintTool::Brush, options()),
            (PaintTool::Brush, soft),
            (PaintTool::Pencil, options()),
            (PaintTool::Eraser, half.clone()),
            (PaintTool::Brush, multiply),
            (PaintTool::Brush, keep),
            (PaintTool::Eraser, options()),
        ];
        // Each on its own, then one after the other.
        let (mut a, (mut b, _)) = (flat(), symbol(Affine::IDENTITY));
        assert_eq!(worst(&a.doc.render(0), &b.doc.render(0)), 0);
        for (i, (tool, o)) in steps.iter().enumerate() {
            let (mut one, (mut other, _)) = (flat(), symbol(Affine::IDENTITY));
            stroke(&mut one, *tool, &LINE, o);
            stroke(&mut other, *tool, &LINE, o);
            let off = worst(&one.doc.render(0), &other.doc.render(0));
            // (Preserve Transparency mixes two layers on see-through pixels, where a rounded color
            // step is less than one that can be seen.)
            let most = if o.paint.preserve_transparency { 2 } else { 1 };
            assert!(off <= most, "step {i} {tool:?}: {off} off");
            let shift = i as f64 * 3.0;
            let line = LINE.map(|(x, y)| (x + shift, y - shift));
            stroke(&mut a, *tool, &line, o);
            stroke(&mut b, *tool, &line, o);
            let off = worst(&a.doc.render(0), &b.doc.render(0));
            // (Kept in layers, colors round a few times more where little alpha is left.)
            assert!(off <= 6, "after step {i} {tool:?}: {off} off");
        }
    }

    #[test]
    fn the_stamp_copies_the_symbols_picture() {
        for everything in [false, true] {
            let (mut a, (mut b, id)) = (flat(), symbol(Affine::IDENTITY));
            let mut o = options();
            o.paint.stamp_size = 14;
            o.paint.stamp_entire_document = everything;
            for d in [&mut a, &mut b] {
                let mut s = StampSource::default();
                d.pick_stamp_source(&mut s, 60.5, 50.5);
                assert!(d.begin_stamp(&mut s, 110.5, 60.5, &o));
                d.extend_paint(130.5, 65.5, false);
                d.end_paint();
            }
            assert!(retouch(&b, id).paint.is_some());
            let off = worst(&a.doc.render(0), &b.doc.render(0));
            assert!(off <= 1, "entire document {everything}: {off} off");
        }
    }

    #[test]
    fn the_brush_is_as_big_on_the_canvas_and_bigger_in_the_symbol() {
        let (mut d, id) = symbol(scaled(0.5));
        let art = d.doc.symbols[0].layers.clone();
        let mut o = options();
        o.stroke_size = 5;
        // Level, through the middle of the canvas' pixels.
        stroke(&mut d, PaintTool::Brush, &[(90.5, 75.5), (110.5, 75.5)], &o);
        let b = retouch(&d, id).paint_bitmap().expect("paint").clone();
        assert!((10..=12).contains(&b.image.height()), "{} high in the symbol", b.image.height());
        assert!((50..=52).contains(&b.image.width()), "{} wide in the symbol", b.image.width());
        // The symbol's own objects are as they were.
        assert_eq!(d.doc.symbols[0].layers, art);
        let shown = d.doc.render(0);
        let red = |y: i64| shown.get(100, y).is_some_and(|p| p.r > 200 && p.g < 60);
        assert_eq!((70..82).filter(|y| red(*y)).count(), 5);
        assert_eq!(d.history.next_undo(), Some("Brush Tool"));
        d.undo();
        assert!(retouch(&d, id).is_empty());
        d.redo();
        assert_eq!(retouch(&d, id).paint_bitmap(), Some(&b));
    }

    #[test]
    fn during_the_stroke_it_looks_as_it_will() {
        let turned = Affine { a: 0.4, b: 0.3, c: -0.3, d: 0.4, ..Affine::IDENTITY };
        for m in [Affine::IDENTITY, scaled(0.5), scaled(0.37), scaled(1.6), turned] {
            for tool in [PaintTool::Brush, PaintTool::Eraser] {
                let (mut d, id) = symbol(m);
                let mut o = options();
                o.paint.eraser_size = 8;
                assert!(d.begin_paint(tool, 95.5, 72.5, &o));
                for p in [(100.5, 74.5), (105.5, 78.5)] {
                    d.extend_paint(p.0, p.1, false);
                    d.flush_paint();
                }
                let live = d.doc.render(0);
                assert!(retouch(&d, id).is_empty(), "the symbol gets it at the end");
                d.end_paint();
                assert!(!retouch(&d, id).is_empty());
                let off = worst(&live, &d.doc.render(0));
                assert!(off <= 1, "{tool:?} {m:?}: {off} off");
            }
        }
    }

    /// The picture leaning back, wider at the bottom, from (70, 35) to (175, 120) on the canvas.
    pub(crate) fn leaning() -> Affine {
        let quad = [(-30.0, -40.0), (30.0, -40.0), (75.0, 45.0), (-70.0, 40.0)];
        Affine::rect_to_quad((-60.0, -45.0, 120.0, 90.0), quad).expect("a perspective")
    }

    /// [`symbol`] with 9-slice guides, 20 from each side of the picture.
    pub(crate) fn sliced(m: Affine) -> (DocState, u32) {
        let (mut d, id) = symbol(m);
        for s in Arc::make_mut(&mut d.doc.symbols) {
            s.nine = Some((-40.0, 40.0, -25.0, 25.0));
        }
        refresh_instances(&mut d.doc, id);
        (d, id)
    }

    /// Instances a round tip isn't round in: distorted, unevenly scaled, or sliced.
    fn uneven() -> Vec<(&'static str, (DocState, u32))> {
        let wide = Affine { a: 0.9, d: 0.4, ..Affine::IDENTITY };
        let slanted = Affine { a: 0.6, c: 0.5, d: 0.7, ..Affine::IDENTITY };
        let large = Affine { a: 1.45, d: 1.3, ..Affine::IDENTITY };
        let quarter = Affine { a: 0.0, b: 1.2, c: -1.6, d: 0.0, ..Affine::IDENTITY };
        let turned = Affine { a: 0.9, b: 0.4, c: -0.4, d: 0.9, ..Affine::IDENTITY };
        vec![
            ("leaning", symbol(leaning())),
            ("wide", symbol(wide)),
            ("slanted", symbol(slanted)),
            ("sliced, large", sliced(large)),
            ("sliced, small", sliced(scaled(0.7))),
            ("sliced, wide", sliced(Affine { a: 1.5, d: 0.7, ..Affine::IDENTITY })),
            ("sliced, on its side", sliced(quarter)),
            ("sliced, turned", sliced(turned)),
            ("sliced, slanted", sliced(Affine { a: 0.8, c: 0.5, d: 0.9, ..Affine::IDENTITY })),
            ("sliced, leaning", sliced(leaning())),
        ]
    }

    #[test]
    fn on_a_distorted_symbol_it_looks_as_it_will_too() {
        let mut crisp = options();
        crisp.paint.pencil_anti_alias = false;
        let mut faint = options();
        faint.paint.blend = BlendMode::Multiply;
        faint.paint.opacity = 60;
        faint.paint.eraser_opacity = 60;
        let mut keep = options();
        keep.paint.preserve_transparency = true;
        let steps = [
            (PaintTool::Brush, options()),
            (PaintTool::Brush, faint.clone()),
            (PaintTool::Brush, keep),
            (PaintTool::Eraser, options()),
            (PaintTool::Eraser, faint),
            (PaintTool::Pencil, options()),
            (PaintTool::Pencil, crisp),
        ];
        for (m, (start, id)) in uneven() {
            for mx in [false, true] {
                for (tool, o) in &steps {
                    // (Released, Classic shows it as Fireworks CS does: tested below.)
                    if mx && m.starts_with("sliced") {
                        continue;
                    }
                    let mut d = start.clone();
                    d.doc.mx_perspective = mx;
                    let before = d.doc.render(0);
                    assert!(d.begin_paint(*tool, 95.5, 72.5, o));
                    for p in [(100.5, 74.5), (105.5, 78.5), (112.5, 90.5)] {
                        d.extend_paint(p.0, p.1, false);
                        d.flush_paint();
                    }
                    let live = d.doc.render(0);
                    d.end_paint();
                    assert!(!retouch(&d, id).is_empty(), "{tool:?} {m:?}");
                    let after = d.doc.render(0);
                    let off = worst(&live, &after);
                    assert!(off <= 1, "{tool:?} MX {mx} {m:?}: {off} off");
                    assert!(worst(&before, &after) > 40, "{tool:?} {m:?} shows");
                    // Away from the stroke nothing moved.
                    for p in [(80, 70), (90, 100), (125, 90)] {
                        assert_eq!(before.get(p.0, p.1), after.get(p.0, p.1), "{tool:?} MX {mx} {m:?} at {p:?}");
                    }
                    d.undo();
                    assert_eq!(worst(&before, &d.doc.render(0)), 0);
                }
            }
        }
    }

    #[test]
    fn sliced_with_nearest_neighbor_it_looks_as_it_will_too() {
        for m in [leaning(), Affine { a: 1.45, d: 0.7, ..Affine::IDENTITY }] {
            let (mut d, _) = sliced(m);
            d.doc.interpolation = Resample::NearestNeighbor;
            assert!(d.begin_paint(PaintTool::Brush, 60.5, 60.5, &options()));
            d.extend_paint(140.5, 60.5, true);
            d.extend_paint(140.5, 95.5, false);
            d.flush_paint();
            let live = d.doc.render(0);
            d.end_paint();
            let off = worst(&live, &d.doc.render(0));
            assert!(off <= 1, "{m:?}: {off} off");
        }
    }

    #[test]
    fn a_tip_is_round_wherever_a_distorted_symbol_is_painted() {
        // (A color the art hasn't.)
        let mut o = options();
        (o.stroke, o.stroke_size) = (Some(Rgba::new(255, 0, 255, 255)), 16);
        for (m, (start, _)) in uneven() {
            for (x, y) in [(100.5, 45.5), (95.5, 75.5), (110.5, 105.5), (20.5, 80.5)] {
                let mut d = start.clone();
                let before = d.doc.render(0);
                stroke(&mut d, PaintTool::Brush, &[(x, y)], &o);
                let shown = d.doc.render(0);
                // (One dab doesn't cover fully: at least half as far off as its middle.)
                let far = |u: i64, v: i64| {
                    let on_white = |d: &RgbaImage| {
                        let p = d.get(u, v).unwrap_or(Rgba::TRANSPARENT);
                        let a = i32::from(p.a);
                        [p.r, p.g, p.b].map(|c| (i32::from(c) * a + 255 * (255 - a)) / 255)
                    };
                    let (p, q) = (on_white(&before), on_white(&shown));
                    p.iter().zip(q).map(|(p, q)| (p - q).abs()).max().unwrap_or(0)
                };
                let most = far(x as i64, y as i64);
                assert!(most > 60, "{m:?}: {most}");
                let (mut n, mut b) = (0, (999, 999, 0, 0));
                for v in 0..160 {
                    for u in 0..200 {
                        if far(u, v) * 2 > most {
                            n += 1;
                            b = (b.0.min(u), b.1.min(v), b.2.max(u + 1), b.3.max(v + 1));
                        }
                    }
                }
                let (w, h) = (b.2 - b.0, b.3 - b.1);
                assert!((14..=18).contains(&w) && (14..=18).contains(&h), "{w} x {h} at {x}, {y} on {m:?}");
                assert!((140..=235).contains(&n), "{n} pixels at {x}, {y} on {m:?}");
                let middle = (f64::from((b.0 + b.2) as i32) / 2.0, f64::from((b.1 + b.3) as i32) / 2.0);
                assert!((middle.0 - x).abs() <= 1.5 && (middle.1 - y).abs() <= 1.5, "{middle:?} for {x}, {y}");
            }
        }
    }

    #[test]
    fn the_stamp_copies_what_is_seen_on_a_distorted_symbol() {
        for (m, (start, _)) in uneven() {
            for everything in [false, true] {
                let mut d = start.clone();
                let before = d.doc.render(0);
                let mut o = options();
                (o.paint.stamp_size, o.paint.stamp_edge) = (14, 0);
                o.paint.stamp_entire_document = everything;
                let mut s = StampSource::default();
                d.pick_stamp_source(&mut s, 88.5, 70.5);
                assert!(d.begin_stamp(&mut s, 108.5, 78.5, &o));
                d.extend_paint(110.5, 79.5, false);
                d.end_paint();
                let after = d.doc.render(0);
                for (dx, dy) in [(0, 0), (2, -2), (-2, 3)] {
                    let (a, b) = (before.get(88 + dx, 70 + dy), after.get(108 + dx, 78 + dy));
                    let (a, b) = (a.expect("a pixel"), b.expect("a pixel"));
                    let off = [a.r.abs_diff(b.r), a.g.abs_diff(b.g), a.a.abs_diff(b.a)].into_iter().max();
                    assert!(off <= Some(6), "entire document {everything} {m:?}: {a:?} {b:?}");
                }
            }
        }
    }

    /// How far two pictures are apart at the points of `area` (left, top, right, bottom).
    fn apart_in(a: &RgbaImage, b: &RgbaImage, area: Area, by: (i64, i64)) -> u8 {
        let mut most = 0;
        for y in area.1..area.3 {
            for x in area.0..area.2 {
                let (Some(p), Some(q)) = (a.get(x, y), b.get(x + by.0, y + by.1)) else { continue };
                let far = [p.r.abs_diff(q.r), p.g.abs_diff(q.g), p.b.abs_diff(q.b), p.a.abs_diff(q.a)];
                most = most.max(far.into_iter().max().unwrap_or(0));
            }
        }
        most
    }

    #[test]
    fn sliced_the_corners_stay_as_they_are() {
        let flat = flat().doc.render(0);
        for mx in [false, true] {
            // 174 x 117 about (100, 75).
            let (mut d, _) = sliced(Affine { a: 1.45, d: 1.3, ..Affine::IDENTITY });
            d.doc.mx_perspective = mx;
            let shown = d.doc.render(0);
            let (x, y, w, h) = shown.content_rect().map(|(x, y, w, h)| (i64::from(x), i64::from(y), i64::from(w), i64::from(h))).expect("a picture");
            assert_eq!((w, h), (174, 117));
            for (cx, cy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let own = (40 + cx * 100, 30 + cy * 70);
                let by = (x + cx * (w - 20) - own.0, y + cy * (h - 20) - own.1);
                let off = apart_in(&flat, &shown, (own.0, own.1, own.0 + 20, own.1 + 20), by);
                assert_eq!(off, 0, "corner {cx}, {cy}, MX {mx}");
            }
        }
    }

    #[test]
    fn sliced_at_full_size_it_paints_as_unsliced() {
        let ((mut a, _), (mut b, _)) = (symbol(Affine::IDENTITY), sliced(Affine::IDENTITY));
        for d in [&mut a, &mut b] {
            stroke(d, PaintTool::Brush, &LINE, &options());
            stroke(d, PaintTool::Eraser, &[(45.5, 90.5), (80.5, 35.5)], &options());
        }
        assert_eq!(worst(&a.doc.render(0), &b.doc.render(0)), 0);
    }

    #[test]
    fn painting_past_a_sliced_symbols_edge_moves_nothing() {
        for (name, m) in [
            ("large", Affine { a: 1.3, d: 1.2, ..Affine::IDENTITY }),
            ("small", scaled(0.6)),
            ("turned", Affine { a: 0.7, b: 0.4, c: -0.4, d: 0.7, ..Affine::IDENTITY }),
            ("leaning", leaning()),
        ] {
            let (mut d, id) = sliced(m);
            let bounds = |d: &DocState| d.element(d.selection[0]).and_then(Element::bounds);
            let (before, own) = (d.doc.render(0), bounds(&d));
            stroke(&mut d, PaintTool::Brush, &[(8.5, 12.5), (190.5, 12.5), (190.5, 150.5)], &options());
            let b = retouch(&d, id).paint_bitmap().expect("paint");
            assert!(b.y < -45 && b.x + i64::from(b.image.width()) > 60, "{name}: outside the art");
            let after = d.doc.render(0);
            for (x, y) in [(12, 12), (100, 12), (190, 12), (190, 80), (190, 148)] {
                assert!(after.get(x, y).is_some_and(|p| p.r > 200 && p.g < 60 && p.a > 190), "{name}: painted at {x}, {y}");
            }
            // (A turned picture's edges get softer when it no longer ends there.)
            let inside = |x: i64, y: i64| [(-2, -2), (2, -2), (2, 2), (-2, 2)].iter().all(|p| before.get(x + p.0, y + p.1).is_some_and(|p| p.a > 0));
            for (x, y) in (24..160).flat_map(|y| (0..180).map(move |x| (x, y))).filter(|(x, y)| inside(*x, *y)) {
                let off = apart_in(&before, &after, (x, y, x + 1, y + 1), (0, 0));
                assert!(off <= 1, "{name}: {off} off at {x}, {y}");
            }
            assert_eq!(own, bounds(&d), "{name}: the outline");
        }
    }

    /// Classic: drawn as in Pixel correct, and from the release on as Fireworks CS6 draws the file,
    /// which slices the art and the paint each for itself.
    #[test]
    fn in_classic_a_stroke_ends_as_fireworks_cs_shows_it() {
        let red = |d: &RgbaImage| {
            let on = |x: i64, y: i64| d.get(x, y).is_some_and(|p| p.r > 200 && p.g < 60 && p.b < 60 && p.a > 200);
            let at: Vec<_> = (0..160).flat_map(|y| (0..200).map(move |x| (x, y))).filter(|p| on(p.0, p.1)).collect();
            let ends = |v: Vec<i64>| (v.iter().min().copied().unwrap_or(-1), v.iter().max().copied().unwrap_or(-1));
            (ends(at.iter().map(|p| p.0).collect()), ends(at.iter().map(|p| p.1).collect()))
        };
        // 174 x 117 about (100, 75), its corners 20 wide and high.
        let m = Affine { a: 1.45, d: 1.3, ..Affine::IDENTITY };
        let run = |classic: bool, points: &[(f64, f64)]| {
            let (mut d, _) = sliced(m);
            d.set_mx_perspective(classic);
            assert!(d.begin_paint(PaintTool::Brush, points[0].0, points[0].1, &options()));
            for p in &points[1..] {
                d.extend_paint(p.0, p.1, false);
                d.flush_paint();
            }
            let live = d.doc.render(0);
            d.end_paint();
            let done = d.doc.render(0);
            // The render cache agrees.
            assert!(d.doc.render_cached(0, &mut firecraft_doc::RenderCache::new()) == done);
            (d, live, done)
        };
        // In a corner it stays; in the middle it goes where the whole symbol's scale puts it; past the
        // edge its outer end does.
        let cases = [((18.5, 22.5), (24.5, 22.5), 0), ((60.5, 75.5), (75.5, 75.5), 5), ((176.5, 75.5), (194.5, 75.5), 4)];
        for (from, to, right) in cases {
            let ((c, live, done), (p, same, still)) = (run(true, &[from, to]), run(false, &[from, to]));
            assert_eq!(red(&live), red(&same), "{from:?}: while drawing");
            assert!(worst(&same, &still) <= 24, "{from:?}: Pixel correct, after");
            let moved = (red(&done).0.1 - red(&live).0.1).abs();
            assert!((moved - right).abs() <= 2, "{from:?}: {:?} {:?}", red(&live), red(&done));
            // The outline is the art's, and the paint the same, in both.
            let bounds = |d: &DocState| d.element(d.selection[0]).and_then(Element::bounds);
            assert_eq!(bounds(&c), bounds(&p));
            assert!(c.doc.symbols[0].retouch == p.doc.symbols[0].retouch);
        }
    }

    /// Classic: a press moves nothing, whatever was painted before; only the stroke itself is drawn as in
    /// Pixel correct. A stroke that is paused and goes on keeps its first part where it is.
    #[test]
    fn in_classic_a_stroke_leaves_the_rest_as_it_is_shown() {
        for m in [Affine { a: 1.437, d: 1.281, e: 0.4, f: 0.7, ..Affine::IDENTITY }, leaning(), scaled(0.7)] {
            let (mut d, _) = sliced(m);
            d.set_mx_perspective(true);
            // Paint and an erased spot that Classic shows elsewhere than they were drawn.
            stroke(&mut d, PaintTool::Brush, &[(70.5, 60.5), (90.5, 60.5)], &options());
            stroke(&mut d, PaintTool::Eraser, &[(80.5, 85.5), (95.5, 85.5)], &options());
            let rest = d.doc.render(0);
            let elsewhere = |a: &RgbaImage, from: i64| {
                let mut most = 0;
                for (x, y) in (0..160).flat_map(|y| (0..200).map(move |x| (x, y))).filter(|(x, y)| *x < from || *y < 64 || *y > 88) {
                    let (p, q) = (a.get(x, y).expect("a pixel"), rest.get(x, y).expect("a pixel"));
                    most = most.max([p.r.abs_diff(q.r), p.g.abs_diff(q.g), p.b.abs_diff(q.b), p.a.abs_diff(q.a)].into_iter().max().unwrap_or(0));
                }
                most
            };
            assert!(d.begin_paint(PaintTool::Brush, 108.5, 76.5, &options()));
            d.extend_paint(118.5, 76.5, false);
            d.flush_paint();
            let live = d.doc.render(0);
            assert_eq!(elsewhere(&live, 98), 0, "{m:?}");
            let on = |i: &RgbaImage, x: i64| i.get(x, 76).is_some_and(|p| p.r > 200 && p.g < 60 && p.a > 200);
            assert!(on(&live, 112), "{m:?}");
            // Going on in another color starts another part.
            d.pause_stroke();
            let green = ToolOptions { stroke: Some(Rgba::new(0, 200, 0, 255)), ..options() };
            d.resume_stroke(108.5, 82.5, &green);
            d.flush_paint();
            let live = d.doc.render(0);
            assert!(on(&live, 112) && elsewhere(&live, 98) == 0, "{m:?}: gone on");
            d.end_paint();
            d.undo();
            assert_eq!(worst(&d.doc.render(0), &rest), 0);
        }
    }

    /// Fireworks CS slices only a lone path's mask: over a bitmap what is erased is scaled plainly.
    #[test]
    fn erased_in_classic_it_shows_as_in_fireworks_cs() {
        let (mut d, _) = sliced(Affine { a: 1.45, d: 1.3, ..Affine::IDENTITY });
        d.set_mx_perspective(true);
        let mut o = options();
        o.paint.eraser_size = 12;
        let clear = |i: &RgbaImage, x: i64, y: i64| i.get(x, y).is_some_and(|p| p.a < 8);
        // 13 from the left edge and 24 from the top: so in the symbol, whose scale makes it 19 and 31.
        assert!(d.begin_paint(PaintTool::Eraser, 26.5, 40.5, &o));
        d.extend_paint(26.5, 41.5, false);
        d.flush_paint();
        let live = d.doc.render(0);
        assert!(clear(&live, 26, 41) && !clear(&live, 35, 47));
        d.end_paint();
        let done = d.doc.render(0);
        assert!(clear(&done, 32, 48) && !clear(&done, 23, 41));
    }

    #[test]
    fn a_crisp_pencil_line_stays_straight_through_the_slices() {
        let (mut d, _) = sliced(Affine { a: 1.5, d: 1.5, ..Affine::IDENTITY });
        let mut o = options();
        o.stroke = Some(Rgba::new(255, 0, 255, 255));
        o.paint.pencil_anti_alias = false;
        // Two points only, through corner, middle and corner.
        assert!(d.begin_paint(PaintTool::Pencil, 14.5, 14.5, &o));
        d.extend_paint(186.5, 136.5, false);
        d.end_paint();
        let shown = d.doc.render(0);
        for x in [20, 40, 60, 100, 140, 160, 180] {
            let y = 14 + (x - 14) * 122 / 172;
            let near = (y - 2..=y + 2).any(|y| shown.get(x, y).is_some_and(|p| p.r > 150 && p.g < 130 && p.b > 150));
            assert!(near, "at {x}, {y}");
        }
    }

    #[test]
    fn a_resized_sliced_symbol_keeps_its_painted_corners() {
        let (mut d, id) = sliced(Affine { a: 1.3, d: 1.2, ..Affine::IDENTITY });
        let left = |d: &DocState| d.doc.render(0).content_rect().map(|r| (i64::from(r.0), i64::from(r.1))).expect("a picture");
        let (x, y) = left(&d);
        stroke(&mut d, PaintTool::Brush, &[(x as f64 + 8.5, y as f64 + 8.5), (x as f64 + 10.5, y as f64 + 8.5)], &options());
        let (one, at) = (d.doc.render(0), (x, y));
        let r = d.selection[0];
        if let Some(ElementKind::Instance { matrix, .. }) = d.element_mut(r).map(|e| &mut e.kind) {
            (matrix.a, matrix.d) = (0.8, 1.5);
        }
        refresh_instances(&mut d.doc, id);
        let (x, y) = left(&d);
        let off = apart_in(&one, &d.doc.render(0), (at.0, at.1, at.0 + 20, at.1 + 20), (x - at.0, y - at.1));
        assert_eq!(off, 0);
    }

    #[test]
    fn a_sliced_instance_broken_apart_looks_the_same() {
        for m in [Affine { a: 1.4, d: 0.8, ..Affine::IDENTITY }, Affine { a: 0.9, b: 0.4, c: -0.4, d: 0.9, ..Affine::IDENTITY }] {
            let (mut d, _) = sliced(m);
            stroke(&mut d, PaintTool::Brush, &LINE, &options());
            stroke(&mut d, PaintTool::Eraser, &[(60.5, 100.5), (120.5, 45.5)], &options());
            let shown = d.doc.render(0);
            d.break_apart();
            // (Along the edge of what is erased art and mask are resampled each by itself.)
            let after = d.doc.render(0);
            let n = shown.pixels().iter().zip(after.pixels()).filter(|(a, b)| a.a.abs_diff(b.a) > 40).count();
            assert!(n < 40, "{n} pixels differ, {m:?}");
        }
    }

    #[test]
    fn guides_come_and_go_on_a_painted_symbol() {
        let (mut d, id) = symbol(Affine::IDENTITY);
        stroke(&mut d, PaintTool::Brush, &[(8.5, 12.5), (190.5, 12.5)], &options());
        let shown = d.doc.render(0);
        d.set_symbol_nine(id, true);
        // A third of the art, not of what is painted too.
        assert_eq!(d.doc.symbols[0].nine, Some((-20.0, 20.0, -15.0, 15.0)));
        assert_eq!(d.element(d.selection[0]).and_then(Element::bounds), Some((40.0, 30.0, 120.0, 90.0)));
        assert_eq!(worst(&shown, &d.doc.render(0)), 0);
        d.set_symbol_kind(id, SymbolKind::Graphic);
        d.undo();
        d.undo();
        assert_eq!(d.doc.symbols[0].nine, None);
        assert_eq!(worst(&shown, &d.doc.render(0)), 0);
        // Right from Convert to Symbol.
        let mut d = flat();
        d.convert_to_symbol_with("S", SymbolKind::Bitmap, true).expect("a symbol");
        assert!(d.doc.symbols[0].nine.is_some() && d.paints_on_symbol(d.selection[0]));
    }

    #[test]
    fn a_stroke_goes_on_with_another_tip_on_a_distorted_symbol() {
        for tool in [PaintTool::Brush, PaintTool::Eraser] {
            let (mut d, id) = symbol(leaning());
            let mut o = options();
            o.paint.eraser_size = 5;
            assert!(d.begin_paint(tool, 85.5, 72.5, &o));
            d.extend_paint(95.5, 72.5, false);
            d.pause_stroke();
            (o.stroke_size, o.paint.eraser_size, o.paint.opacity) = (12, 12, 50);
            d.resume_stroke(100.5, 95.5, &o);
            d.extend_paint(115.5, 95.5, false);
            d.flush_paint();
            let live = d.doc.render(0);
            d.end_paint();
            let off = worst(&live, &d.doc.render(0));
            assert!(off <= 1, "{tool:?}: {off} off");
            d.undo();
            assert!(retouch(&d, id).is_empty(), "{tool:?}: one step");
        }
    }

    #[test]
    fn strokes_past_the_horizon_draw_nothing_there() {
        // The horizon is on the canvas, just over the picture's upper edge.
        let quad = [(-12.0, -30.0), (12.0, -30.0), (90.0, 40.0), (-90.0, 40.0)];
        let steep = Affine::rect_to_quad((-60.0, -45.0, 120.0, 90.0), quad).expect("a perspective");
        for tool in [PaintTool::Brush, PaintTool::Eraser, PaintTool::Pencil] {
            for alias in [false, true] {
                let (mut d, _) = symbol(steep);
                let before = d.doc.render(0);
                let mut o = options();
                o.paint.pencil_anti_alias = alias;
                stroke(&mut d, tool, &[(100.5, 80.5), (100.5, 30.5), (100.5, 3.5), (150.5, 3.5)], &o);
                let after = d.doc.render(0);
                assert!(worst(&before, &after) > 40, "{tool:?}");
                for p in [(70, 90), (130, 90), (100, 110), (150, 3), (40, 5)] {
                    assert_eq!(before.get(p.0, p.1), after.get(p.0, p.1), "{tool:?} at {p:?}");
                }
            }
        }
    }

    #[test]
    fn a_turned_symbol_is_painted_under_the_pointer() {
        let turn = Affine { a: 0.0, b: 0.5, c: -0.5, d: 0.0, ..Affine::IDENTITY };
        let (mut d, _) = symbol(turn);
        stroke(&mut d, PaintTool::Brush, &[(95.5, 60.5), (95.5, 90.5)], &options());
        let shown = d.doc.render(0);
        for y in [62, 75, 88] {
            assert!(shown.get(95, y).is_some_and(|p| p.r > 200 && p.g < 60), "at {y}");
        }
        assert!(shown.get(105, 75).is_some_and(|p| p.r < 200 || p.g > 60));
    }

    #[test]
    fn painting_past_the_edge_moves_nothing() {
        let (mut d, id) = symbol(scaled(0.37));
        let before = d.doc.render(0);
        stroke(&mut d, PaintTool::Brush, &[(20.5, 20.5), (30.5, 24.5)], &options());
        let b = retouch(&d, id).paint_bitmap().expect("paint");
        assert!(b.x < -60, "outside the art");
        let after = d.doc.render(0);
        // Inside the art, away from its edges.
        for (x, y) in [(90, 70), (100, 75), (112, 85)] {
            assert_eq!(before.get(x, y), after.get(x, y));
        }
        // The pointer finds it by what is painted too.
        assert!(d.hit_test(25.5, 22.5).is_some());
    }

    /// A symbol with a small text over a box, six times as large on the canvas, or in perspective
    /// (then without the text).
    fn small_vectors(perspective: bool) -> (DocState, u32) {
        use firecraft_doc::{BezierPoint, Contour, Path};
        let mut d = DocState::new(Document::new(600, 400, 72.0, None));
        let points = [(270.0, 185.0), (331.0, 189.0), (326.0, 217.0), (274.0, 214.0)].map(|(x, y)| BezierPoint::corner(x, y));
        let path = Path {
            contours: vec![Contour { points: points.to_vec(), closed: true }],
            fill: Some(crate::fills::solid_fill(Rgba::new(250, 220, 90, 255))),
            ..Path::default()
        };
        d.add_element(Element::new(ElementKind::Path(path)), "Add");
        if !perspective {
            let o = ToolOptions::default();
            let mut t = crate::text::new_text((274.0, 190.0, 275.0, 210.0), true, &o);
            crate::text::insert(&mut t, 0, "Hamogi", None);
            crate::text::refresh(&mut t);
            d.add_element(Element::new(ElementKind::Text(t)), "Add");
        }
        d.selection = (0..d.doc.layers[0].elements(0).len()).map(|i| ElementRef::new(0, i)).collect();
        let id = d.convert_to_symbol("S", SymbolKind::Graphic).expect("a symbol");
        let (r, m) = (d.selection[0], if perspective {
            let quad = [(-150.0, -100.0), (150.0, -120.0), (220.0, 130.0), (-200.0, 110.0)];
            Affine::rect_to_quad((-32.0, -17.0, 64.0, 34.0), quad).expect("a perspective")
        } else {
            scaled(6.0)
        });
        if let Some(ElementKind::Instance { matrix, .. }) = d.element_mut(r).map(|e| &mut e.kind) {
            (matrix.e, matrix.f) = (matrix.e.round(), matrix.f.round());
            *matrix = matrix.then(&m);
        }
        refresh_instances(&mut d.doc, id);
        (d, id)
    }

    #[test]
    fn text_and_paths_stay_sharp_in_a_painted_symbol_of_another_type() {
        for perspective in [false, true] {
            let (mut d, id) = small_vectors(perspective);
            let r = d.selection[0];
            let clean = d.doc.render(0);
            d.set_symbol_kind(id, SymbolKind::Bitmap);
            let mut o = options();
            (o.stroke_size, o.paint.eraser_size) = (40, 40);
            stroke(&mut d, PaintTool::Brush, &[(200.5, 200.5), (260.5, 200.5)], &o);
            d.selection = vec![r];
            stroke(&mut d, PaintTool::Eraser, &[(380.5, 200.5), (420.5, 200.5)], &o);
            let soft = d.doc.render(0);
            d.set_symbol_kind(id, SymbolKind::Graphic);
            let sharp = d.doc.render(0);
            // Away from the strokes (y 170 to 230) nothing tells that it was painted on.
            let (mut far, mut far_soft) = (0, 0);
            for y in (0..160).chain(240..400) {
                for x in 0..600 {
                    let off = |i: &RgbaImage| seen_off(&i.get(x, y).expect("a pixel"), &clean.get(x, y).expect("a pixel"));
                    (far, far_soft) = (far.max(off(&sharp)), far_soft.max(off(&soft)));
                }
            }
            // (In perspective the outline is averaged from another size.)
            // A Bitmap symbol shows it so too, but in perspective.
            let (most, soft_ok) = if perspective { (48, far_soft > 120) } else { (0, far_soft == 0) };
            assert!(far <= most && soft_ok, "perspective {perspective}: {far}, a Bitmap symbol {far_soft}");
            // The paint and the erased area are there, at the same places.
            let (paint, gone) = (sharp.get(220, 200).expect("paint"), sharp.get(400, 200).expect("erased"));
            assert!(paint.r > 200 && paint.g < 60 && gone.a == 0, "{paint:?} {gone:?}");
        }
    }

    /// A symbol of the letters "HHHH" alone on a transparent canvas, at `scale`; the canvas box of a
    /// band across their middle.
    fn letters(scale: f64) -> (DocState, u32, Area) {
        let mut d = DocState::new(Document::new(900, 400, 72.0, None));
        let mut t = crate::text::new_text((400.0, 185.0, 401.0, 215.0), true, &ToolOptions::default());
        crate::text::insert(&mut t, 0, "HHHH", None);
        for r in &mut t.runs {
            r.size = 40.0;
        }
        crate::text::refresh(&mut t);
        d.add_element(Element::new(ElementKind::Text(t)), "Add");
        d.selection = vec![ElementRef::new(0, 0)];
        let id = d.convert_to_symbol("S", SymbolKind::Bitmap).expect("a symbol");
        let r = d.selection[0];
        if let Some(ElementKind::Instance { matrix, .. }) = d.element_mut(r).map(|e| &mut e.kind) {
            *matrix = Affine { a: scale, d: scale, e: 450.0, f: 200.0, ..Affine::IDENTITY };
        }
        refresh_instances(&mut d.doc, id);
        let (x, y, w, h) = d.doc.render(0).content_rect().map(|(x, y, w, h)| (i64::from(x), i64::from(y), i64::from(w), i64::from(h))).expect("letters");
        (d, id, (x, y + h * 3 / 10, x + w, y + h * 7 / 10))
    }

    /// (The eraser used to mark only the letters' own pixels as erased, and letters drawn at another
    /// size left their outlines.)
    #[test]
    fn erased_letters_leave_no_outlines_at_another_size() {
        for scale in [0.35, 1.0, 5.0] {
            for how in ["Eraser", "Erase mode", "marquee", "Magic Wand"] {
                let (mut d, id, (l, t, r, b)) = letters(scale);
                let r0 = d.selection[0];
                let mut o = options();
                let middle = (t + b) as f64 / 2.0;
                let ends = [(l as f64 - 20.0, middle), (r as f64 + 20.0, middle)];
                (o.paint.eraser_size, o.stroke_size) = ((b - t) as _, (b - t) as _);
                match how {
                    "Eraser" => stroke(&mut d, PaintTool::Eraser, &ends, &o),
                    "Erase mode" => {
                        o.paint.blend = firecraft_raster::BlendMode::Erase;
                        stroke(&mut d, PaintTool::Brush, &ends, &o);
                    }
                    "marquee" => {
                        d.marquee((l as f64 - 9.0, t as f64, r as f64 + 9.0, b as f64), false, &o, firecraft_raster::mask::Combine::Replace);
                        d.delete();
                    }
                    _ => {
                        // The whole first letter, by its left stem.
                        d.magic_wand(l as f64 + (3.0 * scale).max(1.0), middle, &o, firecraft_raster::mask::Combine::Replace);
                        d.delete();
                    }
                }
                assert!(retouch(&d, id).erased.is_some(), "{how} at {scale}");
                d.selection = vec![r0];
                let soft = d.doc.render(0);
                d.set_symbol_kind(id, SymbolKind::Graphic);
                let shown = d.doc.render(0);
                // Well inside the stroke, where as one picture nothing is left either (the Magic Wand
                // leaves the letter's soft edge).
                let inset = ((b - t) / 4).max(1);
                let bare = |x: i64, y: i64| {
                    (y - 1..=y + 1).all(|y| (x - 1..=x + 1).all(|x| soft.get(x, y).is_none_or(|p| p.a <= 6)))
                };
                let inside = (t + inset..b - inset).flat_map(|y| (l - 5..r + 5).map(move |x| (x, y)));
                let bare: Vec<_> = inside.filter(|&(x, y)| bare(x, y)).collect();
                assert!(bare.len() as i64 > (r - l) * (b - t - 2 * inset) / 6, "{how} at {scale}: {}", bare.len());
                let most = bare.iter().filter_map(|&(x, y)| shown.get(x, y)).map(|p| p.a).max();
                // (The Magic Wand takes the soft edges only partly.)
                assert!(most <= Some(if how == "Magic Wand" { 40 } else { 0 }), "{how} at {scale}: {most:?}");
            }
        }
    }

    #[test]
    fn a_bitmap_symbol_shows_its_text_as_another_type_does() {
        for scale in [0.35, 1.0, 5.0] {
            let (mut d, id, (l, t, r, b)) = letters(scale);
            let target = d.selection[0];
            let clean = d.doc.render(0);
            let middle = (t + b) as f64 / 2.0;
            let mut o = options();
            o.stroke_size = 8;
            // During a stroke, the letters away from it stay as they are.
            assert!(d.begin_paint(PaintTool::Brush, l as f64 + 5.0, middle, &o));
            d.extend_paint((l + r) as f64 / 2.0, middle, false);
            d.flush_paint();
            let during = d.doc.render(0);
            let apart = |a: &RgbaImage, b: &RgbaImage| {
                let far = |i: usize| (i as i64 / 900 - middle as i64).abs() > 6 + (3.0 * scale) as i64;
                a.pixels().iter().zip(b.pixels()).enumerate().filter(|(i, _)| far(*i)).map(|(_, (a, b))| seen_off(a, b)).max()
            };
            assert_eq!(apart(&during, &clean), Some(0), "during, at {scale}");
            d.end_paint();
            let bitmap = d.doc.render(0);
            assert_eq!(apart(&bitmap, &clean), Some(0), "after, at {scale}");
            d.selection = vec![target];
            d.set_symbol_kind(id, SymbolKind::Graphic);
            let off = d.doc.render(0).pixels().iter().zip(bitmap.pixels()).map(|(a, b)| seen_off(a, b)).max();
            assert!(off <= Some(1), "the other type at {scale}: {off:?}");
        }
    }

    #[test]
    fn sliced_in_another_type_only_what_was_painted_changes() {
        for (scale, classic) in [(1.6, false), (0.8, false), (1.6, true)] {
            let (mut d, id) = sliced(Affine { a: scale, d: 1.3, ..Affine::IDENTITY });
            d.set_mx_perspective(classic);
            d.set_symbol_kind(id, SymbolKind::Graphic);
            let clean = d.doc.render(0);
            d.set_mx_perspective(false);
            d.set_symbol_kind(id, SymbolKind::Bitmap);
            stroke(&mut d, PaintTool::Brush, &[(70.5, 60.5), (90.5, 60.5)], &options());
            stroke(&mut d, PaintTool::Eraser, &[(105.5, 60.5), (120.5, 60.5)], &options());
            d.set_mx_perspective(classic);
            d.set_symbol_kind(id, SymbolKind::Graphic);
            let now = d.doc.render(0);
            let far = |i: usize| !(30..95).contains(&(i / 200));
            let all = now.pixels().iter().zip(clean.pixels()).enumerate();
            assert_eq!(all.filter(|(i, _)| far(*i)).map(|(_, (a, b))| seen_off(a, b)).max(), Some(0), "{scale} {classic}");
            assert!(now.get(80, 60).is_some_and(|p| p.r > 200 && p.g < 60), "{scale} {classic}: the paint");
            assert!(classic || now.get(112, 60).is_some_and(|p| p.a < 30), "{scale}: the erased area");
        }
    }

    #[test]
    fn the_pencil_draws_a_line_one_symbol_pixel_wide_at_any_size() {
        for m in [scaled(0.25), scaled(0.5), scaled(1.0), scaled(3.0), leaning(), Affine { a: 0.4, d: 1.3, ..Affine::IDENTITY }] {
            for alias in [false, true] {
                let (mut d, id) = symbol(m);
                let mut o = options();
                o.paint.pencil_anti_alias = alias;
                // Two points of a row in the symbol, where the canvas has them.
                let route = d.element(d.selection[0]).and_then(|e| e.route(&d.symbol_ctx())).expect("a route");
                let ends = [route.apply(-20.5, 3.5), route.apply(20.5, 3.5)];
                stroke(&mut d, PaintTool::Pencil, &ends, &o);
                let paint = retouch(&d, id).paint.as_ref().and_then(Element::bounds).expect("paint");
                assert_eq!((paint.1, paint.3), (3.0, 1.0), "{m:?}, anti-aliased {alias}: one row");
                assert!((41.0..=43.0).contains(&paint.2), "{m:?}, anti-aliased {alias}: {paint:?}");
            }
        }
    }

    /// (A drag was judged by the one picture, drawn quickly, and then drew the objects slowly.)
    #[test]
    fn a_transform_is_timed_by_the_sharp_look_it_will_have() {
        let (mut d, id, _) = letters(1.0);
        let r = d.selection[0];
        let mut e = d.element(r).cloned().expect("the instance");
        assert!(!e.shows_sharp_art(&d.symbol_ctx()), "one picture at its own size");
        d.turn_a_little(&mut e);
        assert!(e.shows_sharp_art(&d.symbol_ctx()));
        d.set_symbol_kind(id, SymbolKind::Graphic);
        let other = d.element(r).cloned().expect("the instance");
        let mut turned = other.clone();
        d.turn_a_little(&mut turned);
        assert!(turned == other, "another type stays as it is");
    }

    /// (The edge of the symbol's box used to be smeared over all paint beyond it.)
    #[test]
    fn sliced_in_another_type_paint_past_the_edge_is_as_in_a_bitmap_symbol() {
        for m in [
            Affine { a: 1.2, d: 1.3, ..Affine::IDENTITY },
            Affine { a: 0.8, d: 1.3, ..Affine::IDENTITY },
            Affine { a: 1.2, b: 0.2, c: -0.1, d: 1.2, g: 0.001, h: 0.0005, ..Affine::IDENTITY },
        ] {
            let (mut d, id) = sliced(m);
            let content = d.doc.symbols[0].content_bounds();
            let mut o = options();
            for (x, color) in [(6.5, Rgba::new(220, 30, 20, 255)), (12.5, Rgba::new(20, 160, 30, 255)), (18.5, Rgba::new(30, 60, 220, 255))] {
                o.stroke = Some(color);
                stroke(&mut d, PaintTool::Brush, &[(x, 5.5), (x + 30.0, 140.5)], &o);
            }
            let paint = retouch(&d, id).paint.as_ref().and_then(Element::bounds).expect("paint");
            assert!(paint.0 < content.expect("art").0 - 5.0, "past the edge: {paint:?}");
            let bitmap = d.doc.render(0);
            d.set_symbol_kind(id, SymbolKind::Graphic);
            let other = d.doc.render(0);
            // (Upright, a Bitmap symbol's slices lie on whole pixels, so edges are up to one off.)
            let near = |x: i64, y: i64, p: &Rgba| {
                (y - 1..=y + 1).any(|y| (x - 1..=x + 1).any(|x| other.get(x, y).is_some_and(|q| seen_off(p, &q) < 60)))
            };
            let all = bitmap.pixels().iter().enumerate();
            let n = all.filter(|(i, p)| !near(*i as i64 % 200, *i as i64 / 200, p)).count();
            // (It was about 2000.)
            assert!(n < 100, "{m:?}: {n} pixels differ");
        }
    }

    #[test]
    fn half_erased_paint_shows_no_more_of_the_art() {
        let (mut d, id) = symbol(Affine::IDENTITY);
        stroke(&mut d, PaintTool::Brush, &[(60.5, 50.5), (80.5, 50.5)], &options());
        let mut o = options();
        o.paint.eraser_opacity = 50;
        o.paint.eraser_size = 20;
        stroke(&mut d, PaintTool::Eraser, &[(60.5, 50.5), (80.5, 50.5)], &o);
        let p = d.doc.render(0).get(70, 50).expect("a pixel");
        assert!(p.a.abs_diff(128) <= 1 && p.r > 200 && p.g < 60, "{p:?}");
        // The art itself is whole, whatever is erased.
        assert_eq!(d.doc.symbols[0].layers, symbol(Affine::IDENTITY).0.doc.symbols[0].layers);
        assert!(retouch(&d, id).erased.is_some());
    }

    #[test]
    fn a_symbol_of_another_type_keeps_the_work_but_is_not_painted_on() {
        for m in [scaled(0.5), leaning()] {
            let (mut d, id) = symbol(m);
            stroke(&mut d, PaintTool::Brush, &LINE, &options());
            stroke(&mut d, PaintTool::Eraser, &[(85.5, 90.5), (110.5, 60.5)], &options());
            let r = d.selection[0];
            let (shown, before) = (d.doc.render(0), d.doc.symbols[0].clone());
            for kind in [SymbolKind::Graphic, SymbolKind::Animation, SymbolKind::Button] {
                d.set_symbol_kind(id, kind);
                let sym = &d.doc.symbols[0];
                assert_eq!((sym.kind, sym.layers.len()), (kind, before.layers.len()));
                assert_eq!(sym.layers[0].elements(0), before.layers[0].elements(0), "no mask");
                assert!(sym.retouch == before.retouch);
                // (Object by object: only edges differ a little.)
                let now = d.doc.render(0);
                let all: Vec<i32> = now.pixels().iter().zip(shown.pixels()).map(|(a, b)| seen_off(a, b)).collect();
                assert!(all.iter().all(|d| *d <= 48), "{kind:?} looks the same");
                assert!(all.iter().filter(|d| **d > 8).count() < 250, "{kind:?}: only edges");
                assert!(!d.paints_on_symbol(r) && d.symbol_paint_target(100.5, 75.5).is_none());
                let (editor, _) = d.symbol_document(id).expect("the editor's document");
                assert_eq!(editor.layers.iter().filter(|l| l.is_painting()).count(), 1);
                assert_eq!(editor.frames.len(), if kind == SymbolKind::Button { 4 } else { 1 });
                // A stroke there makes a bitmap of its own.
                stroke(&mut d, PaintTool::Brush, &LINE, &options());
                assert!(d.doc.symbols[0].retouch == before.retouch);
                assert_ne!(d.selection, vec![r]);
                d.undo();
                d.selection = vec![r];
            }
            // A Bitmap symbol again, it goes on where it was (with an instance that has settings of an
            // animation too).
            if let Some(ElementKind::Instance { anim, .. }) = d.element_mut(r).map(|e| &mut e.kind) {
                anim.frames = 4;
            }
            d.set_symbol_kind(id, SymbolKind::Bitmap);
            assert_eq!((d.doc.symbols[0].frames, d.doc.symbols[0].layers[0].cells.len()), (1, 1), "no empty states");
            assert!(d.doc.render(0) == shown && d.paints_on_symbol(r));
            stroke(&mut d, PaintTool::Brush, &[(95.5, 60.5), (105.5, 85.5)], &options());
            assert!(d.doc.symbols[0].retouch != before.retouch);
            for _ in 0..5 {
                d.undo();
            }
            assert_eq!(d.doc.symbols[0].kind, SymbolKind::Bitmap);
            assert_eq!(d.doc.symbols[0].frames, 1);
            assert!(d.doc.render(0) == shown);
        }
    }

    #[test]
    fn properties_are_one_step_and_let_go_of_selected_pixels() {
        let (mut d, id) = symbol(scaled(0.5));
        let steps = d.history.labels().count();
        d.set_symbol_properties(id, " ", SymbolKind::Bitmap, false);
        assert_eq!(d.history.labels().count(), steps, "nothing changed");
        let mut mask = Mask::new(10, 10);
        mask.data_mut().iter_mut().for_each(|v| *v = 255);
        d.pixels = Some(crate::PixelSelection { target: Some(d.selection[0]), x: 95, y: 70, mask });
        d.set_symbol_properties(id, " Logo ", SymbolKind::Button, true);
        assert_eq!(d.history.labels().count(), steps + 1);
        let sym = &d.doc.symbols[0];
        assert_eq!((sym.name.as_str(), sym.kind, sym.frames), ("Logo", SymbolKind::Button, 4));
        assert_eq!(sym.nine, Some((-20.0, 20.0, -15.0, 15.0)));
        // As Fireworks MX makes one: only Up has something.
        assert_eq!(sym.layers[0].cells.iter().map(Vec::len).collect::<Vec<_>>(), [1, 0, 0, 0]);
        assert!(matches!(&d.element(d.selection[0]).expect("it").kind, ElementKind::Instance { name, .. } if name == "Logo"));
        assert!(d.pixels.is_none());
        d.undo();
        let sym = &d.doc.symbols[0];
        assert_eq!((sym.name.as_str(), sym.kind, sym.frames, sym.nine), ("S", SymbolKind::Bitmap, 1, None));
    }

    #[test]
    fn a_button_keeps_the_states_that_have_something() {
        let mut d = flat();
        let id = d.convert_to_symbol("B", SymbolKind::Button).expect("a symbol");
        let cells = |d: &DocState| d.doc.symbols[0].layers[0].cells.iter().map(Vec::len).collect::<Vec<_>>();
        assert_eq!((d.doc.symbols[0].frames, cells(&d)), (4, vec![1, 0, 0, 0]));
        let sym = &mut Arc::make_mut(&mut d.doc.symbols)[0];
        sym.layers[0].cells[1] = sym.layers[0].cells[0].clone();
        for (kind, states) in [(SymbolKind::Graphic, vec![1, 1]), (SymbolKind::Button, vec![1, 1, 0, 0])] {
            d.set_symbol_kind(id, kind);
            assert_eq!((d.doc.symbols[0].frames, cells(&d)), (states.len(), states));
        }
    }

    #[test]
    fn an_open_symbol_editor_follows_the_type() {
        let (mut s, id) = editor();
        stroke(&mut s.docs[0], PaintTool::Brush, &[(90.5, 75.5), (110.5, 75.5)], &options());
        s.sync_symbols();
        let art = s.docs[1].doc.layers[0].cells[0].clone();
        s.docs[0].set_symbol_kind(id, SymbolKind::Button);
        s.sync_symbols();
        s.sync_symbols();
        assert_eq!((s.docs[0].doc.symbols[0].frames, s.docs[1].doc.frames.len()), (4, 4));
        assert_eq!(s.docs[1].doc.layers[0].cells, [art, Vec::new(), Vec::new(), Vec::new()]);
        // The Painting is worked on there all the same.
        let before = retouch(&s.docs[0], id).clone();
        on_painting(&mut s);
        let (x, y) = middle(&s.docs[1]);
        stroke(&mut s.docs[1], PaintTool::Brush, &[(x, y + 12.0), (x + 20.0, y + 12.0)], &options());
        s.sync_symbols();
        let now = retouch(&s.docs[0], id).clone();
        assert!(!now.same(&before) && s.docs[0].doc.symbols[0].kind == SymbolKind::Button);
        assert_eq!(s.docs[0].doc.symbols[0].layers.len(), 2);
        // The editor undoes its stroke, the document the type.
        s.docs[1].undo();
        s.sync_symbols();
        assert!(retouch(&s.docs[0], id).same(&before));
        s.docs[0].undo();
        s.sync_symbols();
        assert_eq!(s.docs[0].doc.symbols[0].kind, SymbolKind::Bitmap);
        assert_eq!(s.docs[0].doc.symbols[0].frames, s.docs[1].doc.frames.len());
        assert!(retouch(&s.docs[0], id).same(&before) && painting(&s.docs[1]).elements(0).len() == 2);
        // Undone where nothing was edited in the editor, the frames go too.
        let (mut s, id) = editor();
        s.docs[0].set_symbol_kind(id, SymbolKind::Button);
        s.sync_symbols();
        s.docs[0].undo();
        s.sync_symbols();
        s.sync_symbols();
        assert_eq!((s.docs[0].doc.symbols[0].frames, s.docs[1].doc.frames.len()), (1, 1));
        assert_eq!(s.docs[1].doc.layers[0].cells.len(), 1);
    }

    #[test]
    fn a_stroke_that_does_nothing_leaves_no_step_and_esc_takes_one_back() {
        let (mut d, id) = symbol(scaled(0.5));
        let steps = d.history.labels().count();
        let shown = d.doc.render(0);
        stroke(&mut d, PaintTool::Eraser, &[(5.5, 5.5), (8.5, 5.5)], &options());
        assert_eq!(d.history.labels().count(), steps);
        assert!(d.begin_paint(PaintTool::Brush, 100.5, 75.5, &options()));
        d.extend_paint(110.5, 75.5, false);
        d.flush_paint();
        d.cancel_paint();
        assert_eq!(d.history.labels().count(), steps);
        assert!(retouch(&d, id).is_empty());
        assert!(d.doc.render(0) == shown);
    }

    #[test]
    fn a_paused_stroke_goes_on_with_another_color() {
        let (mut d, _) = symbol(scaled(0.5));
        let steps = d.history.labels().count();
        assert!(d.begin_paint(PaintTool::Brush, 85.5, 70.5, &options()));
        d.extend_paint(95.5, 70.5, false);
        d.pause_stroke();
        let blue = ToolOptions { stroke: Some(Rgba::new(0, 0, 255, 255)), ..options() };
        d.resume_stroke(105.5, 80.5, &blue);
        d.extend_paint(115.5, 80.5, false);
        d.end_paint();
        let shown = d.doc.render(0);
        assert!(shown.get(90, 70).is_some_and(|p| p.r > 200));
        assert!(shown.get(110, 80).is_some_and(|p| p.b > 240 && p.r < 20));
        assert_eq!(d.history.labels().count(), steps + 1);
    }

    #[test]
    fn a_marquee_keeps_the_brush_inside() {
        let (mut d, _) = symbol(scaled(0.5));
        d.selection.clear();
        let mut mask = Mask::new(10, 40);
        mask.data_mut().iter_mut().for_each(|v| *v = 255);
        d.pixels = Some(crate::PixelSelection { target: None, x: 95, y: 55, mask });
        let before = d.doc.render(0);
        stroke(&mut d, PaintTool::Brush, &[(98.5, 75.5), (120.5, 75.5)], &options());
        let after = d.doc.render(0);
        assert!(after.get(100, 75).is_some_and(|p| p.r > 200 && p.g < 60));
        assert_eq!(before.get(110, 75), after.get(110, 75));
    }

    #[test]
    fn other_symbols_are_not_painted_on() {
        let mut d = flat();
        d.convert_to_symbol("S", SymbolKind::Graphic).expect("a symbol");
        let r = d.selection[0];
        stroke(&mut d, PaintTool::Brush, &LINE, &options());
        assert_ne!(d.selection, vec![r], "a new bitmap, as before");
        assert!(matches!(d.element(d.selection[0]).map(|e| &e.kind), Some(ElementKind::Bitmap(_))));
    }

    #[test]
    fn all_instances_show_it() {
        let (mut d, id) = symbol(scaled(0.5));
        // (Beside the first, which is at half size about (100, 75).)
        d.insert_instance(id, -10.0, 10.0);
        stroke(&mut d, PaintTool::Brush, &[(20.5, 20.5), (30.5, 20.5)], &options());
        assert!(d.doc.render(0).get(117, 80).is_some_and(|p| p.r > 180 && p.g < 80));
    }

    #[test]
    fn broken_apart_it_looks_the_same() {
        let (mut d, _) = symbol(Affine::IDENTITY);
        stroke(&mut d, PaintTool::Brush, &LINE, &options());
        stroke(&mut d, PaintTool::Eraser, &[(60.5, 100.5), (120.5, 45.5)], &options());
        let shown = d.doc.render(0);
        d.break_apart();
        assert_eq!(d.selection.len(), 2, "the art behind a mask, and the paint");
        let off = worst(&shown, &d.doc.render(0));
        assert!(off <= 2, "{off} off");
    }

    /// The document with its Bitmap symbol open in the Symbol Editor (the active one).
    fn editor() -> (Session, u32) {
        let (d, id) = symbol(scaled(0.5));
        let mut s = Session::default();
        s.docs = vec![d];
        s.active = 0;
        s.edit_symbol(0, id);
        assert_eq!((s.docs.len(), s.active), (2, 1));
        (s, id)
    }

    /// A document showing a Bitmap symbol twice, by itself and in a Graphic symbol whose Symbol Editor is
    /// open (the active one): with the Bitmap symbol, the Graphic one, and a point on the art in the editor.
    fn nested(m: Affine) -> (Session, u32, u32, (f64, f64)) {
        let (mut d, inner) = symbol(m);
        let e = d.element(d.selection[0]).cloned().expect("the instance");
        let outer = d.convert_to_symbol("Outer", SymbolKind::Graphic).expect("a symbol");
        d.edit("Add", |d| d.doc.layers[0].cells[0].insert(0, e));
        d.deselect();
        let mut s = Session { docs: vec![d], active: 0, ..Session::default() };
        s.edit_symbol(0, outer);
        let ed = &mut s.docs[1];
        let at = ElementRef::new(0, 0);
        assert_eq!(ed.instance_symbol(at), Some(inner));
        let (x, y, w, h) = ed.element(at).and_then(Element::bounds).expect("its box");
        ed.selection = vec![at];
        (s, inner, outer, (x + w / 2.0, y + h / 2.0))
    }

    #[test]
    fn a_symbol_can_be_painted_on_inside_another_ones_editor() {
        for m in [scaled(1.0), scaled(0.5), leaning()] {
            for tool in [PaintTool::Brush, PaintTool::Pencil, PaintTool::Eraser] {
                let (mut s, inner, outer, (x, y)) = nested(m);
                let (clean, steps) = (s.docs[0].doc.render(0), s.docs[0].history.labels().count());
                let art = s.docs[1].doc.render(0);
                let line = [(x - 12.0, y), (x + 12.0, y)];
                // Until it is done, only the instance painted on shows the stroke.
                assert!(s.docs[1].begin_paint(tool, line[0].0, line[0].1, &options()));
                s.docs[1].extend_paint(line[1].0, line[1].1, false);
                s.docs[1].flush_paint();
                s.sync_symbols();
                assert!(s.docs[1].doc.render(0) != art && s.docs[0].doc.render(0) == clean, "{tool:?}");
                s.docs[1].end_paint();
                let shown = s.docs[1].doc.render(0);
                s.sync_symbols();
                assert!(s.docs[1].doc.render(0) == shown, "{tool:?}: the same after");
                let work = retouch(&s.docs[0], inner).clone();
                assert!(!work.is_empty() && work.same(retouch(&s.docs[1], inner)), "{tool:?}");
                assert!(retouch(&s.docs[0], outer).is_empty(), "nothing on the symbol around it");
                let painted = s.docs[0].doc.render(0);
                assert!(painted != clean, "{tool:?}: the document shows it");
                // It is undone where it was drawn, one step.
                assert_eq!(s.docs[0].history.labels().count(), steps);
                s.docs[1].undo();
                s.sync_symbols();
                assert!(retouch(&s.docs[0], inner).is_empty(), "{tool:?}");
                assert!(s.docs[0].doc.render(0) == clean && s.docs[1].doc.render(0) == art, "{tool:?}: undone");
                s.docs[1].redo();
                s.sync_symbols();
                assert!(s.docs[0].doc.render(0) == painted && s.docs[1].doc.render(0) == shown, "{tool:?}: redone");
                // Nor does the document's own undo take it away.
                s.docs[0].undo();
                s.sync_symbols();
                assert!(retouch(&s.docs[0], inner).same(&work), "{tool:?}");
            }
        }
    }

    #[test]
    fn work_on_a_symbol_in_several_windows_stays() {
        let (mut s, inner, _, (x, y)) = nested(scaled(1.0));
        s.edit_symbol(1, inner);
        assert_eq!(s.docs.len(), 3);
        let count = |s: &Session| {
            let b = retouch(&s.docs[0], inner).paint.as_ref().and_then(Element::bounds);
            b.map_or(0.0, |b| b.3)
        };
        // In the outer symbol's editor, seen in the symbol's own.
        stroke(&mut s.docs[1], PaintTool::Brush, &[(x - 10.0, y - 15.0), (x + 10.0, y - 15.0)], &options());
        s.sync_symbols();
        let one = count(&s);
        assert!(one > 0.0 && painting(&s.docs[2]).elements(0).len() == 2);
        // Then in the document: an undo in the editor doesn't take that away.
        s.docs[0].selection = vec![ElementRef::new(0, 0)];
        stroke(&mut s.docs[0], PaintTool::Brush, &[(90.5, 90.5), (110.5, 90.5)], &options());
        s.sync_symbols();
        let both = count(&s);
        assert!(both > one + 5.0, "{one} {both}");
        s.docs[1].undo();
        s.sync_symbols();
        s.sync_symbols();
        assert_eq!(count(&s), both);
        // The art changed in the symbol's own editor stays through an undo in the other.
        s.docs[2].edit("Move", |d| d.doc.layers[0].cells[0][0].translate(6.0, 0.0));
        s.sync_symbols();
        let moved = s.docs[0].doc.symbols.iter().find(|q| q.id == inner).cloned().expect("the symbol");
        s.docs[1].edit("Move", |d| d.doc.layers[0].cells[0][0].translate(1.0, 0.0));
        s.sync_symbols();
        s.docs[1].undo();
        s.sync_symbols();
        for d in &s.docs {
            let q = d.doc.symbols.iter().find(|q| q.id == inner).expect("the symbol");
            assert!(q.layers == moved.layers && q.retouch.same(&moved.retouch));
        }
    }

    #[test]
    fn a_stroke_in_a_symbol_editor_that_is_paused_or_given_up() {
        let (mut s, inner, _, (x, y)) = nested(scaled(1.0));
        assert!(s.docs[1].begin_paint(PaintTool::Brush, x, y, &options()));
        s.docs[1].extend_paint(x + 9.0, y, false);
        s.docs[1].flush_paint();
        s.sync_symbols();
        s.docs[1].cancel_paint();
        s.sync_symbols();
        assert!(retouch(&s.docs[0], inner).is_empty() && retouch(&s.docs[1], inner).is_empty());
        // Done finishes one.
        assert!(s.docs[1].begin_paint(PaintTool::Brush, x, y, &options()));
        s.docs[1].extend_paint(x + 9.0, y, false);
        s.docs[1].flush_paint();
        let editor = s.docs[1].id;
        s.finish_symbol_edit(editor);
        assert_eq!(s.docs.len(), 1);
        assert!(!retouch(&s.docs[0], inner).is_empty());
        // Of another type it isn't painted on there either.
        let (mut s, inner, _, _) = nested(scaled(1.0));
        assert!(s.docs[1].paints_on_symbol(ElementRef::new(0, 0)));
        s.docs[0].set_symbol_kind(inner, SymbolKind::Graphic);
        s.sync_symbols();
        assert!(!s.docs[1].paints_on_symbol(ElementRef::new(0, 0)));
    }

    #[test]
    fn pixels_of_a_symbol_can_be_cut_and_filled_inside_another_ones_editor() {
        let (mut s, inner, _, (x, y)) = nested(scaled(1.0));
        let clean = s.docs[0].doc.render(0);
        s.docs[1].marquee((x - 10.0, y - 8.0, x + 10.0, y + 8.0), false, &options(), firecraft_raster::mask::Combine::Replace);
        s.docs[1].delete();
        s.sync_symbols();
        assert!(retouch(&s.docs[0], inner).erased.is_some() && s.docs[0].doc.render(0) != clean);
        s.docs[1].undo();
        s.sync_symbols();
        assert!(s.docs[0].doc.render(0) == clean);
    }

    fn painting(d: &DocState) -> &firecraft_doc::Layer {
        d.doc.layers.iter().find(|l| Retouch::is_layer(l)).expect("a Painting layer")
    }

    #[test]
    fn the_symbol_editor_shows_the_work_and_keeps_to_its_own_undo() {
        let (mut s, id) = editor();
        let empty = |s: &Session| matches!(painting(&s.docs[1]).elements(0), [e] if Retouch::is_erased_area(e) && Retouch::is_blank(e));
        assert!(painting(&s.docs[1]).locked && empty(&s));
        // Painted on the canvas while the editor is open.
        stroke(&mut s.docs[0], PaintTool::Brush, &[(90.5, 75.5), (110.5, 75.5)], &options());
        s.sync_symbols();
        assert_eq!(painting(&s.docs[1]).elements(0).len(), 2);
        // The art changes in the editor: the paint stays, and the document can still undo it.
        s.docs[1].edit("Move", |d| d.doc.layers[0].cells[0][0].translate(6.0, 0.0));
        s.sync_symbols();
        let sym = &s.docs[0].doc.symbols[0];
        assert_eq!(sym.layers.len(), 2, "the Painting layer isn't among the symbol's own");
        assert!(sym.retouch.paint.is_some());
        let moved = sym.layers.clone();
        s.docs[0].undo();
        s.sync_symbols();
        assert!(retouch(&s.docs[0], id).is_empty());
        assert_eq!(s.docs[0].doc.symbols[0].layers, moved, "the editor's change stays");
        assert!(empty(&s));
        s.docs[0].redo();
        s.sync_symbols();
        assert!(retouch(&s.docs[0], id).paint.is_some());
        // The editor undoes its own change, not the painting.
        s.docs[1].undo();
        s.sync_symbols();
        assert_ne!(s.docs[0].doc.symbols[0].layers, moved);
        assert!(retouch(&s.docs[0], id).paint.is_some());
    }

    #[test]
    fn the_erased_area_can_be_edited_in_the_symbol_editor() {
        let (mut s, id) = editor();
        let whole = s.docs[0].doc.render(0);
        let art = s.docs[1].doc.render(0);
        stroke(&mut s.docs[0], PaintTool::Eraser, &[(90.5, 75.5), (110.5, 75.5)], &options());
        assert!(s.docs[0].doc.render(0) != whole);
        s.sync_symbols();
        assert!(s.docs[1].doc.render(0) == art, "the editor shows the art whole, whatever is erased");
        let at = s.docs[1].doc.layers.iter().position(Retouch::is_layer).expect("the layer");
        assert!(!s.docs[1].doc.layers[at].elements(0)[0].visible, "shown only on request");
        // Deleted there, the art is whole again.
        s.docs[1].edit("Delete", |d| d.doc.layers[at].cells[0].clear());
        s.sync_symbols();
        assert!(retouch(&s.docs[0], id).is_empty());
        assert!(s.docs[0].doc.render(0) == whole);
        assert!(Retouch::is_blank(&s.docs[1].doc.layers[at].elements(0)[0]), "listed all the same");
        // Something else put on the layer goes on the art's.
        let art = s.docs[1].doc.layers[0].elements(0).len();
        s.docs[1].edit("Add", |d| d.doc.layers[at].cells[0].push(Element::new(ElementKind::Group(Vec::new()))));
        assert_eq!(s.docs[1].doc.layers[at].elements(0).len(), 1);
        assert_eq!(s.docs[1].doc.layers[0].elements(0).len(), art + 1);
        s.sync_symbols();
        assert_eq!(s.docs[0].doc.symbols[0].layers.len(), 2);
    }

    /// The Symbol Editor's document with the Painting layer unlocked and current, and where that is.
    fn on_painting(s: &mut Session) -> usize {
        let d = &mut s.docs[1];
        let at = d.painting_layer().expect("the layer");
        d.doc.layers[at].locked = false;
        d.selection = vec![ElementRef::new(0, 0)];
        d.set_current_layer(at);
        assert!(d.selection.is_empty(), "the bitmap tools now work on this layer");
        at
    }

    /// Where the middle of the art is in the Symbol Editor.
    fn middle(d: &DocState) -> (f64, f64) {
        let (x, y, w, h) = d.element(ElementRef::new(0, 0)).and_then(Element::bounds).expect("art");
        ((x + w / 2.0).floor() + 0.5, (y + h / 2.0).floor() + 0.5)
    }

    #[test]
    fn the_first_stroke_on_the_painting_layer_makes_painting() {
        let (mut s, id) = editor();
        let at = on_painting(&mut s);
        let art = s.docs[1].doc.layers[0].clone();
        let (x, y) = middle(&s.docs[1]);
        assert!(!s.docs[1].begin_paint(PaintTool::Eraser, x, y, &options()), "nothing to erase there");
        for k in 0..2 {
            stroke(&mut s.docs[1], PaintTool::Brush, &[(x, y + 8.0 * f64::from(k)), (x + 20.0, y)], &options());
            assert_eq!(s.docs[1].selection, vec![ElementRef::new(at, 1)], "one Painting, over Erased Area");
            s.docs[1].selection.clear();
        }
        stroke(&mut s.docs[1], PaintTool::Eraser, &[(x + 20.0, y), (x + 21.0, y)], &options());
        assert_eq!(s.docs[1].doc.layers[0], art, "the art is left alone");
        assert_eq!(s.docs[1].doc.layers[at].elements(0).len(), 2);
        s.sync_symbols();
        let r = retouch(&s.docs[0], id);
        assert!(r.paint.is_some() && r.erased.is_none());
        // A fill makes it too.
        let (mut s, id) = editor();
        on_painting(&mut s);
        s.docs[1].paint_bucket(x, y, &options());
        s.sync_symbols();
        assert!(retouch(&s.docs[0], id).paint.is_some());
        // With a bitmap in the art selected that is what is painted on.
        s.docs[1].selection = vec![ElementRef::new(0, 0)];
        stroke(&mut s.docs[1], PaintTool::Brush, &[(x, y), (x + 20.0, y)], &options());
        assert_eq!(s.docs[1].selection, vec![ElementRef::new(0, 0)]);
    }

    #[test]
    fn brushing_on_the_erased_area_hides_the_art_in_red() {
        let (mut s, id) = editor();
        let whole = s.docs[0].doc.render(0);
        let at = on_painting(&mut s);
        let (x, y) = middle(&s.docs[1]);
        let erased = ElementRef::new(at, 0);
        s.docs[1].show_picked(&[erased]);
        s.docs[1].selection = vec![erased];
        s.docs[1].drop_empty_bitmaps();
        let mut opts = options();
        opts.stroke = Some(Rgba::new(0, 90, 255, 255));
        opts.paint.blend = firecraft_raster::BlendMode::Multiply;
        stroke(&mut s.docs[1], PaintTool::Brush, &[(x, y), (x + 20.0, y)], &opts);
        assert_eq!(s.docs[1].selection, vec![erased]);
        let red = |s: &Session| {
            let ElementKind::Bitmap(b) = &s.docs[1].doc.layers[at].elements(0)[0].kind else { return false };
            b.image.pixels().iter().any(|p| p.a > 0) && b.image.pixels().iter().all(|p| p.a == 0 || (p.r, p.g, p.b) == (255, 0, 0))
        };
        assert!(red(&s));
        s.sync_symbols();
        assert!(retouch(&s.docs[0], id).erased.is_some() && s.docs[0].doc.render(0) != whole);
        // Filled in another color it is red as well.
        opts.fill = Some(Rgba::new(0, 200, 0, 255));
        opts.paint.blend = firecraft_raster::BlendMode::Normal;
        s.docs[1].paint_bucket(x, y, &opts);
        assert!(red(&s));
        // Erasing brings the art back, and it stays listed when nothing is left.
        opts.paint.eraser_size = 200;
        stroke(&mut s.docs[1], PaintTool::Eraser, &[(x, y), (x + 20.0, y)], &opts);
        s.docs[1].selection.clear();
        s.docs[1].drop_empty_bitmaps();
        s.sync_symbols();
        assert!(retouch(&s.docs[0], id).is_empty() && s.docs[0].doc.render(0) == whole);
        assert_eq!(s.docs[1].doc.layers[at].elements(0).len(), 1);
        // With nothing erased a fill hides all of it.
        s.docs[1].selection = vec![erased];
        s.docs[1].paint_bucket(x, y, &opts);
        s.sync_symbols();
        assert!(retouch(&s.docs[0], id).erased.is_some());
    }

    #[test]
    fn the_painting_layer_stays_as_it_is() {
        let (mut s, _) = editor();
        stroke(&mut s.docs[0], PaintTool::Brush, &[(90.5, 75.5), (110.5, 75.5)], &options());
        s.sync_symbols();
        let at = on_painting(&mut s);
        let d = &mut s.docs[1];
        let (web, before) = (at + 1, d.doc.layers.clone());
        assert!(d.doc.layers[web].web && at == web - 1);
        d.move_layer(at, 0);
        d.rename_layer(at, "Mine");
        d.delete_layer(at);
        d.delete_selection_or_layer();
        d.duplicate_layer(1, crate::CopyPlace::Top);
        d.unshare_layer(at, true);
        d.new_sublayer();
        let both = vec![ElementRef::new(at, 0), ElementRef::new(at, 1)];
        for selected in [vec![both[0]], vec![both[1]], both.clone()] {
            d.selection = selected;
            d.group();
            d.group_as_mask();
            d.add_mask(true);
            d.flatten_selection();
            d.merge_down();
            assert!(d.convert_to_symbol("S", SymbolKind::Graphic).is_none());
            d.arrange(crate::Arrange::BringToFront);
            d.move_selection_into(0, None, 0);
            d.set_blend(firecraft_raster::BlendMode::Multiply);
            d.set_effects(vec![EffectEntry { params: Vec::new(), effect: None }], "Add Effect");
            assert!(!d.can_group() && !d.can_animate_selection() && !d.selection_fits_layer(0));
        }
        d.selection = vec![both[0]];
        d.set_opacity(50.0, false);
        assert!(d.doc.layers == before, "nothing changed");
        assert_eq!(d.history.next_undo(), None, "and no undo step");
        d.selection = vec![both[1]];
        d.set_opacity(50.0, false);
        assert_eq!(d.doc.layers[at].elements(0)[1].opacity, 50.0);
        // Pasted attributes give Painting only their opacity.
        d.selection = vec![ElementRef::new(0, 0)];
        d.set_blend(firecraft_raster::BlendMode::Multiply);
        let clip = d.copy().expect("a clipboard");
        d.selection = both.clone();
        d.paste_attributes(&clip);
        let kept = d.doc.layers[at].elements(0);
        assert!(kept.iter().all(|e| e.blend == firecraft_raster::BlendMode::Normal && e.opacity == 100.0));
        // A layer never goes over it, a new one neither.
        d.new_layer();
        assert!(d.doc.layers[at].is_ordinary() && d.doc.layers[web].is_painting());
        d.move_layer(0, web);
        assert!(d.doc.layers[web].is_painting());
        // Flatten Layers leaves it.
        d.flatten_layers();
        assert_eq!(d.doc.layers.iter().map(firecraft_doc::Layer::is_ordinary).collect::<Vec<_>>(), [true, false, false]);
        assert_eq!(d.doc.layers[1].elements(0).len(), 2);
    }

    #[test]
    fn the_painting_layer_of_another_type_can_be_deleted() {
        for button in [false, true] {
            let (mut s, id) = editor();
            let whole = s.docs[0].doc.render(0);
            // (Unpainted, a scaled Graphic symbol is drawn a little differently.)
            s.docs[0].set_symbol_kind(id, SymbolKind::Graphic);
            let graphic = s.docs[0].doc.render(0);
            s.docs[0].undo();
            stroke(&mut s.docs[0], PaintTool::Brush, &[(90.5, 75.5), (110.5, 75.5)], &options());
            stroke(&mut s.docs[0], PaintTool::Eraser, &[(85.5, 90.5), (110.5, 60.5)], &options());
            s.sync_symbols();
            let (work, painted) = (retouch(&s.docs[0], id).clone(), s.docs[0].doc.render(0));
            let at = on_painting(&mut s);
            let delete = |s: &mut Session| {
                let d = &mut s.docs[1];
                d.selection.clear();
                d.doc.current_layer = at;
                if button { d.delete_selection_or_layer() } else { d.delete_current_layer() }
                s.sync_symbols();
            };
            delete(&mut s);
            assert!(s.docs[1].painting_layer().is_some(), "a Bitmap symbol keeps it");
            s.docs[0].set_symbol_kind(id, SymbolKind::Graphic);
            s.sync_symbols();
            assert!(s.docs[1].can_delete_painting_layer(at));
            let painted_graphic = s.docs[0].doc.render(0);
            delete(&mut s);
            assert!(s.docs[1].painting_layer().is_none() && s.docs[1].doc.layers[s.docs[1].doc.current_layer].is_ordinary());
            assert!(retouch(&s.docs[0], id).is_empty(), "nothing painted or erased");
            assert!(s.docs[0].doc.render(0) == graphic, "all the art is back");
            // It stays away, and undo and redo work, also after other changes in the document.
            s.docs[0].rename_symbol(id, "Other");
            s.sync_symbols();
            assert!(s.docs[1].painting_layer().is_none());
            s.docs[1].undo();
            s.sync_symbols();
            assert!(retouch(&s.docs[0], id).same(&work) && s.docs[0].doc.render(0) == painted_graphic);
            s.docs[0].rename_symbol(id, "Another");
            s.sync_symbols();
            s.docs[1].redo();
            s.sync_symbols();
            assert!(s.docs[1].painting_layer().is_none() && retouch(&s.docs[0], id).is_empty());
            // A Bitmap symbol again it has an empty one; the deleted one is still undone.
            s.docs[0].set_symbol_kind(id, SymbolKind::Bitmap);
            s.sync_symbols();
            assert!(s.docs[1].painting_layer() == Some(at) && s.docs[0].doc.render(0) == whole);
            delete(&mut s);
            assert_eq!(s.docs[1].painting_layer(), Some(at));
            s.docs[1].undo();
            s.sync_symbols();
            assert!(retouch(&s.docs[0], id).same(&work) && s.docs[0].doc.render(0) == painted);
            s.docs[1].redo();
            s.sync_symbols();
            assert_eq!(s.docs[1].painting_layer(), Some(at), "no Bitmap symbol without it");
        }
    }

    #[test]
    fn a_bitmap_symbol_has_the_layer_after_redo() {
        // Deleted and undone in a Graphic symbol, then its type changed: redo has nothing to delete.
        let (mut s, id) = editor();
        stroke(&mut s.docs[0], PaintTool::Brush, &[(90.5, 75.5), (110.5, 75.5)], &options());
        s.docs[0].set_symbol_kind(id, SymbolKind::Graphic);
        s.sync_symbols();
        let at = on_painting(&mut s);
        s.docs[1].delete_layer(at);
        s.sync_symbols();
        s.docs[1].undo();
        s.sync_symbols();
        s.docs[0].set_symbol_kind(id, SymbolKind::Bitmap);
        s.sync_symbols();
        s.docs[1].redo();
        s.sync_symbols();
        assert_eq!(s.docs[1].painting_layer(), Some(at));
    }

    #[test]
    fn new_objects_go_under_the_painting_layer() {
        let (mut s, _) = editor();
        stroke(&mut s.docs[0], PaintTool::Brush, &[(90.5, 75.5), (110.5, 75.5)], &options());
        s.sync_symbols();
        let at = on_painting(&mut s);
        let d = &mut s.docs[1];
        d.add_element(Element::new(ElementKind::Group(Vec::new())), "Rectangle");
        assert_eq!(d.selection, vec![ElementRef::new(0, 1)]);
        // A copy of Painting is an ordinary bitmap.
        d.set_current_layer(at);
        d.selection = vec![ElementRef::new(at, 1)];
        d.duplicate(true);
        assert_eq!(d.selection, vec![ElementRef::new(0, 2)]);
        assert_eq!(d.doc.layers[at].elements(0).len(), 2);
        d.selection = vec![ElementRef::new(at, 0), ElementRef::new(at, 1)];
        d.duplicate_moved(5.0, 5.0);
        assert_eq!(d.doc.layers[at].elements(0).len(), 2);
        assert_eq!(d.doc.layers[0].elements(0).len(), 5);
        // With no layer to take them, on a new one.
        d.doc.layers[0].locked = true;
        d.selection = vec![ElementRef::new(at, 1)];
        d.duplicate(true);
        assert_eq!(d.selection, vec![ElementRef::new(1, 0)]);
        assert!(d.doc.layers[1].is_ordinary() && d.doc.layers[2].is_painting());
        // Deleted, Painting is gone and Erased Area still there.
        d.selection = vec![ElementRef::new(2, 0), ElementRef::new(2, 1)];
        d.delete();
        assert!(matches!(d.doc.layers[2].elements(0), [e] if Retouch::is_blank(e)));
    }

    #[test]
    fn a_sub_pixel_place_is_kept() {
        let m = Affine::translate(10.4, 5.7);
        assert_eq!(drawn_matrix(&m, &Placing::Grid), Affine::translate(10.0, 6.0));
        assert_eq!(drawn_matrix(&m, &Placing::Exact), m);
    }
}
