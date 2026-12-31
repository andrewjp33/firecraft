//! Document -> Fireworks tree + tiles.
//!
//! Where a document or element was read from a Fireworks PNG, its original node is the template:
//! FireCraft rewrites the fields it models and leaves everything else (effects, textures,
//! presets, export settings) as Fireworks wrote it. New documents get the minimal tree shape
//! observed in Fireworks MX output (see docs/fireworks-png.md).

use firecraft_doc::{
    Bitmap, Contour, Document, Element, ElementKind, Layer, MaskMode, Path, RectShape, Symbol, SymbolKind,
};
use firecraft_doc::retouch::MARK;
use firecraft_fwpng::{Node, Tile};
use firecraft_raster::transform::Affine;
use firecraft_raster::{ColorMath, Rgba, RgbaImage};

use crate::read::IMAGE_TILE;

pub(crate) fn to_argb(c: Rgba) -> i64 {
    (((c.a as u32) << 24) | ((c.r as u32) << 16) | ((c.g as u32) << 8) | c.b as u32) as i32 as i64
}

struct Writer<'a> {
    tiles: Vec<Tile>,
    next_id: u32,
    origin: (f64, f64),
    /// Next per-object id (`RNDi`); Fireworks refuses paths without one.
    next_rnd: i64,
    /// Frame count of each symbol (new instances record it, `ANNi`).
    symbol_frames: std::collections::HashMap<u32, usize>,
    /// Mask tiles already written per texture (shared by every path using it, as in Fireworks).
    texture_tiles: Vec<(std::sync::Arc<Vec<u8>>, u32, Vec<u32>)>,
    /// The document's colour math (text effects are drawn into the text's stored image).
    math: ColorMath,
    /// Text saved exactly as Fireworks MX writes it (`Document::mx_text`).
    mx_text: bool,
    /// The file stays Fireworks CS's (`VRSi`): it has several pages.
    cs_file: bool,
    /// How instances resample bitmaps (the document's Interpolation).
    interpolation: firecraft_raster::transform::Resample,
    /// The document's symbols (mask caches are drawn with them).
    symbols: &'a [firecraft_doc::Symbol],
    /// While a path-outline mask is written: its depth. Its hidden members are written as
    /// [`hidden_outline_member`]s.
    outline_mask: Option<usize>,
    /// The canvas's size.
    canvas: (f64, f64),
}

impl Writer<'_> {
    fn tile_id(&mut self) -> u32 {
        self.next_id = self.next_id.wrapping_add(0x10);
        self.next_id
    }
}

/// Replace (or append) a child node with the same tag.
pub(crate) fn put(parent: &mut Node, node: Node) {
    match parent.children.iter_mut().find(|c| c.tag == node.tag) {
        Some(slot) => *slot = node,
        None => parent.children.push(node),
    }
}

/// Build the `mkTS` tree and the tiles it references.
pub fn fireworks_tree(doc: &Document) -> (Node, Vec<Tile>) {
    let (root, _, tiles) = fireworks_trees(doc);
    (root, tiles)
}

/// [`fireworks_tree`] and, for a file with several pages, every page's `PDCv` node.
pub(crate) fn fireworks_trees(doc: &Document) -> (Node, Vec<Node>, Vec<Tile>) {
    // A Fireworks CS file's MKBv carries CS-only fields (version VRSi/VRMi, page ids...) that
    // tell CS to read the CS document (PDCv) stored after it. FireCraft writes only MKBv if that
    // can hold everything, so drop them: CS then reads the file like an MX one, as it does files
    // from Fireworks MX (otherwise it shows an empty canvas). With several pages or sublayers,
    // which only PDCv nodes have, FireCraft writes those too (pages.rs) and the fields stay.
    let with_page = crate::pages::needs_page(doc);
    // New tile ids start above every id of the original file, so kept references stay unique.
    let start = doc.raw_tiles.keys().copied().max().unwrap_or(0).max(0x0100_0000) & !0xF;
    let mut w = Writer {
        tiles: Vec::new(),
        next_id: start,
        origin: (0.0, 0.0),
        next_rnd: 0x0060_0000,
        symbol_frames: doc.symbols.iter().map(|s| (s.id, s.frames)).collect(),
        texture_tiles: Vec::new(),
        math: doc.color_math,
        mx_text: doc.mx_text,
        cs_file: with_page,
        interpolation: doc.interpolation,
        symbols: &doc.symbols,
        outline_mask: None,
        canvas: (f64::from(doc.width), f64::from(doc.height)),
    };
    let (root, pages) = if with_page {
        crate::pages::write(doc, &mut |page, first| page_root(page, first, true, &mut w))
    } else {
        (page_root(doc, true, false, &mut w), Vec::new())
    };
    // Carry over original tiles still referenced (presets, textures, cached text, mkBS images,
    // the other pages).
    let mut referenced = Vec::new();
    collect_tile_refs(&root, &mut referenced, 0);
    pages.iter().for_each(|p| collect_tile_refs(p, &mut referenced, 0));
    if let Some(s) = &doc.raw_secondary {
        collect_tile_refs(s, &mut referenced, 0);
    }
    referenced.sort_unstable();
    referenced.dedup();
    let generated: std::collections::HashSet<u32> = w.tiles.iter().map(|t| t.id).collect();
    for id in referenced {
        if !generated.contains(&id)
            && let Some(t) = doc.raw_tiles.get(&id)
        {
            w.tiles.push(t.clone());
        }
    }
    (root, pages, w.tiles)
}

/// `MKBv` for the page `doc` shows. `first`: with the symbols, which are stored once, in the file's
/// `MKBv`; `with_page`: Fireworks CS's pages follow it.
fn page_root(doc: &Document, first: bool, with_page: bool, w: &mut Writer) -> Node {
    let mut root = doc.raw.clone().unwrap_or_else(new_root);
    if !with_page {
        root.children.retain(|c| !CS_ROOT_ONLY.iter().any(|t| c.is(t)));
    }
    w.origin = (
        root.float_of("XLC").unwrap_or(0.0),
        root.float_of("YLC").unwrap_or(0.0),
    );
    put(&mut root, Node::int("FRC", doc.frames.len().max(1) as i64));
    put(&mut root, Node::float("WID", doc.width as f64));
    put(&mut root, Node::float("HIT", doc.height as f64));
    put(&mut root, Node::float("RES", doc.resolution));
    put(&mut root, Node::int("RSU", i64::from(doc.resolution_cm)));
    put(
        &mut root,
        Node::int("BGC", to_argb(doc.canvas.unwrap_or(Rgba::CLEARED))),
    );
    // FireCraft extension (Fireworks MX ignores unknown nodes): FCMi 1 = high-precision colour math.
    root.children.retain(|c| !c.is("FCM"));
    if doc.color_math == ColorMath::Precise {
        root.children.push(Node::int("FCM", 1));
    }
    // FireCraft extension: FCPi 1 = perspective symbols use the pixel-correct warp.
    root.children.retain(|c| !c.is("FCP"));
    if !doc.mx_perspective {
        root.children.push(Node::int("FCP", 1));
    }
    // FireCraft extension: FCTi 1 = text saved as Fireworks CS writes it.
    root.children.retain(|c| !c.is("FCT"));
    if !doc.mx_text {
        root.children.push(Node::int("FCT", 1));
    } else if with_page {
        root.children.push(Node::int("FCT", 0));
    }
    let frames = doc.frames.len().max(1);
    let layers = doc
        .layers
        .iter()
        .map(|l| write_layer(l, frames, w))
        .collect();
    put(&mut root, Node::vector("LYL", layers));
    if first {
        write_symbols(&mut root, doc, w);
    }
    // Export settings (`EXPv`): kept as read while unchanged, apart from the frames (delays and
    // export flags in `FNLv`); otherwise written, from Fireworks MX's default record for a
    // document that had none.
    let kept = root
        .child("EXP")
        .filter(|e| crate::export::expv::unchanged(e, &doc.export))
        .cloned();
    match kept {
        Some(_) => {
            if let Some(fnl) = root.child_mut("EXP").and_then(|e| e.child_mut("FNL")) {
                let fnms: Vec<&mut Node> = fnl.children.iter_mut().filter(|c| c.is("FNM")).collect();
                for (f, n) in doc.frames.iter().zip(fnms) {
                    put(n, Node::int("FND", f.delay as i64));
                    put(n, Node::bool("VIS", f.export));
                }
            }
        }
        None => {
            let mut settings = doc.export.clone();
            if settings.raw.is_none() {
                settings.raw = root.child("EXP").cloned();
            }
            let exp = crate::export::expv::write(&settings, &doc.frames);
            match root.children.iter_mut().find(|c| c.is("EXP")) {
                Some(slot) => *slot = exp,
                None => {
                    // Fireworks writes it after the presets and PATv, before MNFv and LYLv.
                    let at = root
                        .children
                        .iter()
                        .position(|c| c.is("MNF") || c.is("LYL"))
                        .unwrap_or(root.children.len());
                    root.children.insert(at, exp);
                }
            }
        }
    }
    root
}

fn collect_tile_refs(n: &Node, out: &mut Vec<u32>, depth: usize) {
    if n.is("TID") {
        out.extend(n.as_u32());
    }
    if depth < firecraft_fwpng::tree::MAX_DEPTH {
        n.children
            .iter()
            .for_each(|c| collect_tile_refs(c, out, depth + 1));
    }
}

/// The canvas's top-left in the document's own coordinates (root `XLCf`/`YLCf`; 0, 0 for a new
/// document).
pub fn canvas_origin(doc: &firecraft_doc::Document) -> (f64, f64) {
    let root = doc.raw.as_ref();
    let get = |tag| root.and_then(|r| r.float_of(tag)).unwrap_or(0.0);
    (get("XLC"), get("YLC"))
}

/// Move the canvas within the document's own coordinates by (`dx`, `dy`), as Crop Document does
/// in Fireworks MX: objects keep their document coordinates and the canvas's top-left (root
/// `XLCf`/`YLCf`) moves. FireCraft's objects are in canvas coordinates, so the caller moves them
/// by (-`dx`, -`dy`) at the same time and the saved file comes out as Fireworks writes it.
pub fn shift_canvas_origin(doc: &mut firecraft_doc::Document, dx: f64, dy: f64) {
    let root = doc.raw.get_or_insert_with(new_root);
    for (tag, d) in [("XLC", dx), ("YLC", dy)] {
        let v = root.float_of(tag).unwrap_or(0.0) + d;
        put(root, Node::float(tag, v));
    }
}

pub(crate) fn new_root() -> Node {
    Node::vector(
        "MKB",
        vec![
            Node::int("FRC", 1),
            Node::float("XLC", 0.0),
            Node::float("YLC", 0.0),
            Node::float("WID", 1.0),
            Node::float("HIT", 1.0),
            Node::float("RES", 72.0),
            Node::int("RSU", 0),
            Node::int("BGC", -1),
            Node::vector("LYL", vec![]),
            Node::vector(
                "GRD",
                vec![
                    Node::float("GOX", 0.0),
                    Node::float("GOY", 0.0),
                    Node::float("GSX", 36.0),
                    Node::float("GSY", 36.0),
                    Node::int("GCL", 0xff10_1010_u32 as i32 as i64),
                ],
            ),
            Node::vector(
                "GDS",
                vec![
                    Node::bool("GDL", false),
                    Node::int("GDK", 0xff00_ff00_u32 as i32 as i64),
                    Node::vector("GDH", vec![]),
                    Node::vector("GDV", vec![]),
                ],
            ),
            Node::int("OSB", 0),
            Node::int("OSA", 0),
        ],
    )
}

/// Root fields only Fireworks CS writes (see `fireworks_tree`).
pub(crate) const CS_ROOT_ONLY: [&str; 8] = ["VRS", "VRM", "PID", "PIL", "ILL", "IMP", "LSM", "ZSL"];

/// Whether any instance of symbol `id` (in the document or in symbols) is skewed or in
/// perspective (its transformed axes aren't perpendicular, or it isn't affine).
fn symbol_skewed(doc: &Document, id: u32) -> bool {
    fn any(els: &[Element], id: u32) -> bool {
        els.iter().any(|e| match &e.kind {
            ElementKind::Instance { symbol, matrix, .. } if *symbol == id => {
                let dot = matrix.a * matrix.c + matrix.b * matrix.d;
                let scale = (matrix.a.hypot(matrix.b) * matrix.c.hypot(matrix.d)).max(1e-12);
                !matrix.is_affine() || (dot / scale).abs() > 1e-6
            }
            ElementKind::Group(children) => any(children, id),
            ElementKind::Masked { content, .. } => any(content, id),
            _ => false,
        })
    }
    doc.layers.iter().flat_map(|l| l.cells.iter()).any(|c| any(c, id))
        || doc
            .symbols
            .iter()
            .flat_map(|s| s.layers.iter().flat_map(|l| l.cells.iter()))
            .any(|c| any(c, id))
}

/// `MSLv`: the symbol definitions (`MSTv`), in symbol space (no canvas origin). A symbol read
/// from a file keeps its original node for what FireCraft doesn't model; a new one gets
/// Fireworks MX's defaults (as Convert to Symbol writes them).
fn write_symbols(root: &mut Node, doc: &Document, w: &mut Writer) {
    if doc.symbols.is_empty() {
        root.children.retain(|c| !c.is("MSL"));
        return;
    }
    let saved = w.origin;
    w.origin = (0.0, 0.0);
    let defaults = new_root();
    let symbols = doc
        .symbols
        .iter()
        .map(|s| {
            let mut n = s.raw.clone().unwrap_or_else(|| {
                let mut kids = vec![
                    Node::string("UNM", ""),
                    Node::int("MSN", 0),
                    Node::float("MOX", 0.0),
                    Node::float("MOY", 0.0),
                    Node::vector("LYL", vec![]),
                ];
                kids.extend(
                    defaults
                        .children
                        .iter()
                        .filter(|c| c.is("GRD") || c.is("GDS"))
                        .cloned(),
                );
                kids.extend([
                    Node::int("FRC", 1),
                    Node::int("OSB", 0),
                    Node::int("OSA", 0),
                    Node::int("BGC", 0x00ff_ffff),
                    Node::bool("ATS", true),
                    Node::bool("IDS", false),
                    Node::bool("DVL", false),
                    Node::bool("IOD", false),
                ]);
                Node::vector("MST", kids)
            });
            put(&mut n, Node::string("UNM", &s.name));
            put(&mut n, Node::int("MSN", i64::from(s.id)));
            let kind = match s.kind {
                SymbolKind::Graphic | SymbolKind::Bitmap => None,
                SymbolKind::Button => Some(1),
                SymbolKind::Animation => Some(2),
            };
            match kind {
                // MSYi follows MSNi.
                Some(k) => match n.children.iter_mut().find(|c| c.is("MSY")) {
                    Some(c) => *c = Node::int("MSY", k),
                    None => {
                        let at = n.children.iter().position(|c| c.is("MSN")).map_or(0, |i| i + 1);
                        n.children.insert(at, Node::int("MSY", k));
                    }
                },
                None => n.children.retain(|c| !c.is("MSY")),
            }
            // 9-slice guides (Fireworks CS's NGSv, after GDSv). Fireworks MX ignores the node
            // (the file opens, the symbol scales plainly); CS reads it. Fireworks CS doesn't
            // allow skewing or distorting a 9-slice instance (it asks to remove the slices) and
            // hangs opening one, so a symbol with such an instance keeps its guides in a
            // FireCraft-only node (FNGv) that MX and CS ignore: CS shows it unsliced.
            n.children.retain(|c| !c.is("FNG"));
            let cs_safe = !symbol_skewed(doc, s.id);
            if let (Some((left, right, top, bottom)), false) = (s.nine, cs_safe) {
                n.children.retain(|c| !c.is("NGS"));
                let fng = Node::vector(
                    "FNG",
                    [top, bottom, left, right]
                        .into_iter()
                        .map(|v| Node::float("NGC", v))
                        .collect(),
                );
                let at = n
                    .children
                    .iter()
                    .position(|c| c.is("GDS"))
                    .map_or(n.children.len(), |i| i + 1);
                n.children.insert(at, fng);
            }
            match s.nine.filter(|_| cs_safe) {
                Some((left, right, top, bottom)) => {
                    let mut ngs = n.child("NGS").cloned().unwrap_or_else(|| {
                        Node::vector(
                            "NGS",
                            vec![
                                Node::bool("NGL", false),
                                Node::int("NGK", 0xff00_00ff_u32 as i64),
                                Node::vector("NGM", vec![]),
                                Node::vector("NGV", vec![]),
                            ],
                        )
                    });
                    ngs.children.retain(|c| !c.is("NGC"));
                    // The symbol's size and the view it was edited in: without them Fireworks CS puts the
                    // bitmaps in its corners and edges elsewhere, some of them far away.
                    let edges = |(l, t, r, b): (f64, f64, f64, f64)| [("LFT", l), ("TOP", t), ("RIT", r), ("BOT", b)];
                    let size = s.sliced_bounds().map(|(x, y, w, h)| edges((x, y, x + w, y + h)));
                    let half = (w.canvas.0 / 2.0, w.canvas.1 / 2.0);
                    let view = Some(edges((-half.0, -half.1, half.0, half.1)));
                    for (tag, ours, keep) in [("NGM", size, 1.0), ("NGV", view, f64::INFINITY)] {
                        let (Some(ours), Some(n)) = (ours, ngs.child_mut(tag)) else { continue };
                        // (Fireworks' own stays: its size can be half a pixel off.)
                        if !ours.iter().all(|(k, v)| n.float_of(k).is_some_and(|f| (f - v).abs() <= keep)) {
                            n.children = ours.iter().map(|(k, v)| Node::float(k, *v)).collect();
                        }
                    }
                    let at = ngs
                        .children
                        .iter()
                        .position(|c| c.is("NGM"))
                        .unwrap_or(ngs.children.len());
                    for (k, v) in [top, bottom, left, right].into_iter().enumerate() {
                        ngs.children.insert(at + k, Node::float("NGC", v));
                    }
                    match n.children.iter_mut().find(|c| c.is("NGS")) {
                        Some(c) => *c = ngs,
                        None => {
                            let at = n
                                .children
                                .iter()
                                .position(|c| c.is("GDS"))
                                .map_or(n.children.len(), |i| i + 1);
                            n.children.insert(at, ngs);
                        }
                    }
                }
                None => n.children.retain(|c| !c.is("NGS")),
            }
            let frames = s.frames.max(1);
            let nodes = |layers: &[Layer], w: &mut Writer| -> Vec<Node> {
                layers.iter().map(|l| crate::sublayers::nested(write_layer(l, frames, w), l)).collect()
            };
            let layers = if s.has_painting() {
                bitmap_symbol_layers(s, w, nodes)
            } else {
                nodes(&s.layers, w)
            };
            put(&mut n, Node::vector("LYL", layers));
            put(&mut n, Node::int("FRC", frames as i64));
            // FireCraft's Bitmap symbol (1), or one of another type painted on when it was (2). (Last:
            // Fireworks ignores it.)
            n.children.retain(|c| !c.is(MARK));
            if s.has_painting() {
                n.children.push(Node::int(MARK, if s.kind == SymbolKind::Bitmap { 1 } else { 2 }));
            }
            n
        })
        .collect();
    w.origin = saved;
    let msl = Node::vector("MSL", symbols);
    match root.children.iter_mut().find(|c| c.is("MSL")) {
        Some(c) => *c = msl,
        // Fireworks writes MSLv after the preset lists, before PATv/EXPv/LYLv.
        None => {
            let at = root
                .children
                .iter()
                .position(|c| c.is("PAT") || c.is("EXP") || c.is("MNF") || c.is("LYL"))
                .unwrap_or(root.children.len());
            root.children.insert(at, msl);
        }
    }
}

