//! Fireworks CS's Auto Shapes: drawing them and dragging their control points
//! ([`firecraft_doc::auto_shape`] knows the shapes; docs/behavior/auto-shapes.md).

use firecraft_doc::auto_shape::{self, Handle, Keys, ShapeKind, Tip};

use crate::{DocState, ElementRef, ToolOptions};

/// An Auto Shape's texts (the Measure Tool's length) laid out and drawn again, by
/// Fireworks CS's rules (`cs`) or Fireworks MX's; always `true`.
fn redraw_labels(e: &mut firecraft_doc::Element, cs: bool) -> bool {
    if let firecraft_doc::ElementKind::Group(children) = &mut e.kind {
        for c in children {
            if let firecraft_doc::ElementKind::Text(t) = &mut c.kind {
                t.cs_drawing = cs;
                crate::text::refresh(t);
            }
        }
    }
    true
}

impl DocState {
    /// The selected Auto Shapes (or those the selected objects are in) painted again as they want
    /// after a fill or stroke change: an Arrow Line's filled heads take its fill, a Measure
    /// Tool's length its fill color, an end without a head stays bare.
    pub(crate) fn repaint_shapes(&mut self) {
        let mut refs: Vec<ElementRef> = Vec::new();
        for r in &self.selection {
            let mut cur = Some(*r);
            while let Some(x) = cur {
                refs.push(x);
                cur = x.parent();
            }
        }
        refs.sort();
        refs.dedup();
        let cs = !self.doc.mx_text;
        for r in refs {
            if let Some(e) = self.element_mut(r)
                && auto_shape::repaint_members(e)
            {
                redraw_labels(e, cs);
            }
        }
    }

    /// An Auto Shape tool's drag from `from` to `to` (Alt: around the start; Shift: square), or its
    /// click: the shape with the tool settings' fill and stroke. One undo step, the shape's name.
    pub fn add_auto_shape(&mut self, kind: ShapeKind, from: (f64, f64), to: (f64, f64), keys: Keys, opts: &ToolOptions) {
        let stroke = opts.stroke.map(|color| opts.new_stroke(color));
        let mut shape = auto_shape::create(kind, from, to, keys, |bounds| opts.new_fill(bounds), stroke);
        redraw_labels(&mut shape, !self.doc.mx_text);
        self.add_element(shape, kind.name());
    }

    /// The selected Auto Shapes whose control points show: those FireCraft can edit.
    pub fn editable_shapes(&self) -> Vec<ElementRef> {
        if self.in_bitmap_mode() {
            return Vec::new();
        }
        let known = |r: &ElementRef| self.element(*r).is_some_and(|e| e.visible && !e.locked && auto_shape::kind(e).is_some());
        self.selection.iter().copied().filter(known).collect()
    }

    /// The control points of the Auto Shape `r`.
    pub fn shape_handles(&self, r: ElementRef) -> Vec<Handle> {
        self.element(r).map(auto_shape::handles).unwrap_or_default()
    }

    /// What control point `index` of the Auto Shape `r` does.
    pub fn shape_tip(&self, r: ElementRef, index: usize) -> Option<Tip> {
        self.element(r).and_then(|e| auto_shape::tip(e, index))
    }

    /// Control point `index` of the Auto Shape `r` dragged to `to`, within a live edit; whether
    /// the shape takes such a drag.
    pub fn drag_shape_handle(&mut self, r: ElementRef, index: usize, to: (f64, f64), keys: Keys) -> bool {
        let cs = !self.doc.mx_text;
        let done = self.element_mut(r).is_some_and(|e| auto_shape::drag(e, index, to, keys) && redraw_labels(e, cs));
        if done {
            self.mark_changed();
        }
        done
    }

    /// Control point `index` of the Auto Shape `r` dragged from `from` to `to`, `original` being the
    /// shape when the drag began: it starts again from there, so only where the drag is now counts
    /// (an Arrow's shaft end goes the drag's longer way). Within a live edit; whether the shape
    /// takes such a drag.
    pub fn drag_shape_handle_from(
        &mut self,
        r: ElementRef,
        original: &firecraft_doc::Element,
        index: usize,
        from: (f64, f64),
        to: (f64, f64),
        keys: Keys,
    ) -> bool {
        let cs = !self.doc.mx_text;
        let Some(e) = self.element_mut(r) else { return false };
        let mut moved = original.clone();
        if !auto_shape::drag_from(&mut moved, index, from, to, keys) {
            return false;
        }
        redraw_labels(&mut moved, cs);
        *e = moved;
        self.mark_changed();
        true
    }

