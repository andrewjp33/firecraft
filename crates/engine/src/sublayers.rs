//! Sublayers (docs/behavior/layers.md#sublayers): the current one, and what the Layers panel
//! does with them.

use std::collections::HashSet;

use firecraft_doc::{Branch, Element, Item, Layer, Place, Sublayer};

use crate::{Arrange, DocState, ElementRef};

/// Something in the Layers panel to drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dragged {
    /// The selected objects.
    Selection,
    /// A sublayer of a layer, with everything in it.
    Sublayer(usize, u32),
    /// A whole layer, to become a sublayer.
    Layer(usize),
}

/// Where Duplicate Layer puts the copies, as Fireworks names it ("before" is above in the list):
/// among the layers, or for a sublayer among what it is in holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyPlace {
    Top,
    Before,
    After,
    Bottom,
}

impl CopyPlace {
    /// The copies' position in a list of `len`, the original being at `at` (bottom first).
    fn index(self, at: usize, len: usize) -> usize {
        match self {
            Self::Top => len,
            Self::Before => at + 1,
            Self::After => at,
            Self::Bottom => 0,
        }
    }
}

/// The next free name for a copy of `name`: "Two 1", "Two 2"..., and after "Layer 1" "Layer 2".
fn copy_name(name: &str, taken: &mut HashSet<String>) -> String {
    let numbered = name.rsplit_once(' ').and_then(|(stem, n)| Some((stem, n.parse::<u32>().ok()?)));
    let (stem, last) = numbered.unwrap_or((name, 0));
    let free = (1..).map(|k| format!("{stem} {}", u64::from(last) + k)).find(|n| !taken.contains(n));
    let free = free.unwrap_or_else(|| name.to_owned());
    taken.insert(free.clone());
    free
}

/// `b` as a copy: new ids and names, no parameters.
fn copied(b: Branch, taken: &mut HashSet<String>) -> Branch {
    fn rename(b: &mut Branch, taken: &mut HashSet<String>) {
        if let Branch::Sublayer(s, inside) = b {
            s.name = copy_name(&s.name, taken);
            inside.iter_mut().for_each(|b| rename(b, taken));
        }
    }
    let mut b = b.renewed();
    rename(&mut b, taken);
    b.objects_mut(&mut crate::params::drop_marks);
    b
}

/// A place among what a layer (`sublayer` None) or a sublayer holds: above the first `at` of its
/// objects and sublayers, counted from the bottom ([`Layer::tree`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub layer: usize,
    pub sublayer: Option<u32>,
    pub at: usize,
}

/// What sublayer `id` (None: the layer itself) holds.
pub fn items_in(tree: &[Item], id: Option<u32>) -> Option<&[Item]> {
    let Some(id) = id else { return Some(tree) };
    tree.iter().find_map(|i| match i {
        Item::Sublayer(s, inside) if *s == id => Some(inside.as_slice()),
        Item::Sublayer(_, inside) => items_in(inside, Some(id)),
        Item::Object(_) => None,
    })
}

/// Where in `tree` the item for which `is` holds is: the sublayer it is in and its position.
pub fn find_item(tree: &[Item], is: &dyn Fn(&Item) -> bool) -> Option<(Option<u32>, usize)> {
    if let Some(i) = tree.iter().position(is) {
        return Some((None, i));
    }
    tree.iter().find_map(|i| match i {
        Item::Sublayer(id, inside) => find_item(inside, is).map(|(s, i)| (s.or(Some(*id)), i)),
        Item::Object(_) => None,
    })
}

fn objects_in(items: &[Item]) -> usize {
    items.iter().map(|i| match i {
        Item::Object(_) => 1,
        Item::Sublayer(_, inside) => objects_in(inside),
    }).sum()
}

/// What sublayer `id` (None: the layer itself) holds.
fn branches_in(tree: &mut Vec<Branch>, id: Option<u32>) -> Option<&mut Vec<Branch>> {
    let Some(id) = id else { return Some(tree) };
    for b in tree {
        if let Branch::Sublayer(s, inside) = b {
            if s.id == id {
                return Some(inside);
            }
            if let Some(found) = branches_in(inside, Some(id)) {
                return Some(found);
            }
        }
    }
    None
}

/// The list sublayer `id` is in.
fn list_with(tree: &mut Vec<Branch>, id: u32) -> Option<&mut Vec<Branch>> {
    if tree.iter().any(|b| matches!(b, Branch::Sublayer(s, _) if s.id == id)) {
        return Some(tree);
    }
    tree.iter_mut().find_map(|b| match b {
        Branch::Sublayer(_, inside) => list_with(inside, id),
        Branch::Object(_) => None,
    })
}

/// Take what `is` picks out of `tree` (bottom first). `spot`: a sublayer and position in it, moved
/// down for what is taken from below it.
fn extract(tree: &mut Vec<Branch>, inside: Option<u32>, is: &dyn Fn(&Branch) -> bool, spot: &mut (Option<u32>, usize), out: &mut Vec<Branch>) {
    let was = spot.1;
    for (i, mut b) in std::mem::take(tree).into_iter().enumerate() {
        if is(&b) {
            if spot.0 == inside && i < was {
                spot.1 -= 1;
            }
            out.push(b);
            continue;
        }
        if let Branch::Sublayer(s, list) = &mut b {
            extract(list, Some(s.id), is, spot, out);
        }
        tree.push(b);
    }
}

fn uid(b: &Branch) -> Option<u32> {
    match b {
        Branch::Object(e) => e.place.map(|p| p.uid),
        Branch::Sublayer(..) => None,
    }
}

/// Move the marked items of a list as Modify > Arrange does.
pub(crate) fn arrange_list<T>(items: &mut [(T, bool)], how: Arrange) {
    match how {
        // Stable sorts keep the selected objects' own order.
        Arrange::BringToFront => items.sort_by_key(|(_, sel)| *sel),
        Arrange::SendToBack => items.sort_by_key(|(_, sel)| !*sel),
        Arrange::BringForward => {
            for i in (0..items.len().saturating_sub(1)).rev() {
                let sel = |k: usize| items.get(k).is_some_and(|x| x.1);
                if sel(i) && !sel(i + 1) {
                    items.swap(i, i + 1);
                }
            }
        }
        Arrange::SendBackward => {
            for i in 1..items.len() {
                let sel = |k: usize| items.get(k).is_some_and(|x| x.1);
                if sel(i) && !sel(i - 1) {
                    items.swap(i, i - 1);
                }
            }
        }
    }
}

fn arrange_branches(tree: Vec<Branch>, picked: &HashSet<u32>, how: Arrange) -> Vec<Branch> {
    let mut items: Vec<(Branch, bool)> = tree
        .into_iter()
        .map(|b| match b {
            Branch::Sublayer(s, inside) => (Branch::Sublayer(s, arrange_branches(inside, picked, how)), false),
            b => {
                let sel = uid(&b).is_some_and(|u| picked.contains(&u));
                (b, sel)
            }
        })
        .collect();
    arrange_list(&mut items, how);
    items.into_iter().map(|(b, _)| b).collect()
}

impl DocState {
    /// The current sublayer, if one is current rather than the layer itself.
    pub fn current_sublayer(&self) -> Option<u32> {
        let id = self.doc.current_sublayer?;
        let layer = self.doc.layers.get(self.doc.current_layer)?;
        let frame = if layer.shared { 0 } else { self.frame() };
        // One of another frame isn't in the panel: it has this one's objects nowhere to go.
        layer.sublayer(id).filter(|s| s.frame == frame).map(|s| s.id)
    }

