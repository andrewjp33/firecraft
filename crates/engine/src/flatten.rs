//! Modify > Flatten Selection, Merge Down and Flatten Layers, measured in Fireworks MX
//! (docs/behavior/objects.md).

use std::collections::HashMap;

use firecraft_doc::{Bitmap, Element, ElementKind, Layer};
use firecraft_raster::{Rgba, RgbaImage};

use crate::objects::picture_rect;
use crate::{DocState, ElementRef};

impl DocState {
    /// Whether Flatten Selection has something to do: top-level objects selected, outside the
    /// Web Layer, and no pixel selection.
    pub fn can_flatten_selection(&self) -> bool {
        if self.pixels.is_some() {
            return false;
        }
        let refs = self.stacking_selection();
        if self.selection_nested() {
            // A mask, or objects sharing one list inside a group or mask (FireCraft follows
            // Fireworks MX there; docs/behavior/objects.md#flatten-selection).
            return matches!(refs.as_slice(), [m] if m.is_mask()) || self.one_list(&refs);
        }
        refs.iter().any(|r| self.doc.layers.get(r.layer).is_some_and(|l| l.is_ordinary()))
    }

    /// Modify > Flatten Selection: the selected objects become one bitmap of what they draw
    /// (strokes, effects, opacity and blend modes applied among themselves, over transparency),
    /// placed where the bottom one of them was. Measured in Fireworks MX
    /// (docs/behavior/objects.md#flatten-selection): the bitmap is trimmed to its
    /// non-transparent pixels and not cut to the canvas; hidden objects among visible ones are
    /// dropped; the current layer stays.
    pub fn flatten_selection(&mut self) {
        if !self.can_flatten_selection() {
            return;
        }
        if self.selection_nested() {
            self.flatten_nested();
            return;
        }
        let refs = self.flattenable_selection();
        self.flatten_refs(&refs, "Flatten Selection");
    }

    /// Flatten Selection inside a group or mask, as Fireworks MX does it (measured 2026-12-09
    /// with `fw.selection` set to a mask or a group's member, then `dom.flattenSelection()`):
    /// * a mask becomes a canvas-sized bitmap of what it draws, named as it was. A grayscale
    ///   mask's pixels turn gray (Fireworks' luma; transparent pixels white); a path-outline
    ///   mask keeps its colours and masks by their alpha from then on (its stroke now counts);
    /// * objects inside a mask (a group mask's members) become a canvas-sized bitmap in their
    ///   own colours, the mode unchanged;
    /// * objects inside a group or a masked object's content become a bitmap trimmed to what
    ///   they draw, as at the top level.
    ///
    /// The bitmap takes the bottom object's place and is selected; one object keeps its name.
    fn flatten_nested(&mut self) {
        let refs = self.stacking_selection();
        let Some(&bottom) = refs.first() else { return };
        let ctx = self.render_ctx();
        let canvas = |els: &[&Element]| {
            let mut image = RgbaImage::new(self.doc.width, self.doc.height, Rgba::TRANSPARENT);
            for e in els {
                let mut shown = (*e).clone();
                shown.visible = true;
                shown.render_onto(&mut image, 0, 0, &ctx);
            }
            Bitmap { x: 0, y: 0, image }
        };
        if let [m] = refs.as_slice()
            && m.is_mask()
        {
            let (m, Some(owner)) = (*m, m.parent()) else { return };
            let Some(el) = self.element(m) else { return };
            let Some((mode, _, _)) = self.mask_settings(owner) else { return };
            let mut bitmap = canvas(&[el]);
            if mode == firecraft_doc::MaskMode::Grayscale {
                for p in bitmap.image.pixels_mut() {
                    let l = ((p.r as u32 * 109 + p.g as u32 * 366 + p.b as u32 * 37) >> 9) as u8;
                    *p = if p.a == 0 { Rgba::new(255, 255, 255, 0) } else { Rgba::new(l, l, l, p.a) };
                }
            }
            let name = el.name.clone();
            self.edit("Flatten Selection", |s| {
                if let Some(e) = s.element_mut(m) {
                    let mut flat = Element::new(ElementKind::Bitmap(bitmap));
                    flat.name = name;
                    *e = flat;
                }
                if let Some(Element { kind: ElementKind::Masked { mode: md, .. }, .. }) = s.element_mut(owner)
                    && *md == firecraft_doc::MaskMode::PathOutline
                {
                    *md = firecraft_doc::MaskMode::Alpha;
                }
                s.selection = vec![m];
            });
            return;
        }
        let bitmap = if bottom.in_mask() {
            let els: Vec<&Element> = refs.iter().filter_map(|r| self.element(*r)).filter(|e| e.visible).collect();
            Some(canvas(&els))
        } else {
            self.flattened(&refs)
        };
        let Some(bitmap) = bitmap else { return };
        let name = match refs.as_slice() {
            [one] => self.element(*one).and_then(|e| e.name.clone()),
            _ => None,
        };
        self.edit("Flatten Selection", |s| {
            if s.take_list(&refs).is_none() {
                return;
            }
            let mut flat = Element::new(ElementKind::Bitmap(bitmap));
            flat.name = name;
            let at = bottom.sibling(bottom.position());
            if s.insert_in_list(at, flat) {
                s.selection = vec![at];
            }
        });
    }

