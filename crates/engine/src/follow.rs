//! Undo and redo: the objects selected stay selected, wherever the step puts them.

use std::collections::{HashMap, HashSet};

use firecraft_doc::{Document, Element, ElementKind};

use crate::ElementRef;

/// The objects of a document's current frame, with those inside groups and masks: where each is,
/// and its identity.
pub(crate) struct Places(Vec<(ElementRef, u32)>);

impl Places {
    pub(crate) fn of(doc: &Document) -> Self {
        fn add(e: &Element, r: ElementRef, out: &mut Vec<(ElementRef, u32)>) {
            out.push((r, e.id.number()));
            let inside = |list: &[Element], out: &mut Vec<(ElementRef, u32)>| {
                for (i, e) in list.iter().enumerate() {
                    if let Some(r) = r.child(i) {
                        add(e, r, out);
                    }
                }
            };
            match &e.kind {
                ElementKind::Group(list) => inside(list, out),
                ElementKind::Masked { content, mask, .. } => {
                    inside(content, out);
                    if let Some(r) = r.mask() {
                        add(mask, r, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for (li, layer) in doc.layers.iter().enumerate() {
            for (i, e) in layer.elements(doc.current_frame).iter().enumerate() {
                add(e, ElementRef::new(li, i), &mut out);
            }
        }
        Self(out)
    }

    /// Where the objects `selected` here are in `now`. An object now in a group that wasn't there
    /// before: the group; a group that is gone: what was in it.
    pub(crate) fn follow(&self, selected: &[ElementRef], now: &Self) -> Vec<ElementRef> {
        let was_at: HashMap<ElementRef, u32> = self.0.iter().copied().collect();
        let was: HashSet<u32> = self.0.iter().map(|(_, id)| *id).collect();
        let now_at: HashMap<ElementRef, u32> = now.0.iter().copied().collect();
        let place: HashMap<u32, ElementRef> = now.0.iter().rev().map(|(r, id)| (*id, *r)).collect();
        let new_there = |r: ElementRef| now_at.get(&r).is_some_and(|id| !was.contains(id));
        let find = |r: ElementRef| {
            let id = was_at.get(&r)?;
            let mut at = if now_at.get(&r) == Some(id) { r } else { *place.get(id)? };
            while let Some(p) = at.parent().filter(|p| new_there(*p)) {
                at = p;
            }
            Some(at)
        };
        let mut out: Vec<ElementRef> = Vec::new();
        for &r in selected {
            let mut found: Vec<ElementRef> = find(r).into_iter().collect();
            if found.is_empty() {
                let inside: Vec<ElementRef> = self.0.iter().filter(|(p, _)| p.is_within(r)).filter_map(|(p, _)| find(*p)).collect();
                found = inside.iter().copied().filter(|p| !inside.iter().any(|q| p.is_within(*q))).collect();
            }
            // What the step replaced it with (a converted object, say) is where it was.
            if found.is_empty() && new_there(r) {
                found.push(r);
            }
            for r in found {
                if !out.contains(&r) {
                    out.push(r);
                }
            }
        }
        out
    }
}
