//! Live marquee (Fireworks CS3 and later; measured in Fireworks CS6 on 2026-11-26): with the
//! Property inspector's "Live marquee" ticked, changing the Edge of the Marquee, Oval Marquee
//! or Lasso, or the Magic Wand's Tolerance or Edge, redoes the selection the tool just made with the new
//! settings. Each change is a new undo step with the tool's own name ("Select Pixels", "Magic
//! Wand Tool").
//!
//! What CS6 does, and FireCraft with it:
//! * Only the newest selection step is redone, combined with the selection before it as it was
//!   (a marquee added with Shift: only the added part changes).
//! * Only by the tool that made it: the Marquee's Edge leaves an Oval Marquee or Magic Wand
//!   selection alone.
//! * Anything recorded after it ends it, Move included, and so do Undo and Redo: changing the
//!   settings then changes only the tool's settings.
//!
//! FireCraft addition: while a slider or number is dragged, the changes amend one step instead
//! of making a step for every value passed.

use firecraft_raster::mask::Combine;
use firecraft_raster::wand::magic_wand;
use firecraft_raster::Mask;

use crate::{DocState, ElementRef, PixelSelection, ToolOptions};

/// The tool whose settings changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveTool {
    Marquee,
    OvalMarquee,
    /// The Lasso and Polygon Lasso (they share their settings).
    Lasso,
    MagicWand,
}

/// What the selection step did, to do it again.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LiveOp {
    /// A marquee over the pixel-grid box `rect`.
    Marquee { rect: (f64, f64, f64, f64), oval: bool },
    /// A Magic Wand click at canvas (`x`, `y`).
    Wand { x: f64, y: f64 },
    /// A Lasso or Polygon Lasso through `points`.
    Lasso { points: crate::lasso::LassoPoints },
}

