//! Sublayers (Fireworks CS): layers inside a layer, among its objects.
//!
//! A layer keeps its objects in one list per frame, bottom first, whether they are in a sublayer
//! or not: drawing, selecting and editing need nothing more. Beside it, [`Sublayers`] lists the
//! layer's sublayers, and each object knows the one it is in ([`Place`]). A sublayer's objects
//! are next to each other in the list. [`Layer::tree`] gives the nested view; [`Layer::take_tree`]
//! and [`Layer::put_tree`] change it.
//!
//! An object of a hidden or locked sublayer has `visible` off or `locked` on like any other
//! hidden or locked object, and its own setting waits in its [`Place`] ([`Layer::fold`]).

use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, Ordering};

use firecraft_fwpng::Node;

use crate::{Element, Layer};

/// Where an object of a layer with sublayers is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// Its sublayer's id, or [`Sublayers::own`].
    pub sublayer: u32,
    /// Tells the layer's objects apart when they move.
    pub uid: u32,
    /// Its own visibility while a hidden sublayer hides it.
    pub visible: Option<bool>,
    /// Its own lock while a locked sublayer locks it.
    pub locked: Option<bool>,
}

impl Place {
    pub fn new(sublayer: u32) -> Self {
        Self { sublayer, uid: new_sublayer_id(), visible: None, locked: None }
    }
}

/// One sublayer, in one frame of its layer.
#[derive(Clone, Debug, PartialEq)]
pub struct Sublayer {
    pub id: u32,
    pub name: String,
    /// Its own settings; it is also hidden or locked with what it is in.
    pub visible: bool,
    pub locked: bool,
    /// Expanded in the Layers panel.
    pub disclosed: bool,
    /// The sublayer it is in; `None`: directly in the layer.
    pub parent: Option<u32>,
    /// The frame it is in (0 in a layer shared across frames).
    pub frame: usize,
    /// How many of the objects in its parent are below it: an empty sublayer's place.
    pub below: usize,
    /// Its node in the file it was read from (`LSLv`).
    pub node: Option<Node>,
}

impl Sublayer {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: new_sublayer_id(),
            name: name.into(),
            visible: true,
            locked: false,
            disclosed: true,
            parent: None,
            frame: 0,
            below: 0,
            node: None,
        }
    }
}

/// A layer's sublayers.
#[derive(Clone, Debug, PartialEq)]
pub struct Sublayers {
    /// What objects in no sublayer have as [`Place::sublayer`].
    pub own: u32,
    /// Per frame from top to bottom, each before the ones inside it.
    pub list: Vec<Sublayer>,
}

/// What a layer or sublayer holds, bottom first: an object by its index in the frame's list, or
/// a sublayer with what is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Object(usize),
    Sublayer(u32, Vec<Item>),
}

/// [`Item`] with the objects and sublayers themselves, taken out of their layer.
#[derive(Clone, Debug)]
pub enum Branch {
    Object(Box<Element>),
    Sublayer(Box<Sublayer>, Vec<Branch>),
}

impl Branch {
    /// The same with new ids, for a copy.
    pub fn renewed(self) -> Self {
        match self {
            Self::Object(mut e) => {
                if let Some(p) = &mut e.place {
                    p.uid = new_sublayer_id();
                }
                Self::Object(e)
            }
            Self::Sublayer(mut s, inside) => {
                s.id = new_sublayer_id();
                Self::Sublayer(s, inside.into_iter().map(Self::renewed).collect())
            }
        }
    }

    pub fn objects_mut(&mut self, f: &mut dyn FnMut(&mut Element)) {
        match self {
            Self::Object(e) => f(e),
            Self::Sublayer(_, inside) => inside.iter_mut().for_each(|b| b.objects_mut(f)),
        }
    }
}

