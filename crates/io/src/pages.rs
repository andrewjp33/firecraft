//! The pages of a Fireworks CS file (docs/fireworks-png.md, "Pages").
//!
//! Fireworks CS writes every page as its own top-level `PDCv` node after `MKBv`. `MKBv` repeats
//! the first normal page for Fireworks MX, and is the page FireCraft opens. When such a file is
//! saved, the other pages go back as they were read, and the open page's `PDCv` is brought up to
//! date from `MKBv`: changed layers are written anew, the others keep Fireworks CS's node.

use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use firecraft_doc::{Document, Layer, Pages};
use firecraft_fwpng::{Node, tree::MAX_DEPTH};

use crate::sublayers::{assign, has_sublayers, nested};
use crate::write::{CS_ROOT_ONLY, put};

/// A layer shared between pages is stored once, in `MKBv > LSMv > LSEv{UIDs, ISPb, LAYv}`; the
/// pages hold `LSAv{UIDs, ISPb}` in its place. FireCraft keeps the `UIDs` in the layer's node to
/// know it again.
const SHARED_ID: &str = "UID";

/// The `LAYv` of a child of a page's `LYLv`: itself, or the shared layer it stands for.
pub(crate) fn page_layer<'a>(n: &'a Node, root: &Node) -> Option<Cow<'a, Node>> {
    if n.is("LAY") {
        return Some(Cow::Borrowed(n));
    }
    let uid = n.str_of(SHARED_ID).filter(|_| n.is("LSA"))?;
    let mut layer = shared_layer(root, uid)?.clone();
    layer.children.push(Node::string(SHARED_ID, uid));
    Some(Cow::Owned(layer))
}

fn shared_layer<'a>(root: &'a Node, uid: &str) -> Option<&'a Node> {
    let mut all = root.child("LSM")?.children.iter();
    all.find(|e| e.str_of(SHARED_ID) == Some(uid))?.child("LAY")
}

fn shared_id(layer: &Layer) -> Option<&str> {
    layer.raw.as_ref()?.str_of(SHARED_ID)
}

/// The pages of a file (`nodes`: its `PDCv` nodes), whose `MKBv` is `root` and was read as
/// `layers`; these learn their sublayers. `None` if `MKBv` holds all there is to save: one page
/// without sublayers.
pub(crate) fn read(nodes: Vec<Node>, root: &Node, layers: &mut [Layer]) -> Option<Pages> {
    // MKBv and its page share their RQNi; the master page never is the one.
    let id = root.u32_of("RQN");
    let current = nodes
        .iter()
        .position(|p| id.is_some() && p.u32_of("RQN") == id)
        .or_else(|| nodes.iter().position(|p| p.bool_of("IMP") != Some(true)))
        .unwrap_or(0);
    // Both list the layers in the same order, apart from where the Web Layer is.
    let is_web = |n: &Node| n.bool_of("URL") == Some(true);
    let listed: Vec<&Node> = nodes.get(current)?.child("LYL").map(|l| l.children.iter().collect()).unwrap_or_default();
    let in_symbols = root.child("MSL").is_some_and(|m| {
        let mut layers = m.children.iter().filter_map(|s| s.child("LYL")).flat_map(|l| &l.children);
        layers.any(has_sublayers)
    });
    if nodes.len() < 2 && !in_symbols && !listed.iter().any(|l| has_sublayers(l)) {
        return None;
    }
    let mut pairs = Vec::new();
    let (web_layers, normal): (Vec<&mut Layer>, Vec<&mut Layer>) = layers.iter_mut().partition(|l| l.web);
    for (web, ours) in [(false, normal), (true, web_layers)] {
        let theirs: Vec<&Node> = listed.iter().copied().filter(|n| is_web(n) == web).collect();
        if ours.len() != theirs.len() {
            continue;
        }
        pairs.extend(ours.into_iter().zip(theirs).filter(|(l, n)| {
            if n.is("LSA") {
                n.str_of(SHARED_ID) == shared_id(l)
            } else {
                n.str_of("LNM") == Some(l.name.as_str())
            }
        }));
    }
    for (layer, n) in &mut pairs {
        let source = n.str_of(SHARED_ID).and_then(|uid| shared_layer(root, uid)).unwrap_or(n);
        assign(layer, source);
    }
    let layers = pairs.into_iter().map(|(l, n)| (l.clone(), n.clone())).collect();
    Some(Pages { nodes, current, layers })
}

