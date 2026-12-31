//! The Painting layer of a Bitmap symbol's Symbol Editor: what was painted and erased on the canvas,
//! as two bitmaps, "Painting" over "Erased Area" ([`firecraft_doc::Retouch`]). Like the Web Layer it
//! is always there (in a symbol of another type it can be deleted), on top and shared across frames, and only those two objects are on it: the bitmap
//! tools work on them there, anything else goes on an ordinary layer (docs/behavior/symbols.md).

use firecraft_doc::{Element, ElementKind, Layer, Retouch};
use firecraft_raster::BlendMode;

use crate::{DocState, ElementRef};

impl DocState {
    /// Where the Painting layer is, in a Bitmap symbol's Symbol Editor.
    pub fn painting_layer(&self) -> Option<usize> {
        self.doc.layers.iter().position(Layer::is_painting)
    }

    /// Whether `r` is on the Painting layer: Painting or Erased Area.
    pub fn on_painting_layer(&self, r: ElementRef) -> bool {
        self.doc.layers.get(r.layer).is_some_and(Layer::is_painting)
    }

    /// Whether layer `i` is a Painting layer that can be deleted, with all that was painted and erased:
    /// not in a Bitmap symbol, which always has one.
    pub fn can_delete_painting_layer(&self, i: usize) -> bool {
        self.doc.layers.get(i).is_some_and(Layer::is_painting) && !self.symbol_link.is_some_and(|l| l.bitmap)
    }

    /// Whether something on the Painting layer is selected: it can't be grouped, masked, made a
    /// symbol, or given a blend mode or effects.
    pub fn painting_selected(&self) -> bool {
        self.selection.iter().any(|r| self.on_painting_layer(*r))
    }

    /// Whether `r` is the Painting layer's Erased Area, of which only the opacity of its pixels counts.
    pub fn is_erased_area(&self, r: ElementRef) -> bool {
        self.on_painting_layer(r) && !r.is_nested() && self.element(r).is_some_and(Retouch::is_erased_area)
    }

    /// Whether only the Erased Area is selected (it has no opacity of its own).
    pub fn only_erased_area_selected(&self) -> bool {
        !self.selection.is_empty() && self.selection.iter().all(|r| self.is_erased_area(*r))
    }

    /// Whether the Painting layer is the current one and can be worked on: bitmap tools then work on
    /// it, whatever is under the pointer.
    pub(crate) fn works_on_painting(&self) -> bool {
        self.doc.layers.get(self.doc.current_layer).is_some_and(|l| l.is_painting() && l.visible && !l.locked)
    }

    /// The bitmap on the current Painting layer a bitmap tool works on: the selected one, else
    /// Painting. `None`: nothing is painted yet.
    pub(crate) fn painting_target(&self) -> Option<ElementRef> {
        let is_bitmap = |r: &ElementRef| matches!(self.element(*r).map(|e| &e.kind), Some(ElementKind::Bitmap(_)));
        let i = self.doc.current_layer;
        let selected = self.selection.iter().copied().find(|r| r.layer == i && !r.is_nested() && is_bitmap(r));
        selected.or_else(|| {
            let all = self.doc.layers.get(i)?.elements(self.frame());
            let at = all.iter().position(|e| matches!(e.kind, ElementKind::Bitmap(_)) && !Retouch::is_erased_area(e))?;
            (!all.get(at)?.locked).then(|| ElementRef::new(i, at))
        })
    }

    /// Where a bitmap tool puts the new bitmap it needs, and that bitmap: on the current Painting
    /// layer if nothing is painted there yet, else where new objects go.
    pub(crate) fn place_for_pixels(&mut self, kind: ElementKind) -> (usize, Element) {
        let mut e = Element::new(kind);
        if self.works_on_painting() && self.painting_target().is_none() {
            e.name = Some(firecraft_doc::names::local_name("Painting"));
            return (self.doc.current_layer, e);
        }
        (self.writable_layer(), e)
    }

