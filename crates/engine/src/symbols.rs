//! Symbols (Modify > Symbol, the Library panel): Convert to Symbol, Break Apart, instances,
//! renaming/duplicating/deleting symbols, and the Symbol Editor link.
//!
//! As in Fireworks MX, a new symbol's content is centred on the symbol's origin (a 50x40
//! rectangle at (10, 10) becomes -25..25 x -20..20) and the instance's matrix moves it back.
//! Editing a symbol opens it as its own document (Fireworks MX's Symbol Editor window); every
//! change there is written back to the symbol, so instances update as you edit.

use std::sync::Arc;

use firecraft_doc::{Document, Element, ElementKind, Frame, Layer, Retouch, Symbol, SymbolKind};
use firecraft_raster::transform::Affine;
use instant::SystemTime;

use crate::{DocState, ElementRef, Session};

/// x, y, width, height.
type Bounds = (f64, f64, f64, f64);

/// A document that is a symbol being edited.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SymbolLink {
    /// The document the symbol belongs to (`DocState::id`): always the real document, also for
    /// a symbol opened from inside another Symbol Editor, so every edit reaches it.
    pub parent: u64,
    pub symbol: u32,
    /// Symbol space -> editor canvas.
    pub offset: (f64, f64),
    /// The editor's revision last written back.
    pub synced: u64,
    /// Where Done returns: the document, or the Symbol Editor it was opened from.
    pub back: u64,
    /// The document's revision whose symbols this editor holds (its copy is refreshed when the
    /// document's symbols change, e.g. by another Symbol Editor).
    pub parent_seen: u64,
    /// Whether it is a Bitmap symbol there: its Painting layer can't be deleted then.
    pub bitmap: bool,
}

/// Least room around a symbol's content in its editor (at least the content's own size is
/// added on each side, so there's space to work in all around it).
const EDITOR_MARGIN: f64 = 500.0;

/// The most pixels a Symbol Editor's canvas gets, as long as [`EDITOR_MARGIN`] fits, and how much of a
/// symbol it takes in each way: a perspective can stretch one to any size (71365 x 93339 for
/// circles_hi_bs3_rot2_fc.png, more than a picture can have). The rest lies outside the canvas.
const EDITOR_PIXELS: f64 = 64e6;
const EDITOR_CONTENT: f64 = 8000.0;

/// 9-slice guides at a rectangle's thirds: (left, right, top, bottom).
pub fn thirds(x: f64, y: f64, w: f64, h: f64) -> (f64, f64, f64, f64) {
    (
        (x + w / 3.0).round(),
        (x + 2.0 * w / 3.0).round(),
        (y + h / 3.0).round(),
        (y + 2.0 * h / 3.0).round(),
    )
}

/// A fresh, unused symbol id (Fireworks uses arbitrary 32-bit ids).
fn new_symbol_id(doc: &Document) -> u32 {
    let mut seed = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0x5eed_1234, |d| {
            d.subsec_nanos() ^ (d.as_secs() as u32).rotate_left(13)
        });
    loop {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let id = seed & 0x7fff_ffff;
        if id != 0 && !doc.symbols.iter().any(|s| s.id == id) {
            return id;
        }
    }
}

/// Point every instance of `id` (in `els`, recursively) at `f`.
fn for_instances(els: &mut [Element], id: u32, f: &mut dyn FnMut(&mut Element)) {
    for e in els {
        let is = matches!(&e.kind, ElementKind::Instance { symbol, .. } if *symbol == id);
        if is {
            f(e);
            continue;
        }
        match &mut e.kind {
            ElementKind::Group(children) => for_instances(children, id, f),
            ElementKind::Masked { content, .. } => for_instances(content, id, f),
            _ => {}
        }
    }
}

/// Every cell of every layer (the document's and its symbols').
fn all_cells(doc: &mut Document) -> Vec<&mut Vec<Element>> {
    let mut out: Vec<&mut Vec<Element>> = Vec::new();
    for l in &mut doc.layers {
        out.extend(l.cells.iter_mut());
    }
    for s in Arc::make_mut(&mut doc.symbols) {
        for l in &mut s.layers {
            out.extend(l.cells.iter_mut());
        }
    }
    out
}

/// The symbols `e` shows instances of (also inside groups and masks).
pub(crate) fn instances_in(e: &Element, out: &mut Vec<u32>) {
    match &e.kind {
        ElementKind::Instance { symbol, .. } => {
            if !out.contains(symbol) {
                out.push(*symbol);
            }
        }
        ElementKind::Group(children) => children.iter().for_each(|c| instances_in(c, out)),
        ElementKind::Masked { content, mask, .. } => {
            content.iter().for_each(|c| instances_in(c, out));
            instances_in(mask, out);
        }
        _ => {}
    }
}

/// Whether symbol `from` is `target` or contains an instance of it, directly or through other
/// symbols.
pub(crate) fn symbol_reaches(symbols: &[Symbol], from: u32, target: u32) -> bool {
    let mut seen = vec![from];
    let mut todo = vec![from];
    while let Some(id) = todo.pop() {
        if id == target {
            return true;
        }
        let Some(sym) = symbols.iter().find(|s| s.id == id) else {
            continue;
        };
        let mut used = Vec::new();
        for e in sym.layers.iter().flat_map(|l| l.cells.iter().flatten()) {
            instances_in(e, &mut used);
        }
        for u in used {
            if !seen.contains(&u) {
                seen.push(u);
                todo.push(u);
            }
        }
    }
    false
}

/// After a symbol's content changed: its instances' cached bounds and names.
pub(crate) fn refresh_instances(doc: &mut Document, id: u32) {
    let Some(sym) = doc.symbols.iter().find(|s| s.id == id) else {
        return;
    };
    let (content, name) = (sym.content_bounds(), sym.name.clone());
    for cell in all_cells(doc) {
        for_instances(cell, id, &mut |e| {
            if let ElementKind::Instance {
                matrix,
                bounds,
                name: n,
                ..
            } = &mut e.kind
            {
                *bounds = content.map(|(x, y, w, h)| matrix.map_rect(x, y, w, h));
                *n = name.clone();
            }
        });
    }
    // Symbols containing it changed size too: refresh nested instances, then every instance
    // from its symbol's (possibly new) content.
    firecraft_doc::refresh_nested_instance_bounds(Arc::make_mut(&mut doc.symbols).as_mut_slice());
    let info: Vec<(u32, Option<Bounds>)> =
        doc.symbols.iter().map(|s| (s.id, s.content_bounds())).collect();
    for cell in all_cells(doc) {
        for (sid, content) in &info {
            for_instances(cell, *sid, &mut |e| {
                if let ElementKind::Instance { matrix, bounds, .. } = &mut e.kind {
                    *bounds = content.map(|(x, y, w, h)| matrix.map_rect(x, y, w, h));
                }
            });
        }
    }
}

impl DocState {
    /// The symbol an object is an instance of.
    pub fn instance_symbol(&self, r: ElementRef) -> Option<u32> {
        match &self.element(r)?.kind {
            ElementKind::Instance { symbol, .. } => Some(*symbol),
            _ => None,
        }
    }

    /// Modify > Symbol > Convert to Symbol (F8): the selected objects become a symbol and are
    /// replaced by an instance of it (where the topmost of them was). Returns the symbol's id.
    pub fn convert_to_symbol(&mut self, name: &str, kind: SymbolKind) -> Option<u32> {
        self.convert_to_symbol_with(name, kind, false)
    }

    /// Convert to Symbol, optionally with 9-slice scaling guides (Fireworks CS; placed at the
    /// content's thirds, as Fireworks does).
    pub fn convert_to_symbol_with(&mut self, name: &str, kind: SymbolKind, nine: bool) -> Option<u32> {
        if !self.can_convert_to_symbol() {
            return None;
        }
        let refs = self.stacking_selection();
        let top = *refs.last()?;
        let nested = self.selection_nested();
        // A selected mask becomes an instance of itself, still the mask.
        let mask = match refs.as_slice() {
            [m] if m.is_mask() => Some(*m),
            _ => None,
        };
        let (x, y, w, h) = self.selection_bounds()?;
        // The content's centre becomes the symbol's origin (whole pixels keep bitmaps sharp).
        let (cx, cy) = ((x + w / 2.0).round(), (y + h / 2.0).round());
        let id = new_symbol_id(&self.doc);
        let name = if name.trim().is_empty() {
            firecraft_doc::names::local_name("Symbol")
        } else {
            name.trim().to_owned()
        };
        self.edit("Convert to Symbol", |s| {
            let (mut content, nested_at) = if let Some(m) = mask {
                match s.element(m).cloned() {
                    Some(e) => (vec![e], None),
                    None => return,
                }
            } else if nested {
                match s.take_list(&refs) {
                    Some((c, at)) => (c, Some(at)),
                    None => return,
                }
            } else {
                (s.take(&refs), None)
            };
            content.iter_mut().for_each(|e| e.translate(-cx, -cy));
            let mut layer = Layer::new(firecraft_doc::names::local_numbered("Layer {n}", 1));
            layer.cells = vec![content];
            let mut sym = Symbol {
                id,
                name: name.clone(),
                kind: SymbolKind::Graphic,
                layers: vec![layer, Layer::web_layer()],
                frames: 1,
                nine: nine.then(|| thirds(x - cx, y - cy, w, h)),
                retouch: Default::default(),
                raw: None,
            };
            sym.set_kind(kind);
            Arc::make_mut(&mut s.doc.symbols).push(sym);
            let instance = Element::new(ElementKind::Instance {
                symbol: id,
                name,
                matrix: Affine::translate(cx, cy),
                bounds: Some((x, y, w, h)),
                anim: firecraft_doc::Animation::default(),
                interpolation: None,
                placing: Default::default(),
            });
            if let Some(m) = mask {
                if let Some(e) = s.element_mut(m) {
                    *e = instance;
                    s.selection = vec![m];
                }
                return;
            }
            if let Some(at) = nested_at {
                if s.insert_in_list(at, instance) {
                    s.selection = vec![at];
                }
                return;
            }
            let below = refs
                .iter()
                .filter(|r| r.layer == top.layer && r.index < top.index)
                .count();
            let f = s.frame();
            if let Some(cell) = s.doc.layers.get_mut(top.layer).and_then(|l| l.elements_mut(f)) {
                let at = (top.index - below).min(cell.len());
                cell.insert(at, instance);
                s.selection = vec![ElementRef::new(top.layer, at)];
            }
            if let Some(r) = s.selection.first().copied() {
                s.make_current(r);
            }
        });
        Some(id)
    }

    /// Whether Convert to Symbol (F8) can convert the selection: objects in one layer's list, or
    /// sharing a list inside a group or mask, or one selected mask (which becomes an instance of
    /// itself, still the mask). Not with pixels selected.
    pub fn can_convert_to_symbol(&self) -> bool {
        let refs = self.stacking_selection();
        if refs.is_empty() || self.pixels.is_some() || self.selection_bounds().is_none() || self.painting_selected() {
            return false;
        }
        match refs.as_slice() {
            [m] if m.is_mask() => true,
            _ => !self.selection_nested() || self.one_list(&refs),
        }
    }

    /// An instance's outline: its symbol's content rectangle under the instance's matrix (a
    /// distorted instance has a distorted outline), corners clockwise from top-left. Also the
    /// symbol-space rectangle it comes from.
    pub fn instance_quad(&self, r: ElementRef) -> Option<([(f64, f64); 4], Bounds)> {
        let ElementKind::Instance { symbol, matrix, .. } = &self.element(r)?.kind else {
            return None;
        };
        let (x, y, w, h) = self
            .doc
            .symbols
            .iter()
            .find(|s| s.id == *symbol)?
            .content_bounds()?;
        let q = [
            matrix.apply(x, y),
            matrix.apply(x + w, y),
            matrix.apply(x + w, y + h),
            matrix.apply(x, y + h),
        ];
        Some((q, (x, y, w, h)))
    }

    /// The box an instance's matrix gives it, and the one it is drawn in: a symbol of bitmaps goes on
    /// whole pixels (Fireworks' way), whatever fractions scaling left in its matrix. `None`: drawn
    /// by its matrix (paths, 9-slice, or given a sub-pixel size).
    fn boxes(&self, e: &Element) -> Option<(Bounds, Bounds)> {
        let ElementKind::Instance { symbol, matrix, placing, .. } = &e.kind else { return None };
        let s = self.doc.symbols.iter().find(|s| s.id == *symbol)?;
        if *placing == firecraft_doc::Placing::Exact || s.nine.is_some() {
            return None;
        }
        // (A sub-pixel place the user chose isn't hidden: it stays.)
        let (dx, dy) = placing.off_grid(matrix);
        let on_grid = Affine::translate(-dx, -dy).then(matrix);
        if s.has_painting() {
            return None;
        }
        let mut drawn = Vec::new();
        for c in s.layers.iter().filter(|l| !l.web).flat_map(|l| l.elements(0)) {
            let ElementKind::Bitmap(p) = &c.kind else { return None };
            let size = (p.image.width(), p.image.height());
            let at = firecraft_raster::transform::instance_image_box(p.x, p.y, size, &on_grid, self.interpolation)?;
            drawn.push((at.0 + dx, at.1 + dy, at.2, at.3));
        }
        let (x, y, w, h) = s.content_bounds()?;
        Some((matrix.map_rect(x, y, w, h), crate::union(drawn.into_iter())?))
    }

    /// From the box an upright instance's matrix gives it to the one it is drawn in
    /// ([`boxes`](Self::boxes)). A sub-pixel resize starts from there, so the hidden fractions
    /// don't show up with it.
    pub fn to_drawn_box(&self, e: &Element) -> Option<Affine> {
        let ElementKind::Instance { matrix, .. } = &e.kind else { return None };
        if matrix.b != 0.0 || matrix.c != 0.0 {
            return None;
        }
        let (own, (x, y, w, h)) = self.boxes(e)?;
        Affine::rect_to_quad(own, [(x, y), (x + w, y), (x + w, y + h), (x, y + h)])
    }