/// The layers of a symbol with a Painting layer as Fireworks can show them: what is erased hidden by ordinary bitmap
/// masks, what is painted on a layer over the art. FireCraft's marks (`FCRi`) say which is which:
/// 1 on the masks' groups and the Painting layer, 2 on the erased area kept in it, a hidden bitmap (there
/// even with nothing erased: it also has what Fireworks leaves in the file, `retouch_file.rs`).
fn bitmap_symbol_layers(s: &Symbol, w: &mut Writer, nodes: impl Fn(&[Layer], &mut Writer) -> Vec<Node>) -> Vec<Node> {
    let ctx = firecraft_doc::RenderCtx {
        symbols: w.symbols,
        math: w.math,
        interpolation: w.interpolation,
        ..firecraft_doc::RenderCtx::EMPTY
    };
    let layers = s.plain_layers(&ctx, true);
    let mut out = nodes(&layers, w);
    // (The Painting layer is the one added to the symbol's own, under the Web Layer.)
    let at = s.layers.iter().position(|l| l.web).unwrap_or(s.layers.len());
    if let Some(painting) = out.get_mut(at) {
        painting.children.push(Node::int(MARK, 1));
        let elements = painting.child_mut("CLL").and_then(|c| c.child_mut("CEL")).and_then(|c| c.child_mut("ELM"));
        // Top first: the erased area is at the bottom.
        if let Some(e) = elements.and_then(|e| e.children.last_mut()) {
            e.children.retain(|c| !c.is(MARK));
            e.children.push(Node::int(MARK, 2));
        }
    }
    out
}

/// A new layer's node, as Fireworks MX writes one.
pub(crate) fn new_layer_node() -> Node {
    Node::vector(
        "LAY",
        vec![
            Node::bool("BKG", false),
            Node::bool("URL", false),
            Node::string("LNM", ""),
            Node::bool("MSL", false),
            Node::bool("MCL", false),
            Node::bool("DIS", true),
            Node::vector("CLL", vec![]),
            Node::vector("VIF", vec![]),
        ],
    )
}

fn write_layer(layer: &Layer, frames: usize, w: &mut Writer) -> Node {
    let mut n = layer.raw.clone().unwrap_or_else(new_layer_node);
    put(&mut n, Node::bool("URL", layer.web));
    put(&mut n, Node::string("LNM", &layer.name));
    // MSLb: meaning unknown (1 on the Web Layer); kept as read, set for new layers.
    if layer.raw.is_none() {
        put(&mut n, Node::bool("MSL", layer.web));
    }
    put(&mut n, Node::bool("MCL", !layer.shared));
    put(&mut n, Node::bool("DIS", layer.disclosed));
    let cell_count = if layer.shared { 1 } else { frames };
    let cells = (0..cell_count)
        .map(|f| {
            // Top first on disk (see read_elements).
            let elements = layer
                .elements(f)
                .iter()
                .rev()
                .map(|e| write_element(e, w, 0))
                .collect();
            Node::vector(
                "CEL",
                vec![Node::bool("LCK", layer.locked), Node::vector("ELM", elements)],
            )
        })
        .collect();
    put(&mut n, Node::vector("CLL", cells));
    put(
        &mut n,
        Node::vector(
            "VIF",
            (0..frames)
                .map(|f| Node::bool("VIS", layer.visible_in(f)))
                .collect(),
        ),
    );
    n
}

/// A mask's flags, as Fireworks MX writes them: `LNKb{0}` and `MENb{0}` only when off, `MNAb{1}`
/// when the fill and stroke are hidden; placed before `GRTi`.
fn put_mask_flags(g: &mut Node, f: firecraft_doc::MaskFlags) {
    g.children.retain(|c| !(c.is("LNK") || c.is("MEN") || c.is("MNA")));
    let mut tags = Vec::new();
    if !f.linked {
        tags.push(Node::bool("LNK", false));
    }
    if !f.enabled {
        tags.push(Node::bool("MEN", false));
    }
    if !f.show_attrs {
        tags.push(Node::bool("MNA", true));
    }
    let at = g.children.iter().position(|c| c.is("GRT")).unwrap_or(g.children.len());
    g.children.splice(at..at, tags);
}

/// A vector mask's cached render: kept while the mask is as it was read, drawn anew once it
/// changed (or for a mask that never had one); Fireworks MX and CS6 save one with every vector
/// mask.
fn mask_cache_node(mask: &Element, cache: Option<&Element>, cache_key: u64, w: &mut Writer, depth: usize) -> Option<Node> {
    let unchanged = cache.is_some() && firecraft_doc::element_key(mask, &firecraft_doc::RenderCtx::EMPTY) == cache_key;
    if unchanged {
        return cache.map(|c| write_element(c, w, depth + 1));
    }
    let ctx = firecraft_doc::RenderCtx {
        symbols: w.symbols,
        math: w.math,
        interpolation: w.interpolation,
        ..firecraft_doc::RenderCtx::EMPTY
    };
    firecraft_doc::mask_cache(mask, &ctx).map(|c| write_element(&c, w, depth + 1))
}

/// A hidden member of a path-outline mask as Fireworks gets it: an empty hidden group, with the
/// member itself in FireCraft's own `FHMv`. FireCraft leaves hidden members out of a path-outline
/// mask; Fireworks MX and CS6 would still mask with them (a hidden path's outline counts there),
/// so the document looks the same in all three. Fireworks ignores `FHMv` and drops it when it
/// re-saves (the member is then gone). Read back by `read::read_element`.
fn hidden_outline_member(el: &Element, w: &mut Writer, depth: usize) -> Node {
    let outer = w.outline_mask.take();
    let real = write_element(el, w, depth);
    w.outline_mask = outer;
    Node::vector(
        "GRP",
        vec![
            Node::bool("VIS", false),
            Node::int("GRT", 0),
            Node::vector("ELM", vec![]),
            Node::vector("FHM", vec![real]),
        ],
    )
}

/// A mask stored inline (the top `ELMv` child): grayscale bitmap masks inverted, a path-outline
/// mask's hidden members as [`hidden_outline_member`]s.
fn write_inline_mask(mask: &Element, mode: MaskMode, w: &mut Writer, depth: usize) -> Node {
    let mut stored = mask.clone();
    if let ElementKind::Bitmap(b) = &mut stored.kind {
        // Grayscale bitmap masks are saved inverted; alpha-channel ones as they are.
        if mode == MaskMode::Grayscale {
            crate::read::invert_mask_bitmap(&mut b.image);
        }
    }
    let outer = w.outline_mask;
    if mode == MaskMode::PathOutline {
        w.outline_mask = Some(depth);
    }
    let n = write_element(&stored, w, depth);
    w.outline_mask = outer;
    n
}

/// Where an instance of a 9-slice symbol with the matrix `m` was placed, at 100%, unless its node `n`
/// says so. Without it Fireworks CS can put the symbol's bitmaps in the wrong corners.
fn put_placing(n: &mut Node, m: &firecraft_raster::transform::Affine, sym: Option<&firecraft_doc::Symbol>) {
    if sym.is_some_and(|s| s.nine.is_some()) && n.child("ATM").is_none() {
        let at = [("M00", 1.0), ("M01", 0.0), ("M02", 0.0), ("M10", 0.0), ("M11", 1.0), ("M12", 0.0), ("M20", m.e), ("M21", m.f), ("M22", 1.0)];
        n.children.push(Node::vector("ATM", at.iter().map(|(t, v)| Node::float(t, *v)).collect()));
    }
}

fn write_element(el: &Element, w: &mut Writer, depth: usize) -> Node {
    if !el.visible && w.outline_mask.is_some_and(|d| depth > d) {
        return hidden_outline_member(el, w, depth);
    }
    let mut n = match &el.kind {
        ElementKind::Bitmap(b) => write_bitmap(b, el.raw.as_ref().filter(|r| r.is("IMG")), w),
        ElementKind::Path(p) => write_path(p, el.raw.as_ref().filter(|r| r.is("PTH")), w),
        ElementKind::Group(children) if depth < 64 => {
            let mut raw = el.raw.clone();
            if w.origin != (0.0, 0.0) {
                firecraft_doc::auto_shape::shift(&mut raw, w.origin.0, w.origin.1);
            }
            let mut g = raw
                .filter(|r| r.is("GRP"))
                .unwrap_or_else(|| Node::vector("GRP", vec![Node::int("GRT", 0)]));
            put(
                &mut g,
                Node::vector(
                    "ELM",
                    children
                        .iter()
                        .rev()
                        .map(|c| write_element(c, w, depth + 1))
                        .collect(),
                ),
            );
            g
        }
        ElementKind::Text(t) => {
            let raw = el.raw.as_ref().filter(|r| r.is("TXT"));
            match text_with_effects(el, t, w.math) {
                Some(baked) => write_text(&baked, raw, w),
                None => write_text(t, raw, w),
            }
        }
        // Other elements are re-emitted as read.
        ElementKind::Other { cached, .. } => match (&el.raw, cached) {
            (Some(raw), _) => raw.clone(),
            (None, Some(b)) => write_bitmap(b, None, w),
            (None, None) => Node::vector("GRP", vec![Node::int("GRT", 0), Node::vector("ELM", vec![])]),
        },
        ElementKind::Group(_) => Node::vector("GRP", vec![Node::int("GRT", 0), Node::vector("ELM", vec![])]),
        ElementKind::Masked {
            content,
            mask,
            mode,
            cache,
            cache_key,
            flags,
        } if depth < 64 => {
            let mut g = el
                .raw
                .clone()
                .filter(|r| r.is("GRP"))
                .unwrap_or_else(|| Node::vector("GRP", vec![]));
            put_mask_flags(&mut g, *flags);
            put(
                &mut g,
                Node::int("GRT", if *mode == MaskMode::Grayscale { 1 } else { 2 }),
            );
            let mut elm: Vec<Node> = Vec::new();
            // The mask is stored inline as the top ELMv child, without MRMv, for "mask to path"
            // (a path outline, or a bitmap's alpha channel) and for a grayscale bitmap mask (no
            // cached render of a separate mask object).
            let inline = *mode != MaskMode::Grayscale
                || (cache.is_none() && matches!(mask.kind, ElementKind::Bitmap(_)));
            if inline {
                elm.push(write_inline_mask(mask, *mode, w, depth + 1));
            } else if let Some(c) = mask_cache_node(mask, cache.as_deref(), *cache_key, w, depth) {
                elm.push(c);
            }
            elm.extend(content.iter().rev().map(|c| write_element(c, w, depth + 1)));
            put(&mut g, Node::vector("ELM", elm));
            if inline {
                g.children.retain(|c| !c.is("MRM"));
            } else {
                put(
                    &mut g,
                    Node::vector("MRM", vec![write_element(mask, w, depth + 1)]),
                );
            }
            g
        }
        ElementKind::Masked { .. } => {
            Node::vector("GRP", vec![Node::int("GRT", 0), Node::vector("ELM", vec![])])
        }
        ElementKind::Instance {
            symbol,
            matrix,
            anim,
            interpolation,
            placing,
            ..
        } => {
            let mut raw = el.raw.clone();
            if w.origin != (0.0, 0.0) {
                firecraft_doc::shift_placing(&mut raw, w.origin.0, w.origin.1);
            }
            let mut n = raw.filter(|r| r.is("ALS")).unwrap_or_else(|| {
                // A new instance, with Fireworks MX's defaults (MTXv goes after MSNi).
                let frames = w.symbol_frames.get(symbol).copied().unwrap_or(1);
                Node::vector(
                    "ALS",
                    vec![
                        Node::int("MSN", *symbol as i64),
                        Node::vector("MTX", vec![]),
                        Node::int("XFM", 0),
                        Node::int("ANN", frames as i64),
                        Node::float("ANX", 0.0),
                        Node::float("ANY", 0.0),
                        Node::float("ASC", 100.0),
                    ],
                )
            });
            let (ox, oy) = w.origin;
            let m = firecraft_raster::transform::Affine::translate(ox, oy).then(matrix);
            let mtx = Node::vector(
                "MTX",
                vec![
                    Node::float("M00", m.a),
                    Node::float("M01", m.b),
                    Node::float("M02", m.g),
                    Node::float("M10", m.c),
                    Node::float("M11", m.d),
                    Node::float("M12", m.h),
                    Node::float("M20", m.e),
                    Node::float("M21", m.f),
                    Node::float("M22", m.i),
                ],
            );
            put(&mut n, mtx);
            put_animation(&mut n, anim);
            put_placing(&mut n, &m, w.symbols.iter().find(|s| s.id == *symbol));
            // FireCraft's own: the Interpolation the instance is drawn with, so the file reopens
            // looking as saved whatever the preferences there. Fireworks ignores it (and drops it
            // when it re-saves); 1-4 as Fireworks numbers its setting.
            put(&mut n, Node::int("FCI", interpolation.unwrap_or(w.interpolation).fw_code()));
            // How far the user moved it off whole pixels, if at all: its bitmaps show that.
            // (Fireworks ignores these too.)
            let (nx, ny) = placing.off_grid(matrix);
            for (tag, v) in [("FCX", nx), ("FCY", ny)] {
                if v == 0.0 {
                    n.children.retain(|c| !c.is(tag));
                } else {
                    put(&mut n, Node::float(tag, v));
                }
            }
            // Or that they show its exact place and size.
            if *placing == firecraft_doc::Placing::Exact {
                put(&mut n, Node::bool("FCE", true));
            } else {
                n.children.retain(|c| !c.is("FCE"));
            }
            n
        }
    };
    // Visibility: Fireworks writes VISb{0} (first) for hidden objects only.
    if el.visible {
        n.children.retain(|c| !c.is("VIS"));
    } else if n.child("VIS").is_none() {
        n.children.insert(0, Node::bool("VIS", false));
    }
    // Per-object lock `LCKb` (Fireworks CS writes it on every object, after VISb or first;
    // Fireworks MX ignores it). Written when locked, or kept as read.
    match n.children.iter_mut().find(|c| c.is("LCK")) {
        Some(c) => *c = Node::bool("LCK", el.locked),
        None if el.locked => {
            let at = n.children.iter().position(|c| c.is("VIS")).map_or(0, |i| i + 1);
            n.children.insert(at, Node::bool("LCK", true));
        }
        None => {}
    }
    // Object name `OBNs`: after the object's own data, before blending, effects and opacity.
    match &el.name {
        Some(name) => {
            let obn = Node::string("OBN", name);
            match n.children.iter_mut().find(|c| c.is("OBN")) {
                Some(c) => *c = obn,
                None => match n
                    .children
                    .iter()
                    .position(|c| c.is("BLD") || c.is("EFL") || c.is("OPA"))
                {
                    Some(i) => n.children.insert(i, obn),
                    None => n.children.push(obn),
                },
            }
        }
        None => n.children.retain(|c| !c.is("OBN")),
    }
    write_effect_list(&mut n, &el.effects, w.cs_file);
    mirror_effects_into_rect(&mut n);
    put_blend(&mut n, el.blend, w.cs_file);
    if el.opacity < 100.0 || n.child("OPA").is_some() {
        // Fireworks keeps opacity as a byte and saves floor(byte * 1000 / 255) (50% -> 501).
        let byte = (el.opacity.clamp(0.0, 100.0) as f64 * 255.0 / 100.0).round() as i64;
        put(&mut n, Node::int("OPA", byte * 1000 / 255));
    }
    mx_order(&mut n);
    n
}

/// An object's blend mode, in a file of Fireworks CS's (`cs_file`) or MX's.
fn put_blend(n: &mut Node, blend: firecraft_raster::BlendMode, cs_file: bool) {
    // Blend mode: Normal is written as an absent tag (as Fireworks does).
    if blend != firecraft_raster::BlendMode::Normal {
        let bld = Node::int("BLD", blend.fw_code());
        match n.children.iter_mut().find(|c| c.is("BLD")) {
            Some(c) => *c = bld,
            // Fireworks writes BLDi just before the effect list.
            None => match n.children.iter().position(|c| c.is("EFL")) {
                Some(i) => n.children.insert(i, bld),
                None => n.children.push(bld),
            },
        }
    } else {
        n.children.retain(|c| !c.is("BLD"));
    }
    // FireCraft extension: which version of a mode that Fireworks MX and CS draw differently
    // (FCBi 1 = CS's, 0 = MX's, "classic"). Absent = as the file's own Fireworks draws it.
    n.children.retain(|c| !c.is("FCB"));
    if blend.has_two_versions() && blend.is_classic() == cs_file {
        let at = n.children.iter().position(|c| c.is("BLD")).map_or(n.children.len(), |i| i + 1);
        n.children.insert(at, Node::int("FCB", i64::from(!blend.is_classic())));
    }
}

