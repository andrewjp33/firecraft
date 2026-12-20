//! The pages of a Fireworks CS file (docs/fireworks-png.md, "Pages").
//!
//! Fireworks CS writes every page as its own top-level `PDCv` node after `MKBv`. `MKBv` repeats
//! the first normal page for Fireworks MX, and is the page a file opens with; the others are read
//! when they are first shown ([`show_page`]). On saving, pages that haven't been shown go back as
//! they were read; the others are written, except that a layer still as it was read keeps
//! Fireworks CS's node.

use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use firecraft_doc::{Document, Layer, Page, PageContent, Pages};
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
/// without sublayers or a name of its own.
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
    let named = nodes.get(current).and_then(|n| n.str_of("PGN")).is_some_and(|n| n != "Page 1");
    if nodes.len() < 2 && !named && !in_symbols && !listed.iter().any(|l| has_sublayers(l)) {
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
        // The master page's objects are edited there.
        layer.locked |= n.is("MPL");
    }
    let layers = pairs.into_iter().map(|(l, n)| (l.clone(), n.clone())).collect();
    let mut list: Vec<Page> = nodes
        .into_iter()
        .enumerate()
        .map(|(i, n)| Page {
            master: n.bool_of("IMP") == Some(true),
            node: Some(n.clone()),
            ..Page::new(n.str_of("PGN").map_or_else(|| format!("Page {}", i + 1), str::to_owned))
        })
        .collect();
    if let Some(p) = list.get_mut(current) {
        p.layers = layers;
    }
    let common = root.children.iter().filter(|c| COMMON.iter().any(|t| c.is(t))).cloned().collect();
    Some(Pages { list, current, common: Some(Node::vector("MKB", common)), shared: Vec::new() })
}

/// The fields of `MKBv` that belong to no page (in Fireworks CS6's files only `MKBv` has them, or
/// its own values).
const COMMON: [&str; 10] = ["VRS", "VRM", "MSL", "ZSL", "IMP", "PIL", "PID", "LSM", "ILL", "GRD"];

/// The layers shared between pages as they are now: last changed on page shown, or before it.
fn shared_now(doc: &Document, pages: &Pages) -> Vec<(String, Layer)> {
    let mut all = pages.shared.clone();
    for l in &doc.layers {
        let Some(uid) = shared_id(l) else { continue };
        match all.iter_mut().find(|(u, _)| u == uid) {
            Some((_, was)) => *was = l.clone(),
            None => all.push((uid.to_owned(), l.clone())),
        }
    }
    all
}

/// What page `i` holds, and its layers as read with Fireworks CS's nodes. Layers it shares with
/// other pages, and the master page's, are as they are there now.
fn content(doc: &Document, pages: &Pages, i: usize) -> Option<(PageContent, Vec<(Layer, Node)>)> {
    let page = pages.list.get(i)?;
    let (mut content, mut layers) = if i == pages.current {
        (doc.page_content(), page.layers.clone())
    } else {
        match (&page.content, &page.node) {
            (Some(c), _) => (c.clone(), page.layers.clone()),
            (None, Some(n)) => load(doc, pages, n),
            (None, None) => (PageContent::blank(doc), Vec::new()),
        }
    };
    if i != pages.current {
        for (uid, now) in shared_now(doc, pages) {
            if let Some(l) = content.layers.iter_mut().find(|l| shared_id(l) == Some(uid.as_str())) {
                *l = now;
            }
        }
    }
    if !page.master
        && let Some((was, n)) = layers.iter_mut().find(|(_, n)| n.is("MPL"))
        && let Some(l) = content.layers.iter_mut().find(|l| same_content(l, was) && same_state(l, was))
        && let Some(now) = master_layer(doc, pages, n)
    {
        *l = Layer { disclosed: l.disclosed, ..now };
        *was = l.clone();
    }
    Some((content, layers))
}

