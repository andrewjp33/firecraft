//! Parameters: Live Effect settings marked to be changed from the Parameters panel
//! (`firecraft_doc::params`). A document's panel lists its own objects' parameters and those of
//! the symbols its instances show, nested ones included, in one order (the marks' ranks).
//!
//! Copies don't share parameters: Duplicate, Clone, Alt+drag, Paste of what is still in the
//! document, Duplicate Symbol and Paste Attributes leave the copies unmarked, and an effect list
//! given to several objects keeps each object's own marks.

use std::collections::HashSet;
use std::sync::Arc;

use firecraft_doc::params::Mark;
use firecraft_doc::{Document, EffectEntry, Element, ElementKind, Layer};

use crate::{DocState, ElementRef, Session, step, step_mut};

/// Where a parameter is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ParamRef {
    /// `None`: the document's own objects; `Some(id)`: inside symbol `id`.
    pub symbol: Option<u32>,
    /// The layer's cell holding the object (its frame; 0 for a layer shared across frames).
    pub cell: usize,
    /// The object, in that cell (its layer, index and place inside groups).
    pub object: ElementRef,
    /// The effect, in the object's list.
    pub effect: usize,
    /// The setting (`firecraft_doc::params` names them).
    pub setting: String,
}

/// A parameter as the panel shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub at: ParamRef,
    pub mark: Mark,
    /// The effect, as it is now.
    pub entry: EffectEntry,
    /// The object's name (Layers panel), for tooltips.
    pub object_name: String,
}

fn walk_element(e: &Element, r: ElementRef, cell: usize, symbol: Option<u32>, out: &mut Vec<Param>, used: &mut Vec<u32>) {
    for (i, fx) in e.effects.iter().enumerate() {
        for (setting, mark) in fx.marks() {
            out.push(Param {
                at: ParamRef {
                    symbol,
                    cell,
                    object: r,
                    effect: i,
                    setting,
                },
                mark,
                entry: fx.clone(),
                object_name: e.label(),
            });
        }
    }
    match &e.kind {
        ElementKind::Instance { symbol, .. } => used.push(*symbol),
        ElementKind::Group(children) => {
            for (i, c) in children.iter().enumerate() {
                if let Some(cr) = r.child(i) {
                    walk_element(c, cr, cell, symbol, out, used);
                }
            }
        }
        ElementKind::Masked { content, mask, .. } => {
            for (i, c) in content.iter().enumerate() {
                if let Some(cr) = r.child(i) {
                    walk_element(c, cr, cell, symbol, out, used);
                }
            }
            if let Some(mr) = r.mask() {
                walk_element(mask, mr, cell, symbol, out, used);
            }
        }
        _ => {}
    }
}

fn walk_layers(layers: &[Layer], symbol: Option<u32>, out: &mut Vec<Param>, used: &mut Vec<u32>) {
    for (li, l) in layers.iter().enumerate() {
        for (ci, cell) in l.cells.iter().enumerate() {
            for (i, e) in cell.iter().enumerate() {
                walk_element(e, ElementRef::new(li, i), ci, symbol, out, used);
            }
        }
    }
}

/// Every parameter of `doc`: its own, then its symbols' (those its instances show, through
/// nested symbols), in the panel's order.
pub fn parameters(doc: &Document) -> Vec<Param> {
    let mut out = Vec::new();
    let mut used = Vec::new();
    walk_layers(&doc.layers, None, &mut out, &mut used);
    let mut seen = HashSet::new();
    while let Some(id) = used.pop() {
        if !seen.insert(id) {
            continue;
        }
        if let Some(sym) = doc.symbols.iter().find(|s| s.id == id) {
            walk_layers(&sym.layers, Some(id), &mut out, &mut used);
        }
    }
    out.sort_by(|a, b| a.mark.rank.total_cmp(&b.mark.rank));
    out
}

