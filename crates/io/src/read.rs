//! Fireworks tree -> Document.

use std::collections::HashMap;

use firecraft_doc::{
    BezierPoint, Bitmap, Contour, Document, Element, ElementKind, Fill, Frame, Layer, MaskMode, PageContent, Path,
    PolyLine, PolyPoint, RectShape, Retouch, StoredPolyline, Stroke, Symbol, Text, TextRun,
};
use firecraft_doc::retouch::MARK;
use firecraft_fwpng::{FwPng, Node, Tile};
use firecraft_raster::gradient::{Gradient, GradientKind};
use firecraft_raster::pattern::PatternFill;
use firecraft_raster::transform::Affine;
use firecraft_raster::{ColorMath, Rgba, RgbaImage};

use crate::{Error, Result};

/// Image tile edge in pixels (`TSZi{80}`).
pub(crate) const IMAGE_TILE: u32 = 128;

/// Fireworks colours are ARGB integers.
pub(crate) fn argb(v: u32) -> Rgba {
    Rgba::new((v >> 16) as u8, (v >> 8) as u8, v as u8, (v >> 24) as u8)
}

/// x, y, width, height.
type Bounds = (f64, f64, f64, f64);

struct Ctx<'a> {
    tiles: &'a HashMap<u32, Tile>,
    /// Canvas origin in document space (root `XLCf`/`YLCf`).
    origin: (f64, f64),
    /// The file is Fireworks CS's (root `VRSi`), which draws five blend modes its own way.
    cs: bool,
    /// Symbol id -> (name, content bounds in symbol space), for instances.
    symbols: HashMap<u32, (String, Option<Bounds>)>,
    /// The document's Text setting is Legacy ([`Document::mx_text`]).
    mx_text: bool,
}

pub fn document_from_fireworks(fw: &FwPng) -> Result<Document> {
    let root = fw
        .tree()?
        .ok_or_else(|| Error::Unsupported("no document tree".into()))?;
    let tiles = fw.tiles()?;
    // Symbol definitions (`MSLv` > `MSTv`) first: instances need their names and bounds. Symbols
    // have their own coordinate space (no canvas origin).
    let sym_ctx = Ctx {
        tiles: &tiles,
        origin: (0.0, 0.0),
        cs: root.child("VRS").is_some(),
        symbols: HashMap::new(),
        mx_text: legacy_text(&root),
    };
    let mut symbols: Vec<Symbol> = root
        .child("MSL")
        .map(|msl| {
            msl.children_tagged("MST")
                .filter_map(|m| read_symbol(m, &sym_ctx))
                .collect()
        })
        .unwrap_or_default();
    // Instances inside symbols were read before the symbols' bounds were known.
    firecraft_doc::refresh_nested_instance_bounds(&mut symbols);
    let symbol_info = symbols
        .iter()
        .map(|s| (s.id, (s.name.clone(), s.content_bounds())))
        .collect();
    let ctx = Ctx {
        tiles: &tiles,
        origin: (
            root.float_of("XLC").unwrap_or(0.0),
            root.float_of("YLC").unwrap_or(0.0),
        ),
        cs: root.child("VRS").is_some(),
        symbols: symbol_info,
        mx_text: legacy_text(&root),
    };

    let mut doc = Document::new(1, 1, 72.0, None);
    doc.color_math = if root.int_of("FCM") == Some(1) {
        ColorMath::Precise
    } else {
        ColorMath::Classic
    };
    // Files from Fireworks keep its perspective; FireCraft marks its pixel-correct warp (FCPi).
    doc.mx_perspective = root.int_of("FCP") != Some(1);
    // Text is saved as Fireworks MX writes it for files from Fireworks MX (and FireCraft's before
    // 2026-12-14), as Fireworks CS writes it for CS's files and FireCraft's marked so (FCTi).
    // With several pages the file stays Fireworks CS's, so FireCraft writes the choice out (FCTi 0).
    doc.mx_text = legacy_text(&root);
    let layers = root
        .child("LYL")
        .map(|lyl| {
            let nodes = lyl.children.iter().filter_map(|l| crate::pages::page_layer(l, &root));
            nodes.map(|l| read_layer(&l, &ctx)).collect()
        })
        .unwrap_or_default();
    doc.set_page_content(page_content(&root, layers));
    // The Web Layer on top, with only web objects, as Fireworks MX opens files.
    for s in &mut symbols {
        firecraft_doc::normalize_web_layer(&mut s.layers);
    }
    doc.symbols = std::sync::Arc::new(symbols);
    doc.raw_secondary = fw.secondary_tree()?;
    doc.pages = crate::pages::read(fw.pages()?, &root, &mut doc.layers).map(std::sync::Arc::new);
    doc.raw_tiles = std::sync::Arc::new(tiles.clone());
    Ok(doc)
}

/// Whether a file's Text setting is Legacy ([`Document::mx_text`]).
fn legacy_text(root: &Node) -> bool {
    root.int_of("FCT").map_or(root.child("VRS").is_none(), |v| v != 1)
}

/// A page from its own fields in `root` (`MKBv`, or a page's `PDCv`), and its `layers`.
pub(crate) fn page_content(root: &Node, layers: Vec<Layer>) -> PageContent {
    let width = root.float_of("WID").unwrap_or(1.0).round().clamp(1.0, 65_535.0) as u32;
    let height = root.float_of("HIT").unwrap_or(1.0).round().clamp(1.0, 65_535.0) as u32;
    let bg = root.u32_of("BGC").map(argb).unwrap_or(Rgba::WHITE);
    let frame_count = root.int_of("FRC").unwrap_or(1).clamp(1, 10_000) as usize;
    let blank = Document::new(width, height, root.float_of("RES").unwrap_or(72.0), (bg.a > 0).then_some(bg));
    let mut page = PageContent { layers, ..blank.page_content() };
    page.resolution_cm = root.int_of("RSU") == Some(1);
    if let Some(exp) = root.child("EXP") {
        page.export = crate::export::expv::read(exp);
    }
    // Frame delays (1/100 s) and export flags: EXPv > FNLv > FNMv{FNDi, VISb}.
    let fnm: Vec<&Node> = root
        .child("EXP")
        .and_then(|e| e.child("FNL"))
        .map(|l| l.children_tagged("FNM").collect())
        .unwrap_or_default();
    page.frames = (0..frame_count)
        .map(|i| {
            let f = fnm.get(i);
            Frame {
                name: firecraft_doc::names::local_numbered("Frame {n}", i + 1),
                delay: f.and_then(|f| f.int_of("FND")).unwrap_or(7).clamp(0, 65_535) as u32,
                export: f.and_then(|f| f.bool_of("VIS")).unwrap_or(true),
            }
        })
        .collect();
    if page.layers.is_empty() {
        page.layers.push(Layer::new(firecraft_doc::names::local_numbered("Layer {n}", 1)));
    }
    // The Web Layer on top, with only web objects, as Fireworks MX opens files.
    firecraft_doc::normalize_web_layer(&mut page.layers);
    // The current layer isn't stored (MCLb is per-layer sharing): start on the top normal layer.
    page.current_layer = page.layers.iter().rposition(|l| !l.web).unwrap_or(0);
    page.raw = Some(root.clone());
    page
}

/// The layers `nodes` (`LAYv`) of a page of `doc`, whose own fields are in `root`.
pub(crate) fn read_page_layers(doc: &Document, root: &Node, nodes: &[Node]) -> Vec<Layer> {
    let ctx = Ctx {
        tiles: &doc.raw_tiles,
        origin: (root.float_of("XLC").unwrap_or(0.0), root.float_of("YLC").unwrap_or(0.0)),
        // Only Fireworks CS's files have pages.
        cs: true,
        symbols: doc.symbols.iter().map(|s| (s.id, (s.name.clone(), s.content_bounds()))).collect(),
        mx_text: doc.mx_text,
    };
    nodes.iter().map(|n| read_layer(n, &ctx)).collect()
}