    /// The selected objects outside the Web Layer, in stacking order.
    fn flattenable_selection(&self) -> Vec<ElementRef> {
        self.stacking_selection()
            .into_iter()
            .filter(|r| self.doc.layers.get(r.layer).is_some_and(|l| l.is_ordinary()))
            .collect()
    }

    /// Replace objects `refs` (stacking order, top-level) by the bitmap they draw, at the bottom
    /// one's place, selected; one undo step `label`.
    fn flatten_refs(&mut self, refs: &[ElementRef], label: &str) {
        let Some(&bottom) = refs.first() else { return };
        // Too big to draw: the objects stay.
        let Some(bitmap) = self.flattened(refs) else { return };
        self.edit(label, |s| {
            s.take(refs);
            let f = s.frame();
            if let Some(cell) = s.doc.layers.get_mut(bottom.layer).and_then(|l| l.elements_mut(f)) {
                let at = bottom.index.min(cell.len());
                cell.insert(at, Element::new(ElementKind::Bitmap(bitmap)));
                s.selection = vec![ElementRef::new(bottom.layer, at)];
            }
        });
    }

    /// The bitmap Modify > Merge Down merges the selection into: the next object below the
    /// bottom selected one, in that layer or, past its bottom, in the layers below (top first).
    /// Fireworks MX (docs/behavior/objects.md#merge-down) passes over empty layers and hidden
    /// objects and has nothing to merge into when that object isn't a bitmap or there is none.
    /// FireCraft also passes over hidden and locked layers (Fireworks MX had nothing below them
    /// to tell) and stops at a locked object (Fireworks CS's lock; it can't change).
    pub fn merge_down_target(&self) -> Option<ElementRef> {
        if self.pixels.is_some() || self.selection_nested() {
            return None;
        }
        let bottom = *self.flattenable_selection().first()?;
        let f = self.frame();
        (0..=bottom.layer).rev().find_map(|li| {
            let l = self.doc.layers.get(li)?;
            if !l.is_ordinary() || !l.visible_in(f) || l.locked {
                return None;
            }
            let below = if li == bottom.layer { bottom.index } else { usize::MAX };
            l.elements(f)
                .iter()
                .enumerate()
                .take(below)
                .rev()
                .find(|(_, e)| e.visible)
                .map(|(i, e)| (ElementRef::new(li, i), e))
        })
        .filter(|(_, e)| !e.locked && matches!(e.kind, ElementKind::Bitmap(_)))
        .map(|(r, _)| r)
    }

    /// Whether Merge Down has a bitmap to merge into.
    pub fn can_merge_down(&self) -> bool {
        self.merge_down_target().is_some()
    }

    /// Modify > Merge Down: the selected objects and the bitmap below them
    /// ([`merge_down_target`](Self::merge_down_target)) become one bitmap at that bitmap's place,
    /// as Flatten Selection makes it: the bitmap's name, opacity, blend mode and effects are
    /// drawn in and go (Fireworks MX; undo step "Merge Down").
    pub fn merge_down(&mut self) {
        let Some(target) = self.merge_down_target() else { return };
        let mut refs = self.flattenable_selection();
        refs.insert(0, target);
        self.flatten_refs(&refs, "Merge Down");
    }

    /// Whether Flatten Layers has layers to flatten: two or more besides the Web Layer, and no
    /// pixels selected (Fireworks MX disables it otherwise).
    pub fn can_flatten_layers(&self) -> bool {
        self.pixels.is_none() && self.doc.layers.iter().filter(|l| l.is_ordinary()).count() >= 2
    }