    /// Control point `index` of the Auto Shape `r` clicked, within a live edit; whether that did
    /// anything.
    pub fn click_shape_handle(&mut self, r: ElementRef, index: usize, keys: Keys) -> bool {
        let cs = !self.doc.mx_text;
        let done = self.element_mut(r).is_some_and(|e| auto_shape::click(e, index, keys) && redraw_labels(e, cs));
        if done {
            self.mark_changed();
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fill color chosen for a selected Measure Tool colors its length; the line stays unfilled.
    #[test]
    fn measures_take_the_fill_color() {
        let mut d = DocState::new(Document::new(400, 400, 72.0, None));
        d.add_auto_shape(ShapeKind::MeasureTool, (100.0, 100.0), (300.0, 100.0), Keys::default(), &ToolOptions::default());
        let r = d.selection[0];
        let blue = Rgba::new(0, 0, 255, 255);
        d.set_fill_color(Some(blue));
        let ElementKind::Group(parts) = &d.element(r).unwrap().kind else { panic!() };
        let (ElementKind::Text(t), ElementKind::Path(p)) = (&parts[0].kind, &parts[1].kind) else { panic!() };
        assert_eq!((t.runs[0].color, p.fill.is_none()), (blue, true));
    }

    /// Restyling a selected arrow line restyles the tools (as the app does when something is
    /// selected), and the next arrow line takes that style.
    #[test]
    fn the_next_shape_takes_the_style() {
        let mut d = DocState::new(Document::new(400, 400, 72.0, None));
        let mut opts = ToolOptions::default();
        d.add_auto_shape(ShapeKind::ArrowLine, (100.0, 100.0), (300.0, 100.0), Keys::default(), &opts);
        let red = Rgba::new(255, 0, 0, 255);
        d.set_stroke_color(Some(red));
        d.edit_stroke("Stroke Size", false, |s| s.diameter = 2.0);
        let (fill, stroke) = d.selected_attributes().unwrap();
        opts.adopt_fill(fill.as_ref());
        opts.adopt_stroke(stroke.as_ref());
        d.add_auto_shape(ShapeKind::ArrowLine, (100.0, 200.0), (300.0, 200.0), Keys::default(), &opts);
        let r = d.selection[0];
        let ElementKind::Group(parts) = &d.element(r).unwrap().kind else { panic!() };
        let Some(ElementKind::Path(line)) = parts.last().map(|p| &p.kind) else { panic!() };
        let s = line.stroke.as_ref().unwrap();
        assert_eq!((s.color, s.diameter), (red, 2.0));
    }

    /// A stroke or fill change on a selected Auto Shape changes its paths (an Arrow Line's: the line
    /// and its heads, but not an end without one), and the Property inspector shows the first.
    #[test]
    fn paint_reaches_the_shapes_paths() {
        let mut d = DocState::new(Document::new(400, 400, 72.0, None));
        d.add_auto_shape(ShapeKind::ArrowLine, (100.0, 100.0), (300.0, 100.0), Keys::default(), &ToolOptions::default());
        let r = d.selection[0];
        // The line is the bottom member (the file's first), the start's head above it.
        assert_eq!(d.paint_refs(), [r.child(2).unwrap(), r.child(0).unwrap()]);
        assert_eq!(d.paint_shown(r), r.child(2).unwrap());
        d.set_stroke_color(Some(Rgba::new(0, 0, 255, 255)));
        let ElementKind::Group(parts) = &d.element(r).unwrap().kind else { panic!() };
        let colors: Vec<_> = parts.iter().map(|p| if let ElementKind::Path(p) = &p.kind { p.stroke.as_ref().map(|s| s.color) } else { None }).collect();
        assert_eq!(colors, [Some(Rgba::new(0, 0, 255, 255)), None, Some(Rgba::new(0, 0, 255, 255))]);
    }
    use firecraft_doc::{Document, ElementKind};
    use firecraft_raster::Rgba;

    /// Draw a star, save and open it, drag a control point of what was read, undo: the shape and
    /// its control points come through, on a canvas cropped at the left and top too.
    #[test]
    fn star_survives_the_file_and_undo() {
        let opts = ToolOptions { fill: Some(Rgba::new(255, 0, 0, 255)), stroke: None, ..Default::default() };
        let mut d = DocState::new(Document::new(400, 400, 72.0, Some(Rgba::WHITE)));
        d.add_auto_shape(ShapeKind::Star, (100.0, 100.0), (300.0, 300.0), Keys::default(), &opts);
        let r = d.selection[0];
        assert_eq!(d.editable_shapes(), vec![r]);
        assert_eq!(d.doc.render(0).get(200, 200), Some(Rgba::new(255, 0, 0, 255)));
        let file = firecraft_io::save_fireworks_png(&d.doc).unwrap();
        let mut back = DocState::new(firecraft_io::open(&file, None).unwrap());
        back.selection = vec![r];
        let (a, b) = (d.shape_handles(r), back.shape_handles(r));
        assert_eq!(a.len(), 5);
        assert!(a.iter().zip(&b).all(|(a, b)| (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3), "{a:?} {b:?}");
        back.begin_live_edit("Edit Auto Shape");
        for y in [80.0, 60.0, 50.0] {
            back.drag_shape_handle(r, 0, (200.0, y), Keys::default());
        }
        back.commit_live_edit();
        assert_eq!(back.element(r).and_then(|e| auto_shape::value(e, "radius0")), Some(150.0));
        back.undo();
        assert_eq!(back.element(r).and_then(|e| auto_shape::value(e, "radius0")), Some(100.0));
        assert_eq!(back.shape_handles(r), b);
        // Ungrouped it is an ordinary path.
        back.ungroup();
        let left = back.selection.first().and_then(|r| back.element(*r)).unwrap();
        assert!(matches!(left.kind, ElementKind::Path(_)) && auto_shape::name(left).is_none());
    }
}
