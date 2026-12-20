//! Reading and writing Fireworks CS's sublayers (`LSLv`, docs/fireworks-png.md, "Sublayers").

use std::collections::HashSet;
use std::ops::Range;

use firecraft_doc::{Element, Layer, Sublayer, Sublayers, new_sublayer_id};
use firecraft_fwpng::{Node, tree::MAX_DEPTH};

use crate::write::put;

fn cells(layer: &Node) -> &[Node] {
    layer.child("CLL").map(|c| c.children.as_slice()).unwrap_or_default()
}

fn objects(cell: &Node) -> &[Node] {
    cell.child("ELM").map(|e| e.children.as_slice()).unwrap_or_default()
}

/// Which of a sublayer's cells (or visibility flags) shows in `frame` of its layer: its own for
/// the frame, or the only one (a sublayer is in one frame and then has one).
fn cell_for(list: &[Node], frame: usize) -> usize {
    if frame < list.len() { frame } else { 0 }
}

pub(crate) fn has_sublayers(layer: &Node) -> bool {
    cells(layer).iter().any(|c| objects(c).iter().any(|n| n.is("LSL")))
}

/// A layer with its sublayers' objects in their place among its own, as Fireworks CS writes
/// layers into `MKBv`.
pub(crate) fn flattened(layer: &Node) -> Node {
    let mut flat = layer.clone();
    for (frame, cell) in flat.child_mut("CLL").map(|c| c.children.iter_mut()).into_iter().flatten().enumerate() {
        let mut found = Found::default();
        walk(objects(cell), frame, None, (false, false), 0, &mut found);
        let nodes = found.objects.into_iter().map(|o| o.node.clone()).collect();
        put(cell, Node::vector("ELM", nodes));
    }
    flat
}

struct Object<'a> {
    node: &'a Node,
    sublayer: Option<u32>,
    hidden: bool,
    locked: bool,
}

/// A cell's objects and sublayers, top first.
#[derive(Default)]
struct Found<'a> {
    objects: Vec<Object<'a>>,
    sublayers: Vec<Sublayer>,
}

fn walk<'a>(nodes: &'a [Node], frame: usize, parent: Option<u32>, (hidden, locked): (bool, bool), depth: usize, out: &mut Found<'a>) {
    // Each sublayer directly in this one, and how many objects came before its end.
    let mut ends = Vec::new();
    for n in nodes {
        if !n.is("LSL") {
            out.objects.push(Object { node: n, sublayer: parent, hidden, locked });
            continue;
        }
        if depth >= MAX_DEPTH {
            continue;
        }
        let flags = n.child("VIF").map(|v| v.children.as_slice()).unwrap_or_default();
        let off = flags.get(cell_for(flags, frame)).and_then(Node::as_bool) == Some(false);
        let cell = cell_for(cells(n), frame);
        let lock = cells(n).get(cell).and_then(|c| c.bool_of("LCK")) == Some(true);
        let mut node = n.clone();
        if let Some(elm) = node.child_mut("CLL").and_then(|c| c.children.get_mut(cell)).and_then(|c| c.child_mut("ELM")) {
            elm.children.clear();
        }
        let id = new_sublayer_id();
        let at = out.sublayers.len();
        out.sublayers.push(Sublayer { id, parent, frame, below: 0, node, cell, hidden: off, locked: lock });
        let inside = cells(n).get(cell).map(objects).unwrap_or_default();
        walk(inside, frame, Some(id), (hidden || off, locked || lock), depth + 1, out);
        ends.push((at, out.objects.len()));
    }
    for (at, end) in ends {
        let total = out.objects.len();
        if let Some(s) = out.sublayers.get_mut(at) {
            s.below = total - end;
        }
    }
}

