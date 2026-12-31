//! The Content-Aware Fill tool (FireCraft's own; Fireworks has none): the similar pixels around a
//! click, or the pixel selection, are replaced by what continues their surroundings. It takes the
//! area as the Paint Bucket does; see docs/behavior/content-aware-fill.md.

use firecraft_doc::{Bitmap, Element, ElementKind};
use firecraft_raster::content_fill::{ContentFillOptions, content_fill, mix};
use firecraft_raster::blend::BlendMode;
use firecraft_raster::mask::Combine;
use firecraft_raster::wand::magic_wand;
use firecraft_raster::{AntiAliasStyle, Edge, Mask, Rgba, RgbaImage, WandOptions};

use crate::paint::FillArea;
use crate::{DocState, ElementRef, PaintOptions, ToolOptions};

/// What a Content-Aware Fill came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentFilled {
    Done,
    /// No bitmap was clicked, or the pixel selection isn't in one.
    NoBitmap,
    /// Without Fill Selection, a click beside the pixel selection.
    OutsideSelection,
    /// The area leaves nothing to copy from.
    NothingAround,
    /// Without Fill Transparent Pixels, a brush stroke over nothing else.
    OnlyTransparent,
}

/// The step's name in the History panel.
const LABEL: &str = "Content-Aware Fill";

/// The part of `image` a click on its pixel (`x`, `y`) fills: `selected` (of the image's size)
/// whole with Fill Selection, else the similar pixels connected to the clicked one, grown by
/// Expand and given the Edge, inside the selection if there is one.
pub(crate) fn area_at(image: &RgbaImage, (x, y): (i64, i64), selected: Option<&Mask>, paint: &PaintOptions) -> Option<Mask> {
    if let Some(sel) = selected.filter(|_| paint.aware_fill_selection) {
        return (!sel.is_empty()).then(|| sel.clone());
    }
    let clicked = image.get(x, y)?;
    let mut region = magic_wand(
        image,
        x,
        y,
        WandOptions {
            tolerance: paint.bucket_tolerance,
            edge: Edge::Hard,
            aa_style: AntiAliasStyle::Classic,
            close_gaps: 0,
            contiguous: true,
        },
    );
    if let Some(sel) = selected {
        region.combine(sel, Combine::Intersect);
    }
    if region.is_empty() {
        return None;
    }
    region.expand(paint.aware_expand);
    // The edge softens outward: what was clicked is replaced whole, or a ghost of it would stay.
    let mut area = region.clone();
    match paint.bucket_edge {
        Edge::Hard => {}
        Edge::AntiAlias => {
            area.expand(1);
            area.data_mut().iter_mut().for_each(|v| *v = (*v).min(128));
        }
        Edge::Feather(n) => {
            area.expand(n / 2);
            area.feather(n);
        }
    }
    area.combine(&region, Combine::Add);
    if let Some(sel) = selected {
        area.combine(sel, Combine::Intersect);
    }
    // Grown past the picture's own outline it would ask for the transparency there to be filled.
    if clicked.a != 0 {
        for (m, p) in area.data_mut().iter_mut().zip(image.pixels()) {
            if p.a == 0 {
                *m = 0;
            }
        }
    }
    (!area.is_empty()).then_some(area)
}

impl DocState {
    /// Content-Aware Fill clicked at a canvas point. It takes the area as the Paint Bucket does
    /// (its tolerance and edge, `aware_expand` pixels around it too), or the whole pixel selection
    /// with Fill Selection. One undo step; each fill is another variation, so clicking again
    /// gives another try.
    ///
    /// With Use Entire Document both the area and what is copied come from the picture as it
    /// looks, and with no bitmap to put the result in, it goes into a new one.
    pub fn content_aware_fill(&mut self, x: f64, y: f64, opts: &ToolOptions) -> ContentFilled {
        let paint = &opts.paint;
        let fill = ContentFillOptions {
            seed: self.content_fills,
            even_out: paint.aware_match_colors,
            picture: None,
        };
        let on_symbol = |s: &Self, r: &ElementRef| s.paints_on_symbol(*r);
        let made = if paint.aware_entire_document {
            if let (Some(r), _) = self.lay_into(x, y)
                && on_symbol(self, &r)
            {
                return match self.document_filled((x, y), paint, fill) {
                    Ok((picture, mask)) => {
                        self.content_fills += 1;
                        self.lay_into_symbol(LABEL, r, picture, &mask);
                        ContentFilled::Done
                    }
                    Err(why) => why,
                };
            }
            self.fill_from_document((x, y), paint, fill)
        } else if let Some(r) = self.paint_target(x, y).filter(|r| on_symbol(self, r)) {
            return match self.content_fill_symbol(LABEL, r, (x, y), paint, fill) {
                Ok(()) => {
                    self.content_fills += 1;
                    ContentFilled::Done
                }
                Err(why) => why,
            };
        } else {
            self.fill_from_bitmap((x, y), paint, fill).map(|area| (area, None))
        };
        match made {
            Ok((area, layer)) => {
                self.content_fills += 1;
                self.put_filled(LABEL, area, layer);
                ContentFilled::Done
            }
            Err(why) => why,
        }
    }