    /// Make the layer and sublayer object `r` is in current.
    pub fn make_current(&mut self, r: ElementRef) {
        let f = self.frame();
        let layer = self.doc.layers.get(r.layer);
        let new = |l: &Layer| l.sublayers.is_some() && l.elements(f).get(r.index).is_some_and(|e| e.place.is_none());
        self.make_current_after = layer.is_some_and(new).then_some(r);
        self.doc.current_sublayer = layer.and_then(|l| l.sublayer_of(l.elements(f).get(r.index)?));
        self.doc.current_layer = r.layer;
    }

    /// Layers panel: make sublayer `id` of layer `i` current, as
    /// [`set_current_layer`](Self::set_current_layer).
    pub fn set_current_sublayer(&mut self, i: usize, id: u32) {
        if self.doc.layers.get(i).and_then(|l| l.sublayer(id)).is_some() {
            self.set_current(i, Some(id));
        }
    }

    pub(crate) fn set_current(&mut self, i: usize, sublayer: Option<u32>) {
        let set = |s: &mut Self| {
            s.doc.current_layer = i;
            s.doc.current_sublayer = sublayer;
        };
        if self.pixels.is_some() {
            self.select_step("Layer Change", |s| {
                s.pixels = None;
                set(s);
            });
        } else {
            set(self);
        }
    }

    /// Put new objects on top of layer `layer`, or of the current sublayer if it is that layer's
    /// (if that is locked, of what it is in, as in Fireworks CS6); the layer stays current. They
    /// are returned bottom first.
    pub(crate) fn push_new(&mut self, layer: usize, elements: Vec<Element>) -> Vec<ElementRef> {
        let f = self.frame();
        let mut id = self.current_sublayer().filter(|_| layer == self.doc.current_layer);
        if self.doc.current_layer != layer {
            self.doc.current_layer = layer;
            self.doc.current_sublayer = None;
        }
        let Some(l) = self.doc.layers.get_mut(layer) else { return Vec::new() };
        while let Some(s) = id.and_then(|i| l.sublayer(i)) {
            if !l.sublayers.as_ref().is_some_and(|all| all.state(s.id).1) {
                break;
            }
            id = s.parent;
        }
        let at = match id {
            Some(id) => top_of(&l.tree(f), id).unwrap_or(0),
            None => l.elements(f).len(),
        };
        let own = l.sublayers.as_ref().map(|s| s.own);
        let place = id.or(own);
        let n = elements.len();
        let Some(cell) = l.elements_mut(f) else { return Vec::new() };
        let at = at.min(cell.len());
        cell.splice(at..at, elements.into_iter().map(|e| Element { place: place.map(Place::new), ..e }));
        l.fold();
        (at..at + n).map(|i| ElementRef::new(layer, i)).collect()
    }

    /// The next free "Layer n".
    pub(crate) fn new_layer_name(&self) -> String {
        let taken = |name: &str| {
            let subs = |l: &Layer| l.sublayers.as_ref().is_some_and(|s| s.list.iter().any(|s| s.name == name));
            self.doc.layers.iter().any(|l| l.name == name || subs(l))
        };
        let first = self.doc.layers.iter().filter(|l| l.is_ordinary()).count() + 1;
        let name = |n| firecraft_doc::names::local_numbered("Layer {n}", n);
        (first..).map(name).find(|n| !taken(n)).unwrap_or_default()
    }

    /// Whether New Sublayer can make one: not on the Web Layer or the Painting layer.
    pub fn can_add_sublayer(&self) -> bool {
        self.doc.layers.get(self.doc.current_layer).is_some_and(Layer::is_ordinary)
    }

    /// New Sublayer: an empty one at the top of the current layer or sublayer, current itself.
    pub fn new_sublayer(&mut self) {
        if !self.can_add_sublayer() {
            return;
        }
        let (parent, f, i) = (self.current_sublayer(), self.frame(), self.doc.current_layer);
        let new = Sublayer::new(self.new_layer_name());
        self.edit("New Sublayer", |s| {
            let id = new.id;
            s.change_tree(i, f, |tree| {
                if let Some(list) = branches_in(tree, parent) {
                    list.push(Branch::Sublayer(Box::new(new), Vec::new()));
                }
            });
            // Its row shows.
            if let Some(l) = s.doc.layers.get_mut(i) {
                l.disclosed = true;
                if let Some(p) = parent.and_then(|p| l.sublayer_mut(p)) {
                    p.disclosed = true;
                }
            }
            s.doc.current_sublayer = Some(id);
        });
    }

    /// Change layer `i`'s objects and sublayers in frame `f`; selected objects stay selected
    /// where they went.
    fn change_tree(&mut self, i: usize, f: usize, change: impl FnOnce(&mut Vec<Branch>)) {
        let Some(l) = self.doc.layers.get_mut(i) else { return };
        let mut tree = l.take_tree(f);
        let mut was = Vec::new();
        tree.iter().for_each(|b| uids(b, &mut was));
        change(&mut tree);
        let now = l.put_tree(f, tree);
        let map = |r: ElementRef| {
            if r.layer != i {
                return Some(r);
            }
            let u = was.get(r.index)?;
            now.iter().position(|n| n == u).map(|index| ElementRef { index, ..r })
        };
        self.remap(map);
    }

    /// Point the selection at where `map` says the objects are now.
    pub(crate) fn remap(&mut self, map: impl Fn(ElementRef) -> Option<ElementRef>) {
        self.selection = self.selection.iter().filter_map(|r| map(*r)).collect();
        self.bitmap_edit = self.bitmap_edit.and_then(&map);
        if let Some(p) = &mut self.pixels {
            p.target = p.target.and_then(&map);
        }
    }

    /// Delete sublayer `id` of layer `i` with everything in it; what it was in becomes current.
    pub fn delete_sublayer(&mut self, i: usize, id: u32) {
        let Some(parent) = self.doc.layers.get(i).and_then(|l| l.sublayer(id)).map(|s| s.parent) else { return };
        let f = self.frame();
        self.edit("Delete Layer", |s| {
            s.change_tree(i, f, |tree| {
                let mut gone = Vec::new();
                extract(tree, None, &|b| matches!(b, Branch::Sublayer(s, _) if s.id == id), &mut (None, 0), &mut gone);
            });
            s.selection.clear();
            s.pixels = None;
            s.doc.current_layer = i;
            s.doc.current_sublayer = parent;
        });
    }

    /// Delete Layer: the current sublayer, or else the current layer.
    pub fn delete_current_layer(&mut self) {
        let i = self.doc.current_layer;
        match self.current_sublayer() {
            Some(id) => self.delete_sublayer(i, id),
            None => self.delete_layer(i),
        }
    }

