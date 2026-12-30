//! What the pixel selection, the Paint Bucket, the Gradient tool and Content-Aware Fill do to a
//! Bitmap symbol's instance: as on a bitmap, but in the symbol's own pixels
//! ([`firecraft_doc::retouch`]). Strokes are in [`crate::symbol_paint`].

use firecraft_doc::element::{apply_fill_texture, fill_color_at};
use firecraft_doc::retouch::Way;
use firecraft_doc::{Bitmap, ElementKind, Fill, SymbolKind};
use firecraft_raster::content_fill::{ContentFillOptions, content_fill, mix};
use firecraft_raster::{BlendMode, Edge, Mask, Rgba, RgbaImage};

use crate::paint::{Area, bucket_region, fill_masked, percent, union};
use crate::symbol_paint::SymbolStroke;
use crate::symbols::refresh_instances;
use crate::{ContentFilled, DocState, ElementRef, PaintOptions, ToolOptions, content_fill as content};

/// Places a fill on what it fills, a box on the canvas.
pub(crate) type FillFor<'a> = &'a dyn Fn((f64, f64, f64, f64)) -> Option<Fill>;

impl SymbolStroke {
    /// An amount of canvas pixels (a feather, say) in the symbol's; none stays none.
    fn amount(&self, n: u32) -> u32 {
        if n == 0 { 0 } else { self.tip(f64::from(n)) as u32 }
    }

    fn edge(&self, edge: Edge) -> Edge {
        match edge {
            Edge::Feather(n) => Edge::Feather(self.amount(n)),
            hard_or_smooth => hard_or_smooth,
        }
    }

    /// The buffer's pixel at a canvas point.
    fn pixel(&self, at: (f64, f64)) -> (i64, i64) {
        let (x, y) = self.point(at);
        (x.floor() as i64 - self.work.origin.0, y.floor() as i64 - self.work.origin.1)
    }

    /// The area `find` makes out from the picture, a pixel of it and the selection, in the buffer.
    /// It gets the picture cut to what is drawn and selected, as a bitmap's is: an edge of the area
    /// (a feather, Expand) then ends there as on a bitmap.
    fn region(
        &self,
        at: (f64, f64),
        selected: Option<(Mask, Area)>,
        find: impl Fn(&RgbaImage, (i64, i64), Option<Mask>) -> Option<Mask>,
    ) -> Option<Mask> {
        let (x, y) = self.pixel(at);
        let image = self.work.before();
        let drawn = image.content_rect().map(|(l, t, w, h)| {
            let (l, t) = (i64::from(l), i64::from(t));
            (l, t, l + i64::from(w), t + i64::from(h))
        });
        let (l, t, r, b) = match (drawn, selected.as_ref().map(|(_, b)| *b)) {
            (Some(a), Some(b)) => union(Some(a), b),
            (a, b) => a.or(b)?,
        };
        if !(l..r).contains(&x) || !(t..b).contains(&y) {
            return None;
        }
        let selected = selected.map(|(m, _)| {
            let mut part = Mask::new((r - l) as u32, (b - t) as u32);
            for y in t..b {
                for x in l..r {
                    part.set(x - l, y - t, m.get(x, y));
                }
            }
            part
        });
        let part = find(&cut(image, (l, t, r, b)), (x - l, y - t), selected)?;
        let mut mask = Mask::new(image.width(), image.height());
        for y in t..b {
            for x in l..r {
                mask.set(x, y, part.get(x - l, y - t));
            }
        }
        Some(mask)
    }

    /// The canvas' picture as the buffer sees it.
    pub fn laid(&self, picture: RgbaImage) -> RgbaImage {
        let ((ox, oy), (w, h)) = (self.work.origin, self.work.size());
        let mut out = RgbaImage::new(w, h, Rgba::TRANSPARENT);
        if let Some(b) = self.symbol_part(picture, (ox, oy, ox + i64::from(w), oy + i64::from(h))) {
            out.copy_from(&b.image, b.x - ox, b.y - oy);
        }
        out
    }
}

/// The part of `image` in `area`.
fn cut(image: &RgbaImage, (l, t, r, b): Area) -> RgbaImage {
    let mut out = RgbaImage::new((r - l).max(0) as u32, (b - t).max(0) as u32, Rgba::TRANSPARENT);
    out.copy_from(image, -l, -t);
    out
}

fn bounds(mask: &Mask) -> Option<Area> {
    let (l, t, w, h) = mask.bounds()?;
    let (l, t) = (i64::from(l), i64::from(t));
    Some((l, t, l + i64::from(w), t + i64::from(h)))
}