/// The highest rank in `doc` (its objects and every symbol), or 0.
fn max_rank(doc: &Document) -> f64 {
    let mut out = Vec::new();
    let mut used = Vec::new();
    walk_layers(&doc.layers, None, &mut out, &mut used);
    for s in doc.symbols.iter() {
        walk_layers(&s.layers, Some(s.id), &mut out, &mut used);
    }
    out.iter().map(|p| p.mark.rank).fold(0.0, f64::max)
}

/// Every mark id in `doc` (its objects and every symbol).
fn taken_ids(doc: &Document) -> HashSet<u64> {
    let mut out = Vec::new();
    let mut used = Vec::new();
    walk_layers(&doc.layers, None, &mut out, &mut used);
    for s in doc.symbols.iter() {
        walk_layers(&s.layers, Some(s.id), &mut out, &mut used);
    }
    out.iter().map(|p| p.mark.id).collect()
}

/// A new mark id (random; collisions are left to chance, 1 in 2^64).
pub fn new_param_id() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNT: AtomicU64 = AtomicU64::new(0);
    static START: std::sync::OnceLock<instant::Instant> = std::sync::OnceLock::new();
    let start = START.get_or_init(instant::Instant::now);
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(COUNT.fetch_add(1, Ordering::Relaxed));
    h.write_u128(start.elapsed().as_nanos());
    h.write_usize(&COUNT as *const AtomicU64 as usize);
    h.finish()
}

/// Drop every parameter mark of `e` and the objects inside it (a copy's).
pub(crate) fn drop_marks(e: &mut Element) {
    drop_marks_where(e, &|_| true);
}

/// Drop the marks of `e` (and the objects inside it) whose id `drop` picks.
fn drop_marks_where(e: &mut Element, drop: &dyn Fn(u64) -> bool) {
    for fx in &mut e.effects {
        for (setting, m) in fx.marks() {
            if drop(m.id) {
                fx.set_mark(&setting, None);
            }
        }
    }
    match &mut e.kind {
        ElementKind::Group(children) => children.iter_mut().for_each(|c| drop_marks_where(c, drop)),
        ElementKind::Masked { content, mask, .. } => {
            content.iter_mut().for_each(|c| drop_marks_where(c, drop));
            drop_marks_where(mask, drop);
        }
        _ => {}
    }
}

/// Pasting `elements` (and `symbols`) into `doc`: marks whose id `doc` already has belong to
/// the objects that were copied, so the pasted copies lose them; a Cut's objects (gone from
/// `doc`) keep theirs.
pub(crate) fn drop_taken_marks(doc: &Document, elements: &mut [Element], symbols: &mut [firecraft_doc::Symbol]) {
    let taken = taken_ids(doc);
    if taken.is_empty() {
        return;
    }
    let drop = |id: u64| taken.contains(&id);
    elements.iter_mut().for_each(|e| drop_marks_where(e, &drop));
    for s in symbols {
        s.layers
            .iter_mut()
            .flat_map(|l| l.cells.iter_mut().flatten())
            .for_each(|e| drop_marks_where(e, &drop));
    }
}

/// Give object `e` the effects `list` that came from another object (the first selected
/// object's list, pasted attributes): marks from there aren't this object's, and this object's
/// own marks stay on its effect at the same place if that is still the same kind of effect.
pub(crate) fn merge_foreign_marks(e: &Element, list: &[EffectEntry]) -> Vec<EffectEntry> {
    let own_marks = e.effects.iter().any(EffectEntry::has_marks);
    let mut list = list.to_vec();
    for fx in &mut list {
        fx.clear_marks();
    }
    if own_marks {
        for (i, old) in e.effects.iter().enumerate() {
            if let Some(fx) = list.get_mut(i).filter(|fx| fx.moa_id() == old.moa_id()) {
                for (setting, m) in old.marks() {
                    fx.set_mark(&setting, Some(m));
                }
            }
        }
    }
    list
}