    /// The box `e` is drawn in where that isn't its own bounds: a symbol of bitmaps on whole pixels
    /// (turned ones too), or a group with some.
    pub fn drawn_box(&self, e: &Element) -> Option<Bounds> {
        match &e.kind {
            ElementKind::Instance { .. } => Some(self.boxes(e)?.1),
            ElementKind::Group(children) => {
                let drawn: Vec<_> = children.iter().map(|c| self.drawn_box(c)).collect();
                drawn.iter().any(Option::is_some).then_some(())?;
                crate::union(drawn.into_iter().zip(children).filter_map(|(b, c)| b.or_else(|| c.bounds())))
            }
            _ => None,
        }
    }

    /// The rectangle around instance `r` as it is drawn: Fireworks' dotted box.
    pub fn instance_box(&self, r: ElementRef) -> Option<Bounds> {
        let rect = self.instance_rect(r)?;
        Some(self.element(r).and_then(|e| self.drawn_box(e)).unwrap_or(rect))
    }

    /// The rectangle around an instance's outline (x, y, w, h), by its matrix.
    pub fn instance_rect(&self, r: ElementRef) -> Option<(f64, f64, f64, f64)> {
        let (q, _) = self.instance_quad(r)?;
        let x0 = q.iter().map(|p| p.0).fold(f64::MAX, f64::min);
        let y0 = q.iter().map(|p| p.1).fold(f64::MAX, f64::min);
        let x1 = q.iter().map(|p| p.0).fold(f64::MIN, f64::max);
        let y1 = q.iter().map(|p| p.1).fold(f64::MIN, f64::max);
        Some((x0, y0, x1 - x0, y1 - y0))
    }

    /// Whether Break Apart has something to do.
    pub fn can_break_apart(&self) -> bool {
        let refs = self.break_apart_refs();
        match refs.as_slice() {
            [] => false,
            // A mask that is an instance (Convert to Symbol on the mask).
            [m] if m.is_mask() => true,
            _ => refs.iter().all(|r| !r.is_nested()) || self.one_list(&refs),
        }
    }

    /// The instances Break Apart works on: the selected ones, a masked instance counting as its
    /// symbol (as the Property inspector shows it). Inside a mask or group they must share one
    /// list.
    fn break_apart_refs(&self) -> Vec<ElementRef> {
        let mut refs: Vec<ElementRef> = self
            .selection
            .iter()
            .map(|r| self.paint_ref(*r))
            .filter(|r| self.instance_symbol(*r).is_some())
            .collect();
        refs.sort();
        refs.dedup();
        refs
    }

    /// Modify > Symbol > Break Apart: selected instances become ordinary objects (the symbol's,
    /// placed as the instance shows them); the symbol stays in the Library.
    pub fn break_apart(&mut self) {
        if !self.can_break_apart() {
            return;
        }
        let instances = self.break_apart_refs();
        // A mask: its symbol's objects become the mask (several as a group, as Paste as Mask
        // makes them), still selected.
        if let [m] = instances.as_slice()
            && m.is_mask()
        {
            let m = *m;
            let ctx = firecraft_doc::RenderCtx {
                mx_perspective: self.doc.mx_perspective,
                symbols: &self.doc.symbols,
                frame: self.doc.current_frame,
                interpolation: self.doc.interpolation,
                ..firecraft_doc::RenderCtx::EMPTY
            };
            let Some(mut objects) = self.element(m).map(|e| e.broken_apart(&ctx)) else {
                return;
            };
            let replacement = match objects.len() {
                0 => return,
                1 => objects.remove(0),
                _ => Element::new(ElementKind::Group(objects)),
            };
            self.edit("Break Apart", |s| {
                if let Some(e) = s.element_mut(m) {
                    *e = replacement;
                    s.selection = vec![m];
                }
            });
            return;
        }
        // Inside a mask or group: in place in that list.
        if instances.iter().any(ElementRef::is_nested) {
            let ctx = firecraft_doc::RenderCtx {
                mx_perspective: self.doc.mx_perspective,
                symbols: &self.doc.symbols,
                frame: self.doc.current_frame,
                interpolation: self.doc.interpolation,
                ..firecraft_doc::RenderCtx::EMPTY
            };
            let parts: Vec<(ElementRef, Vec<Element>)> = instances
                .iter()
                .filter_map(|r| Some((*r, self.element(*r)?.broken_apart(&ctx))))
                .collect();
            self.edit("Break Apart", |s| {
                let mut selection: Vec<ElementRef> = Vec::new();
                // Top-most first, so the places below stay valid.
                for (r, objects) in parts.into_iter().rev() {
                    let at = r.position();
                    let n = objects.len();
                    let Some(list) = s.list_mut(r) else { continue };
                    if at >= list.len() {
                        continue;
                    }
                    list.splice(at..=at, objects);
                    for sel in &mut selection {
                        *sel = sel.sibling(sel.position() + n - 1);
                    }
                    selection.extend((at..at + n).map(|i| r.sibling(i)));
                }
                selection.sort();
                s.selection = selection;
            });
            return;
        }
        let refs = self.stacking_selection();
        let ctx = firecraft_doc::RenderCtx {
            mx_perspective: self.doc.mx_perspective,
            symbols: &self.doc.symbols,
            frame: self.doc.current_frame,
            depth: 0,
            math: self.doc.color_math,
            interpolation: self.doc.interpolation,
            chain: [0; firecraft_doc::MAX_SYMBOL_DEPTH as usize],
            canvas_textures: false,
        };
        // Each instance's objects, in place (instances' own opacity/blend/effects are dropped,
        // as Fireworks does).
        let parts: Vec<(ElementRef, Vec<Element>)> = refs
            .iter()
            .filter_map(|r| {
                let e = self.element(*r)?;
                matches!(e.kind, ElementKind::Instance { .. }).then(|| (*r, e.broken_apart(&ctx)))
            })
            .collect();
        self.edit("Break Apart", |s| {
            let f = s.frame();
            let mut selection: Vec<ElementRef> = refs
                .iter()
                .filter(|r| s.instance_symbol(**r).is_none())
                .copied()
                .collect();
            // Bottom-most last so earlier indices stay valid.
            for (r, objects) in parts.into_iter().rev() {
                if let Some(cell) = s.doc.layers.get_mut(r.layer).and_then(|l| l.elements_mut(f))
                    && r.index < cell.len()
                {
                    let n = objects.len();
                    cell.splice(r.index..=r.index, objects);
                    // Shift selected objects above this one in the same layer.
                    for sel in &mut selection {
                        if sel.layer == r.layer && sel.index > r.index {
                            sel.index = sel.index + n - 1;
                        }
                    }
                    selection.extend((r.index..r.index + n).map(|index| ElementRef::new(r.layer, index)));
                }
            }
            selection.sort();
            s.selection = selection;
        });
    }

    /// Library: place an instance of `id` with its origin at (`x`, `y`) on the current layer,
    /// selected.
    /// In a Symbol Editor: whether an instance of `id` here would make the edited symbol contain
    /// itself (`id` is that symbol, or contains it through other symbols). Placing one would
    /// recurse endlessly.
    pub fn would_nest_itself(&self, id: u32) -> bool {
        self.symbol_link
            .is_some_and(|l| symbol_reaches(&self.doc.symbols, id, l.symbol))
    }

    /// Place an instance of symbol `id` with its origin at (`x`, `y`); nothing if that would put
    /// the edited symbol inside itself ([`DocState::would_nest_itself`]).
    pub fn insert_instance(&mut self, id: u32, x: f64, y: f64) {
        if self.would_nest_itself(id) {
            return;
        }
        let Some(sym) = self.doc.symbols.iter().find(|s| s.id == id) else {
            return;
        };
        let matrix = Affine::translate(x.round(), y.round());
        let bounds = sym
            .content_bounds()
            .map(|(bx, by, bw, bh)| matrix.map_rect(bx, by, bw, bh));
        // A symbol with frames of its own plays them (as Fireworks MX writes a new instance).
        let anim = firecraft_doc::Animation {
            frames: (sym.frames as u32).max(1),
            ..Default::default()
        };
        let el = Element::new(ElementKind::Instance {
            symbol: id,
            name: sym.name.clone(),
            matrix,
            bounds,
            anim,
            interpolation: None,
            placing: Default::default(),
        });
        self.add_element(el, "Insert Instance");
    }

    /// Library: turn a symbol's 9-slice scaling guides on (at its content's thirds) or off.
    pub fn set_symbol_nine(&mut self, id: u32, on: bool) {
        let Some(sym) = self.doc.symbols.iter().find(|s| s.id == id) else {
            return;
        };
        if sym.nine.is_some() == on {
            return;
        }
        self.edit(if on { "Enable 9-slice" } else { "Disable 9-slice" }, |s| {
            if let Some(sym) = Arc::make_mut(&mut s.doc.symbols).iter_mut().find(|x| x.id == id) {
                set_guides(sym, on);
            }
            refresh_instances(&mut s.doc, id);
        });
    }

    /// Library: change a symbol's type, everything in it staying. What was painted and erased on a Bitmap
    /// symbol still shows and stays on its Painting layer, but it can't be painted on on the canvas.
    pub fn set_symbol_kind(&mut self, id: u32, kind: SymbolKind) {
        let Some(sym) = self.doc.symbols.iter().find(|s| s.id == id) else { return };
        let (name, nine) = (sym.name.clone(), sym.nine.is_some());
        self.set_symbol_properties(id, &name, kind, nine);
    }

    /// Library > Properties: a symbol's name (blank: as it is), type
    /// ([`set_symbol_kind`](Self::set_symbol_kind)), and 9-slice scaling guides, as one step.
    pub fn set_symbol_properties(&mut self, id: u32, name: &str, kind: SymbolKind, nine: bool) {
        let Some(sym) = self.doc.symbols.iter().find(|s| s.id == id) else { return };
        let name = Some(name.trim()).filter(|n| !n.is_empty() && *n != sym.name.trim()).map(str::to_owned);
        if name.is_none() && sym.kind == kind && sym.nine.is_some() == nine {
            return;
        }
        self.edit("Symbol Properties", |s| {
            if let Some(sym) = Arc::make_mut(&mut s.doc.symbols).iter_mut().find(|x| x.id == id) {
                if let Some(name) = name {
                    sym.name = name;
                }
                if sym.kind != kind {
                    sym.set_kind(kind);
                }
                set_guides(sym, nine);
            }
            // Pixels selected on an instance that isn't worked on like a bitmap any more.
            let on = s.pixels.as_ref().and_then(|p| p.target);
            if on.is_some_and(|r| s.instance_symbol(r) == Some(id) && !s.paints_on_symbol(r)) {
                s.pixels = None;
            }
            refresh_instances(&mut s.doc, id);
        });
    }

    /// Library: rename a symbol (its instances show the new name).
    pub fn rename_symbol(&mut self, id: u32, name: &str) {
        let name = name.trim();
        if name.is_empty()
            || self
                .doc
                .symbols
                .iter()
                .find(|s| s.id == id)
                .is_none_or(|s| s.name == name)
        {
            return;
        }
        let name = name.to_owned();
        self.edit("Rename Symbol", |s| {
            if let Some(sym) = Arc::make_mut(&mut s.doc.symbols).iter_mut().find(|x| x.id == id) {
                sym.name = name;
            }
            refresh_instances(&mut s.doc, id);
        });
    }

    /// Library: a copy of a symbol ("name copy"); returns its id.
    pub fn duplicate_symbol(&mut self, id: u32) -> Option<u32> {
        let mut copy = self.doc.symbols.iter().find(|s| s.id == id)?.clone();
        let new = new_symbol_id(&self.doc);
        copy.id = new;
        copy.name = format!("{} copy", copy.name);
        // A new symbol for Fireworks: its node is written fresh.
        copy.raw = None;
        // A copy has no parameters of its own until some are marked.
        copy.layers
            .iter_mut()
            .flat_map(|l| l.cells.iter_mut().flatten())
            .for_each(crate::params::drop_marks);
        self.edit("Duplicate Symbol", |s| {
            Arc::make_mut(&mut s.doc.symbols).push(copy)
        });
        Some(new)
    }

    /// Library: delete a symbol and its instances (in the document and in other symbols).
    pub fn delete_symbol(&mut self, id: u32) {
        if !self.doc.symbols.iter().any(|s| s.id == id) {
            return;
        }
        self.edit("Delete Symbol", |s| {
            Arc::make_mut(&mut s.doc.symbols).retain(|x| x.id != id);
            fn strip(els: &mut Vec<Element>, id: u32) {
                els.retain(|e| !matches!(&e.kind, ElementKind::Instance { symbol, .. } if *symbol == id));
                for e in els {
                    match &mut e.kind {
                        ElementKind::Group(children) => strip(children, id),
                        ElementKind::Masked { content, .. } => strip(content, id),
                        _ => {}
                    }
                }
            }
            for cell in all_cells(&mut s.doc) {
                strip(cell, id);
            }
            // (Pages not read yet keep theirs, and the symbol in the file.)
            if s.doc.pages.as_deref().is_some_and(|p| p.list.iter().any(|p| p.content.is_some()))
                && let Some(pages) = &mut s.doc.pages
            {
                let others = Arc::make_mut(pages).list.iter_mut().filter_map(|p| p.content.as_mut());
                others.flat_map(|c| &mut c.layers).flat_map(|l| &mut l.cells).for_each(|c| strip(c, id));
            }
            s.selection.clear();
            s.pixels = None;
        });
    }

    /// The part of `sym` its editor's canvas is made for: its content, or of one too big what has pixels,
    /// about the symbol's origin.
    fn editor_box(&self, sym: &Symbol) -> Option<Bounds> {
        let all = sym.content_bounds()?;
        if all.2 <= EDITOR_CONTENT && all.3 <= EDITOR_CONTENT {
            return Some(all);
        }
        let ctx = self.object_ctx();
        let shown = |e: &Element| e.warped_pixels_box(&ctx).or_else(|| e.bounds());
        let art = sym.layers.iter().filter(|l| !l.web).flat_map(|l| l.elements(0)).filter_map(shown);
        let paint = sym.retouch.paint.as_ref().and_then(Element::bounds);
        let (x, y, w, h) = crate::union(art.chain(paint)).unwrap_or(all);
        let fit = |at: f64, size: f64| {
            let from = at.max((-EDITOR_CONTENT / 2.0).min(at + size - EDITOR_CONTENT));
            (from, size.min(EDITOR_CONTENT))
        };
        let ((x, w), (y, h)) = (fit(x, w), fit(y, h));
        Some((x, y, w, h))
    }