impl DocState {
    /// Whether the bitmap tools and commands work on `r`: a bitmap, or an instance of a Bitmap symbol
    /// that can be painted on.
    pub(crate) fn has_pixels(&self, r: ElementRef) -> bool {
        matches!(self.element(r).map(|e| &e.kind), Some(ElementKind::Bitmap(_))) || self.paints_on_symbol(r)
    }

    /// The pixels of a bitmap or a Bitmap symbol's instance on the canvas, without its effects.
    pub(crate) fn canvas_pixels(&self, r: ElementRef) -> Option<Bitmap> {
        let e = self.element(r)?;
        if let ElementKind::Bitmap(b) = &e.kind {
            return Some(b.clone());
        }
        if !self.paints_on_symbol(r) {
            return None;
        }
        let (image, x, y) = e.rasterize(0, 0, self.doc.width, self.doc.height, &self.render_ctx())?;
        image.content_rect()?;
        let (image, dx, dy) = image.trimmed();
        Some(Bitmap { x: x + dx, y: y + dy, image })
    }

    /// The pixel selection in the buffer of `on`, and the box its mask covers there.
    fn selected_part(&self, on: &SymbolStroke) -> Option<(Mask, Area)> {
        let p = self.pixels.as_ref()?;
        let covers = (p.x, p.y, p.x + i64::from(p.mask.width()), p.y + i64::from(p.mask.height()));
        Some((self.selected_in(on)?, on.in_buffer(covers)))
    }

    /// The pixel selection in the buffer of `on`.
    fn selected_in(&self, on: &SymbolStroke) -> Option<Mask> {
        self.pixels.as_ref().map(|p| on.selection(&p.mask, (p.x, p.y)))
    }

    /// Put the changed pixels of `on` into the symbol: one undo step, or none if nothing changed.
    fn keep_symbol_edit(&mut self, label: &str, on: &SymbolStroke) -> bool {
        if !on.work.changed() {
            return false;
        }
        self.edit(label, |s| {
            s.store_symbol_stroke(on);
            refresh_instances(&mut s.doc, on.symbol);
        });
        true
    }

    /// Erase the selected pixels of the Bitmap symbol that `r` is an instance of, in the step being
    /// recorded or as one named `label`.
    pub(crate) fn erase_selected_in_symbol(&mut self, r: ElementRef, label: Option<&str>) {
        let Some(mut on) = self.symbol_stroke(r, Way::Erase) else { return };
        let Some(mask) = self.selected_in(&on) else { return };
        on.work.erase_mask(&mask);
        match label {
            Some(label) => {
                self.keep_symbol_edit(label, &on);
            }
            None => {
                self.store_symbol_stroke(&on);
                refresh_instances(&mut self.doc, on.symbol);
            }
        }
    }

    /// The Paint Bucket's fill (or the Gradient tool's) pressed at a canvas point, on the Bitmap
    /// symbol that `r` is an instance of.
    pub(crate) fn fill_symbol(&mut self, label: &str, r: ElementRef, at: (f64, f64), opts: &ToolOptions, new_fill: FillFor) {
        let paint = &opts.paint;
        let plain = paint.blend == BlendMode::Normal && !paint.preserve_transparency;
        let way = if plain { Way::Over } else { Way::Replace };
        let Some(mut on) = self.symbol_stroke(r, way) else { return };
        let selected = self.selected_part(&on);
        let whole = selected.is_some();
        let sized = PaintOptions { bucket_edge: on.edge(paint.bucket_edge), ..paint.clone() };
        let found = on.region(at, selected, |image, at, selected| bucket_region(image, at, selected, whole, &sized));
        let Some(mask) = found else { return };
        let Some(area) = bounds(&mask) else { return };

        // The fill lies on the canvas as on any object there; its box is the filled pixels'.
        let (ox, oy) = (on.work.origin.0 + area.0, on.work.origin.1 + area.1);
        let (x, y, w, h) = on.to_canvas.map_rect(ox as f64, oy as f64, (area.2 - area.0) as f64, (area.3 - area.1) as f64);
        const EPS: f64 = 1e-6;
        let (bx, by) = ((x + EPS).floor(), (y + EPS).floor());
        let (bw, bh) = (((x + w - EPS).ceil() - bx).max(1.0), ((y + h - EPS).ceil() - by).max(1.0));
        let Some(fill) = new_fill((bx, by, bw, bh)) else { return };
        let textured = fill.texture.is_some() && fill.texture_amount > 0;
        // A gradient is as fine as the symbol; textures, patterns and dithers have the canvas' pixels.
        let per_pixel = textured || fill.gradient.is_none() && (fill.pattern.is_some() || fill.dither.is_some());
        let shaded = per_pixel.then(|| {
            let (w, h) = (f64::from(self.doc.width), f64::from(self.doc.height));
            let (l, t) = (bx.max(0.0), by.max(0.0));
            let (r, b) = ((bx + bw).min(w).max(l + 1.0), (by + bh).min(h).max(t + 1.0));
            let mut shaded = RgbaImage::new((r - l) as u32, (b - t) as u32, Rgba::TRANSPARENT);
            let (l, t) = (l as i64, t as i64);
            for y in 0..i64::from(shaded.height()) {
                for x in 0..i64::from(shaded.width()) {
                    shaded.set(x, y, fill_color_at(&fill, (l + x) as f64, (t + y) as f64));
                }
            }
            apply_fill_texture(&mut shaded, &fill, (bx, by), (l, t));
            (shaded, (l, t))
        });
        let shade = |x: f64, y: f64| {
            let (cx, cy) = on.to_canvas.apply(x + 0.5, y + 0.5);
            match &shaded {
                Some((image, (l, t))) => {
                    let x = (cx.floor() as i64 - l).clamp(0, i64::from(image.width()) - 1);
                    let y = (cy.floor() as i64 - t).clamp(0, i64::from(image.height()) - 1);
                    image.get(x, y).unwrap_or(fill.color)
                }
                None => fill_color_at(&fill, cx - 0.5, cy - 0.5),
            }
        };
        let mut part = cut(on.work.base(), area);
        let mut inside = Mask::new(part.width(), part.height());
        for y in 0..i64::from(part.height()) {
            for x in 0..i64::from(part.width()) {
                inside.set(x, y, mask.get(area.0 + x, area.1 + y));
            }
        }
        let (opacity, math) = (percent(paint.opacity), self.doc.color_math);
        fill_masked(&mut part, &inside, (ox as f64, oy as f64), &shade, opacity, paint.blend, paint.preserve_transparency, math);
        on.work.paint(area, &part);
        self.keep_symbol_edit(label, &on);
    }