    /// The Layers panel's Delete Selection button (measured in Fireworks MX and CS6,
    /// docs/behavior/layers.md#delete-selection): the selected objects, whole ones even with
    /// pixels selected; with none, the current sublayer or layer. The only layer stays, emptied,
    /// as in Fireworks MX. (A selected mask and the Web Layer are the caller's to ask about.)
    pub fn delete_selection_or_layer(&mut self) {
        let mut refs = self.selection.clone();
        if refs.is_empty() {
            refs.extend(self.pixels.as_ref().and_then(|p| p.target));
        }
        refs.retain(|r| !r.is_mask());
        if !refs.is_empty() {
            self.edit("Delete", |s| {
                s.remove_objects(refs);
                s.selection.clear();
                s.pixels = None;
            });
            return;
        }
        // A selected mask, or a marquee on the empty canvas: not a layer.
        if !self.selection.is_empty() || self.pixels.is_some() {
            return;
        }
        let i = self.doc.current_layer;
        if self.can_delete_painting_layer(i) {
            self.delete_layer(i);
            return;
        }
        let Some(l) = self.doc.layers.get(i).filter(|l| l.is_ordinary()) else { return };
        let only = self.doc.layers.iter().filter(|l| l.is_ordinary()).count() == 1;
        if !only || self.current_sublayer().is_some() {
            self.delete_current_layer();
        } else if l.sublayers.is_some() || l.cells.iter().any(|c| !c.is_empty()) {
            self.edit("Delete Layer", |s| {
                if let Some(l) = s.doc.layers.get_mut(i) {
                    l.cells.iter_mut().for_each(Vec::clear);
                    l.sublayers = None;
                }
                s.doc.current_sublayer = None;
            });
        }
    }

    pub fn rename_sublayer(&mut self, i: usize, id: u32, name: &str) {
        let name = name.trim();
        if name.is_empty() || self.doc.layers.get(i).and_then(|l| l.sublayer(id)).is_none_or(|s| s.name == name) {
            return;
        }
        self.edit("Rename Layer", |s| {
            if let Some(sub) = s.doc.layers.get_mut(i).and_then(|l| l.sublayer_mut(id)) {
                sub.name = name.to_owned();
            }
        });
    }

    /// Show/hide sublayer `id` of layer `i` (no undo step, as a layer's eye). What it holds keeps
    /// its own eyes; hiding deselects it.
    pub fn toggle_sublayer_visible(&mut self, i: usize, id: u32) {
        self.set_sublayer(i, id, |s| s.visible = !s.visible);
    }

    /// Lock/unlock sublayer `id` of layer `i` (no undo step, as a layer's lock).
    pub fn toggle_sublayer_locked(&mut self, i: usize, id: u32) {
        self.set_sublayer(i, id, |s| s.locked = !s.locked);
    }

    fn set_sublayer(&mut self, i: usize, id: u32, set: impl FnOnce(&mut Sublayer)) {
        let f = self.frame();
        let Some(l) = self.doc.layers.get_mut(i) else { return };
        let Some(s) = l.sublayer_mut(id) else { return };
        set(s);
        l.fold();
        let (hidden, locked) = l.sublayers.as_ref().map_or((false, false), |s| s.state(id));
        if hidden || locked {
            let inside = |r: &ElementRef| {
                r.layer == i
                    && l.elements(f).get(r.index).and_then(|e| l.sublayers.as_ref()?.path(e)).is_some_and(|p| p.contains(&id))
            };
            self.selection.retain(|r| !inside(r));
        }
        self.revision = self.revision.wrapping_add(1);
    }

    /// Show the sublayers object `r` is in, if hidden.
    pub(crate) fn show_sublayers_of(&mut self, r: ElementRef) {
        let f = self.frame();
        let Some(l) = self.doc.layers.get_mut(r.layer) else { return };
        let path = l.elements(f).get(r.index).and_then(|e| l.sublayers.as_ref()?.path(e));
        for id in path.unwrap_or_default() {
            if let Some(s) = l.sublayer_mut(id) {
                s.visible = true;
            }
        }
        l.fold();
    }

    /// Whether `what` can be dropped into `to`: not on a locked or the Web Layer, nor a sublayer
    /// into itself.
    pub fn can_move_to(&self, what: Dragged, to: Spot) -> bool {
        let Some(l) = self.doc.layers.get(to.layer) else { return false };
        let chain = match (to.sublayer, &l.sublayers) {
            (None, _) => Vec::new(),
            (Some(id), Some(s)) if s.get(id).is_some() && !s.state(id).1 => s.chain(id).unwrap_or_default(),
            _ => return false,
        };
        !l.locked
            && match what {
                Dragged::Selection => self.selection_fits_layer(to.layer),
                Dragged::Sublayer(_, id) => l.is_ordinary() && !chain.contains(&id),
                Dragged::Layer(i) => {
                    // A layer shared across frames has one place for what the other has in each.
                    let frames = |from: &Layer| from.shared || from.cells.iter().filter(|c| !c.is_empty()).count() <= 1;
                    let fits = |from: &Layer| from.is_ordinary() && (!l.shared || frames(from));
                    l.is_ordinary() && i != to.layer && self.doc.layers.get(i).is_some_and(fits)
                }
            }
    }

    /// Layers panel: move the selected objects or a sublayer to `to` (as the layers are now).
    /// Selected objects stay selected.
    pub fn move_to(&mut self, what: Dragged, to: Spot) {
        if !self.can_move_to(what, to) || self.pixels.is_some() {
            return;
        }
        if let Dragged::Layer(i) = what {
            return self.layer_to_sublayer(i, to);
        }
        let f = self.frame();
        let refs = match what {
            Dragged::Selection => self.stacking_selection(),
            Dragged::Sublayer(..) | Dragged::Layer(_) => Vec::new(),
        };
        if refs.is_empty() && what == Dragged::Selection {
            return;
        }
        // Out of a group or mask: the list it leaves changes too.
        if refs.iter().any(ElementRef::is_nested) {
            let Some(l) = self.doc.layers.get(to.layer) else { return };
            let tree = l.tree(f);
            let Some(list) = items_in(&tree, to.sublayer) else { return };
            let start = to.sublayer.map_or(0, |id| start_of(&tree, id, 0).unwrap_or(0));
            let at = start + objects_in(list.get(..to.at).unwrap_or(list));
            let place = to.sublayer.or(l.sublayers.as_ref().map(|s| s.own));
            self.move_selection_at(to.layer, None, at, place);
            return;
        }
        let from: Vec<usize> = match what {
            Dragged::Selection => refs.iter().map(|r| r.layer).collect(),
            Dragged::Sublayer(i, _) | Dragged::Layer(i) => vec![i],
        };
        let mut layers: Vec<usize> = from.iter().copied().chain([to.layer]).collect();
        layers.sort_unstable();
        layers.dedup();
        // Worked out first: dropping something where it is changes nothing.
        let mut changed = self.doc.layers.clone();
        let mut trees = Vec::new();
        for &i in &layers {
            let Some(l) = changed.get_mut(i) else { return };
            let tree = l.take_tree(f);
            let mut all = Vec::new();
            tree.iter().for_each(|b| uids(b, &mut all));
            trees.push((i, tree, all));
        }
        let selected = |sel: &[ElementRef]| -> Vec<u32> {
            let uid = |r: &ElementRef| trees.iter().find(|(i, ..)| *i == r.layer)?.2.get(r.index).copied();
            sel.iter().filter_map(uid).collect()
        };
        // (A moved sublayer's objects stay selected too.)
        let kept = selected(&self.selection);
        let picked: HashSet<u32> = selected(&refs).into_iter().collect();
        let is = |b: &Branch| match (what, b) {
            (Dragged::Sublayer(_, id), Branch::Sublayer(s, _)) => s.id == id,
            (Dragged::Selection, Branch::Object(_)) => uid(b).is_some_and(|u| picked.contains(&u)),
            _ => false,
        };
        let mut spot = (to.sublayer, to.at);
        let mut moved = Vec::new();
        for (i, tree, _) in &mut trees {
            let mut elsewhere = (None, 0);
            extract(tree, None, &is, if *i == to.layer { &mut spot } else { &mut elsewhere }, &mut moved);
        }
        let mut now: Vec<(usize, Vec<u32>)> = Vec::new();
        let mut same_order = true;
        for (i, mut tree, before) in trees {
            if i == to.layer {
                let Some(list) = branches_in(&mut tree, spot.0) else { return };
                let at = spot.1.min(list.len());
                list.splice(at..at, std::mem::take(&mut moved));
            }
            if let Some(l) = changed.get_mut(i) {
                let after = l.put_tree(f, tree);
                same_order &= after == before;
                now.push((i, after));
            }
        }
        // (A tree says where objects are, by number, not which: hence the order too.)
        let same = |i: &usize| {
            let (Some(a), Some(b)) = (self.doc.layers.get(*i), changed.get(*i)) else { return true };
            a.tree(f) == b.tree(f)
        };
        if same_order && layers.iter().all(same) && from.iter().all(|i| *i == to.layer) {
            return;
        }
        let label = match what {
            Dragged::Sublayer(..) | Dragged::Layer(_) => "Move Layer",
            Dragged::Selection if from.iter().any(|i| *i != to.layer) => "Move to Layer",
            Dragged::Selection => "Reorder",
        };
        self.edit(label, |s| {
            s.doc.layers = changed;
            let find = |u: &u32| {
                now.iter().find_map(|(i, all)| Some(ElementRef::new(*i, all.iter().position(|a| a == u)?)))
            };
            s.selection = kept.iter().filter_map(find).collect();
            s.bitmap_edit = None;
            s.doc.current_layer = to.layer;
            s.doc.current_sublayer = match what {
                Dragged::Selection | Dragged::Layer(_) => to.sublayer,
                Dragged::Sublayer(_, id) => Some(id),
            };
        });
    }

