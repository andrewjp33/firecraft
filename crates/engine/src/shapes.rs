//! Fireworks CS's Auto Shapes: drawing them and dragging their control points
//! ([`firecraft_doc::auto_shape`] knows the shapes; docs/behavior/auto-shapes.md).

use firecraft_doc::auto_shape::{self, Handle};

use crate::{DocState, ElementRef, ToolOptions};

impl DocState {
    /// The Star tool's drag from `from` to `to` (`centered`: Alt, from the center), or its click:
    /// a star with the tool settings' fill and stroke. One undo step, "Star".
    pub fn add_star(&mut self, from: (f64, f64), to: (f64, f64), centered: bool, opts: &ToolOptions) {
        let stroke = opts.stroke.map(|color| opts.new_stroke(color));
        let star = auto_shape::star(from, to, centered, |bounds| opts.new_fill(bounds), stroke);
        self.add_element(star, "Star");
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

    /// Control point `index` of the Auto Shape `r` dragged to `to`, within a live edit.
    pub fn drag_shape_handle(&mut self, r: ElementRef, index: usize, to: (f64, f64)) {
        if self.element_mut(r).is_some_and(|e| auto_shape::drag(e, index, to)) {
            self.mark_changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_doc::{Document, ElementKind};
    use firecraft_raster::Rgba;

    /// Draw a star, save and open it, drag a control point of what was read, undo: the shape and
    /// its control points come through, on a canvas cropped at the left and top too.
    #[test]
    fn star_survives_the_file_and_undo() {
        let opts = ToolOptions { fill: Some(Rgba::new(255, 0, 0, 255)), stroke: None, ..Default::default() };
        let mut d = DocState::new(Document::new(400, 400, 72.0, Some(Rgba::WHITE)));
        d.add_star((100.0, 100.0), (300.0, 300.0), false, &opts);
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
            back.drag_shape_handle(r, 0, (200.0, y));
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