    /// Why a click found nothing to fill.
    pub(crate) fn nothing_there(&self) -> ContentFilled {
        if self.pixels.is_some() { ContentFilled::OutsideSelection } else { ContentFilled::NoBitmap }
    }

    /// The bitmap's area filled from its own pixels.
    fn fill_from_bitmap(
        &self,
        (x, y): (f64, f64),
        paint: &PaintOptions,
        mut fill: ContentFillOptions,
    ) -> Result<FillArea, ContentFilled> {
        let (mut area, _) = self.fill_target(x, y).ok_or(ContentFilled::NoBitmap)?;
        // Without a target (a marquee on empty canvas) there is no picture to continue.
        let Some(ElementKind::Bitmap(own)) = area.target.and_then(|t| self.element(t)).map(|e| &e.kind) else {
            return Err(ContentFilled::NoBitmap);
        };
        let b = &mut area.bitmap;
        // It was grown to cover the selection: the margin added isn't its picture.
        let (l, t) = (own.x - b.x, own.y - b.y);
        fill.picture = Some((l, t, l + i64::from(own.image.width()), t + i64::from(own.image.height())));
        let selected = self.pixels.as_ref().map(|p| p.on(b));
        let at = (x.floor() as i64 - b.x, y.floor() as i64 - b.y);
        let mask = area_at(&b.image, at, selected.as_ref(), paint).ok_or_else(|| self.nothing_there())?;
        if content_fill(&mut b.image, &mask, fill) { Ok(area) } else { Err(ContentFilled::NothingAround) }
    }

    /// The bitmap that pixels of the picture as it looks can be laid into at a canvas point (`None`:
    /// a new one), and the layer it is on.
    pub(crate) fn lay_into(&self, x: f64, y: f64) -> (Option<ElementRef>, Option<usize>) {
        let target = self.paint_target(x, y);
        if self.works_on_painting() {
            return (target, None);
        }
        let layer = target.or_else(|| self.hit_test(x, y)).map(|r| r.layer);
        let plain = |e: &Element| e.effects.is_empty() && e.opacity >= 100.0 && e.blend == BlendMode::Normal;
        (target.filter(|t| !t.is_nested() && self.element(*t).is_some_and(plain)), layer)
    }

    /// The picture as it looks with the area at a canvas point filled from all of it at full
    /// strength, and that area.
    fn document_filled(
        &self,
        (x, y): (f64, f64),
        paint: &PaintOptions,
        fill: ContentFillOptions,
    ) -> Result<(RgbaImage, Mask), ContentFilled> {
        let mut picture = self.doc.render_shown(self.frame());
        let (w, h) = (picture.width(), picture.height());
        let selected = self.pixels.as_ref().map(|p| p.local(0, 0, w, h));
        let at = (x.floor() as i64, y.floor() as i64);
        let mask = area_at(&picture, at, selected.as_ref(), paint).ok_or_else(|| self.nothing_there())?;
        // Filled at full strength here; the soft edge is for laying it down.
        let mut whole = mask.clone();
        whole.data_mut().iter_mut().filter(|v| **v > 0).for_each(|v| *v = 255);
        if content_fill(&mut picture, &whole, fill) { Ok((picture, mask)) } else { Err(ContentFilled::NothingAround) }
    }