/// Read a page from its node.
fn load(doc: &Document, pages: &Pages, node: &Node) -> (PageContent, Vec<(Layer, Node)>) {
    let none = Node::vector("MKB", Vec::new());
    let common = pages.common.as_ref().unwrap_or(&none);
    let mut root = node.clone();
    root.tag = *b"MKB";
    root.children.retain(|c| !c.is("PGN") && !CS_ROOT_ONLY.iter().any(|t| c.is(t)));
    let mut layers = Vec::new();
    for n in node.child("LYL").map(|l| l.children.as_slice()).unwrap_or_default() {
        let read = match page_layer(n, common) {
            Some(l) => crate::read::read_page_layers(doc, &root, &[l.into_owned()]).pop(),
            None if n.is("MPL") => master_layer(doc, pages, n),
            None => None,
        };
        layers.extend(read.map(|l| (l, n.clone())));
    }
    let content = crate::read::page_content(&root, layers.iter().map(|(l, _)| l.clone()).collect());
    (content, layers)
}

/// The layer in which a page shows the master page's objects (`link`: its `MPLv`): all of them,
/// as Fireworks CS6 puts them into `MKBv`. Locked: they are edited on the master page.
fn master_layer(doc: &Document, pages: &Pages, link: &Node) -> Option<Layer> {
    let i = pages.list.iter().position(|p| p.master)?;
    let (master, _) = content(doc, pages, i)?;
    let elements = master.layers.iter().filter(|l| !l.web).flat_map(|l| {
        let shown = l.visible_in(0);
        l.elements(0).iter().cloned().map(move |mut e| {
            e.visible &= shown;
            e.place = None;
            e
        })
    });
    let mut layer = Layer::new(link.str_of("LNM").unwrap_or("Master Page Layer"));
    layer.cells = vec![elements.collect()];
    (layer.shared, layer.locked) = (true, true);
    Some(layer)
}

/// `doc` as it is with page `i` shown.
pub fn page_view(doc: &Document, i: usize) -> Option<Document> {
    let mut view = doc.clone();
    view.set_page_content(content(doc, doc.pages.as_deref()?, i)?.0);
    Some(view)
}

/// The page whose picture the file shows.
pub(crate) fn first_page(doc: &Document) -> Cow<'_, Document> {
    let first = doc.pages.as_deref().filter(|p| p.first() != p.current).map(Pages::first);
    first.and_then(|i| page_view(doc, i)).map_or(Cow::Borrowed(doc), Cow::Owned)
}

/// Show page `i`.
pub fn show_page(doc: &mut Document, i: usize) {
    let Some(pages) = doc.pages.clone().filter(|p| p.current != i) else { return };
    let Some((new, layers)) = content(doc, &pages, i) else { return };
    let mut pages = Arc::unwrap_or_clone(pages);
    pages.shared = shared_now(doc, &pages);
    let old = pages.current;
    if let Some(p) = pages.list.get_mut(old) {
        p.content = Some(doc.page_content());
    }
    if let Some(p) = pages.list.get_mut(i) {
        (p.content, p.layers) = (None, layers);
    }
    pages.current = i;
    doc.pages = Some(Arc::new(pages));
    doc.set_page_content(new);
}

/// Add `page` (made with [`Page::new`]; without `content`: an empty page like the one shown, with
/// the master page's layer if there is one) at position `at`. It isn't shown yet.
pub fn add_page(doc: &mut Document, at: usize, mut page: Page) {
    let mut pages = doc.pages.take().map(Arc::unwrap_or_clone).unwrap_or_else(|| one_page(doc));
    if page.content.is_none() && page.node.is_none() {
        let mut new = PageContent::blank(doc);
        if let Some(master) = pages.list.iter().find(|p| p.master).and_then(|p| p.node.as_ref()?.str_of("PID")) {
            let link = Node::vector(
                "MPL",
                vec![
                    Node::string("PID", master),
                    Node::bool("DIS", false),
                    Node::string("LNM", "Master Page Layer"),
                    Node::vector("VIF", vec![]),
                ],
            );
            if let Some(l) = master_layer(doc, &pages, &link) {
                new.layers.insert(0, l.clone());
                new.current_layer = 1;
                page.layers.push((l, link));
            }
        }
        page.content = Some(new);
    }
    let at = at.min(pages.list.len());
    pages.list.insert(at, page);
    if at <= pages.current {
        pages.current += 1;
    }
    doc.pages = Some(Arc::new(pages));
}