fn layers_of(doc: &Document, symbol: Option<u32>) -> Option<&[Layer]> {
    match symbol {
        None => Some(&doc.layers),
        Some(id) => doc.symbols.iter().find(|s| s.id == id).map(|s| s.layers.as_slice()),
    }
}

fn element_in<'a>(layers: &'a [Layer], at: &ParamRef) -> Option<&'a Element> {
    let mut e = layers.get(at.object.layer)?.cells.get(at.cell)?.get(at.object.index)?;
    for &i in at.object.sub.as_slice() {
        e = step(e, i)?;
    }
    Some(e)
}

fn element_in_mut<'a>(layers: &'a mut [Layer], at: &ParamRef) -> Option<&'a mut Element> {
    let mut e = layers
        .get_mut(at.object.layer)?
        .cells
        .get_mut(at.cell)?
        .get_mut(at.object.index)?;
    for &i in at.object.sub.as_slice() {
        e = step_mut(e, i)?;
    }
    Some(e)
}

impl DocState {
    /// This document's Parameters panel: its parameters and its symbols', in order.
    pub fn parameters(&self) -> Vec<Param> {
        parameters(&self.doc)
    }

    /// The effect parameter `at` is in, as it is now.
    pub fn param_entry(&self, at: &ParamRef) -> Option<&EffectEntry> {
        element_in(layers_of(&self.doc, at.symbol)?, at)?.effects.get(at.effect)
    }

    /// Change the effect parameter `at` is in (its value, or its mark) without an undo step:
    /// inside a live edit, or [`DocState::edit`]. A symbol's instances are refreshed.
    pub fn set_param_entry(&mut self, at: &ParamRef, entry: EffectEntry) {
        let layers = match at.symbol {
            None => Some(self.doc.layers.as_mut_slice()),
            Some(id) => Arc::make_mut(&mut self.doc.symbols)
                .iter_mut()
                .find(|s| s.id == id)
                .map(|s| s.layers.as_mut_slice()),
        };
        let Some(e) = layers.and_then(|l| element_in_mut(l, at)) else {
            return;
        };
        if at.effect >= e.effects.len() {
            return;
        }
        let mut list = e.effects.clone();
        if let Some(slot) = list.get_mut(at.effect) {
            *slot = entry;
        }
        crate::assign_effects(e, list);
        if let Some(id) = at.symbol {
            crate::symbols::refresh_instances(&mut self.doc, id);
        }
        self.touch();
    }

    /// Change marks (rename, remove, reorder): one undo step, `label`.
    pub fn set_param_marks(&mut self, changes: &[(ParamRef, Option<Mark>)], label: &str) {
        if !changes.iter().any(|(at, _)| self.param_entry(at).is_some()) {
            return;
        }
        // One after the other: several may be marks of one effect.
        self.edit(label, |s| {
            for (at, m) in changes {
                let Some(mut e) = s.param_entry(at).cloned() else { continue };
                e.set_mark(&at.setting, m.clone());
                s.set_param_entry(at, e);
            }
        });
    }

