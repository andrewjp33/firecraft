//! Reading and writing Fireworks CS's sublayers (`LSLv`, docs/fireworks-png.md, "Sublayers").

use firecraft_doc::{Element, Item, Layer, Place, Sublayer, Sublayers, new_sublayer_id};
use firecraft_fwpng::{Node, tree::MAX_DEPTH};

use crate::write::put;

fn cells(layer: &Node) -> &[Node] {
    layer.child("CLL").map(|c| c.children.as_slice()).unwrap_or_default()
}

fn objects(cell: &Node) -> &[Node] {
    cell.child("ELM").map(|e| e.children.as_slice()).unwrap_or_default()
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
        walk(objects(cell), frame, None, false, 0, &mut found);
        let nodes = found.objects.into_iter().map(|(n, _)| n.clone()).collect();
        put(cell, Node::vector("ELM", nodes));
    }
    flat
}

/// A cell's objects (top first), each with its sublayer, and its sublayers.
#[derive(Default)]
struct Found<'a> {
    objects: Vec<(&'a Node, Option<u32>)>,
    sublayers: Vec<Sublayer>,
}

fn walk<'a>(nodes: &'a [Node], frame: usize, parent: Option<u32>, locked_above: bool, depth: usize, out: &mut Found<'a>) {
    // Each sublayer directly in this one, and how many objects came before its end.
    let mut ends = Vec::new();
    for n in nodes {
        if !n.is("LSL") {
            out.objects.push((n, parent));
            continue;
        }
        if depth >= MAX_DEPTH {
            continue;
        }
        // A sublayer is in one frame, and its objects and lock are in its first cell whichever
        // that is (measured in Fireworks CS6); hiding it clears the flags of every frame.
        let cell = cells(n).first();
        let locked = cell.and_then(|c| c.bool_of("LCK")) == Some(true);
        let s = Sublayer {
            visible: n.child("VIF").and_then(|v| v.bool_of("VIS")) != Some(false),
            // Locking a layer locks its sublayers in the file; that isn't a sublayer's own lock.
            locked: locked && !locked_above,
            disclosed: n.bool_of("DIS") != Some(false),
            parent,
            frame,
            node: Some(n.clone()),
            ..Sublayer::new(n.str_of("LNM").unwrap_or("Layer"))
        };
        let (id, at) = (s.id, out.sublayers.len());
        out.sublayers.push(s);
        walk(cell.map(objects).unwrap_or_default(), frame, Some(id), locked_above || locked, depth + 1, out);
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
/// `source`, the layer as Fireworks CS keeps it, so they are hidden and locked with it (`MKBv`
/// doesn't tell). Nothing is done if the two don't match.
pub(crate) fn assign(layer: &mut Layer, source: &Node) {
    if !has_sublayers(source) {
        return;
    }
    let mut frames = Vec::new();
    for (frame, cell) in cells(source).iter().enumerate() {
        let mut found = Found::default();
        walk(objects(cell), frame, None, layer.locked, 0, &mut found);
        let read = layer.cells.get(frame).map(Vec::as_slice).unwrap_or_default();
        let matches = |(e, (n, _)): (&Element, &(&Node, Option<u32>))| e.raw.as_ref().is_some_and(|r| r.tag == n.tag);
        if read.len() != found.objects.len() || !read.iter().rev().zip(&found.objects).all(matches) {
            return;
        }
        frames.push(found);
    }
    let own = new_sublayer_id();
    let mut list = Vec::new();
    for (cell, found) in layer.cells.iter_mut().zip(frames) {
        for (e, (n, sublayer)) in cell.iter_mut().rev().zip(&found.objects) {
            e.place = Some(Place::new(sublayer.unwrap_or(own)));
            e.visible = n.bool_of("VIS") != Some(false);
            e.locked = n.bool_of("LCK") == Some(true);
        }
        list.extend(found.sublayers);
    }
    layer.sublayers = Some(Sublayers { own, list });
    layer.fold();
}

/// `written`, the node of `layer` with all objects in one list, with its sublayers again.
pub(crate) fn nested(mut written: Node, layer: &Layer) -> Node {
    if layer.sublayers.is_none() {
        return written;
    }
    let count = |tag: &str| written.child(tag).map_or(1, |c| c.children.len().max(1));
    let (cells, flags) = (count("CLL"), count("VIF"));
    for (frame, cell) in written.child_mut("CLL").map(|c| c.children.iter_mut()).into_iter().flatten().enumerate() {
        let elements = layer.elements(frame);
        let mut nodes = objects(cell).to_vec();
        nodes.reverse();
        if nodes.len() != elements.len() {
            continue;
        }
        let nest = Nest { layer, elements, nodes, cells, flags };
        let top_first = nest.list(&layer.tree(frame), layer.locked, 1);
        put(cell, Node::vector("ELM", top_first));
    }
    written
}

struct Nest<'a> {
    layer: &'a Layer,
    /// Bottom first, as `nodes`.
    elements: &'a [Element],
    nodes: Vec<Node>,
    /// How many cells and visibility flags the layer has, for a new sublayer's node.
    cells: usize,
    flags: usize,
}