/// Every page's `PDCv` node for saving, the open page's from `root` (the `MKBv` just written,
/// its layers in `doc`'s order). Empty for a document without other pages. Also completes
/// `root`, which holds what the pages have in common: shared layers and symbols.
pub(crate) fn write(doc: &Document, root: &mut Node) -> Vec<Node> {
    let made;
    let pages = match doc.pages.as_deref() {
        Some(p) => p,
        None if needs_page(doc) => {
            made = new_page(root);
            &made
        }
        None => return Vec::new(),
    };
    let Some(read) = pages.nodes.get(pages.current) else {
        return pages.nodes.clone();
    };
    let frames = doc.frames.len().max(1) as i64;
    let same_frames = read.int_of("FRC").unwrap_or(1) == frames;
    // (Fireworks CS locks a layer's sublayers with it, so a lock isn't a change of state alone.)
    let same = |layer: &Layer, was: &Layer, cs: &Node| {
        same_content(layer, was)
            && (same_frames || !cs.is("LAY"))
            && (!cs.is("MPL") || same_state(layer, was))
            && (layer.sublayers.is_none() || layer.locked == was.locked)
    };
    let mut left: Vec<&(Layer, Node)> = pages.layers.iter().collect();
    let mut shared_done: Vec<String> = Vec::new();
    let mut written = root.child_mut("LYL").map(|l| std::mem::take(&mut l.children)).unwrap_or_default();
    let mut listed = Vec::with_capacity(written.len());
    for (layer, node) in doc.layers.iter().zip(&mut written) {
        let kept = left
            .iter()
            .position(|(was, cs)| same(layer, was, cs))
            .map(|i| left.remove(i));
        // A copy of a shared layer (Duplicate Layer) is a layer of its own.
        let uid = node.str_of(SHARED_ID).map(str::to_owned).filter(|u| !shared_done.contains(u));
        let mut plain = node.clone();
        plain.children.retain(|c| !c.is(SHARED_ID));
        let store = uid.as_ref().and_then(|u| {
            let all = root.child_mut("LSM")?.children.iter_mut();
            all.into_iter().find(|e| e.str_of(SHARED_ID) == Some(u)).and_then(|e| e.child_mut("LAY"))
        });
        listed.push(match (uid, store) {
            // Shared between pages: the change is for all of them, as in Fireworks CS.
            (Some(uid), Some(store)) => {
                match kept {
                    Some((was, _)) => update_state(store, &plain, layer, was),
                    None => *store = nested(plain.clone(), layer),
                }
                let reference = pages.layers.iter().map(|(_, n)| n).find(|n| n.str_of(SHARED_ID) == Some(&uid));
                let reference = reference.cloned().unwrap_or_else(|| {
                    Node::vector("LSA", vec![Node::string(SHARED_ID, &uid), Node::bool("ISP", false)])
                });
                shared_done.push(uid);
                reference
            }
            _ => {
                *node = plain;
                match kept {
                    Some((was, cs)) if cs.is("LAY") => {
                        let mut cs = cs.clone();
                        update_state(&mut cs, node, layer, was);
                        cs
                    }
                    Some((_, cs)) if cs.is("MPL") => cs.clone(),
                    _ => nested(node.clone(), layer),
                }
            }
        });
    }
    put(root, Node::vector("LYL", written));
    let mut page = read.clone();
    // Fireworks CS writes FRCi twice.
    for n in [&mut *root, &mut page] {
        n.children.iter_mut().filter(|c| c.is("FRC")).for_each(|c| *c = Node::int("FRC", frames));
    }
    for tag in ["XLC", "YLC", "WID", "HIT", "RES", "RSU", "BGC", "EXP"] {
        if let Some(n) = root.child(tag) {
            put(&mut page, n.clone());
        }
    }
    put(&mut page, Node::vector("LYL", listed));
    let mut nodes = pages.nodes.clone();
    if let Some(n) = nodes.get_mut(pages.current) {
        *n = page;
    }
    keep_symbols(doc, root, &nodes);
    nodes
}