    /// The effect editor's Shift+click on a setting's label: setting `setting` of effect
    /// `effect` becomes a parameter of every selected object that has that effect there (each
    /// its own, named `name`, ranked from `rank` up), or stops being one if it is one for the
    /// first selected object.
    ///
    /// During a live edit (the effect's popup) with `separate` (an effect that was there
    /// before the popup opened), it is an undo step of its own, before the popup's: cancelling
    /// the popup keeps it. Without `separate` (an effect just added) it is part of the live
    /// edit. With no live edit, one undo step.
    pub fn toggle_param(&mut self, effect: usize, setting: &str, name: &str, rank: f64, separate: bool) {
        let refs = self.effect_refs();
        let Some(first) = self
            .selection
            .first()
            .and_then(|r| self.element(self.effect_ref(*r)))
            .and_then(|e| e.effects.get(effect))
        else {
            return;
        };
        let (moa, on) = (first.moa_id().to_owned(), first.mark(setting).is_none());
        // Each object's new mark (`None`: removed), the same in the popup's document and the
        // one from before it.
        let mut plan: Vec<(ElementRef, Option<Mark>)> = Vec::new();
        let mut rank = rank;
        for r in &refs {
            let Some(fx) = self
                .element(*r)
                .and_then(|e| e.effects.get(effect))
                .filter(|fx| fx.moa_id() == moa)
            else {
                continue;
            };
            match (on, fx.mark(setting).is_some()) {
                (true, false) => {
                    plan.push((
                        *r,
                        Some(Mark {
                            id: new_param_id(),
                            rank,
                            name: name.to_owned(),
                        }),
                    ));
                    rank += 1.0;
                }
                (false, true) => plan.push((*r, None)),
                _ => {}
            }
        }
        let apply = |s: &mut DocState| {
            for (r, m) in &plan {
                if let Some(fx) = s.element_mut(*r).and_then(|e| e.effects.get_mut(effect)) {
                    fx.set_mark(setting, m.clone());
                }
            }
        };
        let label = if on { "Add Parameter" } else { "Remove Parameter" };
        match self.live_edit.take() {
            None => self.edit(label, apply),
            Some(mut live) => {
                if separate {
                    // Its own step, from the document as the popup found it; the popup's
                    // step then starts from the document with the change.
                    self.history.push(label, &live.before, live.selected.clone());
                    std::mem::swap(&mut self.doc, &mut live.before);
                    apply(self);
                    std::mem::swap(&mut self.doc, &mut live.before);
                    live.dirty = true;
                }
                self.live_edit = Some(live);
                apply(self);
                self.touch();
            }
        }
    }

    /// The first selected object's effects as they were when the live edit under way began
    /// (what its popup compares with to tell whether anything changed).
    pub fn effects_before_live_edit(&self) -> Option<Vec<EffectEntry>> {
        let live = self.live_edit.as_ref()?;
        let r = self.effect_ref(*self.selection.first()?);
        let mut e = live.before.layers.get(r.layer)?.elements(self.frame()).get(r.index)?;
        for &i in r.sub.as_slice() {
            e = step(e, i)?;
        }
        Some(e.effects.clone())
    }

    /// Show parameter `at` (of this document's own objects): its frame, its object selected.
    /// False if it isn't there.
    pub fn reveal_param(&mut self, at: &ParamRef) -> bool {
        if at.symbol.is_some() || self.param_entry(at).is_none() {
            return false;
        }
        self.commit_live_edit();
        let layer = self.doc.layers.get(at.object.layer);
        if layer.is_some_and(|l| !l.shared) && at.cell < self.doc.frames.len() {
            self.doc.current_frame = at.cell;
        }
        self.doc.current_layer = at.object.layer;
        self.pixels = None;
        self.bitmap_edit = None;
        self.selection = vec![at.object];
        self.revision = self.revision.wrapping_add(1);
        true
    }
}

impl Session {
    /// Where parameter `at` of document `doc` (index) is edited: the document holding it (a
    /// symbol open in the Symbol Editor holds its own content; other symbols belong to the real
    /// document, also for a Symbol Editor's panel) and where it is there.
    pub fn param_home(&self, doc: usize, at: &ParamRef) -> Option<(usize, ParamRef)> {
        let from = self.docs.get(doc)?;
        let Some(id) = at.symbol else {
            return Some((doc, at.clone()));
        };
        let real = match from.symbol_link {
            Some(l) => self.docs.iter().position(|d| d.id == l.parent)?,
            None => doc,
        };
        let real_id = self.docs.get(real)?.id;
        if let Some(editor) = self
            .docs
            .iter()
            .position(|d| d.symbol_link.is_some_and(|l| l.parent == real_id && l.symbol == id))
        {
            // The Symbol Editor's layers are the symbol's (a Web Layer added on top).
            return Some((
                editor,
                ParamRef {
                    symbol: None,
                    ..at.clone()
                },
            ));
        }
        Some((real, at.clone()))
    }