    /// Layer `from` becomes a sublayer at `to`. A sublayer is in one frame, so each frame the
    /// layer has objects in gets its own (one shared across frames: every frame); the other
    /// frames' go to the top of the layer, or to its bottom if that is where `to` is.
    fn layer_to_sublayer(&mut self, from: usize, to: Spot) {
        let f = self.frame();
        let mut layers = self.doc.layers.clone();
        let mut source = layers.remove(from);
        let dest = if from < to.layer { to.layer - 1 } else { to.layer };
        let Some(target) = layers.get_mut(dest) else { return };
        let frames = if target.shared { 1 } else { self.doc.frames.len().max(1) };
        let here = if target.shared { 0 } else { f };
        // (Into a shared layer: the one frame with objects, whichever it is.)
        let only = source.cells.iter().position(|c| !c.is_empty()).unwrap_or(0);
        let (mut current, mut was, mut moved, mut now) = (None, Vec::new(), Vec::new(), Vec::new());
        let shared = source.shared.then(|| source.take_tree(0));
        for k in 0..frames {
            let inside = match &shared {
                Some(all) if k == here => all.clone(),
                Some(all) => all.iter().cloned().map(Branch::renewed).map(|mut b| {
                    b.objects_mut(&mut crate::params::drop_marks);
                    b
                }).collect(),
                None => source.take_tree(if target.shared { only } else { k }),
            };
            if inside.is_empty() && k != here {
                continue;
            }
            let new = Sublayer {
                visible: source.visible_in(k),
                locked: source.locked,
                disclosed: source.disclosed,
                ..Sublayer::new(source.name.clone())
            };
            let mut tree = target.take_tree(k);
            if k == here {
                current = Some(new.id);
                tree.iter().for_each(|b| uids(b, &mut was));
                inside.iter().for_each(|b| uids(b, &mut moved));
            }
            let spot = (k == here).then_some(to.sublayer).flatten();
            let Some(list) = branches_in(&mut tree, spot) else { return };
            let at = if k == here { to.at.min(list.len()) } else if to.at == 0 { 0 } else { list.len() };
            list.insert(at, Branch::Sublayer(Box::new(new), inside));
            let placed = target.put_tree(k, tree);
            if k == here {
                now = placed;
            }
        }
        self.edit("Move Layer", |s| {
            s.doc.layers = layers;
            s.remap(|r| {
                let list = match r.layer {
                    i if i == from => &moved,
                    i if i == to.layer => &was,
                    i => return Some(ElementRef { layer: if i > from { i - 1 } else { i }, ..r }),
                };
                let u = list.get(r.index)?;
                now.iter().position(|n| n == u).map(|index| ElementRef { layer: dest, index, ..r })
            });
            s.doc.current_layer = dest;
            s.doc.current_sublayer = current;
        });
    }

    /// Sublayer `id` of layer `i` becomes a layer at `slot` (above the first `slot` layers, under
    /// the Web Layer), with its objects in the frame it was in, as in Fireworks CS6.
    pub fn sublayer_to_layer(&mut self, i: usize, id: u32, slot: usize) {
        if self.pixels.is_some() || self.doc.layers.get(i).is_none_or(|l| l.locked || l.sublayer(id).is_none()) {
            return;
        }
        let f = self.frame();
        let mut layers = self.doc.layers.clone();
        let Some(source) = layers.get_mut(i) else { return };
        let (mut was, mut gone) = (Vec::new(), Vec::new());
        let mut tree = source.take_tree(f);
        tree.iter().for_each(|b| uids(b, &mut was));
        extract(&mut tree, None, &|b| matches!(b, Branch::Sublayer(s, _) if s.id == id), &mut (None, 0), &mut gone);
        let left = source.put_tree(f, tree);
        let shared = source.shared;
        let Some(Branch::Sublayer(s, inside)) = gone.pop() else { return };
        let mut new = Layer::new(s.name);
        (new.visible, new.locked, new.disclosed, new.shared) = (s.visible, s.locked, s.disclosed, shared);
        new.cells = vec![Vec::new(); if shared { 1 } else { self.doc.frames.len().max(1) }];
        let out = new.put_tree(f, inside);
        let web = layers.iter().position(|l| !l.is_ordinary()).unwrap_or(layers.len());
        let slot = slot.min(web);
        layers.insert(slot, new);
        self.edit("Move Layer", |s| {
            s.doc.layers = layers;
            let shifted = |l: usize| if l >= slot { l + 1 } else { l };
            s.remap(|r| {
                if r.layer != i {
                    return Some(ElementRef { layer: shifted(r.layer), ..r });
                }
                let u = was.get(r.index)?;
                let find = |list: &[u32], layer| list.iter().position(|n| n == u).map(|index| ElementRef { layer, index, ..r });
                find(&out, slot).or_else(|| find(&left, shifted(i)))
            });
            s.doc.current_layer = slot;
            s.doc.current_sublayer = None;
        });
    }

    /// Whether Duplicate Layer can copy what is current: not the Web Layer or the Painting layer.
    pub fn can_duplicate_layer(&self) -> bool {
        self.can_add_sublayer()
    }

