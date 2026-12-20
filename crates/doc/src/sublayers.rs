//! Fireworks CS's sublayers: layers inside a layer, among its objects. FireCraft shows a layer's
//! objects as one list, as Fireworks MX would; each remembers the sublayer it is in
//! ([`Element::sublayer`](crate::Element)), and saving nests them again.

use std::sync::atomic::{AtomicU32, Ordering};

use firecraft_fwpng::Node;

use crate::{Element, Layer};

/// One sublayer, in one frame of its layer.
#[derive(Clone, Debug, PartialEq)]
pub struct Sublayer {
    pub id: u32,
    /// The sublayer it is in; `None`: directly in the layer.
    pub parent: Option<u32>,
    /// The frame it is in (0 in a layer shared across frames).
    pub frame: usize,
    /// How many of the objects in its parent were below it when read: an empty sublayer's place.
    pub below: usize,
    /// Its node as read (`LSLv`), without its objects, which go into cell `cell`.
    pub node: Node,
    pub cell: usize,
    pub hidden: bool,
    pub locked: bool,
}

/// A layer's sublayers, from top to bottom, each before the ones inside it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sublayers {
    /// What the layer's own objects (in no sublayer) have as their `sublayer`.
    pub own: u32,
    /// The layer was locked when read: Fireworks CS then locks the sublayers with it.
    pub locked: bool,
    pub list: Vec<Sublayer>,
}

/// A new id for [`Sublayer::id`] or [`Sublayers::own`]. Unique in the program, so an object
/// pasted into another layer or document never counts as in a sublayer there.
pub fn new_sublayer_id() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Sublayers {
    pub fn get(&self, id: u32) -> Option<&Sublayer> {
        self.list.iter().find(|s| s.id == id)
    }

    /// The sublayers `e` is in, outermost first (empty: the layer's own object). `None` if this
    /// layer doesn't know: an object made, pasted or moved here since the file was read.
    pub fn path(&self, e: &Element) -> Option<Vec<u32>> {
        let mut id = e.sublayer?;
        let mut path = Vec::new();
        while id != self.own {
            let s = self.get(id)?;
            path.push(id);
            // (Parents come first in the list, so this ends; the length is a safeguard.)
            if path.len() > self.list.len() {
                return None;
            }
            id = s.parent.unwrap_or(self.own);
        }
        path.reverse();
        Some(path)
    }
}

/// Objects an edit put in place of others (grouped, converted, flattened, masked...) are in the
/// sublayer of what they replace; `before` has the layers before the edit.
pub fn inherit_sublayers(layers: &mut [Layer], before: &[Layer]) {
    for layer in layers {
        let Some(subs) = &layer.sublayers else { continue };
        let Some(was) = before.iter().find(|l| l.sublayers.as_ref().is_some_and(|s| s.own == subs.own)) else { continue };
        for (now, was) in layer.cells.iter_mut().zip(&was.cells) {
            if now.iter().all(|e| e.sublayer.is_some()) {
                continue;
            }
            // What differs between the two lists, going by the sublayers alone.
            let same = |a: &Element, b: &Element| a.sublayer == b.sublayer;
            let start = now.iter().zip(was).take_while(|(a, b)| same(a, b)).count();
            let left = now.len().min(was.len()) - start;
            let end = now.iter().rev().zip(was.iter().rev()).take(left).take_while(|(a, b)| same(a, b)).count();
            // A group or flattened bitmap takes the top one's place.
            let Some(top) = was.get(start..was.len() - end).and_then(|r| r.iter().rev().find_map(|e| e.sublayer)) else {
                continue;
            };
            let changed = now.len() - end;
            for e in now.get_mut(start..changed).unwrap_or_default() {
                e.sublayer.get_or_insert(top);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ElementKind;

    fn cell(ids: &[Option<u32>]) -> Vec<Element> {
        let el = |id: &Option<u32>| Element { sublayer: *id, ..Element::new(ElementKind::Group(Vec::new())) };
        ids.iter().map(el).collect()
    }

    /// The ids after an edit that turned `was` into `now` (1: the layer's own, 2 and 3 sublayers).
    fn after(was: &[Option<u32>], now: &[Option<u32>]) -> Vec<Option<u32>> {
        let subs = Sublayers { own: 1, locked: false, list: Vec::new() };
        let layer = |ids| Layer { sublayers: Some(subs.clone()), cells: vec![cell(ids)], ..Layer::new("L") };
        let mut layers = [layer(now)];
        inherit_sublayers(&mut layers, &[layer(was)]);
        layers[0].cells[0].iter().map(|e| e.sublayer).collect()
    }

    #[test]
    fn a_replacement_is_in_the_sublayer_of_what_it_replaces() {
        let (own, a, b, new) = (Some(1), Some(2), Some(3), None);
        assert_eq!(after(&[own, a, own], &[own, new, own]), [own, a, own], "converted");
        assert_eq!(after(&[own, a, a, own], &[own, new, own]), [own, a, own], "grouped");
        assert_eq!(after(&[a, own, b], &[own, new]), [own, b], "grouped across sublayers: the top one's");
        assert_eq!(after(&[own, a], &[own, a, new]), [own, a, new], "a new object");
        assert_eq!(after(&[own, a], &[own]), [own]);
        assert_eq!(after(&[], &[new]), [new]);
    }
}