impl LiveOp {
    fn tool(&self) -> LiveTool {
        match self {
            Self::Marquee { oval: false, .. } => LiveTool::Marquee,
            Self::Marquee { oval: true, .. } => LiveTool::OvalMarquee,
            Self::Wand { .. } => LiveTool::MagicWand,
            Self::Lasso { .. } => LiveTool::Lasso,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct LiveSelection {
    op: LiveOp,
    target: Option<ElementRef>,
    /// The selection before the step and how the step combined with it.
    base: Option<PixelSelection>,
    combine: Combine,
    /// The selection the step left, and the history right after it: both must still hold.
    after: Option<PixelSelection>,
    serial: u64,
    /// The newest step is a live redo (a drag may amend it).
    redone: bool,
}

impl DocState {
    /// Remember the selection step just done (`op`) for Live marquee.
    pub(crate) fn remember_live(
        &mut self,
        op: LiveOp,
        target: Option<ElementRef>,
        base: Option<PixelSelection>,
        combine: Combine,
    ) {
        self.live_selection = Some(LiveSelection {
            op,
            target,
            base,
            combine,
            after: self.pixels.clone(),
            serial: self.history.serial(),
            redone: false,
        });
    }

    /// Whether `tool`'s last selection can still be redone (nothing happened since).
    pub fn live_selection_for(&self, tool: LiveTool) -> bool {
        self.live_selection.as_ref().is_some_and(|l| {
            l.op.tool() == tool && l.serial == self.history.serial() && l.after == self.pixels
        })
    }

    /// Live marquee: `tool`'s settings changed in `opts`; redo its last selection with them.
    /// `amend`: the change continues a drag of the same control, so a step this made for the
    /// drag's earlier values takes the new result instead of a new step being added. `false` if
    /// there is nothing to redo.
    pub fn live_reselect(&mut self, tool: LiveTool, opts: &ToolOptions, amend: bool) -> bool {
        if !self.live_selection_for(tool) {
            return false;
        }
        let Some(live) = self.live_selection.take() else {
            return false;
        };
        let redo = match &live.op {
            &LiveOp::Marquee { rect, oval } => {
                let (x, y, mask) = self.marquee_mask(rect, oval, opts.marquee_edge);
                Some(("Select Pixels", x, y, mask))
            }
            LiveOp::Lasso { points } => self.lasso_mask(points, opts.lasso_edge).map(|(x, y, mask)| ("Select Pixels", x, y, mask)),
            &LiveOp::Wand { x, y } => self.wand_mask(live.target, x, y, opts).map(|(bx, by, mask)| ("Magic Wand Tool", bx, by, mask)),
        };
        let Some((label, x, y, mask)) = redo else {
            // (The wand without the entire document any more, where there is no bitmap.)
            self.live_selection = Some(live);
            return false;
        };
        let next = Self::combined(live.base.clone(), live.target, x, y, mask, live.combine);
        let redone = if amend && live.redone {
            // The step made earlier in this drag holds the selection from before the drag.
            self.apply_pixels(next, live.target);
            self.revision = self.revision.wrapping_add(1);
            true
        } else {
            self.select_step(label, |s| s.apply_pixels(next, live.target))
        };
        self.live_selection = Some(LiveSelection {
            after: self.pixels.clone(),
            serial: self.history.serial(),
            redone,
            ..live
        });
        true
    }

    /// The Magic Wand's mask for a click at canvas (`x`, `y`) on bitmap `target`, or on the picture as
    /// it's seen: its canvas position and the mask.
    pub(crate) fn wand_mask(&self, target: Option<ElementRef>, x: f64, y: f64, opts: &ToolOptions) -> Option<(i64, i64, Mask)> {
        if opts.wand_entire_document {
            let seen = self.doc.render_shown(self.frame());
            return Some((0, 0, magic_wand(&seen, x.floor() as i64, y.floor() as i64, opts.wand())));
        }
        let b = self.canvas_pixels(target?)?;
        // Fireworks MX works on the bitmap as if it covered the canvas: a click on its transparent
        // part selects the transparent pixels around its picture out to the canvas's edges, not to
        // the bitmap's (and beyond the bitmap, on the canvas, too).
        let (w, h) = (i64::from(b.image.width()), i64::from(b.image.height()));
        let (cw, ch) = (i64::from(self.doc.width), i64::from(self.doc.height));
        let (l, t, r, bottom) = (b.x.min(0), b.y.min(0), (b.x + w).max(cw), (b.y + h).max(ch));
        let (px, py) = ((x.floor() as i64) - l, (y.floor() as i64) - t);
        if (l, t, r, bottom) == (b.x, b.y, b.x + w, b.y + h) {
            return Some((b.x, b.y, magic_wand(&b.image, px, py, opts.wand())));
        }
        let mut area = firecraft_raster::RgbaImage::new((r - l) as u32, (bottom - t) as u32, firecraft_raster::Rgba::TRANSPARENT);
        area.copy_from(&b.image, b.x - l, b.y - t);
        Some((l, t, magic_wand(&area, px, py, opts.wand())))
    }
}

#[cfg(test)]
mod tests {
    use firecraft_doc::Document;
    use firecraft_raster::mask::Combine;
    use firecraft_raster::{Edge, Rgba, RgbaImage};

    use super::LiveTool;
    use crate::{DocState, MarqueeShape, MarqueeStyle, ToolOptions};

    /// 100 x 100: white with a red disc (radius 30) in the middle and a red-ish band at the
    /// bottom that a high tolerance takes in.
    fn doc() -> DocState {
        let mut img = RgbaImage::new(100, 100, Rgba::WHITE);
        for y in 0..100 {
            for x in 0..100 {
                if (x as f64 - 49.5).powi(2) + (y as f64 - 49.5).powi(2) < 900.0 {
                    img.set(x, y, Rgba::new(255, 0, 0, 255));
                } else if y >= 90 {
                    img.set(x, y, Rgba::new(255, 60, 60, 255));
                }
            }
        }
        DocState::new(Document::from_image(img, None))
    }

    fn selected(d: &DocState, x: i64, y: i64) -> u8 {
        d.pixels.as_ref().map_or(0, |p| p.mask.get(x - p.x, y - p.y))
    }

    /// On a bitmap smaller than the canvas, a click on its transparent part selects out to the
    /// canvas's edges (Fireworks MX), around its picture.
    #[test]
    fn wand_reaches_the_canvas_edges() {
        let mut d = DocState::new(firecraft_doc::Document::new(100, 100, 72.0, None));
        let mut img = RgbaImage::new(40, 40, Rgba::TRANSPARENT);
        for y in 15..25 {
            for x in 15..25 {
                img.set(x, y, Rgba::new(255, 0, 0, 255));
            }
        }
        let bitmap = firecraft_doc::Bitmap { x: 30, y: 30, image: img };
        d.add_element(firecraft_doc::Element::new(firecraft_doc::ElementKind::Bitmap(bitmap)), "Bitmap");
        let r = d.selection[0];
        d.magic_wand(32.5, 32.5, &ToolOptions::default(), Combine::Replace);
        assert_eq!((selected(&d, 0, 0), selected(&d, 99, 99), selected(&d, 31, 31)), (255, 255, 255));
        assert_eq!(selected(&d, 50, 50), 0, "the picture stays out");
        assert_eq!(d.pixels.as_ref().and_then(|p| p.target), Some(r));
    }

    #[test]
    fn marquee_edge_redoes_the_marquee() {
        let mut d = doc();
        let mut o = ToolOptions { marquee_edge: Edge::Hard, ..Default::default() };
        d.marquee((10.0, 10.0, 40.0, 40.0), false, &o, Combine::Replace);
        assert_eq!(selected(&d, 10, 10), 255);
        assert_eq!(selected(&d, 9, 20), 0);
        let steps = d.history.labels().count();
        o.marquee_edge = Edge::Feather(10);
        assert!(d.live_reselect(LiveTool::Marquee, &o, false));
        assert!(selected(&d, 10, 10) < 255 && selected(&d, 9, 20) > 0, "feathered now");
        // A new step, with the tool's own name (Fireworks CS6).
        assert_eq!(d.history.labels().count(), steps + 1);
        assert_eq!(d.history.next_undo(), Some("Select Pixels"));
        // Another change redoes it again; undo goes back one change at a time.
        o.marquee_edge = Edge::Hard;
        assert!(d.live_reselect(LiveTool::Marquee, &o, false));
        assert_eq!(selected(&d, 9, 20), 0);
        d.undo();
        assert!(selected(&d, 9, 20) > 0);
    }

    #[test]
    fn only_the_added_marquee_changes() {
        let mut d = doc();
        let mut o = ToolOptions { marquee_edge: Edge::Hard, ..Default::default() };
        d.marquee((5.0, 5.0, 25.0, 25.0), false, &o, Combine::Replace);
        d.marquee((60.0, 60.0, 80.0, 80.0), false, &o, Combine::Add);
        o.marquee_edge = Edge::Feather(4);
        assert!(d.live_reselect(LiveTool::Marquee, &o, false));
        assert_eq!(selected(&d, 5, 5), 255, "the first marquee keeps its hard edge");
        assert_eq!(selected(&d, 4, 15), 0);
        assert!(selected(&d, 59, 70) > 0, "the added one is feathered");
    }

    #[test]
    fn only_the_tool_that_made_it() {
        let mut d = doc();
        let o = ToolOptions { marquee_edge: Edge::Hard, ..Default::default() };
        d.marquee((10.0, 10.0, 40.0, 40.0), true, &o, Combine::Replace);
        assert!(!d.live_reselect(LiveTool::Marquee, &o, false));
        assert!(!d.live_reselect(LiveTool::MagicWand, &o, false));
        assert!(d.live_reselect(LiveTool::OvalMarquee, &o, false));
    }

    #[test]
    fn move_undo_and_redo_end_it() {
        let mut d = doc();
        let mut o = ToolOptions { marquee_edge: Edge::Hard, ..Default::default() };
        d.marquee((10.0, 10.0, 40.0, 40.0), false, &o, Combine::Replace);
        d.move_pixel_selection(5, 0);
        o.marquee_edge = Edge::Feather(3);
        assert!(!d.live_reselect(LiveTool::Marquee, &o, false));
        d.undo();
        assert!(!d.live_reselect(LiveTool::Marquee, &o, false), "not after Undo (CS6)");
        d.redo();
        assert!(!d.live_reselect(LiveTool::Marquee, &o, false));
    }

    #[test]
    fn wand_tolerance_redoes_from_the_same_click() {
        let mut d = doc();
        let mut o = ToolOptions { tolerance: 0, wand_edge: Edge::Hard, ..Default::default() };
        d.magic_wand(50.0, 50.0, &o, Combine::Replace);
        assert_eq!(selected(&d, 50, 95), 0);
        o.tolerance = 80;
        assert!(d.live_reselect(LiveTool::MagicWand, &o, false));
        assert_eq!(selected(&d, 50, 50), 255);
        assert_eq!(selected(&d, 50, 95), 0, "the band isn't connected to the disc");
        assert_eq!(d.history.next_undo(), Some("Magic Wand Tool"));
        assert!(!d.live_reselect(LiveTool::Marquee, &o, false));
    }

    /// Close gaps changed after the click: the selection that ran out is cut off, in the same step
    /// as long as the number is dragged.
    #[test]
    fn closing_gaps_redoes_the_wand() {
        let mut img = RgbaImage::new(120, 100, Rgba::WHITE);
        // A black frame from 20 to 80, 4 thick, with an opening of 11 pixels on the right.
        for y in 20..80 {
            for x in 20..80 {
                let inside = (24..76).contains(&x) && (24..76).contains(&y);
                if !inside && !(x >= 76 && (45..56).contains(&y)) {
                    img.set(x, y, Rgba::BLACK);
                }
            }
        }
        let mut d = DocState::new(Document::from_image(img, None));
        let mut o = ToolOptions::default();
        d.magic_wand(40.0, 40.0, &o, Combine::Replace);
        assert_eq!(selected(&d, 5, 5), 255);
        let steps = d.history.labels().count();
        for gaps in 1..=11 {
            o.wand_gaps = gaps;
            assert!(d.live_reselect(LiveTool::MagicWand, &o, true));
            assert_eq!(selected(&d, 5, 5), if gaps < 11 { 255 } else { 0 }, "{gaps}");
        }
        assert_eq!(d.history.labels().count(), steps + 1);
        assert_eq!([(24, 24), (75, 75), (75, 50), (90, 50)].map(|(x, y)| selected(&d, x, y)), [255, 255, 255, 0]);
    }

    /// Paths that make a frame with an opening, one of them over a hidden object, and no bitmap: the
    /// entire document is what is seen, and the selection applies to no bitmap.
    #[test]
    fn the_wand_on_the_entire_document() {
        let mut d = DocState::new(Document::new(120, 100, 72.0, Some(Rgba::WHITE)));
        let mut o = ToolOptions { fill: Some(Rgba::BLACK), stroke: None, ..Default::default() };
        for r in [(20.0, 20.0, 80.0, 24.0), (20.0, 20.0, 24.0, 80.0), (20.0, 76.0, 80.0, 80.0), (76.0, 20.0, 80.0, 45.0), (76.0, 56.0, 80.0, 80.0)] {
            d.add_shape(r, false, &o);
        }
        d.add_shape((30.0, 30.0, 60.0, 60.0), false, &o);
        d.toggle_object_visible(d.selection[0]);
        d.deselect();
        o.wand_gaps = 11;
        d.magic_wand(40.0, 40.0, &o, Combine::Replace);
        assert!(d.pixels.is_none(), "no bitmap there");
        o.wand_entire_document = true;
        d.magic_wand(40.0, 40.0, &o, Combine::Replace);
        let at = |d: &DocState| [(24, 24), (50, 50), (75, 75), (22, 50), (5, 5), (100, 50)].map(|(x, y)| selected(d, x, y));
        assert_eq!(at(&d), [255, 255, 255, 0, 0, 0]);
        assert_eq!(d.pixels.as_ref().map(|p| p.target), Some(None));
        // Live: open, not on the entire document (which leaves it), and closed again.
        o.wand_gaps = 0;
        assert!(d.live_reselect(LiveTool::MagicWand, &o, false));
        assert_eq!(at(&d), [255, 255, 255, 0, 255, 255]);
        o.wand_entire_document = false;
        assert!(!d.live_reselect(LiveTool::MagicWand, &o, false));
        (o.wand_entire_document, o.wand_gaps) = (true, 11);
        assert!(d.live_reselect(LiveTool::MagicWand, &o, false));
        assert_eq!(at(&d), [255, 255, 255, 0, 0, 0]);
        // And on to a path, on top of the others.
        let count = |d: &DocState| d.doc.layers.iter().map(|l| l.elements(0).len()).sum::<usize>();
        let before = count(&d);
        d.convert_marquee_to_path(&o);
        assert!(d.pixels.is_none() && count(&d) == before + 1);
        let r = d.selection_bounds().expect("the path");
        assert!([(r.0, 24.0), (r.1, 24.0), (r.3, 52.0)].iter().all(|(a, b)| (a - b).abs() < 1.5), "{r:?}");
    }

    /// With a bitmap selected, it's the one the selection applies to, whatever else is seen.
    #[test]
    fn the_wand_on_the_entire_document_keeps_the_bitmap() {
        let mut d = doc();
        let bitmap = crate::ElementRef::new(0, 0);
        let mut o = ToolOptions { fill: Some(Rgba::new(0, 0, 255, 255)), stroke: None, wand_entire_document: true, ..Default::default() };
        d.add_shape((10.0, 0.0, 14.0, 100.0), false, &o);
        d.selection = vec![bitmap];
        d.magic_wand(5.0, 5.0, &o, Combine::Replace);
        assert_eq!([(5, 5), (12, 5), (40, 5)].map(|(x, y)| selected(&d, x, y)), [255, 0, 0], "the path is in the way");
        assert_eq!(d.pixels.as_ref().and_then(|p| p.target), Some(bitmap));
        // A second click adds, for the same bitmap; without the option the path doesn't count.
        d.magic_wand(40.0, 5.0, &o, Combine::Add);
        assert_eq!([(5, 5), (12, 5), (40, 5)].map(|(x, y)| selected(&d, x, y)), [255, 0, 255]);
        assert_eq!(d.pixels.as_ref().and_then(|p| p.target), Some(bitmap));
        o.wand_entire_document = false;
        d.magic_wand(5.0, 5.0, &o, Combine::Replace);
        assert_eq!(selected(&d, 12, 5), 255);
    }

    #[test]
    fn a_drag_amends_one_step() {
        let mut d = doc();
        let mut o = ToolOptions { marquee_edge: Edge::Hard, ..Default::default() };
        d.marquee((10.0, 10.0, 40.0, 40.0), false, &o, Combine::Replace);
        let steps = d.history.labels().count();
        for r in 1..=6 {
            o.marquee_edge = Edge::Feather(r);
            assert!(d.live_reselect(LiveTool::Marquee, &o, true));
        }
        assert_eq!(d.history.labels().count(), steps + 1);
        assert!(selected(&d, 5, 20) > 0, "feather 6 reaches 5 pixels out");
        d.undo();
        assert_eq!(selected(&d, 9, 20), 0, "one undo: back to the hard edge");
    }

    fn style(s: MarqueeStyle, n: (u32, u32)) -> ToolOptions {
        ToolOptions { marquee_style: s, marquee_ratio: n, marquee_size: n, ..Default::default() }
    }

    #[test]
    fn fixed_ratio_as_measured() {
        let b = |a, b, o: &ToolOptions| DocState::marquee_drag_box(a, b, o, MarqueeShape::default());
        // 1:2, the height follows the pointer (Fireworks MX and CS6, 2026-11-26).
        let o = style(MarqueeStyle::FixedRatio, (1, 2));
        assert_eq!(b((13.0, 11.0), (113.0, 51.0), &o), (13.0, 11.0, 33.0, 51.0));
        assert_eq!(b((113.0, 111.0), (93.0, 21.0), &o), (68.0, 21.0, 113.0, 111.0));
        assert_eq!(b((123.0, 93.0), (23.0, 73.0), &o), (113.0, 73.0, 123.0, 93.0));
        // 2:1, the width follows it.
        let o = style(MarqueeStyle::FixedRatio, (2, 1));
        assert_eq!(b((23.0, 13.0), (123.0, 33.0), &o), (23.0, 13.0, 123.0, 63.0));
        assert_eq!(b((23.0, 13.0), (53.0, 73.0), &o), (23.0, 13.0, 53.0, 28.0));
        assert_eq!(b((23.0, 13.0), (26.0, 14.0), &o), (23.0, 13.0, 26.0, 15.0));
        // 3:1 rounds: 7 wide is 2 high, 8 wide 3 high.
        let o = style(MarqueeStyle::FixedRatio, (3, 1));
        assert_eq!(b((13.0, 11.0), (20.0, 51.0), &o), (13.0, 11.0, 20.0, 13.0));
        assert_eq!(b((13.0, 11.0), (21.0, 51.0), &o), (13.0, 11.0, 21.0, 14.0));
        // 1:1, the height.
        let o = style(MarqueeStyle::FixedRatio, (1, 1));
        assert_eq!(b((13.0, 11.0), (113.0, 31.0), &o), (13.0, 11.0, 33.0, 31.0));
        assert_eq!(b((13.0, 11.0), (33.0, 91.0), &o), (13.0, 11.0, 93.0, 91.0));
    }

    /// Shift and Alt, as measured in Fireworks MX (2026-12-26).
    #[test]
    fn shift_and_alt_shape_the_box_as_measured() {
        let shape = |square, center| MarqueeShape { square, center };
        let at = |a, b, o: &ToolOptions, s| DocState::marquee_drag_box(a, b, o, s);
        let o = style(MarqueeStyle::Normal, (1, 1));
        let (a, b) = ((100.0, 100.0), (160.0, 130.0));
        assert_eq!(at(a, b, &o, shape(false, false)), (100.0, 100.0, 160.0, 130.0));
        assert_eq!(at(a, b, &o, shape(true, false)), (100.0, 100.0, 160.0, 160.0), "the longer side");
        assert_eq!(at(a, b, &o, shape(false, true)), (40.0, 70.0, 160.0, 130.0));
        assert_eq!(at(a, b, &o, shape(true, true)), (40.0, 40.0, 160.0, 160.0));
        assert_eq!(at(a, (130.0, 170.0), &o, shape(true, false)), (100.0, 100.0, 170.0, 170.0));
        assert_eq!(at(a, (40.0, 70.0), &o, shape(true, false)), (40.0, 40.0, 100.0, 100.0));
        // Fixed Ratio 1:2 and Fixed Size: Shift changes nothing, Alt centers.
        let (a, b) = ((100.0, 80.0), (160.0, 100.0));
        let o = style(MarqueeStyle::FixedRatio, (1, 2));
        assert_eq!(at(a, b, &o, shape(true, false)), (100.0, 80.0, 110.0, 100.0));
        assert_eq!(at(a, b, &o, shape(false, true)), (90.0, 60.0, 110.0, 100.0));
        assert_eq!(at(a, b, &o, shape(true, true)), (90.0, 60.0, 110.0, 100.0));
        let o = style(MarqueeStyle::FixedSize, (64, 64));
        assert_eq!(at(a, b, &o, shape(true, false)), (160.0, 100.0, 224.0, 164.0));
        assert_eq!(at(a, b, &o, shape(false, true)), (128.0, 68.0, 192.0, 132.0));
    }

    #[test]
    fn fixed_size_sits_under_the_pointer() {
        let o = style(MarqueeStyle::FixedSize, (64, 64));
        assert_eq!(DocState::marquee_drag_box((153.0, 126.0), (103.4, 76.9), &o, MarqueeShape::default()), (103.0, 76.0, 167.0, 140.0));
        // Cut to the canvas when it's made (MX: let go at 183,136 on 200 x 150 gave 17 x 14).
        let mut d = DocState::new(Document::from_image(RgbaImage::new(200, 150, Rgba::WHITE), None));
        let r = DocState::marquee_drag_box((183.0, 136.0), (183.0, 136.0), &o, MarqueeShape::default());
        d.marquee(r, false, &o, Combine::Replace);
        let p = d.pixels.as_ref().expect("selected");
        let (x, y, w, h) = p.mask.bounds().expect("not empty");
        assert_eq!((i64::from(x) + p.x, i64::from(y) + p.y, w, h), (183, 136, 17, 14));
    }
}