    /// The rank for a new parameter of document `doc` (index): after every other in it, its
    /// real document and their symbols.
    pub fn next_param_rank(&self, doc: usize) -> f64 {
        let Some(d) = self.docs.get(doc) else { return 1.0 };
        let mut top = max_rank(&d.doc);
        if let Some(real) = d.symbol_link.and_then(|l| self.docs.iter().find(|x| x.id == l.parent)) {
            top = top.max(max_rank(&real.doc));
        }
        (top + 1.0).floor()
    }
}

/// New ranks for moving item `moving` of a panel's list (in order) to just before position `to`
/// (`list.len()`: the end): (item, rank) for the items whose rank changes. The moved item goes
/// half-way between its new neighbours; when they are too close for that (equal ranks), the
/// whole list is renumbered 1, 2, 3...
pub fn reorder_ranks(list: &[Param], moving: usize, to: usize) -> Vec<(usize, f64)> {
    if moving >= list.len() || to > list.len() || to == moving || to == moving + 1 {
        return Vec::new();
    }
    let before = to.checked_sub(1).and_then(|i| list.get(i)).map(|p| p.mark.rank);
    let after = list.get(to).map(|p| p.mark.rank);
    let mid = match (before, after) {
        (Some(a), Some(b)) => (a + b) / 2.0,
        (Some(a), None) => a + 1.0,
        (None, Some(b)) => b - 1.0,
        (None, None) => 1.0,
    };
    if before.is_none_or(|a| a < mid) && after.is_none_or(|b| mid < b) {
        return vec![(moving, mid)];
    }
    let mut order: Vec<usize> = (0..list.len()).filter(|&i| i != moving).collect();
    let at = if to > moving { to - 1 } else { to };
    order.insert(at.min(order.len()), moving);
    order
        .into_iter()
        .enumerate()
        .filter_map(|(k, i)| {
            let rank = (k + 1) as f64;
            (list.get(i)?.mark.rank != rank).then_some((i, rank))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_doc::{Bitmap, SymbolKind};
    use firecraft_raster::{Rgba, RgbaImage};

    const BLUR: &str = "{d04ef8c0-71b3-11d1-8c8200a024cdc039}";
    const RADIUS: &str = "gaussian_blur_radius";

    fn blur() -> EffectEntry {
        EffectEntry::from_pairs(&[("EffectIsVisible", "true"), ("EffectMoaID", BLUR), (RADIUS, "4")])
    }

    /// `n` bitmaps, each with a Gaussian Blur.
    fn doc(n: usize) -> DocState {
        let mut d = DocState::new(Document::new(100, 100, 72.0, Some(Rgba::WHITE)));
        for i in 0..n {
            let mut e = Element::new(ElementKind::Bitmap(Bitmap {
                x: 10 * i as i64,
                y: 5,
                image: RgbaImage::new(4, 3, Rgba::new(200, 0, 0, 255)),
            }));
            e.name = Some(format!("e{i}"));
            e.effects = vec![blur()];
            d.add_element(e, "Add");
        }
        d.selection.clear();
        d
    }

    fn sel(d: &mut DocState, idx: &[usize]) {
        d.selection = idx.iter().map(|&i| ElementRef::new(0, i)).collect();
    }

    fn names(d: &DocState) -> Vec<String> {
        d.parameters().iter().map(|p| p.mark.name.clone()).collect()
    }

    #[test]
    fn shift_click_marks_each_selected_object() {
        let mut d = doc(2);
        sel(&mut d, &[0, 1]);
        d.toggle_param(0, RADIUS, "Radius", 1.0, false);
        let ps = d.parameters();
        assert_eq!(ps.len(), 2);
        assert_ne!(ps[0].mark.id, ps[1].mark.id);
        assert_eq!(d.history.next_undo(), Some("Add Parameter"));
        // Again: off for all.
        d.toggle_param(0, RADIUS, "Radius", 3.0, false);
        assert!(d.parameters().is_empty());
        d.undo();
        assert_eq!(d.parameters().len(), 2);
    }

    #[test]
    fn copies_do_not_share_parameters() {
        let mut d = doc(1);
        sel(&mut d, &[0]);
        d.toggle_param(0, RADIUS, "Radius", 1.0, false);
        d.duplicate(true);
        assert_eq!(d.parameters().len(), 1);
        // Copy and paste: the copy has none; Cut and paste: the object keeps its own.
        sel(&mut d, &[0]);
        let clip = d.copy().expect("copied");
        d.paste(&clip);
        assert_eq!(d.parameters().len(), 1);
        sel(&mut d, &[0]);
        let clip = d.cut().expect("cut");
        assert!(d.parameters().is_empty());
        d.paste(&clip);
        assert_eq!(names(&d), ["Radius"]);
        // Alt+drag copies.
        let at = d.parameters()[0].at.object;
        d.selection = vec![at];
        d.begin_drag(true);
        d.move_selection_live(5.0, 0.0);
        d.commit_live_edit();
        assert_eq!(d.parameters().len(), 1);
    }

    #[test]
    fn one_list_for_several_objects_keeps_each_ones_marks() {
        let mut d = doc(2);
        sel(&mut d, &[1]);
        d.toggle_param(0, RADIUS, "Second", 1.0, false);
        // The inspector edits the first object's list and gives it to both.
        sel(&mut d, &[0, 1]);
        let mut list = d.selected_effects().expect("effects");
        list[0].set(RADIUS, "9");
        d.set_effects(list, "Edit Effect");
        let ps = d.parameters();
        assert_eq!(ps.len(), 1);
        assert_eq!(ps[0].at.object, ElementRef::new(0, 1));
        assert_eq!(ps[0].entry.get(RADIUS), Some("9"));
        // From the first (marked) object: the second doesn't take its mark.
        sel(&mut d, &[1, 0]);
        let list = d.selected_effects().expect("effects");
        d.set_effects(list, "Edit Effect");
        assert_eq!(d.parameters().len(), 1);
    }

    #[test]
    fn symbols_parameters_show_in_the_document() {
        let mut d = doc(2);
        sel(&mut d, &[1]);
        d.toggle_param(0, RADIUS, "Inner", 2.0, false);
        sel(&mut d, &[0]);
        d.toggle_param(0, RADIUS, "Outer", 1.0, false);
        sel(&mut d, &[1]);
        let id = d.convert_to_symbol("Sym", SymbolKind::Graphic).expect("symbol");
        let ps = d.parameters();
        assert_eq!(names(&d), ["Outer", "Inner"]);
        let inner = ps.iter().find(|p| p.mark.name == "Inner").expect("inner");
        assert_eq!(inner.at.symbol, Some(id));
        // Changed from the document's panel: the symbol changes.
        let mut e = inner.entry.clone();
        e.set(RADIUS, "12");
        let at = inner.at.clone();
        d.edit("Edit Parameter", |s| s.set_param_entry(&at, e));
        assert_eq!(d.param_entry(&at).and_then(|e| e.get(RADIUS)), Some("12"));
        d.undo();
        assert_eq!(d.param_entry(&at).and_then(|e| e.get(RADIUS)), Some("4"));
        // A duplicated symbol has none.
        d.duplicate_symbol(id);
        assert_eq!(max_rank(&d.doc), 2.0);
        assert_eq!(taken_ids(&d.doc).len(), 2);
    }

    #[test]
    fn rename_reorder_remove() {
        let mut d = doc(3);
        for (i, r) in [1.0, 2.0, 3.0].into_iter().enumerate() {
            sel(&mut d, &[i]);
            d.toggle_param(0, RADIUS, &format!("p{i}"), r, false);
        }
        let ps = d.parameters();
        let moves = reorder_ranks(&ps, 2, 0);
        assert_eq!(moves, [(2, 0.0)]);
        let changes: Vec<_> = moves
            .iter()
            .map(|&(i, rank)| (ps[i].at.clone(), Some(Mark { rank, ..ps[i].mark.clone() })))
            .collect();
        d.set_param_marks(&changes, "Move Parameter");
        assert_eq!(names(&d), ["p2", "p0", "p1"]);
        let ps = d.parameters();
        let renamed = Mark { name: "Glow".into(), ..ps[1].mark.clone() };
        d.set_param_marks(&[(ps[1].at.clone(), Some(renamed))], "Rename Parameter");
        d.set_param_marks(&[(ps[0].at.clone(), None)], "Remove Parameter");
        assert_eq!(names(&d), ["Glow", "p1"]);
        d.undo();
        d.undo();
        assert_eq!(names(&d), ["p2", "p0", "p1"]);
    }

    #[test]
    fn equal_ranks_are_renumbered() {
        let mut d = doc(3);
        sel(&mut d, &[0, 1, 2]);
        d.toggle_param(0, RADIUS, "p", 1.0, false);
        let mut ps = d.parameters();
        for p in &mut ps {
            p.mark.rank = 5.0;
        }
        // Last to between the first two.
        assert_eq!(reorder_ranks(&ps, 2, 1), [(0, 1.0), (2, 2.0), (1, 3.0)]);
        assert!(reorder_ranks(&ps, 1, 1).is_empty());
        assert!(reorder_ranks(&ps, 1, 2).is_empty());
    }

    #[test]
    fn reveal_selects_the_object() {
        let mut d = doc(2);
        sel(&mut d, &[1]);
        d.toggle_param(0, RADIUS, "p", 1.0, false);
        d.selection.clear();
        let at = d.parameters()[0].at.clone();
        assert!(d.reveal_param(&at));
        assert_eq!(d.selection, [ElementRef::new(0, 1)]);
    }

    /// Marking in an existing effect's popup is a step of its own: Cancel keeps it, and undo
    /// takes the popup's changes and the parameter back one at a time.
    #[test]
    fn marking_in_a_popup_survives_cancel() {
        let mut d = doc(1);
        sel(&mut d, &[0]);
        d.begin_live_edit("Edit Effect");
        let mut list = d.selected_effects().expect("effects");
        list[0].set(RADIUS, "9");
        d.set_effects_live(list);
        d.toggle_param(0, RADIUS, "Radius", 1.0, true);
        assert_eq!(d.effects_before_live_edit().map(|l| l[0].has_marks()), Some(true));
        d.cancel_live_edit();
        let ps = d.parameters();
        assert_eq!(ps.len(), 1);
        assert_eq!(ps[0].entry.get(RADIUS), Some("4"));
        assert_eq!(d.history.next_undo(), Some("Add Parameter"));
        // Removed in a popup closed with OK: two steps, the removal first.
        d.begin_live_edit("Edit Effect");
        let mut list = d.selected_effects().expect("effects");
        list[0].set(RADIUS, "9");
        d.set_effects_live(list);
        d.toggle_param(0, RADIUS, "Radius", 2.0, true);
        d.commit_live_edit();
        assert!(d.parameters().is_empty());
        let radius = |d: &DocState| d.selected_effects().and_then(|l| l[0].get(RADIUS).map(str::to_owned));
        assert_eq!(radius(&d).as_deref(), Some("9"));
        d.undo();
        assert!(d.parameters().is_empty());
        assert_eq!(radius(&d).as_deref(), Some("4"));
        d.undo();
        assert_eq!(d.parameters().len(), 1);
        d.undo();
        assert!(d.parameters().is_empty());
        // A new effect's popup: part of it (Cancel takes it away with the effect).
        d.begin_live_edit("Add Effect");
        d.toggle_param(0, RADIUS, "Radius", 1.0, false);
        d.cancel_live_edit();
        assert!(d.parameters().is_empty());
    }
}