/// A rectangle primitive's record (`PRIv`) carries its own copy of the effect list, between
/// `MTXv` and `RCTv`, and Fireworks MX takes a rectangle's effects from there: without it the
/// rectangle opens with none (smoke_fc.png). Written as the path's list, or removed with it.
fn mirror_effects_into_rect(n: &mut Node) {
    if !n.is("PTH") {
        return;
    }
    let efl = n.child("EFL").cloned();
    let Some(pri) = n.child_mut("PRI") else { return };
    pri.children.retain(|c| !c.is("EFL"));
    if let Some(efl) = efl {
        let at = pri
            .children
            .iter()
            .position(|c| c.is("RCT"))
            .unwrap_or(pri.children.len());
        pri.children.insert(at, efl);
    }
}

/// Put a path's or bitmap's children in Fireworks MX's order (verified with
/// tools/fwmx-oracle: MX reads a path's opacity, blend mode and effects only in its header,
/// and ignores them after the points):
/// path `VISb LCKb PATv BRPi PTTi FOTb EFLv RNDi TOXf TOYf BLDi OPAi PCFb PSX..PFY PBLv PCLv
/// PRIv ... OBNs`, bitmap `VISb LCKb XOF YOF XLC YLC WPX HPX TSZ TILv ... BLDi OPAi EFLv OBNs`.
/// Tags not listed keep their place relative to their neighbours.
fn mx_order(n: &mut Node) {
    const PATH: [&str; 22] = [
        "VIS", "LCK", "PAT", "BRP", "PTT", "FOT", "EFL", "RND", "TOX", "TOY", "BLD", "OPA", "PCF", "PSX",
        "PSY", "PEX", "PEY", "PFX", "PFY", "PBL", "PCL", "PRI",
    ];
    const IMAGE: [&str; 10] = [
        "VIS", "LCK", "XOF", "YOF", "XLC", "YLC", "WPX", "HPX", "TSZ", "TIL",
    ];
    const IMAGE_END: [&str; 4] = ["BLD", "OPA", "EFL", "OBN"];
    let is_path = n.is("PTH");
    let rank = |c: &Node| -> usize {
        if is_path {
            match PATH.iter().position(|t| c.is(t)) {
                Some(i) => i * 2,
                None if c.is("OBN") => 1000,
                None => PATH.len() * 2 + 1, // after PRIv (DTAv, POPi, EOFb, AGMb...)
            }
        } else {
            match (
                IMAGE.iter().position(|t| c.is(t)),
                IMAGE_END.iter().position(|t| c.is(t)),
            ) {
                (Some(i), _) => i * 2,
                (_, Some(i)) => 100 + i,
                _ => IMAGE.len() * 2 + 1,
            }
        }
    };
    if is_path || n.is("IMG") {
        let mut kids = std::mem::take(&mut n.children);
        kids.sort_by_key(|c| rank(c));
        n.children = kids;
    }
}

fn write_bitmap(b: &Bitmap, raw: Option<&Node>, w: &mut Writer) -> Node {
    let mut n = raw.cloned().unwrap_or_else(|| Node::vector("IMG", vec![]));
    let (iw, ih) = (b.image.width(), b.image.height());
    // The reader already cropped away pixels hidden by XOFf/YOFf, so the offset is 0 here.
    put(&mut n, Node::float("XOF", 0.0));
    put(&mut n, Node::float("YOF", 0.0));
    put(&mut n, Node::float("XLC", b.x as f64 + w.origin.0));
    put(&mut n, Node::float("YLC", b.y as f64 + w.origin.1));
    put(&mut n, Node::int("WPX", iw as i64));
    put(&mut n, Node::int("HPX", ih as i64));
    put(&mut n, Node::int("TSZ", IMAGE_TILE as i64));
    let mut ids = Vec::new();
    let side = || (0..).step_by(IMAGE_TILE as usize);
    let each = || side().take_while(|y| *y < ih.max(1)).flat_map(|y| side().take_while(|x| *x < iw.max(1)).map(move |x| (x, y)));
    // Fireworks CS6 opens every bitmap without a stored tile as the last such one, its own files'
    // too (2026-12-20): a bitmap of only one-colour tiles gets its first one stored.
    let mut store = each().all(|(x, y)| uniform_tile(&b.image, x, y).is_some());
    for ty in (0..ih.max(1)).step_by(IMAGE_TILE as usize) {
        for tx in (0..iw.max(1)).step_by(IMAGE_TILE as usize) {
            // A tile of one colour is stored as that colour alone (`TMCi`, ARGB), as Fireworks MX
            // does: no tile data, a much smaller file.
            if !std::mem::take(&mut store)
                && let Some(c) = uniform_tile(&b.image, tx, ty)
            {
                let argb = (c.a as u32) << 24 | (c.r as u32) << 16 | (c.g as u32) << 8 | c.b as u32;
                ids.push(Node::int("TMC", argb as i64));
                continue;
            }
            let mut data = vec![0u8; (IMAGE_TILE * IMAGE_TILE * 4) as usize];
            for y in 0..IMAGE_TILE {
                for x in 0..IMAGE_TILE {
                    let Some(p) = b.image.get((tx + x) as i64, (ty + y) as i64) else {
                        continue;
                    };
                    let o = ((y * IMAGE_TILE + x) * 4) as usize;
                    if let Some(d) = data.get_mut(o..o + 4) {
                        d.copy_from_slice(&[p.a, p.r, p.g, p.b]);
                    }
                }
            }
            let id = w.tile_id();
            w.tiles.push(Tile::new(id, data));
            ids.push(Node::int("TID", id as i64));
        }
    }
    put(&mut n, Node::vector("TIL", ids));
    n
}

/// The colour of the image tile at (`tx`, `ty`) if every pixel of it inside the image is exactly
/// that colour (transparent pixels too: their colour is kept), else `None`.
fn uniform_tile(image: &RgbaImage, tx: u32, ty: u32) -> Option<Rgba> {
    let first = image.get(tx as i64, ty as i64)?;
    let (x1, y1) = ((tx + IMAGE_TILE).min(image.width()), (ty + IMAGE_TILE).min(image.height()));
    for y in ty..y1 {
        for x in tx..x1 {
            if image.get(x as i64, y as i64) != Some(first) {
                return None;
            }
        }
    }
    Some(first)
}

/// A text object: its position and stored image always, the rest when it has been edited or made
/// here. Unedited text keeps the record Fireworks wrote.
/// An instance's animation tags, in Fireworks MX's order after `XFMi` (`ANNi ANXf ANYf [ANRi]
/// ASCf [ASOi] [AEOi]`; the bracketed ones only when not at their defaults, as Fireworks writes).
fn put_animation(n: &mut Node, a: &firecraft_doc::Animation) {
    const TAGS: [&str; 7] = ["ANN", "ANX", "ANY", "ANR", "ASC", "ASO", "AEO"];
    let at = n
        .children
        .iter()
        .position(|c| TAGS.contains(&c.tag_str()))
        .or_else(|| n.children.iter().position(|c| c.is("XFM")).map(|i| i + 1))
        .unwrap_or(n.children.len());
    n.children.retain(|c| !TAGS.contains(&c.tag_str()));
    let at = at.min(n.children.len());
    let d = firecraft_doc::Animation::default();
    let mut tags = vec![
        Node::int("ANN", a.frames as i64),
        Node::float("ANX", a.dx),
        Node::float("ANY", a.dy),
    ];
    if a.rotation != d.rotation {
        tags.push(Node::int("ANR", a.rotation.round() as i64));
    }
    tags.push(Node::float("ASC", a.scale));
    if a.start_opacity != d.start_opacity {
        tags.push(Node::int("ASO", a.start_opacity as i64));
    }
    if a.end_opacity != d.end_opacity {
        tags.push(Node::int("AEO", a.end_opacity as i64));
    }
    n.children.splice(at..at, tags);
}

/// A Fireworks matrix node (`MTXv`, row vectors).
fn matrix_node(m: &Affine) -> Node {
    Node::vector(
        "MTX",
        vec![
            Node::float("M00", m.a),
            Node::float("M01", m.b),
            Node::float("M02", m.g),
            Node::float("M10", m.c),
            Node::float("M11", m.d),
            Node::float("M12", m.h),
            Node::float("M20", m.e),
            Node::float("M21", m.f),
            Node::float("M22", m.i),
        ],
    )
}

/// A text object's fill: a gradient, pattern or web dither (with its handles) or texture, or plain
/// colour, which is the first run's.
fn write_text_fill(t: &firecraft_doc::Text, n: &mut Node, w: &mut Writer) {
    let color = t.runs.first().map_or(t.color, |r| r.color);
    if n.child("PAT").is_none() {
        let at = n
            .children
            .iter()
            .position(|c| c.is("BOT"))
            .map_or(n.children.len(), |i| i + 1);
        n.children.insert(
            at,
            Node::vector(
                "PAT",
                vec![Node::int("BCL", 0xff00_0000), Node::int("FCL", to_argb(color))],
            ),
        );
    }
    let plain;
    let f = match &t.fill {
        Some(f) => f,
        None => {
            plain = firecraft_doc::Fill {
                color,
                category: "fc_Solid".into(),
                anti_alias: true,
                feather: 0,
                gradient: None,
                pattern: None,
                dither: None,
                dither_transparent: false,
                texture: None,
                texture_amount: 0,
                texture_transparent: false,
            };
            &plain
        }
    };
    let area = TextureArea::of_text(t);
    let handles = n.child_mut("PAT").and_then(|attrs| {
        let h = put_fill(attrs, f, area, w);
        put(attrs, Node::int("FCL", to_argb(color)));
        put_stroke(attrs, t.stroke.as_ref(), area, w);
        order_attributes(attrs);
        h
    });
    if let Some(h) = handles {
        put_fill_handles(n, h, w);
    }
    // Stroke placement (`BRPi`: 0 inside, 1 centred, 2 outside).
    if let Some(st) = &t.stroke {
        put(n, Node::int("BRP", st.placement.min(2) as i64));
    }
}

/// A text whose stored image doesn't show its Live Effects yet (drawn by FireCraft), with them
/// drawn in: Fireworks stores a text's image with its effects, and reads it back that way.
fn text_with_effects(el: &Element, t: &firecraft_doc::Text, math: ColorMath) -> Option<firecraft_doc::Text> {
    let b = t.cached.as_ref()?;
    if (t.baked_effects && !t.edited) || el.effects.iter().all(|e| e.active().is_none()) {
        return None;
    }
    let m = el.effect_margin();
    let (ox, oy) = (b.x - m, b.y - m);
    let (bw, bh) = (b.image.width() as i64 + 2 * m, b.image.height() as i64 + 2 * m);
    let ctx = firecraft_doc::RenderCtx {
        math,
        ..firecraft_doc::RenderCtx::EMPTY
    };
    let (image, x, y) = el.pixels(ox, oy, u32::try_from(bw).ok()?, u32::try_from(bh).ok()?, &ctx)?;
    let mut baked = t.clone();
    baked.cached = Some(firecraft_doc::Bitmap {
        x: ox + x,
        y: oy + y,
        image,
    });
    baked.baked_effects = true;
    Some(baked)
}

/// The block Fireworks CS reads (`TFTi`, `LFAf`..`BOAf`) for a text FireCraft lays out as
/// Fireworks MX does (unless `with_block` is off: the document's Text is Fireworks MX), marked
/// FireCraft's (`FMLb`) so FireCraft keeps that layout when it opens the file again, and writes the
/// text in full at every save. Without the block Fireworks CS treats the text as legacy text: it asks to update
/// it on opening, and updating looks the font up by family alone (Akrobat Black came out
/// Regular). Text that grows with its typing (made with a click) is CS's point text, anchored at
/// its alignment point on the first baseline (Fireworks MX's: 80% of the first line's size below
/// the top); a dragged block is CS's box. Vertical point text is anchored in the middle of its first
/// column, at its top, middle or bottom by the alignment; text on a path is CS's third kind, its
/// typed block in `LFAf`..`BOAf` and where it came out in `LFTf`..`BOTf` (measured 2026-12-17).
fn cs_block(n: &mut Node, t: &firecraft_doc::Text, (ox, oy): (f64, f64), with_block: bool) {
    const TAGS: [&str; 7] = ["TFT", "LFA", "TOA", "RIA", "BOA", "FML", "FMY"];
    n.children.retain(|c| !TAGS.iter().any(|tag| c.is(tag)));
    if t.on_path {
        return;
    }
    // Saved exactly as Fireworks MX writes text: no block (still marked FireCraft's).
    if !with_block {
        n.children.push(Node::bool("FML", true));
        return;
    }
    let (l, top, r, b) = t.rect;
    // The first line: its largest size, and the largest Latin ascent ("d" high) of its fonts.
    let fonts = firecraft_text::FontDb::shared();
    let (mut size, mut ascent): (f64, f64) = (0.0, 0.0);
    for run in &t.runs {
        let before_break = run.text.split(['\n', '\r']).next().unwrap_or("");
        if !before_break.is_empty() || size == 0.0 {
            size = size.max(run.size);
            let font = fonts.resolve(&run.font, run.bold, run.italic).filter(|f| !f.substituted);
            ascent = ascent.max(font.map_or(0.8, |f| f.font.roman_ascent()) * run.size);
        }
        if before_break.len() < run.text.len() {
            break;
        }
    }
    let size = if size > 0.0 { size } else { t.size };
    let ascent = if ascent > 0.0 { ascent } else { 0.8 * size };
    // Fireworks MX (and FireCraft) put the first baseline 0.8 em below the block's top (`TOPf`).
    // Fireworks CS lays text out from `TOPf` too (not `TOAf`: measured 2026-12-14, moving it moved
    // nothing), its point text's baseline 0.88 em below, its box's the font's Latin ascent below.
    // So the block is written moved by the difference, and FireCraft's own top kept in `FMYf`.
    // Fireworks CS takes the top in whole pixels, cut down (a box 0.96 px lower came out 1 px
    // high), so the moved top is written whole.
    let baseline = top + 0.8 * size;
    let vertical = matches!(t.orientation, 1 | 3);
    // Vertical text's characters stand 0.88 em below too, in blocks as well. Text on a path hangs on
    // the path, not on its block.
    let cs_top = if t.auto_width || vertical { baseline - 0.88 * size } else { baseline - ascent };
    let shift = if t.path.is_some() { 0.0 } else { ((cs_top + oy).round() - oy - top) * 1000.0 };
    let shift = shift.round() / 1000.0;
    for tag in ["TOP", "BOT"] {
        if let Some(c) = n.children.iter_mut().find(|c| c.is(tag))
            && let Some(v) = c.as_float()
        {
            *c = Node::float(tag, v + shift);
        }
    }
    // Fireworks CS clips text it lays out itself to `LFT`..`BOT`, which for text on a path is where
    // the text came out (the block as typed is in `LFAf`.. alone): what FireCraft drew, with some
    // room for Fireworks CS's layout, or around the path when nothing is drawn.
    if let Some(tp) = &t.path {
        let drawn = t.cached.as_ref().map(|c| {
            let (w, h) = (f64::from(c.image.width()), f64::from(c.image.height()));
            (c.x as f64, c.y as f64, c.x as f64 + w, c.y as f64 + h, size / 4.0)
        });
        let around = || tp.path.bounds().map(|(x, y, w, h)| (x, y, x + w, y + h, 1.5 * size));
        if let Some((x0, y0, x1, y1, room)) = drawn.or_else(around) {
            let out = [x0 - room + ox, y0 - room + oy, x1 + room + ox, y1 + room + oy];
            for (tag, v) in ["LFT", "TOP", "RIT", "BOT"].into_iter().zip(out) {
                put(n, Node::float(tag, v.round()));
            }
        }
    }
    let along = |from: f64, to: f64| match t.runs.first().map_or(0, |r| r.align) {
        1 => (from + to) / 2.0,
        2 => to,
        _ => from,
    };
    let (kind, block) = if t.path.is_some() {
        (2, [l + ox, top + oy, r + ox, b + oy])
    } else if t.auto_width && vertical {
        (0, [r - size / 2.0 + ox, along(top, b) + shift + oy, 0.0, 0.0])
    } else if t.auto_width {
        (0, [along(l, r) + ox, baseline + oy, 0.0, 0.0])
    } else {
        (1, [l + ox, top + shift + oy, r + ox, b + shift + oy])
    };
    let mut fields = vec![];
    for (tag, v) in ["LFA", "TOA", "RIA", "BOA"].into_iter().zip(block) {
        fields.push(Node::float(tag, v));
    }
    fields.push(Node::int("TFT", kind));
    // After the block, where Fireworks CS writes them.
    let at = n.children.iter().position(|c| c.is("BOT")).map_or(n.children.len(), |i| i + 1);
    n.children.splice(at..at, fields);
    n.children.push(Node::bool("FML", true));
    if shift != 0.0 {
        n.children.push(Node::float("FMY", shift));
    }
}