    /// Duplicate Layer: `copies` copies of the current layer, or of the current sublayer, with
    /// everything in them. The first becomes current, and the copies of selected objects are
    /// selected (measured in Fireworks MX and CS6, docs/behavior/layers.md#duplicate-layer).
    pub fn duplicate_layer(&mut self, copies: usize, place: CopyPlace) {
        if !self.can_duplicate_layer() || copies == 0 {
            return;
        }
        let (i, f) = (self.doc.current_layer, self.frame());
        let names = |l: &Layer| {
            let subs = l.sublayers.iter().flat_map(|s| &s.list).map(|s| s.name.clone());
            std::iter::once(l.name.clone()).chain(subs).collect::<Vec<_>>()
        };
        let mut taken: HashSet<String> = self.doc.layers.iter().flat_map(names).collect();
        let picked: Vec<ElementRef> = self.selection.iter().filter(|r| r.layer == i).copied().collect();
        if let Some(id) = self.current_sublayer() {
            self.edit("Duplicate Layer", |s| {
                let (mut first, mut pairs) = (None, Vec::new());
                let mut was = Vec::new();
                s.change_tree(i, f, |tree| {
                    tree.iter().for_each(|b| uids(b, &mut was));
                    let Some(list) = list_with(tree, id) else { return };
                    let is = |b: &Branch| matches!(b, Branch::Sublayer(s, _) if s.id == id);
                    let Some(at) = list.iter().position(is) else { return };
                    let Some(original) = list.get(at).cloned() else { return };
                    let to = place.index(at, list.len());
                    let mut old = Vec::new();
                    uids(&original, &mut old);
                    for k in 0..copies {
                        let copy = copied(original.clone(), &mut taken);
                        let mut new = Vec::new();
                        uids(&copy, &mut new);
                        pairs.extend(old.iter().copied().zip(new));
                        if let (Branch::Sublayer(s, _), None) = (&copy, first) {
                            first = Some(s.id);
                        }
                        list.insert(to + k, copy);
                    }
                });
                let Some(l) = s.doc.layers.get(i) else { return };
                let now = |u: u32| l.elements(f).iter().position(|e| e.place.is_some_and(|p| p.uid == u));
                let mut selection = Vec::new();
                for r in &picked {
                    let Some(u) = was.get(r.index) else { continue };
                    let copies = pairs.iter().filter(|(old, _)| old == u).filter_map(|(_, new)| now(*new));
                    selection.extend(copies.map(|index| ElementRef { index, ..*r }));
                }
                s.selection = selection;
                s.pixels = None;
                s.doc.current_sublayer = first;
            });
            return;
        }
        let Some(original) = self.doc.layers.get(i) else { return };
        let copy = |taken: &mut HashSet<String>| {
            let mut l = original.clone();
            l.name = copy_name(&l.name, taken);
            // (All frames out first: the copy's objects and sublayers are its own.)
            let trees: Vec<Vec<Branch>> = (0..l.cells.len()).map(|k| l.take_tree(k)).collect();
            l.sublayers = None;
            // Of one shared between pages: the page's own.
            if let Some(n) = &mut l.raw {
                n.children.retain(|c| !c.is("UID"));
            }
            for (k, tree) in trees.into_iter().enumerate() {
                l.put_tree(k, tree.into_iter().map(|b| copied(b, taken)).collect());
            }
            l
        };
        let new: Vec<Layer> = (0..copies).map(|_| copy(&mut taken)).collect();
        let web = self.doc.layers.iter().position(|l| !l.is_ordinary()).unwrap_or(self.doc.layers.len());
        let to = place.index(i, web);
        self.edit("Duplicate Layer", |s| {
            s.doc.layers.splice(to..to, new);
            s.selection = (to..to + copies).flat_map(|layer| picked.iter().map(move |r| ElementRef { layer, ..*r })).collect();
            s.pixels = None;
            s.bitmap_edit = None;
            s.doc.current_layer = to;
            s.doc.current_sublayer = None;
        });
    }

    /// Modify > Arrange in a layer with sublayers: objects move within their sublayer, past the
    /// objects and sublayers beside them.
    pub(crate) fn arrange_in_tree(&mut self, layer: usize, how: Arrange) {
        let f = self.frame();
        let picked: Vec<usize> = self.selection.iter().filter(|r| r.layer == layer && !r.is_nested()).map(|r| r.index).collect();
        self.change_tree(layer, f, |tree| {
            let mut all = Vec::new();
            tree.iter().for_each(|b| uids(b, &mut all));
            let picked: HashSet<u32> = picked.iter().filter_map(|i| all.get(*i).copied()).collect();
            *tree = arrange_branches(std::mem::take(tree), &picked, how);
        });
    }
}

/// The objects of `b`, bottom first.
fn uids(b: &Branch, out: &mut Vec<u32>) {
    match b {
        Branch::Object(e) => out.extend(e.place.map(|p| p.uid)),
        Branch::Sublayer(_, inside) => inside.iter().for_each(|b| uids(b, out)),
    }
}

/// How many objects of the layer are below sublayer `id`.
fn start_of(tree: &[Item], id: u32, mut below: usize) -> Option<usize> {
    for i in tree {
        if let Item::Sublayer(s, inside) = i {
            if *s == id {
                return Some(below);
            }
            if let Some(found) = start_of(inside, id, below) {
                return Some(found);
            }
        }
        below += objects_in(std::slice::from_ref(i));
    }
    None
}