    /// Content-Aware Fill at a canvas point, from the symbol's own picture.
    pub(crate) fn content_fill_symbol(
        &mut self,
        label: &str,
        r: ElementRef,
        at: (f64, f64),
        paint: &PaintOptions,
        mut fill: ContentFillOptions,
    ) -> Result<(), ContentFilled> {
        let mut on = self.symbol_stroke(r, Way::Replace).ok_or(ContentFilled::NoBitmap)?;
        // What lies around the picture is room, not something to copy.
        fill.picture = on.work.held();
        let selected = self.selected_part(&on);
        let sized = PaintOptions {
            bucket_edge: on.edge(paint.bucket_edge),
            aware_expand: on.amount(paint.aware_expand),
            ..paint.clone()
        };
        let found = on.region(at, selected, |image, at, selected| content::area_at(image, at, selected.as_ref(), &sized));
        let mask = found.ok_or_else(|| self.nothing_there())?;
        let area = bounds(&mask).ok_or(ContentFilled::NothingAround)?;
        let mut image = on.work.before().clone();
        if !content_fill(&mut image, &mask, fill) {
            return Err(ContentFilled::NothingAround);
        }
        on.work.paint(area, &cut(&image, area));
        self.keep_symbol_edit(label, &on);
        Ok(())
    }

    /// Lay the pixels `mask` selects of a canvas-sized `picture` into the symbol.
    pub(crate) fn lay_into_symbol(&mut self, label: &str, r: ElementRef, picture: RgbaImage, mask: &Mask) {
        let Some(mut on) = self.symbol_stroke(r, Way::Replace) else { return };
        let inside = on.selection(mask, (0, 0));
        let Some(area) = bounds(&inside) else { return };
        let new = cut(&on.laid(picture), area);
        let mut part = cut(on.work.before(), area);
        for y in 0..i64::from(part.height()) {
            for x in 0..i64::from(part.width()) {
                let share = inside.get(area.0 + x, area.1 + y);
                if let (Some(old), Some(new)) = (part.get(x, y), new.get(x, y))
                    && share > 0
                {
                    part.set(x, y, mix(old, new, share));
                }
            }
        }
        on.work.paint(area, &part);
        self.keep_symbol_edit(label, &on);
    }

    /// The Bitmap symbol of the one selected instance and whether its erasing is on; `None` if
    /// nothing of it is erased.
    pub fn selected_erasing(&self) -> Option<(u32, bool)> {
        match self.selection.as_slice() {
            [r] => self.erasing_of(*r),
            _ => None,
        }
    }