/// Remove page `i`, which isn't the one shown. The master page takes its objects with it from the
/// other pages, as in Fireworks CS6.
pub fn remove_page(doc: &mut Document, i: usize) {
    let Some(mut pages) = doc.pages.take().map(Arc::unwrap_or_clone) else { return };
    if i < pages.list.len() && i != pages.current {
        let gone = pages.list.remove(i);
        if i < pages.current {
            pages.current -= 1;
        }
        if gone.master {
            let current = pages.current;
            for (k, p) in pages.list.iter_mut().enumerate() {
                let Some(at) = p.layers.iter().position(|(_, n)| n.is("MPL")) else {
                    if let Some(l) = p.node.as_mut().and_then(|n| n.child_mut("LYL")) {
                        l.children.retain(|c| !c.is("MPL"));
                    }
                    continue;
                };
                let (was, _) = p.layers.remove(at);
                let drop_from = |layers: &mut Vec<Layer>, now: &mut usize| {
                    if let Some(at) = layers.iter().position(|l| same_content(l, &was) && same_state(l, &was)) {
                        layers.remove(at);
                        *now = now.saturating_sub(usize::from(at < *now));
                    }
                };
                if k == current {
                    drop_from(&mut doc.layers, &mut doc.current_layer);
                } else if let Some(c) = &mut p.content {
                    drop_from(&mut c.layers, &mut c.current_layer);
                }
            }
        }
    }
    doc.pages = Some(Arc::new(pages));
}

/// The pages of a document that has only the one shown.
fn one_page(_doc: &Document) -> Pages {
    let page = Page::new(firecraft_doc::names::local_numbered("Page {n}", 1));
    Pages { list: vec![page], current: 0, common: None, shared: Vec::new() }
}

/// The file's `MKBv` and every page's `PDCv` node. `page_root` writes a page's `MKBv`, with the
/// symbols for the one the file gets.
pub(crate) fn write(doc: &Document, page_root: &mut dyn FnMut(&Document, bool) -> Node) -> (Node, Vec<Node>) {
    let made;
    let pages = match doc.pages.as_deref() {
        Some(p) => p,
        None => {
            made = one_page(doc);
            &made
        }
    };
    let first = pages.first();
    let empty = Node::vector("MKB", Vec::new());
    let common = pages.common.as_ref().unwrap_or(&empty);
    let mut shared = Shared { list: common.child("LSM").cloned().unwrap_or_else(|| Node::vector("LSM", vec![])), done: Vec::new() };
    let (mut main, mut nodes) = (None, Vec::with_capacity(pages.list.len()));
    for (i, page) in pages.list.iter().enumerate() {
        // Never shown: all of it is in its node.
        if i != first
            && i != pages.current
            && page.content.is_none()
            && let Some(n) = &page.node
            && n.child("PID").is_some()
        {
            let mut n = n.clone();
            put(&mut n, Node::string("PGN", &page.name));
            nodes.push(n);
            continue;
        }
        let Some((content, layers)) = content(doc, pages, i) else { continue };
        let mut view = doc.clone();
        view.set_page_content(content);
        let mut root = page_root(&view, i == first);
        nodes.push(page_node(&view, page, &layers, &mut root, &mut shared, common, i));
        if i == first {
            main = Some(root);
        }
    }
    let mut root = main.unwrap_or_else(|| page_root(doc, true));
    // `MKBv` and its page share their RQNi.
    if let Some(id) = nodes.get(first).and_then(|n| n.child("RQN")) {
        put(&mut root, id.clone());
    }
    complete(&mut root, common, shared.list);
    keep_symbols(doc, common, &mut root, &nodes);
    (root, nodes)
}