/// How many objects of the layer there are up to the top of sublayer `id`.
fn top_of(tree: &[Item], id: u32) -> Option<usize> {
    Some(start_of(tree, id, 0)? + objects_in(items_in(tree, Some(id))?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_doc::{Bitmap, Document, ElementKind};
    use firecraft_raster::{Rgba, RgbaImage};

    fn object(name: &str) -> Element {
        let image = RgbaImage::new(4, 4, Rgba::WHITE);
        Element { name: Some(name.into()), ..Element::new(ElementKind::Bitmap(Bitmap { x: 0, y: 0, image })) }
    }

    /// "Layer 1" with `1 A(2 3 B(4)) 5`, bottom first, nothing selected, the layer current.
    fn sample() -> DocState {
        let mut d = DocState::new(Document::new(50, 50, 72.0, None));
        let obj = |n: &str| Branch::Object(Box::new(object(n)));
        let sub = |n: &str, inside| Branch::Sublayer(Box::new(Sublayer::new(n)), inside);
        let tree = vec![obj("1"), sub("A", vec![obj("2"), obj("3"), sub("B", vec![obj("4")])]), obj("5")];
        d.doc.layers[0].put_tree(0, tree);
        d
    }

    fn id(d: &DocState, name: &str) -> u32 {
        let mut all = d.doc.layers.iter().filter_map(|l| l.sublayers.as_ref()).flat_map(|s| &s.list);
        all.find(|s| s.name == name).expect("a sublayer").id
    }

    fn at(d: &DocState, name: &str) -> ElementRef {
        let named = |e: &Element| e.name.as_deref() == Some(name);
        let find = |(li, l): (usize, &Layer)| Some(ElementRef::new(li, l.elements(d.frame()).iter().position(named)?));
        d.doc.layers.iter().enumerate().find_map(find).expect("the object")
    }

    /// Every layer but the Web Layer, bottom first; `-` hidden, `!` locked, `*` selected.
    fn show(d: &DocState) -> String {
        fn items(d: &DocState, li: usize, list: &[Item]) -> String {
            let l = &d.doc.layers[li];
            let one = |i: &Item| match i {
                Item::Object(i) => {
                    let e = &l.elements(d.frame())[*i];
                    let on = |b: bool, s: &'static str| if b { s } else { "" };
                    let sel = d.selection.contains(&ElementRef::new(li, *i));
                    [on(!e.visible, "-"), on(e.locked, "!"), on(sel, "*"), e.name.as_deref().unwrap_or("new")].concat()
                }
                Item::Sublayer(id, inside) => format!("{}({})", l.sublayer(*id).expect("listed").name, items(d, li, inside)),
            };
            list.iter().map(one).collect::<Vec<_>>().join(" ")
        }
        let layers = d.doc.layers.iter().enumerate().filter(|(_, l)| !l.web);
        layers.map(|(li, l)| items(d, li, &l.tree(d.frame()))).collect::<Vec<_>>().join(" | ")
    }

    fn spot(layer: usize, sublayer: Option<u32>, at: usize) -> Spot {
        Spot { layer, sublayer, at }
    }

    #[test]
    fn new_sublayers_hold_what_is_made_next() {
        // As Fireworks CS6: named like layers, on top of what is current, then current.
        let mut d = DocState::new(Document::new(50, 50, 72.0, None));
        d.add_element(object("a"), "Add");
        d.new_sublayer();
        d.add_element(object("b"), "Add");
        d.new_sublayer();
        d.add_element(object("c"), "Add");
        assert_eq!(show(&d), "a Layer 2(b Layer 3(*c))");
        // Picking an object makes where it is current; a new layer is a layer.
        d.make_current(at(&d, "b"));
        d.add_element(object("d"), "Add");
        assert_eq!(show(&d), "a Layer 2(b Layer 3(c) *d)");
        d.set_current_layer(0);
        d.add_element(object("e"), "Add");
        assert_eq!(show(&d), "a Layer 2(b Layer 3(c) d) *e");
        d.set_current_sublayer(0, id(&d, "Layer 3"));
        d.new_layer();
        assert_eq!((d.doc.layers[1].name.as_str(), d.current_sublayer()), ("Layer 4", None));
        while d.history.can_undo() {
            d.undo();
        }
        assert_eq!(show(&d), "");
        assert!(d.doc.layers[0].sublayers.is_none());
    }

    #[test]
    fn objects_dragged_within_their_layer_move() {
        let mut d = DocState::new(Document::new(50, 50, 72.0, None));
        for n in ["a", "b", "c"] {
            d.add_element(object(n), "Add");
        }
        // The bottom one in between the two above, and to the top.
        d.selection = vec![at(&d, "a")];
        d.move_to(Dragged::Selection, spot(0, None, 2));
        assert_eq!(show(&d), "b *a c");
        d.move_to(Dragged::Selection, spot(0, None, 3));
        assert_eq!(show(&d), "b c *a");
        // Down again; dropped where it is, nothing happens (no history step).
        d.move_to(Dragged::Selection, spot(0, None, 0));
        assert_eq!(show(&d), "*a b c");
        let steps = d.history.labels().count();
        d.move_to(Dragged::Selection, spot(0, None, 0));
        d.move_to(Dragged::Selection, spot(0, None, 1));
        assert_eq!((show(&d).as_str(), d.history.labels().count()), ("*a b c", steps));
        // Undo and redo: it stays selected, wherever it goes; so does another one picked since.
        d.undo();
        assert_eq!(show(&d), "b c *a");
        d.undo();
        assert_eq!(show(&d), "b *a c");
        d.selection = vec![at(&d, "c")];
        d.undo();
        assert_eq!(show(&d), "a b *c");
        d.redo();
        d.redo();
        assert_eq!(show(&d), "b *c a");
        // The same inside a sublayer.
        let mut d = sample();
        let a = id(&d, "A");
        d.selection = vec![at(&d, "2")];
        d.move_to(Dragged::Selection, spot(0, Some(a), 2));
        assert_eq!(show(&d), "1 A(3 *2 B(4)) 5");
    }

    #[test]
    fn undo_and_redo_keep_the_same_objects_selected() {
        let mut d = DocState::new(Document::new(50, 50, 72.0, None));
        for n in ["a", "b", "c"] {
            d.add_element(object(n), "Add");
        }
        // One below deleted, another picked, then undone: that one, not its neighbor.
        d.selection = vec![at(&d, "a")];
        d.delete();
        assert_eq!(show(&d), "b c");
        d.selection = vec![at(&d, "b")];
        d.undo();
        assert_eq!(show(&d), "a *b c");
        d.redo();
        assert_eq!(show(&d), "*b c");
        d.undo();
        // To another layer and back.
        d.new_layer();
        d.selection = vec![at(&d, "a")];
        d.move_to(Dragged::Selection, spot(1, None, 0));
        assert_eq!(show(&d), "b c | *a");
        d.undo();
        assert_eq!(show(&d), "*a b c | ");
        // Grouped: the group, and without it what was in it.
        d.selection = vec![at(&d, "a"), at(&d, "c")];
        d.group();
        assert_eq!(show(&d), "b *new | ");
        d.undo();
        assert_eq!(show(&d), "*a b *c | ");
        d.redo();
        assert_eq!(show(&d), "b *new | ");
        d.ungroup();
        assert_eq!(show(&d), "b *a *c | ");
        d.undo();
        assert_eq!(show(&d), "b *new | ");
        d.undo();
        // A copy undone is gone; its original's neighbor isn't selected in its place.
        d.selection = vec![at(&d, "a")];
        d.duplicate(false);
        assert_eq!(d.selection, [ElementRef::new(0, 1)]);
        d.undo();
        assert_eq!(show(&d), "a b c | ");
        // The copy moved below its original, then back.
        d.selection = vec![at(&d, "a")];
        d.duplicate(false);
        d.move_to(Dragged::Selection, spot(0, None, 0));
        assert_eq!(d.selection, [ElementRef::new(0, 0)]);
        d.undo();
        assert_eq!(d.selection, [ElementRef::new(0, 1)]);
    }

    #[test]
    fn a_locked_sublayer_takes_no_new_objects() {
        // Fireworks CS6 puts them in what it is in.
        let mut d = sample();
        let (a, b) = (id(&d, "A"), id(&d, "B"));
        d.set_current_sublayer(0, b);
        d.toggle_sublayer_locked(0, b);
        d.add_element(object("x"), "Add");
        assert_eq!(show(&d), "1 A(2 3 B(!4) *x) 5");
        d.toggle_sublayer_locked(0, a);
        assert!(d.selection.is_empty(), "locked away");
        d.set_current_sublayer(0, b);
        d.add_element(object("y"), "Add");
        assert_eq!(show(&d), "1 A(!2 !3 B(!4) !x) 5 *y");
        assert!(!d.can_move_to(Dragged::Selection, spot(0, Some(b), 0)));
    }

    #[test]
    fn eyes_and_locks_are_each_rows_own() {
        let mut d = sample();
        let (a, b) = (id(&d, "A"), id(&d, "B"));
        d.selection = vec![at(&d, "3"), at(&d, "5")];
        d.toggle_object_visible(at(&d, "2"));
        d.toggle_sublayer_visible(0, a);
        assert_eq!(show(&d), "1 A(-2 -3 B(-4)) *5", "hiding deselects what it hides");
        // Under a hidden sublayer an object's eye is still its own.
        d.toggle_object_visible(at(&d, "2"));
        d.toggle_object_visible(at(&d, "3"));
        assert_eq!(show(&d), "1 A(-2 -3 B(-4)) *5");
        d.toggle_sublayer_visible(0, a);
        assert_eq!(show(&d), "1 A(2 -3 B(4)) *5");
        // Picking a hidden object in the panel shows what hides it.
        d.toggle_sublayer_visible(0, b);
        d.toggle_sublayer_visible(0, a);
        d.show_picked(&[at(&d, "4")]);
        assert_eq!(show(&d), "1 A(2 -3 B(4)) *5");
    }

    #[test]
    fn objects_move_into_and_out_of_sublayers() {
        let mut d = sample();
        let (a, b) = (id(&d, "A"), id(&d, "B"));
        d.selection = vec![at(&d, "1"), at(&d, "5")];
        d.move_to(Dragged::Selection, spot(0, Some(a), 1));
        assert_eq!(show(&d), "A(2 *1 *5 3 B(4))");
        assert_eq!(d.current_sublayer(), Some(a));
        // Emptied sublayers stay; a second layer.
        d.selection = vec![at(&d, "4")];
        d.move_to(Dragged::Selection, spot(0, None, 0));
        assert_eq!(show(&d), "*4 A(2 1 5 3 B())");
        d.new_layer();
        d.selection = vec![at(&d, "2"), at(&d, "4")];
        d.move_to(Dragged::Selection, spot(1, None, 0));
        assert_eq!(show(&d), "A(1 5 3 B()) | *4 *2");
        assert!(d.doc.layers[1].sublayers.is_none(), "still an ordinary layer");
        d.move_to(Dragged::Selection, spot(0, Some(b), 0));
        assert_eq!(show(&d), "A(1 5 3 B(*4 *2)) | ");
        // Dropped where they are: nothing happens, not even an undo step.
        let before = d.history.next_undo().map(str::to_owned);
        d.move_to(Dragged::Selection, spot(0, Some(b), 2));
        assert_eq!(d.history.next_undo().map(str::to_owned), before);
    }

    #[test]
    fn sublayers_move_with_what_they_hold() {
        let mut d = sample();
        let (a, b) = (id(&d, "A"), id(&d, "B"));
        assert!(!d.can_move_to(Dragged::Sublayer(0, a), spot(0, Some(b), 0)), "not into itself");
        d.selection = vec![at(&d, "4")];
        d.move_to(Dragged::Sublayer(0, b), spot(0, None, 0));
        assert_eq!(show(&d), "B(*4) 1 A(2 3) 5");
        d.move_to(Dragged::Sublayer(0, a), spot(0, Some(b), 1));
        assert_eq!(show(&d), "B(*4 A(2 3)) 1 5");
        d.new_layer();
        d.move_to(Dragged::Sublayer(0, b), spot(1, None, 0));
        assert_eq!(show(&d), "1 5 | B(*4 A(2 3))");
        assert!(d.doc.layers[0].sublayers.is_none());
        d.undo();
        assert_eq!(show(&d), "B(*4 A(2 3)) 1 5 | ");
    }

    /// Layer and sublayer names, bottom first, as in the Layers panel of frame `f`.
    fn names(d: &DocState) -> Vec<String> {
        d.doc.layers.iter().filter(|l| !l.web).map(|l| l.name.clone()).collect()
    }

    #[test]
    fn duplicating_a_layer() {
        // Names, order and what is current and selected: Fireworks MX and CS6.
        let mut d = sample();
        d.selection = vec![at(&d, "1")];
        d.duplicate_layer(2, CopyPlace::Before);
        assert_eq!(names(&d), ["Layer 1", "Layer 2", "Layer 3"]);
        assert_eq!(show(&d), "1 A(2 3 B(4)) 5 | *1 A 1(2 3 B 1(4)) 5 | *1 A 2(2 3 B 2(4)) 5");
        assert_eq!((d.doc.current_layer, d.current_sublayer()), (1, None));
        // Each copy's sublayers are its own.
        let b1 = id(&d, "B 1");
        d.toggle_sublayer_visible(1, b1);
        d.rename_layer(2, "Two");
        assert_eq!(show(&d), "1 A(2 3 B(4)) 5 | *1 A 1(2 3 B 1(-4)) 5 | *1 A 2(2 3 B 2(4)) 5");
        d.set_current_layer(2);
        d.duplicate_layer(1, CopyPlace::After);
        assert_eq!(names(&d), ["Layer 1", "Layer 2", "Two 1", "Two"]);
        d.duplicate_layer(1, CopyPlace::Top);
        assert_eq!(names(&d), ["Layer 1", "Layer 2", "Two 1", "Two", "Two 2"]);
        d.duplicate_layer(1, CopyPlace::Bottom);
        assert_eq!(names(&d), ["Two 3", "Layer 1", "Layer 2", "Two 1", "Two", "Two 2"]);
        assert!(d.doc.layers.last().is_some_and(|l| l.web), "the Web Layer stays on top");
        d.set_current_layer(6);
        d.duplicate_layer(1, CopyPlace::Top);
        assert_eq!(d.doc.layers.len(), 7, "and isn't duplicated");
    }

    #[test]
    fn duplicating_a_sublayer() {
        let after = |place, copies| {
            let mut d = sample();
            d.selection = vec![at(&d, "4")];
            d.set_current_sublayer(0, id(&d, "B"));
            d.duplicate_layer(copies, place);
            assert_eq!(d.current_sublayer(), Some(id(&d, "B 1")));
            show(&d)
        };
        assert_eq!(after(CopyPlace::After, 1), "1 A(2 3 B 1(*4) B(4)) 5");
        assert_eq!(after(CopyPlace::Before, 2), "1 A(2 3 B(4) B 1(*4) B 2(*4)) 5");
        assert_eq!(after(CopyPlace::Bottom, 1), "1 A(B 1(*4) 2 3 B(4)) 5");
        let mut d = sample();
        d.set_current_sublayer(0, id(&d, "A"));
        d.duplicate_layer(1, CopyPlace::Top);
        assert_eq!(show(&d), "1 A(2 3 B(4)) 5 A 1(2 3 B 1(4))", "top of what it is in");
    }

    #[test]
    fn a_layer_becomes_a_sublayer_and_back() {
        let mut d = sample();
        d.new_layer();
        d.add_element(object("6"), "Add");
        let (a, name) = (id(&d, "A"), d.doc.layers[1].name.clone());
        d.doc.layers[1].visible = false;
        assert!(!d.can_move_to(Dragged::Layer(1), spot(1, None, 0)), "not into itself");
        assert!(!d.can_move_to(Dragged::Layer(2), spot(0, None, 0)), "not the Web Layer");
        d.move_to(Dragged::Layer(1), spot(0, Some(a), 1));
        assert_eq!(show(&d), format!("1 A(2 {name}(-*6) 3 B(4)) 5"));
        assert_eq!(d.current_sublayer(), Some(id(&d, &name)));
        // Out again, with its own eye, and between the layers.
        d.sublayer_to_layer(0, id(&d, &name), 0);
        assert_eq!(show(&d), "*6 | 1 A(2 3 B(4)) 5");
        assert!(!d.doc.layers[0].visible && d.doc.layers[0].sublayers.is_none());
        d.selection = vec![at(&d, "4")];
        d.sublayer_to_layer(1, id(&d, "A"), 9);
        assert_eq!(show(&d), "6 | 1 5 | 2 3 B(*4)");
        assert!(d.doc.layers[3].web);
        // The layer below one that goes away: the indices shift.
        d.move_to(Dragged::Layer(0), spot(2, None, 0));
        assert_eq!(show(&d), format!("1 5 | {name}(-6) 2 3 B(*4)"));
        d.undo();
        assert_eq!(names(&d).len(), 3);
    }

    #[test]
    fn a_layers_frames_move_with_it() {
        let mut d = DocState::new(Document::new(50, 50, 72.0, None));
        d.doc.frames = vec![Default::default(); 3];
        let layer = |name: &str, cells: [&[&str]; 3]| Layer {
            cells: cells.iter().map(|c| c.iter().map(|n| object(n)).collect()).collect(),
            ..Layer::new(name)
        };
        let web = d.doc.layers.pop().expect("the Web Layer");
        d.doc.layers = vec![layer("L", [&["a"], &["b"], &["c"]]), layer("M", [&["x"], &[], &["z"]]), web];
        let frames = |d: &mut DocState| {
            let all: Vec<String> = (0..3).map(|f| {
                d.doc.current_frame = f;
                show(d)
            }).collect();
            d.doc.current_frame = 0;
            all
        };
        let before = d.doc.clone();
        d.move_to(Dragged::Layer(1), spot(0, None, 1));
        assert_eq!(frames(&mut d), ["a M(x)", "b", "c M(z)"]);
        // Out: the frame it is in.
        d.sublayer_to_layer(0, id(&d, "M"), 1);
        assert_eq!(frames(&mut d), ["a | x", "b | ", "c M(z) | "]);
        // Shared across frames, it is still in every one.
        d.doc = before.clone();
        d.share_layer(1);
        d.move_to(Dragged::Layer(1), spot(0, None, 0));
        assert_eq!(frames(&mut d), ["M(x) a", "M(x) b", "M(x) c"]);
        // Into a shared layer only with objects in one frame: the others would be lost.
        d.doc = before;
        d.share_layer(0);
        assert!(!d.can_move_to(Dragged::Layer(1), spot(0, None, 0)));
        d.doc.layers[1].cells[0].clear();
        d.move_to(Dragged::Layer(1), spot(0, None, 1));
        assert_eq!(frames(&mut d), ["a M(z)", "a M(z)", "a M(z)"]);
    }

    #[test]
    fn deleting_a_sublayer_takes_what_it_holds() {
        let mut d = sample();
        d.set_current_sublayer(0, id(&d, "B"));
        d.delete_current_layer();
        assert_eq!((show(&d).as_str(), d.current_sublayer()), ("1 A(2 3) 5", Some(id(&d, "A"))));
        d.delete_current_layer();
        assert_eq!((show(&d).as_str(), d.current_sublayer()), ("1 5", None));
        d.undo();
        assert_eq!(show(&d), "1 A(2 3) 5");
        d.rename_sublayer(0, id(&d, "A"), " Sky ");
        assert_eq!(show(&d), "1 Sky(2 3) 5");
    }

    /// As measured in Fireworks MX and CS6 on 2026-12-19.
    #[test]
    fn delete_selection_takes_objects_before_layers() {
        // Objects, wherever they are; then, with nothing selected, what is current.
        let mut d = sample();
        d.new_layer();
        d.add_element(object("6"), "Add");
        d.selection = vec![at(&d, "2"), at(&d, "6")];
        d.delete_selection_or_layer();
        assert_eq!(show(&d), "1 A(3 B(4)) 5 | ");
        assert!(d.selection.is_empty());
        d.delete_selection_or_layer();
        assert_eq!(show(&d), "1 A(3 B(4)) 5", "the current layer");
        // A sublayer with what is in it; then the only layer is emptied but stays.
        d.set_current_sublayer(0, id(&d, "A"));
        d.delete_selection_or_layer();
        assert_eq!((show(&d).as_str(), d.current_sublayer()), ("1 5", None));
        d.delete_selection_or_layer();
        assert_eq!((show(&d).as_str(), d.doc.layers.len()), ("", 2));
        let steps = d.history.labels().count();
        d.delete_selection_or_layer();
        assert_eq!(d.history.labels().count(), steps, "nothing left to delete");
        d.undo();
        assert_eq!(show(&d), "1 5");
        // The Web Layer stays.
        d.set_current_layer(1);
        d.delete_selection_or_layer();
        assert_eq!((show(&d).as_str(), d.doc.layers.len()), ("1 5", 2));
    }

    #[test]
    fn delete_selection_takes_the_whole_bitmap_under_a_marquee() {
        let mut d = sample();
        let r = at(&d, "5");
        d.selection = vec![r];
        let mut pixels = crate::PixelSelection { target: Some(r), x: 0, y: 0, mask: firecraft_raster::mask::Mask::new(2, 2) };
        d.pixels = Some(pixels.clone());
        d.delete_selection_or_layer();
        assert_eq!(show(&d), "1 A(2 3 B(4))");
        assert!(d.pixels.is_none());
        // A marquee on the empty canvas: the layer isn't what is selected.
        pixels.target = None;
        d.pixels = Some(pixels);
        d.delete_selection_or_layer();
        assert_eq!(show(&d), "1 A(2 3 B(4))");
    }

    #[test]
    fn arrange_stays_in_the_sublayer() {
        let mut d = sample();
        d.selection = vec![at(&d, "2")];
        d.arrange(Arrange::BringForward);
        assert_eq!(show(&d), "1 A(3 *2 B(4)) 5");
        d.arrange(Arrange::BringForward);
        assert_eq!(show(&d), "1 A(3 B(4) *2) 5");
        d.arrange(Arrange::SendToBack);
        assert_eq!(show(&d), "1 A(*2 3 B(4)) 5");
        d.selection = vec![at(&d, "1")];
        d.arrange(Arrange::BringForward);
        assert_eq!(show(&d), "A(2 3 B(4)) *1 5");
    }

    #[test]
    fn copies_stay_beside_their_originals() {
        let mut d = sample();
        d.selection = vec![at(&d, "3")];
        d.duplicate(false);
        assert_eq!(show(&d), "1 A(2 3 *3 B(4)) 5");
        d.selection = vec![at(&d, "4")];
        let clip = d.copy().expect("copied");
        d.make_current(at(&d, "4"));
        d.paste(&clip);
        assert_eq!(show(&d), "1 A(2 3 3 B(4 *4)) 5");
    }

    #[test]
    fn out_of_a_group_into_a_sublayer() {
        let mut d = sample();
        d.selection = vec![at(&d, "1"), at(&d, "5")];
        d.group();
        let group = d.selection[0];
        d.selection = vec![group.child(0).expect("a member")];
        d.move_to(Dragged::Selection, spot(0, Some(id(&d, "B")), 0));
        assert_eq!(show(&d), "A(2 3 B(*1 4)) new");
    }

    #[test]
    fn sharing_keeps_the_frames_sublayers() {
        let mut d = sample();
        d.doc.frames = vec![Default::default(); 3];
        d.doc.layers[0].cells.resize_with(3, Vec::new);
        d.share_layer(0);
        d.doc.current_frame = 2;
        assert_eq!(show(&d), "1 A(2 3 B(4)) 5");
        d.unshare_layer(0, true);
        for f in 0..3 {
            d.doc.current_frame = f;
            assert_eq!(show(&d), "1 A(2 3 B(4)) 5", "frame {f}");
        }
        // Each frame's are its own.
        let l = &d.doc.layers[0];
        assert_eq!(l.sublayers.as_ref().expect("sublayers").list.len(), 6);
        let in_last = l.sublayers.as_ref().expect("sublayers").list.iter().find(|s| s.frame == 2 && s.name == "A").expect("A").id;
        d.toggle_sublayer_visible(0, in_last);
        assert_eq!(show(&d), "1 A(-2 -3 B(-4)) 5");
        d.doc.current_frame = 0;
        assert_eq!(show(&d), "1 A(2 3 B(4)) 5");
    }

    #[test]
    fn flattening_layers_flattens_sublayers() {
        let mut d = sample();
        d.new_layer();
        d.flatten_layers();
        assert_eq!(show(&d), "1 2 3 4 5");
        assert!(d.doc.layers[0].sublayers.is_none());
    }
}