fn write_text(t: &firecraft_doc::Text, raw: Option<&Node>, w: &mut Writer) -> Node {
    let mut n = raw.cloned().unwrap_or_else(|| Node::vector("TXT", vec![]));
    let (ox, oy) = w.origin;
    let cs = crate::read::cs_text(&n);
    // Fireworks CS's `LFT`..`BOT` is where its text came out (`BOT` its last line, below or above
    // the box it was given in `LFAf`..), which FireCraft doesn't lay out until the text changes:
    // an unchanged text keeps Fireworks CS's, moved with it.
    let cs_extent = raw.filter(|r| cs && !t.edited && r.int_of("TFT") == Some(1)).and_then(|r| {
        let (dx, dy) = (t.rect.0 + ox - r.float_of("LFA")?, t.rect.1 + oy - r.float_of("TOA")?);
        Some([
            r.float_of("LFT")? + dx,
            r.float_of("TOP")? + dy,
            r.float_of("RIT")? + dx,
            r.float_of("BOT")? + dy,
        ])
    });
    let block = cs_extent.unwrap_or([t.rect.0 + ox, t.rect.1 + oy, t.rect.2 + ox, t.rect.3 + oy]);
    for (tag, v) in ["LFT", "TOP", "RIT", "BOT"].into_iter().zip(block) {
        put(&mut n, Node::float(tag, v));
    }
    // The matrix, in document space (a move read from it is already in the block above).
    if t.matrix != Affine::IDENTITY || n.child("MTX").is_some() {
        let m = Affine::translate(ox, oy)
            .then(&t.matrix)
            .then(&Affine::translate(-ox, -oy));
        put(&mut n, matrix_node(&m));
    }
    if cs {
        // Fireworks CS's own record of where the block is.
        let (x, y, r, b) = match t.anchor {
            Some((ax, ay)) => (ax, ay, -ox, -oy),
            None => t.rect,
        };
        for (tag, v) in [("LFA", x + ox), ("TOA", y + oy), ("RIA", r + ox), ("BOA", b + oy)] {
            put(&mut n, Node::float(tag, v));
        }
    }
    // A text FireCraft wrote (`FMLb`) is written in full again, so a change of the document's
    // Text setting reaches it too.
    let rewrite = t.edited || raw.is_none() || n.child("FML").is_some();
    if !cs && rewrite {
        cs_block(&mut n, t, (ox, oy), !w.mx_text);
    }
    if rewrite {
        // Fireworks CS's stored story would no longer match the text.
        n.children.retain(|c| !c.is("DTA"));
        let first = t.runs.first();
        let color = to_argb(first.map_or(t.color, |r| r.color));
        match n.children.iter_mut().find(|c| c.is("PAT")) {
            Some(pat) => put(pat, Node::int("FCL", color)),
            None => n.children.push(Node::vector(
                "PAT",
                vec![
                    Node::int("BCL", 0xff00_0000),
                    Node::int("FCL", color),
                    Node::vector(
                        "FPL",
                        vec![
                            Node::string("CAT", "fc_Solid"),
                            Node::string("INM", "fn_Normal"),
                            Node::string("UNM", "fn_Normal"),
                            Node::bool("RDO", false),
                            Node::int("FTB", 0),
                            Node::int("FEF", 0),
                            Node::int("FSM", 2),
                            Node::int("FET", 1),
                            Node::int("FRD", 0),
                            Node::int("FRR", 0),
                            Node::int("FSH", 0),
                        ],
                    ),
                ],
            )),
        }
        for (tag, v) in [("BRP", 2), ("PTT", 1), ("RND", 0)] {
            if n.child(tag).is_none() {
                put(&mut n, Node::int(tag, v));
            }
        }
        put(&mut n, Node::bool("FOT", t.fill_over_stroke));
        for tag in ["TOX", "TOY"] {
            if n.child(tag).is_none() {
                put(&mut n, Node::float(tag, 0.0));
            }
        }
        put(&mut n, Node::int("ORI", i64::from(t.orientation)));
        put(&mut n, Node::int("XFM", 0));
        put(&mut n, Node::int("TAA", i64::from(t.anti_alias)));
        // The block grows with its text: typed after a click in Fireworks MX (0 when drawn to a
        // width), and all of Fireworks CS's point text (0 and CS wraps it at the width it had,
        // cutting off the lines below).
        let point = n.int_of("TFT") == Some(0);
        put(&mut n, Node::bool("ATE", point || t.auto_width));
        put(&mut n, Node::bool("ATK", t.auto_kern));
        if t.auto_width {
            put(&mut n, Node::int("FAW", 1));
        } else {
            n.children.retain(|c| !c.is("FAW"));
        }
        // Fonts named by the document's Text setting: as Fireworks MX finds them (Windows'
        // families, "Akrobat Black", bold "Arial"), or as Fireworks CS's text engine does (a regular
        // face by its family, others by PostScript name, see `FontDb::fireworks_name`; Fireworks
        // CS's own text keeps its PostScript names throughout), plus the first font's PostScript
        // name (`CFTs`), as CS writes it.
        let fonts = firecraft_text::FontDb::shared();
        let windows = |r: &firecraft_doc::TextRun| {
            let mut r = r.clone();
            // Bold and italic made up on top of the face are `BOLb`/`ITLb` in Fireworks CS's text;
            // Fireworks MX knows only the family's own.
            let (faux_bold, faux_italic) = (std::mem::take(&mut r.faux_bold), std::mem::take(&mut r.faux_italic));
            if w.mx_text {
                (r.bold, r.italic) = (r.bold || faux_bold, r.italic || faux_italic);
            }
            let named = if w.mx_text {
                fonts
                    .windows_name(&r.font, r.bold, r.italic)
                    .map(|name| (name.family, name.bold, name.italic))
            } else if t.cs_layout {
                fonts.postscript_name(&r.font, r.bold, r.italic)
            } else {
                fonts.fireworks_name(&r.font, r.bold, r.italic)
            };
            if let Some((font, bold, italic)) = named {
                (r.font, r.bold, r.italic) = (font, bold, italic);
            }
            (r.bold, r.italic) = (r.bold || faux_bold, r.italic || faux_italic);
            r
        };
        let runs: Vec<firecraft_doc::TextRun> = t.runs.iter().map(windows).collect();
        let start = runs.first().cloned().unwrap_or_else(|| windows(&default_run(t)));
        for a in run_nodes(&start, None, t.cs_layout) {
            put(&mut n, a);
        }
        // Fireworks CS's record names the first font's family (its runs and `CFTs` the face).
        if !w.mx_text
            && let Some((family, _)) = t
                .runs
                .first()
                .and_then(|r| fonts.family_and_style(&r.font, r.bold, r.italic))
        {
            put(&mut n, Node::string("FON", &family));
        }
        let ps = t
            .runs
            .first()
            .and_then(|r| fonts.windows_name(&r.font, r.bold, r.italic))
            .map(|name| name.ps_name)
            .filter(|p| !p.is_empty());
        n.children.retain(|c| !c.is("CFT"));
        if let Some(ps) = ps.filter(|_| !w.mx_text) {
            let at = n.children.iter().position(|c| c.is("FON")).map_or(n.children.len(), |i| i + 1);
            n.children.insert(at, Node::string("CFT", &ps));
        }
        let mut stream = Vec::new();
        // Fireworks CS starts the stream with every run attribute (FONs .. PSAf, FCLi before PINf);
        // without them it can't hand the text to its scripts (`textRuns` fails), though it draws
        // it. Fireworks MX writes the text alone.
        if (!w.mx_text || t.cs_layout)
            && let Some(first) = runs.first()
        {
            let mut head: Vec<Node> = run_nodes(first, None, t.cs_layout)
                .into_iter()
                .filter(|c| !c.is("KRN"))
                .collect();
            let at = head.iter().position(|c| c.is("PIN")).unwrap_or(head.len());
            head.insert(at, Node::int("FCL", to_argb(first.color)));
            stream.extend(head);
        }
        let mut before = runs.first().cloned().unwrap_or(start);
        for run in &runs {
            stream.extend(run_nodes(run, Some(&before), t.cs_layout));
            stream.push(Node::string("TRN", &run.text));
            before = run.clone();
        }
        // Text on a path: the mode, offset and the path itself.
        match &t.path {
            Some(tp) => {
                let path = write_element(&tp.path, w, 0);
                put(
                    &mut n,
                    Node::vector(
                        "TAP",
                        vec![
                            Node::int("TAM", i64::from(tp.mode)),
                            Node::float("CHO", tp.offset),
                            path,
                        ],
                    ),
                );
            }
            None if !t.on_path => n.children.retain(|c| !c.is("TAP")),
            None => {}
        }
        // The text and image come last, as Fireworks writes them.
        n.children.retain(|c| !c.is("TFS") && !c.is("IMG"));
        n.children.push(Node::vector("TFS", stream));
    }
    write_text_fill(t, &mut n, w);
    match &t.cached {
        Some(b) => {
            let image = write_bitmap(b, n.child("IMG"), w);
            put(&mut n, image);
        }
        None => n.children.retain(|c| !c.is("IMG")),
    }
    n
}

fn default_run(t: &firecraft_doc::Text) -> firecraft_doc::TextRun {
    firecraft_doc::TextRun {
        text: String::new(),
        font: t.font.clone(),
        size: t.size,
        color: t.color,
        bold: t.bold,
        italic: t.italic,
        faux_bold: false,
        faux_italic: false,
        underline: t.underline,
        h_scale: 1.0,
        tracking: 0.0,
        baseline_shift: 0.0,
        leading: 1.0,
        leading_px: false,
        align: 0,
        indent: 0.0,
        space_before: 0.0,
        space_after: 0.0,
    }
}

/// A run's attribute nodes: all of them, or those differing from `before`.
fn run_nodes(r: &firecraft_doc::TextRun, before: Option<&firecraft_doc::TextRun>, cs: bool) -> Vec<Node> {
    let mut out = Vec::new();
    let changed = |f: &dyn Fn(&firecraft_doc::TextRun) -> bool| before.is_none_or(f);
    if changed(&|b| b.font != r.font) {
        out.push(Node::string("FON", &r.font));
    }
    if changed(&|b| b.size != r.size) {
        out.push(Node::float("PTS", r.size));
    }
    if changed(&|b| b.bold != r.bold) {
        out.push(Node::bool("BOL", r.bold));
    }
    if changed(&|b| b.italic != r.italic) {
        out.push(Node::bool("ITL", r.italic));
    }
    if changed(&|b| b.underline != r.underline) {
        out.push(Node::bool("UND", r.underline));
    }
    if changed(&|b| b.h_scale != r.h_scale) {
        out.push(Node::float("HSC", r.h_scale));
    }
    if before.is_none() {
        out.push(Node::float("KRN", 0.0));
    }
    if changed(&|b| b.tracking != r.tracking) {
        out.push(Node::float("RKN", r.tracking * crate::read::tracking_unit(cs)));
    }
    if changed(&|b| b.baseline_shift != r.baseline_shift) {
        out.push(Node::float("BLS", r.baseline_shift));
    }
    if changed(&|b| b.leading != r.leading) {
        out.push(Node::float("LED", r.leading));
    }
    if changed(&|b| b.leading_px != r.leading_px) {
        out.push(Node::int("LDM", i64::from(r.leading_px)));
    }
    if changed(&|b| b.align != r.align) {
        out.push(Node::int("JST", i64::from(r.align)));
    }
    if changed(&|b| b.indent != r.indent) {
        out.push(Node::float("PIN", r.indent));
    }
    if changed(&|b| b.space_before != r.space_before) {
        out.push(Node::float("PSB", r.space_before));
    }
    if changed(&|b| b.space_after != r.space_after) {
        out.push(Node::float("PSA", r.space_after));
    }
    if before.is_some_and(|b| b.color != r.color) {
        out.push(Node::int("FCL", to_argb(r.color)));
    }
    out
}

/// Where an object's textures are tiled from, and what it covers: canvas pixels x, y, width,
/// height.
#[derive(Clone, Copy)]
struct TextureArea {
    origin: (f64, f64),
    region: (i64, i64, i64, i64),
}

impl TextureArea {
    /// Over a path's outline (its control points) and `margin` pixels around it.
    fn of_path(p: &Path) -> TextureArea {
        let pts = || p.contours.iter().flat_map(|c| c.points.iter());
        let ends = |at: f64, pred: f64, succ: f64| (at + pred.min(succ).min(0.0), at + pred.max(succ).max(0.0));
        let mut b = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for q in pts() {
            let (x, y) = (ends(q.x, q.pred.0, q.succ.0), ends(q.y, q.pred.1, q.succ.1));
            b = (b.0.min(x.0), b.1.min(y.0), b.2.max(x.1), b.3.max(y.1));
        }
        let m = p.stroke.as_ref().map_or(0.0, firecraft_doc::stroke_fw::margin)
            + p.fill.as_ref().map_or(0.0, |f| f.feather as f64)
            + 2.0;
        let (x, y) = ((b.0 - m).floor(), (b.1 - m).floor());
        let region = if x.is_finite() && y.is_finite() {
            (x as i64, y as i64, (b.2 + m - x).ceil() as i64, (b.3 + m - y).ceil() as i64)
        } else {
            (0, 0, 1, 1)
        };
        TextureArea { origin: firecraft_doc::stroke_fw::texture_origin(p), region }
    }

    /// Over a text's image; Fireworks tiles a text's texture from the canvas corner.
    fn of_text(t: &firecraft_doc::Text) -> TextureArea {
        let region = t.cached.as_ref().map_or((0, 0, 1, 1), |b| {
            (b.x, b.y, i64::from(b.image.width()), i64::from(b.image.height()))
        });
        TextureArea { origin: (0.0, 0.0), region }
    }
}

/// A texture node (`TXBv`/`TXFv { INMs MSKv }`). One scaled with its object is written as a plain
/// tile showing the result over `area`, which is what Fireworks draws, followed by FireCraft's
/// `FTPv { FTMs MSKv }`: the texture's own tile and where it lies, for reading it back unchanged.
fn texture_node(tag: &str, t: &firecraft_doc::Texture, area: TextureArea, w: &mut Writer) -> Node {
    let baked = t.baked(area.origin, area.region);
    let mut kids = vec![Node::string("INM", &t.name)];
    // A user texture's short name, after INMs as Fireworks writes it.
    if let Some(short) = &t.display_name {
        kids.push(Node::string("UNM", short));
    }
    kids.push(mask_node(baked.as_ref().unwrap_or(t), w));
    if baked.is_some()
        && let Some(p) = &t.placement
    {
        let lies = format!("{} {} {} {} {} {}", p.a, p.b, p.c, p.d, p.e, p.f);
        kids.push(Node::vector("FTP", vec![Node::string("FTM", &lies), mask_node(t, w)]));
    }
    Node::vector(tag, kids)
}

/// A texture's mask (`MSKv { WPXi HPXi TSZi{100} TILv }`): tiles of 256 x 256 coverage bytes,
/// written once per texture and shared by every path using it.
fn mask_node(t: &firecraft_doc::Texture, w: &mut Writer) -> Node {
    const TS: u32 = 256;
    let known = w
        .texture_tiles
        .iter()
        .find(|(m, width, _)| (std::sync::Arc::ptr_eq(m, &t.mask) || **m == *t.mask) && *width == t.width)
        .map(|e| e.2.clone());
    let ids = known.unwrap_or_else(|| {
        let mut ids = Vec::new();
        for ty in (0..t.height).step_by(TS as usize) {
            for tx in (0..t.width).step_by(TS as usize) {
                let mut data = vec![0u8; (TS * TS) as usize];
                for y in 0..TS.min(t.height - ty) {
                    for x in 0..TS.min(t.width - tx) {
                        if let (Some(d), Some(v)) = (
                            data.get_mut((y * TS + x) as usize),
                            t.mask.get(((ty + y) * t.width + tx + x) as usize),
                        ) {
                            *d = *v;
                        }
                    }
                }
                let id = w.tile_id();
                // Fireworks marks mask tiles with flags 1 and refuses a file whose texture
                // tiles lack it (verified with tools/fwmx-oracle).
                let mut tile = Tile::new(id, data);
                tile.flags = 1;
                w.tiles.push(tile);
                ids.push(id);
            }
        }
        w.texture_tiles.push((t.mask.clone(), t.width, ids.clone()));
        ids
    });
    Node::vector(
        "MSK",
        vec![
            Node::int("WPX", t.width as i64),
            Node::int("HPX", t.height as i64),
            Node::int("TSZ", TS as i64),
            Node::vector("TIL", ids.into_iter().map(|id| Node::int("TID", id as i64)).collect()),
        ],
    )
}

fn contour_node(c: &Contour, origin: (f64, f64)) -> Node {
    let points = c
        .points
        .iter()
        .map(|p| {
            // Absolute coordinates; a control point equal to its anchor is omitted (as Fireworks does).
            let (ax, ay) = (p.x + origin.0, p.y + origin.1);
            let mut kids = vec![Node::float("XLC", ax), Node::float("YLC", ay)];
            if p.pred != (0.0, 0.0) {
                kids.push(Node::float("XPC", ax + p.pred.0));
                kids.push(Node::float("YPC", ay + p.pred.1));
            }
            if p.succ != (0.0, 0.0) {
                kids.push(Node::float("XSC", ax + p.succ.0));
                kids.push(Node::float("YSC", ay + p.succ.1));
            }
            Node::vector("PBT", kids)
        })
        .collect::<Vec<_>>();
    let mut kids = vec![
        Node::bool("ISC", c.closed),
        Node::float("BSL", 0.0),
        Node::int("PPC", points.len() as i64),
    ];
    kids.extend(points);
    Node::vector("PBP", kids)
}

/// Write fill `f` into an object's attributes (`PATv`): colour, preset, texture. Returns the
/// gradient or pattern handles to put on the object.
fn put_fill(attrs: &mut Node, f: &firecraft_doc::Fill, area: TextureArea, w: &mut Writer) -> Option<Handles> {
    let mut handles = None;
    if let Some(g) = &f.gradient {
        handles = Some((g.start, g.end, g.side));
    }
    if let Some(q) = &f.pattern {
        handles = Some((q.start, q.end, q.side));
    }
    put(attrs, Node::int("FCL", to_argb(f.color)));
    if attrs.child("FPL").is_none() {
        attrs.children.push(fill_preset());
    }
    if let Some(fpl) = attrs.child_mut("FPL") {
        write_fill_kind(fpl, f, w);
        put(fpl, Node::int("FTB", f.texture_amount.min(1000) as i64));
        put(fpl, Node::int("FSM", if f.texture_transparent { 1 } else { 2 }));
    }
    if let Some(t) = &f.texture {
        let txf = texture_node("TXF", t, area, w);
        match attrs.children.iter_mut().find(|c| c.is("TXF")) {
            Some(c) => *c = txf,
            None => {
                // After TXBv (Fireworks' order: BPL, FPL, TXB, TXF).
                let at = attrs
                    .children
                    .iter()
                    .rposition(|c| c.is("TXB") || c.is("BPL") || c.is("FPL"))
                    .map_or(attrs.children.len(), |i| i + 1);
                attrs.children.insert(at, txf);
            }
        }
    }
    handles
}