    /// [`selected_erasing`](Self::selected_erasing) for the object `r`.
    pub fn erasing_of(&self, r: ElementRef) -> Option<(u32, bool)> {
        let Some(ElementKind::Instance { symbol, .. }) = self.element(r).map(|e| &e.kind) else { return None };
        // (A Symbol Editor's symbols are copies.)
        let sym = self.doc.symbols.iter().find(|s| s.id == *symbol).filter(|_| self.symbol_link.is_none())?;
        (sym.kind == SymbolKind::Bitmap && sym.retouch.erased.is_some()).then_some((sym.id, !sym.retouch.erasing_off))
    }

    /// Modify > Symbol > Disable Erasing / Enable Erasing: show the art of Bitmap symbol `id` whole, or
    /// without what was erased from it. What was erased is kept either way.
    pub fn set_erasing(&mut self, id: u32, on: bool) {
        let same = |s: &firecraft_doc::Symbol| s.retouch.erased.is_none() || s.retouch.erasing_off == !on;
        if self.doc.symbols.iter().find(|s| s.id == id).is_none_or(same) {
            return;
        }
        self.edit(if on { "Enable Erasing" } else { "Disable Erasing" }, |s| {
            if let Some(sym) = std::sync::Arc::make_mut(&mut s.doc.symbols).iter_mut().find(|x| x.id == id) {
                sym.retouch.erasing_off = !on;
            }
            refresh_instances(&mut s.doc, id);
        });
    }
}

#[cfg(test)]
mod tests {
    use firecraft_doc::Element;
    use firecraft_raster::effects::Effect;
    use firecraft_raster::mask::Combine;
    use firecraft_raster::transform::Affine;

    use super::*;
    use crate::PaintTool;
    use crate::symbol_paint::tests::{LINE, flat, options, retouch, scaled, stroke, symbol, worst};

    /// The same done to the picture as a bitmap and as a Bitmap symbol at 100%.
    fn both(f: impl Fn(&mut DocState)) -> (DocState, DocState, u32) {
        let (mut a, (mut b, id)) = (flat(), symbol(Affine::IDENTITY));
        f(&mut a);
        f(&mut b);
        (a, b, id)
    }

    fn off(a: &DocState, b: &DocState) -> u8 {
        let (a, b) = (a.doc.render(0), b.doc.render(0));
        a.pixels().iter().zip(b.pixels()).map(|(a, b)| apart(*a, *b)).max().unwrap_or(0)
    }

    /// How far apart two pixels look: colors count by how opaque they are.
    fn apart(a: Rgba, b: Rgba) -> u8 {
        let color = [(a.r, b.r), (a.g, b.g), (a.b, b.b)].iter().map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
        let seen = (u32::from(color) * u32::from(a.a.max(b.a)) + 127) / 255;
        (seen as u8).max(a.a.abs_diff(b.a))
    }

    fn px(d: &DocState, x: i64, y: i64) -> Rgba {
        d.doc.render(0).get(x, y).expect("a pixel")
    }

    #[test]
    fn every_blend_mode_paints_as_on_a_flat_bitmap() {
        for blend in BlendMode::ALL {
            // (Dissolve's grain goes by the pixels' places, which differ.)
            if blend == BlendMode::Dissolve {
                continue;
            }
            for (opacity, softness) in [(100, 0), (60, 70)] {
                let mut o = options();
                o.stroke_size = 9;
                o.stroke_softness = softness;
                o.paint.blend = blend;
                o.paint.opacity = opacity;
                let (a, b, _) = both(|d| stroke(d, PaintTool::Brush, &LINE, &o));
                assert!(off(&a, &b) <= 1, "{blend:?} at {opacity}%: {} off", off(&a, &b));
                // Over paint and an erased place.
                let (a, b, _) = both(|d| {
                    let mut soft = options();
                    soft.stroke_softness = 60;
                    soft.paint.eraser_opacity = 50;
                    stroke(d, PaintTool::Brush, &[(60.5, 90.5), (120.5, 40.5)], &soft);
                    stroke(d, PaintTool::Eraser, &[(110.5, 90.5), (80.5, 40.5)], &soft);
                    stroke(d, PaintTool::Brush, &LINE, &o);
                });
                // (Only a few pixels are more than 2 off: what lay there was a step off, which some
                // modes make larger.)
                let (x, y) = (a.doc.render(0), b.doc.render(0));
                let n = x.pixels().iter().zip(y.pixels()).filter(|(a, b)| apart(**a, **b) > 2).count();
                assert!(off(&a, &b) <= 8 && n <= 6, "{blend:?} at {opacity}%, over work: {} off, {n} far", off(&a, &b));
            }
        }
    }