/// Whether the document has what only Fireworks CS's copy of a page (`PDCv`) can hold.
pub(crate) fn needs_page(doc: &Document) -> bool {
    let in_symbols = doc.symbols.iter().flat_map(|s| &s.layers);
    doc.pages.is_some() || doc.layers.iter().chain(in_symbols).any(|l| l.sublayers.is_some())
}

/// The page of a document that has none from a file, and `root`'s fields that tell Fireworks CS
/// to read it, with the values Fireworks CS6 writes in a new document.
fn new_page(root: &mut Node) -> Pages {
    // An id for each, from the document itself: the same document gives the same file.
    let id = |salt: u64| {
        let mut h = DefaultHasher::new();
        (salt, root.to_bytes()).hash(&mut h);
        let a = h.finish();
        a.hash(&mut h);
        (a, h.finish())
    };
    let uuid = |salt| {
        let (a, b) = id(salt);
        let (x, y, z) = ((a >> 32) as u32, (a >> 16) as u16, a as u16 & 0xfff);
        format!("{x:08x}-{y:04x}-4{z:03x}-{:04x}-{:012x}", (b >> 48) as u16 & 0x3fff | 0x8000, b & 0xffff_ffff_ffff)
    };
    let (random, ids) = (id(0).0 as u32 & 0x7fff_ffff, (uuid(1), uuid(2)));
    let version = [Node::int("VRS", 10), Node::int("VRM", 1)];
    let common = |id: &str| [Node::bool("IMP", false), Node::bool("PIL", false), Node::string("PID", id), Node::vector("LSM", vec![])];
    root.children.retain(|c| !CS_ROOT_ONLY.iter().any(|t| c.is(t)));
    put(root, Node::int("RQN", i64::from(random)));
    let mut page = root.clone();
    page.tag = *b"PDC";
    page.children.retain(|c| !["MSL", "GRD", "FCM", "FCP", "FCT"].iter().any(|t| c.is(t)));
    let named = [Node::string("PGN", "Page 1")].into_iter().chain(common(&ids.1));
    insert_before_layers(&mut page, named);
    page.children.splice(0..0, version.clone());
    insert_before_layers(root, common(&ids.0).into_iter().chain([Node::bool("ILL", false)]));
    root.children.splice(0..0, version);
    Pages { nodes: vec![page], current: 0, layers: Vec::new() }
}

fn insert_before_layers(root: &mut Node, nodes: impl IntoIterator<Item = Node>) {
    let at = root.children.iter().position(|c| c.is("LYL")).unwrap_or(root.children.len());
    root.children.splice(at..at, nodes);
}

/// The same objects (the layer's name, visibility, lock and disclosure aside).
fn same_content(a: &Layer, b: &Layer) -> bool {
    (a.web, a.shared, shared_id(a)) == (b.web, b.shared, shared_id(b)) && a.sublayers == b.sublayers && a.cells == b.cells
}

fn same_state(a: &Layer, b: &Layer) -> bool {
    (&a.name, a.visible, &a.frame_visible, a.locked) == (&b.name, b.visible, &b.frame_visible, b.locked)
}

/// Bring `cs`, the node of a layer with unchanged objects, up to date with the layer's name and
/// state as `written`.
fn update_state(cs: &mut Node, written: &Node, now: &Layer, was: &Layer) {
    let mut tags = vec!["LNM", "DIS"];
    if (now.visible, &now.frame_visible) != (was.visible, &was.frame_visible) {
        tags.push("VIF");
    }
    for tag in tags {
        if let Some(n) = written.child(tag) {
            put(cs, n.clone());
        }
    }
    if now.locked != was.locked {
        for cell in cs.child_mut("CLL").map(|c| c.children.iter_mut()).into_iter().flatten() {
            put(cell, Node::bool("LCK", now.locked));
        }
    }
}