/// A new id for a sublayer, a layer's own objects or an object. Unique in the program, so an
/// object pasted into another layer or document never counts as in a sublayer there.
pub fn new_sublayer_id() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Sublayers {
    pub fn get(&self, id: u32) -> Option<&Sublayer> {
        self.list.iter().find(|s| s.id == id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Sublayer> {
        self.list.iter_mut().find(|s| s.id == id)
    }

    /// Sublayer `id` and those it is in, outermost first; `None` if there is none.
    pub fn chain(&self, id: u32) -> Option<Vec<u32>> {
        let mut path = Vec::new();
        let mut at = Some(id);
        while let Some(id) = at {
            path.push(id);
            if path.len() > self.list.len() {
                return None;
            }
            at = self.get(id)?.parent;
        }
        path.reverse();
        Some(path)
    }

    /// The sublayers `e` is in, outermost first (empty: the layer's own object). `None` if this
    /// layer doesn't know it: an object just made, pasted or moved here.
    pub fn path(&self, e: &Element) -> Option<Vec<u32>> {
        match e.place?.sublayer {
            id if id == self.own => Some(Vec::new()),
            id => self.chain(id),
        }
    }

    /// Whether sublayer `id` or one it is in is hidden, and whether one is locked.
    pub fn state(&self, id: u32) -> (bool, bool) {
        let chain = self.chain(id).unwrap_or_default();
        let any = |f: fn(&Sublayer) -> bool| chain.iter().filter_map(|i| self.get(*i)).any(f);
        (any(|s| !s.visible), any(|s| s.locked))
    }
}

impl Element {
    /// The object's own eye in the Layers panel, whatever its sublayer's.
    pub fn own_visible(&self) -> bool {
        self.visible || self.place.and_then(|p| p.visible).unwrap_or(false)
    }

    /// The object's own lock, whatever its sublayer's.
    pub fn own_locked(&self) -> bool {
        self.locked && self.place.and_then(|p| p.locked).unwrap_or(true)
    }
}

/// The sublayers each object is in. One the layer doesn't know is in those its known neighbours
/// below and above are both in.
fn paths(subs: &Sublayers, elements: &[Element]) -> Vec<Vec<u32>> {
    let known: Vec<Option<Vec<u32>>> = elements.iter().map(|e| subs.path(e)).collect();
    let around = |i: usize| -> Option<Vec<u32>> {
        let below = known.get(..i)?.iter().rev().flatten().next()?;
        let above = known.get(i + 1..)?.iter().flatten().next()?;
        Some(below.iter().zip(above).take_while(|(a, b)| a == b).map(|(a, _)| *a).collect())
    };
    known.iter().enumerate().map(|(i, p)| p.clone().or_else(|| around(i)).unwrap_or_default()).collect()
}

/// The objects `first..` (with their sublayers inside `parent`, outermost first) as items.
fn level(subs: &Sublayers, frame: usize, first: usize, paths: &[&[u32]], parent: Option<u32>) -> Vec<Item> {
    // Runs of objects in the same sublayer.
    let mut runs: Vec<(Option<u32>, usize, usize)> = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let id = path.first().copied();
        match runs.last_mut() {
            Some((last, _, end)) if *last == id && id.is_some() => *end = i + 1,
            _ => runs.push((id, i, i + 1)),
        }
    }
    // A sublayer is in one place: the rest of one torn apart (an object brought to the front) is
    // directly in the parent.
    let main = |id: u32| {
        let its = runs.iter().filter(|r| r.0 == Some(id)).map(|r| (r.1, r.2));
        its.rev().max_by_key(|(a, b)| b - a)
    };
    // Each with how many objects there are up to its top.
    let mut out: Vec<(usize, Item)> = Vec::new();
    let mut placed = HashSet::new();
    for &(id, a, b) in &runs {
        match id.filter(|id| main(*id) == Some((a, b))) {
            Some(id) => {
                placed.insert(id);
                let inner: Vec<&[u32]> =
                    paths.get(a..b).unwrap_or_default().iter().map(|p| p.get(1..).unwrap_or_default()).collect();
                out.push((b, Item::Sublayer(id, level(subs, frame, first + a, &inner, Some(id)))));
            }
            None => out.extend((a..b).map(|i| (i + 1, Item::Object(first + i)))),
        }
    }
    // Empty ones, from the bottom up.
    for s in subs.list.iter().rev() {
        if s.parent != parent || s.frame != frame || placed.contains(&s.id) {
            continue;
        }
        let at = out.iter().rposition(|(top, _)| *top <= s.below).map_or(0, |i| i + 1);
        let height = at.checked_sub(1).and_then(|i| out.get(i)).map_or(0, |(top, _)| *top);
        out.insert(at, (height, Item::Sublayer(s.id, level(subs, frame, first + height, &[], Some(s.id)))));
    }
    out.into_iter().map(|(_, i)| i).collect()
}

impl Layer {
    /// Sublayer `id`, in any frame.
    pub fn sublayer(&self, id: u32) -> Option<&Sublayer> {
        self.sublayers.as_ref()?.get(id)
    }

    pub fn sublayer_mut(&mut self, id: u32) -> Option<&mut Sublayer> {
        self.sublayers.as_mut()?.get_mut(id)
    }

    /// The sublayer object `e` of this layer is directly in.
    pub fn sublayer_of(&self, e: &Element) -> Option<u32> {
        self.sublayers.as_ref()?.path(e)?.last().copied()
    }

    /// The objects of `frame` and its sublayers, nested, bottom first.
    pub fn tree(&self, frame: usize) -> Vec<Item> {
        let elements = self.elements(frame);
        let Some(subs) = &self.sublayers else {
            return (0..elements.len()).map(Item::Object).collect();
        };
        let paths = paths(subs, elements);
        let paths: Vec<&[u32]> = paths.iter().map(Vec::as_slice).collect();
        level(subs, if self.shared { 0 } else { frame }, 0, &paths, None)
    }

    /// Take everything out of `frame`, to be put back changed with [`put_tree`](Self::put_tree).
    /// Every object then has a [`Place`].
    pub fn take_tree(&mut self, frame: usize) -> Vec<Branch> {
        self.mark_objects();
        let tree = self.tree(frame);
        let home = if self.shared { 0 } else { frame };
        let mut elements: Vec<Option<Element>> = match self.elements_mut(frame) {
            Some(cell) => std::mem::take(cell).into_iter().map(Some).collect(),
            None => Vec::new(),
        };
        let mut gone = Vec::new();
        if let Some(subs) = &mut self.sublayers {
            subs.list.retain(|s| {
                let here = s.frame == home;
                if here {
                    gone.push(s.clone());
                }
                !here
            });
        }
        fn own(items: Vec<Item>, elements: &mut [Option<Element>], subs: &[Sublayer]) -> Vec<Branch> {
            let one = |i| match i {
                Item::Object(i) => Some(Branch::Object(Box::new(elements.get_mut(i)?.take()?))),
                Item::Sublayer(id, inside) => {
                    let s = subs.iter().find(|s| s.id == id)?.clone();
                    Some(Branch::Sublayer(Box::new(s), own(inside, elements, subs)))
                }
            };
            items.into_iter().filter_map(one).collect()
        }
        own(tree, &mut elements, &gone)
    }

    /// Fill `frame`, emptied by [`take_tree`](Self::take_tree). Returns its objects'
    /// [`Place::uid`]s, bottom first.
    pub fn put_tree(&mut self, frame: usize, tree: Vec<Branch>) -> Vec<u32> {
        self.mark_objects();
        let own = self.sublayers.as_ref().map_or(0, |s| s.own);
        let mut cell = Vec::new();
        let mut list = Vec::new();
        fn add(tree: Vec<Branch>, id: u32, parent: Option<u32>, frame: usize, cell: &mut Vec<Element>, list: &mut Vec<Sublayer>) {
            let base = cell.len();
            for b in tree {
                match b {
                    Branch::Object(mut e) => {
                        e.place.get_or_insert_with(|| Place::new(id)).sublayer = id;
                        cell.push(*e);
                    }
                    Branch::Sublayer(mut s, inside) => {
                        (s.parent, s.frame, s.below) = (parent, frame, cell.len() - base);
                        let id = s.id;
                        // (The list is from top to bottom, parents first: reversed below.)
                        add(inside, id, Some(id), frame, cell, list);
                        list.push(*s);
                    }
                }
            }
        }
        add(tree, own, None, if self.shared { 0 } else { frame }, &mut cell, &mut list);
        list.reverse();
        let uids = cell.iter().filter_map(|e| e.place.map(|p| p.uid)).collect();
        if let Some(c) = self.elements_mut(frame) {
            *c = cell;
        }
        if let Some(subs) = &mut self.sublayers {
            subs.list.extend(list);
        }
        self.fold();
        self.unmark_objects();
        uids
    }

    fn mark_objects(&mut self) {
        let own = self.sublayers.get_or_insert_with(|| Sublayers { own: new_sublayer_id(), list: Vec::new() }).own;
        for e in self.cells.iter_mut().flatten() {
            e.place.get_or_insert_with(|| Place::new(own));
        }
    }

    /// A layer without sublayers (any more) is an ordinary one.
    fn unmark_objects(&mut self) {
        if self.sublayers.as_ref().is_some_and(|s| s.list.is_empty()) {
            self.sublayers = None;
            self.cells.iter_mut().flatten().for_each(|e| e.place = None);
        }
    }

    /// Hide and lock the objects of hidden and locked sublayers, and give the others their own
    /// settings back. An object shown or unlocked directly since has that as its own.
    pub fn fold(&mut self) {
        let Some(subs) = &self.sublayers else { return };
        for e in self.cells.iter_mut().flatten() {
            let (own_visible, own_locked) = (e.own_visible(), e.own_locked());
            let Some(p) = &mut e.place else { continue };
            let (hidden, locked) = if p.sublayer == subs.own { (false, false) } else { subs.state(p.sublayer) };
            p.visible = hidden.then_some(own_visible);
            p.locked = locked.then_some(own_locked);
            e.visible = own_visible && !hidden;
            e.locked = own_locked || locked;
        }
    }

    /// Put the sublayers in order after an edit of the objects; `before` is the layer before it.
    fn settle(&mut self, before: Option<&Layer>) {
        let Some(mut subs) = self.sublayers.take() else { return };
        let before = before.and_then(|b| Some((b, b.sublayers.as_ref()?)));
        for (frame, cell) in self.cells.iter_mut().enumerate() {
            if let Some(was) = before.and_then(|(b, _)| b.cells.get(frame)) {
                inherit(cell, was);
            }
            // New objects, and ones from elsewhere, get their place.
            let found = paths(&subs, cell);
            let mut seen = HashSet::new();
            for (e, path) in cell.iter_mut().zip(found) {
                let id = path.last().copied().unwrap_or(subs.own);
                let p = e.place.get_or_insert_with(|| Place::new(id));
                p.sublayer = id;
                if !seen.insert(p.uid) {
                    p.uid = new_sublayer_id();
                }
            }
            // Torn apart by the edit: see `level`.
            let all = paths(&subs, cell);
            let all: Vec<&[u32]> = all.iter().map(Vec::as_slice).collect();
            let tree = level(&subs, frame, 0, &all, None);
            settle_level(&tree, subs.own, cell, &mut subs);
        }
        // An empty sublayer stays above the objects it was above.
        if let Some((was, old)) = before
            && old.list.len() == subs.list.len()
            && old.list.iter().zip(&subs.list).all(|(a, b)| (a.id, a.parent, a.below) == (b.id, b.parent, b.below) || count(b, &subs, &self.cells) > 0)
        {
            for s in &old.list {
                if count(s, &subs, &self.cells) > 0 {
                    continue;
                }
                let below: HashSet<u32> = uids_in(s, old, &was.cells).into_iter().take(s.below).collect();
                let now = uids_in(s, &subs, &self.cells);
                if let Some(s) = subs.get_mut(s.id) {
                    s.below = now.iter().rposition(|u| below.contains(u)).map_or(0, |i| i + 1);
                }
            }
        }
        self.sublayers = Some(subs);
        self.fold();
    }
}

/// How many objects are in sublayer `s`.
fn count(s: &Sublayer, subs: &Sublayers, cells: &[Vec<Element>]) -> usize {
    let cell = cells.get(s.frame).map(Vec::as_slice).unwrap_or_default();
    cell.iter().filter(|e| subs.path(e).is_some_and(|p| p.contains(&s.id))).count()
}

/// The objects in what sublayer `s` is in, bottom first.
fn uids_in(s: &Sublayer, subs: &Sublayers, cells: &[Vec<Element>]) -> Vec<u32> {
    let cell = cells.get(s.frame).map(Vec::as_slice).unwrap_or_default();
    let inside = |e: &&Element| s.parent.is_none_or(|p| subs.path(e).is_some_and(|path| path.contains(&p)));
    cell.iter().filter(inside).filter_map(|e| Some(e.place?.uid)).collect()
}

/// Write back where `items` say the objects are, and where the sublayers with objects start.
fn settle_level(items: &[Item], id: u32, cell: &mut [Element], subs: &mut Sublayers) -> usize {
    let mut below = 0;
    for i in items {
        match i {
            Item::Object(i) => {
                if let Some(p) = cell.get_mut(*i).and_then(|e| e.place.as_mut()) {
                    p.sublayer = id;
                }
                below += 1;
            }
            Item::Sublayer(id, inside) => {
                let n = settle_level(inside, *id, cell, subs);
                if n > 0
                    && let Some(s) = subs.get_mut(*id)
                {
                    s.below = below;
                }
                below += n;
            }
        }
    }
    below
}

/// Objects an edit put in place of others (grouped, converted, flattened, masked...) take over
/// the place of what they replace.
fn inherit(now: &mut [Element], was: &[Element]) {
    if now.iter().all(|e| e.place.is_some()) {
        return;
    }
    // What differs between the two lists, going by the sublayers alone.
    let id = |e: &Element| e.place.map(|p| p.sublayer);
    let start = now.iter().zip(was).take_while(|(a, b)| id(a) == id(b)).count();
    let left = now.len().min(was.len()) - start;
    let end = now.iter().rev().zip(was.iter().rev()).take(left).take_while(|(a, b)| id(a) == id(b)).count();
    // A group or flattened bitmap takes the top one's place.
    let Some(top) = was.get(start..was.len() - end).and_then(|r| r.iter().rev().find_map(|e| e.place)) else {
        return;
    };
    let changed = now.len() - end;
    for e in now.get_mut(start..changed).unwrap_or_default() {
        e.place.get_or_insert(Place { visible: None, locked: None, ..top });
    }
}

/// Keep the sublayers of `layers` in order after an edit; `before` has the layers before it.
pub fn settle_sublayers(layers: &mut [Layer], before: &[Layer]) {
    for layer in layers {
        let Some(own) = layer.sublayers.as_ref().map(|s| s.own) else { continue };
        layer.settle(before.iter().find(|l| l.sublayers.as_ref().is_some_and(|s| s.own == own)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ElementKind;

    fn object(name: &str) -> Element {
        Element { name: Some(name.into()), ..Element::new(ElementKind::Group(Vec::new())) }
    }

    fn obj(name: &str) -> Branch {
        Branch::Object(Box::new(object(name)))
    }

    fn sub(name: &str, inside: Vec<Branch>) -> Branch {
        Branch::Sublayer(Box::new(Sublayer::new(name)), inside)
    }

    fn layer(tree: Vec<Branch>) -> Layer {
        let mut l = Layer::new("L");
        l.put_tree(0, tree);
        l
    }

    /// Bottom first, `-` hidden, `!` locked.
    fn show(l: &Layer) -> String {
        fn items(l: &Layer, list: &[Item]) -> String {
            let one = |i: &Item| match i {
                Item::Object(i) => {
                    let e = &l.elements(0)[*i];
                    let mark = format!("{}{}", if e.visible { "" } else { "-" }, if e.locked { "!" } else { "" });
                    mark + e.name.as_deref().unwrap_or("?")
                }
                Item::Sublayer(id, inside) => format!("{}({})", l.sublayer(*id).expect("listed").name, items(l, inside)),
            };
            list.iter().map(one).collect::<Vec<_>>().join(" ")
        }
        items(l, &l.tree(0))
    }

    fn sample() -> Layer {
        layer(vec![
            obj("1"),
            sub("E", vec![]),
            obj("2"),
            sub("A", vec![obj("3"), sub("B", vec![obj("4"), obj("5")]), sub("F", vec![]), obj("6")]),
            obj("7"),
            sub("G", vec![]),
        ])
    }
    const SAMPLE: &str = "1 E() 2 A(3 B(4 5) F() 6) 7 G()";

    fn id(l: &Layer, name: &str) -> u32 {
        l.sublayers.as_ref().expect("sublayers").list.iter().find(|s| s.name == name).expect("listed").id
    }

    /// `sample` after `edit` changed its objects.
    fn after(edit: impl FnOnce(&mut Vec<Element>)) -> String {
        let before = sample();
        let mut now = before.clone();
        edit(&mut now.cells[0]);
        settle_sublayers(std::slice::from_mut(&mut now), &[before]);
        show(&now)
    }

    #[test]
    fn a_tree_comes_back_as_it_went_in() {
        let mut l = sample();
        assert_eq!(show(&l), SAMPLE);
        let tree = l.take_tree(0);
        assert!(l.elements(0).is_empty());
        l.put_tree(0, tree);
        assert_eq!(show(&l), SAMPLE);
        assert_eq!(after(|_| {}), SAMPLE);
        // Without sublayers it is an ordinary layer.
        let plain = layer(vec![obj("1"), obj("2")]);
        assert!(plain.sublayers.is_none() && plain.elements(0).iter().all(|e| e.place.is_none()));
    }

    #[test]
    fn empty_sublayers_stay_between_the_same_objects() {
        assert_eq!(after(|c| drop(c.remove(0))), "E() 2 A(3 B(4 5) F() 6) 7 G()");
        assert_eq!(after(|c| drop(c.remove(1))), "1 E() A(3 B(4 5) F() 6) 7 G()");
        // Emptied: B stays where it was; a new object at the top is above everything.
        assert_eq!(after(|c| drop(c.drain(3..5))), "1 E() 2 A(3 B() F() 6) 7 G()");
        assert_eq!(after(|c| c.push(object("8"))), "1 E() 2 A(3 B(4 5) F() 6) 7 G() 8");
    }

    #[test]
    fn replaced_and_moved_objects() {
        // Converted and grouped ones stay in their sublayer.
        assert_eq!(after(|c| c[4] = object("new")), "1 E() 2 A(3 B(4 new) F() 6) 7 G()");
        assert_eq!(after(|c| drop(c.splice(3..5, [object("g")]))), "1 E() 2 A(3 B(g) F() 6) 7 G()");
        // One between two of a sublayer's is in it; one brought to the front no longer is.
        assert_eq!(after(|c| c.insert(4, object("new"))), "1 E() 2 A(3 B(4 new 5) F() 6) 7 G()");
        let front = after(|c| {
            let e = c.remove(4);
            c.push(e);
        });
        // (G was above it and stays so; Arrange and the Layers panel move things in the tree.)
        assert_eq!(front, "1 E() 2 A(3 B(4) F() 6) 7 5 G()");
    }

    #[test]
    fn hiding_and_locking_keep_the_objects_own_settings() {
        let mut l = sample();
        let (a, b) = (id(&l, "A"), id(&l, "B"));
        l.cells[0][2].visible = false;
        l.cells[0][5].locked = true;
        let set = |l: &mut Layer, id, visible, locked| {
            let s = l.sublayer_mut(id).expect("a sublayer");
            (s.visible, s.locked) = (visible, locked);
            l.fold();
            show(l)
        };
        assert_eq!(set(&mut l, b, false, false), "1 E() 2 A(-3 B(-4 -5) F() !6) 7 G()");
        assert_eq!(set(&mut l, a, false, true), "1 E() 2 A(-!3 B(-!4 -!5) F() -!6) 7 G()");
        assert!(l.elements(0)[5].own_visible() && !l.elements(0)[2].own_visible());
        assert_eq!(set(&mut l, a, true, false), "1 E() 2 A(-3 B(-4 -5) F() !6) 7 G()");
        assert_eq!(set(&mut l, b, true, false), "1 E() 2 A(-3 B(4 5) F() !6) 7 G()");
    }
}