    #[test]
    fn the_erase_blend_mode_erases_the_art_instead_of_painting_it() {
        let mut o = options();
        o.paint.blend = BlendMode::Erase;
        o.paint.opacity = 40;
        let (mut d, id) = symbol(Affine::IDENTITY);
        stroke(&mut d, PaintTool::Brush, &[(60.5, 50.5), (80.5, 50.5)], &o);
        let r = retouch(&d, id);
        assert!(r.paint.is_none(), "nothing painted");
        assert!(r.erased.is_some());
        // Switched off, the art is whole again.
        d.set_erasing(id, false);
        assert_eq!(off(&flat(), &d), 0);
    }

    #[test]
    fn an_opaque_result_leaves_the_art_under_it_alone() {
        let mut o = options();
        o.paint.blend = BlendMode::Multiply;
        let (mut d, id) = symbol(Affine::IDENTITY);
        // Over the opaque part of the art.
        stroke(&mut d, PaintTool::Brush, &[(50.5, 40.5), (80.5, 50.5)], &o);
        let r = retouch(&d, id);
        assert!(r.paint.is_some() && r.erased.is_none());
    }

    #[test]
    fn paint_with_its_own_opacity_takes_a_blended_stroke() {
        let (mut d, id) = symbol(Affine::IDENTITY);
        stroke(&mut d, PaintTool::Brush, &[(50.5, 50.5), (90.5, 50.5)], &options());
        // As set in the Symbol Editor.
        if let Some(s) = std::sync::Arc::make_mut(&mut d.doc.symbols).iter_mut().find(|s| s.id == id)
            && let Some(p) = &mut s.retouch.paint
        {
            p.opacity = 50.0;
        }
        refresh_instances(&mut d.doc, id);
        let before = d.doc.render(0);
        let mut o = options();
        o.paint.blend = BlendMode::Invert;
        stroke(&mut d, PaintTool::Brush, &[(70.5, 40.5), (70.5, 60.5)], &o);
        let after = d.doc.render(0);
        assert_eq!(before.get(55, 50), after.get(55, 50), "beside the stroke nothing changes");
        let (a, b) = (before.get(70, 50).expect("a pixel"), after.get(70, 50).expect("a pixel"));
        assert!(b.r.abs_diff(255 - a.r) <= 1 && b.g.abs_diff(255 - a.g) <= 1, "{a:?} {b:?}");
    }

    #[test]
    fn erasing_can_be_switched_off_and_on() {
        let (mut d, id) = symbol(scaled(0.5));
        let whole = d.doc.render(0);
        assert_eq!(d.selected_erasing(), None, "nothing erased yet");
        stroke(&mut d, PaintTool::Eraser, &[(90.5, 75.5), (110.5, 75.5)], &options());
        let erased = d.doc.render(0);
        assert_eq!(d.selected_erasing(), Some((id, true)));
        d.set_erasing(id, false);
        assert_eq!(d.history.next_undo(), Some("Disable Erasing"));
        assert!(d.doc.render(0) == whole);
        // Painting leaves it off.
        stroke(&mut d, PaintTool::Brush, &[(80.5, 65.5), (90.5, 65.5)], &options());
        assert_eq!(d.selected_erasing(), Some((id, false)));
        d.undo();
        d.set_erasing(id, true);
        assert!(d.doc.render(0) == erased);
        assert_eq!(d.history.next_undo(), Some("Enable Erasing"));
        // The Eraser switches it on, and what it shows meanwhile is what comes out.
        d.set_erasing(id, false);
        assert!(d.begin_paint(PaintTool::Eraser, 90.5, 85.5, &options()));
        d.extend_paint(100.5, 85.5, false);
        d.flush_paint();
        let live = d.doc.render(0);
        d.end_paint();
        assert_eq!(d.selected_erasing(), Some((id, true)));
        assert!(worst(&live, &d.doc.render(0)) <= 1);
        // Nothing to erase there: it stays as it was.
        d.set_erasing(id, false);
        let steps = d.history.labels().count();
        stroke(&mut d, PaintTool::Eraser, &[(5.5, 5.5), (8.5, 5.5)], &options());
        assert_eq!((d.selected_erasing(), d.history.labels().count()), (Some((id, false)), steps));
    }

    #[test]
    fn a_blended_stroke_while_erasing_is_off_shows_what_it_should() {
        let (mut d, id) = symbol(Affine::IDENTITY);
        stroke(&mut d, PaintTool::Eraser, &[(50.5, 40.5), (90.5, 40.5)], &options());
        d.set_erasing(id, false);
        let mut o = options();
        o.paint.blend = BlendMode::Multiply;
        stroke(&mut d, PaintTool::Brush, &[(60.5, 35.5), (60.5, 60.5)], &o);
        assert_eq!(d.erasing_of(d.selection[0]), Some((id, false)));
        let mut plain = flat();
        stroke(&mut plain, PaintTool::Brush, &[(60.5, 35.5), (60.5, 60.5)], &o);
        assert!(off(&plain, &d) <= 1);
        // Over the see-through part the art has to go: erasing comes on, already during the stroke.
        assert!(d.begin_paint(PaintTool::Brush, 60.5, 60.5, &o));
        d.extend_paint(130.5, 100.5, false);
        d.flush_paint();
        let live = d.doc.render(0);
        assert_eq!(live.get(70, 40).map(|p| p.a), Some(0), "what was erased is gone again");
        d.end_paint();
        assert_eq!(d.erasing_of(d.selection[0]), Some((id, true)));
        assert!(worst(&live, &d.doc.render(0)) <= 1);
    }