impl Nest<'_> {
    /// The nodes of `items`, top first. `locked`: what they are in is.
    fn list(&self, items: &[Item], locked: bool, depth: usize) -> Vec<Node> {
        let one = |i: &Item| match i {
            Item::Object(i) => self.object(*i),
            Item::Sublayer(id, inside) => self.sublayer(self.layer.sublayer(*id)?, inside, locked, depth),
        };
        items.iter().rev().filter_map(one).collect()
    }

    fn sublayer(&self, s: &Sublayer, inside: &[Item], locked: bool, depth: usize) -> Option<Node> {
        if depth >= MAX_DEPTH {
            return None;
        }
        let locked = locked || s.locked;
        // As Fireworks CS6 writes a new one.
        let mut n = s.node.clone().unwrap_or_else(|| {
            let cell = Node::vector("CEL", vec![Node::bool("LCK", false), Node::vector("ELM", vec![])]);
            Node::vector(
                "LSL",
                vec![
                    Node::bool("BKG", false),
                    Node::bool("URL", false),
                    Node::string("LNM", ""),
                    Node::int("LLL", 1),
                    Node::bool("MSL", false),
                    Node::bool("MCL", !self.layer.shared),
                    Node::bool("DIS", true),
                    Node::vector("CLL", vec![cell; self.cells]),
                    Node::vector("VIF", vec![Node::bool("VIS", true); self.flags]),
                ],
            )
        });
        put(&mut n, Node::string("LNM", &s.name));
        put(&mut n, Node::int("LLL", depth as i64));
        put(&mut n, Node::bool("DIS", s.disclosed));
        for flag in n.child_mut("VIF").into_iter().flat_map(|v| &mut v.children) {
            *flag = Node::bool("VIS", s.visible);
        }
        // (Its first cell: see `walk`.)
        if let Some(cell) = n.child_mut("CLL").and_then(|c| c.children.first_mut()) {
            put(cell, Node::bool("LCK", locked));
            put(cell, Node::vector("ELM", self.list(inside, locked, depth + 1)));
        }
        Some(n)
    }

    /// An object with its own visibility and lock, not those its sublayer gives it.
    fn object(&self, i: usize) -> Option<Node> {
        let (e, mut n) = (self.elements.get(i)?, self.nodes.get(i)?.clone());
        if e.own_visible() && !e.visible {
            n.children.retain(|c| !c.is("VIS"));
        }
        if !e.own_locked() && e.locked {
            put(&mut n, Node::bool("LCK", false));
        }
        Some(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_doc::{Branch, Document, ElementKind};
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
                Node::int("LLL", 0),
                Node::bool("MSL", false),
                Node::bool("MCL", true),
                Node::bool("DIS", true),
                Node::vector("CLL", vec![cell]),
                Node::vector("VIF", vec![Node::bool("VIS", visible)]),
            ],
        )
    }

    /// `layer` with its depth and its sublayers' in `LLLi`, as Fireworks CS writes it.
    fn at_depth(mut layer: Node, depth: i64) -> Node {
        put(&mut layer, Node::int("LLL", depth));
        for n in layer.child_mut("CLL").into_iter().flat_map(|c| &mut c.children).filter_map(|c| c.child_mut("ELM")) {
            for s in n.children.iter_mut().filter(|n| n.is("LSL")) {
                *s = at_depth(s.clone(), depth + 1);
            }
        }
        layer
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

    /// Change the first layer's objects as an edit in the engine does.
    fn edit(doc: &mut Document, f: impl FnOnce(&mut Vec<Element>)) {
        let before = doc.layers.clone();
        f(doc.layers[0].elements_mut(0).expect("a cell"));
        firecraft_doc::settle_sublayers(&mut doc.layers, &before);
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
        at_depth(lay("LAY", "Art", true, false, objects), 0)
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
        edit(&mut doc, |cell| {
            cell[four].opacity = 50.0;
            cell.remove(seven);
            cell.push(Element::new(ElementKind::Group(Vec::new())));
        });
        let edited = "new Top() 1 A(B(4) 3 In() 2) -Hid(5 -6) !Lck() 8 Low(Lower())";
        assert_eq!(saved_shape(&doc), edited);
        // And once more, from FireCraft's file.
        let again = crate::open(&crate::save_fireworks_png(&doc).expect("saves"), None).expect("opens");
        assert_eq!(saved_shape(&again), edited);
        let hidden = |d: &Document| d.layers[0].elements(0).iter().filter(|e| !e.visible).count();
        assert_eq!((hidden(&doc), hidden(&again)), (2, 2));
    }

    /// A sublayer's own settings, and one made in FireCraft, in a document made in FireCraft.
    #[test]
    fn a_new_documents_sublayers_are_saved() {
        let object = |name: &str| {
            let e = Element { name: Some(name.into()), ..Element::new(ElementKind::Group(Vec::new())) };
            Branch::Object(Box::new(e))
        };
        let hidden = Sublayer { visible: false, disclosed: false, ..Sublayer::new("Hid") };
        let locked = Sublayer { locked: true, ..Sublayer::new("Lck") };
        let inner = Branch::Sublayer(Box::new(locked), vec![object("b")]);
        let tree = vec![object("a"), Branch::Sublayer(Box::new(hidden), vec![inner, object("c")])];
        let mut doc = Document::new(50, 50, 72.0, None);
        doc.layers[0].put_tree(0, tree);
        let shape = "-Hid(c !Lck(b)) a";
        assert_eq!(saved_shape(&doc), shape);
        let back = crate::open(&crate::save_fireworks_png(&doc).expect("saves"), None).expect("opens");
        assert_eq!(saved_shape(&back), shape);
        let subs = &back.layers[0].sublayers.as_ref().expect("sublayers").list;
        assert_eq!(subs.iter().map(|s| (s.name.as_str(), s.disclosed)).collect::<Vec<_>>(), [("Hid", false), ("Lck", true)]);
        assert!(back.layers[0].elements(0).iter().skip(1).all(|e| !e.visible));
        // Taken apart again it is an ordinary document.
        let mut flat = doc.clone();
        flat.layers[0].take_tree(0);
        flat.layers[0].put_tree(0, vec![object("a")]);
        assert!(saved(&flat).is_empty());
    }

    /// Fireworks CS6: a sublayer made in the second of two frames has two cells, its objects in the
    /// first.
    #[test]
    fn a_later_frames_sublayer_has_its_objects_in_its_first_cell() {
        let mut doc = Document::new(50, 50, 72.0, None);
        doc.frames = vec![Default::default(); 2];
        doc.layers[0].cells = vec![Vec::new(); 2];
        let object = Branch::Object(Box::new(Element::new(ElementKind::Group(Vec::new()))));
        let hidden = Sublayer { visible: false, ..Sublayer::new("Second") };
        doc.layers[0].put_tree(1, vec![Branch::Sublayer(Box::new(hidden), vec![object])]);
        let pages = saved(&doc);
        let layer = &pages[0].child("LYL").expect("layers").children[0];
        assert!(objects(&cells(layer)[0]).is_empty());
        let sub = &objects(&cells(layer)[1])[0];
        let held: Vec<usize> = cells(sub).iter().map(|c| objects(c).len()).collect();
        assert_eq!(held, [1, 0]);
        assert!(sub.child("VIF").expect("flags").children.iter().all(|f| f.as_bool() == Some(false)));
        let back = crate::open(&crate::save_fireworks_png(&doc).expect("saves"), None).expect("opens");
        assert_eq!(back.layers[0].tree(1).len(), 1);
        let e = &back.layers[0].elements(1)[0];
        assert!(back.layers[0].sublayer_of(e).is_some() && !e.visible);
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