    /// Modify > Flatten Layers: every layer but the Web Layer becomes one layer, "Layer", holding
    /// their objects as they were (still objects, bottom layer's first) frame by frame. Fireworks
    /// MX (docs/behavior/objects.md#flatten-layers) deletes what isn't shown: hidden layers'
    /// objects (in the frames where the layer is hidden) and hidden objects; locked layers'
    /// objects come in and the new layer is unlocked. It becomes the current layer; selected
    /// objects stay selected. It isn't shared across frames: a shared layer's objects are copied
    /// into every frame it is shown in, even when every layer was shared (Fireworks MX).
    pub fn flatten_layers(&mut self) {
        if !self.can_flatten_layers() {
            return;
        }
        let frames = self.doc.frames.len().max(1);
        let current = self.frame();
        self.edit("Flatten Layers", |s| {
            let layers = std::mem::take(&mut s.doc.layers);
            let mut merged = Layer::new(firecraft_doc::names::local_name("Layer"));
            merged.cells = vec![Vec::new(); frames];
            // Where each object of the current frame went: (old layer, index) -> new place.
            let mut moved: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
            let mut web = Vec::new();
            for (li, l) in layers.into_iter().enumerate() {
                if !l.is_ordinary() {
                    let to = 1 + web.len();
                    for i in 0..l.elements(current).len() {
                        moved.insert((li, i), (to, i));
                    }
                    web.push(l);
                    continue;
                }
                for (f, cell) in merged.cells.iter_mut().enumerate() {
                    if !l.visible_in(f) {
                        continue;
                    }
                    for (i, e) in l.elements(f).iter().enumerate() {
                        if e.visible {
                            if f == current {
                                moved.insert((li, i), (0, cell.len()));
                            }
                            cell.push(Element { place: None, ..e.clone() });
                        }
                    }
                }
            }
            s.doc.layers = std::iter::once(merged).chain(web).collect();
            s.doc.current_layer = 0;
            let remap = |r: ElementRef| {
                moved.get(&(r.layer, r.index)).map(|&(layer, index)| ElementRef { layer, index, ..r })
            };
            s.selection = s.selection.iter().filter_map(|&r| remap(r)).collect();
            s.bitmap_edit = s.bitmap_edit.and_then(remap);
        });
    }