    #[test]
    fn marquees_choose_the_symbol_and_delete_from_it() {
        let o = options();
        let (a, mut b, id) = both(|d| {
            d.selection.clear();
            d.marquee((60.0, 50.0, 130.0, 100.0), false, &options(), Combine::Replace);
            assert!(d.pixels.as_ref().is_some_and(|p| p.target.is_some()));
            d.delete();
        });
        assert!(off(&a, &b) <= 1);
        assert_eq!(px(&b, 90, 70).a, 0);
        assert!(b.pixels.is_some(), "the marquee stays");
        assert_eq!(b.history.next_undo(), Some("Delete"));
        assert!(retouch(&b, id).paint.is_none());
        // It can be switched off like the Eraser's work.
        b.set_erasing(id, false);
        assert_eq!(off(&flat(), &b), 0);
        b.undo();
        b.undo();
        assert_eq!(off(&flat(), &b), 0);
        assert!(b.pixels.is_some_and(|p| p.target.is_some()));
        // Soft and round ones, and the Lasso and Magic Wand.
        let (a, b, _) = both(|d| {
            let soft = ToolOptions { marquee_edge: Edge::Feather(12), ..o.clone() };
            d.marquee((60.0, 50.0, 130.0, 100.0), true, &soft, Combine::Replace);
            d.lasso(&[(45.0, 35.0), (80.0, 35.0), (60.0, 60.0)], &o, Combine::Add);
            d.delete();
        });
        assert!(off(&a, &b) <= 1);
        let (a, b, _) = both(|d| {
            d.magic_wand(70.5, 60.5, &ToolOptions { tolerance: 40, ..o.clone() }, Combine::Replace);
            assert!(d.pixels.is_some());
            d.delete();
        });
        assert!(off(&a, &b) <= 1);
    }

    #[test]
    fn a_marquee_on_a_scaled_symbol_deletes_what_it_shows() {
        let turned = Affine { a: 0.4, b: 0.3, c: -0.3, d: 0.4, ..Affine::IDENTITY };
        for m in [scaled(0.5), scaled(1.7), turned] {
            let (mut d, _) = symbol(m);
            let before = d.doc.render(0);
            d.marquee((94.0, 68.0, 106.0, 80.0), false, &options(), Combine::Replace);
            d.delete();
            let after = d.doc.render(0);
            for (x, y) in [(97, 71), (100, 74), (102, 76)] {
                assert_eq!(after.get(x, y).map(|p| p.a), Some(0), "{m:?} at {x}, {y}");
            }
            for (x, y) in [(90, 74), (110, 74), (100, 85)] {
                assert_eq!(after.get(x, y), before.get(x, y), "{m:?} at {x}, {y}");
            }
        }
    }

    #[test]
    fn select_all_and_copy_and_cut_take_the_symbols_pixels() {
        let o = options();
        let (mut a, mut b, _) = both(|d| d.marquee((60.0, 50.0, 100.0, 80.0), false, &options(), Combine::Replace));
        let bitmap = |c: Option<crate::Clipboard>| match c.map(|c| c.elements) {
            Some(e) => match e.first().map(|e| e.kind.clone()) {
                Some(ElementKind::Bitmap(b)) => (b.x, b.y, b.image),
                _ => panic!("not a bitmap"),
            },
            None => panic!("nothing copied"),
        };
        assert!(bitmap(a.copy()) == bitmap(b.copy()));
        assert!(bitmap(a.cut()) == bitmap(b.cut()));
        assert!(off(&a, &b) <= 1);
        let (mut a, mut b, _) = both(|d| {
            d.marquee((60.0, 50.0, 100.0, 80.0), false, &o, Combine::Replace);
            d.bitmap_via(true);
        });
        assert!(off(&a, &b) <= 1);
        assert!(matches!(b.element(b.selection[0]).map(|e| &e.kind), Some(ElementKind::Bitmap(_))));
        a.undo();
        b.undo();
        assert_eq!(off(&a, &b), 0);
        for d in [&mut a, &mut b] {
            d.marquee((60.0, 50.0, 100.0, 80.0), false, &o, Combine::Replace);
            d.select_all();
        }
        let selected = |d: &DocState| d.pixels.as_ref().map(|p| (p.x, p.y, p.mask.bounds()));
        assert_eq!(selected(&a), selected(&b));
    }