/// Symbols are stored once for all pages: put back the ones deleted here that other pages (or
/// shared layers, or kept symbols) still use.
fn keep_symbols(doc: &Document, root: &mut Node, pages: &[Node]) {
    let mut wanted = Vec::new();
    pages.iter().chain(root.child("LSM")).for_each(|n| used_symbols(n, &mut wanted, 0));
    let original = doc.raw.as_ref().and_then(|r| r.child("MSL")).map(|m| m.children.as_slice()).unwrap_or_default();
    let mut symbols = root.child("MSL").map(|m| m.children.clone()).unwrap_or_default();
    while let Some(id) = wanted.pop() {
        if symbols.iter().any(|s| s.u32_of("MSN") == Some(id)) {
            continue;
        }
        if let Some(s) = original.iter().find(|s| s.u32_of("MSN") == Some(id)) {
            used_symbols(s, &mut wanted, 0);
            symbols.push(s.clone());
        }
    }
    // Fireworks CS writes MSLv (empty without symbols) before ZSLv.
    if root.child("MSL").is_none() {
        let before = |c: &Node| ["ZSL", "PAT", "EXP", "MNF", "LYL"].iter().any(|t| c.is(t));
        let at = root.children.iter().position(before).unwrap_or(root.children.len());
        root.children.insert(at, Node::vector("MSL", Vec::new()));
    }
    put(root, Node::vector("MSL", symbols));
}