    /// An area of the picture as it looks, filled from all of it, laid into the bitmap being
    /// edited, selected or clicked, else into a new one on the layer returned (`None`: the current
    /// one). A bitmap that shows its pixels changed (effects, opacity, a blending mode, a mask or
    /// group around it) gets a new one above it: what is laid down is meant to look as it is.
    fn fill_from_document(
        &self,
        (x, y): (f64, f64),
        paint: &PaintOptions,
        fill: ContentFillOptions,
    ) -> Result<(FillArea, Option<usize>), ContentFilled> {
        let (picture, mask) = self.document_filled((x, y), paint, fill)?;
        let (target, layer) = self.lay_into(x, y);
        let own = match target.and_then(|t| self.element(t)).map(|e| &e.kind) {
            Some(ElementKind::Bitmap(b)) => Some(b),
            _ => None,
        };
        let (ml, mt, mw, mh) = mask.bounds().ok_or(ContentFilled::NothingAround)?;
        let (mut l, mut t) = (i64::from(ml), i64::from(mt));
        let (mut r, mut b) = (l + i64::from(mw), t + i64::from(mh));
        if let Some(own) = own {
            (l, t) = (l.min(own.x), t.min(own.y));
            (r, b) = (r.max(own.x + i64::from(own.image.width())), b.max(own.y + i64::from(own.image.height())));
        }
        let mut image = RgbaImage::new((r - l) as u32, (b - t) as u32, Rgba::TRANSPARENT);
        if let Some(own) = own {
            image.copy_from(&own.image, own.x - l, own.y - t);
        }
        for cy in i64::from(mt)..i64::from(mt + mh) {
            for cx in i64::from(ml)..i64::from(ml + mw) {
                let share = mask.get(cx, cy);
                if let (Some(new), Some(old)) = (picture.get(cx, cy), image.get(cx - l, cy - t))
                    && share > 0
                {
                    image.set(cx - l, cy - t, mix(old, new, share));
                }
            }
        }
        let bitmap = Bitmap { x: l, y: t, image };
        Ok((FillArea { target: target.filter(|_| own.is_some()), bitmap }, layer))
    }
}

#[cfg(test)]
mod tests {
    use firecraft_doc::Document;

    use super::*;

    const RED: Rgba = Rgba::new(255, 0, 0, 255);

    /// Stripes with a red spot (30,20 to 40,30), its rim blended with them, at 10,5 on the canvas.
    fn stripes(_: i64, y: i64) -> Rgba {
        if y % 8 < 4 { Rgba::new(20, 60, 160, 255) } else { Rgba::new(230, 230, 210, 255) }
    }