/// Note in `layer`, read without sublayers, which of its objects are in which sublayer of
/// `source`, the layer as Fireworks CS keeps it. Objects of a hidden or locked sublayer become
/// hidden or locked (`MKBv` doesn't tell). Nothing is done if the two don't match.
pub(crate) fn assign(layer: &mut Layer, source: &Node) {
    if !has_sublayers(source) {
        return;
    }
    let mut frames = Vec::new();
    for (frame, cell) in cells(source).iter().enumerate() {
        let mut found = Found::default();
        walk(objects(cell), frame, None, (false, false), 0, &mut found);
        let total = found.objects.len();
        let read = layer.cells.get(frame).map(Vec::as_slice).unwrap_or_default();
        let matches = |(e, o): (&Element, &Object)| e.raw.as_ref().is_some_and(|r| r.tag == o.node.tag);
        if read.len() != total || !read.iter().rev().zip(&found.objects).all(matches) {
            return;
        }
        frames.push(found);
    }
    let own = new_sublayer_id();
    let mut list = Vec::new();
    for (cell, found) in layer.cells.iter_mut().zip(frames) {
        for (e, o) in cell.iter_mut().rev().zip(&found.objects) {
            e.sublayer = Some(o.sublayer.unwrap_or(own));
            let (visible, locked) = (o.node.bool_of("VIS") != Some(false), o.node.bool_of("LCK") == Some(true));
            e.visible = visible && !o.hidden;
            // Locking a layer locks its sublayers in the file; that isn't the objects' own lock.
            e.locked = locked || (o.locked && !layer.locked);
            // The object's own state stays in its node (see `restore`).
            if let Some(raw) = &mut e.raw {
                set_flag(raw, "VIS", (!visible).then_some(false));
                set_flag(raw, "LCK", o.node.bool_of("LCK"));
            }
        }
        list.extend(found.sublayers);
    }
    layer.sublayers = Some(Sublayers { own, locked: layer.locked, list });
}

fn set_flag(n: &mut Node, tag: &str, value: Option<bool>) {
    match (value, n.children.iter().position(|c| c.is(tag))) {
        (None, at) => {
            at.map(|i| n.children.remove(i));
        }
        (Some(v), Some(_)) => put(n, Node::bool(tag, v)),
        // Fireworks reads an object's flags at the start of its node.
        (Some(v), None) => n.children.insert(0, Node::bool(tag, v)),
    }
}

/// `written`, the node of `layer` with all objects in one list, with its sublayers again.
pub(crate) fn nested(mut written: Node, layer: &Layer) -> Node {
    let Some(subs) = &layer.sublayers else {
        return written;
    };
    for (frame, cell) in written.child_mut("CLL").map(|c| c.children.iter_mut()).into_iter().flatten().enumerate() {
        let elements = layer.elements(frame);
        let mut nodes = objects(cell).to_vec();
        nodes.reverse();
        if nodes.len() != elements.len() {
            continue;
        }
        let nest = Nest { subs, frame, elements, nodes, locked: layer.locked };
        let mut top_first = nest.level(0..elements.len(), &paths(subs, elements), None, (false, false));
        top_first.reverse();
        put(cell, Node::vector("ELM", top_first));
    }
    written
}

/// The sublayers each object is in, outermost first. One the layer doesn't know is in the
/// sublayer it lies inside of: those its known neighbours below and above are both in.
fn paths(subs: &Sublayers, elements: &[Element]) -> Vec<Vec<u32>> {
    let known: Vec<Option<Vec<u32>>> = elements.iter().map(|e| subs.path(e)).collect();
    let around = |i: usize| -> Option<Vec<u32>> {
        let below = known.get(..i)?.iter().rev().flatten().next()?;
        let above = known.get(i + 1..)?.iter().flatten().next()?;
        Some(below.iter().zip(above).take_while(|(a, b)| a == b).map(|(a, _)| *a).collect())
    };
    known.iter().enumerate().map(|(i, p)| p.clone().or_else(|| around(i)).unwrap_or_default()).collect()
}

struct Nest<'a> {
    subs: &'a Sublayers,
    frame: usize,
    /// Bottom first, as `nodes`.
    elements: &'a [Element],
    nodes: Vec<Node>,
    /// The layer is locked.
    locked: bool,
}