/// Write an object's stroke (or its absence) into its attributes (`PATv`).
fn put_stroke(attrs: &mut Node, stroke: Option<&firecraft_doc::Stroke>, area: TextureArea, w: &mut Writer) {
    match stroke {
        Some(s) => {
            put(attrs, Node::int("BCL", to_argb(s.color)));
            // The file's brush preset, in step with FireCraft's stroke settings; new
            // strokes get FireCraft's pencil.
            let mut bpl = s
                .brush
                .clone()
                .or_else(|| attrs.child("BPL").cloned())
                .unwrap_or_else(|| firecraft_doc::stroke_fw::pencil_preset(s));
            firecraft_doc::stroke_fw::sync_preset(&mut bpl, s);
            put(attrs, bpl);
            if let Some(t) = &s.texture {
                let txb = texture_node("TXB", t, area, w);
                match attrs.children.iter_mut().find(|c| c.is("TXB")) {
                    Some(c) => *c = txb,
                    None => {
                        let at = attrs
                            .children
                            .iter()
                            .rposition(|c| c.is("BPL") || c.is("FPL"))
                            .map_or(attrs.children.len(), |i| i + 1);
                        attrs.children.insert(at, txb);
                    }
                }
            }
        }
        None => attrs.children.retain(|c| !c.is("BPL")),
    }
}

/// Fireworks' order of an object's attributes (others after, as they were).
fn order_attributes(attrs: &mut Node) {
    const ORDER: [&str; 6] = ["BCL", "FCL", "BPL", "FPL", "TXB", "TXF"];
    attrs
        .children
        .sort_by_key(|c| ORDER.iter().position(|t| c.is(t)).unwrap_or(ORDER.len()));
}

type Handles = ((f64, f64), (f64, f64), (f64, f64));

/// Put fill handles (`PSXf`..`PFYf`, document space) on object node `n`.
fn put_fill_handles(n: &mut Node, (s, e, f): Handles, w: &Writer) {
    let (ox, oy) = w.origin;
    let handles = [
        ("PSX", s.0 + ox),
        ("PSY", s.1 + oy),
        ("PEX", e.0 + ox),
        ("PEY", e.1 + oy),
        ("PFX", f.0 + ox),
        ("PFY", f.1 + oy),
    ];
    for (tag, v) in handles {
        put(n, Node::float(tag, v));
    }
    // Fireworks MX ignores the handles without this flag.
    put(n, Node::bool("PCF", true));
    if n.is("TXT") {
        place_text_handles(n);
    }
    // A rectangle repeats them in its primitive record, which is the one MX uses.
    if let Some(pri) = n.child_mut("PRI") {
        for (tag, v) in handles {
            put(pri, Node::float(tag, v));
        }
        put(pri, Node::bool("PCF", true));
    }
}

/// A text's fill handles where Fireworks MX writes them and only reads them, in its header:
/// `... TOXf TOYf OPAi ORIi PCFb PSXf..PFYf MTXv XFMi ...` (gym2.png, saved by MX). Appended at the
/// end of the record, as FireCraft put them on new text until 0.5.3, MX ignores them and its
/// gradient has no length (emoji_fc.png, the user, 2026-12-21).
fn place_text_handles(n: &mut Node) {
    const HANDLES: [&str; 7] = ["PCF", "PSX", "PSY", "PEX", "PEY", "PFX", "PFY"];
    let moved: Vec<Node> = HANDLES
        .iter()
        .filter_map(|t| {
            let i = n.children.iter().position(|c| c.is(t))?;
            Some(n.children.remove(i))
        })
        .collect();
    let at = n
        .children
        .iter()
        .rposition(|c| ["TOX", "TOY", "BLD", "OPA", "ORI"].iter().any(|t| c.is(t)))
        .map_or(n.children.len(), |i| i + 1);
    n.children.splice(at..at, moved);
}

fn write_path(p: &Path, raw: Option<&Node>, w: &mut Writer) -> Node {
    let defaults = Node::vector(
        "PTH",
        vec![
            Node::vector("PAT", vec![]),
            Node::int("BRP", 1),
            Node::int("PTT", 0),
            Node::bool("FOT", false),
        ],
    );
    let mut n = raw.cloned().unwrap_or_else(|| defaults.clone());
    // A partial record (FireCraft's characters from text carry only `PTTi`): the rest from the
    // defaults, in their order.
    for (i, d) in defaults.children.iter().enumerate() {
        if n.child(&String::from_utf8_lossy(&d.tag)[..3]).is_none() {
            n.children.insert(i.min(n.children.len()), d.clone());
        }
    }
    if n.child("RND").is_none() {
        w.next_rnd += 1;
        let at = n
            .children
            .iter()
            .position(|c| c.is("FOT"))
            .map(|i| i + 1)
            .unwrap_or(n.children.len());
        n.children.insert(at, Node::int("RND", w.next_rnd));
    }
    let pbl = Node::vector(
        "PBL",
        p.contours.iter().map(|c| contour_node(c, w.origin)).collect(),
    );
    // Geometry the original file had, rebuilt the same way: if unchanged, keep Fireworks' cached
    // stroke polyline (PCLv); otherwise drop it so it is recomputed.
    let unchanged = raw
        .and_then(|r| r.child("PBL"))
        .map(|old| same_geometry(old, &pbl))
        .unwrap_or(false);
    if !unchanged {
        n.children.retain(|c| !c.is("PCL"));
        put(&mut n, pbl);
    }
    // A rectangle primitive (PRIv): Fireworks rebuilds the shape from this record, not from
    // the points, so it is written from the model; a plain path has none.
    match &p.rect_in_step() {
        Some(r) => write_rect(&mut n, r, w.origin),
        None => n.children.retain(|c| !c.is("PRI")),
    }
    // Texture origin (`TOXf`/`TOYf`, after `RNDi` as Fireworks writes it).
    let (tx, ty) = firecraft_doc::stroke_fw::texture_origin(p);
    for (tag, v) in [("TOX", tx + w.origin.0), ("TOY", ty + w.origin.1)] {
        match n.children.iter_mut().find(|c| c.is(tag)) {
            Some(c) => *c = Node::float(tag, v),
            None => {
                let at = n
                    .children
                    .iter()
                    .position(|c| c.is("RND") || c.is("TOX"))
                    .map_or(n.children.len(), |i| i + 1);
                n.children.insert(at, Node::float(tag, v));
            }
        }
    }
    let mut gradient_handles = None;
    let area = TextureArea::of_path(p);
    if let Some(attrs) = n.child_mut("PAT") {
        match &p.fill {
            Some(f) => gradient_handles = put_fill(attrs, f, area, w),
            None => attrs.children.retain(|c| !c.is("FPL")),
        }
        put_stroke(attrs, p.stroke.as_ref(), area, w);
        // Fireworks MX refuses a path whose attributes lack either colour, even when there is no
        // stroke or no fill (verified with tools/fwmx-oracle). Order as Fireworks writes: BCL, FCL.
        if attrs.child("FCL").is_none() {
            attrs.children.insert(0, Node::int("FCL", to_argb(Rgba::BLACK)));
        }
        if attrs.child("BCL").is_none() {
            attrs.children.insert(0, Node::int("BCL", to_argb(Rgba::BLACK)));
        }
        // Fireworks' order (others after, as they were).
        const ORDER: [&str; 6] = ["BCL", "FCL", "BPL", "FPL", "TXB", "TXF"];
        attrs
            .children
            .sort_by_key(|c| ORDER.iter().position(|t| c.is(t)).unwrap_or(ORDER.len()));
    }
    // Stroke placement (`BRPi`: 0 inside, 1 centred, 2 outside).
    if let Some(st) = &p.stroke {
        put(&mut n, Node::int("BRP", st.placement.min(2) as i64));
    }
    // Gradient handles follow the object when it is moved or scaled.
    if let Some(h) = gradient_handles {
        put_fill_handles(&mut n, h, w);
    }
    n
}

/// Write a rectangle primitive's record (`PRIv`, after the points, as Fireworks MX does) and
/// mark the path as one (`PTTi` 1). The record's points (transform origin `TOXf`/`TOYf`, fill
/// handles `PSXf`..`PFYf`, also kept on the path) follow the change of matrix; a new record
/// puts them at the matrix origin, as Fireworks does.
fn write_rect(n: &mut Node, r: &RectShape, origin: (f64, f64)) {
    let m = Affine::translate(origin.0, origin.1).then(&r.matrix);
    let old = n.child("PRI").map(|p| crate::read::matrix_of(p.child("MTX")));
    let delta = old.and_then(|o| o.invert()).map(|inv| m.then(&inv));
    let (zx, zy) = m.apply(0.0, 0.0);
    let move_points = |node: &mut Node| {
        for (tx, ty) in [("TOX", "TOY"), ("PSX", "PSY"), ("PEX", "PEY"), ("PFX", "PFY")] {
            let (x, y) = match (&delta, node.float_of(tx), node.float_of(ty)) {
                (Some(d), Some(x), Some(y)) => d.apply(x, y),
                (None, Some(_), Some(_)) => (zx, zy),
                _ => continue,
            };
            put(node, Node::float(tx, x));
            put(node, Node::float(ty, y));
        }
    };
    let mut pri = n.child("PRI").cloned().unwrap_or_else(|| {
        Node::vector(
            "PRI",
            vec![
                Node::bool("PCF", true),
                Node::float("PSX", 0.0),
                Node::float("PSY", 0.0),
                Node::float("PEX", 0.0),
                Node::float("PEY", 0.0),
                Node::float("PFX", 0.0),
                Node::float("PFY", 0.0),
            ],
        )
    });
    move_points(&mut pri);
    put(
        &mut pri,
        Node::vector(
            "MTX",
            vec![
                Node::float("M00", m.a),
                Node::float("M01", m.b),
                Node::float("M02", m.g),
                Node::float("M10", m.c),
                Node::float("M11", m.d),
                Node::float("M12", m.h),
                Node::float("M20", m.e),
                Node::float("M21", m.f),
                Node::float("M22", m.i),
            ],
        ),
    );
    put(
        &mut pri,
        Node::vector(
            "RCT",
            vec![
                Node::float("RDS", r.roundness),
                Node::float("LFT", r.left),
                Node::float("TOP", r.top),
                Node::float("RIT", r.right),
                Node::float("BOT", r.bottom),
            ],
        ),
    );
    if n.child("PRI").is_none() {
        // The path's own copy of the points, after RNDi (Fireworks' order).
        let at = n
            .children
            .iter()
            .position(|c| c.is("RND"))
            .map_or(n.children.len(), |i| i + 1);
        let fresh = [
            Node::float("TOX", zx),
            Node::float("TOY", zy),
            Node::bool("PCF", true),
            Node::float("PSX", zx),
            Node::float("PSY", zy),
            Node::float("PEX", zx),
            Node::float("PEY", zy),
            Node::float("PFX", zx),
            Node::float("PFY", zy),
        ];
        let fresh: Vec<Node> = fresh
            .into_iter()
            .filter(|f| n.children.iter().all(|c| c.tag != f.tag))
            .collect();
        for (k, node) in fresh.into_iter().enumerate() {
            n.children.insert(at + k, node);
        }
        n.children.push(pri);
    } else {
        move_points(n);
        put(n, pri);
    }
    put(n, Node::int("PTT", 1));
}

fn same_geometry(old: &Node, new: &Node) -> bool {
    // Each contour: whether it's closed, and its points with their handles (one that isn't
    // stored is at its point).
    let contours = |n: &Node| -> Vec<(bool, Vec<[f64; 6]>)> {
        n.children_tagged("PBP")
            .map(|c| {
                let points = c
                    .children_tagged("PBT")
                    .map(|p| {
                        let (x, y) = (p.float_of("XLC").unwrap_or(0.0), p.float_of("YLC").unwrap_or(0.0));
                        let or = |t: &str, at: f64| p.float_of(t).unwrap_or(at);
                        [x, y, or("XPC", x), or("YPC", y), or("XSC", x), or("YSC", y)]
                    })
                    .collect();
                (c.bool_of("ISC").unwrap_or(false), points)
            })
            .collect()
    };
    let near = |a: &[f64; 6], b: &[f64; 6]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.005);
    let (old, new) = (contours(old), contours(new));
    old.len() == new.len()
        && old.iter().zip(&new).all(|((closed, a), (closed_now, b))| {
            closed == closed_now && a.len() == b.len() && a.iter().zip(b).all(|(a, b)| near(a, b))
        })
}

/// Solid fill preset as Fireworks MX writes it.
/// A gradient type's Fireworks number (`FSHi`), solid fills 0.
fn fill_shape(category: &str) -> i64 {
    match category {
        "fc_Linear" => 2,
        "fc_Circular" => 3,
        "fc_Conical" => 4,
        "fc_Satin" => 5,
        "fc_Pinch" => 7,
        "fc_Folds" => 8,
        "fc_Elliptical" => 9,
        "fc_Rectangular" => 10,
        "fc_Bars" => 12,
        "fc_Ripple" => 13,
        "fc_Waves" => 14,
        "fc_Pattern" => 15,
        "fc_WebDither" => 16,
        _ => 0,
    }
}

/// Write what kind of fill this is into its preset (`FPLv`): category, edge, gradient ramp.
fn write_fill_kind(fpl: &mut Node, f: &firecraft_doc::Fill, w: &mut Writer) {
    let changed = fpl.str_of("CAT") != Some(f.category.as_str());
    put(fpl, Node::string("CAT", &f.category));
    if changed {
        // Fireworks' names when the category is changed.
        let name = if f.gradient.is_some() || f.pattern.is_some() || f.dither.is_some() {
            "Solid"
        } else {
            "fn_Normal"
        };
        put(fpl, Node::string("INM", name));
        put(fpl, Node::string("UNM", name));
    }
    put(fpl, Node::int("FEF", f.feather as i64));
    put(fpl, Node::int("FET", i64::from(f.anti_alias || f.feather > 0)));
    put(fpl, Node::int("FSH", fill_shape(&f.category)));
    if let Some(q) = &f.pattern {
        let image = write_bitmap(
            &Bitmap {
                x: -(w.origin.0 as i64),
                y: -(w.origin.1 as i64),
                image: q.image.clone(),
            },
            None,
            w,
        );
        put(
            fpl,
            Node::vector("FPT", vec![Node::string("INM", &q.name), image]),
        );
    } else {
        fpl.children.retain(|c| !c.is("FPT"));
    }
    const DITHER_TAGS: [&str; 4] = ["FD1", "FD2", "FD3", "FD4"];
    match f.dither {
        Some(tile) => {
            for (tag, c) in DITHER_TAGS.iter().zip(tile) {
                put(fpl, Node::int(tag, to_argb(c)));
            }
            put(fpl, Node::bool("FDT", f.dither_transparent));
        }
        None => fpl.children.retain(|c| !DITHER_TAGS.iter().any(|t| c.is(t))),
    }
    match &f.gradient {
        Some(g) => {
            let ramp = |tag: &str, stops: &[(f32, i64)]| {
                let mut kids = vec![Node::int("FNC", stops.len() as i64)];
                kids.extend(stops.iter().map(|(p, c)| {
                    Node::vector("FGI", vec![Node::float("FGP", *p as f64), Node::int("FGC", *c)])
                }));
                Node::vector(tag, kids)
            };
            let colors: Vec<(f32, i64)> = g
                .colors
                .iter()
                .map(|(p, c)| (*p, to_argb(Rgba { a: 255, ..*c })))
                .collect();
            let default_opacity = [(0.0, 255), (1.0, 255)];
            let stops: &[(f32, u8)] = if g.opacity.is_empty() {
                &default_opacity
            } else {
                &g.opacity
            };
            // The opacity ramp keeps opacity in each stop's alpha byte.
            let opacity: Vec<(f32, i64)> = stops
                .iter()
                .map(|(p, a)| (*p, to_argb(Rgba::new(0, 0, 0, *a))))
                .collect();
            let name = fpl
                .child("FGL")
                .and_then(|l| l.str_of("INM"))
                .unwrap_or("cn_BlackWhite")
                .to_owned();
            put(
                fpl,
                Node::vector(
                    "FGL",
                    vec![
                        Node::string("CAT", "cc_GradientColors"),
                        Node::string("INM", &name),
                        ramp("FGV", &colors),
                        Node::vector("FGY", vec![ramp("FG0", &colors), ramp("FG1", &opacity)]),
                    ],
                ),
            );
        }
        None => fpl.children.retain(|c| !c.is("FGL")),
    }
}

fn fill_preset() -> Node {
    Node::vector(
        "FPL",
        vec![
            Node::string("CAT", "fc_Solid"),
            Node::string("INM", "fn_Normal"),
            Node::string("UNM", "fn_Normal"),
            Node::bool("RDO", false),
            Node::int("FTB", 0),
            Node::int("FEF", 0),
            Node::int("FSM", 2),
            Node::int("FET", 1),
            Node::bool("FRD", false),
            Node::int("FRR", 0),
            Node::int("FSH", 0),
        ],
    )
}