    #[test]
    fn a_filter_on_selected_pixels_asks_and_then_makes_a_bitmap() {
        let (mut a, mut b, _) = both(|d| d.marquee((60.0, 50.0, 100.0, 80.0), false, &options(), Combine::Replace));
        assert!(!a.filter_converts() && b.filter_converts());
        for d in [&mut a, &mut b] {
            d.apply_filter(&Effect::Invert, "Invert");
        }
        assert_eq!(off(&a, &b), 0);
        assert!(matches!(b.element(b.selection[0]).map(|e| &e.kind), Some(ElementKind::Bitmap(_))));
        b.undo();
        assert!(matches!(b.element(b.selection[0]).map(|e| &e.kind), Some(ElementKind::Instance { .. })));
    }

    fn fills() -> Vec<(&'static str, ToolOptions)> {
        let blue = ToolOptions { fill: Some(Rgba::new(0, 40, 255, 255)), ..options() };
        let mut plain = blue.clone();
        plain.paint.bucket_tolerance = 60;
        let mut faint = plain.clone();
        faint.paint.opacity = 50;
        faint.paint.bucket_edge = Edge::Feather(6);
        let mut keep = plain.clone();
        keep.paint.preserve_transparency = true;
        let mut multiply = plain.clone();
        multiply.paint.blend = BlendMode::Multiply;
        let mut erase = plain.clone();
        erase.paint.blend = BlendMode::Erase;
        vec![("plain", plain), ("faint", faint), ("keep", keep), ("multiply", multiply), ("erase", erase)]
    }

    #[test]
    fn the_paint_bucket_and_gradient_fill_as_on_a_flat_bitmap() {
        for (name, o) in fills() {
            let (a, b, _) = both(|d| d.paint_bucket(70.5, 60.5, &o));
            assert!(off(&a, &b) <= 1, "{name}: {} off", off(&a, &b));
            assert!(off(&b, &flat()) > 20, "{name} fills");
            assert_eq!(b.history.next_undo(), Some("Fill"));
            // Past the art's edge, in a marquee.
            let (a, b, _) = both(|d| {
                d.marquee((20.0, 50.0, 90.0, 80.0), false, &o, Combine::Replace);
                d.paint_bucket(30.5, 60.5, &o);
            });
            assert!(off(&a, &b) <= 1, "{name} in a marquee: {} off", off(&a, &b));
            let (a, b, _) = both(|d| d.gradient_bitmap((60.5, 50.5), (120.5, 90.5), &o));
            assert!(off(&a, &b) <= 1, "{name} gradient: {} off", off(&a, &b));
        }
    }

    #[test]
    fn a_fill_in_a_marquee_is_solid_on_a_scaled_symbol() {
        let mut o = options();
        o.fill = Some(Rgba::new(0, 40, 255, 255));
        o.paint.bucket_fill_selection = true;
        for s in [0.5, 1.7] {
            let (mut d, id) = symbol(scaled(s));
            d.marquee((94.0, 68.0, 106.0, 80.0), false, &o, Combine::Replace);
            d.paint_bucket(100.5, 74.5, &o);
            for (x, y) in [(97, 71), (100, 74), (102, 76)] {
                let p = px(&d, x, y);
                assert!(p.r == 0 && p.g.abs_diff(40) <= 1 && p.b >= 254 && p.a == 255, "{p:?} at {s}");
            }
            // At the symbol's resolution.
            let b = retouch(&d, id).paint_bitmap().expect("paint");
            assert!(f64::from(b.image.width()).mul_add(s, -12.0).abs() <= s + 0.5, "{} wide", b.image.width());
        }
    }