    /// The symbol's content as an editable document for the Symbol Editor, and the offset from
    /// symbol space to its canvas.
    pub fn symbol_document(&self, id: u32) -> Option<(Document, (f64, f64))> {
        let sym = self.doc.symbols.iter().find(|s| s.id == id)?;
        let (bx, by, bw, bh) = self.editor_box(sym).unwrap_or((-50.0, -50.0, 100.0, 100.0));
        let mut margin = EDITOR_MARGIN.max(bw.max(bh));
        while margin > EDITOR_MARGIN && (bw + 2.0 * margin) * (bh + 2.0 * margin) > EDITOR_PIXELS {
            margin = EDITOR_MARGIN.max(margin * 0.9);
        }
        let offset = ((margin - bx).round(), (margin - by).round());
        let (w, h) = (
            (bw + 2.0 * margin).ceil() as u32,
            (bh + 2.0 * margin).ceil() as u32,
        );
        let mut doc = Document::new(w, h, self.doc.resolution, None);
        doc.layers = sym
            .layers
            .iter()
            .map(|l| {
                let mut l = l.clone();
                l.cells
                    .iter_mut()
                    .flatten()
                    .for_each(|e| e.translate(offset.0, offset.1));
                l
            })
            .collect();
        if sym.has_painting() {
            // What was painted and erased on the canvas, on a layer of its own over the art.
            let mut retouch = sym.retouch.clone();
            retouch.translate(offset.0, offset.1);
            show_retouch(&mut doc.layers, &retouch);
        }
        if !doc.layers.iter().any(|l| l.web) {
            doc.layers.push(Layer::web_layer());
        }
        doc.frames = (0..sym.frames.max(1))
            .map(|i| numbered_frame(i + 1))
            .collect();
        // Instances inside the symbol need the other symbols.
        doc.symbols = self.doc.symbols.clone();
        doc.color_math = self.doc.color_math;
        doc.mx_perspective = self.doc.mx_perspective;
        doc.mx_text = self.doc.mx_text;
        doc.raw_tiles = self.doc.raw_tiles.clone();
        doc.path = Some(format!("Symbol: {}", sym.name));
        Some((doc, offset))
    }

    /// Write the Symbol Editor's content back into symbol `id` (live, without an undo step in
    /// this document: the editing is undone in the Symbol Editor).
    pub fn set_symbol_content(&mut self, id: u32, editor: &Document, offset: (f64, f64)) {
        self.set_symbol_content_with(id, editor, offset, None);
    }

    /// [`set_symbol_content`](Self::set_symbol_content), also setting the 9-slice guides when
    /// given (`Some(None)` turns them off).
    pub fn set_symbol_content_with(
        &mut self,
        id: u32,
        editor: &Document,
        offset: (f64, f64),
        editor_nine: Option<Option<(f64, f64, f64, f64)>>,
    ) {
        let Some(sym) = Arc::make_mut(&mut self.doc.symbols)
            .iter_mut()
            .find(|s| s.id == id)
        else {
            return;
        };
        let mut layers = editor.layers.clone();
        let mut retouch = None;
        if sym.has_painting() || layers.iter().any(Retouch::is_layer) {
            let mut now = Retouch::take_from(&mut layers, &sym.retouch);
            now.translate(-offset.0, -offset.1);
            // Undone in this document while the Symbol Editor doesn't change it.
            if !now.same(&sym.retouch) {
                sym.retouch = now.clone();
                retouch = Some(now);
            }
        }
        sym.layers = layers
            .iter()
            .map(|l| {
                let mut l = l.clone();
                l.cells
                    .iter_mut()
                    .flatten()
                    .for_each(|e| e.translate(-offset.0, -offset.1));
                l
            })
            .collect();
        sym.frames = editor.frames.len().max(1);
        // Guides moved in the editor (symbol space).
        if let Some(g) = editor_nine {
            sym.nine = g;
        }
        let edited = (sym.layers.clone(), sym.frames, sym.nine);
        // Tiles the edited objects refer to (pasted textures...).
        for (k, t) in editor.raw_tiles.iter() {
            if !self.doc.raw_tiles.contains_key(k) {
                Arc::make_mut(&mut self.doc.raw_tiles).insert(*k, t.clone());
            }
        }
        refresh_instances(&mut self.doc, id);
        // The Symbol Editor undoes its own editing: this document's undo and redo steps keep
        // the symbol as edited (undoing a Break Apart after editing the symbol brought back an
        // instance of the symbol as it was before the edit).
        let tiles = self.doc.raw_tiles.clone();
        let mut done: Vec<(*const Vec<Symbol>, Arc<Vec<Symbol>>)> = Vec::new();
        let live = self.live_edit.as_mut().map(|e| &mut e.before);
        for d in self.history.docs_mut().chain(live) {
            if !d.symbols.iter().any(|s| s.id == id) {
                continue;
            }
            // Steps sharing one symbol list share the edited one too.
            let key = Arc::as_ptr(&d.symbols);
            if let Some((_, patched)) = done.iter().find(|(k, _)| *k == key) {
                d.symbols = patched.clone();
            } else {
                if let Some(s) = Arc::make_mut(&mut d.symbols).iter_mut().find(|s| s.id == id) {
                    (s.layers, s.frames, s.nine) = edited.clone();
                    if let Some(r) = &retouch {
                        s.retouch = r.clone();
                    }
                }
                done.push((key, d.symbols.clone()));
            }
            for (k, t) in tiles.iter() {
                if !d.raw_tiles.contains_key(k) {
                    Arc::make_mut(&mut d.raw_tiles).insert(*k, t.clone());
                }
            }
            refresh_instances(d, id);
        }
        self.mark_changed();
    }
}

/// What was painted and erased on those of the symbols `new` where it isn't as in `old`.
fn changed_retouches(old: &[Symbol], new: &[Symbol]) -> Vec<(u32, Retouch)> {
    let was = |id: u32| old.iter().find(|s| s.id == id);
    let changed = new.iter().filter(|s| was(s.id).is_some_and(|w| !w.retouch.same(&s.retouch)));
    changed.map(|s| (s.id, s.retouch.clone())).collect()
}

fn numbered_frame(n: usize) -> Frame {
    Frame { name: firecraft_doc::names::local_numbered("Frame {n}", n), ..Frame::default() }
}

/// Turn a symbol's 9-slice scaling guides on (at its content's thirds) or off.
fn set_guides(sym: &mut Symbol, on: bool) {
    if sym.nine.is_some() == on {
        return;
    }
    // (First any guides: with some the content is what they slice.)
    sym.nine = on.then_some((0.0, 0.0, 0.0, 0.0));
    sym.nine = sym.nine.and(sym.content_bounds()).map(|(x, y, w, h)| thirds(x, y, w, h));
}

/// The Painting layer with `retouch` on top of a Symbol Editor's `layers` (in place of the one there,
/// Erased Area staying shown if it is).
fn show_retouch(layers: &mut Vec<Layer>, retouch: &Retouch) {
    let mut new = retouch.editor_layer();
    if let Some(l) = layers.iter_mut().find(|l| l.is_painting()) {
        let shown = l.cells.iter().flatten().any(|e| Retouch::is_erased_area(e) && e.visible);
        let erased = new.cells.iter_mut().flatten().filter(|e| Retouch::is_erased_area(e));
        erased.for_each(|e| e.visible = shown);
        l.cells = new.cells;
        return;
    }
    let at = layers.iter().position(|l| l.web).unwrap_or(layers.len());
    layers.insert(at, new);
}

impl DocState {
    /// In a Symbol Editor: what was painted here (or that undone) on the instances of other symbols of
    /// the document.
    fn painted_here(&self) -> Vec<(u32, Retouch)> {
        if Arc::ptr_eq(&self.doc.symbols, &self.symbols_seen) {
            return Vec::new();
        }
        changed_retouches(&self.symbols_seen, &self.doc.symbols)
    }

    /// Give symbols the given work, in the undo and redo steps too: another window undoes it.
    fn take_painted(&mut self, painted: &[(u32, Retouch)]) {
        if painted.is_empty() {
            return;
        }
        let live = self.live_edit.as_mut().map(|e| &mut e.before);
        for d in [&mut self.doc].into_iter().chain(self.history.docs_mut()).chain(live) {
            for (id, retouch) in painted {
                let Some(s) = Arc::make_mut(&mut d.symbols).iter_mut().find(|s| s.id == *id) else { continue };
                s.retouch = retouch.clone();
                refresh_instances(d, *id);
            }
        }
        self.mark_changed();
    }

    /// In a Symbol Editor: take the document's symbols, and what was painted on them in other windows
    /// into the undo steps here.
    fn take_symbols(&mut self, symbols: &Arc<Vec<Symbol>>) {
        self.take_painted(&changed_retouches(&self.doc.symbols, symbols));
        self.doc.symbols = symbols.clone();
        self.symbols_seen = symbols.clone();
        // (No longer a Bitmap symbol: its instance isn't worked on like a bitmap any more.)
        let on = self.pixels.as_ref().and_then(|p| p.target);
        if on.is_some_and(|r| self.instance_symbol(r).is_some() && !self.paints_on_symbol(r)) {
            self.pixels = None;
        }
        self.mark_changed();
    }

    /// In a Symbol Editor: have the symbol's `n` frames (made a Button in the Library, or no longer one).
    /// The document undoes that, so the undo steps here all get them.
    fn take_frames(&mut self, n: usize) {
        if self.doc.frames.len() == n {
            return;
        }
        let live = self.live_edit.as_mut().map(|e| &mut e.before);
        for d in [&mut self.doc].into_iter().chain(self.history.docs_mut()).chain(live) {
            let from = d.frames.len();
            d.frames.truncate(n);
            d.frames.extend((from..n).map(|i| numbered_frame(i + 1)));
            d.layers.iter_mut().for_each(|l| l.set_frames(n));
            d.current_frame = d.current_frame.min(n.saturating_sub(1));
        }
        self.selection.clear();
        self.mark_changed();
    }

    /// In a Symbol Editor: show the symbol's `retouch` (in symbol space) if it isn't what is shown.
    /// `has_painting`: whether the symbol has a Painting layer; one shown already stays. The document
    /// undoes painting on the canvas, so the undo steps here all get it. (With the layer deleted here,
    /// the steps that still have it keep it as it was.)
    fn take_retouch(&mut self, retouch: Retouch, has_painting: bool, offset: (f64, f64)) {
        let layer = self.doc.layers.iter().find(|l| Retouch::is_layer(l));
        if layer.is_none() && !has_painting {
            return;
        }
        let mut new = retouch;
        new.translate(offset.0, offset.1);
        let deleted = layer.is_none();
        if self.symbol_link.is_some_and(|l| l.bitmap) {
            // A Bitmap symbol always has the layer: undo and redo don't bring back one without it.
            let live = self.live_edit.as_mut().map(|e| &mut e.before);
            let without = self.history.docs_mut().chain(live).filter(|d| !d.layers.iter().any(Layer::is_painting));
            without.for_each(|d| show_retouch(&mut d.layers, &new));
        }
        if layer.is_some() {
            let shown = Retouch::take_from(&mut self.doc.layers.clone(), &new);
            // (The layer's eye may hide what is there.)
            let hidden = layer.is_some_and(|l| !l.visible);
            let mut wanted = new.clone();
            wanted.paint.iter_mut().for_each(|p| p.visible &= !hidden);
            if shown.same(&wanted) {
                return;
            }
        }
        show_retouch(&mut self.doc.layers, &new);
        let live = self.live_edit.as_mut().map(|e| &mut e.before);
        for d in self.history.docs_mut().chain(live) {
            if deleted && d.layers.iter().any(Layer::is_painting) {
                continue;
            }
            show_retouch(&mut d.layers, &new);
        }
        self.mark_changed();
    }

    /// Symbol `id` as it looks, as a document of its own (the Library's preview), with only the symbols
    /// it uses: the same document, the same look.
    pub fn symbol_picture(&self, id: u32) -> Option<Document> {
        let (mut doc, offset) = self.symbol_document(id)?;
        let sym = self.doc.symbols.iter().find(|s| s.id == id)?;
        if sym.has_painting() {
            let ctx = firecraft_doc::RenderCtx { symbols: &self.doc.symbols, ..firecraft_doc::RenderCtx::EMPTY };
            doc.layers = sym.plain_layers(&ctx, false);
            for e in doc.layers.iter_mut().flat_map(|l| l.cells.iter_mut()).flatten() {
                e.translate(offset.0, offset.1);
            }
        }
        let all = &self.doc.symbols;
        doc.symbols = Arc::new(all.iter().filter(|s| s.id != id && symbol_reaches(all, id, s.id)).cloned().collect());
        Some(doc)
    }
}

impl Session {
    /// The document that has the active one's settings (Color math, Perspective symbols, Text): a
    /// Symbol Editor's are its document's ([`sync_symbols`](Self::sync_symbols) passes them on).
    pub fn settings_doc_mut(&mut self) -> Option<&mut DocState> {
        let d = self.docs.get(self.active)?;
        let id = d.symbol_link.map_or(d.id, |l| l.parent);
        self.docs.iter_mut().find(|d| d.id == id)
    }