impl Nest<'_> {
    /// The objects `range`, bottom first, with the sublayers in `parent`. `paths` are relative to
    /// it. `restore`: whether objects hidden or locked by a sublayer get their own state back.
    fn level(&self, range: Range<usize>, paths: &[Vec<u32>], parent: Option<u32>, restore: (bool, bool)) -> Vec<Node> {
        // Runs of objects in the same sublayer.
        let mut runs: Vec<(Option<u32>, Range<usize>)> = Vec::new();
        for (i, path) in range.clone().zip(paths) {
            let first = path.first().copied();
            match runs.last_mut() {
                Some((id, run)) if *id == first && first.is_some() => run.end = i + 1,
                _ => runs.push((first, i..i + 1)),
            }
        }
        // A sublayer is in one place: the rest of one torn apart (an object brought to the front)
        // is directly in the parent.
        let longest = |id: u32| {
            let its = runs.iter().filter(|(r, _)| *r == Some(id)).map(|(_, run)| run);
            its.rev().max_by_key(|run| run.len()).cloned()
        };
        // Each node with how many objects there are up to its top.
        let mut out: Vec<(usize, Node)> = Vec::new();
        let mut placed = HashSet::new();
        for (id, run) in &runs {
            match id.and_then(|id| self.subs.get(id)).filter(|s| longest(s.id).as_ref() == Some(run)) {
                Some(s) => {
                    placed.insert(s.id);
                    let inner: Vec<Vec<u32>> = run
                        .clone()
                        .filter_map(|i| paths.get(i - range.start))
                        .map(|p| p.get(1..).unwrap_or_default().to_vec())
                        .collect();
                    out.push((run.end, self.sublayer(s, run.clone(), &inner, restore)));
                }
                None => out.extend(run.clone().map(|i| (i + 1, self.object(i, restore)))),
            }
        }
        // Empty ones go back to their place, from the bottom up.
        for s in self.subs.list.iter().rev() {
            if s.parent != parent || s.frame != self.frame || placed.contains(&s.id) {
                continue;
            }
            let at = out.iter().rposition(|(top, _)| *top - range.start <= s.below).map_or(0, |i| i + 1);
            let height = at.checked_sub(1).and_then(|i| out.get(i)).map_or(range.start, |(top, _)| *top);
            out.insert(at, (height, self.sublayer(s, height..height, &[], restore)));
        }
        out.into_iter().map(|(_, n)| n).collect()
    }

    fn sublayer(&self, s: &Sublayer, range: Range<usize>, paths: &[Vec<u32>], restore: (bool, bool)) -> Node {
        let inside = self.elements.get(range.clone()).unwrap_or_default();
        // Still hidden or locked as a whole, or have its objects been shown or unlocked?
        let hidden = s.hidden && inside.iter().all(|e| !e.visible);
        let locked = s.locked && !self.subs.locked && inside.iter().all(|e| e.locked);
        let mut top_first = self.level(range, paths, Some(s.id), (restore.0 || hidden, restore.1 || locked));
        top_first.reverse();
        let mut n = s.node.clone();
        if s.hidden && !hidden {
            let flags = n.child_mut("VIF").map(|v| v.children.as_mut_slice()).unwrap_or_default();
            let at = cell_for(flags, self.frame);
            if let Some(f) = flags.get_mut(at) {
                *f = Node::bool("VIS", true);
            }
        }
        if let Some(cell) = n.child_mut("CLL").and_then(|c| c.children.get_mut(s.cell)) {
            put(cell, Node::bool("LCK", locked || self.locked));
            put(cell, Node::vector("ELM", top_first));
        }
        n
    }

    fn object(&self, i: usize, restore: (bool, bool)) -> Node {
        let (Some(e), Some(node)) = (self.elements.get(i), self.nodes.get(i)) else {
            return Node::vector("GRP", Vec::new());
        };
        let mut node = node.clone();
        // Hidden or locked by a sublayer when read (`assign`)?
        let path = self.subs.path(e).unwrap_or_default();
        let by = |f: fn(&Sublayer) -> bool| path.iter().filter_map(|id| self.subs.get(*id)).any(f);
        let own = |tag: &str| e.raw.as_ref().and_then(|r| r.bool_of(tag));
        if restore.0 && by(|s| s.hidden) {
            set_flag(&mut node, "VIS", own("VIS"));
        }
        if restore.1 && by(|s| s.locked) {
            set_flag(&mut node, "LCK", own("LCK"));
        }
        node
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_doc::{Document, ElementKind};
    use firecraft_fwpng::FwPng;

    fn path(x: i64) -> Node {
        // Enough of a path to be read as one; its name tells them apart.
        Node::vector("PTH", vec![Node::bool("LCK", false), Node::string("OBN", &x.to_string())])
    }

    fn lay(tag: &str, name: &str, visible: bool, locked: bool, objects: Vec<Node>) -> Node {
        let cell = Node::vector("CEL", vec![Node::bool("LCK", locked), Node::vector("ELM", objects)]);
        Node::vector(
            tag,
            vec![
                Node::bool("BKG", false),
                Node::bool("URL", false),
                Node::string("LNM", name),
                Node::bool("MSL", false),
                Node::bool("MCL", true),
                Node::bool("DIS", true),
                Node::vector("CLL", vec![cell]),
                Node::vector("VIF", vec![Node::bool("VIS", visible)]),
            ],
        )
    }

    fn sub(name: &str, visible: bool, locked: bool, objects: Vec<Node>) -> Node {
        lay("LSL", name, visible, locked, objects)
    }

    /// The layer as FireCraft has it, read from a file whose only page has `source`.
    fn open(source: &Node) -> Document {
        let doc = Document::new(50, 50, 72.0, None);
        let (mut root, _) = crate::fireworks_tree(&doc);
        root.children.retain(|c| !c.is("FCT"));
        root.children.insert(0, Node::int("VRS", 10));
        let mut page = root.clone();
        page.tag = *b"PDC";
        put(&mut page, Node::vector("LYL", vec![source.clone()]));
        put(&mut root, Node::vector("LYL", vec![flattened(source)]));
        let flat = crate::export_png(&doc).expect("a picture");
        let file = FwPng::assemble(&flat, &root, &[page], None, &[], &[]).expect("a file");
        crate::open(&file.to_bytes(), None).expect("opens")
    }

    fn saved(doc: &Document) -> Vec<Node> {
        let fw = FwPng::read(&crate::save_fireworks_png(doc).expect("saves")).expect("reads");
        fw.pages().expect("pages")
    }

    /// Names and objects of a layer, `(...)` for a sublayer, `-` for hidden and `!` for locked.
    fn shape(layer: &Node) -> String {
        let list = |n: &Node| {
            let on: Vec<String> = objects(&cells(n)[0]).iter().map(shape).collect();
            on.join(" ")
        };
        let mark = |off: bool, locked: bool| format!("{}{}", if off { "-" } else { "" }, if locked { "!" } else { "" });
        match layer.tag_str() {
            "LAY" => list(layer),
            "LSL" => {
                let off = layer.child("VIF").and_then(|v| v.bool_of("VIS")) == Some(false);
                let locked = cells(layer)[0].bool_of("LCK") == Some(true);
                format!("{}{}({})", mark(off, locked), layer.str_of("LNM").unwrap_or(""), list(layer))
            }
            _ => {
                let name = layer.str_of("OBN").unwrap_or("new");
                mark(layer.bool_of("VIS") == Some(false), layer.bool_of("LCK") == Some(true)) + name
            }
        }
    }

    fn saved_shape(doc: &Document) -> String {
        let pages = saved(doc);
        shape(&pages[0].child("LYL").expect("layers").children[0])
    }

    /// Nested, empty (top, bottom, in another), hidden with a hidden object, and locked ones.
    fn source() -> Node {
        let mut gone = path(6);
        gone.children.insert(0, Node::bool("VIS", false));
        let b = sub("B", true, false, vec![path(4)]);
        let objects = vec![
            sub("Top", true, false, vec![]),
            path(1),
            sub("A", true, false, vec![b, path(3), sub("In", true, false, vec![]), path(2)]),
            sub("Hid", false, false, vec![path(5), gone]),
            sub("Lck", true, true, vec![path(7)]),
            path(8),
            sub("Low", true, false, vec![sub("Lower", true, false, vec![])]),
        ];
        lay("LAY", "Art", true, false, objects)
    }
    const SHAPE: &str = "Top() 1 A(B(4) 3 In() 2) -Hid(5 -6) !Lck(7) 8 Low(Lower())";

    fn at(doc: &Document, name: &str) -> usize {
        doc.layers[0].elements(0).iter().position(|e| e.name.as_deref() == Some(name)).expect("the object")
    }

    #[test]
    fn nesting_a_flattened_layer_gives_it_back() {
        let source = source();
        assert_eq!(shape(&source), SHAPE);
        let doc = open(&source);
        let layer = &doc.layers[0];
        assert_eq!(nested(flattened(&source), layer), source);
        // Every object, those of the hidden and the locked sublayer hidden and locked.
        let seen: Vec<_> = layer.elements(0).iter().rev().map(|e| (e.name.as_deref().unwrap_or(""), e.visible, e.locked)).collect();
        let on = |x| (x, true, false);
        assert_eq!(seen, [on("1"), on("4"), on("3"), on("2"), ("5", false, false), ("6", false, false), ("7", true, true), on("8")]);
    }

    #[test]
    fn sublayers_stay_when_objects_change() {
        let mut doc = open(&source());
        assert_eq!(saved_shape(&doc), SHAPE);
        // An object moved, one deleted (its sublayer stays, empty), and a new one on top.
        let (four, seven) = (at(&doc, "4"), at(&doc, "7"));
        let cell = doc.layers[0].elements_mut(0).expect("a cell");
        cell[four].opacity = 50.0;
        cell.remove(seven);
        cell.push(Element::new(ElementKind::Group(Vec::new())));
        let edited = "Top() new 1 A(B(4) 3 In() 2) -Hid(5 -6) !Lck() 8 Low(Lower())";
        assert_eq!(saved_shape(&doc), edited);
        // And once more, from FireCraft's file.
        let again = crate::open(&crate::save_fireworks_png(&doc).expect("saves"), None).expect("opens");
        assert_eq!(saved_shape(&again), edited);
        let hidden = |d: &Document| d.layers[0].elements(0).iter().filter(|e| !e.visible).count();
        assert_eq!((hidden(&doc), hidden(&again)), (2, 2));
    }

    #[test]
    fn stacking_decides_where_moved_and_new_objects_go() {
        // Brought to the front: the layer's own. A new one between two of a sublayer's: in it.
        let mut doc = open(&source());
        let two = at(&doc, "2");
        let cell = doc.layers[0].elements_mut(0).expect("a cell");
        let e = cell.remove(two);
        cell.push(e);
        let three = at(&doc, "3");
        doc.layers[0].elements_mut(0).expect("a cell").insert(three + 1, Element::new(ElementKind::Group(Vec::new())));
        let shape = saved_shape(&doc);
        assert!(shape.starts_with("2 ") || shape.starts_with("Top() 2 "), "{shape}");
        // (An empty sublayer has no objects to keep its place by: In is now one further up.)
        assert!(shape.contains("A(B(4) new In() 3)"), "{shape}");
        // Every object is still there once.
        for x in ["1", "2", "3", "4", "5", "6", "7", "8"] {
            assert_eq!(shape.matches(x).count(), 1, "{x} in {shape}");
        }
    }

    #[test]
    fn showing_or_unlocking_an_object_opens_its_sublayer() {
        let mut doc = open(&source());
        let (five, seven) = (at(&doc, "5"), at(&doc, "7"));
        let cell = doc.layers[0].elements_mut(0).expect("a cell");
        cell[five].visible = true;
        cell[seven].locked = false;
        assert_eq!(saved_shape(&doc), "Top() 1 A(B(4) 3 In() 2) Hid(5 -6) Lck(7) 8 Low(Lower())");
    }

    #[test]
    fn a_layers_lock_is_its_sublayers_too() {
        // As Fireworks CS writes a locked layer.
        let locked = lay("LAY", "Art", true, true, vec![sub("A", true, true, vec![path(1)]), path(2)]);
        let mut doc = open(&locked);
        assert!(doc.layers[0].locked && doc.layers[0].elements(0).iter().all(|e| !e.locked));
        doc.layers[0].locked = false;
        assert_eq!(saved_shape(&doc), "A(1) 2");
        let mut doc = open(&lay("LAY", "Art", true, false, vec![sub("A", true, false, vec![path(1)]), path(2)]));
        doc.layers[0].locked = true;
        assert_eq!(saved_shape(&doc), "!A(1) 2");
    }

    #[test]
    fn a_page_that_doesnt_match_is_left_alone() {
        let mut layer = open(&source()).layers.remove(0);
        layer.sublayers = None;
        layer.elements_mut(0).expect("a cell").pop();
        let before = layer.clone();
        assign(&mut layer, &source());
        assert_eq!(layer, before);
    }
}