    /// The layer for objects that can't be on the Painting layer: the ordinary one nearest below it
    /// that isn't locked, else a new one.
    fn layer_under_painting(&mut self, painting: usize) -> usize {
        let open = |l: &Layer| l.is_ordinary() && !l.locked;
        if let Some(i) = self.doc.layers.iter().take(painting).rposition(open) {
            return i;
        }
        let mut l = Layer::new(self.new_layer_name());
        l.cells = vec![Vec::new(); self.doc.frames.len().max(1)];
        self.doc.layers.insert(painting, l);
        self.remap(|r| Some(ElementRef { layer: r.layer + usize::from(r.layer >= painting), ..r }));
        self.doc.current_layer += usize::from(self.doc.current_layer >= painting);
        painting
    }

    /// After an edit, `before` being the Painting layer as it was: only its two bitmaps are on it,
    /// Erased Area (always, empty if nothing is erased) under Painting. Other objects move to an
    /// ordinary layer. Neither has a blend mode or effects.
    pub(crate) fn settle_painting(&mut self, before: Option<&Layer>) {
        let Some(at) = self.painting_layer() else { return };
        let was = |erased: bool| {
            let mut all = before.into_iter().flat_map(|l| l.cells.iter().flatten());
            all.find(|e| matches!(e.kind, ElementKind::Bitmap(_)) && Retouch::is_erased_area(e) == erased)
        };
        let (was_erased, was_paint) = (was(true), was(false));
        let Some(l) = self.doc.layers.get_mut(at) else { return };
        l.shared = true;
        let mut objects: Vec<Option<Element>> = l.cells.iter_mut().flat_map(std::mem::take).map(Some).collect();
        let mut take = |fits: &dyn Fn(&Element) -> bool| {
            let i = objects.iter().position(|e| e.as_ref().is_some_and(|e| matches!(e.kind, ElementKind::Bitmap(_)) && fits(e)))?;
            objects.get_mut(i)?.take().map(|e| (i, e))
        };
        let same = |e: &Element, was: Option<&Element>| was.is_some_and(|w| w.id.number() == e.id.number());
        let erased = take(&|e| Retouch::is_erased_area(e) && same(e, was_erased))
            .or_else(|| take(&Retouch::is_erased_area))
            .or_else(|| take(&|e| same(e, was_erased)));
        // (A copy of Painting comes with an id of its own.)
        let plain = |e: &Element| !Retouch::is_erased_area(e) && e.blend == BlendMode::Normal && e.effects.is_empty();
        let paint = take(&|e| same(e, was_paint)).or_else(|| take(&plain));

        let (mut cell, mut places) = (Vec::new(), Vec::new());
        let (from, mut e) = erased.map_or((None, Retouch::nothing_erased()), |(i, e)| (Some(i), e));
        Retouch::settle_erased(&mut e, was_erased);
        places.extend(from.map(|i| (i, 0)));
        cell.push(e);
        if let Some((i, mut e)) = paint {
            // (Kept as an earlier file has them.)
            let old = was_paint.filter(|w| same(&e, Some(w)));
            e.blend = old.map_or(BlendMode::Normal, |w| w.blend);
            e.effects = old.map(|w| w.effects.clone()).unwrap_or_default();
            places.push((i, 1));
            cell.push(e);
        }
        l.cells = vec![cell];

        let (stray, objects): (Vec<usize>, Vec<Element>) =
            objects.into_iter().enumerate().filter_map(|(i, e)| Some((i, e?))).unzip();
        let mut moved = Vec::new();
        let mut layer = at;
        if !objects.is_empty() {
            let current = (self.doc.current_layer, self.doc.current_sublayer);
            let to = self.layer_under_painting(at);
            layer += usize::from(to == at);
            let refs = self.push_new(to, objects);
            moved = stray.into_iter().zip(refs).collect();
            if !self.selection.iter().any(|r| r.layer == layer && moved.iter().any(|(i, _)| *i == r.index)) && current.0 != at {
                (self.doc.current_layer, self.doc.current_sublayer) = current;
            }
        }
        self.remap(|r| {
            if r.layer != layer {
                return Some(r);
            }
            if let Some((_, to)) = places.iter().find(|(i, _)| *i == r.index) {
                return Some(ElementRef { index: *to, ..r });
            }
            let (_, to) = moved.iter().find(|(i, _)| *i == r.index)?;
            Some(ElementRef { layer: to.layer, index: to.index, ..r })
        });
    }
}
