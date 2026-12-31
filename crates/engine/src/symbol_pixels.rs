//! What the pixel selection, the Paint Bucket, the Gradient tool and Content-Aware Fill do to a
//! Bitmap symbol's instance: as on a bitmap, but in the symbol's own pixels
//! ([`firecraft_doc::retouch`]). Strokes are in [`crate::symbol_paint`].

use firecraft_doc::element::{apply_fill_texture, fill_color_at};
use firecraft_doc::retouch::Way;
use firecraft_doc::{Bitmap, ElementKind, Fill};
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
    fn pixels(&self, n: u32) -> u32 {
        if n == 0 { 0 } else { self.amount(f64::from(n)) as u32 }
    }

    fn edge(&self, edge: Edge) -> Edge {
        match edge {
            Edge::Feather(n) => Edge::Feather(self.pixels(n)),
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
        let part = self.symbol_part(picture, (ox, oy, ox + i64::from(w), oy + i64::from(h)));
        let part = match part {
            Some(b) if (b.x, b.y, b.image.width(), b.image.height()) == (ox, oy, w, h) => return b.image,
            part => part,
        };
        let mut out = RgbaImage::new(w, h, Rgba::TRANSPARENT);
        if let Some(b) = part {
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
        let way = match paint.blend {
            BlendMode::Erase => Way::Replace,
            _ if paint.preserve_transparency => Way::Keep,
            _ => Way::Over,
        };
        let Some(mut on) = self.symbol_stroke(r, way) else { return };
        on.press(at);
        let selected = self.selected_part(&on);
        let whole = selected.is_some();
        let sized = PaintOptions { bucket_edge: on.edge(paint.bucket_edge), ..paint.clone() };
        let found = on.region(at, selected, |image, at, selected| bucket_region(image, at, selected, whole, &sized));
        let Some(mask) = found else { return };
        let Some(area) = bounds(&mask) else { return };

        // The fill lies on the canvas as on any object there; its box is the filled pixels'.
        let (ox, oy) = (on.work.origin.0 + area.0, on.work.origin.1 + area.1);
        let (x, y, w, h) = on.route.map_rect(ox as f64, oy as f64, (area.2 - area.0) as f64, (area.3 - area.1) as f64);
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
            let (cx, cy) = on.route.apply(x + 0.5, y + 0.5);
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
        let keep_alpha = paint.preserve_transparency && way == Way::Replace;
        let place = (ox as f64, oy as f64);
        if matches!(paint.blend, BlendMode::Normal | BlendMode::Erase) {
            fill_masked(&mut part, &inside, place, &shade, opacity, paint.blend, keep_alpha, math);
        } else {
            // The blended colors go onto the paint alone, as the brush's.
            let mut layer = RgbaImage::new(part.width(), part.height(), Rgba::TRANSPARENT);
            fill_masked(&mut layer, &inside, place, &shade, 255, BlendMode::Normal, false, math);
            let opacity = layer.blend_against(on.work.before(), (area.0, area.1), opacity, paint.blend, math);
            part.draw_blend_at(&layer, (0, 0), (0, 0), opacity, BlendMode::Normal, math);
        }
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
        on.press(at);
        // What lies around the picture is room, not something to copy.
        fill.picture = on.work.held();
        let selected = self.selected_part(&on);
        let sized = PaintOptions {
            bucket_edge: on.edge(paint.bucket_edge),
            aware_expand: on.pixels(paint.aware_expand),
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
}

#[cfg(test)]
mod tests {
    use firecraft_doc::{Element, SymbolKind};
    use firecraft_raster::effects::Effect;
    use firecraft_raster::mask::Combine;
    use firecraft_raster::transform::Affine;

    use super::*;
    use crate::PaintTool;
    use crate::symbol_paint::tests::{LINE, art, flat, leaning, options, retouch, scaled, sliced, stroke, symbol, worst};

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
    }

    #[test]
    fn blended_strokes_keep_the_blended_color_at_the_strokes_opacity() {
        let points = [(50.5, 50.5), (120.5, 100.5)];
        for blend in BlendMode::ALL {
            let mut o = options();
            o.stroke_softness = 50;
            o.paint.blend = blend;
            o.paint.opacity = 50;
            let (mut d, id) = symbol(Affine::IDENTITY);
            stroke(&mut d, PaintTool::Brush, &points, &o);
            let r = retouch(&d, id);
            if blend == BlendMode::Erase {
                continue;
            }
            assert!(r.erased.is_none(), "{blend:?} erased art");
            // (Dissolve's pixels are whole or missing.)
            if blend != BlendMode::Dissolve {
                let most = r.paint_bitmap().map_or(0, |b| b.image.pixels().iter().map(|p| p.a).max().unwrap_or(0));
                assert!(most <= 128, "{blend:?}: alpha {most}");
            }
        }
        // By numbers: red multiplied at 50% over (200, 200, 100), and the art changed after that.
        let mut d = DocState::new(firecraft_doc::Document::new(100, 80, 72.0, None));
        let art = |c: Rgba| Element::new(ElementKind::Bitmap(Bitmap { x: 0, y: 0, image: RgbaImage::new(100, 80, c) }));
        d.add_element(art(Rgba::new(200, 200, 100, 255)), "Add");
        let id = d.convert_to_symbol("S", SymbolKind::Bitmap).expect("a symbol");
        let mut o = options();
        o.stroke = Some(Rgba::new(255, 0, 0, 255));
        o.stroke_size = 20;
        o.paint.blend = BlendMode::Multiply;
        o.paint.opacity = 50;
        stroke(&mut d, PaintTool::Brush, &[(30.5, 40.5), (60.5, 40.5)], &o);
        assert!(apart(px(&d, 45, 40), Rgba::new(200, 100, 50, 255)) <= 1, "{:?}", px(&d, 45, 40));
        let paint = retouch(&d, id).paint_bitmap().expect("paint").clone();
        assert_eq!(paint.image.get(paint.image.width() as i64 / 2, paint.image.height() as i64 / 2), Some(Rgba::new(200, 0, 0, 128)));
        if let Some(s) = std::sync::Arc::make_mut(&mut d.doc.symbols).iter_mut().find(|s| s.id == id)
            && let Some(ElementKind::Bitmap(b)) = s.layers[0].cells[0].first_mut().map(|e| &mut e.kind)
        {
            b.image = RgbaImage::new(100, 80, Rgba::new(0, 100, 200, 255));
        }
        refresh_instances(&mut d.doc, id);
        assert!(apart(px(&d, 45, 40), Rgba::new(100, 50, 100, 255)) <= 1, "the new art shows: {:?}", px(&d, 45, 40));
    }

    #[test]
    fn a_blended_fill_and_preserve_transparency_leave_the_art_alone() {
        let (a, b, id) = both(|d| {
            let mut o = options();
            o.fill = Some(Rgba::new(0, 40, 255, 255));
            (o.paint.blend, o.paint.opacity, o.paint.preserve_transparency) = (BlendMode::Screen, 40, true);
            o.paint.bucket_fill_selection = true;
            d.marquee((50.0, 40.0, 90.0, 60.0), false, &o, Combine::Replace);
            d.paint_bucket(70.5, 50.5, &o);
            d.pixels = None;
            stroke(d, PaintTool::Brush, &[(60.5, 45.5), (95.5, 55.5)], &o);
        });
        assert!(off(&a, &b) <= 2, "{} off", off(&a, &b));
        assert!(retouch(&b, id).erased.is_none());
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
    fn preserve_transparency_paints_the_color_alone() {
        let mut o = options();
        o.paint.opacity = 50;
        let mut keep = o.clone();
        keep.paint.preserve_transparency = true;
        // On the opaque part it is the same as without it, for each tool.
        type Do = fn(&mut DocState, &ToolOptions);
        let tools: [Do; 3] = [
            |d, o| stroke(d, PaintTool::Brush, &[(60.5, 45.5), (120.5, 55.5)], o),
            |d, o| stroke(d, PaintTool::Pencil, &[(60.5, 45.5), (120.5, 55.5)], o),
            |d, o| {
                let o = ToolOptions { fill: Some(Rgba::new(0, 40, 255, 255)), ..o.clone() };
                d.marquee((60.0, 40.0, 90.0, 60.0), false, &o, Combine::Replace);
                d.paint_bucket(70.5, 50.5, &o);
            },
        ];
        let check = |m: Affine, what: &str, tool: Do| {
            let ((mut a, ida), (mut b, idb)) = (symbol(m), symbol(m));
            tool(&mut a, &o);
            tool(&mut b, &keep);
            let (a, b) = (retouch(&a, ida), retouch(&b, idb));
            assert!(a.same(&b) && b.erased.is_none(), "{what}");
            let paint = b.paint_bitmap().expect("paint");
            assert!(paint.image.pixels().iter().all(|p| p.a <= 128), "{what}: more than the stroke's opacity");
        };
        for (what, tool) in ["Brush", "Pencil", "Paint Bucket"].into_iter().zip(tools) {
            check(Affine::IDENTITY, what, tool);
        }
        check(scaled(0.5), "at half size", |d, o| stroke(d, PaintTool::Brush, &[(80.5, 60.5), (110.5, 65.5)], o));
        // Beside the art it paints nothing.
        let (mut d, id) = symbol(Affine::IDENTITY);
        stroke(&mut d, PaintTool::Brush, &[(10.5, 10.5), (30.5, 12.5)], &keep);
        assert!(retouch(&d, id).is_empty());
    }

    #[test]
    fn preserve_transparency_keeps_the_opacity_over_earlier_work() {
        for opacity in [100, 50, 7] {
            let (a, b, id) = both(|d| {
                let mut soft = options();
                soft.stroke_softness = 60;
                soft.paint.eraser_opacity = 50;
                stroke(d, PaintTool::Brush, &[(60.5, 90.5), (170.5, 60.5)], &soft);
                stroke(d, PaintTool::Eraser, &[(110.5, 90.5), (80.5, 40.5)], &soft);
                let mut keep = options();
                keep.stroke = Some(Rgba::new(10, 200, 90, 255));
                keep.stroke_size = 20;
                keep.stroke_softness = 40;
                keep.paint.opacity = opacity;
                keep.paint.preserve_transparency = true;
                stroke(d, PaintTool::Brush, &LINE, &keep);
            });
            assert!(off(&a, &b) <= 3, "at {opacity}%: {} off", off(&a, &b));
            // Its own color, where it covers all.
            if opacity == 100 {
                let r = retouch(&b, id);
                let p = r.paint_bitmap().expect("paint");
                assert!(p.image.pixels().iter().any(|p| (p.r, p.g, p.b) == (10, 200, 90)));
            }
        }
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
        // The stroke is as see-through as the rest of the paint, like a Normal one.
        assert_eq!(retouch(&d, id).paint.as_ref().map(|p| p.opacity), Some(50.0));
        let (a, b) = (before.get(70, 42).expect("a pixel"), after.get(70, 42).expect("a pixel"));
        assert!(b.r.abs_diff(128) <= 1 && b.g.abs_diff(128) <= 1, "{a:?} {b:?}");
        // Erase needs plain paint: it is made so, looking the same.
        o.paint.blend = BlendMode::Erase;
        stroke(&mut d, PaintTool::Brush, &[(85.5, 40.5), (85.5, 60.5)], &o);
        let erased = d.doc.render(0);
        let mut plain = flat();
        stroke(&mut plain, PaintTool::Brush, &[(85.5, 40.5), (85.5, 60.5)], &o);
        assert_eq!(erased.get(85, 50).map(|p| p.a), Some(px(&plain, 85, 50).a));
        assert!(px(&plain, 85, 50).a <= 1);
        assert!(apart(before.get(55, 50).expect("a pixel"), erased.get(55, 50).expect("a pixel")) <= 1);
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
        let cases = [scaled(0.5), scaled(1.7), turned].into_iter().flat_map(|m| [(m, symbol(m)), (m, sliced(m))]);
        for (m, (mut d, _)) in cases {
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
    fn marquees_and_fills_go_where_they_are_drawn_on_a_distorted_symbol() {
        let mut o = options();
        o.fill = Some(Rgba::new(0, 40, 255, 255));
        o.paint.bucket_fill_selection = true;
        let large = Affine { a: 1.45, d: 1.3, ..Affine::IDENTITY };
        let starts = [symbol(leaning()).0, sliced(leaning()).0, sliced(large).0];
        // (In Classic a fill in a sliced one ends as Fireworks CS shows it.)
        let settings = |d| [(d, false), (d, true)].into_iter().filter(|(d, mx): &(&DocState, bool)| !mx || d.doc.symbols[0].nine.is_none());
        for (start, mx) in starts.iter().flat_map(settings) {
            for fill in [None, Some(false), Some(true)] {
                let mut d = start.clone();
                d.doc.mx_perspective = mx;
                let before = d.doc.render(0);
                d.marquee((94.0, 68.0, 110.0, 84.0), false, &o, Combine::Replace);
                match fill {
                    None => d.delete(),
                    Some(false) => d.paint_bucket(100.5, 74.5, &o),
                    Some(true) => d.gradient_bitmap((94.5, 74.5), (109.5, 74.5), &o),
                }
                for (x, y) in [(97, 71), (100, 76), (106, 80)] {
                    let p = px(&d, x, y);
                    let gray = ((x as f64 + 0.5 - 94.5) / 15.0 * 255.0) as u8;
                    let right = match fill {
                        None => p.a == 0,
                        Some(false) => p.r <= 1 && p.g.abs_diff(40) <= 1 && p.b >= 254 && p.a >= 254,
                        // (Black to white along the drag.)
                        Some(true) => p.r.abs_diff(gray) <= 12 && p.r == p.b && p.a >= 254,
                    };
                    assert!(right, "{fill:?} MX {mx}: {p:?} at {x}, {y}");
                }
                let after = d.doc.render(0);
                for (x, y) in [(90, 74), (114, 76), (100, 63), (100, 89)] {
                    assert_eq!(after.get(x, y), before.get(x, y), "{fill:?} MX {mx} at {x}, {y}");
                }
            }
        }
        // Copied as it is seen.
        for mut d in starts {
            d.marquee((94.0, 68.0, 110.0, 84.0), false, &o, Combine::Replace);
            let copied = d.copy().and_then(|c| c.elements.first().map(|e| e.kind.clone()));
            let Some(ElementKind::Bitmap(b)) = copied else { panic!("not a bitmap") };
            assert_eq!((b.x, b.y, b.image.width(), b.image.height()), (94, 68, 16, 16));
            assert_eq!(b.image.get(5, 5), Some(px(&d, 99, 73)));
        }
    }

    /// [`striped`] as a symbol in perspective, its spot in the middle.
    fn striped_leaning() -> DocState {
        let mut d = striped(true);
        let (id, r) = (d.doc.symbols[0].id, d.selection[0]);
        let quad = [(50.0, 25.0), (110.0, 25.0), (145.0, 100.0), (15.0, 100.0)];
        if let Some(ElementKind::Instance { matrix, .. }) = d.element_mut(r).map(|e| &mut e.kind) {
            *matrix = Affine::rect_to_quad((-120.0, -80.0, 240.0, 160.0), quad).expect("a perspective");
        }
        refresh_instances(&mut d.doc, id);
        d
    }

    /// What the canvas has drawn is what Use Entire Document copies from: the same picture as one
    /// drawn afresh, also once objects have changed since.
    #[test]
    fn the_picture_the_canvas_has_drawn_is_as_good_as_a_new_one() {
        let make = || {
            let (mut d, _) = symbol(leaning());
            for (x, blend, opacity) in [(20, BlendMode::Multiply, 70.0), (90, BlendMode::ColorClassic, 100.0)] {
                let mut e = Element::new(ElementKind::Bitmap(Bitmap { x, y: 25, image: art(70, 80) }));
                (e.blend, e.opacity) = (blend, opacity);
                e.effects.push(firecraft_doc::EffectEntry::from_pairs(&[
                    ("EffectIsVisible", "true"),
                    ("EffectMoaID", "{d04ef8c0-71b3-11d1-8c8200a024cdc039}"),
                    ("gaussian_blur_radius", "3"),
                ]));
                d.add_element(e, "Add");
            }
            d
        };
        let (mut d, mut cache) = (make(), firecraft_doc::RenderCache::new());
        for step in 0..4 {
            match step {
                1 => d.doc.layers[0].cells[0][1].translate(7.0, -3.0),
                2 => d.doc.layers[0].cells[0][2].opacity = 40.0,
                3 => d.doc.layers[0].cells[0][0].translate(2.5, 4.0),
                _ => {}
            }
            // Before the canvas has drawn it, and after.
            let new = d.doc.render(0);
            assert!(d.doc.render_shown(0) == new, "step {step}, not drawn yet");
            assert!(d.doc.render_cached(0, &mut cache) == new, "step {step}, the canvas");
            assert!(d.doc.render_shown(0) == new, "step {step}, drawn");
        }
        // And so a stroke comes to the same.
        let mut o = options();
        o.paint.aware_entire_document = true;
        o.paint.aware_size = 12;
        let brushed = |drawn: bool| {
            let mut d = make();
            if drawn {
                d.doc.render_cached(0, &mut firecraft_doc::RenderCache::new());
            }
            d.selection = vec![ElementRef::new(0, 0)];
            assert_eq!(d.begin_content_stroke(110.5, 75.5, &o), Ok(()));
            d.extend_content_stroke(120.5, 78.5);
            assert_eq!(d.end_content_stroke(), ContentFilled::Done);
            d.doc.render(0)
        };
        assert!(brushed(true) == brushed(false));
    }

    #[test]
    fn content_aware_tools_work_on_a_distorted_symbol() {
        for (whole, guides) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut d = striped_leaning();
            if guides {
                let id = d.doc.symbols[0].id;
                d.set_symbol_nine(id, true);
            }
            let red = red_left(&d);
            assert!(red > 40, "{red}");
            let shown = d.doc.render(0);
            // The middle of what is red.
            let at: Vec<_> = (0..120i64)
                .flat_map(|y| (0..160i64).map(move |x| (x, y)))
                .filter(|p| shown.get(p.0, p.1).is_some_and(|p| p.a > 0 && p.r > 200 && p.g < 100))
                .collect();
            let n = at.len() as f64;
            let x = at.iter().map(|p| p.0 as f64).sum::<f64>() / n + 0.5;
            let y = at.iter().map(|p| p.1 as f64).sum::<f64>() / n + 0.5;
            let mut o = options();
            o.paint.aware_size = 24;
            o.paint.aware_entire_document = whole;
            assert_eq!(d.begin_content_stroke(x - 2.0, y, &o), Ok(()));
            d.extend_content_stroke(x + 2.0, y);
            let (area, at) = d.content_area().expect("brushed");
            let (l, t, w, h) = area.bounds().expect("brushed");
            assert!((26..=31).contains(&w) && (23..=27).contains(&h), "{w} x {h}");
            let middle = (at.0 as f64 + f64::from(l) + f64::from(w) / 2.0, at.1 as f64 + f64::from(t) + f64::from(h) / 2.0);
            assert!((middle.0 - x).abs() <= 1.5 && (middle.1 - y).abs() <= 1.5, "{middle:?} for {x}, {y}");
            let job = d.content_job(true).expect("a job");
            d.content_work_done(job.run());
            let live = d.doc.render(0);
            assert_eq!(d.end_content_stroke(), ContentFilled::Done);
            assert_eq!(red_left(&d), 0, "brush, entire document {whole}, sliced {guides}");
            assert!(worst(&live, &d.doc.render(0)) <= 1);
            d.undo();
            assert_eq!(red_left(&d), red);
            assert_eq!(d.content_aware_fill(x, y, &o), ContentFilled::Done);
            assert_eq!(red_left(&d), 0, "fill, entire document {whole}, sliced {guides}");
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