    fn doc() -> (DocState, ElementRef) {
        let mut d = DocState::new(Document::new(120, 90, 72.0, Some(Rgba::WHITE)));
        let mut image = RgbaImage::new(80, 60, Rgba::WHITE);
        for y in 0..60 {
            for x in 0..80 {
                image.set(x, y, stripes(x, y));
                if (29..41).contains(&x) && (19..31).contains(&y) {
                    let s = stripes(x, y);
                    image.set(x, y, Rgba::new(s.r / 2 + 127, s.g / 2, s.b / 2, 255));
                }
                if (30..40).contains(&x) && (20..30).contains(&y) {
                    image.set(x, y, RED);
                }
            }
        }
        d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x: 10, y: 5, image })), "Add");
        let r = d.selection[0];
        (d, r)
    }

    fn image(d: &DocState, r: ElementRef) -> Bitmap {
        match d.element(r).map(|e| &e.kind) {
            Some(ElementKind::Bitmap(b)) => b.clone(),
            other => panic!("not a bitmap: {other:?}"),
        }
    }

    fn all_stripes(b: &Bitmap) -> bool {
        (0..60).all(|y| (0..80).all(|x| b.image.get(x, y) == Some(stripes(x, y))))
    }

    #[test]
    fn fills_the_selection_in_one_undo_step() {
        let (mut d, r) = doc();
        let o = ToolOptions::default();
        let before = image(&d, r);
        d.marquee((37.0, 22.0, 53.0, 38.0), false, &o, Combine::Replace);
        // Wherever the click is; the selection stays for another try.
        assert_eq!(d.content_aware_fill(3.0, 3.0, &o), ContentFilled::Done);
        assert!(all_stripes(&image(&d, r)));
        assert_eq!((image(&d, r).x, image(&d, r).y), (10, 5));
        assert!(d.pixels.is_some());
        d.undo();
        assert_eq!(image(&d, r).image.pixels(), before.image.pixels());
    }

    #[test]
    fn a_click_takes_the_similar_pixels_and_their_soft_rim() {
        let (mut d, r) = doc();
        let mut o = ToolOptions::default();
        assert_eq!(o.paint.aware_expand, 2);
        assert_eq!(d.content_aware_fill(45.5, 30.5, &o), ContentFilled::Done);
        assert!(all_stripes(&image(&d, r)));
        d.undo();
        o.paint.aware_expand = 0;
        d.content_aware_fill(45.5, 30.5, &o);
        assert!(!all_stripes(&image(&d, r)), "the rim is left");
    }

    #[test]
    fn a_selection_past_the_edge_extends_the_picture() {
        let (mut d, r) = doc();
        let o = ToolOptions::default();
        d.marquee((70.0, 5.0, 100.0, 65.0), false, &o, Combine::Replace);
        assert_eq!(d.content_aware_fill(95.0, 30.0, &o), ContentFilled::Done);
        let b = image(&d, r);
        assert_eq!((b.image.width(), b.image.height()), (90, 60));
        assert!((0..60).all(|y| b.image.get(88, y) == Some(stripes(88, y))));
    }

    #[test]
    fn says_why_nothing_was_filled() {
        let (mut d, _) = doc();
        let o = ToolOptions::default();
        d.marquee((0.0, 0.0, 120.0, 90.0), false, &o, Combine::Replace);
        assert_eq!(d.content_aware_fill(45.0, 30.0, &o), ContentFilled::NothingAround);
        // All of the bitmap but nothing around it: the margin isn't something to copy, or the
        // picture would be wiped.
        let r = d.selection.first().copied().or(d.pixels.as_ref().and_then(|p| p.target));
        let before = r.map(|r| image(&d, r));
        d.marquee((10.0, 5.0, 90.0, 65.0), false, &o, Combine::Replace);
        assert_eq!(d.content_aware_fill(45.0, 30.0, &o), ContentFilled::NothingAround);
        if let Some(p) = d.pixels.as_mut() {
            p.cover((0, 0, 120, 90));
        }
        assert_eq!(d.content_aware_fill(45.0, 30.0, &o), ContentFilled::NothingAround);
        assert_eq!(r.map(|r| image(&d, r)), before);
        d.deselect();
        assert_eq!(d.content_aware_fill(3.0, 3.0, &o), ContentFilled::NoBitmap);
    }

    fn count(d: &DocState) -> usize {
        d.doc.frames.first().map_or(0, |_| d.doc.layers.iter().map(|l| l.elements(d.frame()).len()).sum())
    }

    /// Without Fill Selection a click in the selection takes the similar pixels, up to its edge.
    #[test]
    fn the_tolerance_works_inside_a_selection() {
        let (mut d, r) = doc();
        let mut o = ToolOptions::default();
        o.paint.aware_fill_selection = false;
        o.paint.aware_expand = 0;
        o.paint.bucket_edge = Edge::Hard;
        // Over the spot's left half (it starts at 40 on the canvas) and some stripes.
        d.marquee((30.0, 20.0, 45.0, 40.0), false, &o, Combine::Replace);
        let b = image(&d, r);
        let selected = d.pixels.as_ref().map(|p| p.on(&b));
        let area = |o: &ToolOptions| area_at(&b.image, (32, 25), selected.as_ref(), &o.paint).map(|m| [29, 32, 37].map(|x| m.get(x, 25)));
        assert_eq!(area(&o), Some([0, 255, 0]), "similar and selected");
        o.paint.aware_expand = 1;
        o.paint.bucket_edge = Edge::AntiAlias;
        assert_eq!(area(&o), Some([255, 255, 0]), "grown, but not past the selection");
        o.paint.aware_fill_selection = true;
        assert_eq!(area(&o), Some([255, 255, 0]), "the whole selection");
        o.paint.aware_fill_selection = false;
        assert_eq!(d.content_aware_fill(42.5, 30.5, &o), ContentFilled::Done);
        assert_eq!(d.content_aware_fill(60.5, 30.5, &o), ContentFilled::OutsideSelection);
    }

    #[test]
    fn a_feathered_edge_leaves_no_ghost() {
        let (mut d, r) = doc();
        let mut o = ToolOptions::default();
        o.paint.bucket_edge = Edge::Feather(6);
        assert_eq!(d.content_aware_fill(45.5, 30.5, &o), ContentFilled::Done);
        assert!(all_stripes(&image(&d, r)));
    }

    /// Use Entire Document: a marquee on empty canvas over a bitmap that isn't being edited is
    /// filled from what is seen, in a new bitmap; the one below stays as it was.
    #[test]
    fn the_entire_document_fills_a_new_bitmap() {
        let (mut d, r) = doc();
        let mut o = ToolOptions::default();
        o.paint.aware_entire_document = true;
        let before = image(&d, r);
        d.deselect();
        d.marquee((37.0, 22.0, 53.0, 38.0), false, &o, Combine::Replace);
        if let Some(p) = d.pixels.as_mut() {
            p.target = None;
        }
        d.selection.clear();
        assert_eq!(d.content_aware_fill(45.0, 30.0, &o), ContentFilled::Done);
        let new = d.pixels.as_ref().and_then(|p| p.target).filter(|n| *n != r);
        let new = new.map(|n| image(&d, n));
        assert_eq!(new.map(|b| (b.x, b.y, b.image.width(), b.image.height())), Some((37, 22, 16, 16)));
        let seen = d.doc.render(0);
        assert!((0..60).all(|y| (0..80).all(|x| seen.get(x + 10, y + 5) == Some(stripes(x, y)))));
        d.undo();
        assert_eq!(image(&d, r), before);
        assert_eq!(count(&d), 1);
    }

    /// A bitmap that shows its pixels changed isn't what the result is laid into.
    #[test]
    fn a_translucent_bitmap_is_covered_by_a_new_one() {
        let (mut d, r) = doc();
        let mut o = ToolOptions::default();
        o.paint.aware_entire_document = true;
        d.edit("Opacity", |s| {
            if let Some(e) = s.element_mut(r) {
                e.opacity = 50.0;
            }
        });
        let want = d.doc.render(0).get(80, 25);
        d.marquee((37.0, 22.0, 53.0, 38.0), false, &o, Combine::Replace);
        assert_eq!(d.pixels.as_ref().and_then(|p| p.target), Some(r));
        // The new one is plain: another try goes into it.
        for _ in 0..2 {
            assert_eq!(d.content_aware_fill(45.5, 25.5, &o), ContentFilled::Done);
            assert_eq!(count(&d), 2);
            assert_eq!(d.doc.render(0).get(45, 25), want);
        }
    }

    /// Use Entire Document covers a path, which has no pixels of its own.
    #[test]
    fn the_entire_document_covers_a_path() {
        let (mut d, _) = doc();
        let mut o = ToolOptions { fill: Some(Rgba::new(0, 200, 0, 255)), stroke: None, ..ToolOptions::default() };
        d.add_shape((60.0, 40.0, 70.0, 50.0), false, &o);
        d.deselect();
        assert_eq!(d.content_aware_fill(65.0, 45.0, &o), ContentFilled::NoBitmap);
        o.paint.aware_entire_document = true;
        assert_eq!(d.content_aware_fill(65.0, 45.0, &o), ContentFilled::Done);
        assert_eq!(count(&d), 3);
        assert_eq!(d.doc.render(0).get(65, 45), Some(stripes(55, 40)));
    }

    /// Without Use Entire Document neither the fill nor the brush ever makes an object, whatever is
    /// selected and wherever the click is: they change the bitmap they copy from.
    #[test]
    fn without_the_entire_document_never_a_new_bitmap() {
        let mut seed = 11u32;
        let mut rnd = move |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % n
        };
        let count = |d: &DocState| {
            fn all(e: &Element) -> usize {
                1 + match &e.kind {
                    ElementKind::Group(c) => c.iter().map(all).sum(),
                    ElementKind::Masked { content, .. } => content.iter().map(all).sum(),
                    _ => 0,
                }
            }
            d.doc.layers.iter().flat_map(|l| l.elements(0)).map(all).sum::<usize>()
        };
        let mut filled = 0;
        for _ in 0..12 {
            let (mut d, _) = doc();
            for (x, y, alpha) in [(50, 40, 255), (5, 50, 120)] {
                let mut image = RgbaImage::new(40, 30, Rgba::TRANSPARENT);
                for y in 0..30 {
                    (0..40).for_each(|x| image.set(x, y, Rgba { a: alpha, ..stripes(x, y) }));
                }
                d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x, y, image })), "Add");
            }
            let mut o = ToolOptions::default();
            for _ in 0..60 {
                let (x, y) = (f64::from(rnd(140)) - 9.5, f64::from(rnd(110)) - 9.5);
                let before = count(&d);
                match rnd(12) {
                    0 => d.deselect(),
                    1 => d.selection = d.hit_test(x, y).into_iter().collect(),
                    2 | 3 => d.marquee((x, y, x + 25.0, y + 20.0), rnd(2) == 0, &o, Combine::Replace),
                    4 => d.magic_wand(x, y, &o, Combine::Replace),
                    5 => d.select_all(),
                    6 => d.undo(),
                    7 => {
                        o.paint.aware_fill_selection = rnd(2) == 0;
                        o.paint.aware_fill_transparent = rnd(2) == 0;
                    }
                    8 => {
                        if d.begin_content_stroke(x, y, &o).is_ok() {
                            d.extend_content_stroke(x + 12.0, y + 5.0);
                            d.end_content_stroke();
                        }
                        assert_eq!(count(&d), before, "a stroke at {x},{y}");
                    }
                    _ => {
                        filled += u32::from(d.content_aware_fill(x, y, &o) == ContentFilled::Done);
                        assert_eq!(count(&d), before, "a fill at {x},{y}");
                    }
                }
            }
        }
        assert!(filled > 40, "{filled} fills");
    }
}
