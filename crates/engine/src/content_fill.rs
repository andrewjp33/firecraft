//! The Content-Aware Fill tool (FireCraft's own; Fireworks has none): the pixel selection, or the
//! similar pixels around a click, are replaced by what continues their surroundings. It works on
//! a bitmap's pixels, as the Paint Bucket does; see docs/behavior/content-aware-fill.md.

use firecraft_doc::Element;
use firecraft_doc::ElementKind;
use firecraft_raster::content_fill::{ContentFillOptions, content_fill};
use firecraft_raster::{Edge, Rgba};

use crate::{DocState, ToolOptions};

/// What a Content-Aware Fill came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentFilled {
    Done,
    /// No bitmap was clicked, or the pixel selection isn't in one.
    NoBitmap,
    /// The area leaves nothing of the bitmap to copy from.
    NothingAround,
}

impl DocState {
    /// Content-Aware Fill clicked at a canvas point: fills the pixel selection wherever the click
    /// is, or without one the similar pixels connected to the clicked one (the Paint Bucket's
    /// tolerance) and `aware_expand` pixels around them. One undo step; each fill is another
    /// variation, so clicking again gives another try.
    pub fn content_aware_fill(&mut self, x: f64, y: f64, opts: &ToolOptions) -> ContentFilled {
        let mut area_opts = opts.clone();
        area_opts.paint.bucket_fill_selection = true;
        area_opts.paint.bucket_edge = Edge::Hard;
        let Some((area, mut mask)) = self.bucket_mask(x, y, &area_opts) else {
            return ContentFilled::NoBitmap;
        };
        // A marquee on empty canvas: there is no picture to continue.
        let Some(target) = area.target else {
            return ContentFilled::NoBitmap;
        };
        let mut bitmap = area.bitmap;
        if self.pixels.is_none() {
            let clear = |p: Rgba| p.a == 0;
            let clicked_clear = bitmap
                .image
                .get(x.floor() as i64 - bitmap.x, y.floor() as i64 - bitmap.y)
                .is_some_and(clear);
            mask.expand(opts.paint.aware_expand);
            // Grown past the bitmap's own outline it would ask for the transparency to be filled.
            if !clicked_clear {
                for (m, p) in mask.data_mut().iter_mut().zip(bitmap.image.pixels()) {
                    if clear(*p) {
                        *m = 0;
                    }
                }
            }
        }
        // The bitmap was grown to cover the selection: the margin added isn't its picture.
        let picture = match self.element(target).map(|e| &e.kind) {
            Some(ElementKind::Bitmap(b)) => {
                let (l, t) = (b.x - bitmap.x, b.y - bitmap.y);
                Some((l, t, l + i64::from(b.image.width()), t + i64::from(b.image.height())))
            }
            _ => None,
        };
        let fill = ContentFillOptions { reach: opts.paint.aware_reach, seed: self.content_fills, picture };
        if !content_fill(&mut bitmap.image, &mask, fill) {
            return ContentFilled::NothingAround;
        }
        self.content_fills += 1;
        self.edit("Content-Aware Fill", |s| {
            if let Some(Element { kind: ElementKind::Bitmap(b), .. }) = s.element_mut(target) {
                *b = bitmap;
            }
            s.shrink_bitmap(target);
        });
        ContentFilled::Done
    }
}

#[cfg(test)]
mod tests {
    use firecraft_doc::{Bitmap, Document};
    use firecraft_raster::RgbaImage;
    use firecraft_raster::mask::Combine;

    use super::*;
    use crate::ElementRef;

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
}