/// "Pencil / 1-Pixel Anti-Aliased"-style brush preset (field values as in Fireworks MX output).
#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_doc::{BezierPoint, Fill};
    use firecraft_raster::RgbaImage;

    fn sample() -> Document {
        let mut img = RgbaImage::new(200, 130, Rgba::WHITE);
        img.set(150, 129, Rgba::new(10, 20, 30, 128));
        let mut doc = Document::from_image(img, None);
        let path = Path {
            contours: vec![Contour {
                closed: true,
                points: vec![
                    BezierPoint::corner(10.0, 10.0),
                    BezierPoint::corner(60.0, 10.0),
                    BezierPoint::corner(35.0, 50.0),
                ],
            }],
            fill: Some(Fill {
                color: Rgba::new(0, 102, 153, 255),
                category: "fc_Solid".into(),
                anti_alias: true,
                feather: 0,
                pattern: None,
                dither: None,
                dither_transparent: false,
                gradient: None,
                texture: None,
                texture_amount: 0,
                texture_transparent: false,
            }),
            stroke: None,
            rect: None,
            pcl: None,
            texture_origin: None,
        };
        doc.layers[0].cells[0].push(Element::new(ElementKind::Path(path)));
        doc
    }

    /// Edits of an opened path that leave its anchor points where they were are saved too: a
    /// closed or opened contour, a bent handle, two contours connected into one (Combine
    /// Paths > Join) or one taken apart. They used to count as no change.
    #[test]
    fn edits_that_keep_the_points_are_saved() {
        fn path(doc: &mut Document) -> &mut Path {
            let last = doc.layers[0].cells[0].last_mut().expect("an object");
            match &mut last.kind {
                ElementKind::Path(p) => p,
                other => panic!("not a path: {other:?}"),
            }
        }
        fn saved_with(doc: &Document, edit: impl Fn(&mut Path)) -> (Document, Path) {
            let mut doc = doc.clone();
            edit(path(&mut doc));
            let edited = path(&mut doc).clone();
            let mut back = crate::open(&crate::save_fireworks_png(&doc).unwrap(), None).unwrap();
            assert_eq!(path(&mut back).contours, edited.contours);
            (back, edited)
        }
        let opened = crate::open(&crate::save_fireworks_png(&sample()).unwrap(), None).unwrap();
        saved_with(&opened, |p| p.contours[0].closed = false);
        saved_with(&opened, |p| p.contours[0].points[1].succ = (12.0, -7.0));
        let line = |x: f64| Contour {
            closed: false,
            points: vec![BezierPoint::corner(x, 20.0), BezierPoint::corner(x + 30.0, 20.0)],
        };
        let (two, _) = saved_with(&opened, |p| p.contours = vec![line(10.0), line(60.0)]);
        let (one, _) = saved_with(&two, |p| {
            let mut second = p.contours.remove(1);
            p.contours[0].points.append(&mut second.points);
        });
        saved_with(&one, |p| p.contours = vec![line(10.0), line(60.0)]);
    }

    #[test]
    fn save_then_open_preserves_document() {
        let doc = sample();
        let bytes = crate::save_fireworks_png(&doc).unwrap();
        let back = crate::open(&bytes, None).unwrap();
        assert_eq!((back.width, back.height), (200, 130));
        assert_eq!(back.layers.len(), 2);
        assert!(back.layers[1].web);
        let els = back.layers[0].elements(0);
        assert_eq!(els.len(), 2);
        let ElementKind::Bitmap(b) = &els[0].kind else {
            panic!("bitmap expected")
        };
        assert_eq!(
            b.image,
            match &doc.layers[0].cells[0][0].kind {
                ElementKind::Bitmap(o) => o.image.clone(),
                _ => unreachable!(),
            }
        );
        assert_eq!(back.render(0), doc.render(0));
        // A second save of the re-opened document is stable.
        let again = crate::save_fireworks_png(&back).unwrap();
        assert_eq!(crate::open(&again, None).unwrap().render(0), doc.render(0));
    }

    /// The sample's path masking a bitmap ("mask to image", grayscale), saved and opened again.
    fn masked_sample() -> Document {
        let mut doc = sample();
        let cell = &mut doc.layers[0].cells[0];
        let mask = cell.pop().expect("path");
        let content = Element::new(ElementKind::Bitmap(firecraft_doc::Bitmap {
            x: 0,
            y: 0,
            image: RgbaImage::new(80, 60, Rgba::new(200, 0, 0, 255)),
        }));
        cell.push(Element::new(ElementKind::Masked {
            content: vec![content],
            mask: Box::new(mask),
            mode: MaskMode::Grayscale,
            cache: None,
            cache_key: 0,
            flags: Default::default(),
        }));
        crate::open(&crate::save_fireworks_png(&doc).unwrap(), None).unwrap()
    }

    fn cache_bounds(doc: &Document) -> Option<(f64, f64, f64, f64)> {
        match &doc.layers[0].elements(0).last()?.kind {
            ElementKind::Masked { cache, .. } => cache.as_ref()?.bounds(),
            _ => None,
        }
    }

    #[test]
    fn a_vector_mask_saves_a_cache_that_follows_it() {
        // A vector mask gets the cached render Fireworks saves with it: the mask's bounds.
        let doc = masked_sample();
        assert_eq!(cache_bounds(&doc), Some((10.0, 10.0, 50.0, 40.0)));
        let again = crate::open(&crate::save_fireworks_png(&doc).unwrap(), None).unwrap();
        assert_eq!(cache_bounds(&again), Some((10.0, 10.0, 50.0, 40.0)));
        // Moving only the mask: the next save draws the cache where the mask is.
        let mut moved = doc.clone();
        if let ElementKind::Masked { mask, .. } = &mut moved.layers[0].cells[0][1].kind {
            mask.translate(20.0, 5.0);
        }
        let back = crate::open(&crate::save_fireworks_png(&moved).unwrap(), None).unwrap();
        assert_eq!(cache_bounds(&back), Some((30.0, 15.0, 50.0, 40.0)));
        assert_eq!(back.render(0), moved.render(0));
    }

    #[test]
    fn mask_flags_and_modes_survive_a_save() {
        // MX's file: MNAb, LNKb and MENb as measured, and the mode in GRTi.
        let check = |mode: MaskMode, flags: firecraft_doc::MaskFlags| {
            let mut doc = masked_sample();
            if let ElementKind::Masked { mode: m, flags: f, .. } = &mut doc.layers[0].cells[0][1].kind {
                *m = mode;
                *f = flags;
            }
            let back = crate::open(&crate::save_fireworks_png(&doc).unwrap(), None).unwrap();
            match &back.layers[0].elements(0)[1].kind {
                ElementKind::Masked { mode: m, flags: f, .. } => (*m, *f),
                _ => panic!("masked object expected"),
            }
        };
        let off = firecraft_doc::MaskFlags {
            linked: false,
            enabled: false,
            show_attrs: true,
        };
        assert_eq!(check(MaskMode::PathOutline, off), (MaskMode::PathOutline, off));
        let on = firecraft_doc::MaskFlags::default();
        assert_eq!(check(MaskMode::Grayscale, on), (MaskMode::Grayscale, on));
    }

    /// A hidden member of a path-outline group mask is saved for Fireworks as an empty hidden
    /// group (so MX and CS6, which would still mask with it, look the same as FireCraft), the
    /// member itself in `FHMv`; FireCraft reads the member back. A shown member and grayscale
    /// masks are saved as before.
    #[test]
    fn hidden_members_of_a_path_outline_mask_hide_from_fireworks() {
        let mut doc = masked_sample();
        let ElementKind::Masked { mask, mode, .. } = &mut doc.layers[0].cells[0][1].kind else {
            panic!("masked object expected")
        };
        let mut hidden = (**mask).clone();
        hidden.translate(80.0, 40.0);
        hidden.visible = false;
        hidden.name = Some("hidden".into());
        **mask = Element::new(ElementKind::Group(vec![(**mask).clone(), hidden]));
        *mode = MaskMode::PathOutline;
        let bytes = crate::save_fireworks_png(&doc).unwrap();
        // What Fireworks reads: the mask group's top member (written first) is an empty hidden
        // group carrying the path.
        let tree = firecraft_fwpng::FwPng::read(&bytes).unwrap().tree().unwrap().unwrap();
        let find = |n: &Node, f: &dyn Fn(&Node) -> bool| -> bool {
            fn walk(n: &Node, f: &dyn Fn(&Node) -> bool) -> bool {
                f(n) || n.children.iter().any(|c| walk(c, f))
            }
            walk(n, f)
        };
        let placeholder = |n: &Node| {
            n.is("GRP")
                && n.child("VIS").is_some()
                && n.child("ELM").is_some_and(|e| e.children.is_empty())
                && n.child("FHM").is_some_and(|f| f.children.first().is_some_and(|p| p.is("PTH")))
        };
        assert!(find(&tree, &placeholder));
        let back = crate::open(&bytes, None).unwrap();
        let ElementKind::Masked { mask, .. } = &back.layers[0].elements(0)[1].kind else {
            panic!("masked object expected")
        };
        let ElementKind::Group(members) = &mask.kind else { panic!("group mask expected") };
        assert_eq!(members.len(), 2);
        assert!(matches!(members[1].kind, ElementKind::Path(_)));
        assert_eq!((members[1].visible, members[1].name.as_deref()), (false, Some("hidden")));
        assert_eq!(back.render(0), doc.render(0));
        // Shown, it is written as itself.
        if let ElementKind::Masked { mask, .. } = &mut doc.layers[0].cells[0][1].kind
            && let ElementKind::Group(m) = &mut mask.kind
        {
            m[1].visible = true;
        }
        let tree = firecraft_fwpng::FwPng::read(&crate::save_fireworks_png(&doc).unwrap()).unwrap().tree().unwrap().unwrap();
        assert!(!find(&tree, &|n: &Node| n.is("FHM")));
    }

    #[test]
    fn flat_png_opens_as_one_bitmap() {
        let img = RgbaImage::new(3, 2, Rgba::new(1, 2, 3, 4));
        let png = crate::encode_png(&img, 72.0).unwrap();
        let doc = crate::open(&png, Some("x.png".into())).unwrap();
        assert_eq!(doc.render(0).get(2, 1), Some(Rgba::new(1, 2, 3, 4)));
        assert_eq!(doc.title(), "x.png");
    }
}

/// Live Effects: `EFLv` rebuilt from the object's list (parameters as stored, so an unchanged
/// list comes out identical). New lists go where Fireworks puts them: after `PATv` (paths),
/// before `ELMv` (groups), else last.
fn write_effect_list(n: &mut Node, list: &[firecraft_doc::EffectEntry], cs: bool) {
    let at = n.children.iter().position(|c| c.is("EFL"));
    match (list.is_empty(), at) {
        (true, Some(i)) => {
            // Keep an empty list as read; drop one whose effects were all removed.
            if n.children.get(i).is_some_and(|c| c.child("EPS").is_some()) {
                n.children.remove(i);
            }
        }
        (true, None) => {}
        (false, Some(i)) => {
            if let Some(slot) = n.children.get_mut(i) {
                let prev = slot.clone();
                *slot = firecraft_doc::effects::write_list(list, Some(&prev), cs);
            }
        }
        (false, None) => {
            let efl = firecraft_doc::effects::write_list(list, None, cs);
            if let Some(i) = n.children.iter().position(|c| c.is("PAT")) {
                n.children.insert(i + 1, efl);
            } else if let Some(i) = n.children.iter().position(|c| c.is("ELM")) {
                n.children.insert(i, efl);
            } else {
                n.children.push(efl);
            }
        }
    }
}

#[cfg(test)]
mod single_colour_tile_tests {
    use firecraft_doc::{Bitmap, Document, Element, ElementKind};
    use firecraft_fwpng::Node;
    use firecraft_raster::{Rgba, RgbaImage};

    fn tile_entries(root: &Node) -> Vec<(String, u32)> {
        fn walk(n: &Node, out: &mut Vec<(String, u32)>) {
            if n.is("TIL") {
                out.extend(n.children.iter().map(|c| (c.tag_str().to_owned(), c.as_u32().unwrap_or(0))));
            }
            n.children.iter().for_each(|c| walk(c, out));
        }
        let mut out = Vec::new();
        walk(root, &mut out);
        out
    }

    #[test]
    fn single_colour_tiles_are_written_as_tmci_and_read_back() {
        // 300x200: green, but a red dot in the bottom-right tile; a 100x80 all-blue image; a
        // fully transparent 50x50 one.
        let mut green = RgbaImage::new(300, 200, Rgba::new(0, 255, 0, 255));
        green.set(290, 190, Rgba::new(255, 0, 0, 255));
        let mut doc = Document::new(400, 300, 72.0, None);
        let cell = doc.layers[0].elements_mut(0).expect("a cell");
        for (x, image) in [
            (0, green),
            (0, RgbaImage::new(100, 80, Rgba::new(0, 0, 255, 255))),
            (300, RgbaImage::new(50, 50, Rgba::TRANSPARENT)),
        ] {
            cell.push(Element::new(ElementKind::Bitmap(Bitmap { x, y: 0, image })));
        }
        let (root, tiles) = super::fireworks_tree(&doc);
        let entries = tile_entries(&root);
        let tmc = |c: u32| ("TMC".to_owned(), c);
        // Objects are written top first: transparent (one tile), blue (one), green (six, the
        // last one, with the dot, stored). One with a single colour has its first tile stored, or
        // Fireworks CS6 would open both as the same bitmap.
        assert_eq!((entries[0].0.as_str(), entries[1].0.as_str()), ("TID", "TID"), "{entries:?}");
        assert!(entries[2..7].iter().all(|e| *e == tmc(0xff00ff00)), "{entries:?}");
        assert_eq!(entries[7].0, "TID");
        assert_eq!(entries.len(), 8);
        assert_eq!(tiles.len(), 3, "the mixed tile and one for each of the others");
        // Read back: the same pixels.
        let back = crate::open(&crate::save_fireworks_png(&doc).expect("saved"), None).expect("opened");
        let originals = doc.layers[0].elements(0);
        let read = back.layers[0].elements(0);
        assert_eq!(read.len(), originals.len());
        for (a, b) in originals.iter().zip(read) {
            let (ElementKind::Bitmap(a), ElementKind::Bitmap(b)) = (&a.kind, &b.kind) else {
                panic!("not bitmaps")
            };
            assert_eq!((a.x, a.y), (b.x, b.y));
            assert!(a.image.pixels() == b.image.pixels(), "pixels differ after the round trip");
        }
    }
}

#[cfg(test)]
mod texture_name_tests {
    use firecraft_doc::{Document, Element, ElementKind, Fill, Path, RectShape, Texture};

    #[test]
    fn a_user_texture_keeps_its_short_name() {
        // Buttons.png: INMs is the texture file's path, UNMs the name Fireworks shows.
        let mut texture = Texture::new("Disk:Textures:Line-Horiz 2.gif", 2, 2, vec![0, 255, 255, 0])
            .expect("a texture");
        texture.display_name = Some("Line-Horiz 2".into());
        let r = RectShape::new(10.0, 20.0, 110.0, 80.0, 0.0);
        let path = Path {
            contours: vec![r.contour()],
            rect: Some(r),
            fill: Some(Fill {
                color: firecraft_raster::Rgba::new(0, 0, 255, 255),
                category: "fc_Solid".into(),
                anti_alias: true,
                feather: 0,
                gradient: None,
                pattern: None,
                dither: None,
                dither_transparent: false,
                texture: Some(texture),
                texture_amount: 500,
                texture_transparent: false,
            }),
            ..Path::default()
        };
        let mut doc = Document::new(200, 100, 72.0, None);
        doc.layers[0]
            .elements_mut(0)
            .expect("a cell")
            .push(Element::new(ElementKind::Path(path)));
        let back = crate::open(&crate::save_fireworks_png(&doc).expect("saved"), None).expect("opened");
        let ElementKind::Path(p) = &back.layers[0].elements(0)[0].kind else {
            panic!("not a path")
        };
        let t = p.fill.as_ref().and_then(|f| f.texture.as_ref()).expect("the texture");
        assert_eq!(t.name, "Disk:Textures:Line-Horiz 2.gif");
        assert_eq!(t.display_name.as_deref(), Some("Line-Horiz 2"));
    }

    /// A texture scaled with its object: Fireworks gets a plain tile drawing the same, FireCraft
    /// reads back its own tile and placement; without them (a Fireworks re-save) it looks the same.
    #[test]
    fn a_scaled_texture_round_trips_and_is_baked_for_fireworks() {
        use firecraft_doc::Attributes;
        use firecraft_raster::transform::{Affine, Resample};
        let mask: Vec<u8> = (0..12 * 10).map(|i| (i * 53 % 256) as u8).collect();
        let texture = Texture::new("Mine", 12, 10, mask).expect("a texture");
        let r = RectShape::new(10.0, 20.0, 110.0, 80.0, 0.0);
        let mut stroke = firecraft_doc::Stroke::from_preset(firecraft_raster::Rgba::new(200, 0, 0, 255), 0, 14.0);
        stroke.set_texture_amount(800);
        stroke.texture = Some(texture.clone());
        let mut e = Element::new(ElementKind::Path(Path {
            contours: vec![r.contour()],
            rect: Some(r),
            stroke: Some(stroke),
            fill: Some(Fill {
                color: firecraft_raster::Rgba::new(0, 0, 255, 255),
                category: "fc_Solid".into(),
                anti_alias: true,
                feather: 0,
                gradient: None,
                pattern: None,
                dither: None,
                dither_transparent: false,
                texture: Some(texture.clone()),
                texture_amount: 700,
                texture_transparent: false,
            }),
            ..Path::default()
        }));
        let m = Affine { a: 1.1, b: 0.4, c: -0.5, d: 0.83, e: 40.0, f: -6.0, ..Affine::IDENTITY };
        e.transform_attrs(&m, Resample::Bilinear, Attributes::SCALE.with_textures(true));
        let mut doc = Document::new(220, 160, 72.0, Some(firecraft_raster::Rgba::WHITE));
        doc.layers[0].elements_mut(0).expect("a cell").push(e);
        let bytes = crate::save_fireworks_png(&doc).expect("saved");
        let textures = |d: &Document| {
            let ElementKind::Path(p) = &d.layers[0].elements(0)[0].kind else { panic!("not a path") };
            let stroke = p.stroke.as_ref().and_then(|s| s.texture.clone());
            [p.fill.as_ref().and_then(|f| f.texture.clone()), stroke].map(|t| t.expect("a texture"))
        };
        let mut back = crate::open(&bytes, None).expect("opened");
        for (t, was) in textures(&back).iter().zip(textures(&doc)) {
            assert_eq!((t.name.as_str(), &t.mask, t.placement), ("Mine", &texture.mask, was.placement));
            assert!(t.placement.is_some());
        }
        assert!(back.render(0).pixels() == doc.render(0).pixels(), "reads back the same");
        // What Fireworks reads: the plain masks.
        let ElementKind::Path(p) = &mut back.layers[0].elements_mut(0).expect("a cell")[0].kind else {
            panic!("not a path")
        };
        let area = super::TextureArea::of_path(p);
        let baked = textures(&doc).map(|t| t.baked(area.origin, area.region).expect("baked"));
        let [fill, stroke] = baked;
        if let Some(f) = p.fill.as_mut() {
            f.texture = Some(fill);
        }
        if let Some(s) = p.stroke.as_mut() {
            s.texture = Some(stroke);
        }
        assert!(back.render(0).pixels() == doc.render(0).pixels(), "Fireworks' tile draws the same");
    }
}