    /// What objects `refs` (stacking order) draw together over transparency, trimmed to its
    /// non-transparent pixels; hidden objects draw nothing. When nothing is drawn (only hidden
    /// objects, say), Fireworks MX makes a transparent bitmap the size of the objects. `None`:
    /// too big to draw.
    fn flattened(&self, refs: &[ElementRef]) -> Option<Bitmap> {
        const MAX_PIXELS: i64 = 40_000_000;
        let ctx = self.render_ctx();
        let els: Vec<&Element> = refs.iter().filter_map(|r| self.element(*r)).collect();
        let canvas = (0, 0, i64::from(self.doc.width), i64::from(self.doc.height));
        let drawn = els
            .iter()
            .filter(|e| e.visible)
            .map(|e| {
                e.full_region(&ctx)
                    .map_or(canvas, |(x, y, w, h)| (x, y, x + i64::from(w), y + i64::from(h)))
            })
            .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)));
        let image = match drawn {
            Some((x0, y0, x1, y1)) => {
                let (w, h) = (x1 - x0, y1 - y0);
                if w <= 0 || h <= 0 || w * h > MAX_PIXELS {
                    return None;
                }
                let mut image = RgbaImage::new(w as u32, h as u32, Rgba::TRANSPARENT);
                for e in &els {
                    e.render_onto(&mut image, x0, y0, &ctx);
                }
                crate::paint::opaque_bounds(&image).map(|(l, t, r, b)| {
                    let mut trimmed = RgbaImage::new((r - l) as u32, (b - t) as u32, Rgba::TRANSPARENT);
                    trimmed.copy_from(&image, -l, -t);
                    Bitmap {
                        x: x0 + l,
                        y: y0 + t,
                        image: trimmed,
                    }
                })
            }
            None => None,
        };
        image.or_else(|| {
            let owned: Vec<Element> = els.iter().map(|e| (*e).clone()).collect();
            let (x, y, w, h) = picture_rect(&owned, &ctx)?;
            ((w * h) as i64 <= MAX_PIXELS).then(|| Bitmap {
                x: x as i64,
                y: y as i64,
                image: RgbaImage::new(w as u32, h as u32, Rgba::TRANSPARENT),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_doc::Document;

    fn bitmap(x: i64, y: i64, w: u32, h: u32, c: Rgba) -> Element {
        Element::new(ElementKind::Bitmap(Bitmap {
            x,
            y,
            image: RgbaImage::new(w, h, c),
        }))
    }

    fn flat(d: &DocState) -> Bitmap {
        match d.selection.first().and_then(|r| d.element(*r)).map(|e| &e.kind) {
            Some(ElementKind::Bitmap(b)) => b.clone(),
            other => panic!("not a bitmap: {other:?}"),
        }
    }

    /// Fireworks MX, 2026-12-05 (docs/behavior/objects.md#flatten-selection): one bitmap, where
    /// the bottom selected object was, opacity applied; the objects between stay above it.
    #[test]
    fn flatten_selection_goes_where_the_bottom_object_was() {
        let mut d = DocState::new(Document::new(200, 100, 72.0, Some(Rgba::WHITE)));
        let red = Rgba::new(255, 0, 0, 255);
        d.add_element(bitmap(10, 10, 20, 20, red), "Add");
        d.add_element(bitmap(20, 20, 20, 20, Rgba::new(0, 0, 255, 255)), "Add");
        let mut half = bitmap(30, 30, 20, 20, Rgba::new(0, 255, 0, 255));
        half.opacity = 50.0;
        d.add_element(half, "Add");
        d.new_layer();
        d.add_element(bitmap(150, 70, 100, 50, red), "Add");
        d.doc.current_layer = 1;
        d.selection = vec![ElementRef::new(1, 0), ElementRef::new(0, 2), ElementRef::new(0, 0)];
        d.flatten_selection();
        assert_eq!(d.selection, vec![ElementRef::new(0, 0)]);
        assert_eq!(d.doc.layers[0].elements(0).len(), 2);
        assert!(d.doc.layers[1].elements(0).is_empty());
        assert_eq!(d.doc.current_layer, 1);
        let b = flat(&d);
        // Not cut to the canvas.
        assert_eq!((b.x, b.y, b.image.width(), b.image.height()), (10, 10, 240, 110));
        assert_eq!(b.image.get(0, 0), Some(red));
        assert_eq!(b.image.get(35, 35).map(|p| p.a), Some(128));
        assert_eq!(d.history.next_undo(), Some("Flatten Selection"));
        d.undo();
        assert_eq!(d.doc.layers[0].elements(0).len(), 3);
    }

    /// Fireworks MX: trimmed to the pixels drawn; a hidden object among visible ones draws
    /// nothing and goes; hidden objects alone become a transparent bitmap their size. In MX
    /// only a script can select hidden objects (`fw.selection`; picking one in the Layers panel
    /// shows it), so these are for scripts once FireCraft runs them (roadmap: JSF).
    #[test]
    fn flatten_selection_trims_and_drops_hidden_objects() {
        let mut d = DocState::new(Document::new(200, 100, 72.0, None));
        let mut img = RgbaImage::new(60, 60, Rgba::TRANSPARENT);
        img.set(25, 30, Rgba::new(1, 2, 3, 200));
        d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x: 10, y: 20, image: img })), "Add");
        let mut hidden = bitmap(100, 30, 50, 50, Rgba::new(9, 9, 9, 255));
        hidden.visible = false;
        d.add_element(hidden, "Add");
        let mut alone = d.clone();
        d.selection = vec![ElementRef::new(0, 0), ElementRef::new(0, 1)];
        d.flatten_selection();
        assert_eq!(d.doc.layers[0].elements(0).len(), 1);
        let b = flat(&d);
        assert_eq!((b.x, b.y, b.image.width(), b.image.height()), (35, 50, 1, 1));
        alone.selection = vec![ElementRef::new(0, 1)];
        alone.flatten_selection();
        let b = flat(&alone);
        assert_eq!((b.x, b.y, b.image.width(), b.image.height()), (100, 30, 50, 50));
        assert!(b.image.pixels().iter().all(|p| p.a == 0));
        assert!(alone.element(alone.selection[0]).is_some_and(|e| e.visible));
    }

    /// Inside a group: a member becomes a trimmed bitmap in its place, keeping its name
    /// (Fireworks MX: a 70 x 90 rounded rectangle with a 5 px stroke became 75 x 95, "p1").
    /// Members of different lists can't be flattened together.
    #[test]
    fn flatten_selection_inside_a_group() {
        let mut d = DocState::new(Document::new(100, 100, 72.0, None));
        assert!(!d.can_flatten_selection());
        // 30 x 30 with only its middle 20 x 20 drawn.
        let mut image = RgbaImage::new(30, 30, Rgba::TRANSPARENT);
        image.copy_from(&RgbaImage::new(20, 20, Rgba::new(9, 9, 9, 255)), 5, 5);
        let mut a = Element::new(ElementKind::Bitmap(Bitmap { x: 0, y: 0, image }));
        a.name = Some("a".into());
        d.add_element(a, "Add");
        d.add_element(bitmap(40, 0, 10, 10, Rgba::new(200, 9, 9, 255)), "Add");
        d.selection = vec![ElementRef::new(0, 0), ElementRef::new(0, 1)];
        d.group();
        let g = ElementRef::new(0, 0);
        d.selection = vec![g.child(0).expect("nested")];
        assert!(d.can_flatten_selection());
        d.flatten_selection();
        let e = d.element(g.child(0).unwrap()).unwrap();
        assert_eq!(e.name.as_deref(), Some("a"));
        let ElementKind::Bitmap(b) = &e.kind else { panic!("a bitmap") };
        assert_eq!((b.x, b.y, b.image.width(), b.image.height()), (5, 5, 20, 20));
        assert_eq!(d.selection, vec![g.child(0).unwrap()]);
        assert_eq!(d.history.labels().last(), Some("Flatten Selection"));
        d.add_element(bitmap(60, 0, 10, 10, Rgba::new(9, 9, 9, 255)), "Add");
        d.selection = vec![g.child(0).unwrap(), ElementRef::new(0, 1)];
        assert!(!d.can_flatten_selection());
    }

    fn solid(x: i64, y: i64, c: Rgba) -> Element {
        bitmap(x, y, 10, 10, c)
    }

    const RED: Rgba = Rgba::new(255, 0, 0, 255);
    const BLUE: Rgba = Rgba::new(0, 0, 255, 255);

    /// Fireworks MX, 2026-12-06 (docs/behavior/objects.md#merge-down): the selection goes into
    /// the bitmap right below its bottom object, at that bitmap's place; that bitmap's opacity
    /// is drawn in; unselected objects between stay above.
    #[test]
    fn merge_down_goes_into_the_bitmap_below() {
        let mut d = DocState::new(Document::new(100, 100, 72.0, None));
        d.add_element(solid(0, 0, RED), "Add");
        let mut target = solid(20, 0, RED);
        target.opacity = 50.0;
        target.name = Some("target".into());
        d.add_element(target, "Add");
        d.add_element(solid(30, 0, BLUE), "Add");
        d.add_element(solid(60, 0, BLUE), "Add");
        d.add_element(solid(25, 5, BLUE), "Add");
        d.selection = vec![ElementRef::new(0, 2), ElementRef::new(0, 4)];
        assert_eq!(d.merge_down_target(), Some(ElementRef::new(0, 1)));
        d.merge_down();
        assert_eq!(d.history.next_undo(), Some("Merge Down"));
        assert_eq!(d.selection, vec![ElementRef::new(0, 1)]);
        assert_eq!(d.doc.layers[0].elements(0).len(), 3);
        let e = &d.doc.layers[0].elements(0)[1];
        assert!(e.name.is_none() && e.opacity == 100.0);
        let b = flat(&d);
        assert_eq!((b.x, b.y, b.image.width(), b.image.height()), (20, 0, 20, 15));
        assert_eq!(b.image.get(0, 0).map(|p| p.a), Some(128));
        assert_eq!(b.image.get(10, 0), Some(BLUE));
    }

    /// What Merge Down merges into: past the layer's bottom into the layers below, over empty
    /// layers and hidden objects; nothing when that object isn't a bitmap (Fireworks MX).
    #[test]
    fn merge_down_looks_below_hidden_objects_and_layers() {
        let mut d = DocState::new(Document::new(100, 100, 72.0, None));
        d.add_element(solid(0, 0, RED), "Add");
        let mut hidden = solid(5, 5, RED);
        hidden.visible = false;
        d.add_element(hidden, "Add");
        d.new_layer();
        d.new_layer();
        d.add_element(solid(30, 0, BLUE), "Add");
        d.selection = vec![ElementRef::new(2, 0)];
        assert_eq!(d.merge_down_target(), Some(ElementRef::new(0, 0)));
        // A vector object below: nothing to merge into.
        d.doc.current_layer = 1;
        d.add_shape(
            (0.0, 0.0, 10.0, 10.0),
            false,
            &crate::ToolOptions {
                fill: Some(RED),
                ..Default::default()
            },
        );
        d.selection = vec![ElementRef::new(2, 0)];
        assert!(!d.can_merge_down());
        d.merge_down();
        assert_eq!(d.doc.layers[2].elements(0).len(), 1);
        // The bottom object has nothing below.
        d.selection = vec![ElementRef::new(0, 0)];
        assert!(!d.can_merge_down());
    }

    /// Fireworks MX, 2026-12-06 (docs/behavior/objects.md#flatten-layers): one layer "Layer",
    /// objects kept as they were, hidden layers' and hidden objects deleted, locked layers' kept,
    /// the Web Layer left; each frame keeps its own objects.
    #[test]
    fn flatten_layers_keeps_the_objects_shown() {
        let mut d = DocState::new(Document::new(100, 100, 72.0, None));
        d.doc.frames.push(firecraft_doc::Frame::default());
        for l in &mut d.doc.layers {
            l.cells.resize_with(2, Vec::new);
        }
        let mut hidden_obj = solid(0, 0, RED);
        hidden_obj.visible = false;
        d.add_element(hidden_obj, "Add");
        d.add_element(solid(1, 0, RED), "Add");
        d.new_layer();
        d.add_element(solid(2, 0, RED), "Add");
        d.new_layer();
        d.add_element(solid(3, 0, RED), "Add");
        d.new_layer();
        d.add_element(solid(4, 0, RED), "Add");
        d.doc.layers[1].visible = false;
        d.doc.layers[2].locked = true;
        d.doc.current_frame = 1;
        d.add_element(solid(5, 0, BLUE), "Add");
        d.doc.current_frame = 0;
        d.selection = vec![ElementRef::new(3, 0)];
        d.flatten_layers();
        assert_eq!(d.history.next_undo(), Some("Flatten Layers"));
        assert_eq!(d.doc.layers.len(), 2);
        let l = &d.doc.layers[0];
        assert_eq!((l.name.as_str(), l.visible, l.locked), ("Layer", true, false));
        let xs = |f: usize| -> Vec<i64> {
            l.elements(f)
                .iter()
                .filter_map(|e| match &e.kind {
                    ElementKind::Bitmap(b) => Some(b.x),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(xs(0), vec![1, 3, 4]);
        assert_eq!(xs(1), vec![5]);
        assert!(d.doc.layers[1].web);
        assert_eq!(d.doc.current_layer, 0);
        assert_eq!(d.selection, vec![ElementRef::new(0, 2)]);
        d.undo();
        assert_eq!(d.doc.layers.len(), 5);
    }

    /// Fireworks MX, 2026-12-06: with one layer besides the Web Layer Flatten Layers is
    /// disabled; a shared layer's objects are copied into every frame it is shown in, and the new
    /// layer isn't shared, even when every layer was.
    #[test]
    fn flatten_layers_unshares_and_needs_two_layers() {
        let mut d = DocState::new(Document::new(100, 100, 72.0, None));
        d.doc.frames.push(firecraft_doc::Frame::default());
        d.doc.frames.push(firecraft_doc::Frame::default());
        d.add_element(solid(0, 0, RED), "Add");
        assert!(!d.can_flatten_layers());
        d.new_layer();
        d.add_element(solid(1, 0, BLUE), "Add");
        for l in d.doc.layers.iter_mut().filter(|l| !l.web) {
            l.shared = true;
            l.cells.truncate(1);
        }
        d.doc.layers[1].frame_visible = vec![true, false, true];
        assert!(d.can_flatten_layers());
        d.doc.current_frame = 2;
        d.selection = vec![ElementRef::new(1, 0)];
        d.flatten_layers();
        let l = &d.doc.layers[0];
        assert!(!l.shared);
        assert_eq!(l.cells.len(), 3);
        let count = |f: usize| l.elements(f).len();
        assert_eq!((count(0), count(1), count(2)), (2, 1, 2));
        assert_eq!(d.selection, vec![ElementRef::new(0, 1)]);
        assert!(!d.can_flatten_layers());
    }
}