    /// Give Symbol Editors their documents' settings (changed or undone there; an undo in the editor
    /// brings back the editor's older ones).
    fn sync_settings(&mut self) {
        for i in 0..self.docs.len() {
            let Some(link) = self.docs.get(i).and_then(|d| d.symbol_link) else { continue };
            let Some(parent) = self.docs.iter().find(|d| d.id == link.parent) else { continue };
            let (math, perspective, text) = (parent.doc.color_math, parent.doc.mx_perspective, parent.doc.mx_text);
            let Some(d) = self.docs.get_mut(i) else { continue };
            if (d.doc.color_math, d.doc.mx_perspective, d.doc.mx_text) == (math, perspective, text) {
                continue;
            }
            // (Its symbol has nothing new to write back, except the text's own change.)
            let written = d.revision == link.synced;
            let dirty = d.dirty;
            (d.doc.color_math, d.doc.mx_perspective) = (math, perspective);
            let restyle = d.doc.mx_text != text;
            if restyle {
                d.doc.mx_text = text;
                d.match_text_setting();
            }
            d.mark_changed();
            d.dirty = dirty;
            if written && !restyle {
                d.symbol_link = Some(SymbolLink { synced: d.revision, ..link });
            }
        }
    }

    /// Open symbol `id` of document `doc` (index) in the Symbol Editor (or switch to it if it's
    /// already open).
    pub fn edit_symbol(&mut self, doc: usize, id: u32) {
        let Some(from) = self.docs.get(doc) else { return };
        let back = from.id;
        // From inside a Symbol Editor: the symbol still belongs to the real document.
        let doc = match from.symbol_link {
            Some(l) => match self.docs.iter().position(|d| d.id == l.parent) {
                Some(p) => p,
                None => return,
            },
            None => doc,
        };
        let Some(parent) = self.docs.get(doc) else { return };
        let (pid, parent_rev) = (parent.id, parent.revision);
        if let Some(i) = self
            .docs
            .iter()
            .position(|d| d.symbol_link.is_some_and(|l| l.parent == pid && l.symbol == id))
        {
            self.active = i;
            return;
        }
        let Some((editor, offset)) = parent.symbol_document(id) else {
            return;
        };
        let content = parent
            .doc
            .symbols
            .iter()
            .find(|s| s.id == id)
            .and_then(|s| parent.editor_box(s));
        let nine = parent
            .doc
            .symbols
            .iter()
            .find(|s| s.id == id)
            .and_then(|s| s.nine);
        let bitmap = parent.doc.symbols.iter().any(|s| s.id == id && s.kind == SymbolKind::Bitmap);
        self.push(editor);
        if let Some(d) = self.docs.last_mut() {
            d.symbol_link = Some(SymbolLink {
                parent: pid,
                symbol: id,
                offset,
                synced: d.revision,
                back,
                parent_seen: parent_rev,
                bitmap,
            });
            d.symbols_seen = d.doc.symbols.clone();
            d.symbol_nine = nine;
            // Open on the content (and the symbol's origin), not the whole canvas.
            d.view_focus = Some(match content {
                // (Of a symbol in a strong perspective the origin can be far outside the canvas.)
                Some((x, y, w, h))
                    if !(0.0..=f64::from(d.doc.width)).contains(&offset.0)
                        || !(0.0..=f64::from(d.doc.height)).contains(&offset.1) =>
                {
                    (x + offset.0, y + offset.1, w, h)
                }
                Some((x, y, w, h)) => {
                    let (x0, y0) = (x.min(0.0), y.min(0.0));
                    let (x1, y1) = ((x + w).max(0.0), (y + h).max(0.0));
                    (x0 + offset.0, y0 + offset.1, x1 - x0, y1 - y0)
                }
                None => (offset.0 - 100.0, offset.1 - 100.0, 200.0, 200.0),
            });
        }
    }

    /// The Symbol Editor's Done: write it back, close it and return to its document.
    pub fn finish_symbol_edit(&mut self, editor: u64) {
        // (A paused stroke counts.)
        if let Some(d) = self.docs.iter_mut().find(|d| d.id == editor) {
            d.finish_stroke();
        }
        self.sync_symbols();
        let Some(i) = self.docs.iter().position(|d| d.id == editor) else {
            return;
        };
        let link = self.docs.get(i).and_then(|d| d.symbol_link);
        self.close(i);
        // Back to the Symbol Editor it was opened from (if still open), else the document.
        let to = link.and_then(|l| {
            self.docs
                .iter()
                .position(|d| d.id == l.back)
                .or_else(|| self.docs.iter().position(|d| d.id == l.parent))
        });
        if let Some(p) = to {
            self.active = p;
        }
    }