fn read_layer(n: &Node, ctx: &Ctx) -> Layer {
    // Sublayers (Fireworks CS; in MKBv only symbols and layers shared between pages have them).
    if crate::sublayers::has_sublayers(n) {
        let mut layer = read_layer(&crate::sublayers::flattened(n), ctx);
        crate::sublayers::assign(&mut layer, n);
        return layer;
    }
    let mut layer = Layer::new(n.str_of("LNM").unwrap_or("Layer"));
    layer.web = n.bool_of("URL").unwrap_or(false);
    // MCLb{1} = the layer has its own content per frame; MCLb{0} = shared across frames
    // (confirmed with Fireworks MX's layer.sharing on tubes.png; MSLb is something else).
    layer.shared = !n.bool_of("MCL").unwrap_or(true);
    layer.disclosed = n.bool_of("DIS").unwrap_or(true);
    // VIFv: one VISb per frame.
    let vis: Vec<bool> = n
        .child("VIF")
        .map(|v| v.children_tagged("VIS").filter_map(Node::as_bool).collect())
        .unwrap_or_default();
    if vis.iter().all(|&v| v == vis.first().copied().unwrap_or(true)) {
        layer.visible = vis.first().copied().unwrap_or(true);
    } else {
        layer.frame_visible = vis;
    }
    layer.cells = n
        .child("CLL")
        .map(|cll| {
            cll.children_tagged("CEL")
                .map(|cel| {
                    layer.locked |= cel.bool_of("LCK").unwrap_or(false);
                    cel.child("ELM")
                        .map(|elm| read_elements(elm, ctx, 0))
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default();
    if layer.cells.is_empty() {
        layer.cells.push(Vec::new());
    }
    layer.raw = Some(n.clone());
    layer
}

const MAX_GROUP_DEPTH: usize = 64;

/// `ELMv` lists objects top first (as the Layers panel shows them); the model keeps them
/// bottom first (drawing order), so the list is reversed here and in the writer.
fn read_elements(elm: &Node, ctx: &Ctx, depth: usize) -> Vec<Element> {
    elm.children
        .iter()
        .rev()
        .filter_map(|c| read_element(c, ctx, depth))
        .collect()
}

fn read_element(n: &Node, ctx: &Ctx, depth: usize) -> Option<Element> {
    // A hidden member of a path-outline mask, saved by FireCraft as an empty group for Fireworks
    // with the member itself in `FHMv` (write::hidden_outline_member).
    if n.is("GRP")
        && let Some(real) = n.child("FHM").and_then(|f| f.children.first())
    {
        return read_element(real, ctx, depth);
    }
    let kind = match n.tag_str() {
        "IMG" => ElementKind::Bitmap(read_bitmap(n, ctx)?),
        "PTH" => ElementKind::Path(read_path(n, ctx)),
        "TXT" => ElementKind::Text(read_text(n, ctx)),
        "GRP" if depth < MAX_GROUP_DEPTH => read_group(n, ctx, depth),
        "ALS" => read_instance(n, ctx),
        other => ElementKind::Other {
            kind: match other {
                "URL" => "Web Object".into(),
                "ALS" => "Symbol".into(),
                t => t.to_owned(),
            },
            cached: n.child("IMG").and_then(|i| read_bitmap(i, ctx)),
        },
    };
    let mut el = Element::new(kind);
    el.raw = Some(n.clone());
    if n.is("ALS") && ctx.origin != (0.0, 0.0) {
        // In canvas coordinates, as the matrix.
        firecraft_doc::shift_placing(&mut el.raw, -ctx.origin.0, -ctx.origin.1);
    }
    if ctx.origin != (0.0, 0.0) {
        firecraft_doc::auto_shape::shift(&mut el.raw, -ctx.origin.0, -ctx.origin.1);
    }
    el.effects = n
        .child("EFL")
        .map(|efl| firecraft_doc::effects::read_list(efl, ctx.cs))
        .unwrap_or_default();
    let has_effects = el.effects.iter().any(|e| e.active().is_some());
    if let ElementKind::Text(t) = &mut el.kind {
        t.baked_effects = has_effects && t.cached.is_some();
    }
    // Object name (Layers panel / Property inspector), `OBNs`.
    el.name = n.str_of("OBN").filter(|s| !s.is_empty()).map(str::to_owned);
    // Hidden objects (eye off in the Layers panel).
    el.visible = n.bool_of("VIS").unwrap_or(true);
    // Per-object lock (Fireworks CS; MX files don't have it).
    el.locked = n.bool_of("LCK").unwrap_or(false);
    if let Some(b) = n.int_of("BLD") {
        // Hue, Saturation, Color and Luminosity: Fireworks MX and CS store the same number and
        // draw it differently. FireCraft marks the version (FCBi) where the file doesn't tell.
        let mode = firecraft_raster::BlendMode::from_fw_code(b);
        let cs = n.int_of("FCB").map_or(ctx.cs, |v| v == 1);
        el.blend = if cs { mode } else { mode.classic() };
    }
    // OPAi: tenths of a percent (Fireworks saves 25/50/75% as 250/501/749); absent = 100%.
    if let Some(o) = n.int_of("OPA") {
        el.opacity = (o.clamp(0, 1000) as f32) / 10.0;
    }
    Some(el)
}

/// `MSTv`: name `UNMs`, id `MSNi`, frame count `FRCi`, its own `LYLv`.
fn read_symbol(m: &Node, ctx: &Ctx) -> Option<Symbol> {
    let id = m.u32_of("MSN")?;
    let layers: Vec<Layer> = m
        .child("LYL")
        .map(|l| l.children_tagged("LAY").map(|l| read_layer(l, ctx)).collect())
        .unwrap_or_default();
    let mut symbol = Symbol {
        id,
        name: m.str_of("UNM").unwrap_or("Symbol").to_owned(),
        kind: match m.int_of("MSY") {
            Some(1) => firecraft_doc::SymbolKind::Button,
            Some(2) => firecraft_doc::SymbolKind::Animation,
            _ => firecraft_doc::SymbolKind::Graphic,
        },
        layers,
        frames: m.int_of("FRC").unwrap_or(1).clamp(1, 10_000) as usize,
        // NGSv: four NGCf guides, top y, bottom y, left x, right x (read from Fireworks CS
        // files; FireCraft keeps the node as read when saving).
        // (FNGv: the same guides kept by FireCraft where CS can't take them.)
        nine: m.child("NGS").or_else(|| m.child("FNG")).and_then(|n| {
            let v: Vec<f64> = n
                .children
                .iter()
                .filter(|c| c.is("NGC"))
                .filter_map(|c| c.text.trim().parse().ok())
                .collect();
            match v.as_slice() {
                [top, bottom, left, right] => Some((
                    left.min(*right),
                    left.max(*right),
                    top.min(*bottom),
                    top.max(*bottom),
                )),
                _ => None,
            }
        }),
        retouch: Retouch::default(),
        raw: Some(m.clone()),
    };
    // A Bitmap symbol (a Graphic to Fireworks), or one of another type that was painted on.
    symbol.read_painting(m.int_of(MARK));
    Some(symbol)
}

/// `ALSv`: symbol id `MSNi` and placement `MTXv` (symbol space -> document space; FireCraft keeps
/// the matrix in canvas space, i.e. minus the canvas origin).
fn read_instance(n: &Node, ctx: &Ctx) -> ElementKind {
    let symbol = n.u32_of("MSN").unwrap_or(0);
    let doc_space = matrix_of(n.child("MTX"));
    let matrix = Affine::translate(-ctx.origin.0, -ctx.origin.1).then(&doc_space);
    let (name, sb) = ctx
        .symbols
        .get(&symbol)
        .cloned()
        .unwrap_or_else(|| ("Symbol".into(), None));
    let bounds = sb.map(|b| matrix.map_rect(b.0, b.1, b.2, b.3));
    ElementKind::Instance {
        symbol,
        name,
        matrix,
        bounds,
        anim: read_animation(n),
        // FireCraft's own (Fireworks writes none): how the instance was drawn when saved.
        interpolation: n.int_of("FCI").and_then(firecraft_raster::transform::Resample::from_fw_code),
        placing: if n.bool_of("FCE") == Some(true) {
            firecraft_doc::Placing::Exact
        } else {
            let off = |tag| n.float_of(tag).filter(|v| v.is_finite()).unwrap_or(0.0);
            match (off("FCX"), off("FCY")) {
                (0.0, 0.0) => firecraft_doc::Placing::Grid,
                (x, y) => firecraft_doc::Placing::Moved(Affine::translate(-x, -y).then(&matrix)),
            }
        },
    }
}

/// An instance's animation settings (`ANNi` frames, `ANXf`/`ANYf` movement, `ANRi` turn in
/// degrees, `ASCf` scale percent, `ASOi`/`AEOi` start/end opacity per mille); Fireworks MX leaves
/// out the ones at their defaults.
fn read_animation(n: &Node) -> firecraft_doc::Animation {
    let d = firecraft_doc::Animation::default();
    let finite = |v: f64| if v.is_finite() { v } else { 0.0 };
    firecraft_doc::Animation {
        frames: n.int_of("ANN").map_or(d.frames, |v| v.clamp(1, 100_000) as u32),
        dx: finite(n.float_of("ANX").unwrap_or(d.dx)),
        dy: finite(n.float_of("ANY").unwrap_or(d.dy)),
        scale: finite(n.float_of("ASC").unwrap_or(d.scale)),
        rotation: n.int_of("ANR").map_or(d.rotation, |v| v as i32 as f64),
        start_opacity: n.int_of("ASO").map_or(d.start_opacity, |v| v.clamp(0, 1000) as u32),
        end_opacity: n.int_of("AEO").map_or(d.end_opacity, |v| v.clamp(0, 1000) as u32),
    }
}

/// Groups: `GRTi` 0 = plain group, 1 = "mask to image", a grayscale mask (a vector mask in
/// `MRMv` with an `IMGv` mask cache first in `ELMv`, or a bitmap mask first in `ELMv`), 2 =
/// "mask to path" (the mask is the top object in `ELMv`: a path outline, or for a bitmap its
/// alpha channel). `LNKb`, `MENb` and `MNAb` are the mask's flags (measured in Fireworks MX,
/// docs/behavior/masks.md).
fn read_group(n: &Node, ctx: &Ctx, depth: usize) -> ElementKind {
    let elm = n.child("ELM");
    let mut kids: Vec<&Node> = elm.map(|e| e.children.iter().collect()).unwrap_or_default();
    let flags = firecraft_doc::MaskFlags {
        linked: n.bool_of("LNK").unwrap_or(true),
        enabled: n.bool_of("MEN").unwrap_or(true),
        show_attrs: !n.bool_of("MNA").unwrap_or(false),
    };
    match n.int_of("GRT").unwrap_or(0) {
        1 => {
            let Some(mask) = n
                .child("MRM")
                .and_then(|m| m.children.first())
                .and_then(|m| read_element(m, ctx, depth + 1))
            else {
                // A bitmap mask has no MRMv: the first (top) ELMv child is the mask itself, stored
                // inverted (Fireworks keeps 255 - value; measured: a white mask is saved black).
                if kids.len() >= 2 && kids.first().is_some_and(|k| k.is("IMG"))
                    && let Some(mut mask) = read_element(kids.remove(0), ctx, depth + 1)
                {
                    if let ElementKind::Bitmap(b) = &mut mask.kind {
                        invert_mask_bitmap(&mut b.image);
                    }
                    let content = kids
                        .iter()
                        .rev()
                        .filter_map(|c| read_element(c, ctx, depth + 1))
                        .collect();
                    return ElementKind::Masked {
                        content,
                        mask: Box::new(mask),
                        mode: MaskMode::Grayscale,
                        cache: None,
                        cache_key: 0,
                        flags,
                    };
                }
                return plain_group(n, ctx, depth);
            };
            // The cache is an IMGv on top covering the mask: its bounds, grown by as far as the
            // mask's strokes and effects reach (769_edit2: a glowing mask, cache 5 px wider).
            let mut cache = None;
            if let (Some(first), Some(mb)) = (kids.first(), mask.bounds())
                && first.is("IMG")
                && let Some(b) = read_bitmap(first, ctx)
            {
                let reach = mask.visual_bounds(&firecraft_doc::RenderCtx::EMPTY).unwrap_or(mb);
                let (l, t) = (b.x as f64, b.y as f64);
                let (r, bt) = (l + b.image.width() as f64, t + b.image.height() as f64);
                let tol = 1.5;
                if l <= mb.0 + tol
                    && t <= mb.1 + tol
                    && r >= mb.0 + mb.2 - tol
                    && bt >= mb.1 + mb.3 - tol
                    && l >= reach.0 - tol
                    && t >= reach.1 - tol
                    && r <= reach.0 + reach.2 + tol
                    && bt <= reach.1 + reach.3 + tol
                {
                    let mut e = Element::new(ElementKind::Bitmap(b));
                    e.raw = Some((*first).clone());
                    cache = Some(Box::new(e));
                    kids.remove(0);
                }
            }
            let content = kids
                .iter()
                .rev()
                .filter_map(|c| read_element(c, ctx, depth + 1))
                .collect();
            let cache_key = firecraft_doc::element_key(&mask, &firecraft_doc::RenderCtx::EMPTY);
            ElementKind::Masked {
                content,
                mask: Box::new(mask),
                mode: MaskMode::Grayscale,
                cache,
                cache_key,
                flags,
            }
        }
        2 if kids.len() >= 2 => {
            let Some(mask) = read_element(kids.remove(0), ctx, depth + 1) else {
                return plain_group(n, ctx, depth);
            };
            let content = kids
                .iter()
                .rev()
                .filter_map(|c| read_element(c, ctx, depth + 1))
                .collect();
            // A bitmap masks by its alpha channel, anything else by its path outline.
            let mode = if matches!(mask.kind, ElementKind::Bitmap(_)) {
                MaskMode::Alpha
            } else {
                MaskMode::PathOutline
            };
            ElementKind::Masked {
                content,
                mask: Box::new(mask),
                mode,
                cache: None,
                cache_key: 0,
                flags,
            }
        }
        _ => plain_group(n, ctx, depth),
    }
}

/// Fireworks stores bitmap masks with inverted colour channels (alpha unchanged); the same
/// function converts both ways.
pub(crate) fn invert_mask_bitmap(img: &mut RgbaImage) {
    for p in img.pixels_mut() {
        *p = Rgba::new(255 - p.r, 255 - p.g, 255 - p.b, p.a);
    }
}

fn plain_group(n: &Node, ctx: &Ctx, depth: usize) -> ElementKind {
    ElementKind::Group(
        n.child("ELM")
            .map(|e| read_elements(e, ctx, depth + 1))
            .unwrap_or_default(),
    )
}

/// Assemble an `IMGv` (or `MSKv`-shaped) element's tiles into an image.
fn read_bitmap(n: &Node, ctx: &Ctx) -> Option<Bitmap> {
    let w = n.int_of("WPX")?.clamp(0, 65_535) as u32;
    let h = n.int_of("HPX")?.clamp(0, 65_535) as u32;
    let tsz = n.int_of("TSZ").unwrap_or(IMAGE_TILE as i64).clamp(1, 4096) as u32;
    // The pixel buffer (and its tile grid) starts at XLCf/YLCf and is WPXi x HPXi. XOFf/YOFf crop
    // its top-left: Fireworks' image rectangle is (XLC + XOF, YLC + YOF) .. (XLC + W, YLC + H)
    // (Fireworks MX's bitmap constructor, `0x62acd0`). Hidden pixels are dropped.
    let x = (n.float_of("XLC").unwrap_or(0.0) - ctx.origin.0).round() as i64;
    let y = (n.float_of("YLC").unwrap_or(0.0) - ctx.origin.1).round() as i64;
    let xof = n.float_of("XOF").unwrap_or(0.0).round().clamp(0.0, w as f64) as u32;
    let yof = n.float_of("YOF").unwrap_or(0.0).round().clamp(0.0, h as f64) as u32;
    let mut image = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    let cols = w.div_ceil(tsz).max(1);
    // One entry per tile, row-major: `TIDi` names a stored tile, `TMCi` is a tile of one colour
    // (ARGB) that Fireworks MX stores without pixels. They mix in one image (measured
    // 2026-11-15: a 300x200 green rectangle flattened gave TMCi, TMCi for its two whole tiles and
    // TIDi for the four running past its edge).
    let entries: Vec<&Node> = n
        .child("TIL")
        .map(|t| t.children.iter().collect())
        .unwrap_or_default();
    for (i, entry) in entries.iter().enumerate() {
        let (tx, ty) = ((i as u32 % cols) * tsz, (i as u32 / cols) * tsz);
        if entry.is("TMC") {
            let Some(color) = entry.as_u32().map(argb) else { continue };
            for py in ty..(ty + tsz).min(h) {
                for px in tx..(tx + tsz).min(w) {
                    image.set(px as i64, py as i64, color);
                }
            }
            continue;
        }
        let Some(tile) = entry.as_u32().and_then(|id| ctx.tiles.get(&id)) else { continue };
        for (k, &[a, r, g, b]) in tile.data.as_chunks::<4>().0.iter().enumerate() {
            let (px_x, px_y) = (tx + k as u32 % tsz, ty + k as u32 / tsz);
            if px_x < w && px_y < h {
                image.set(px_x as i64, px_y as i64, Rgba::new(r, g, b, a));
            }
        }
    }
    if xof > 0 || yof > 0 {
        let mut visible = RgbaImage::new(w - xof, h - yof, Rgba::TRANSPARENT);
        visible.draw(&image, -(xof as i64), -(yof as i64), 255);
        return Some(Bitmap {
            x: x + xof as i64,
            y: y + yof as i64,
            image: visible,
        });
    }
    Some(Bitmap { x, y, image })
}

/// An object's stroke (`PATv`'s `BPLv`, colour and texture; placement `BRPi` on `n`).
fn read_stroke(n: &Node, ctx: &Ctx) -> Option<Stroke> {
    n.child("PAT").and_then(|a| {
        let preset = a.child("BPL")?;
        Some(Stroke {
            color: argb(a.u32_of("BCL").unwrap_or(0xFF00_0000)),
            category: preset.str_of("CAT").unwrap_or("bc_Pencil").to_owned(),
            name: preset.str_of("INM").unwrap_or_default().to_owned(),
            diameter: preset.int_of("BDI").unwrap_or(1).clamp(1, 1000) as f64,
            // BSEi is in tenths of a percent (1000 = 100%).
            softness: (preset.int_of("BSE").unwrap_or(0).clamp(0, 1000) / 10) as u8,
            anti_alias: preset.bool_of("BIA").unwrap_or(true),
            brush: Some(preset.clone()),
            placement: n.int_of("BRP").unwrap_or(1).clamp(0, 2) as u8,
            texture: a.child("TXB").and_then(|t| read_texture(t, ctx)),
        })
    })
}

/// An object's fill (`PATv`'s `FPLv` and colour, the texture, gradient or pattern handles on `n`).
fn read_fill(n: &Node, ctx: &Ctx) -> Option<Fill> {
    n.child("PAT").and_then(|a| {
        let preset = a.child("FPL")?;
        let category = preset.str_of("CAT").unwrap_or("fc_Solid").to_owned();
        Some(Fill {
            color: argb(a.u32_of("FCL").unwrap_or(0xFF00_0000)),
            anti_alias: preset.int_of("FET").unwrap_or(1) != 0,
            feather: preset.int_of("FEF").unwrap_or(0).clamp(0, 1024) as u16,
            pattern: (category == "fc_Pattern")
                .then(|| read_pattern(preset, n, ctx))
                .flatten(),
            dither: (category == "fc_WebDither")
                .then(|| read_web_dither(preset))
                .flatten(),
            dither_transparent: preset.bool_of("FDT").unwrap_or(false),
            gradient: read_gradient(&category, preset, n, ctx),
            category,
            texture: a.child("TXF").and_then(|t| read_texture(t, ctx)),
            texture_amount: preset.int_of("FTB").unwrap_or(0).clamp(0, 1000) as u16,
            // FSMi 1 = transparent; anything else (2 is the default) lightens the colour.
            texture_transparent: preset.int_of("FSM") == Some(1),
        })
    })
}

fn read_path(n: &Node, ctx: &Ctx) -> Path {
    let (ox, oy) = ctx.origin;
    let contours: Vec<Contour> = n
        .child("PBL")
        .map(|pbl| {
            pbl.children_tagged("PBP")
                .map(|pbp| Contour {
                    closed: pbp.bool_of("ISC").unwrap_or(false),
                    points: pbp
                        .children_tagged("PBT")
                        .map(|p| {
                            // Control points are absolute; a missing one coincides with the anchor.
                            let (ax, ay) =
                                (p.float_of("XLC").unwrap_or(0.0), p.float_of("YLC").unwrap_or(0.0));
                            let rel = |tx: &str, ty: &str| {
                                (
                                    p.float_of(tx).map(|v| v - ax).unwrap_or(0.0),
                                    p.float_of(ty).map(|v| v - ay).unwrap_or(0.0),
                                )
                            };
                            BezierPoint {
                                x: ax - ox,
                                y: ay - oy,
                                pred: rel("XPC", "YPC"),
                                succ: rel("XSC", "YSC"),
                            }
                        })
                        .collect(),
                })
                .collect()
        })
        .unwrap_or_default();
    let fill = read_fill(n, ctx);
    let stroke = read_stroke(n, ctx);
    let rect = read_rect(n, &contours, ctx);
    let pcl = read_pcl(n, &contours, ctx);
    let texture_origin = match (n.float_of("TOX"), n.float_of("TOY")) {
        (Some(x), Some(y)) => Some((x - ctx.origin.0, y - ctx.origin.1)),
        _ => None,
    };
    Path {
        contours,
        fill,
        stroke,
        rect,
        pcl,
        texture_origin,
    }
}

/// A texture (`TXBv`/`TXFv { INMs [UNMs] MSKv }`): its name and 8-bit mask, whose tiles
/// (`TSZi{100}`) are 256 x 256 coverage bytes laid out row-major over `WPXi` x `HPXi`. A texture
/// FireCraft scaled with its object has its own tile and placement in `FTPv` (Fireworks drops it
/// when it saves the file; the plain mask then shows the same).
fn read_texture(n: &Node, ctx: &Ctx) -> Option<firecraft_doc::Texture> {
    let own = n.child("FTP").and_then(|p| {
        let v: Vec<f64> = p.str_of("FTM")?.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        let &[a, b, c, d, e, f] = v.as_slice() else { return None };
        let placement = firecraft_doc::texture::Placement { a, b, c, d, e, f };
        let mut t = read_mask(p.child("MSK")?, ctx)?;
        t.placement = Some(placement).filter(|p| p.is_valid());
        t.placement.is_some().then_some(t)
    });
    let mut texture = own.or_else(|| read_mask(n.child("MSK")?, ctx))?;
    texture.name = n.str_of("INM").unwrap_or_default().to_owned();
    texture.display_name = n.str_of("UNM").map(str::to_owned);
    Some(texture)
}

/// A texture's `MSKv`, as a texture without a name.
fn read_mask(m: &Node, ctx: &Ctx) -> Option<firecraft_doc::Texture> {
    let w = m.int_of("WPX")?.clamp(0, 16_384) as u32;
    let h = m.int_of("HPX")?.clamp(0, 16_384) as u32;
    let tsz = m.int_of("TSZ").unwrap_or(256).clamp(1, 4096) as u32;
    let cols = w.div_ceil(tsz).max(1);
    let mut data = vec![255u8; w as usize * h as usize];
    let ids = m
        .child("TIL")
        .map(|t| t.children.iter().filter_map(Node::as_u32).collect::<Vec<_>>())
        .unwrap_or_default();
    let mut found = false;
    for (i, id) in ids.iter().enumerate() {
        let Some(tile) = ctx.tiles.get(id) else { continue };
        found = true;
        let (tx, ty) = ((i as u32 % cols) * tsz, (i as u32 / cols) * tsz);
        for y in 0..tsz.min(h.saturating_sub(ty)) {
            for x in 0..tsz.min(w.saturating_sub(tx)) {
                if let (Some(v), Some(d)) = (
                    tile.data.get((y * tsz + x) as usize),
                    data.get_mut(((ty + y) * w + tx + x) as usize),
                ) {
                    *d = *v;
                }
            }
        }
    }
    if !found {
        return None;
    }
    firecraft_doc::Texture::new("", w, h, data)
}

/// Fireworks' flattened outline (`PCLv { PPLv* { ISCb, PPTv* { XLCf YLCf PRSf VELf RNDi } } }`,
/// document coordinates): what its brushes stroke, with pen pressure and velocity per point.
fn read_pcl(n: &Node, contours: &[Contour], ctx: &Ctx) -> Option<StoredPolyline> {
    let (ox, oy) = ctx.origin;
    let lines: Vec<PolyLine> = n
        .child("PCL")?
        .children_tagged("PPL")
        .map(|l| PolyLine {
            closed: l.bool_of("ISC").unwrap_or(false),
            points: l
                .children_tagged("PPT")
                .map(|p| PolyPoint {
                    x: p.float_of("XLC").unwrap_or(0.0) - ox,
                    y: p.float_of("YLC").unwrap_or(0.0) - oy,
                    pressure: p.float_of("PRS").unwrap_or(0.0) as f32,
                    velocity: p.float_of("VEL").unwrap_or(0.0) as f32,
                    seed: p.u32_of("RND").unwrap_or(0),
                })
                .collect(),
        })
        .collect();
    (!lines.is_empty()).then(|| StoredPolyline {
        source: contours.to_vec(),
        lines,
    })
}

/// A Fireworks matrix (`MTXv`, row vectors) as an `Affine`.
pub(crate) fn matrix_of(m: Option<&Node>) -> Affine {
    let g = |t: &str, d: f64| m.and_then(|m| m.float_of(t)).unwrap_or(d);
    Affine {
        a: g("M00", 1.0),
        b: g("M01", 0.0),
        g: g("M02", 0.0),
        c: g("M10", 0.0),
        d: g("M11", 1.0),
        h: g("M12", 0.0),
        e: g("M20", 0.0),
        f: g("M21", 0.0),
        i: g("M22", 1.0),
    }
}

/// A rectangle primitive (`PRIv`: base box `RCTv` with roundness `RDSf`, matrix `MTXv`). If the
/// record doesn't match the path's points (files saved by FireCraft before it kept primitives
/// in step), it is fitted to them; if it can't be, the path is read as a plain path.
fn read_rect(n: &Node, contours: &[Contour], ctx: &Ctx) -> Option<RectShape> {
    let pri = n.child("PRI")?;
    let r = pri.child("RCT")?;
    let (l, t, rt, b) = (
        r.float_of("LFT")?,
        r.float_of("TOP")?,
        r.float_of("RIT")?,
        r.float_of("BOT")?,
    );
    // (Possibly with perspective: Fireworks keeps a distorted rectangle a primitive.)
    let doc_space = matrix_of(pri.child("MTX"));
    let mut shape = RectShape::new(l, t, rt, b, r.float_of("RDS").unwrap_or(0.0));
    shape.matrix = Affine::translate(-ctx.origin.0, -ctx.origin.1).then(&doc_space);
    let path = Path {
        contours: contours.to_vec(),
        rect: Some(shape),
        ..Path::default()
    };
    path.rect_in_step()
}

/// Gradient stops (`FGLv`: colour ramp `FG0`/`FGV`, opacity ramp `FG1`) and handles
/// (`PSXf`.. on the path, document coordinates).
fn read_gradient(category: &str, preset: &Node, path: &Node, ctx: &Ctx) -> Option<Gradient> {
    let kind = GradientKind::from_category(category)?;
    let fgl = preset.child("FGL")?;
    let stops = |n: &Node| -> Vec<(f32, Rgba)> {
        let mut v: Vec<(f32, Rgba)> = n
            .children_tagged("FGI")
            .map(|i| {
                (
                    i.float_of("FGP").unwrap_or(0.0).clamp(0.0, 1.0) as f32,
                    argb(i.u32_of("FGC").unwrap_or(0xFF00_0000)),
                )
            })
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    };
    let fgy = fgl.child("FGY");
    let colors = fgy
        .and_then(|y| y.child("FG0"))
        .or_else(|| fgl.child("FGV"))
        .map(stops)
        .unwrap_or_default();
    // The opacity ramp keeps opacity in each stop's alpha byte.
    let opacity = fgy
        .and_then(|y| y.child("FG1"))
        .map(|n| stops(n).into_iter().map(|(p, c)| (p, c.a)).collect())
        .unwrap_or_default();
    let (ox, oy) = ctx.origin;
    let pt = |x: &str, y: &str| {
        (
            path.float_of(x).unwrap_or(0.0) - ox,
            path.float_of(y).unwrap_or(0.0) - oy,
        )
    };
    Some(Gradient {
        kind,
        colors,
        opacity,
        start: pt("PSX", "PSY"),
        end: pt("PEX", "PEY"),
        side: pt("PFX", "PFY"),
    })
}

/// A pattern fill: its image is stored in the file (`FPTv`), with the handles on the path.
fn read_pattern(preset: &Node, path: &Node, ctx: &Ctx) -> Option<PatternFill> {
    let fpt = preset.child("FPT")?;
    let image = read_bitmap(fpt.child("IMG")?, ctx)?.image;
    let (ox, oy) = ctx.origin;
    let pt = |x: &str, y: &str| {
        (
            path.float_of(x).unwrap_or(0.0) - ox,
            path.float_of(y).unwrap_or(0.0) - oy,
        )
    };
    Some(PatternFill {
        name: fpt.str_of("INM").unwrap_or_default().to_owned(),
        image,
        start: pt("PSX", "PSY"),
        end: pt("PEX", "PEY"),
        side: pt("PFX", "PFY"),
    })
}

/// A Web Dither fill's 2 x 2 tile.
fn read_web_dither(preset: &Node) -> Option<[Rgba; 4]> {
    let c = |t: &str| preset.u32_of(t).map(argb);
    Some([c("FD1")?, c("FD2")?, c("FD3")?, c("FD4")?])
}

/// A run's attributes: `base`, changed by whatever `n` (or a run's preceding nodes) sets.
/// How many of a record's `RKN` units make the em fraction FireCraft keeps (Fireworks MX's
/// unit: `RKN 0.34` spaces letters by 34% of the size). Fireworks CS counts tenths of that,
/// as FirePixel measured (`RKNf · PTSf / 10` px).
pub(crate) fn tracking_unit(cs: bool) -> f64 {
    if cs { 10.0 } else { 1.0 }
}

///
/// `BOLb` and `ITLb` in a record with Fireworks CS's block (`cs_styles`; FireCraft's own in Modern
/// mode too) are made up on top of the named face; in Fireworks MX's they choose the family's.
fn text_attrs(nodes: &[&Node], base: &TextRun, cs: bool, cs_styles: bool) -> TextRun {
    let mut r = base.clone();
    for n in nodes {
        let t = String::from_utf8_lossy(&n.tag).to_string();
        match t.as_str() {
            "FON" => r.font = n.as_str().unwrap_or(&r.font).to_owned(),
            "PTS" => r.size = n.as_float().unwrap_or(r.size),
            "BOL" if cs_styles => r.faux_bold = n.as_bool().unwrap_or(r.faux_bold),
            "ITL" if cs_styles => r.faux_italic = n.as_bool().unwrap_or(r.faux_italic),
            "BOL" => r.bold = n.as_bool().unwrap_or(r.bold),
            "ITL" => r.italic = n.as_bool().unwrap_or(r.italic),
            "UND" => r.underline = n.as_bool().unwrap_or(r.underline),
            "HSC" => r.h_scale = n.as_float().unwrap_or(r.h_scale),
            "RKN" => r.tracking = n.as_float().map_or(r.tracking, |v| v / tracking_unit(cs)),
            "BLS" => r.baseline_shift = n.as_float().unwrap_or(r.baseline_shift),
            "LED" => r.leading = n.as_float().unwrap_or(r.leading),
            "LDM" => r.leading_px = n.as_int().unwrap_or(0) != 0,
            "JST" => {
                // 0 to 4, Stretch (4) too: Fireworks MX keeps it (measured 2026-12-17; Fireworks CS6
                // has no Stretch to store). Vertical text's may have 0x10 added.
                let v = n.as_int().unwrap_or(0) & 0x0f;
                r.align = if v <= 4 { v as u8 } else { 0 };
            }
            "PIN" => r.indent = n.as_float().unwrap_or(r.indent),
            "PSB" => r.space_before = n.as_float().unwrap_or(r.space_before),
            "PSA" => r.space_after = n.as_float().unwrap_or(r.space_after),
            "FCL" => r.color = n.as_u32().map_or(r.color, argb),
            _ => {}
        }
    }
    r
}

/// Whether a text record is laid out by Fireworks CS's rules: it has CS's own block (`LFAf`..)
/// and isn't one FireCraft wrote with Fireworks MX's layout (`FMLb`, see `write_text`).
pub(crate) fn cs_text(n: &Node) -> bool {
    n.child("LFA").is_some() && n.child("FML").is_none()
}

/// How far Fireworks MX has moved a text object since it was typed: it leaves the block where it
/// was and keeps the move in the matrix. Only plain moves (a scaled or rotated object keeps its
/// matrix), and only MX's records: Fireworks CS moves the block itself.
pub(crate) fn text_move(n: &Node) -> Option<(f64, f64)> {
    let m = matrix_of(n.child("MTX"));
    let plain = [m.a - 1.0, m.b, m.g, m.c, m.d - 1.0, m.h, m.i - 1.0]
        .iter()
        .all(|v| v.abs() < 1e-9);
    (plain && !cs_text(n) && (m.e != 0.0 || m.f != 0.0)).then_some((m.e, m.f))
}

/// A text object's matrix in canvas space: a scale, rotation, skew or distortion. A plain move goes
/// into the block (see [`text_move`]) but in Fireworks CS's records, which move the block themselves
/// (measured in CS6, 2026-12-24) and so shouldn't have one: there it stays in the matrix.
fn text_matrix(n: &Node, ctx: &Ctx) -> Affine {
    let m = matrix_of(n.child("MTX"));
    if firecraft_doc::element::plain_move(&m).is_some_and(|v| !cs_text(n) || v == (0.0, 0.0)) {
        return Affine::IDENTITY;
    }
    let (ox, oy) = ctx.origin;
    Affine::translate(-ox, -oy)
        .then(&m)
        .then(&Affine::translate(ox, oy))
}

fn read_text(n: &Node, ctx: &Ctx) -> Text {
    let base = TextRun {
        text: String::new(),
        font: "Arial".into(),
        size: 12.0,
        color: n
            .child("PAT")
            .and_then(|a| a.u32_of("FCL"))
            .map(argb)
            .unwrap_or(Rgba::BLACK),
        bold: false,
        italic: false,
        faux_bold: false,
        faux_italic: false,
        underline: false,
        h_scale: 1.0,
        tracking: 0.0,
        baseline_shift: 0.0,
        leading: 1.0,
        leading_px: false,
        align: 0,
        indent: 0.0,
        space_before: 0.0,
        space_after: 0.0,
    };
    let own: Vec<&Node> = n.children.iter().collect();
    let cs = cs_text(n);
    let cs_styles = n.child("LFA").is_some();
    let initial = text_attrs(&own, &base, cs, cs_styles);
    // `TFSv`: attribute changes, then the characters they apply to.
    let mut runs = Vec::new();
    let mut current = initial.clone();
    let mut pending: Vec<&Node> = Vec::new();
    for c in n.child("TFS").map_or(&[][..], |t| &t.children) {
        if c.is("TRN") {
            current = text_attrs(&pending, &current, cs, cs_styles);
            pending.clear();
            runs.push(TextRun {
                text: c.as_str().unwrap_or_default().to_owned(),
                ..current.clone()
            });
        } else {
            pending.push(c);
        }
    }
    // Fireworks CS's runs name the PostScript font ("Akrobat-Black"; the object's `FONs` is only
    // the family): kept, since the family alone would lose the weight.
    let (ox, oy) = ctx.origin;
    let edge = |t: &str| n.float_of(t).unwrap_or(0.0);
    // Fireworks CS: `TFTi` says what kind of block it is, and `LFAf`.. where.
    let kind = n.int_of("TFT");
    // FireCraft's own records (laid out as Fireworks MX does) keep their block in `LFT`..`BOT`.
    let cs_kind = kind.filter(|_| cs);
    let anchor = (cs_kind == Some(0)).then(|| (edge("LFA") - ox, edge("TOA") - oy));
    // Text on a path has its typed block there too, whoever wrote it (`LFT`.. is its drawn extent).
    let on_a_path = kind == Some(2) && n.child("LFA").is_some();
    let frame = (cs_kind == Some(1) || on_a_path).then(|| {
        (
            edge("LFA") - ox,
            edge("TOA") - oy,
            edge("RIA") - ox,
            edge("BOA") - oy,
        )
    });
    Text {
        text: runs.iter().map(|r| r.text.as_str()).collect(),
        font: initial.font.clone(),
        size: initial.size,
        color: initial.color,
        bold: initial.bold,
        italic: initial.italic,
        underline: initial.underline,
        runs,
        rect: frame.unwrap_or_else(|| {
            let (dx, mut dy) = text_move(n).unwrap_or_default();
            // FireCraft's own block, where it moved it for Fireworks CS (`FMYf`, see `cs_block`).
            if n.child("FML").is_some() {
                dy -= n.float_of("FMY").unwrap_or(0.0);
            }
            (
                edge("LFT") - ox + dx,
                edge("TOP") - oy + dy,
                edge("RIT") - ox + dx,
                edge("BOT") - oy + dy,
            )
        }),
        anchor,
        on_path: kind == Some(3),
        path: n.child("TAP").filter(|_| kind != Some(3)).and_then(|tap| {
            let pth = tap.child("PTH")?;
            Some(firecraft_doc::TextPath {
                mode: tap.int_of("TAM").unwrap_or(0).clamp(0, 3) as u8,
                offset: tap.float_of("CHO").unwrap_or(0.0),
                path: Box::new(read_element(pth, ctx, 0)?),
            })
        }),
        auto_kern: n.bool_of("ATK").unwrap_or(true),
        anti_alias: n.int_of("TAA").unwrap_or(0).clamp(0, 2) as u8,
        // A block that grows with its text: Fireworks MX's flag, and FireCraft's own from before
        // it was known (files until 0.5.2). Fireworks CS sets the flag on all its point text.
        auto_width: n.int_of("FAW") == Some(1) || (!cs && anchor.is_none() && n.bool_of("ATE") == Some(true)),
        cs_layout: cs,
        cs_drawing: !ctx.mx_text,
        matrix: text_matrix(n, ctx),
        stroke: read_stroke(n, ctx),
        orientation: n.int_of("ORI").unwrap_or(0).clamp(0, 3) as u8,
        fill_over_stroke: n.bool_of("FOT").unwrap_or(false),
        // Plain colour comes from the runs. A hard edge is MX's "No Anti-Alias".
        fill: read_fill(n, ctx).filter(|f| {
            f.gradient.is_some()
                || f.pattern.is_some()
                || f.dither.is_some()
                || f.texture_amount > 0
                || !(f.anti_alias || f.feather > 0)
        }),
        edited: false,
        baked_effects: false,
        cached: n.child("IMG").and_then(|i| read_bitmap(i, ctx)),
    }
}

/// A text object read from its record alone, for tests.
#[cfg(test)]
pub(crate) fn text_from_node(n: &Node) -> Text {
    read_text(
        n,
        &Ctx {
            tiles: &HashMap::new(),
            origin: (0.0, 0.0),
            cs: false,
            symbols: HashMap::new(),
            mx_text: true,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_colour_tiles_fill_their_cell() {
        // As Fireworks MX writes a 300x200 image (3 x 2 tiles of 128): red and blue `TMCi` tiles,
        // a stored tile, then three tiles with no entry.
        let mut data = Vec::with_capacity(128 * 128 * 4);
        for _ in 0..128 * 128 {
            data.extend_from_slice(&[255, 0, 255, 0]); // A, R, G, B: green
        }
        let tile = Tile {
            id: 7,
            flags: 0,
            reserved: [0; 64],
            data,
        };
        let tiles = HashMap::from([(7, tile)]);
        let ctx = Ctx {
            tiles: &tiles,
            origin: (0.0, 0.0),
            cs: false,
            symbols: HashMap::new(),
            mx_text: true,
        };
        let n = Node::vector(
            "IMG",
            vec![
                Node::float("XLC", 10.0),
                Node::float("YLC", 20.0),
                Node::int("WPX", 300),
                Node::int("HPX", 200),
                Node::int("TSZ", 128),
                Node::vector(
                    "TIL",
                    vec![
                        Node::int("TMC", 0xffff_0000),
                        Node::int("TMC", 0xff00_00ff),
                        Node::int("TID", 7),
                    ],
                ),
            ],
        );
        let b = read_bitmap(&n, &ctx).expect("a bitmap");
        assert_eq!((b.x, b.y, b.image.width(), b.image.height()), (10, 20, 300, 200));
        assert_eq!(b.image.get(0, 0), Some(Rgba::new(255, 0, 0, 255)));
        assert_eq!(b.image.get(127, 127), Some(Rgba::new(255, 0, 0, 255)));
        assert_eq!(b.image.get(128, 0), Some(Rgba::new(0, 0, 255, 255)));
        assert_eq!(b.image.get(299, 10), Some(Rgba::new(0, 255, 0, 255)), "the stored tile");
        assert_eq!(b.image.get(10, 150).map(|p| p.a), Some(0), "no entry: transparent");
    }

    #[test]
    fn a_single_colour_tile_is_clipped_to_a_smaller_image() {
        // solid_color_bitmaps.png: a 100x80 image whose one tile is `TMCi = ffff0000`.
        let tiles = HashMap::new();
        let ctx = Ctx {
            tiles: &tiles,
            origin: (0.0, 0.0),
            cs: false,
            symbols: HashMap::new(),
            mx_text: true,
        };
        let n = Node::vector(
            "IMG",
            vec![
                Node::int("WPX", 100),
                Node::int("HPX", 80),
                Node::int("TSZ", 128),
                Node::vector("TIL", vec![Node::int("TMC", 0xffff_0000)]),
            ],
        );
        let b = read_bitmap(&n, &ctx).expect("a bitmap");
        assert_eq!((b.image.width(), b.image.height()), (100, 80));
        assert!(b.image.pixels().iter().all(|p| *p == Rgba::new(255, 0, 0, 255)));
    }
}

#[cfg(test)]
mod bitmap_symbol_tests {
    use firecraft_doc::{Animation, Bitmap, Document, Element, ElementKind, Layer, Retouch, Symbol, SymbolKind};
    use firecraft_fwpng::Node;
    use firecraft_raster::transform::Affine;
    use firecraft_raster::{Rgba, RgbaImage};

    fn bitmap(x: i64, y: i64, w: u32, h: u32, c: Rgba) -> Bitmap {
        let mut image = RgbaImage::new(w, h, c);
        image.set(1, 1, Rgba::new(1, 2, 3, c.a));
        Bitmap { x, y, image }
    }

    /// A Bitmap symbol of two layers, painted and half erased.
    fn doc() -> Document {
        let mut doc = Document::new(80, 60, 72.0, None);
        let layer = |name: &str, b: Bitmap| {
            let mut l = Layer::new(name);
            l.cells = vec![vec![Element::new(ElementKind::Bitmap(b))]];
            l
        };
        let mut retouch = Retouch::default();
        retouch.set_paint(Some(bitmap(-25, -5, 30, 8, Rgba::new(0, 0, 200, 180))));
        retouch.set_erased(Some(bitmap(-10, -10, 12, 25, Rgba::new(255, 0, 0, 128))));
        doc.symbols = std::sync::Arc::new(vec![Symbol {
            id: 7,
            name: "S".into(),
            kind: SymbolKind::Bitmap,
            layers: vec![
                layer("One", bitmap(-20, -15, 40, 30, Rgba::new(200, 100, 0, 255))),
                layer("Two", bitmap(5, 5, 20, 20, Rgba::new(0, 150, 60, 255))),
                Layer::web_layer(),
            ],
            frames: 1,
            nine: None,
            retouch,
            raw: None,
        }]);
        let bounds = doc.symbols[0].content_bounds().map(|(x, y, w, h)| (x + 40.0, y + 30.0, w, h));
        doc.layers[0].cells[0].push(Element::new(ElementKind::Instance {
            symbol: 7,
            name: "S".into(),
            matrix: Affine::translate(40.0, 30.0),
            bounds,
            anim: Animation::default(),
            interpolation: None,
            placing: Default::default(),
        }));
        doc
    }

    /// `change` every node `tag` in `n`.
    fn each(n: &mut Node, tag: &str, change: &dyn Fn(&mut Node)) {
        for c in &mut n.children {
            each(c, tag, change);
            if c.is(tag) {
                change(c);
            }
        }
    }

    /// Without the names and the note a Painting layer is known by.
    fn forget(symbol: &mut Node) {
        for tag in ["IMG", "LAY"] {
            each(symbol, tag, &|n| n.children.retain(|c| !(c.is("OBN") || c.is("LNM") || c.is("EFL"))));
        }
    }

    /// The document as FireCraft reads it back, or with its symbols as after Fireworks MX saved the file
    /// and `then` changed them (the `MSTv` nodes): it drops what it doesn't know, and groups of one.
    fn read_back(doc: &Document, fireworks: Option<&dyn Fn(&mut Node)>) -> Document {
        let mut back = crate::open(&crate::save_fireworks_png(doc).expect("saved"), None).expect("opened");
        if let Some(then) = fireworks {
            fn strip(n: &mut Node) {
                n.children.retain(|c| !c.is(super::MARK));
                n.children.iter_mut().for_each(strip);
                for c in n.children.iter_mut().filter(|c| c.is("GRP") && c.int_of("GRT") == Some(0)) {
                    if let Some([one]) = c.child("ELM").map(|e| e.children.as_slice()) {
                        *c = one.clone();
                    }
                }
            }
            let (mut root, tiles) = crate::write::fireworks_tree(doc);
            strip(&mut root);
            each(&mut root, "MST", then);
            let tiles = tiles.into_iter().map(|t| (t.id, t)).collect();
            let ctx = super::Ctx {
                tiles: &tiles,
                origin: (0.0, 0.0),
                cs: false,
                symbols: Default::default(),
                mx_text: true,
            };
            let msl = root.child("MSL").expect("symbols");
            let symbols = msl.children_tagged("MST").filter_map(|m| super::read_symbol(m, &ctx)).collect();
            back.symbols = std::sync::Arc::new(symbols);
        }
        back
    }

    #[test]
    fn a_bitmap_symbol_comes_back_as_it_was() {
        let doc = doc();
        // Twice: what was read is written again from its nodes.
        let mut back = doc.clone();
        for _ in 0..2 {
            back = read_back(&back, None);
            let (a, b) = (&doc.symbols[0], &back.symbols[0]);
            assert_eq!(b.kind, SymbolKind::Bitmap);
            assert!(a.retouch.same(&b.retouch));
            assert_eq!(b.layers.len(), 3);
            for (la, lb) in a.layers.iter().zip(&b.layers) {
                assert_eq!((&la.name, la.elements(0).len()), (&lb.name, lb.elements(0).len()));
                assert!(la.elements(0).iter().zip(lb.elements(0)).all(|(x, y)| x.kind == y.kind));
            }
            assert!(back.render(0) == doc.render(0));
        }
    }

    #[test]
    fn what_was_painted_comes_back_in_a_symbol_of_another_type() {
        for kind in [SymbolKind::Graphic, SymbolKind::Animation, SymbolKind::Button] {
            let mut doc = doc();
            std::sync::Arc::make_mut(&mut doc.symbols)[0].set_kind(kind);
            let back = read_back(&read_back(&doc, None), None);
            let (a, b) = (&doc.symbols[0], &back.symbols[0]);
            assert_eq!((b.kind, b.frames, b.layers.len()), (kind, a.frames, 3));
            assert!(a.retouch.same(&b.retouch));
            for f in 0..a.frames {
                for (la, lb) in a.layers.iter().zip(&b.layers) {
                    assert_eq!(la.elements(f).len(), lb.elements(f).len());
                    assert!(la.elements(f).iter().zip(lb.elements(f)).all(|(x, y)| x.kind == y.kind));
                }
            }
            assert!(back.render(0) == doc.render(0), "{kind:?}");
            // To Fireworks the masks and the Painting layer, in a symbol of its type.
            let theirs = read_back(&doc, Some(&forget));
            let s = &theirs.symbols[0];
            assert_eq!((s.kind, s.layers.len(), s.retouch.is_empty()), (kind, 4, true));
            assert!(matches!(s.layers[0].elements(0)[0].kind, ElementKind::Masked { .. }));
            assert!(s.layers[0].cells[1..].iter().all(Vec::is_empty), "a Button's other states are empty");
        }
    }

    fn assert_same_symbol(a: &Symbol, b: &Symbol, what: &str) {
        assert_eq!((a.kind, a.frames, a.layers.len()), (b.kind, b.frames, b.layers.len()), "{what}");
        assert!(a.retouch.same(&b.retouch), "{what}: what was painted and erased");
        for (la, lb) in a.layers.iter().zip(&b.layers) {
            for f in 0..a.frames {
                assert_eq!(la.elements(f).len(), lb.elements(f).len(), "{what}");
                assert!(la.elements(f).iter().zip(lb.elements(f)).all(|(x, y)| x.kind == y.kind), "{what}: no masks");
            }
        }
    }

    #[test]
    fn it_comes_back_from_a_file_fireworks_saved() {
        for kind in [SymbolKind::Bitmap, SymbolKind::Graphic, SymbolKind::Animation, SymbolKind::Button] {
            for (paint, erased) in [(true, true), (true, false), (false, true), (false, false)] {
                let mut doc = doc();
                let s = &mut std::sync::Arc::make_mut(&mut doc.symbols)[0];
                s.retouch.paint.take_if(|_| !paint);
                s.retouch.erased.take_if(|_| !erased);
                s.set_kind(kind);
                let what = format!("{kind:?}, painted {paint}, erased {erased}");
                let back = read_back(&doc, Some(&|_| {}));
                assert_same_symbol(&doc.symbols[0], &back.symbols[0], &what);
                assert!(back.render(0) == doc.render(0), "{what}");
                // Again, from what was read then.
                assert_same_symbol(&doc.symbols[0], &read_back(&back, Some(&|_| {})).symbols[0], &what);
            }
        }
    }

    #[test]
    fn it_comes_back_by_its_names_too() {
        // Files from before the note, in the language they were made in.
        let german = |n: &mut Node| {
            for (tag, name) in [("IMG", "OBN"), ("LAY", "LNM")] {
                each(n, tag, &|n| {
                    n.children.retain(|c| !c.is("EFL"));
                    let to = match n.str_of(name) {
                        Some("Painting") => "Gemaltes",
                        Some("Erased Area") => "Radierter Bereich",
                        _ => return,
                    };
                    n.children.iter_mut().filter(|c| c.is(name)).for_each(|c| *c = Node::string(name, to));
                });
            }
        };
        // (With nothing painted or erased the layer was empty.)
        let empty = |n: &mut Node| {
            german(n);
            each(n, "ELM", &|e| e.children.retain(|c| c.str_of("OBN") != Some("Radierter Bereich")));
        };
        for (paint, erased) in [(true, true), (true, false), (false, false)] {
            let mut doc = doc();
            let s = &mut std::sync::Arc::make_mut(&mut doc.symbols)[0];
            s.retouch.paint.take_if(|_| !paint);
            s.retouch.erased.take_if(|_| !erased);
            let back = if erased { read_back(&doc, Some(&german)) } else { read_back(&doc, Some(&empty)) };
            let (a, b) = (&doc.symbols[0], &back.symbols[0]);
            assert_eq!((b.kind, b.layers.len()), (SymbolKind::Bitmap, 3));
            assert!(b.retouch.paint_bitmap() == a.retouch.paint_bitmap() && b.retouch.erased_bitmap() == a.retouch.erased_bitmap());
            assert!(back.render(0) == doc.render(0));
        }
    }

    #[test]
    fn what_was_changed_in_fireworks_stays() {
        let doc = doc();
        let is = |n: &Node, name: &str| n.str_of("OBN") == Some(name);
        // The masks moved: they stay, and hide the art themselves.
        let moved = |n: &mut Node| each(n, "GRP", &|g| each(g, "IMG", &|i| {
            i.children.iter_mut().filter(|c| c.is("XLC")).for_each(|c| *c = Node::float("XLC", c.text.parse::<f64>().unwrap_or(0.0) + 3.0));
        }));
        let s = &read_back(&doc, Some(&moved)).symbols[0];
        assert_eq!((s.kind, s.layers.len(), s.retouch.erased.is_none(), s.retouch.paint.is_some()), (SymbolKind::Bitmap, 3, true, true));
        assert!(matches!(s.layers[0].elements(0)[0].kind, ElementKind::Masked { .. }));
        // Something put on the Painting layer: on a layer of its own.
        let added = |n: &mut Node| each(n, "ELM", &|e| {
            if let Some(mut c) = e.children.iter().find(|c| is(c, "Painting")).cloned() {
                c.children.retain(|c| !c.is("OBN"));
                e.children.insert(0, c);
            }
        });
        let s = &read_back(&doc, Some(&added)).symbols[0];
        assert_eq!((s.layers.len(), s.layers[2].name.as_str(), s.layers[2].elements(0).len()), (4, "From Painting Layer", 1));
        assert!(s.retouch.paint.as_ref().is_some_and(|p| p.name.as_deref() == Some("Painting")));
        // Its type, and the Painting deleted.
        let other = |n: &mut Node| {
            n.children.push(Node::int("MSY", 2));
            each(n, "ELM", &|e| e.children.retain(|c| !is(c, "Painting")));
        };
        let s = &read_back(&doc, Some(&other)).symbols[0];
        assert_eq!((s.kind, s.layers.len(), s.retouch.paint.is_none(), s.retouch.erased.is_some()), (SymbolKind::Animation, 3, true, true));
    }

    #[test]
    fn its_nine_slice_guides_come_back_too() {
        for m in [Affine { a: 1.6, d: 0.8, ..Affine::IDENTITY }, Affine { a: 1.4, c: 0.6, d: 1.2, ..Affine::IDENTITY }] {
            let mut doc = doc();
            std::sync::Arc::make_mut(&mut doc.symbols)[0].nine = Some((-12.0, 14.0, -8.0, 9.0));
            // What is painted reaches past the art: that isn't what is sliced.
            assert_eq!(doc.symbols[0].content_bounds(), Some((-20.0, -15.0, 45.0, 40.0)));
            if let ElementKind::Instance { matrix, bounds, .. } = &mut doc.layers[0].cells[0][0].kind {
                *matrix = Affine::translate(40.0, 30.0).then(&m);
                *bounds = Some(matrix.map_rect(-20.0, -15.0, 45.0, 40.0));
            }
            // Without these Fireworks CS6 puts bitmaps in its corners and edges elsewhere. (It hangs on a
            // slanted instance of a symbol with guides, so that has none in the file.)
            let (root, _) = crate::write::fireworks_tree(&doc);
            let at = |path: &[&str], tag: &str| path.iter().try_fold(&root, |n, t| n.child(t)).and_then(|n| n.float_of(tag));
            if m.c == 0.0 {
                let size = ["LFT", "TOP", "RIT", "BOT"].map(|t| at(&["MSL", "MST", "NGS", "NGM"], t));
                assert_eq!(size, [Some(-20.0), Some(-15.0), Some(25.0), Some(25.0)], "the art's");
                let half = (f64::from(doc.width) / 2.0, f64::from(doc.height) / 2.0);
                let view = ["LFT", "TOP", "RIT", "BOT"].map(|t| at(&["MSL", "MST", "NGS", "NGV"], t));
                assert_eq!(view, [Some(-half.0), Some(-half.1), Some(half.0), Some(half.1)]);
                let placed = ["M00", "M01", "M11", "M20", "M21"]
                    .map(|t| at(&["LYL", "LAY", "CLL", "CEL", "ELM", "ALS", "ATM"], t));
                assert_eq!(placed, [Some(1.0), Some(0.0), Some(1.0), Some(40.0), Some(30.0)]);
            }
            let back = read_back(&read_back(&doc, None), None);
            let (a, b) = (&doc.symbols[0], &back.symbols[0]);
            assert_eq!((b.kind, b.nine), (SymbolKind::Bitmap, a.nine));
            assert!(a.retouch.same(&b.retouch));
            assert_eq!(doc.layers[0].cells[0][0].bounds(), back.layers[0].cells[0][0].bounds());
            assert!(back.render(0) == doc.render(0), "{m:?}");
        }
    }

    #[test]
    fn to_fireworks_it_is_a_graphic_symbol_that_looks_the_same() {
        let doc = doc();
        let back = read_back(&doc, Some(&forget));
        let s = &back.symbols[0];
        assert_eq!((s.kind, s.layers.len(), s.retouch.is_empty()), (SymbolKind::Graphic, 4, true));
        assert!(matches!(s.layers[0].elements(0)[0].kind, ElementKind::Masked { .. }));
        // Fireworks MX would mask a lone bitmap twice, but not a group.
        let (root, _) = crate::write::fireworks_tree(&doc);
        let path = ["MSL", "MST", "LYL", "LAY", "CLL", "CEL", "ELM", "GRP", "ELM", "GRP", "ELM"];
        assert_eq!(path.iter().try_fold(&root, |n, t| n.child(t)).map(|n| n.children.len()), Some(1));
        let (a, b) = (doc.render(0), back.render(0));
        // (Where the two layers overlap and are half erased, each is masked for itself.)
        for (p, q) in a.pixels().iter().zip(b.pixels()) {
            assert!(p.a.abs_diff(q.a) <= 1 && p.r.abs_diff(q.r) <= 2 && p.b.abs_diff(q.b) <= 2, "{p:?} {q:?}");
        }
    }
}