    /// Stripes with a red spot, on a flat bitmap or as a Bitmap symbol twice as large at 50%.
    fn striped(as_symbol: bool) -> DocState {
        let k = if as_symbol { 2 } else { 1 };
        let mut d = DocState::new(firecraft_doc::Document::new(160, 120, 72.0, None));
        let mut image = RgbaImage::new(120 * k, 80 * k, Rgba::WHITE);
        let k = i64::from(k);
        for y in 0..80 * k {
            for x in 0..120 * k {
                let spot = (50..62).contains(&(x / k)) && (30..42).contains(&(y / k));
                let stripe = if y / k % 8 < 4 { Rgba::new(20, 60, 160, 255) } else { Rgba::new(230, 230, 210, 255) };
                image.set(x, y, if spot { Rgba::new(255, 0, 0, 255) } else { stripe });
            }
        }
        d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x: 20 * k, y: 20 * k, image })), "Add");
        if as_symbol {
            let id = d.convert_to_symbol("S", SymbolKind::Bitmap).expect("a symbol");
            let r = d.selection[0];
            if let Some(ElementKind::Instance { matrix, .. }) = d.element_mut(r).map(|e| &mut e.kind) {
                *matrix = Affine { a: 0.5, d: 0.5, e: 80.0, f: 60.0, ..Affine::IDENTITY };
            }
            refresh_instances(&mut d.doc, id);
        }
        d
    }

    fn red_left(d: &DocState) -> usize {
        d.doc.render(0).pixels().iter().filter(|p| p.a > 0 && p.r > 200 && p.g < 100).count()
    }

    #[test]
    fn content_aware_fill_works_in_the_symbol() {
        for whole in [false, true] {
            let mut d = striped(true);
            assert_eq!(red_left(&d), 144);
            let art = d.doc.symbols[0].layers.clone();
            let mut o = options();
            o.paint.aware_entire_document = whole;
            assert_eq!(d.content_aware_fill(76.5, 56.5, &o), ContentFilled::Done);
            assert_eq!(red_left(&d), 0, "entire document {whole}");
            assert!(d.doc.symbols[0].retouch.paint.is_some() && d.doc.symbols[0].layers == art);
            assert_eq!(d.history.next_undo(), Some("Content-Aware Fill"));
            // The stripes go on through it.
            let clean = d.doc.render(0);
            assert!((52..64).all(|y| {
                let far = |a: Rgba, b: Rgba| a.r.abs_diff(b.r) < 60;
                clean.get(76, y).zip(clean.get(40, y)).is_some_and(|(a, b)| far(a, b))
            }));
            d.undo();
            assert_eq!(red_left(&d), 144);
            // A marquee is filled whole.
            d.marquee((68.0, 48.0, 84.0, 64.0), false, &o, Combine::Replace);
            assert_eq!(d.content_aware_fill(76.5, 56.5, &o), ContentFilled::Done);
            assert_eq!(red_left(&d), 0);
        }
    }

    #[test]
    fn the_content_aware_brush_works_in_the_symbol() {
        for whole in [false, true] {
            let mut d = striped(true);
            let shown = d.doc.render(0);
            let mut o = options();
            o.paint.aware_size = 20;
            o.paint.aware_entire_document = whole;
            assert_eq!(d.begin_content_stroke(72.5, 56.5, &o), Ok(()));
            d.extend_content_stroke(80.5, 56.5);
            let (area, at) = d.content_area().expect("brushed");
            let (l, _, w, _) = area.bounds().expect("brushed");
            assert!((27..=30).contains(&w) && (at.0 + i64::from(l) - 62).abs() <= 1, "{w} wide from {at:?} + {l}");
            let job = d.content_job(true).expect("a job");
            d.content_work_done(job.run());
            let live = d.doc.render(0);
            assert_eq!(red_left(&d), 0, "shown during the stroke");
            assert!(d.doc.symbols[0].retouch.is_empty(), "the symbol gets it at the end");
            assert_eq!(d.end_content_stroke(), ContentFilled::Done);
            assert!(worst(&live, &d.doc.render(0)) <= 1);
            assert!(d.doc.symbols[0].retouch.paint.is_some());
            assert_eq!(d.history.next_undo(), Some("Content-Aware Brush"));
            d.undo();
            assert!(d.doc.render(0) == shown);
            // Esc takes it back.
            assert_eq!(d.begin_content_stroke(72.5, 56.5, &o), Ok(()));
            d.cancel_paint();
            assert!(d.doc.render(0) == shown && d.doc.symbols[0].retouch.is_empty());
        }
    }

    #[test]
    fn the_content_aware_brush_pauses_and_says_why_it_did_nothing() {
        let mut d = striped(true);
        let mut o = options();
        o.paint.aware_size = 14;
        assert_eq!(d.begin_content_stroke(70.5, 56.5, &o), Ok(()));
        d.pause_stroke();
        d.resume_stroke(80.5, 56.5, &o);
        d.extend_content_stroke(82.5, 56.5);
        d.finish_stroke();
        assert!(d.doc.symbols[0].retouch.paint.is_some());
        // Beside the art, on nothing, which isn't to be filled.
        o.paint.aware_fill_transparent = false;
        let steps = d.history.labels().count();
        assert_eq!(d.begin_content_stroke(3.5, 3.5, &o), Ok(()));
        assert_eq!(d.end_content_stroke(), ContentFilled::OnlyTransparent);
        assert_eq!(d.history.labels().count(), steps);
    }
}