/// The layers shared between pages (`LSMv`), and the ids of those brought up to date.
struct Shared {
    list: Node,
    done: Vec<String>,
}

/// An id and a random number, from the content: the same document gives the same file.
fn made_ids(of: &Node, salt: usize) -> (String, i64) {
    let mut h = DefaultHasher::new();
    (salt, of.to_bytes()).hash(&mut h);
    let a = h.finish();
    a.hash(&mut h);
    let b = h.finish();
    b.hash(&mut h);
    let (x, y, z) = ((a >> 32) as u32, (a >> 16) as u16, a as u16 & 0xfff);
    let id = format!("{x:08x}-{y:04x}-4{z:03x}-{:04x}-{:012x}", (b >> 48) as u16 & 0x3fff | 0x8000, b & 0xffff_ffff_ffff);
    (id, i64::from(h.finish() as u32 & 0x7fff_ffff))
}

/// Give `root`, a page's `MKBv`, what Fireworks CS keeps there for all pages, with the values
/// Fireworks CS6 writes in a new document where there are none.
fn complete(root: &mut Node, common: &Node, shared: Node) {
    let id = made_ids(root, usize::MAX).0;
    let or = |n: Node| common.child(n.tag_str()).cloned().unwrap_or(n);
    let before_layers = [
        or(Node::bool("IMP", false)),
        or(Node::bool("PIL", false)),
        or(Node::string("PID", &id)),
        shared,
        or(Node::bool("ILL", false)),
    ];
    for n in before_layers {
        match root.child(n.tag_str()) {
            Some(_) => put(root, n),
            None => insert_before(root, &["LYL"], n),
        }
    }
    for n in [Node::int("VRM", 1), Node::int("VRS", 10)].map(or) {
        if root.child(n.tag_str()).is_none() {
            root.children.insert(0, n);
        }
    }
    if root.child("ZSL").is_none()
        && let Some(n) = common.child("ZSL")
    {
        insert_before(root, &["PAT", "EXP", "MNF", "LYL"], n.clone());
    }
    if root.child("GRD").is_none() {
        root.children.extend(common.child("GRD").cloned());
    }
}

fn insert_before(root: &mut Node, tags: &[&str], n: Node) {
    let at = root.children.iter().position(|c| tags.iter().any(|t| c.is(t))).unwrap_or(root.children.len());
    root.children.insert(at, n);
}