#[cfg(test)]
mod animation_write_tests {
    use firecraft_doc::{Animation, Document, Element, ElementKind};
    use firecraft_fwpng::Node;
    use firecraft_raster::transform::Affine;

    fn find<'a>(n: &'a Node, tag: &str) -> Option<&'a Node> {
        if n.is(tag) {
            return Some(n);
        }
        n.children.iter().find_map(|c| find(c, tag))
    }

    #[test]
    fn animation_settings_round_trip_in_fireworks_order() {
        let anim = Animation {
            frames: 5,
            dx: 40.0,
            dy: 20.0,
            scale: 200.0,
            rotation: -90.0,
            start_opacity: 501,
            end_opacity: 200,
        };
        let mut doc = Document::new(200, 150, 72.0, None);
        doc.layers[0].elements_mut(0).expect("a cell").push(Element::new(ElementKind::Instance {
            symbol: 7,
            name: String::new(),
            matrix: Affine::IDENTITY,
            bounds: None,
            anim,
            interpolation: None,
            placing: Default::default(),
        }));
        let (root, _) = super::fireworks_tree(&doc);
        let als = find(&root, "ALS").expect("an instance");
        let tags: Vec<&str> = als
            .children
            .iter()
            .map(|c| c.tag_str())
            .filter(|t| t.starts_with('A'))
            .collect();
        assert_eq!(tags, ["ANN", "ANX", "ANY", "ANR", "ASC", "ASO", "AEO"]);
        assert_eq!(als.child("ANR").map(|n| n.text.as_str()), Some("ffffffa6"), "-90 as MX writes it");
        let back = crate::open(&crate::save_fireworks_png(&doc).expect("saved"), None).expect("opened");
        let ElementKind::Instance { anim: read, .. } = &back.layers[0].elements(0)[0].kind else {
            panic!("not an instance")
        };
        assert_eq!(*read, anim);
        // Defaults are left out, as Fireworks MX does.
        let mut plain = doc.clone();
        if let Some(ElementKind::Instance { anim, .. }) =
            plain.layers[0].elements_mut(0).and_then(|c| c.first_mut()).map(|e| &mut e.kind)
        {
            *anim = Animation::default();
        }
        let (root, _) = super::fireworks_tree(&plain);
        let als = find(&root, "ALS").expect("an instance");
        assert!(als.child("ANR").is_none() && als.child("ASO").is_none() && als.child("AEO").is_none());
    }

    /// Every instance is saved with the Interpolation it is drawn with (`FCIi`, FireCraft's own):
    /// its own, else the document's; reopened, it keeps it whatever the preferences there. A
    /// file without it (from Fireworks) leaves instances following the preference.
    #[test]
    fn instances_save_their_interpolation() {
        use firecraft_raster::transform::Resample;
        let instance = |interpolation| {
            Element::new(ElementKind::Instance {
                symbol: 7,
                name: String::new(),
                matrix: Affine::IDENTITY,
                bounds: None,
                anim: Animation::default(),
                interpolation,
                placing: Default::default(),
            })
        };
        let mut doc = Document::new(200, 150, 72.0, None);
        doc.interpolation = Resample::NearestNeighbor;
        let cell = doc.layers[0].elements_mut(0).expect("a cell");
        cell.push(instance(None));
        cell.push(instance(Some(Resample::Bilinear)));
        let (root, _) = super::fireworks_tree(&doc);
        fn instances<'a>(n: &'a Node, out: &mut Vec<&'a Node>) {
            if n.is("ALS") {
                out.push(n);
            }
            n.children.iter().for_each(|c| instances(c, out));
        }
        let mut found = Vec::new();
        instances(&root, &mut found);
        let codes: Vec<String> = found.iter().filter_map(|n| n.child("FCI").map(|c| c.text.clone())).collect();
        // Fireworks lists the topmost object first: the second instance, with its own, then the
        // first, with the document's.
        assert_eq!(codes, ["2", "4"]);
        // Reopened elsewhere (Bicubic there): each keeps what it was saved with.
        let back = crate::open(&crate::save_fireworks_png(&doc).expect("saved"), None).expect("opened");
        let read: Vec<Option<Resample>> = back.layers[0]
            .elements(0)
            .iter()
            .filter_map(|e| match &e.kind {
                ElementKind::Instance { interpolation, .. } => Some(*interpolation),
                _ => None,
            })
            .collect();
        assert_eq!(back.interpolation, Resample::Bicubic);
        assert_eq!(read, [Some(Resample::NearestNeighbor), Some(Resample::Bilinear)]);
    }
}

#[cfg(test)]
mod primitive_tests {
    use firecraft_doc::{Document, Element, ElementKind, Path, RectShape};
    use firecraft_fwpng::Node;
    use firecraft_raster::Rgba;
    use firecraft_raster::transform::Affine;

    fn rect_path(roundness: f64) -> Element {
        let r = RectShape::new(10.0, 20.0, 110.0, 80.0, roundness);
        Element::new(ElementKind::Path(Path {
            contours: vec![r.contour()],
            rect: Some(r),
            ..Path::default()
        }))
    }

    fn round_trip(doc: &Document) -> Document {
        crate::open(&crate::save_fireworks_png(doc).expect("saved"), None).expect("opened")
    }

    fn first(doc: &Document) -> &Element {
        doc.layers
            .iter()
            .flat_map(|l| l.elements(0))
            .next()
            .expect("an object")
    }

    fn pri(doc: &Document) -> Node {
        let (tree, _) = crate::fireworks_tree(doc);
        fn find(n: &Node) -> Option<Node> {
            if n.is("PRI") {
                return Some(n.clone());
            }
            n.children.iter().find_map(find)
        }
        find(&tree).expect("a PRIv")
    }

    #[test]
    fn rectangles_round_trip_as_primitives() {
        let mut doc = Document::new(200, 200, 72.0, Some(Rgba::WHITE));
        if let Some(cell) = doc.layers[0].elements_mut(0) {
            cell.push(rect_path(0.3));
        }
        let back = round_trip(&doc);
        let ElementKind::Path(p) = &first(&back).kind else {
            panic!("a path")
        };
        let r = p.rect.expect("still a rectangle");
        assert!((r.roundness - 0.3).abs() < 1e-9 && p.contours[0].points.len() == 8);
        // Moved and rotated: the record's matrix follows, the points still match it.
        let mut moved = back.clone();
        if let Some(e) = moved
            .layers
            .iter_mut()
            .find_map(|l| l.elements_mut(0).filter(|c| !c.is_empty()))
            .and_then(|c| c.first_mut())
        {
            e.translate(316.0, 119.0);
            e.transform(&Affine {
                a: 0.0,
                b: 1.0,
                c: -1.0,
                d: 0.0,
                ..Affine::IDENTITY
            });
        }
        let again = round_trip(&moved);
        let pts = |e: &Element| match &e.kind {
            ElementKind::Path(p) => (
                p.rect,
                p.contours[0]
                    .points
                    .iter()
                    .map(|q| (q.x, q.y))
                    .collect::<Vec<_>>(),
            ),
            _ => (None, vec![]),
        };
        let ((ra, pa), (rb, pb)) = (pts(first(&again)), pts(first(&moved)));
        assert_eq!(ra, rb);
        assert!(
            pa.iter()
                .zip(&pb)
                .all(|(a, b)| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6)
        );
        assert!(pri(&moved).child("TOX").is_none());
        let mtx = pri(&moved).child("MTX").cloned().expect("matrix");
        assert_eq!(
            (mtx.float_of("M01"), mtx.float_of("M10")),
            (Some(1.0), Some(-1.0))
        );
    }

    fn text_record(matrix: [f64; 6]) -> Node {
        let m = |t: &str, v: f64| Node::float(t, v);
        Node::vector(
            "TXT",
            vec![
                m("LFT", 111.0),
                m("TOP", 87.0),
                m("RIT", 518.5),
                m("BOT", 429.0),
                Node::vector(
                    "MTX",
                    vec![
                        m("M00", matrix[0]),
                        m("M01", matrix[1]),
                        m("M02", 0.0),
                        m("M10", matrix[2]),
                        m("M11", matrix[3]),
                        m("M12", 0.0),
                        m("M20", matrix[4]),
                        m("M21", matrix[5]),
                        m("M22", 1.0),
                    ],
                ),
            ],
        )
    }

    #[test]
    fn a_text_objects_move_applies_to_its_block_and_only_once() {
        let raw = text_record([1.0, 0.0, 0.0, 1.0, -6.0, -42.0]);
        let moved = (105.0, 45.0, 512.5, 387.0);
        let t = crate::read::text_from_node(&raw);
        assert_eq!(t.rect, moved);
        let mut e = rect_path(0.0);
        e.kind = ElementKind::Text(t);
        e.raw = Some(raw);
        let mut doc = Document::new(800, 600, 72.0, Some(Rgba::WHITE));
        if let Some(cell) = doc.layers[0].elements_mut(0) {
            cell.push(e);
        }
        let back = round_trip(&doc);
        let ElementKind::Text(t) = &first(&back).kind else {
            panic!("text")
        };
        assert_eq!(t.rect, moved, "saving and reopening doesn't move it again");
    }