fn used_symbols(n: &Node, out: &mut Vec<u32>, depth: usize) {
    if n.is("ALS") {
        out.extend(n.u32_of("MSN"));
    }
    if depth < MAX_DEPTH {
        n.children.iter().for_each(|c| used_symbols(c, out, depth + 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_doc::{Bitmap, Element, ElementKind, Symbol};
    use firecraft_fwpng::FwPng;
    use firecraft_raster::{Rgba, RgbaImage};

    fn bitmap(x: i64, shade: u8) -> Element {
        // Two colours: a picture of one is stored without a tile.
        let mut image = RgbaImage::new(20, 10, Rgba::new(shade, 0, 0, 255));
        image.set(3, 4, Rgba::WHITE);
        Element::new(ElementKind::Bitmap(Bitmap { x, y: 5, image }))
    }

    fn layer(name: &str, elements: Vec<Element>) -> Layer {
        Layer { cells: vec![elements], ..Layer::new(name) }
    }

    fn list(n: &Node) -> &[Node] {
        n.child("LYL").map(|l| l.children.as_slice()).unwrap_or_default()
    }

    fn elements(lay: &mut Node) -> &mut Vec<Node> {
        let cell = lay.child_mut("CLL").and_then(|c| c.children.first_mut()).expect("a cell");
        &mut cell.child_mut("ELM").expect("elements").children
    }

    /// A file as Fireworks CS writes one with a master page, the page MKBv shows and a third
    /// one. The shown page has a master page layer, "Art" (an object and the sublayer "Sub")
    /// and "Shared", which the third page has too; that one uses symbol 7.
    fn file() -> Vec<u8> {
        let mut doc = Document::new(100, 80, 72.0, Some(Rgba::WHITE));
        let web = doc.layers.pop().expect("the Web Layer");
        doc.layers = vec![
            layer("Master Page Layer", vec![bitmap(0, 10)]),
            layer("Art", vec![bitmap(20, 20), bitmap(40, 30)]),
            layer("Shared", vec![bitmap(60, 40)]),
            web,
        ];
        doc.symbols = std::sync::Arc::new(vec![Symbol {
            id: 7,
            name: "Star".into(),
            kind: firecraft_doc::SymbolKind::Graphic,
            layers: vec![layer("Layer 1", vec![bitmap(0, 50)])],
            frames: 1,
            nine: None,
            raw: None,
        }]);
        let (mut root, tiles) = crate::fireworks_tree(&doc);
        root.children.retain(|c| !c.is("FCT"));
        root.children.splice(0..0, [Node::int("VRS", 10), Node::int("VRM", 1), Node::int("RQN", 22)]);
        let page = |rqn: i64, name: &str, master: bool, layers: Vec<Node>| {
            let mut p = root.clone();
            p.tag = *b"PDC";
            p.children.retain(|c| !c.is("MSL"));
            put(&mut p, Node::int("RQN", rqn));
            p.children.push(Node::string("PGN", name));
            p.children.push(Node::bool("IMP", master));
            put(&mut p, Node::vector("LYL", layers));
            p
        };
        let [master, art, shared, web] = list(&root) else { panic!("four layers") };
        let reference = Node::vector("LSA", vec![Node::string("UID", "u-1"), Node::bool("ISP", false)]);
        // Art's lower object is in a sublayer (top first on disk).
        let mut sub = art.clone();
        sub.tag = *b"LSL";
        put(&mut sub, Node::string("LNM", "Sub"));
        elements(&mut sub).remove(0);
        let mut nested = art.clone();
        *elements(&mut nested).last_mut().expect("an object") = sub;
        let link = Node::vector("MPL", vec![Node::string("PID", "m"), Node::bool("DIS", false), Node::string("LNM", "Master Page Layer")]);
        let instance = Node::vector("ALS", vec![Node::int("MSN", 7)]);
        let mut other = art.clone();
        elements(&mut other).push(instance);
        let pages = [
            page(11, "Master", true, vec![master.clone(), web.clone()]),
            page(22, "Home", false, vec![link, nested, reference.clone(), web.clone()]),
            page(33, "About", false, vec![other, reference.clone(), web.clone()]),
        ];
        let entry = Node::vector("LSE", vec![Node::string("UID", "u-1"), Node::bool("ISP", true), shared.clone()]);
        let mkb = vec![web.clone(), master.clone(), art.clone(), reference];
        root.children.push(Node::vector("LSM", vec![entry]));
        put(&mut root, Node::vector("LYL", mkb));
        let flat = crate::export_png(&doc).expect("a picture");
        FwPng::assemble(&flat, &root, &pages, None, &tiles, &[]).expect("a file").to_bytes()
    }

    fn open(bytes: &[u8]) -> Document {
        crate::open(bytes, None).expect("opens")
    }

    /// `doc` saved: its `MKBv`, its pages, and that every tile they refer to is in the file.
    fn saved(doc: &Document) -> (Node, Vec<Node>) {
        let fw = FwPng::read(&crate::save_fireworks_png(doc).expect("saves")).expect("reads");
        let (root, pages) = (fw.tree().expect("tree").expect("a document"), fw.pages().expect("pages"));
        let tiles = fw.tiles().expect("tiles");
        fn ids(n: &Node, out: &mut Vec<u32>) {
            out.extend(n.u32_of("TID"));
            n.children.iter().for_each(|c| ids(c, out));
        }
        let mut all = Vec::new();
        pages.iter().chain([&root]).for_each(|n| ids(n, &mut all));
        let missing: Vec<&u32> = all.iter().filter(|id| !tiles.contains_key(id)).collect();
        assert!(!all.is_empty() && missing.is_empty(), "missing tiles {missing:x?} of {all:x?}");
        (root, pages)
    }

    fn names(page: &Node) -> Vec<(&str, &str)> {
        list(page).iter().map(|l| (l.tag_str(), l.str_of("LNM").unwrap_or(""))).collect()
    }

    const HOME: [(&str, &str); 4] = [("MPL", "Master Page Layer"), ("LAY", "Art"), ("LSA", ""), ("LAY", "Web Layer")];

    #[test]
    fn saving_keeps_every_page() {
        let bytes = file();
        let before = FwPng::read(&bytes).expect("reads").pages().expect("pages");
        let doc = open(&bytes);
        // The page MKBv shows, with the layer it shares.
        let shown: Vec<&str> = doc.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(shown, ["Master Page Layer", "Art", "Shared", "Web Layer"]);
        assert_eq!(doc.layers[2].elements(0).len(), 1, "the shared layer's object");
        let (root, after) = saved(&doc);
        assert_eq!(after.len(), 3);
        assert_eq!((&after[0], &after[2]), (&before[0], &before[2]), "other pages as they were");
        assert_eq!(list(&after[1]), list(&before[1]), "unchanged layers as they were");
        assert!(root.child("VRS").is_some(), "Fireworks CS needs it to read the pages");
        // Again from FireCraft's own file.
        let again = open(&crate::save_fireworks_png(&doc).expect("saves"));
        assert_eq!(again.render(0), doc.render(0));
        assert_eq!(saved(&again).1, after);
    }

    #[test]
    fn an_edited_layer_reaches_its_page_and_the_rest_keep_theirs() {
        let mut doc = open(&file());
        doc.layers[1].elements_mut(0).expect("a cell").push(bitmap(70, 99));
        let (_, pages) = saved(&doc);
        assert_eq!(names(&pages[1]), HOME);
        let mut art = list(&pages[1])[1].clone();
        let kinds: Vec<&str> = elements(&mut art).iter().map(Node::tag_str).collect();
        assert_eq!(kinds, ["IMG", "IMG", "LSL"], "the new object on top, the sublayer still there");
        assert_eq!(names(&pages[2]).len(), 3);
        // Objects of a changed master page layer become the page's own.
        doc.layers[0].elements_mut(0).expect("a cell").push(bitmap(70, 99));
        assert_eq!(names(&saved(&doc).1[1])[0], ("LAY", "Master Page Layer"));
    }

    #[test]
    fn a_layers_name_and_visibility_leave_its_sublayers() {
        let mut doc = open(&file());
        doc.layers[1].name = "Drawing".into();
        doc.layers[1].visible = false;
        let (_, pages) = saved(&doc);
        let mut art = list(&pages[1])[1].clone();
        assert_eq!(art.str_of("LNM"), Some("Drawing"));
        assert_eq!(art.child("VIF").and_then(|v| v.bool_of("VIS")), Some(false));
        assert!(elements(&mut art).iter().any(|n| n.is("LSL")));
    }

    #[test]
    fn an_edited_shared_layer_changes_on_every_page() {
        let mut doc = open(&file());
        doc.layers[2].elements_mut(0).expect("a cell").push(bitmap(70, 99));
        // Its copy is a layer of its own.
        let copy = doc.layers[2].clone();
        doc.layers.insert(3, copy);
        let (root, pages) = saved(&doc);
        let mut shared = root.child("LSM").and_then(|m| m.children[0].child("LAY")).expect("the shared layer").clone();
        assert_eq!(elements(&mut shared).len(), 2);
        let kinds: Vec<&str> = list(&pages[1]).iter().map(Node::tag_str).collect();
        assert_eq!(kinds, ["MPL", "LAY", "LSA", "LAY", "LAY"]);
        assert_eq!(names(&pages[2])[1].0, "LSA");
        let back = open(&crate::save_fireworks_png(&doc).expect("saves"));
        assert_eq!(back.render(0), doc.render(0));
    }

    #[test]
    fn a_deleted_symbol_stays_for_the_page_using_it() {
        let mut doc = open(&file());
        doc.symbols = Default::default();
        let (root, _) = saved(&doc);
        let kept = root.child("MSL").and_then(|m| m.children.first()).and_then(|s| s.u32_of("MSN"));
        assert_eq!(kept, Some(7));
    }

    #[test]
    fn one_page_is_saved_without_pages() {
        let fw = FwPng::read(&file()).expect("reads");
        let (root, pages, tiles) = (fw.tree().expect("tree").expect("a document"), fw.pages().expect("pages"), fw.tiles().expect("tiles"));
        let tiles: Vec<_> = tiles.into_values().collect();
        let flat = crate::export_png(&open(&file())).expect("a picture");
        let one = FwPng::assemble(&flat, &root, &pages[2..], None, &tiles, &[]).expect("a file").to_bytes();
        let (root, pages) = saved(&open(&one));
        assert!(pages.is_empty() && root.child("VRS").is_none());
    }
}