/// A page's `PDCv` (`page`, position `i`; `layers`: its layers as read) from its `MKBv` just
/// written, with its layers in `doc`'s order.
fn page_node(doc: &Document, page: &Page, layers: &[(Layer, Node)], root: &mut Node, shared: &mut Shared, common: &Node, i: usize) -> Node {
    let (id, random) = made_ids(root, i);
    let mut read = page.node.clone().unwrap_or_else(|| {
        let mut n = root.clone();
        n.tag = *b"PDC";
        n.children.retain(|c| !["RQN", "FCM", "FCP", "FCT"].iter().chain(&COMMON).any(|t| c.is(t)));
        for c in [Node::string("PGN", ""), Node::bool("IMP", false), Node::bool("PIL", false), Node::vector("LSM", vec![])] {
            insert_before(&mut n, &["LYL"], c);
        }
        let version = [Node::int("VRS", 10), Node::int("VRM", 1)];
        n.children.splice(0..0, version.map(|v| common.child(v.tag_str()).cloned().unwrap_or(v)));
        n
    });
    if read.child("PID").is_none() {
        insert_before(&mut read, &["LSM", "LYL"], Node::string("PID", &id));
    }
    if read.child("RQN").is_none() {
        insert_before(&mut read, &["XLC", "WID", "LYL"], Node::int("RQN", random));
    }
    put(&mut read, Node::string("PGN", &page.name));
    put(&mut read, Node::bool("IMP", page.master));
    let frames = doc.frames.len().max(1) as i64;
    let same_frames = read.int_of("FRC").unwrap_or(1) == frames;
    // (Fireworks CS locks a layer's sublayers with it, so a lock isn't a change of state alone.)
    let same = |layer: &Layer, was: &Layer, cs: &Node| {
        same_content(layer, was)
            && (same_frames || !cs.is("LAY"))
            && (!cs.is("MPL") || same_state(layer, was))
            && (layer.sublayers.is_none() || layer.locked == was.locked)
    };
    let mut left: Vec<&(Layer, Node)> = layers.iter().collect();
    let mut here: Vec<String> = Vec::new();
    let mut written = root.child_mut("LYL").map(|l| std::mem::take(&mut l.children)).unwrap_or_default();
    let mut listed = Vec::with_capacity(written.len());
    for (layer, node) in doc.layers.iter().zip(&mut written) {
        let kept = left
            .iter()
            .position(|(was, cs)| same(layer, was, cs))
            .map(|i| left.remove(i));
        // A copy of a shared layer (Duplicate Layer) is a layer of its own.
        let uid = node.str_of(SHARED_ID).map(str::to_owned).filter(|u| !here.contains(u));
        let mut plain = node.clone();
        plain.children.retain(|c| !c.is(SHARED_ID));
        let store = uid.as_ref().and_then(|u| {
            let all = shared.list.children.iter_mut();
            all.into_iter().find(|e| e.str_of(SHARED_ID) == Some(u)).and_then(|e| e.child_mut("LAY"))
        });
        listed.push(match (uid, store) {
            // Shared between pages: the change is for all of them, as in Fireworks CS.
            (Some(uid), Some(store)) => {
                match kept {
                    // (Another page's is the same layer.)
                    _ if shared.done.contains(&uid) => {}
                    Some((was, _)) => update_state(store, &plain, layer, was),
                    None => *store = nested(plain.clone(), layer),
                }
                shared.done.push(uid.clone());
                let reference = layers.iter().map(|(_, n)| n).find(|n| n.str_of(SHARED_ID) == Some(&uid));
                let reference = reference.cloned().unwrap_or_else(|| {
                    Node::vector("LSA", vec![Node::string(SHARED_ID, &uid), Node::bool("ISP", false)])
                });
                here.push(uid);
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
    let mut page = read;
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
    page
}

/// Whether the document has what only Fireworks CS's copy of a page (`PDCv`) can hold.
pub(crate) fn needs_page(doc: &Document) -> bool {
    let in_symbols = doc.symbols.iter().flat_map(|s| &s.layers);
    doc.pages.is_some() || doc.layers.iter().chain(in_symbols).any(|l| l.sublayers.is_some())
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
fn keep_symbols(doc: &Document, common: &Node, root: &mut Node, pages: &[Node]) {
    let mut wanted = Vec::new();
    pages.iter().chain(root.child("LSM")).for_each(|n| used_symbols(n, &mut wanted, 0));
    let original = common.child("MSL").or_else(|| doc.raw.as_ref()?.child("MSL")).map(|m| m.children.as_slice()).unwrap_or_default();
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
            p.children.push(Node::string("PID", &format!("page-{rqn}")));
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

    fn shown(doc: &Document) -> Vec<String> {
        doc.layers.iter().map(|l| format!("{} {}", l.name, l.elements(0).len())).collect()
    }

    #[test]
    fn every_page_can_be_shown_and_edited() {
        let bytes = file();
        let before = FwPng::read(&bytes).expect("reads").pages().expect("pages");
        let mut doc = open(&bytes);
        let picture = doc.render(0);
        // The third page, read now; then back: as it was.
        show_page(&mut doc, 2);
        assert_eq!(shown(&doc), ["Art 3", "Shared 1", "Web Layer 0"]);
        let (root, pages) = saved(&doc);
        assert_eq!(list(&pages[2]), list(&before[2]), "shown, not changed");
        assert_eq!(root.int_of("RQN"), Some(22), "MKBv stays the first normal page's");
        // Change it, and the layer it shares with the first one.
        doc.layers[0].elements_mut(0).expect("a cell").push(bitmap(70, 99));
        doc.layers[1].elements_mut(0).expect("a cell").push(bitmap(80, 98));
        let saved_file = open(&crate::save_fireworks_png(&doc).expect("saves"));
        assert_eq!(shown(&saved_file), ["Master Page Layer 1", "Art 2", "Shared 2", "Web Layer 0"], "opens on the first page");
        show_page(&mut doc, 1);
        assert_eq!(shown(&doc), shown(&saved_file), "the shared layer changed here too");
        assert_ne!(doc.render(0), picture);
        let mut again = saved_file;
        show_page(&mut again, 2);
        assert_eq!(shown(&again), ["Art 4", "Shared 2", "Web Layer 0"]);
        // The master page's objects show where they are linked, without being written there.
        show_page(&mut doc, 0);
        doc.layers[0].elements_mut(0).expect("a cell").push(bitmap(5, 97));
        show_page(&mut doc, 1);
        assert_eq!(shown(&doc)[0], "Master Page Layer 2");
        let (root, pages) = saved(&doc);
        assert_eq!(names(&pages[1]), HOME);
        assert_eq!(elements(&mut list(&root)[0].clone()).len(), 2, "Fireworks MX sees them");
    }

    #[test]
    fn pages_are_added_and_removed() {
        let mut doc = open(&file());
        add_page(&mut doc, 2, Page::new("New"));
        show_page(&mut doc, 2);
        assert_eq!(shown(&doc), ["Master Page Layer 1", "Layer 1 0", "Web Layer 0"], "with the master page's objects");
        let (_, pages) = saved(&doc);
        let titles = |p: &[Node]| p.iter().filter_map(|n| n.str_of("PGN").map(str::to_owned)).collect::<Vec<_>>();
        assert_eq!(titles(&pages), ["Master", "Home", "New", "About"]);
        let ids: std::collections::HashSet<_> = pages.iter().map(|p| (p.str_of("PID"), p.int_of("RQN"))).collect();
        assert_eq!(ids.len(), 4, "each its own");
        assert_eq!(names(&pages[2])[0].0, "MPL");
        // Without the master page: its objects go from every page.
        remove_page(&mut doc, 0);
        assert_eq!(shown(&doc), ["Layer 1 0", "Web Layer 0"]);
        let back = open(&crate::save_fireworks_png(&doc).expect("saves"));
        assert_eq!(shown(&back), ["Art 2", "Shared 1", "Web Layer 0"]);
        assert_eq!(titles(&saved(&back).1), ["Home", "New", "About"]);
        // A document made here.
        let mut doc = Document::new(60, 40, 72.0, None);
        add_page(&mut doc, 1, Page::new("Page 2"));
        show_page(&mut doc, 1);
        doc.layers[0].elements_mut(0).expect("a cell").push(bitmap(1, 5));
        (doc.width, doc.canvas) = (90, Some(Rgba::WHITE));
        let mut back = open(&crate::save_fireworks_png(&doc).expect("saves"));
        assert_eq!((back.width, back.canvas, shown(&back)), (60, None, vec!["Layer 1 0".to_owned(), "Web Layer 0".into()]));
        show_page(&mut back, 1);
        assert_eq!((back.width, back.canvas, shown(&back)), (90, Some(Rgba::WHITE), vec!["Layer 1 1".to_owned(), "Web Layer 0".into()]));
    }

    #[test]
    fn one_page_is_saved_without_pages() {
        let fw = FwPng::read(&file()).expect("reads");
        let (root, pages, tiles) = (fw.tree().expect("tree").expect("a document"), fw.pages().expect("pages"), fw.tiles().expect("tiles"));
        let tiles: Vec<_> = tiles.into_values().collect();
        let mut pages = pages;
        put(&mut pages[2], Node::string("PGN", "Page 1"));
        let flat = crate::export_png(&open(&file())).expect("a picture");
        let one = FwPng::assemble(&flat, &root, &pages[2..], None, &tiles, &[]).expect("a file").to_bytes();
        let (root, pages) = saved(&open(&one));
        assert!(pages.is_empty() && root.child("VRS").is_none());
    }
}