    #[test]
    fn a_text_objects_gradient_fill_is_saved() {
        use firecraft_raster::gradient::{Gradient, GradientKind};
        let raw = text_record([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let mut t = crate::read::text_from_node(&raw);
        let gradient = Gradient {
            kind: GradientKind::Linear,
            colors: vec![(0.0, Rgba::new(255, 0, 0, 255)), (1.0, Rgba::new(0, 0, 255, 255))],
            opacity: Vec::new(),
            start: (111.0, 100.0),
            end: (500.0, 100.0),
            side: (111.0, 300.0),
        };
        t.fill = Some(firecraft_doc::Fill {
            color: Rgba::WHITE,
            category: "fc_Linear".into(),
            anti_alias: true,
            feather: 0,
            gradient: Some(gradient.clone()),
            pattern: None,
            dither: None,
            dither_transparent: false,
            texture: None,
            texture_amount: 0,
            texture_transparent: false,
        });
        let mut e = rect_path(0.0);
        e.kind = ElementKind::Text(t);
        e.raw = Some(raw);
        let mut doc = Document::new(800, 600, 72.0, Some(Rgba::WHITE));
        if let Some(cell) = doc.layers[0].elements_mut(0) {
            cell.push(e);
        }
        let back = round_trip(&doc);
        let ElementKind::Text(b) = &first(&back).kind else {
            panic!("text")
        };
        let f = b.fill.as_ref().expect("a fill");
        assert_eq!(f.category, "fc_Linear");
        let g = f.gradient.as_ref().expect("a gradient");
        assert_eq!(
            (g.start, g.end, g.side),
            (gradient.start, gradient.end, gradient.side)
        );
        assert_eq!(g.colors, gradient.colors);
        // Where Fireworks MX reads the handles: after ORIi, PCFb first, before the matrix and the
        // text settings (it ignores them at the end of the record). Text from a file and new text.
        let mut fresh = doc.clone();
        if let Some(e) = fresh.layers[0].elements_mut(0).and_then(|c| c.first_mut()) {
            e.raw = None;
        }
        for d in [&doc, &fresh] {
            let (tree, _) = crate::fireworks_tree(d);
            fn find(n: &Node) -> Option<Node> {
                if n.is("TXT") {
                    return Some(n.clone());
                }
                n.children.iter().find_map(find)
            }
            let txt = find(&tree).expect("a TXTv");
            let at = |tag: &str| txt.children.iter().position(|c| c.is(tag));
            let pcf = at("PCF").expect("PCFb");
            assert_eq!(at("PSX"), Some(pcf + 1));
            assert_eq!(at("PFY"), Some(pcf + 6));
            assert!(at("ORI").is_none_or(|o| o < pcf));
            assert!(at("XFM").is_none_or(|x| x > pcf + 6));
            assert!(at("FON").is_none_or(|x| x > pcf + 6));
        }
    }

    #[test]
    fn a_fireworks_cs_texts_matrix_is_read_and_kept() {
        let mut raw = text_record([0.0, 1.0, -1.0, 0.0, 500.0, -100.0]);
        for (tag, v) in [("LFA", 100.0), ("TOA", 100.0), ("RIA", 290.0), ("BOA", 160.0)] {
            raw.children.push(Node::float(tag, v));
        }
        raw.children.push(Node::int("TFT", 1));
        assert!(crate::read::cs_text(&raw));
        let mut t = crate::read::text_from_node(&raw);
        assert_eq!((t.matrix.a, t.matrix.b, t.matrix.c, t.matrix.d), (0.0, 1.0, -1.0, 0.0));
        t.edited = true;
        let mut e = rect_path(0.0);
        (e.kind, e.raw) = (ElementKind::Text(t.clone()), Some(raw));
        let mut doc = Document::new(800, 600, 72.0, Some(Rgba::WHITE));
        if let Some(cell) = doc.layers[0].elements_mut(0) {
            cell.push(e);
        }
        let back = round_trip(&doc);
        let ElementKind::Text(b) = &first(&back).kind else {
            panic!("text")
        };
        assert!(b.cs_layout);
        assert_eq!(b.matrix, t.matrix);
    }

    #[test]
    fn a_text_objects_hard_edge_is_kept() {
        let raw = text_record([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let mut t = crate::read::text_from_node(&raw);
        assert!(t.fill.is_none(), "a plain color comes from the runs");
        t.fill = Some(firecraft_doc::Fill {
            color: Rgba::BLACK,
            category: "fc_Solid".into(),
            anti_alias: false,
            feather: 0,
            gradient: None,
            pattern: None,
            dither: None,
            dither_transparent: false,
            texture: None,
            texture_amount: 0,
            texture_transparent: false,
        });
        let mut e = rect_path(0.0);
        e.kind = ElementKind::Text(t);
        e.raw = Some(raw);
        let mut doc = Document::new(800, 600, 72.0, Some(Rgba::WHITE));
        if let Some(cell) = doc.layers[0].elements_mut(0) {
            cell.push(e);
        }
        let back = round_trip(&doc);
        let ElementKind::Text(b) = &first(&back).kind else {
            panic!("text")
        };
        assert!(b.fill.as_ref().is_some_and(|f| !f.anti_alias), "still \"No Anti-Alias\"");
    }

    #[test]
    fn a_text_objects_stroke_is_saved() {
        let raw = text_record([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let mut t = crate::read::text_from_node(&raw);
        let mut stroke = firecraft_doc::Stroke::from_preset(
            Rgba::new(0, 0, 204, 255),
            firecraft_doc::brush_presets::default_index(),
            4.0,
        );
        stroke.placement = 2;
        t.stroke = Some(stroke);
        let mut e = rect_path(0.0);
        e.kind = ElementKind::Text(t);
        e.raw = Some(raw);
        let mut doc = Document::new(800, 600, 72.0, Some(Rgba::WHITE));
        if let Some(cell) = doc.layers[0].elements_mut(0) {
            cell.push(e);
        }
        let back = round_trip(&doc);
        let ElementKind::Text(b) = &first(&back).kind else {
            panic!("text")
        };
        let s = b.stroke.as_ref().expect("a stroke");
        assert_eq!(
            (s.diameter, s.placement, s.color),
            (4.0, 2, Rgba::new(0, 0, 204, 255))
        );
    }

    #[test]
    fn a_text_objects_orientation_is_saved() {
        let raw = text_record([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let mut t = crate::read::text_from_node(&raw);
        t.orientation = 3;
        t.edited = true;
        let mut e = rect_path(0.0);
        e.kind = ElementKind::Text(t);
        e.raw = Some(raw);
        let mut doc = Document::new(800, 600, 72.0, Some(Rgba::WHITE));
        if let Some(cell) = doc.layers[0].elements_mut(0) {
            cell.push(e);
        }
        let back = round_trip(&doc);
        let ElementKind::Text(b) = &first(&back).kind else {
            panic!("text")
        };
        assert_eq!(b.orientation, 3);
    }

    #[test]
    fn a_scaled_text_object_keeps_its_block_and_matrix() {
        let raw = text_record([0.69, 0.0, 0.0, 0.69, 392.0, 344.0]);
        let t = crate::read::text_from_node(&raw);
        assert_eq!(t.rect, (111.0, 87.0, 518.5, 429.0));
        assert_eq!(
            (t.matrix.a, t.matrix.d, t.matrix.e, t.matrix.f),
            (0.69, 0.69, 392.0, 344.0)
        );
        let mut e = rect_path(0.0);
        e.kind = ElementKind::Text(t.clone());
        e.raw = Some(raw);
        let mut doc = Document::new(800, 600, 72.0, Some(Rgba::WHITE));
        if let Some(cell) = doc.layers[0].elements_mut(0) {
            cell.push(e);
        }
        let back = round_trip(&doc);
        let ElementKind::Text(b) = &first(&back).kind else {
            panic!("text")
        };
        assert_eq!((b.rect, b.matrix), (t.rect, t.matrix));
    }

    /// The document's first text record as written.
    fn written_text(doc: &Document) -> Node {
        fn find(n: &Node) -> Option<Node> {
            if n.is("TXT") {
                return Some(n.clone());
            }
            n.children.iter().find_map(find)
        }
        find(&super::fireworks_tree(doc).0).expect("a text record")
    }

    fn doc_with_text(t: firecraft_doc::Text, raw: Option<Node>) -> Document {
        let mut e = rect_path(0.0);
        e.kind = ElementKind::Text(t);
        e.raw = raw;
        let mut doc = Document::new(800, 600, 72.0, Some(Rgba::WHITE));
        if let Some(cell) = doc.layers[0].elements_mut(0) {
            cell.push(e);
        }
        doc
    }

    #[test]
    fn a_text_block_written_by_firecraft_is_one_fireworks_cs_reads_as_its_own() {
        // A dragged block, edited: Fireworks CS's box, marked as laid out by Fireworks MX's rules.
        let raw = text_record([0.69, 0.0, 0.0, 0.69, 392.0, 344.0]);
        let mut t = crate::read::text_from_node(&raw);
        t.edited = true;
        t.runs = vec![firecraft_doc::TextRun {
            text: "Block".into(),
            ..super::default_run(&t)
        }];
        let doc = doc_with_text(t.clone(), Some(raw));
        let n = written_text(&doc);
        assert_eq!(n.int_of("TFT"), Some(1));
        // Moved by `FMYf` (where Fireworks CS's first baseline meets FireCraft's; 0 when the
        // font isn't installed), FireCraft's own block otherwise.
        let shift = n.float_of("FMY").unwrap_or(0.0);
        let block = ["LFA", "TOA", "RIA", "BOA"].map(|tag| n.float_of(tag).unwrap_or(f64::NAN));
        assert_eq!(block, [111.0, 87.0 + shift, 518.5, 429.0 + shift]);
        assert_eq!(n.float_of("TOP"), Some(87.0 + shift), "Fireworks CS lays it out from TOPf");
        assert_eq!(n.bool_of("FML"), Some(true));
        assert!(n.child("MTX").is_some(), "the scale is still written");
        let first_in_stream = |n: &Node| n.child("TFS").and_then(|s| s.children.first()).map(|c| c.tag_str().to_owned());
        assert_eq!(first_in_stream(&n).as_deref(), Some("FON"), "Fireworks CS's run attributes first");
        let back = round_trip(&doc);
        let ElementKind::Text(b) = &first(&back).kind else {
            panic!("text")
        };
        assert!(!b.cs_layout, "FireCraft keeps laying it out as Fireworks MX does");
        assert_eq!((b.rect, b.matrix, b.anchor), (t.rect, t.matrix, None));
    }

    #[test]
    fn every_alignment_survives_a_save() {
        let raw = text_record([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let mut t = crate::read::text_from_node(&raw);
        t.edited = true;
        for align in 0..=4 {
            t.runs = vec![firecraft_doc::TextRun {
                text: "Aligned".into(),
                align,
                ..super::default_run(&t)
            }];
            for mx_text in [false, true] {
                let mut doc = doc_with_text(t.clone(), Some(raw.clone()));
                doc.mx_text = mx_text;
                let back = round_trip(&doc);
                let ElementKind::Text(b) = &first(&back).kind else {
                    panic!("text")
                };
                assert_eq!(b.runs[0].align, align, "Legacy text: {mx_text}");
            }
        }
    }

    #[test]
    fn made_up_bold_is_kept_apart_from_the_face() {
        let raw = text_record([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let mut t = crate::read::text_from_node(&raw);
        t.edited = true;
        t.runs = vec![firecraft_doc::TextRun {
            text: "Heavy".into(),
            font: "Not Installed-Bold".into(),
            faux_bold: true,
            ..super::default_run(&t)
        }];
        let mut doc = doc_with_text(t, Some(raw));
        let run = |doc: &Document| match &first(&round_trip(doc)).kind {
            ElementKind::Text(b) => b.runs[0].clone(),
            _ => panic!("text"),
        };
        let r = run(&doc);
        assert_eq!((r.font.as_str(), r.bold, r.faux_bold), ("Not Installed-Bold", false, true));
        // Fireworks MX has the one bold.
        doc.mx_text = true;
        let r = run(&doc);
        assert_eq!((r.bold, r.faux_bold), (true, false));
    }

    /// As Fireworks CS6 writes them (2026-12-17), so it doesn't take them for legacy text.
    #[test]
    fn vertical_and_on_path_texts_have_fireworks_cs_s_block_too() {
        let raw = text_record([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let mut t = crate::read::text_from_node(&raw);
        (t.edited, t.auto_width, t.orientation) = (true, true, 1);
        t.runs = vec![firecraft_doc::TextRun {
            text: "Down".into(),
            align: 1,
            size: 30.0,
            ..super::default_run(&t)
        }];
        let block = |n: &Node| ["LFA", "TOA", "RIA", "BOA"].map(|tag| n.float_of(tag).unwrap_or(f64::NAN));
        let back = |doc: &Document| match &first(&round_trip(doc)).kind {
            ElementKind::Text(b) => b.clone(),
            _ => panic!("text"),
        };
        // Vertical point text: the middle of the first column, halfway down when centered.
        let doc = doc_with_text(t.clone(), Some(raw.clone()));
        let n = written_text(&doc);
        let shift = n.float_of("FMY").unwrap_or(0.0);
        assert_eq!((n.int_of("TFT"), n.int_of("ORI"), n.bool_of("ATE")), (Some(0), Some(1), Some(true)));
        assert_eq!(block(&n), [t.rect.2 - 15.0, (t.rect.1 + t.rect.3) / 2.0 + shift, 0.0, 0.0]);
        assert_eq!((back(&doc).rect, back(&doc).orientation), (t.rect, 1));
        // On a path: the typed block apart from where the text came out.
        t.orientation = 0;
        t.path = Some(firecraft_doc::TextPath {
            mode: 2,
            offset: 5.0,
            path: Box::new(rect_path(0.0)),
        });
        let doc = doc_with_text(t.clone(), Some(raw));
        let n = written_text(&doc);
        assert_eq!(n.int_of("TFT"), Some(2));
        assert_eq!(block(&n), [t.rect.0, t.rect.1, t.rect.2, t.rect.3]);
        assert_ne!(n.float_of("LFT"), Some(t.rect.0), "around the path");
        let b = back(&doc);
        assert_eq!((b.rect, b.path.map(|p| (p.mode, p.offset))), (t.rect, Some((2, 5.0))));
    }

    #[test]
    fn text_typed_after_a_click_in_fireworks_mx_still_grows() {
        // fallbackFonts.png: its texts have ATEb 1; text drawn to a width has 0.
        let with = |grows: bool| {
            let mut n = text_record([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
            n.children.retain(|c| !c.is("ATE") && !c.is("FAW"));
            n.children.push(Node::bool("ATE", grows));
            crate::read::text_from_node(&n).auto_width
        };
        assert!(with(true));
        assert!(!with(false));
    }

    /// One number in the file for two versions of a blend mode: the file's own Fireworks decides
    /// which it is, unless FireCraft marked the object.
    #[test]
    fn blend_modes_two_fireworks_draw_differently_keep_their_version() {
        use firecraft_raster::BlendMode;
        let with = |modes: &[BlendMode]| {
            let mut doc = Document::new(20, 20, 72.0, None);
            let cell = doc.layers[0].elements_mut(0).expect("cell");
            for &blend in modes {
                let image = firecraft_raster::RgbaImage::new(5, 5, Rgba::BLACK);
                let mut e = Element::new(ElementKind::Bitmap(firecraft_doc::Bitmap { x: 0, y: 0, image }));
                e.blend = blend;
                cell.push(e);
            }
            doc
        };
        let modes = |d: &Document| d.layers.iter().flat_map(|l| l.elements(0)).map(|e| e.blend).collect::<Vec<_>>();
        let back = round_trip(&with(&BlendMode::ALL));
        assert_eq!(modes(&back), BlendMode::ALL);
        assert_eq!(modes(&round_trip(&back)), BlendMode::ALL, "saved again");
        // A file from Fireworks MX: no mark needed, none written.
        let (tree, _) = super::fireworks_tree(&with(&[BlendMode::ColorClassic]));
        assert!(!format!("{tree:?}").contains("FCB"));
        // The same objects as Fireworks writes them, by MX and by CS (VRSi).
        let bytes = crate::save_fireworks_png(&with(&[BlendMode::ColorClassic])).expect("saves");
        for cs in [false, true] {
            let mut fw = firecraft_fwpng::FwPng::read(&bytes).expect("reads");
            let mut tree = fw.tree().expect("tree").expect("a document");
            if cs {
                tree.children.push(Node::int("VRS", 10));
            }
            let rebuilt = firecraft_fwpng::FwPng::assemble(&bytes, &tree, &[], None, &[], &[]).expect("assembles");
            fw.chunks.retain(|c| !c.is(b"mkTS"));
            if let Some(ts) = rebuilt.chunks.into_iter().rev().find(|c| c.is(b"mkTS")) {
                let at = fw.chunks.iter().position(|c| c.is(b"mkBF")).map_or(1, |i| i + 1);
                fw.chunks.insert(at, ts);
            }
            let opened = crate::open(&fw.to_bytes(), None).expect("opens");
            let want = if cs { BlendMode::Color } else { BlendMode::ColorClassic };
            assert_eq!(modes(&opened), [want]);
        }
    }

    #[test]
    fn a_document_set_to_fireworks_mx_text_saves_text_as_fireworks_mx_does() {
        let raw = text_record([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let mut t = crate::read::text_from_node(&raw);
        t.edited = true;
        t.auto_width = true;
        t.runs = vec![firecraft_doc::TextRun {
            text: "Point".into(),
            ..super::default_run(&t)
        }];
        let mut doc = doc_with_text(t, Some(raw));
        doc.mx_text = true;
        let n = written_text(&doc);
        for tag in ["TFT", "LFA", "TOA", "RIA", "BOA", "CFT"] {
            assert!(n.child(tag).is_none(), "{tag}: no Fireworks CS fields");
        }
        assert_eq!(n.bool_of("ATE"), Some(true), "Fireworks MX's flag for a growing block");
        assert_eq!(n.bool_of("FML"), Some(true), "still marked FireCraft's");
        let first = n.child("TFS").and_then(|s| s.children.first()).map(|c| c.tag_str().to_owned());
        assert_eq!(first.as_deref(), Some("TRN"), "the text alone, as Fireworks MX writes it");
        let back = round_trip(&doc);
        assert!(back.mx_text, "reopens set to Fireworks MX");
        let as_cs = |d: &Document| matches!(&d.layers[0].elements(0)[0].kind, ElementKind::Text(t) if t.cs_drawing);
        assert!(!as_cs(&back), "and is drawn so");
        // Switched to Fireworks CS: FireCraft's text gets CS's block at the next save, edited or not.
        let mut cs = back.clone();
        cs.mx_text = false;
        let n = written_text(&cs);
        assert_eq!(n.int_of("TFT"), Some(0));
        let cs = round_trip(&cs);
        assert!(!cs.mx_text && as_cs(&cs));
    }

    #[test]
    fn files_open_with_the_text_setting_of_the_program_that_wrote_them() {
        let root = |extra: Vec<Node>| {
            let mut doc = Document::new(100, 100, 72.0, None);
            let (mut r, _) = super::fireworks_tree(&doc);
            r.children.retain(|c| !c.is("FCT"));
            r.children.extend(extra);
            doc.raw = Some(r);
            doc
        };
        // Fireworks MX's file: no FireCraft mark, no Fireworks CS version.
        let mx = root(vec![]);
        let read = |d: &Document| crate::open(&crate::save_fireworks_png(d).expect("saves"), None).expect("opens");
        let mut mx_doc = mx.clone();
        mx_doc.mx_text = true;
        assert!(read(&mx_doc).mx_text);
        // Fireworks CS's file (its version field, dropped on saving) and FireCraft's new documents.
        let cs_root = root(vec![Node::int("VRS", 10)]);
        let (tree, _) = super::fireworks_tree(&cs_root);
        assert!(tree.child("VRS").is_none() && tree.int_of("FCT") == Some(1));
        assert!(!read(&Document::new(100, 100, 72.0, None)).mx_text);
        // A Fireworks CS file as CS writes it (version field, no FireCraft mark): CS's text.
        let bytes = crate::save_fireworks_png(&mx_doc).expect("saves");
        let mut fw = firecraft_fwpng::FwPng::read(&bytes).expect("reads");
        let mut tree = fw.tree().expect("tree").expect("a document");
        tree.children.retain(|c| !c.is("FCT"));
        tree.children.push(Node::int("VRS", 10));
        let rebuilt = firecraft_fwpng::FwPng::assemble(&bytes, &tree, &[], None, &[], &[]).expect("assembles");
        fw.chunks.retain(|c| !c.is(b"mkTS"));
        if let Some(ts) = rebuilt.chunks.into_iter().rev().find(|c| c.is(b"mkTS")) {
            let at = fw.chunks.iter().position(|c| c.is(b"mkBF")).map_or(1, |i| i + 1);
            fw.chunks.insert(at, ts);
        }
        assert!(!crate::open(&fw.to_bytes(), None).expect("opens").mx_text);
    }

    #[test]
    fn text_made_with_a_click_is_fireworks_cs_point_text_on_its_first_baseline() {
        let raw = text_record([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let mut t = crate::read::text_from_node(&raw);
        t.auto_width = true;
        let run = |text: &str, size: f64| firecraft_doc::TextRun {
            text: text.into(),
            size,
            align: 1,
            ..super::default_run(&t)
        };
        t.runs = vec![run("first line", 40.0), run("\nbig second line", 90.0)];
        let n = written_text(&doc_with_text(t, None));
        assert_eq!(n.int_of("TFT"), Some(0));
        // Centred: the middle of 111..518.5; the baseline 80% of 40 below the top.
        let anchor = ["LFA", "TOA", "RIA", "BOA"].map(|tag| n.float_of(tag));
        assert_eq!(anchor, [Some(314.75), Some(87.0 + 32.0), Some(0.0), Some(0.0)]);
        // Fireworks CS lays point text out from TOPf, its baseline 0.88 em below: TOPf moved up
        // 0.08 em, to a whole pixel (83.8 -> 84), FireCraft's own top kept.
        assert_eq!((n.float_of("TOP"), n.float_of("FMY")), (Some(84.0), Some(-3.0)));
        let t = crate::read::text_from_node(&n);
        assert!((t.rect.1 - 87.0).abs() < 1e-9, "FireCraft reads its own top back: {}", t.rect.1);
    }

    #[test]
    fn an_unchanged_fireworks_cs_text_keeps_where_its_text_came_out() {
        // Fireworks CS's box is 100 px tall, its two lines came out 231 px tall (LFT..BOT).
        let m = |t: &str, v: f64| Node::float(t, v);
        let raw = Node::vector(
            "TXT",
            vec![
                m("LFT", 80.0),
                m("TOP", 1520.0),
                m("RIT", 820.0),
                m("BOT", 1751.0),
                m("LFA", 80.0),
                m("TOA", 1520.0),
                m("RIA", 820.0),
                m("BOA", 1620.0),
                Node::int("TFT", 1),
            ],
        );
        let mut t = crate::read::text_from_node(&raw);
        assert_eq!(t.rect, (80.0, 1520.0, 820.0, 1620.0));
        // Moved 10 px right and 5 px down.
        t.rect = (90.0, 1525.0, 830.0, 1625.0);
        let n = written_text(&doc_with_text(t, Some(raw)));
        let block = ["LFT", "TOP", "RIT", "BOT"].map(|tag| n.float_of(tag));
        assert_eq!(block, [Some(90.0), Some(1525.0), Some(830.0), Some(1756.0)]);
        assert_eq!(n.float_of("BOA"), Some(1625.0));
        assert!(n.child("FML").is_none(), "still Fireworks CS's text");
    }

    #[test]
    fn out_of_step_record_is_repaired_on_open() {
        // Points moved without the record (as saved by an earlier FireCraft).
        let mut doc = Document::new(800, 600, 72.0, Some(Rgba::WHITE));
        let mut e = rect_path(0.0);
        if let ElementKind::Path(p) = &mut e.kind {
            for pt in p.contours.iter_mut().flat_map(|c| c.points.iter_mut()) {
                pt.x += 316.0;
                pt.y += 119.0;
            }
        }
        if let Some(cell) = doc.layers[0].elements_mut(0) {
            cell.push(e);
        }
        let back = round_trip(&doc);
        let ElementKind::Path(p) = &first(&back).kind else {
            panic!("a path")
        };
        let r = p.rect.expect("repaired, still a rectangle");
        assert_eq!(r.matrix.apply(10.0, 20.0), (326.0, 139.0));
        let mtx = pri(&back).child("MTX").cloned().expect("matrix");
        assert_eq!(
            (mtx.float_of("M20"), mtx.float_of("M21")),
            (Some(316.0), Some(119.0))
        );
    }

    #[test]
    fn edited_points_make_a_plain_path() {
        let mut doc = Document::new(200, 200, 72.0, Some(Rgba::WHITE));
        let mut e = rect_path(0.0);
        if let ElementKind::Path(p) = &mut e.kind {
            p.contours[0].points[2].x += 30.0;
            p.rect = None;
        }
        if let Some(cell) = doc.layers[0].elements_mut(0) {
            cell.push(e);
        }
        let back = round_trip(&doc);
        let ElementKind::Path(p) = &first(&back).kind else {
            panic!("a path")
        };
        assert!(p.rect.is_none());
    }
}