    /// Write changed Symbol Editors back to their symbols (call once per frame). Editors whose
    /// document has closed or whose symbol was deleted are closed.
    pub fn sync_symbols(&mut self) {
        let mut close = Vec::new();
        for i in 0..self.docs.len() {
            let Some(link) = self.docs.get(i).and_then(|d| d.symbol_link) else {
                continue;
            };
            let Some(p) = self.docs.iter().position(|d| d.id == link.parent) else {
                close.push(i);
                continue;
            };
            if self
                .docs
                .get(p)
                .is_none_or(|d| !d.doc.symbols.iter().any(|s| s.id == link.symbol))
            {
                close.push(i);
                continue;
            }
            let Some(editor) = self.docs.get_mut(i) else { continue };
            // A stroke on a symbol's instance goes to the document when it is done, as to other instances.
            if editor.strokes_on_symbol() {
                continue;
            }
            if editor.revision == link.synced {
                // Saved with its document, not on its own (a drag that has ended marks it changed
                // after its last change was written back).
                editor.dirty = false;
            } else {
                let (content, revision, guides) = (editor.doc.clone(), editor.revision, editor.symbol_nine);
                let painted: Vec<_> = editor.painted_here().into_iter().filter(|(id, _)| *id != link.symbol).collect();
                // (An undo here also brings back the symbols of then: the document's are taken again.)
                let old_symbols = !Arc::ptr_eq(&editor.doc.symbols, &editor.symbols_seen);
                let mut parent_rev = link.parent_seen;
                if let Some(parent) = self.docs.get_mut(p) {
                    let changed_before = parent.revision != link.parent_seen;
                    parent.take_painted(&painted);
                    parent.set_symbol_content_with(link.symbol, &content, link.offset, Some(guides));
                    // Symbols made inside the editor (Convert to Symbol there) join the document.
                    let new: Vec<Symbol> = content
                        .symbols
                        .iter()
                        .filter(|s| !parent.doc.symbols.iter().any(|q| q.id == s.id))
                        .cloned()
                        .collect();
                    if !new.is_empty() {
                        Arc::make_mut(&mut parent.doc.symbols).extend(new);
                        parent.mark_changed();
                    }
                    // Its own write doesn't make the editor's copy stale.
                    if !changed_before {
                        parent_rev = parent.revision.wrapping_sub(u64::from(old_symbols));
                    }
                }
                if let Some(editor) = self.docs.get_mut(i) {
                    editor.symbol_link = Some(SymbolLink {
                        synced: revision,
                        parent_seen: parent_rev,
                        ..link
                    });
                    // Saved with its document, not on its own.
                    editor.dirty = false;
                }
            }
        }
        // Editors whose document's symbols changed (another Symbol Editor wrote back, undo, the
        // Library): take the document's symbols, so nested instances show the change.
        for i in 0..self.docs.len() {
            let Some(link) = self.docs.get(i).and_then(|d| d.symbol_link) else {
                continue;
            };
            let Some(parent) = self.docs.iter().find(|d| d.id == link.parent) else {
                continue;
            };
            let stroke = self.docs.get(i).is_some_and(DocState::strokes_on_symbol);
            if parent.revision == link.parent_seen || stroke {
                continue;
            }
            let (symbols, tiles, rev) = (
                parent.doc.symbols.clone(),
                parent.doc.raw_tiles.clone(),
                parent.revision,
            );
            // (Its guides too: the Library turns them on and off.)
            let own = symbols.iter().find(|s| s.id == link.symbol);
            let guides = own.and_then(|s| s.nine);
            let bitmap = own.is_some_and(|s| s.kind == SymbolKind::Bitmap);
            // Painted on the canvas (or that undone, or its type changed in the Library).
            let retouch = own.map(|s| (s.retouch.clone(), s.has_painting(), s.frames.max(1)));
            if let Some(editor) = self.docs.get_mut(i) {
                editor.symbol_nine = guides;
                editor.symbol_link = Some(SymbolLink { bitmap, ..link });
                let same = Arc::ptr_eq(&editor.doc.symbols, &symbols);
                if let Some((r, has_painting, frames)) = retouch {
                    editor.take_frames(frames);
                    editor.take_retouch(r, has_painting, link.offset);
                }
                if !same {
                    editor.take_symbols(&symbols);
                    editor.doc.raw_tiles = tiles;
                }
                let dirty = editor.dirty && !same;
                editor.symbol_link = Some(SymbolLink {
                    parent_seen: rev,
                    synced: if same { link.synced } else { editor.revision },
                    bitmap,
                    ..link
                });
                if dirty {
                    editor.dirty = false;
                }
            }
        }
        self.sync_settings();
        for i in close.into_iter().rev() {
            self.close(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ToolOptions;
    use firecraft_raster::Rgba;

    fn near(a: Option<(f64, f64, f64, f64)>, b: (f64, f64, f64, f64)) -> bool {
        a.is_some_and(|a| {
            [a.0 - b.0, a.1 - b.1, a.2 - b.2, a.3 - b.3]
                .iter()
                .all(|d| d.abs() < 1e-6)
        })
    }

    fn doc() -> DocState {
        let mut d = DocState::new(Document::new(300, 200, 72.0, Some(Rgba::WHITE)));
        let opts = ToolOptions {
            fill: Some(Rgba::new(200, 40, 40, 255)),
            stroke: None,
            ..Default::default()
        };
        d.add_shape((10.0, 10.0, 60.0, 50.0), false, &opts);
        d.add_shape((100.0, 20.0, 150.0, 70.0), true, &opts);
        d
    }

    /// Fireworks CS6, 2026-12-20: an instance's `ATMv` moves with it, and stays when it is scaled,
    /// turned or flipped. (Left behind, CS6 drew a moved 9-slice symbol's bitmap stretched
    /// differently.)
    #[test]
    fn where_fireworks_cs_placed_an_instance_moves_with_it() {
        use firecraft_raster::transform::Affine;
        let mut d = doc();
        d.selection = vec![ElementRef::new(0, 0), ElementRef::new(0, 1)];
        d.convert_to_symbol("thing", SymbolKind::Graphic).expect("converted");
        let bytes = firecraft_io::save_fireworks_png(&d.doc).expect("saved");
        let mut d = DocState::new(firecraft_io::open(&bytes, None).expect("opened"));
        let r = ElementRef::new(0, 0);
        d.selection = vec![r];
        // As Fireworks CS writes it: where the instance was placed.
        let raw = d.element_mut(r).and_then(|e| e.raw.as_mut()).expect("its node");
        let mut at = raw.child("MTX").cloned().expect("a matrix");
        at.tag = *b"ATM";
        raw.children.push(at);
        let at = |d: &DocState| {
            let bytes = firecraft_io::save_fireworks_png(&d.doc).expect("saved");
            let mut back = firecraft_io::open(&bytes, None).expect("opened");
            let origin = firecraft_io::canvas_origin(&back);
            let raw = back.layers[0].elements_mut(0).and_then(|c| c[0].raw.take()).expect("its node");
            let get = |t| raw.child("ATM").and_then(|a| a.float_of(t)).expect("a place");
            // In the file: document coordinates.
            (get("M20") + origin.0, get("M21") + origin.1)
        };
        assert_eq!(at(&d), (80.0, 40.0));
        d.move_selection(5.0, 3.0, "Move");
        assert_eq!(at(&d), (85.0, 43.0));
        let about = |m: Affine| Affine::translate(85.0, 43.0).then(&m.then(&Affine::translate(-85.0, -43.0)));
        let twice = about(Affine { a: 2.0, d: 1.5, ..Affine::IDENTITY });
        let originals = d.selected_elements();
        d.transform_from(&originals, &twice, "Scale");
        assert_eq!(at(&d), (85.0, 43.0));
        d.move_selection(10.0, 0.0, "Move");
        assert_eq!(at(&d), (95.0, 43.0));
        // One more transform of the same edit, from the objects as they were when it began.
        d.transform_from(&originals, &Affine::translate(10.0, 4.0).then(&twice), "Move");
        assert_eq!(at(&d), (95.0, 47.0));
        // The Scale tool transforms the symbol itself to where the instance goes.
        let (mut own, now) = (d.element(r).cloned().expect("it"), d.element(r).cloned().expect("it"));
        let ElementKind::Instance { matrix: to, .. } = &now.kind else { panic!("an instance") };
        if let ElementKind::Instance { matrix, .. } = &mut own.kind {
            *matrix = Affine::IDENTITY;
        }
        d.transform_from(&[(r, own)], &Affine::translate(-20.0, 1.0).then(to), "Move");
        assert_eq!(at(&d), (75.0, 48.0));
        // Canvas Size moves the canvas, not the objects (Fireworks MX).
        assert!(d.canvas_size(400, 300, crate::Anchor::BottomRight));
        assert_eq!(at(&d), (75.0, 48.0));
        d.undo();
        d.undo();
        assert_eq!(at(&d), (95.0, 47.0));
    }

    #[test]
    fn convert_and_break_apart_keep_the_picture() {
        let mut d = doc();
        let before = d.doc.render(0);
        d.selection = vec![ElementRef::new(0, 0), ElementRef::new(0, 1)];
        let id = d
            .convert_to_symbol("thing", SymbolKind::Graphic)
            .expect("converted");
        assert_eq!(d.doc.layers[0].elements(0).len(), 1);
        let sym = d.doc.symbols.iter().find(|s| s.id == id).expect("symbol");
        // Centred on the origin, as Fireworks does: bounds 10..150 x 10..70 -> centre (80, 40).
        assert!(
            near(sym.content_bounds(), (-70.0, -30.0, 140.0, 60.0)),
            "{:?}",
            sym.content_bounds()
        );
        assert!(
            near(d.selection_bounds(), (10.0, 10.0, 140.0, 60.0)),
            "{:?}",
            d.selection_bounds()
        );
        assert_eq!(d.doc.render(0), before);
        d.break_apart();
        assert_eq!(d.doc.layers[0].elements(0).len(), 2);
        assert_eq!(d.doc.render(0), before);
        assert!(
            d.doc.symbols.iter().any(|s| s.id == id),
            "the symbol stays in the Library"
        );
    }

    #[test]
    fn a_symbols_glow_can_be_clicked() {
        let mut d = doc();
        // The right square (100..150 x 20..70) glows 15 pixels out, then becomes a symbol.
        d.selection = vec![ElementRef::new(0, 1)];
        d.set_effects(
            vec![firecraft_doc::EffectEntry::from_pairs(&[
                ("EffectMoaID", "{7fe61102-6ce2-11d1-8c76000502701850}"),
                ("EffectIsVisible", "true"),
                ("BevelType", "4"),
                ("GlowWidth", "15"),
                ("OuterBevelColor", "#ff0000"),
            ])],
            "Glow",
        );
        d.convert_to_symbol("glowing", SymbolKind::Graphic).expect("converted");
        let instance = d.selection.first().copied().expect("the instance is selected");
        // In the glow above the square, outside its outline.
        assert_eq!(d.hit_test(125.0, 9.0), Some(instance));
        assert_eq!(d.hit_test(125.0, 1.0), None, "beyond the glow");
        // The same as a perspective instance drawn the Fireworks MX way.
        d.doc.mx_perspective = true;
        if let Some(e) = d.element_mut(instance)
            && let ElementKind::Instance { matrix, .. } = &mut e.kind
        {
            matrix.g = 1e-5;
        }
        assert_eq!(d.hit_test(125.0, 9.0), Some(instance));
    }

    #[test]
    fn symbol_editor_round_trip_updates_instances() {
        let mut s = Session::default();
        s.push(doc().doc);
        let d = s.active_doc_mut().expect("doc");
        d.selection = vec![ElementRef::new(0, 0)];
        let id = d
            .convert_to_symbol("box", SymbolKind::Graphic)
            .expect("converted");
        d.insert_instance(id, 200.0, 150.0);
        s.edit_symbol(0, id);
        assert_eq!(s.active, 1);
        // Move the content right by 5 in the editor: both instances move.
        let ed = s.active_doc_mut().expect("editor");
        ed.select_all();
        ed.move_selection(5.0, 0.0, "Move");
        s.sync_symbols();
        let parent = &s.docs[0];
        let xs: Vec<f64> = parent.doc.layers[0]
            .elements(0)
            .iter()
            .filter_map(|e| e.bounds().map(|b| b.0))
            .collect();
        let has = |v: f64| xs.iter().any(|x| (x - v).abs() < 1e-6);
        assert!(has(15.0) && has(180.0), "{xs:?}");
        // Deleting the symbol closes its editor.
        s.docs[0].delete_symbol(id);
        s.sync_symbols();
        assert_eq!(s.docs.len(), 1);
    }
    /// Moving a 9-slice guide in the Symbol Editor redraws the document's instances (the kept
    /// picture of a stretched one didn't depend on the guides).
    #[test]
    fn moved_nine_slice_guides_show_in_the_document() {
        for classic in [false, true] {
            let mut s = Session::default();
            s.push(doc().doc);
            let d = s.active_doc_mut().expect("doc");
            d.doc.mx_perspective = classic;
            d.selection = vec![ElementRef::new(0, 0), ElementRef::new(0, 1)];
            let id = d.convert_to_symbol("box", SymbolKind::Graphic).expect("converted");
            d.set_symbol_nine(id, true);
            let originals = d.selected_elements();
            d.transform_from(&originals, &firecraft_raster::transform::Affine { a: 1.6, d: 1.5, ..firecraft_raster::transform::Affine::IDENTITY }, "Scale");
            // As the canvas draws.
            let mut cache = firecraft_doc::RenderCache::new();
            let before = d.doc.render_cached(0, &mut cache);
            s.edit_symbol(0, id);
            let ed = s.active_doc_mut().expect("editor");
            let g = ed.symbol_nine.expect("guides");
            ed.symbol_nine = Some((g.0 - 12.0, g.1, g.2, g.3 + 8.0));
            ed.mark_changed();
            s.sync_symbols();
            let after = s.docs[0].doc.render_cached(0, &mut cache);
            assert!(after != before, "drawn with the moved guides");
            assert!(after == s.docs[0].doc.render(0));
            // And back.
            let ed = s.active_doc_mut().expect("editor");
            ed.symbol_nine = Some(g);
            ed.mark_changed();
            s.sync_symbols();
            assert!(s.docs[0].doc.render_cached(0, &mut cache) == before);
        }
    }

    /// A drag of a 9-slice guide is one undo step in the Symbol Editor, and the document follows.
    #[test]
    fn moving_a_nine_slice_guide_can_be_undone() {
        let mut s = Session::default();
        s.push(doc().doc);
        let d = s.active_doc_mut().expect("doc");
        d.selection = vec![ElementRef::new(0, 0)];
        let id = d.convert_to_symbol("box", SymbolKind::Graphic).expect("converted");
        s.edit_symbol(0, id);
        // Turned on in the Library while the editor is open: there at once.
        s.docs[0].set_symbol_nine(id, true);
        s.sync_symbols();
        let start = s.docs[1].symbol_nine.expect("guides");
        let nine = |s: &Session| s.docs[0].doc.symbols.iter().find(|x| x.id == id).and_then(|x| x.nine);
        let labels = |s: &Session| s.docs[1].history.labels().map(str::to_owned).collect::<Vec<_>>();
        // An edit, then a drag with several positions.
        s.docs[1].select_all();
        s.docs[1].move_selection(5.0, 0.0, "Move");
        let moved = |by: f64| (start.0 + by, start.1, start.2, start.3);
        s.docs[1].begin_guide_move("Move Guide");
        for by in [1.0, 4.0, 7.0] {
            s.docs[1].move_guides(moved(by));
            s.sync_symbols();
            assert_eq!(nine(&s), Some(moved(by)), "live");
        }
        s.docs[1].end_guide_move();
        assert_eq!(labels(&s), ["Move", "Move Guide"]);
        s.sync_symbols();
        assert!(s.docs[0].dirty && !s.docs[1].dirty, "the document has the change to save");
        // Not while nothing is dragged, and no step for one put back.
        s.docs[1].move_guides(moved(9.0));
        s.docs[1].begin_guide_move("Move Guide");
        s.docs[1].move_guides(moved(9.0));
        s.docs[1].move_guides(moved(7.0));
        s.docs[1].end_guide_move();
        assert_eq!((s.docs[1].symbol_nine, labels(&s).len()), (Some(moved(7.0)), 2));
        // Undo the drag: the guides go back, the edit before it stays.
        let x = |s: &Session| s.docs[1].element(ElementRef::new(0, 0)).and_then(Element::bounds).map(|b| b.0);
        let edited = x(&s);
        s.docs[1].undo();
        s.sync_symbols();
        assert_eq!((s.docs[1].symbol_nine, nine(&s), x(&s)), (Some(start), Some(start), edited));
        s.docs[1].redo();
        s.sync_symbols();
        assert_eq!((s.docs[1].symbol_nine, nine(&s)), (Some(moved(7.0)), Some(moved(7.0))));
        s.docs[1].undo();
        s.docs[1].redo();
        s.docs[1].undo();
        assert_eq!(s.docs[1].symbol_nine, Some(start));
        // Another edit's undo leaves the guides alone.
        s.docs[1].undo();
        s.sync_symbols();
        assert_eq!(s.docs[1].symbol_nine, Some(start));
        s.docs[0].set_symbol_nine(id, false);
        s.sync_symbols();
        s.docs[1].select_all();
        s.docs[1].move_selection(1.0, 0.0, "Move");
        s.docs[1].undo();
        s.sync_symbols();
        assert_eq!((s.docs[1].symbol_nine, nine(&s)), (None, None));
    }

    /// Color math, Perspective symbols and Text are the document's, its Symbol Editors' too.
    #[test]
    fn symbol_editors_have_their_documents_settings() {
        let mut s = Session::default();
        s.push(doc().doc);
        let d = s.active_doc_mut().expect("doc");
        (d.doc.mx_perspective, d.doc.mx_text) = (true, true);
        d.selection = vec![ElementRef::new(0, 0)];
        let id = d.convert_to_symbol("box", SymbolKind::Graphic).expect("converted");
        s.edit_symbol(0, id);
        let settings = |s: &Session, i: usize| {
            let d = &s.docs[i].doc;
            (d.mx_perspective, d.mx_text, d.color_math)
        };
        assert_eq!(settings(&s, 1), settings(&s, 0));
        // Changed in the editor: the document's, as a step there.
        let steps = s.docs[0].history.labels().count();
        s.settings_doc_mut().expect("the document").set_mx_perspective(false);
        s.sync_symbols();
        assert_eq!((settings(&s, 0).0, settings(&s, 1).0), (false, false));
        assert_eq!((s.docs[0].history.labels().count(), s.docs[1].history.labels().count()), (steps + 1, 0));
        // Changed in the document, or undone there.
        s.docs[0].set_color_math(firecraft_raster::ColorMath::Precise);
        s.docs[0].set_mx_text(false);
        s.sync_symbols();
        assert_eq!(settings(&s, 1), settings(&s, 0));
        (0..3).for_each(|_| s.docs[0].undo());
        s.sync_symbols();
        assert!(settings(&s, 1) == settings(&s, 0) && settings(&s, 0).0);
        // Undoing an edit in the editor doesn't bring back an older setting.
        let ed = &mut s.docs[1];
        ed.select_all();
        ed.move_selection(5.0, 0.0, "Move");
        s.sync_symbols();
        s.docs[0].set_mx_perspective(false);
        s.sync_symbols();
        s.docs[1].undo();
        s.sync_symbols();
        assert_eq!((settings(&s, 0).0, settings(&s, 1).0), (false, false));
        // Nothing left to write back.
        let seen = (s.docs[0].revision, s.docs[1].revision);
        s.sync_symbols();
        assert_eq!((s.docs[0].revision, s.docs[1].revision), seen);
    }

    /// Edits made in a Symbol Editor are undone there, not by the document's own undo: an
    /// instance broken apart, the symbol then edited, and the Break Apart undone shows the
    /// symbol as edited (it showed the symbol from before the edit until the next edit).
    #[test]
    fn document_undo_keeps_symbol_editor_edits() {
        let mut s = Session::default();
        s.push(doc().doc);
        let d = s.active_doc_mut().expect("doc");
        d.selection = vec![ElementRef::new(0, 0)];
        let id = d.convert_to_symbol("box", SymbolKind::Graphic).expect("converted");
        let before = d.doc.render(0);
        d.break_apart();
        s.edit_symbol(0, id);
        let ed = s.active_doc_mut().expect("editor");
        ed.select_all();
        ed.move_selection(5.0, 0.0, "Move");
        s.sync_symbols();
        s.active = 0;
        let d = s.active_doc_mut().expect("doc");
        // The broken-apart objects didn't move; undo brings the instance back, moved.
        assert_eq!(d.doc.render(0), before);
        d.undo();
        assert!(d.instance_symbol(ElementRef::new(0, 0)).is_some());
        let x = d.element(ElementRef::new(0, 0)).and_then(|e| e.bounds()).map(|b| b.0);
        assert_eq!(x.map(f64::round), Some(15.0));
        assert_ne!(d.doc.render(0), before);
        // Redo and undo again keep it too.
        d.redo();
        d.undo();
        let x = d.element(ElementRef::new(0, 0)).and_then(|e| e.bounds()).map(|b| b.0);
        assert_eq!(x.map(f64::round), Some(15.0));
        // Undoing the Convert to Symbol itself still undoes it (the objects, unmoved).
        d.undo();
        assert!(d.instance_symbol(ElementRef::new(0, 0)).is_none());
    }

    /// In a symbol's editor, an instance of a symbol containing it can't be pasted or dropped
    /// (it would contain itself); others can.
    #[test]
    fn a_symbol_cannot_be_placed_inside_itself() {
        let mut s = Session::default();
        s.push(doc().doc);
        let d = s.active_doc_mut().expect("doc");
        d.add_shape((150.0, 20.0, 190.0, 60.0), false, &ToolOptions::default());
        d.selection = vec![ElementRef::new(0, 0)];
        let inner = d.convert_to_symbol("inner", SymbolKind::Graphic).expect("inner");
        let other = {
            let n = d.doc.layers[0].elements(0).len();
            d.selection = vec![ElementRef::new(0, n - 1)];
            d.convert_to_symbol("other", SymbolKind::Graphic).expect("other")
        };
        let at = d.doc.layers[0]
            .elements(0)
            .iter()
            .position(|e| matches!(&e.kind, ElementKind::Instance { symbol, .. } if *symbol == inner))
            .expect("inner instance");
        d.selection = vec![ElementRef::new(0, at)];
        let outer = d.convert_to_symbol("outer", SymbolKind::Graphic).expect("outer");
        // Copy an outer instance, then edit the inner symbol.
        let top = d.doc.layers[0].elements(0).len();
        d.selection = (0..top)
            .map(|i| ElementRef::new(0, i))
            .filter(|r| d.instance_symbol(*r) == Some(outer))
            .collect();
        let clip = d.copy().expect("copied");
        s.edit_symbol(0, inner);
        let ed = s.active_doc_mut().expect("inner editor");
        let n = ed.doc.layers[0].elements(0).len();
        assert!(ed.would_nest_itself(outer) && ed.would_nest_itself(inner));
        assert!(!ed.would_nest_itself(other));
        // Dropping from the Library is refused (Fireworks: "a symbol can not contain a copy of
        // itself"); other symbols can be placed.
        ed.insert_instance(outer, 0.0, 0.0);
        ed.insert_instance(inner, 0.0, 0.0);
        assert_eq!(ed.doc.layers[0].elements(0).len(), n);
        ed.insert_instance(other, 0.0, 0.0);
        assert_eq!(ed.doc.layers[0].elements(0).len(), n + 1);
        // Pasting goes in as copies of the symbols that lead back (as Fireworks MX does):
        // "outer" and "inner" again, with new ids, and nothing contains itself.
        ed.paste(&clip);
        let els = ed.doc.layers[0].elements(0);
        assert_eq!(els.len(), n + 2);
        let pasted = match &els[n + 1].kind {
            ElementKind::Instance { symbol, .. } => *symbol,
            _ => panic!("not an instance"),
        };
        assert_ne!(pasted, outer);
        let name = |id: u32| ed.doc.symbols.iter().find(|s| s.id == id).map(|s| s.name.clone());
        assert_eq!(name(pasted).as_deref(), Some("outer"));
        assert!(!symbol_reaches(&ed.doc.symbols, pasted, inner));
        assert_eq!(ed.doc.symbols.iter().filter(|s| s.name == "inner").count(), 2);
        s.sync_symbols();
        let root = &s.docs[0];
        assert!(
            !root
                .doc
                .symbols
                .iter()
                .any(|x| symbol_reaches_strict(&root.doc.symbols, x.id))
        );
    }

    /// Whether symbol `id` contains itself (through at least one instance).
    fn symbol_reaches_strict(symbols: &[Symbol], id: u32) -> bool {
        let Some(sym) = symbols.iter().find(|s| s.id == id) else {
            return false;
        };
        let mut used = Vec::new();
        for e in sym.layers.iter().flat_map(|l| l.cells.iter().flatten()) {
            instances_in(e, &mut used);
        }
        used.iter().any(|&u| symbol_reaches(symbols, u, id))
    }

    /// Symbol 2 edited from inside Symbol 3's editor (mechscene2.png): the change reaches the
    /// document, the outer editor shows it, Done returns to the outer editor, and reopening
    /// keeps it.
    #[test]
    fn nested_symbol_edit_reaches_the_document() {
        let mut s = Session::default();
        s.push(doc().doc);
        let d = s.active_doc_mut().expect("doc");
        d.selection = vec![ElementRef::new(0, 0)];
        let inner = d.convert_to_symbol("inner", SymbolKind::Graphic).expect("inner");
        d.selection = vec![ElementRef::new(0, 0)];
        let outer = d.convert_to_symbol("outer", SymbolKind::Graphic).expect("outer");
        let bounds = |d: &DocState, id: u32| {
            d.doc
                .symbols
                .iter()
                .find(|s| s.id == id)
                .and_then(Symbol::content_bounds)
        };
        let before = bounds(&s.docs[0], inner).expect("inner bounds");
        let outer_before = bounds(&s.docs[0], outer).expect("outer bounds");
        s.edit_symbol(0, outer);
        let a = s.active;
        s.edit_symbol(a, inner);
        let b = s.active;
        assert_ne!(a, b);
        let ed = s.active_doc_mut().expect("inner editor");
        ed.select_all();
        ed.move_selection(5.0, 0.0, "Move");
        s.sync_symbols();
        // The document has it, and the outer editor's copy too.
        let moved = (before.0 + 5.0, before.1, before.2, before.3);
        assert_eq!(bounds(&s.docs[0], inner), Some(moved));
        assert_eq!(bounds(&s.docs[a], inner), Some(moved));
        assert!(bounds(&s.docs[0], outer).is_some_and(|b| (b.0 - outer_before.0 - 5.0).abs() < 1e-9));
        // Done returns to the outer editor, then to the document.
        let b_id = s.docs[b].id;
        s.finish_symbol_edit(b_id);
        assert_eq!(s.active, a);
        let a_id = s.docs[a].id;
        s.finish_symbol_edit(a_id);
        assert_eq!(s.active, 0);
        assert_eq!(bounds(&s.docs[0], inner), Some(moved));
        // Reopened, the outer editor shows the edited inner symbol.
        s.edit_symbol(0, outer);
        let r = s.active;
        assert_eq!(bounds(&s.docs[r], inner), Some(moved));
    }

    /// The reporter's scalingEffects.png: a rectangle with a 4 px glow (width and softness 4),
    /// alone, grouped and as a symbol instance, each scaled 50% with Numeric Transform. In
    /// Fireworks MX the glow becomes 2 px width and softness in all three, so they look alike.
    #[test]
    fn scaled_effects_match_alone_grouped_and_as_an_instance() {
        fn glow_doc() -> DocState {
            let mut d = DocState::new(Document::new(200, 160, 72.0, Some(Rgba::WHITE)));
            let opts = ToolOptions {
                fill: Some(Rgba::new(0, 0, 0, 255)),
                stroke: None,
                ..Default::default()
            };
            d.add_shape((40.0, 40.0, 140.0, 110.0), false, &opts);
            if let Some(e) = d.element_mut(ElementRef::new(0, 0)) {
                e.effects.push(firecraft_doc::effects::EffectEntry::from_pairs(&[
                    ("EffectIsVisible", "true"),
                    ("EffectMoaID", "{7fe61102-6ce2-11d1-8c76000502701850}"),
                    ("BevelType", "4"),
                    ("BevelContrast", "75"),
                    ("GlowStartDistance", "0"),
                    ("GlowWidth", "4"),
                    ("MaskSoftness", "4"),
                    ("OuterBevelColor", "#ff0000"),
                ]));
            }
            d.selection = vec![ElementRef::new(0, 0)];
            d
        }
        let glow = |e: &Element| {
            let fx = &e.effects[0];
            (fx.get("GlowWidth").map(str::to_owned), fx.get("MaskSoftness").map(str::to_owned))
        };
        let two = (Some("2".to_owned()), Some("2".to_owned()));

        let mut alone = glow_doc();
        alone.numeric_transform(0.5, 0.5, 0.0, true, false);
        let e = alone.element(ElementRef::new(0, 0)).cloned().unwrap_or_else(|| panic!("no rectangle"));
        assert_eq!(glow(&e), two);
        let picture = alone.doc.render(0);

        let mut grouped = glow_doc();
        grouped.group();
        grouped.numeric_transform(0.5, 0.5, 0.0, true, false);
        let Some(ElementKind::Group(members)) = grouped.element(ElementRef::new(0, 0)).map(|e| e.kind.clone()) else {
            panic!("no group");
        };
        assert_eq!(glow(&members[0]), two);
        assert!(grouped.doc.render(0).pixels() == picture.pixels(), "the group draws as the rectangle alone");

        let mut instance = glow_doc();
        assert!(instance.convert_to_symbol("glow", SymbolKind::Graphic).is_some());
        instance.numeric_transform(0.5, 0.5, 0.0, true, false);
        // The symbol keeps its 4 px glow; the instance draws it at 2 px.
        assert_eq!(glow(&instance.doc.symbols[0].layers[0].elements(0)[0]), (Some("4".to_owned()), Some("4".to_owned())));
        assert!(instance.doc.render(0).pixels() == picture.pixels(), "the instance draws as the rectangle alone");
    }

    /// What a Glow with a negative offset cuts, as Fireworks MX does it (docs/behavior/effects.md):
    /// from a symbol's turned bitmap's whole square, empty corners included, and past the reach of
    /// a shadow before it.
    #[test]
    fn a_negative_glow_cuts_the_whole_picture() {
        use firecraft_doc::effects::EffectEntry;
        let glow = |offset: &str| {
            EffectEntry::from_pairs(&[
                ("EffectIsVisible", "true"),
                ("EffectMoaID", "{7fe61102-6ce2-11d1-8c76000502701850}"),
                ("BevelType", "4"),
                ("BevelContrast", "100"),
                ("EdgeThreshold", "1"),
                ("GlowStartDistance", offset),
                ("GlowWidth", "0"),
                ("MaskSoftness", "0"),
            ])
        };
        let shadow = EffectEntry::from_pairs(&[
            ("EffectIsVisible", "true"),
            ("EffectMoaID", "{a7944db8-6ce2-11d1-8c76000502701850}"),
            ("ShadowAngle", "315"),
            ("ShadowDistance", "10"),
            ("ShadowBlur", "0"),
            ("ShadowColor", "#000000ff"),
        ]);
        // A disc in a square of its size, 50..90 on the canvas.
        let doc = |effects: Vec<EffectEntry>, symbol: bool, turn: f64| {
            let mut img = firecraft_raster::RgbaImage::new(40, 40, Rgba::TRANSPARENT);
            for y in 0..40_i64 {
                for x in 0..40_i64 {
                    if symbol && (2 * x - 39).pow(2) + (2 * y - 39).pow(2) > 1600 {
                        continue;
                    }
                    img.set(x, y, Rgba::new(200, 50, 50, 255));
                }
            }
            let mut d = DocState::new(Document::new(140, 140, 72.0, None));
            d.add_element(Element::new(ElementKind::Bitmap(firecraft_doc::Bitmap { x: 50, y: 50, image: img })), "Bitmap");
            d.selection = vec![ElementRef::new(0, 0)];
            if symbol {
                d.convert_to_symbol("disc", SymbolKind::Graphic).expect("a symbol");
                d.numeric_transform(1.0, 1.0, turn, true, false);
            }
            d.element_mut(ElementRef::new(0, 0)).expect("the object").effects = effects;
            let out = d.doc.render(0);
            let seen = |x: i64| (0..140).any(|y| out.get(x, y).is_some_and(|p| p.a > 100));
            ((0..140).find(|x| seen(*x)), (0..140).rev().find(|x| seen(*x)))
        };
        let whole = doc(Vec::new(), true, 45.0);
        assert_eq!(doc(vec![glow("-6")], true, 45.0), whole, "only the turned square's corners go");
        assert_eq!(doc(vec![glow("-6")], true, 0.0), (Some(56), Some(83)));
        // The shadow reaches 7 px out; cut by 6, twice the 1 px left stays; cut by 15, 8 px go.
        assert_eq!(doc(vec![shadow.clone(), glow("-6")], false, 0.0), (Some(56), Some(91)));
        assert_eq!(doc(vec![shadow, glow("-15")], false, 0.0), (Some(65), Some(81)));
    }

    /// Numeric Transform without Scale Attributes, as Fireworks MX does it: a 50% scale or a
    /// 90° turn keeps the 8 px stroke, the gradient's handles where they were on the canvas and
    /// the 10 px shadow at 315°.
    #[test]
    fn numeric_transform_without_scale_attributes_keeps_them() {
        let make = || {
            let mut d = DocState::new(Document::new(300, 200, 72.0, Some(Rgba::WHITE)));
            let opts = ToolOptions {
                fill: Some(Rgba::new(200, 40, 40, 255)),
                stroke: Some(Rgba::new(0, 0, 0, 255)),
                stroke_size: 8,
                ..Default::default()
            };
            d.add_shape((20.0, 20.0, 220.0, 120.0), false, &opts);
            let r = ElementRef::new(0, 0);
            if let Some(e) = d.element_mut(r) {
                if let ElementKind::Path(p) = &mut e.kind
                    && let Some(f) = p.fill.as_mut()
                {
                    f.gradient = Some(firecraft_raster::gradient::Gradient {
                        kind: firecraft_raster::gradient::GradientKind::Linear,
                        colors: vec![(0.0, Rgba::WHITE), (1.0, Rgba::new(0, 0, 0, 255))],
                        opacity: Vec::new(),
                        start: (20.0, 70.0),
                        end: (220.0, 70.0),
                        side: (20.0, 170.0),
                    });
                }
                e.effects.push(firecraft_doc::effects::EffectEntry::from_pairs(&[
                    ("EffectMoaID", "{a7944db8-6ce2-11d1-8c76000502701850}"),
                    ("ShadowDistance", "10"),
                    ("ShadowBlur", "4"),
                    ("ShadowAngle", "315"),
                ]));
            }
            d.selection = vec![r];
            d
        };
        let attrs = |d: &DocState| {
            let e = d.element(ElementRef::new(0, 0)).cloned().unwrap_or_else(|| panic!("no rectangle"));
            let ElementKind::Path(p) = &e.kind else { panic!("not a path") };
            let width = p.stroke.as_ref().map(|s| s.diameter);
            let handles = p.fill.as_ref().and_then(|f| f.gradient.as_ref()).map(|g| (g.start, g.end));
            let shadow = ["ShadowDistance", "ShadowAngle"].map(|k| e.effects[0].get(k).unwrap_or("").to_owned());
            (width, handles, shadow, d.selection_bounds())
        };
        let before = attrs(&make());
        assert_eq!(before.0, Some(8.0));
        for (sx, sy, deg) in [(0.5, 0.5, 0.0), (1.0, 1.0, 90.0)] {
            let mut d = make();
            d.numeric_transform(sx, sy, deg, false, false);
            let after = attrs(&d);
            assert_eq!(after.0, before.0, "stroke width");
            assert_eq!(after.1, before.1, "gradient handles");
            assert_eq!(after.2, before.2, "shadow");
            assert_ne!(after.3, before.3, "the shape itself is transformed");
            // With Scale Attributes they follow.
            let mut d = make();
            d.numeric_transform(sx, sy, deg, true, false);
            let after = attrs(&d);
            assert_ne!((after.1, after.2.clone()), (before.1, before.2.clone()));
        }
    }

    /// Preferences > Scale strokes and effects off: the Scale tool, Rotate and Flip and W and H
    /// keep stroke widths and effect values; gradients still follow the object. Numeric Transform
    /// goes by its own checkbox.
    #[test]
    fn scale_strokes_and_effects_preference() {
        let make = |on: bool| {
            let mut d = DocState::new(Document::new(300, 200, 72.0, Some(Rgba::WHITE)));
            d.scale_strokes_effects = on;
            let opts = ToolOptions {
                fill: Some(Rgba::new(200, 40, 40, 255)),
                stroke: Some(Rgba::new(0, 0, 0, 255)),
                stroke_size: 8,
                ..Default::default()
            };
            d.add_shape((20.0, 20.0, 220.0, 120.0), false, &opts);
            let r = ElementRef::new(0, 0);
            if let Some(e) = d.element_mut(r) {
                if let ElementKind::Path(p) = &mut e.kind
                    && let Some(f) = p.fill.as_mut()
                {
                    f.gradient = Some(firecraft_raster::gradient::Gradient {
                        kind: firecraft_raster::gradient::GradientKind::Linear,
                        colors: vec![(0.0, Rgba::WHITE), (1.0, Rgba::new(0, 0, 0, 255))],
                        opacity: Vec::new(),
                        start: (20.0, 70.0),
                        end: (220.0, 70.0),
                        side: (20.0, 170.0),
                    });
                }
                e.effects.push(firecraft_doc::effects::EffectEntry::from_pairs(&[
                    ("EffectMoaID", "{a7944db8-6ce2-11d1-8c76000502701850}"),
                    ("ShadowDistance", "10"),
                    ("ShadowBlur", "4"),
                    ("ShadowAngle", "315"),
                ]));
            }
            d.selection = vec![r];
            d
        };
        let look = |d: &DocState| {
            let e = d.element(ElementRef::new(0, 0)).cloned().unwrap_or_else(|| panic!("no rectangle"));
            let ElementKind::Path(p) = &e.kind else { panic!("not a path") };
            let g = p.fill.as_ref().and_then(|f| f.gradient.as_ref()).map(|g| (g.start, g.end));
            let shadow = ["ShadowDistance", "ShadowAngle"].map(|k| e.effects[0].get(k).unwrap_or("").to_owned());
            (p.stroke.as_ref().map(|s| s.diameter), shadow, g)
        };
        let half = firecraft_raster::transform::Affine {
            a: 0.5,
            d: 0.5,
            ..firecraft_raster::transform::Affine::IDENTITY
        };
        let text = |a: &str, b: &str| [a.to_owned(), b.to_owned()];
        let gradient = Some(((10.0, 35.0), (110.0, 35.0)));
        for (on, width, shadow) in [(true, 4.0, text("5", "315")), (false, 8.0, text("10", "315"))] {
            let mut d = make(on);
            let originals = d.selected_elements();
            d.transform_from(&originals, &half, "Scale");
            assert_eq!(look(&d), (Some(width), shadow.clone(), gradient));
            // The live preview of a drag shows the same.
            let mut d = make(on);
            d.transform_from_live(&originals, &half, false);
            assert_eq!(look(&d), (Some(width), shadow, gradient));
            let mut d = make(on);
            d.turn(crate::Turn::Rotate90Cw);
            assert_eq!(look(&d).1, text("10", if on { "225" } else { "315" }));
            assert_ne!(look(&d).2, look(&make(on)).2);
            // Numeric Transform with Scale Attributes, whatever the preference.
            let mut d = make(on);
            d.numeric_transform(0.5, 0.5, 0.0, true, false);
            assert_eq!(look(&d).0, Some(4.0));
        }
    }

    /// A symbol stretched unevenly: its bitmap's shadow grows with the instance (√(4 x 1) = 2), so
    /// the room the instance gives its contents goes by the effects as it draws them.
    #[test]
    fn a_stretched_bitmaps_shadow_is_not_cut_off() {
        let mut d = DocState::new(Document::new(600, 400, 72.0, Some(Rgba::WHITE)));
        let image = firecraft_raster::RgbaImage::new(40, 40, Rgba::new(200, 0, 0, 255));
        let mut e = Element::new(ElementKind::Bitmap(firecraft_doc::Bitmap { x: 280, y: 100, image }));
        e.effects.push(firecraft_doc::effects::EffectEntry::from_pairs(&[
            ("EffectIsVisible", "true"),
            ("EffectMoaID", "{a7944db8-6ce2-11d1-8c76000502701850}"),
            ("ShadowDistance", "60"),
            ("ShadowBlur", "0"),
            ("ShadowAngle", "270"),
            ("ShadowColor", "#000000ff"),
            ("ShadowType", "0"),
        ]));
        d.doc.layers[0].elements_mut(0).unwrap_or_else(|| panic!("no frame")).push(e);
        d.selection = vec![ElementRef::new(0, 0)];
        assert!(d.convert_to_symbol("b", SymbolKind::Graphic).is_some());
        d.numeric_transform(4.0, 1.0, 0.0, true, false);
        // The bitmap covers y 100..140; its shadow, now 120 px below, 220..260.
        let picture = d.doc.render(0);
        let dark = |y: i64| picture.get(300, y).is_some_and(|p| p.r < 40 && p.g < 40);
        assert!(dark(225) && dark(255), "{:?} {:?}", picture.get(300, 225), picture.get(300, 255));
        // All of it is inside the region the canvas draws.
        let e = d.element(ElementRef::new(0, 0)).cloned().unwrap_or_else(|| panic!("no instance"));
        let ctx = firecraft_doc::RenderCtx { symbols: &d.doc.symbols, ..firecraft_doc::RenderCtx::EMPTY };
        let (_, y, _, h) = e.visual_bounds(&ctx).unwrap_or_else(|| panic!("no bounds"));
        assert!(y + h >= 260.0, "reaches {}", y + h);
    }

    /// A textured rectangle, 8 px squares of the tile's own values, at (40, 30) 64 x 48.
    fn textured() -> (DocState, firecraft_doc::Texture) {
        let mask = (0..16 * 16).map(|i| if (i % 16 < 8) == (i / 16 < 8) { 0 } else { 255 }).collect();
        let tile = firecraft_doc::Texture::new("Squares", 16, 16, mask).unwrap_or_else(|| panic!("a texture"));
        let mut d = DocState::new(Document::new(400, 300, 72.0, Some(Rgba::WHITE)));
        let opts = ToolOptions { fill: Some(Rgba::new(0, 0, 0, 255)), stroke: None, ..Default::default() };
        d.add_shape((40.0, 30.0, 104.0, 78.0), false, &opts);
        if let Some(ElementKind::Path(p)) = d.element_mut(ElementRef::new(0, 0)).map(|e| &mut e.kind)
            && let Some(f) = p.fill.as_mut()
        {
            f.texture = Some(tile.clone());
            f.texture_amount = 1000;
        }
        d.selection = vec![ElementRef::new(0, 0)];
        (d, tile)
    }

    /// Scale textures: the object looks the same at the new size, its texture in the same place
    /// on it; off, the texture keeps its size, as in Fireworks.
    #[test]
    fn scale_textures_preference() {
        let at = |d: &DocState, x: i64, y: i64| d.doc.render(0).get(x, y).map(|p| p.r);
        let shape = |d: &DocState| match d.element(ElementRef::new(0, 0)).map(|e| &e.kind) {
            Some(ElementKind::Path(p)) => p.clone(),
            _ => panic!("a path"),
        };
        let placed = |d: &DocState| {
            shape(d).fill.and_then(|f| f.texture).is_some_and(|t| t.placement.is_some())
        };
        let (start, _) = textured();
        let before = start.doc.render(0);
        let half = |on: bool| {
            let (mut d, _) = textured();
            d.scale_textures = on;
            let originals = d.selected_elements();
            let m = firecraft_raster::transform::Affine { a: 0.5, d: 0.5, ..firecraft_raster::transform::Affine::IDENTITY };
            d.transform_from(&originals, &m, "Scale");
            d
        };
        // 50% about the canvas corner: pixel (x, y) shows what (2x, 2y) did.
        let on = half(true);
        assert!(placed(&on));
        for (x, y) in (15..39).flat_map(|y| (20..52).map(move |x| (x, y))) {
            assert_eq!(at(&on, x, y), before.get(2 * x, 2 * y).map(|p| p.r), "{x},{y}");
        }
        assert!(!placed(&half(false)));
        // Image Size goes by the preference; its own tile is kept, so going back is exact.
        let (mut d, tile) = textured();
        d.scale_textures = true;
        assert!(d.image_size(150, 113, 72.0, false, firecraft_raster::transform::Resample::Bicubic));
        assert!(placed(&d));
        assert_eq!(shape(&d).fill.and_then(|f| f.texture).map(|t| t.mask), Some(tile.mask.clone()));
        // Numeric Transform goes by its own checkbox, and turns them too: 90° clockwise about the
        // centre (72, 54) takes pixel (x, y) to (125 - y, x - 18).
        let (mut d, _) = textured();
        d.numeric_transform(1.0, 1.0, 90.0, true, true);
        let turned = d.doc.render(0);
        for (x, y) in (32..76).flat_map(|y| (42..102).map(move |x| (x, y))) {
            assert_eq!(turned.get(125 - y, x - 18), before.get(x, y), "{x},{y}");
        }
        // Moving it afterwards takes the texture along; new objects get the texture unscaled.
        d.move_selection(10.0, 5.0, "Move");
        let moved = d.doc.render(0);
        assert_eq!(moved.get(80 + 10, 50 + 5), turned.get(80, 50));
        let mut opts = ToolOptions::default();
        opts.adopt_fill(shape(&d).fill.as_ref());
        assert!(opts.fill_texture.is_some_and(|t| t.placement.is_none() && t.name == "Squares"));
        // A move with the tools isn't a scale.
        let (mut d, _) = textured();
        d.scale_textures = true;
        let originals = d.selected_elements();
        d.transform_from(&originals, &firecraft_raster::transform::Affine::translate(7.0, 3.0), "Move");
        assert!(!placed(&d));
    }

    /// A plain group is hit within 2 pixels of its members, bitmaps included, though a bitmap on
    /// its own is picked only on its pixels (study5.png's groups of sparse bitmaps).
    #[test]
    fn groups_are_hit_near_their_bitmaps_pixels() {
        let dot = |x: i64| {
            let mut image = firecraft_raster::RgbaImage::new(20, 20, Rgba::TRANSPARENT);
            image.set(10, 10, Rgba::BLACK);
            Element::new(ElementKind::Bitmap(firecraft_doc::Bitmap { x, y: 0, image }))
        };
        let mut d = DocState::new(Document::new(100, 50, 72.0, Some(Rgba::WHITE)));
        d.doc.layers[0].elements_mut(0).unwrap_or_else(|| panic!("no frame")).extend([dot(0), dot(40)]);
        assert!(d.hit_test(10.0, 10.0).is_some() && d.hit_test(12.0, 10.0).is_none());
        d.selection = vec![ElementRef::new(0, 0), ElementRef::new(0, 1)];
        d.group();
        for (x, y, hit) in [(10.0, 10.0, true), (12.0, 8.0, true), (52.0, 10.0, true), (13.0, 10.0, false), (30.0, 10.0, false)] {
            assert_eq!(d.hit_test(x, y).is_some(), hit, "{x},{y}");
        }
        // An erasing member takes pixels away: the group goes by its whole picture.
        let mut eraser = dot(0);
        eraser.blend = firecraft_raster::BlendMode::Erase;
        if let Some(ElementKind::Group(members)) = d.element_mut(ElementRef::new(0, 0)).map(|e| &mut e.kind) {
            members.insert(1, eraser);
        }
        assert!(d.hit_test(10.0, 10.0).is_none() && d.hit_test(50.0, 10.0).is_some());
    }

    /// A 9-slice symbol of 240 x 160 (guides 40 and 27 from its middle, at 210, 130) that holds what `put`
    /// adds and selects, `nested` symbols deep, at `scale`.
    fn nine_with(put: &dyn Fn(&mut DocState), nested: usize, scale: (f64, f64), classic: bool) -> DocState {
        let mut d = DocState::new(Document::new(420, 260, 72.0, Some(Rgba::WHITE)));
        let opts = |c| ToolOptions { stroke: None, fill: Some(c), ..Default::default() };
        for (x, y) in [(90.0, 50.0), (324.0, 50.0), (90.0, 204.0), (324.0, 204.0)] {
            d.add_shape((x, y, x + 6.0, y + 6.0), false, &opts(Rgba::new(200, 200, 200, 255)));
        }
        put(&mut d);
        for n in 0..nested {
            d.convert_to_symbol(&format!("In {n}"), SymbolKind::Graphic).expect("a symbol");
        }
        d.selection = (0..d.doc.layers[0].cells[0].len()).map(|i| ElementRef::new(0, i)).collect();
        let id = d.convert_to_symbol("Out", SymbolKind::Graphic).expect("a symbol");
        let sym = Arc::make_mut(&mut d.doc.symbols).iter_mut().find(|s| s.id == id).expect("it");
        sym.nine = Some((-40.0, 40.0, -27.0, 27.0));
        let (r, (a, b)) = (d.selection[0], scale);
        let e = d.element(r).cloned().expect("the instance");
        let m = Affine { a, d: b, e: 210.0 * (1.0 - a), f: 130.0 * (1.0 - b), ..Affine::IDENTITY };
        d.transform_from(&[(r, e)], &m, "Scale");
        d.doc.mx_perspective = classic;
        d
    }

    /// The box of the red pixels, from the middle.
    fn red_box(d: &DocState) -> (i64, i64, i64, i64) {
        let img = d.doc.render(0);
        assert!(d.doc.render_cached(0, &mut firecraft_doc::RenderCache::new()) == img, "as the canvas shows it");
        let red = |x: &i64, y: &i64| img.get(*x, *y).is_some_and(|p| p.r > 200 && p.g < 100);
        let at: Vec<(i64, i64)> = (0..420).flat_map(|x| (0..260).map(move |y| (x, y))).filter(|(x, y)| red(x, y)).collect();
        let ends = |v: Vec<i64>| (v.iter().min().copied().unwrap_or(0), v.iter().max().map_or(0, |m| m + 1));
        let ((x0, x1), (y0, y1)) = (ends(at.iter().map(|p| p.0).collect()), ends(at.iter().map(|p| p.1).collect()));
        (x0 - 210, y0 - 130, x1 - 210, y1 - 130)
    }

    /// A symbol in a 9-slice symbol is stretched as if its objects were in that one, in Classic as measured
    /// in Fireworks CS6 (2026-12-31).
    #[test]
    fn a_symbol_in_a_9_slice_symbol_is_sliced_like_its_objects() {
        let red = || ToolOptions { stroke: None, fill: Some(Rgba::new(255, 0, 0, 255)), ..Default::default() };
        let places = [(-20.0, -10.0, 40.0, 20.0), (-110.0, -70.0, 40.0, 20.0), (20.0, -10.0, 40.0, 20.0), (-90.0, -10.0, 180.0, 20.0)];
        for (x, y, w, h) in places {
            let (x, y) = (x + 210.0, y + 130.0);
            let path = |d: &mut DocState| d.add_shape((x, y, x + w, y + h), false, &red());
            let bitmap = |d: &mut DocState| {
                let image = firecraft_raster::RgbaImage::new(w as u32, h as u32, Rgba::new(255, 0, 0, 255));
                let b = firecraft_doc::Bitmap { x: x as i64, y: y as i64, image };
                d.add_element(Element::new(ElementKind::Bitmap(b)), "Add");
                d.selection = vec![ElementRef::new(0, 4)];
            };
            let turned = |d: &mut DocState| {
                path(d);
                let r = d.selection[0];
                let e = d.element(r).cloned().expect("it");
                let m = Affine { a: 0.88, b: 0.48, c: -0.48, d: 0.88, ..Affine::IDENTITY };
                let (cx, cy) = (x + w / 2.0, y + h / 2.0);
                let m = Affine::translate(cx, cy).then(&m).then(&Affine::translate(-cx, -cy));
                d.transform_from(&[(r, e)], &m, "Turn");
            };
            let things: [&dyn Fn(&mut DocState); 3] = [&path, &bitmap, &turned];
            for (i, put) in things.into_iter().enumerate() {
                for scale in [(1.6, 1.25), (0.75, 0.8), (1.0, 1.4), (1.0, 1.0)] {
                    for classic in [false, true] {
                        let itself = nine_with(put, 0, scale, classic).doc.render(0);
                        // (In Classic only one directly in it.)
                        for deep in 1..=if classic { 1 } else { 2 } {
                            let nested = nine_with(put, deep, scale, classic).doc.render(0);
                            assert!(nested == itself, "thing {i} at {x},{y}, {scale:?}, {deep} deep, classic {classic}");
                        }
                    }
                }
            }
        }
        // As Fireworks CS6 has them.
        let square = |x: f64| move |d: &mut DocState| {
            let y = if x == -110.0 { 60.0 } else { 120.0 };
            d.add_shape((210.0 + x, y, 250.0 + x, y + 20.0), false, &red());
        };
        let at = |x: f64, deep: usize| red_box(&nine_with(&square(x), deep, (1.6, 1.25), true));
        assert_eq!((at(-20.0, 1), at(-110.0, 1)), ((-56, -17, 56, 17), (-182, -90, -142, -70)));
        // Two deep it is scaled as the whole symbol is, in a corner too.
        assert_eq!((at(-20.0, 2).0, at(-20.0, 2).2), (-32, 32));
        assert_eq!((at(-110.0, 2).0, at(-110.0, 2).2), (-176, -112));
    }

    /// Seen through its perspective, one in a 9-slice symbol is stretched as a picture.
    #[test]
    fn a_distorted_symbol_in_a_9_slice_symbol_is_stretched() {
        let put = |d: &mut DocState| {
            let red = ToolOptions { stroke: None, fill: Some(Rgba::new(255, 0, 0, 255)), ..Default::default() };
            d.add_shape((190.0, 120.0, 230.0, 140.0), false, &red);
            d.convert_to_symbol("Far", SymbolKind::Graphic).expect("a symbol");
            let r = d.selection[0];
            let e = d.element(r).cloned().expect("it");
            let m = Affine { g: 0.001, i: 0.79, a: 0.79 + 0.21, e: -44.1, ..Affine::IDENTITY };
            d.transform_from(&[(r, e)], &m, "Distort");
        };
        for classic in [false, true] {
            let (own, wide) = (red_box(&nine_with(&put, 0, (1.0, 1.0), classic)), red_box(&nine_with(&put, 0, (1.6, 1.0), classic)));
            let (w, w2) = (own.2 - own.0, wide.2 - wide.0);
            assert!(w > 10 && w2 as f64 > w as f64 * 1.5, "{classic}: {own:?} {wide:?}");
        }
    }

    /// A symbol in a strong perspective inside another stays on the canvas however big its box gets: it
    /// vanished where that passed 40 million pixels (circles_hi_bs3_rot2_fc.png). Nor does its Symbol
    /// Editor get a canvas that big.
    #[test]
    fn a_symbol_warped_to_its_horizon_shows_inside_another() {
        // Colored in the middle (`margin` around it transparent), a corner close to the horizon.
        let warped = |margin: i64, classic: bool, turn: f64| {
            let mut d = DocState::new(Document::new(300, 300, 72.0, Some(Rgba::WHITE)));
            let mut image = firecraft_raster::RgbaImage::new(600, 600, Rgba::TRANSPARENT);
            for (x, y) in (margin..600 - margin).flat_map(|x| (margin..600 - margin).map(move |y| (x, y))) {
                image.set(x, y, Rgba::new(200, (x / 3) as u8, (y / 3) as u8, 255));
            }
            let b = firecraft_doc::Bitmap { x: -150, y: -150, image };
            d.add_element(Element::new(ElementKind::Bitmap(b)), "Add");
            d.selection = vec![ElementRef::new(0, 0)];
            d.convert_to_symbol("In", SymbolKind::Bitmap).expect("a symbol");
            let r = d.selection[0];
            let e = d.element(r).cloned().expect("it");
            let about = |m: Affine| Affine::translate(150.0, 150.0).then(&m).then(&Affine::translate(-150.0, -150.0));
            let (sin, cos) = turn.sin_cos();
            let m = Affine { a: 0.4, d: 0.3, g: -0.0009, h: -0.0009, i: 0.5415, ..Affine::IDENTITY };
            let m = about(m.then(&Affine { a: cos, b: sin, c: -sin, d: cos, ..Affine::IDENTITY }));
            d.transform_from(&[(r, e)], &m, "Distort");
            let id = d.convert_to_symbol("Out", SymbolKind::Bitmap).expect("a symbol");
            d.doc.mx_perspective = classic;
            (d, id)
        };
        let mut large = 0;
        for margin in [150, 0] {
            for classic in [false, true] {
                for turn in [0.0, 0.4, 0.8, 1.6] {
                    let (d, id) = warped(margin, classic, turn);
                    let plain = d.doc.render(0);
                    let mut cache = firecraft_doc::RenderCache::new();
                    assert!(d.doc.render_cached(0, &mut cache) == plain, "{margin} {classic} {turn}");
                    let colored = plain.pixels().iter().filter(|p| p.g < 230).count();
                    assert!(colored > 2000, "{margin} {classic} {turn}: {colored}");
                    let (_, _, w, h) = d.element(d.selection[0]).and_then(Element::bounds).expect("its box");
                    large += usize::from(w * h > 40e6);
                    // In its editor, what shows is on the canvas.
                    let mut s = Session { docs: vec![d], active: 0, ..Session::default() };
                    s.edit_symbol(0, id);
                    let editor = &s.docs[1];
                    let (w, h) = (f64::from(editor.doc.width), f64::from(editor.doc.height));
                    assert!(w * h < 90e6, "{w}x{h}");
                    let (fx, fy, fw, fh) = editor.view_focus.expect("a view");
                    assert!(fx >= 0.0 && fy >= 0.0 && fx + fw <= w && fy + fh <= h, "{margin} {turn}: the view is on it");
                    if w * h < 8e6 {
                        let shown = editor.doc.render(0).pixels().iter().filter(|p| p.a > 0).count();
                        assert!(shown > 2000, "{margin} {classic} {turn}: {shown} in the editor");
                    }
                }
            }
        }
        assert!(large >= 4, "{large} with a box past the limit");
    }

    /// While an object is turned in a Symbol Editor as a picture (a slow one, or a large zoom), the
    /// document's instances show it where they do when it is done: scaled, sliced, inside a symbol
    /// inside another, and see-through (all of it, too: no corner is cut off).
    #[test]
    fn a_picture_turned_in_a_symbol_editor_shows_in_its_place() {
        let far = Affine { a: 1.1, d: 1.2, e: 20.0, f: 20.0, g: 0.002, i: 1.2, ..Affine::IDENTITY };
        let half = Affine { a: 0.5, d: 0.6, e: 90.0, f: 50.0, ..Affine::IDENTITY };
        let cases = [(false, half), (true, half), (false, far), (true, far)].into_iter().flat_map(|(path, m)| {
            [
                (path, m, false, false, SymbolKind::Graphic),
                (path, m, false, true, SymbolKind::Graphic),
                (path, m, true, false, SymbolKind::Graphic),
                (path, m, false, false, SymbolKind::Bitmap),
                (path, m, true, false, SymbolKind::Bitmap),
            ]
        });
        for (path, place, nine, inside, kind) in cases {
            let mut d = DocState::new(Document::new(300, 300, 72.0, Some(Rgba::WHITE)));
            let opts = ToolOptions { stroke: None, fill: Some(Rgba::new(200, 30, 20, 255)), ..Default::default() };
            d.add_shape((60.0, 100.0, 240.0, 200.0), false, &opts);
            if !path {
                d.convert_to_symbol("In", SymbolKind::Graphic).expect("a symbol");
            }
            let id = d.convert_to_symbol("Out", kind).expect("a symbol");
            d.set_symbol_properties(id, "Out", kind, nine);
            if inside {
                d.convert_to_symbol("Around", SymbolKind::Graphic).expect("a symbol");
            }
            let r = d.selection[0];
            let e = d.element(r).cloned().expect("the instance");
            d.transform_from(&[(r, e)], &place, "Scale");
            d.edit("Opacity", |d| d.doc.layers[0].cells[0][0].opacity = 60.0);
            let mut s = Session { docs: vec![d], active: 0, ..Session::default() };
            s.edit_symbol(0, id);
            let ed = &mut s.docs[1];
            let at = ElementRef::new(0, 0);
            let turned = vec![(at, ed.element(at).cloned().expect("the object in it"))];
            let b = turned[0].1.bounds().expect("its box");
            let (cx, cy) = (b.0 + b.2 / 2.0, b.1 + b.3 / 2.0);
            let (sin, cos) = 1.2f64.sin_cos();
            let m = Affine::translate(cx, cy)
                .then(&Affine { a: cos, b: sin, c: -sin, d: cos, ..Affine::IDENTITY })
                .then(&Affine::translate(-cx, -cy));
            ed.selection = vec![at];
            ed.begin_live_edit("Rotate");
            let baked = ed.pictures(&turned);
            ed.preview_transform(&baked, &m);
            s.sync_symbols();
            let during = s.docs[0].doc.render(0);
            let mut cache = firecraft_doc::RenderCache::new();
            assert!(s.docs[0].doc.render_cached(0, &mut cache) == during, "as the canvas shows it");
            s.docs[1].cancel_live_edit();
            s.docs[1].transform_from(&turned, &m, "Rotate");
            s.sync_symbols();
            let after = s.docs[0].doc.render(0);
            // Inside, 2 pixels from any edge, they are the same.
            let near = |img: &firecraft_raster::RgbaImage, x: i64, y: i64| {
                let all = (x - 2..=x + 2).flat_map(|x| (y - 2..=y + 2).map(move |y| (x, y)));
                let g: Vec<u8> = all.filter_map(|(x, y)| img.get(x, y)).map(|p| p.g).collect();
                (g.iter().copied().min().unwrap_or(0), g.iter().copied().max().unwrap_or(0))
            };
            let mut inside_shape = 0;
            for (x, y) in (2..298).flat_map(|x| (2..298).map(move |y| (x, y))) {
                let ((lo, hi), p) = (near(&after, x, y), during.get(x, y).map_or(0, |p| p.g));
                assert!(p.saturating_add(3) >= lo && p <= hi.saturating_add(3), "{path} {nine} {inside} {kind:?} at {x},{y}: {p} in {lo}..{hi}");
                inside_shape += u32::from(hi < 200);
            }
            assert!(inside_shape > 1500, "{inside_shape}");
        }
    }

    /// A transform's preview pictures come from what the canvas has drawn; they look as objects
    /// drawn afresh do, alone, in a group and before the canvas drew anything.
    #[test]
    fn preview_pictures_are_the_canvas_pixels() {
        let shape = |d: &mut DocState, x: f64, shadow: &str| {
            let opts = ToolOptions { fill: Some(Rgba::new(200, 40, 40, 255)), ..Default::default() };
            d.add_shape((x, 30.0, x + 50.0, 80.0), true, &opts);
            if let Some(e) = d.selection.first().copied().and_then(|r| d.element_mut(r)) {
                e.effects.push(firecraft_doc::effects::EffectEntry::from_pairs(&[
                    ("EffectIsVisible", "true"),
                    ("EffectMoaID", "{a7944db8-6ce2-11d1-8c76000502701850}"),
                    ("ShadowDistance", shadow),
                    ("ShadowBlur", "6"),
                    ("ShadowAngle", "315"),
                    ("ShadowColor", "#000000a5"),
                    ("ShadowType", "0"),
                ]));
            }
        };
        let mut d = DocState::new(Document::new(300, 160, 72.0, Some(Rgba::WHITE)));
        shape(&mut d, 20.0, "9");
        shape(&mut d, 90.0, "7");
        shape(&mut d, 180.0, "5");
        d.selection = vec![ElementRef::new(0, 1), ElementRef::new(0, 2)];
        d.group();
        d.selection = vec![ElementRef::new(0, 0), ElementRef::new(0, 1)];
        let originals = d.selected_elements();
        let m = firecraft_raster::transform::Affine { a: 0.7, b: 0.1, d: 1.2, ..firecraft_raster::transform::Affine::IDENTITY };
        let mut shown = |baked: &[(ElementRef, Element, firecraft_raster::RgbaImage, i64, i64)]| {
            d.begin_live_edit("Transform");
            d.preview_transform(baked, &m);
            let img = d.doc.render(0);
            d.cancel_live_edit();
            img
        };
        let fresh = DocState::new(Document::new(300, 160, 72.0, Some(Rgba::WHITE)));
        let expected = shown(&fresh.bake(&originals));
        assert!(shown(&fresh.pictures(&originals)).pixels() == expected.pixels(), "nothing drawn yet");
        let mut cache = firecraft_doc::RenderCache::new();
        d.doc.render_cached(0, &mut cache);
        assert!(d.known_draw_ms(&originals) > 0.0, "the canvas noted how long they took");
        let kept = d.pictures(&originals);
        // The room effects ask for is left out.
        assert!(kept[0].2.width() < d.bake(&originals)[0].2.width());
        d.begin_live_edit("Transform");
        d.preview_transform(&kept, &m);
        assert!(d.doc.render(0).pixels() == expected.pixels(), "from the canvas's pixels");
    }
}
