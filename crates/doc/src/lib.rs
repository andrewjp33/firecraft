//! The FireCraft document model, shaped after Fireworks MX:
//!
//! * a **document** has a canvas (size, resolution, colour) and an ordered list of **layers**
//!   (index 0 is the bottom layer, drawn first);
//! * each layer holds one **cell** per **frame** (animation state), and a cell holds the
//!   layer's **elements** in that frame. A layer can be shared across frames, in which case
//!   every frame shows cell 0;
//! * elements are bitmaps, vector paths, text, groups, or anything else (kept as raw
//!   Fireworks tree data so it survives a save even before FireCraft understands it).
//!
//! The model is plain data. Editing goes through `firecraft-engine`; file formats live in
//! `firecraft-io`.

pub mod brush_presets;
pub mod element;
pub mod stroke_fw;
pub mod texture;

mod cache;
pub mod auto_shape;
mod fingerprint;
mod identity;
mod pages;
pub mod retouch;
mod retouch_file;
pub mod route;
pub mod sheet;
mod sublayers;
mod thumbnail;
pub mod effects;
pub mod params;
pub mod export;
pub mod names;
mod text_draw;
pub mod pathops;
mod nine_classic;
pub use text_draw::set_text_drawer;
pub use export::{ExportFormat, ExportSettings, PaletteEntry, PaletteKind, PaletteSort, Transparency};
pub use cache::{Dirty, RenderCache, element_key, kept_hit, known_draw_ms, perspective_hit, picture, render_kept_onto};
pub use identity::{ObjectId, settle_ids};
pub use pages::{Page, PageContent, Pages, SharedLayer};
pub use retouch::Retouch;
pub use sublayers::{Branch, Item, Place, Sublayer, Sublayers, new_sublayer_id, settle_sublayers};
pub use thumbnail::thumbnail;
pub use effects::{EffectEntry, EffectParam};
pub use element::{Placing, shift_placing, 
    Animation, Attributes, BezierPoint, Bitmap, Contour, Element, ElementKind, Fill, MaskFlags, MaskMode, Path, PolyLine, PolyPoint, RectShape,
    StoredPolyline, Stroke, Text, TextPath, TextRun, Texture, mask_cache, mask_strength, remap_tiles, tile_refs,
};
use firecraft_fwpng::Node;
use firecraft_raster::{ColorMath, Rgba, RgbaImage};

/// Canvas colour: Fireworks offers white, transparent or a custom colour.
pub type CanvasColor = Option<Rgba>;

/// What a symbol is for (Fireworks MX's Symbol Properties: `MSYi`, absent for Graphic).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SymbolKind {
    #[default]
    Graphic,
    /// `MSYi` 1: four frames (Up, Over, Down, Over While Down).
    Button,
    /// `MSYi` 2.
    Animation,
    /// FireCraft's own: a graphic the bitmap tools work on right on the canvas (see
    /// [`retouch`]). To Fireworks it is a Graphic.
    Bitmap,
}

impl SymbolKind {
    pub fn label(self) -> &'static str {
        match self {
            SymbolKind::Graphic => "Graphic",
            SymbolKind::Button => "Button",
            SymbolKind::Animation => "Animation",
            SymbolKind::Bitmap => "Bitmap",
        }
    }
}

/// A symbol definition (Modify > Symbol): a small document of its own that instances show.
/// Its content is in symbol space, centred on the origin when Fireworks creates it.
#[derive(Clone, Debug, PartialEq)]
pub struct Symbol {
    pub id: u32,
    pub name: String,
    pub kind: SymbolKind,
    pub layers: Vec<Layer>,
    /// Animated symbols have several frames; an instance shows frame (document frame mod count).
    pub frames: usize,
    /// 9-slice scaling guides (Fireworks CS, `NGSv`): left x, right x, top y, bottom y in
    /// symbol space. Scaled instances keep the corners' size, stretch the edges one way and the
    /// middle both ways.
    pub nine: Option<(f64, f64, f64, f64)>,
    /// What was painted and erased while it was a Bitmap symbol. It stays, and shows, when the type
    /// is changed.
    pub retouch: Retouch,
    /// Original Fireworks node (`MSTv`), for properties FireCraft does not model yet.
    pub raw: Option<Node>,
}

impl Symbol {
    /// Whether it has a Painting layer: a Bitmap symbol, or one painted or erased on while it was.
    /// (Only a Bitmap symbol is painted on on the canvas.)
    pub fn has_painting(&self) -> bool {
        self.kind == SymbolKind::Bitmap || !self.retouch.is_empty()
    }

    /// Whether its instances show it as one picture at its own resolution: a Bitmap symbol. Any other is
    /// drawn object by object, also one that was painted on, so its text and paths are sharp at any size.
    pub fn is_one_picture(&self) -> bool {
        self.kind == SymbolKind::Bitmap
    }

    /// Make it a symbol of type `kind`, everything in it staying. A Button has four states (Up, Over,
    /// Down, Over While Down): the ones it lacks start empty, as in Fireworks MX. When it stops being
    /// one, empty states at the end go, or its instances would vanish in some of the document's frames.
    pub fn set_kind(&mut self, kind: SymbolKind) {
        let frames = if kind == SymbolKind::Button {
            self.frames.max(4)
        } else if self.kind == SymbolKind::Button {
            let empty = |f: usize| self.layers.iter().all(|l| l.shared || l.cells.get(f).is_some_and(Vec::is_empty));
            (1..self.frames).rev().find(|f| !empty(*f)).map_or(1, |f| f + 1)
        } else {
            self.frames
        };
        self.kind = kind;
        if frames != self.frames {
            self.frames = frames;
            self.layers.iter_mut().for_each(|l| l.set_frames(frames));
        }
    }

    /// The symbol's content bounds in frame 1, in symbol space (what an instance's cached
    /// bounds are mapped from). With 9-slice guides, what is painted on a Bitmap symbol doesn't
    /// count, unless there is nothing else: painting past the edge would move the slices.
    pub fn content_bounds(&self) -> Option<(f64, f64, f64, f64)> {
        let mut bs: Vec<(f64, f64, f64, f64)> = self
            .layers
            .iter()
            .filter(|l| !l.web)
            .flat_map(|l| l.elements(0).iter().filter_map(Element::shown_bounds))
            .collect();
        if self.nine.is_none() || bs.is_empty() {
            bs.extend(self.retouch.paint.as_ref().filter(|p| p.visible).and_then(Element::bounds));
        }
        let x0 = bs.iter().map(|b| b.0).fold(f64::MAX, f64::min);
        let y0 = bs.iter().map(|b| b.1).fold(f64::MAX, f64::min);
        let x1 = bs.iter().map(|b| b.0 + b.2).fold(f64::MIN, f64::max);
        let y1 = bs.iter().map(|b| b.1 + b.3).fold(f64::MIN, f64::max);
        (!bs.is_empty()).then_some((x0, y0, x1 - x0, y1 - y0))
    }

    /// The symbol's size to Fireworks CS's 9-slice scaling (`NGMv`): its [content's](Self::content_bounds)
    /// without text, unless there is nothing else.
    pub fn sliced_bounds(&self) -> Option<(f64, f64, f64, f64)> {
        fn add(e: &Element, out: &mut Option<(f64, f64, f64, f64)>) {
            match &e.kind {
                ElementKind::Text(_) => {}
                ElementKind::Group(children) => children.iter().for_each(|c| add(c, out)),
                _ => {
                    if let Some((x, y, w, h)) = e.shown_bounds() {
                        let (x0, y0, x1, y1) = out.unwrap_or((x, y, x + w, y + h));
                        *out = Some((x0.min(x), y0.min(y), x1.max(x + w), y1.max(y + h)));
                    }
                }
            }
        }
        let mut all = None;
        for l in self.layers.iter().filter(|l| !l.web) {
            l.elements(0).iter().for_each(|e| add(e, &mut all));
        }
        all.map(|(x0, y0, x1, y1)| (x0, y0, x1 - x0, y1 - y0)).or_else(|| self.content_bounds())
    }
}

/// Give instances nested inside symbols their bounds (each symbol's content mapped through the
/// instance's matrix), innermost symbols first: a symbol made only of other symbols' instances
/// then has content bounds too (its instances get a selection outline and transform handles).
pub fn refresh_nested_instance_bounds(symbols: &mut [Symbol]) {
    fn walk(
        els: &mut [Element],
        info: &std::collections::HashMap<u32, Option<(f64, f64, f64, f64)>>,
    ) -> bool {
        let mut changed = false;
        for e in els {
            match &mut e.kind {
                ElementKind::Instance {
                    symbol,
                    matrix,
                    bounds,
                    ..
                } => {
                    let b = info
                        .get(symbol)
                        .copied()
                        .flatten()
                        .map(|(x, y, w, h)| matrix.map_rect(x, y, w, h));
                    if b.is_some() && *bounds != b {
                        *bounds = b;
                        changed = true;
                    }
                }
                ElementKind::Group(children) => changed |= walk(children, info),
                ElementKind::Masked { content, mask, .. } => {
                    changed |= walk(content, info);
                    changed |= walk(std::slice::from_mut(mask.as_mut()), info);
                }
                _ => {}
            }
        }
        changed
    }
    for _ in 0..MAX_SYMBOL_DEPTH {
        let info: std::collections::HashMap<u32, Option<(f64, f64, f64, f64)>> =
            symbols.iter().map(|s| (s.id, s.content_bounds())).collect();
        let mut changed = false;
        for s in symbols.iter_mut() {
            for l in &mut s.layers {
                for cell in &mut l.cells {
                    changed |= walk(cell, &info);
                }
            }
        }
        if !changed {
            break;
        }
    }
}

/// Symbols may contain instances of other symbols; deeper nesting is ignored (cycle guard).
pub const MAX_SYMBOL_DEPTH: u32 = 16;

/// What rendering needs besides the element itself.
#[derive(Clone, Copy, Debug)]
pub struct RenderCtx<'a> {
    pub symbols: &'a [Symbol],
    pub frame: usize,
    pub depth: u32,
    pub math: ColorMath,
    /// Draw perspective symbol instances the way Fireworks MX does (see [`Document`]).
    pub mx_perspective: bool,
    /// The symbols being drawn around this point, outermost first (`depth` of them): a symbol
    /// that contains itself, directly or through others, is drawn once, not recursively.
    pub chain: [u32; MAX_SYMBOL_DEPTH as usize],
    /// Inside a perspective instance mapped the Fireworks MX way, fill textures are anchored to
    /// the canvas rather than to each path: Fireworks MX draws every tile of mechscene2's floor with
    /// one stripe phase, the same one wherever the tiles are or in what order.
    pub canvas_textures: bool,
    /// How symbol instances resample their bitmaps (see [`Document::interpolation`]).
    pub interpolation: firecraft_raster::transform::Resample,
}

impl RenderCtx<'_> {
    pub const EMPTY: RenderCtx<'static> = RenderCtx {
        symbols: &[],
        frame: 0,
        depth: 0,
        mx_perspective: false,
        math: ColorMath::Classic,
        chain: [0; MAX_SYMBOL_DEPTH as usize],
        canvas_textures: false,
        interpolation: firecraft_raster::transform::Resample::Bicubic,
    };

    /// Inside `el` (an instance: its symbol joins the chain).
    pub fn deeper(&self, el: &Element) -> Self {
        let mut c = *self;
        if let (ElementKind::Instance { symbol, .. }, Some(slot)) =
            (&el.kind, c.chain.get_mut(self.depth as usize))
        {
            *slot = *symbol;
        }
        // An instance's own Interpolation holds inside it, for nested instances without one.
        if let ElementKind::Instance { interpolation: Some(m), .. } = &el.kind {
            c.interpolation = *m;
        }
        c.depth = self.depth + 1;
        c
    }

    /// Whether symbol `id` is already being drawn further out.
    pub fn inside_symbol(&self, id: u32) -> bool {
        let n = (self.depth as usize).min(self.chain.len());
        self.chain.get(..n).is_some_and(|c| c.contains(&id))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub name: String,
    /// Delay in 1/100 s (Fireworks' Frames panel unit).
    pub delay: u32,
    /// Include when exporting (the frame's "export" checkbox).
    pub export: bool,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            name: names::local_numbered("Frame {n}", 1),
            delay: 7,
            export: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    /// Per-frame visibility (Fireworks keeps one flag per frame); empty = visible in all frames.
    pub frame_visible: Vec<bool>,
    pub locked: bool,
    /// Expanded in the Layers panel.
    pub disclosed: bool,
    /// Same contents in every frame ("Share Across Frames").
    pub shared: bool,
    /// The Web Layer holds slices and hotspots; Fireworks keeps exactly one, on top.
    pub web: bool,
    /// One entry per frame (or a single entry when `shared`).
    pub cells: Vec<Vec<Element>>,
    /// Original Fireworks node, for properties FireCraft does not model yet.
    pub raw: Option<Node>,
    /// The layer's sublayers, whose objects are among `cells` (see `sublayers.rs`).
    pub sublayers: Option<Sublayers>,
}

impl Layer {
    /// The layer's id if it is shared between pages (kept in its node, `UIDs`).
    pub fn page_share(&self) -> Option<&str> {
        self.raw.as_ref()?.str_of("UID")
    }

    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            visible: true,
            frame_visible: Vec::new(),
            locked: false,
            disclosed: true,
            shared: false,
            web: false,
            cells: vec![Vec::new()],
            raw: None,
            sublayers: None,
        }
    }

    pub fn web_layer() -> Self {
        Self {
            web: true,
            shared: true,
            ..Self::new("Web Layer")
        }
    }

    /// Whether `e` belongs on a Web Layer: slices and hotspots (read as [`ElementKind::Other`]).
    /// Anything else on one makes Fireworks MX refuse the file.
    pub fn is_web_object(e: &Element) -> bool {
        matches!(e.kind, ElementKind::Other { .. })
    }

    /// Give it `n` frames: new ones start empty, ones too many go.
    pub fn set_frames(&mut self, n: usize) {
        if !self.frame_visible.is_empty() {
            self.frame_visible.resize(n, true);
        }
        if !self.shared {
            self.cells.resize_with(n.max(1), Vec::new);
        }
    }

    /// Shown in `frame`.
    pub fn visible_in(&self, frame: usize) -> bool {
        self.visible && self.frame_visible.get(frame).copied().unwrap_or(true)
    }

    /// Elements shown in `frame` (bottom to top).
    pub fn elements(&self, frame: usize) -> &[Element] {
        let i = if self.shared { 0 } else { frame };
        self.cells
            .get(i)
            .or_else(|| self.cells.first())
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// What the layer draws in `frame`, bottom to top, each with the frame its symbol content
    /// uses: the frame's own objects, and the animation symbols still playing from earlier
    /// frames' cells (Fireworks MX: an instance with animation settings sits in one frame's cell
    /// and plays across the following frames, see [`element::Animation`]). In a shared layer an
    /// animation starts in the first frame.
    /// Only instances of animation symbols play (Fireworks MX: Remove Animation makes the
    /// symbol a graphic symbol and its instances stop, though they keep their settings).
    pub fn shown<'a>(&'a self, frame: usize, symbols: &[Symbol]) -> Vec<(usize, std::borrow::Cow<'a, Element>)> {
        use std::borrow::Cow;
        let playing = |el: &Element| match &el.kind {
            ElementKind::Instance { anim, symbol, .. }
                if anim.plays()
                    && symbols.iter().any(|s| s.id == *symbol && s.kind == SymbolKind::Animation) =>
            {
                Some(anim.frames as usize)
            }
            _ => None,
        };
        let mut out = Vec::new();
        if !self.shared {
            // Animations started earlier, under this frame's own objects. Fireworks MX stacks
            // them upside down: in Animations.png the frame's bottom object (a cup) is drawn on
            // top in the following frames and the top ones (countdowns) under the rest.
            for (start, cell) in self.cells.iter().enumerate().take(frame) {
                for el in cell.iter().rev() {
                    if let Some(n) = playing(el)
                        && frame - start < n
                    {
                        out.push((frame - start, Cow::Owned(el.animation_step(frame - start))));
                    }
                }
            }
        }
        let own_start = if self.shared { 0 } else { frame };
        for el in self.elements(frame) {
            match playing(el) {
                Some(n) => {
                    let k = frame - own_start;
                    if k < n {
                        out.push((k, Cow::Owned(el.animation_step(k))));
                    }
                }
                None => out.push((frame, Cow::Borrowed(el))),
            }
        }
        out
    }

    pub fn elements_mut(&mut self, frame: usize) -> Option<&mut Vec<Element>> {
        let i = if self.shared { 0 } else { frame };
        if self.cells.len() <= i {
            self.cells.resize_with(i + 1, Vec::new);
        }
        self.cells.get_mut(i)
    }
}

/// Fireworks MX's rule for the Web Layer: it is the top layer and holds only web objects
/// (measured 2026-12-10 with tools/fwmx-oracle: Fireworks shows the Web Layer on top wherever the
/// file stores it, and Fireworks CS6 stores it first; Fireworks MX refuses a file with an
/// ordinary object on it, error -2147216341). The Web Layer goes to the top; ordinary objects on
/// it (an older FireCraft let them be dropped there) move to a normal layer of their own where it
/// was, so the stacking that shows stays the same.
pub fn normalize_web_layer(layers: &mut Vec<Layer>) {
    let Some(w) = layers.iter().position(|l| l.web) else {
        return;
    };
    let mut web = layers.remove(w);
    if web.cells.iter().flatten().any(|e| !Layer::is_web_object(e)) {
        let mut moved = Layer {
            web: false,
            raw: None,
            ..Layer::new(names::local_name("From Web Layer"))
        };
        moved.shared = web.shared;
        moved.visible = web.visible;
        moved.locked = web.locked;
        moved.frame_visible = web.frame_visible.clone();
        moved.cells = web
            .cells
            .iter_mut()
            .map(|cell| {
                let (keep, out): (Vec<Element>, Vec<Element>) = std::mem::take(cell).into_iter().partition(Layer::is_web_object);
                *cell = keep;
                out
            })
            .collect();
        layers.insert(w, moved);
    }
    layers.push(web);
}

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub width: u32,
    pub height: u32,
    /// Pixels per inch (Fireworks stores the value in the unit chosen by `resolution_cm`).
    pub resolution: f64,
    /// Resolution was entered as pixels/cm.
    pub resolution_cm: bool,
    pub canvas: CanvasColor,
    /// Bottom to top.
    pub layers: Vec<Layer>,
    pub frames: Vec<Frame>,
    pub current_layer: usize,
    /// The current sublayer of the current layer (new objects go there); stale ids are ignored.
    pub current_sublayer: Option<u32>,
    pub current_frame: usize,
    /// The whole original Fireworks tree (preset lists, grid, guides, export settings...).
    /// Used as the template when saving so unmodelled data is preserved.
    pub raw: Option<Node>,
    pub raw_secondary: Option<Node>,
    /// The document's pages, if it has more than one or saving needs them (shared: undo snapshots
    /// don't copy them). The fields here are those of the page shown.
    pub pages: Option<std::sync::Arc<Pages>>,
    /// Pixel tiles of the original file, by id. Raw nodes kept above (presets, textures, text
    /// caches, `mkBS`) reference them, so they are written back with the document.
    pub raw_tiles: std::sync::Arc<std::collections::HashMap<u32, firecraft_fwpng::Tile>>,
    /// Perspective symbol instances: `false` warps the symbol's pixels (true perspective), `true`
    /// maps its paths and fill handles instead, as Fireworks MX draws them. Per document, like
    /// `color_math`: files from Fireworks open with `true` (docs/behavior/symbols.md).
    pub mx_perspective: bool,
    /// How text is saved: `false` as Fireworks CS writes it (CS's block, so CS doesn't ask to
    /// update it as legacy text, and fonts named so CS draws their exact style), `true` exactly as
    /// Fireworks MX writes it (no missing fonts there; CS asks to update it). Per document, like
    /// `mx_perspective`: files from Fireworks MX open with `true` (docs/behavior/text.md).
    pub mx_text: bool,
    /// The symbol library (shared: undo snapshots don't copy it).
    pub symbols: std::sync::Arc<Vec<Symbol>>,
    /// Absolute path or display name; `None` for "Untitled".
    pub path: Option<String>,
    /// Fireworks-exact or double-precision colour formulas (a FireCraft extension, saved in a
    /// node Fireworks MX ignores).
    pub color_math: ColorMath,
    /// How File > Export writes the document (the Optimize panel).
    pub export: ExportSettings,
    /// How symbol instances resample their bitmaps: Preferences > Interpolation, as Fireworks MX
    /// draws them with its preference at the time. Not saved: Fireworks keeps no record of it in
    /// the file (docs/behavior/symbols.md), so the app sets it from its preference.
    pub interpolation: firecraft_raster::transform::Resample,
}

impl Document {
    /// A new document like File > New: a "Layer 1" plus the Web Layer.
    pub fn new(width: u32, height: u32, resolution: f64, canvas: CanvasColor) -> Self {
        Self {
            mx_perspective: false,
            mx_text: false,
            width,
            height,
            resolution,
            resolution_cm: false,
            canvas,
            layers: vec![Layer::new(names::local_numbered("Layer {n}", 1)), Layer::web_layer()],
            frames: vec![Frame::default()],
            current_layer: 0,
            current_sublayer: None,
            current_frame: 0,
            raw: None,
            raw_secondary: None,
            pages: None,
            raw_tiles: Default::default(),
            symbols: Default::default(),
            path: None,
            color_math: ColorMath::Classic,
            export: ExportSettings::default(),
            interpolation: firecraft_raster::transform::Resample::Bicubic,
        }
    }

    /// A document holding a single bitmap (opening a flat image, as Fireworks does).
    pub fn from_image(img: RgbaImage, name: Option<String>) -> Self {
        let mut doc = Self::new(img.width(), img.height(), 72.0, None);
        if let Some(layer) = doc.layers.first_mut() {
            layer.name = "Background".into();
        }
        if let Some(cell) = doc.layers.first_mut().and_then(|l| l.elements_mut(0)) {
            cell.push(Element::new(ElementKind::Bitmap(Bitmap {
                x: 0,
                y: 0,
                image: img,
            })));
        }
        doc.path = name;
        doc
    }

    pub fn title(&self) -> String {
        match &self.path {
            Some(p) => p.rsplit(['/', '\\']).next().unwrap_or(p).to_owned(),
            None => names::local_name("Untitled-1.png"),
        }
    }

    /// Flatten the given frame to an image (canvas colour underneath).
    pub fn render(&self, frame: usize) -> RgbaImage {
        self.render_by(frame, |el, out, ctx| el.render_onto(out, 0, 0, ctx))
    }

    /// [`render`](Self::render) using the objects' pixels the canvas has drawn, where it has them:
    /// for a tool that needs the picture as a press begins (an object with a big blur can take a
    /// second to draw again).
    pub fn render_shown(&self, frame: usize) -> RgbaImage {
        self.render_by(frame, |el, out, ctx| cache::render_kept_onto(el, out, 0, 0, ctx))
    }

    fn render_by(&self, frame: usize, draw: impl Fn(&Element, &mut RgbaImage, &RenderCtx)) -> RgbaImage {
        let mut out = RgbaImage::new(self.width, self.height, self.canvas.unwrap_or(Rgba::TRANSPARENT));
        let ctx = RenderCtx {
            mx_perspective: self.mx_perspective,
            symbols: &self.symbols,
            frame,
            depth: 0,
            math: self.color_math,
            interpolation: self.interpolation,
            chain: [0; crate::MAX_SYMBOL_DEPTH as usize],
            canvas_textures: false,
        };
        for layer in self.layers.iter().filter(|l| l.visible_in(frame)) {
            for (f, el) in layer.shown(frame, &self.symbols) {
                draw(&el, &mut out, &RenderCtx { frame: f, ..ctx });
            }
        }
        out
    }
}

#[cfg(test)]
mod animation_tests {
    use super::*;
    use firecraft_raster::transform::Affine;

    fn anim(frames: u32) -> Animation {
        Animation {
            frames,
            ..Animation::default()
        }
    }

    #[test]
    fn steps_match_fireworks_mx() {
        // Measured on a 20x20 square at 60,60 (centre 70,70) over 5 frames.
        let c = (70.0, 70.0);
        let moved = Animation { dx: 40.0, dy: 20.0, ..anim(5) };
        let (m, _) = moved.step(1, c);
        assert_eq!(m.apply(20.0, 20.0), (30.0, 25.0));
        let (m, _) = moved.step(4, c);
        assert_eq!(m.apply(20.0, 20.0), (60.0, 40.0));
        // Scale to 200% about the centre: 25, 30, 35, 40 px.
        let scaled = Animation { scale: 200.0, ..anim(5) };
        let sizes: Vec<f64> = (0..5)
            .map(|k| {
                let (m, _) = scaled.step(k, c);
                m.map_rect(60.0, 60.0, 20.0, 20.0).2
            })
            .collect();
        assert_eq!(sizes, vec![20.0, 25.0, 30.0, 35.0, 40.0]);
        // Opacity 100 -> 20% and 50 -> 100% (start stored as 501).
        let fade = Animation { end_opacity: 200, ..anim(5) };
        let alphas: Vec<u8> = (0..5).map(|k| fade.step(k, c).1).collect();
        assert_eq!(alphas, vec![255, 204, 153, 102, 51]);
        let rise = Animation { start_opacity: 501, ..anim(5) };
        let alphas: Vec<u8> = (0..5).map(|k| rise.step(k, c).1).collect();
        assert_eq!(alphas, vec![128, 160, 192, 223, 255]);
        // Positive rotation is clockwise: a point right of the centre goes down.
        let turn = Animation { rotation: 90.0, ..anim(5) };
        let (m, _) = turn.step(4, (65.0, 70.0));
        let (x, y) = m.apply(77.0, 70.0);
        assert!((x - 65.0).abs() < 1e-9 && (y - 82.0).abs() < 1e-9, "({x}, {y})");
        // Movement in whole pixels (mechscene2: 23.125 px over 9 steps).
        let hatch = Animation { dy: 23.125, ..anim(10) };
        assert_eq!(hatch.step(1, c).0.apply(0.0, 0.0), (0.0, 3.0));
    }

    fn instance(symbol: u32, frames: u32) -> Element {
        Element::new(ElementKind::Instance {
            symbol,
            name: String::new(),
            matrix: Affine::IDENTITY,
            bounds: Some((0.0, 0.0, 10.0, 10.0)),
            anim: anim(frames),
            interpolation: None,
            placing: Default::default(),
        })
    }

    /// Symbols 1-3 are animation symbols, 9 a graphic one.
    fn symbols() -> Vec<Symbol> {
        [(1, SymbolKind::Animation), (2, SymbolKind::Animation), (3, SymbolKind::Animation), (9, SymbolKind::Graphic)]
            .into_iter()
            .map(|(id, kind)| Symbol {
                id,
                name: String::new(),
                kind,
                layers: Vec::new(),
                frames: 1,
                nine: None,
                retouch: Default::default(),
                raw: None,
            })
            .collect()
    }

    fn ids(l: &Layer, frame: usize) -> Vec<(usize, u32)> {
        l.shown(frame, &symbols())
            .iter()
            .map(|(k, e)| match &e.kind {
                ElementKind::Instance { symbol, .. } => (*k, *symbol),
                _ => (*k, 0),
            })
            .collect()
    }

    #[test]
    fn animations_play_from_their_cell_and_stack_upside_down_later() {
        let mut l = Layer::new("L");
        l.cells = vec![vec![instance(1, 3), instance(2, 2), instance(3, 1)], vec![], vec![], vec![]];
        // Own frame: as stacked, step 0 (the static instance keeps the document frame).
        assert_eq!(ids(&l, 0), vec![(0, 1), (0, 2), (0, 3)]);
        // Later frames: still-playing ones only, upside down (Fireworks MX).
        assert_eq!(ids(&l, 1), vec![(1, 2), (1, 1)]);
        assert_eq!(ids(&l, 2), vec![(2, 1)]);
        assert!(ids(&l, 3).is_empty());
    }

    #[test]
    fn a_shared_layer_shows_static_objects_in_every_frame() {
        let mut l = Layer::new("L");
        l.shared = true;
        l.cells = vec![vec![instance(1, 1), instance(2, 2)]];
        assert_eq!(ids(&l, 0), vec![(0, 1), (0, 2)]);
        assert_eq!(ids(&l, 1), vec![(1, 1), (1, 2)]);
        assert_eq!(ids(&l, 5), vec![(5, 1)], "the animation ended after two frames");
    }

    #[test]
    fn only_animation_symbols_play() {
        // Remove Animation turns the symbol into a graphic one; its instance keeps ANNi but stays
        // in its own frame (Fireworks MX).
        let mut l = Layer::new("L");
        l.cells = vec![vec![instance(9, 3)], vec![], vec![]];
        assert_eq!(ids(&l, 0), vec![(0, 9)]);
        assert!(ids(&l, 1).is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A perspective (Distort) leaves a stroke's width as it was, as in Fireworks MX; a scale
    /// scales it, but not past the largest stroke.
    #[test]
    fn distort_keeps_stroke_widths() {
        use firecraft_raster::transform::Affine;
        let line = Contour { points: vec![BezierPoint::corner(100.0, 100.0), BezierPoint::corner(300.0, 200.0)], closed: false };
        let stroke = Stroke::from_preset(firecraft_raster::Rgba::new(0, 0, 0, 255), 1, 10.0);
        let path = Path { contours: vec![line], fill: None, stroke: Some(stroke), rect: None, pcl: None, texture_origin: None };
        let width = |el: &Element| if let ElementKind::Path(p) = &el.kind { p.stroke.as_ref().map(|s| s.diameter) } else { None };
        let mut el = Element::new(ElementKind::Path(path));
        let distort = Affine { g: 0.004, h: -0.003, ..Affine::IDENTITY };
        el.transform(&distort);
        assert_eq!(width(&el), Some(10.0));
        el.transform(&Affine { a: 500.0, d: 500.0, ..Affine::IDENTITY });
        assert_eq!(width(&el), Some(1000.0));
    }

    #[test]
    fn web_layer_goes_on_top_with_only_web_objects() {
        let bitmap = || {
            Element::new(ElementKind::Bitmap(Bitmap {
                x: 0,
                y: 0,
                image: RgbaImage::new(2, 2, firecraft_raster::Rgba::WHITE),
            }))
        };
        let slice = || {
            Element::new(ElementKind::Other {
                kind: "SLC".into(),
                cached: None,
            })
        };
        let mut web = Layer::web_layer();
        web.cells = vec![vec![bitmap(), slice()]];
        let mut layers = vec![Layer::new("one"), web, Layer::new("top")];
        normalize_web_layer(&mut layers);
        let names: Vec<&str> = layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["one", "From Web Layer", "top", "Web Layer"]);
        assert_eq!(layers[1].elements(0).len(), 1);
        assert!(!layers[1].web);
        assert_eq!(layers[3].elements(0).len(), 1);
        assert!(Layer::is_web_object(&layers[3].elements(0)[0]));
        // Already right: unchanged.
        let before = layers.clone();
        normalize_web_layer(&mut layers);
        assert_eq!(layers, before);
    }

    /// Symbols that contain each other (A holds 8 B's, B holds 8 A's) draw each symbol once
    /// per chain instead of recursing 8^16 times (pasting Symbol 3 into Symbol 2 froze the app).
    #[test]
    fn symbols_containing_each_other_render_quickly() {
        use firecraft_raster::transform::Affine;
        let sym = |id: u32, other: u32| {
            let mut l = Layer::new("Layer 1");
            if let Some(c) = l.elements_mut(0) {
                c.push(Element::new(ElementKind::Bitmap(Bitmap {
                    x: 0,
                    y: 0,
                    image: RgbaImage::new(4, 4, Rgba::BLACK),
                })));
                for k in 0..8 {
                    c.push(Element::new(ElementKind::Instance {
                        symbol: other,
                        name: String::new(),
                        matrix: Affine::translate(5.0 * k as f64, 5.0),
                        bounds: None,
                        anim: Animation::default(),
                        interpolation: None,
                        placing: Default::default(),
                    }));
                }
            }
            Symbol {
                id,
                name: format!("S{id}"),
                kind: SymbolKind::Graphic,
                layers: vec![l],
                frames: 1,
                nine: None,
                retouch: Default::default(),
                raw: None,
            }
        };
        let mut doc = Document::new(100, 100, 72.0, Some(Rgba::WHITE));
        let mut symbols = vec![sym(1, 2), sym(2, 1)];
        refresh_nested_instance_bounds(&mut symbols);
        doc.symbols = std::sync::Arc::new(symbols);
        if let Some(c) = doc.layers[0].elements_mut(0) {
            c.push(Element::new(ElementKind::Instance {
                symbol: 1,
                name: String::new(),
                matrix: Affine::translate(10.0, 10.0),
                bounds: None,
                anim: Animation::default(),
                interpolation: None,
                placing: Default::default(),
            }));
        }
        let t = std::time::Instant::now();
        let img = doc.render(0);
        let mut cache = RenderCache::default();
        let cached = doc.render_cached(0, &mut cache);
        assert!(t.elapsed().as_secs() < 10, "took {:?}", t.elapsed());
        // A's bitmap and the B's inside it are drawn.
        assert_eq!(img.get(11, 11).map(|p| p.r), Some(0));
        assert_eq!(img.get(16, 16).map(|p| p.r), Some(0));
        assert_eq!(img, cached);
    }

    /// Fill textures (FirePixel's formulas, checked against Fireworks MX with
    /// fill_texture_probe): opaque lightens toward white where the mask is 0, transparent takes
    /// coverage away there; mask 255 leaves the fill as it is.
    #[test]
    fn fill_texture_modes() {
        let tex = element::Texture::new("t", 2, 1, vec![0, 255]);
        let mut f = Fill {
            color: Rgba::new(200, 0, 0, 255),
            category: "fc_Solid".into(),
            anti_alias: true,
            feather: 0,
            pattern: None,
            dither: None,
            dither_transparent: false,
            gradient: None,
            texture: tex,
            texture_amount: 1000,
            texture_transparent: false,
        };
        let red = Rgba::new(200, 0, 0, 255);
        let mut img = RgbaImage::new(2, 1, red);
        element::apply_fill_texture(&mut img, &f, (0.0, 0.0), (0, 0));
        assert_eq!((img.get(0, 0), img.get(1, 0)), (Some(Rgba::WHITE), Some(red)));
        f.texture_transparent = true;
        let mut img = RgbaImage::new(2, 1, red);
        element::apply_fill_texture(&mut img, &f, (0.0, 0.0), (0, 0));
        assert_eq!((img.get(0, 0).map(|p| p.a), img.get(1, 0)), (Some(0), Some(red)));
    }

    #[test]
    fn symbols_of_symbols_get_bounds() {
        use firecraft_raster::transform::Affine;
        let sym = |id: u32, e: Element| {
            let mut l = Layer::new("Layer 1");
            if let Some(c) = l.elements_mut(0) {
                c.push(e);
            }
            Symbol {
                id,
                name: format!("S{id}"),
                kind: SymbolKind::Graphic,
                layers: vec![l],
                frames: 1,
                nine: None,
                retouch: Default::default(),
                raw: None,
            }
        };
        let inst = |symbol: u32, dx: f64| {
            Element::new(ElementKind::Instance {
                symbol,
                name: String::new(),
                matrix: Affine::translate(dx, 0.0),
                bounds: None,
                anim: Animation::default(),
                interpolation: None,
                placing: Default::default(),
            })
        };
        let bitmap = Element::new(ElementKind::Bitmap(Bitmap {
            x: 0,
            y: 0,
            image: RgbaImage::new(10, 20, Rgba::BLACK),
        }));
        // 3 holds an instance of 2, which holds an instance of 1 (read in that order).
        let mut symbols = vec![sym(3, inst(2, 100.0)), sym(2, inst(1, 5.0)), sym(1, bitmap)];
        assert_eq!(symbols[0].content_bounds(), None);
        refresh_nested_instance_bounds(&mut symbols);
        assert_eq!(symbols[1].content_bounds(), Some((5.0, 0.0, 10.0, 20.0)));
        assert_eq!(symbols[0].content_bounds(), Some((105.0, 0.0, 10.0, 20.0)));
    }

    /// An instance with an effect is drawn whole before the effect runs: the area holds the
    /// symbol's strokes, not just their outline (foo3.png: Brightness/Contrast on a symbol cut
    /// off its 72 px stroke).
    #[test]
    fn instance_effect_keeps_member_strokes() {
        use element::{BezierPoint, Contour, Path, Stroke};
        use firecraft_raster::transform::Affine;
        let line = Element::new(ElementKind::Path(Path {
            contours: vec![Contour {
                points: vec![BezierPoint::corner(0.0, 0.0), BezierPoint::corner(100.0, 0.0)],
                closed: false,
            }],
            stroke: Some(Stroke::from_preset(Rgba::BLACK, 0, 40.0)),
            ..Path::default()
        }));
        let mut layer = Layer::new("Layer 1");
        if let Some(c) = layer.elements_mut(0) {
            c.push(line);
        }
        let symbols = vec![Symbol {
            id: 1,
            name: "S1".into(),
            kind: SymbolKind::Graphic,
            layers: vec![layer],
            frames: 1,
            nine: None,
            retouch: Default::default(),
            raw: None,
        }];
        let mut inst = Element::new(ElementKind::Instance {
            symbol: 1,
            name: String::new(),
            matrix: Affine::translate(10.0, 50.0),
            bounds: None,
            anim: Animation::default(),
            interpolation: None,
            placing: Default::default(),
        });
        inst.effects.push(effects::EffectEntry::from_pairs(&[
            ("EffectMoaID", "{3439b08c-1921-11d3-9bde00e02910d580}"),
            ("brightness_amount", "20"),
            ("contrast_amount", "0"),
            ("EffectIsVisible", "true"),
        ]));
        assert!(inst.effects[0].active().is_some());
        let ctx = RenderCtx {
            symbols: &symbols,
            ..RenderCtx::EMPTY
        };
        let mut out = RgbaImage::new(200, 200, Rgba::TRANSPARENT);
        inst.render_onto(&mut out, 0, 0, &ctx);
        // The line runs along y = 50; its 40 px stroke reaches y = 30..70.
        let alpha = |x, y| out.get(x, y).map_or(0, |p| p.a);
        assert_eq!((alpha(60, 35), alpha(60, 65)), (255, 255));
    }

    /// A mask's effects reveal content too: the masked object's area holds the mask's glow,
    /// not just the mask bitmap (circles_hi_mask3.png: the glow was cut off at its edge).
    #[test]
    fn mask_glow_reveals_beyond_mask_bitmap() {
        use element::{MaskFlags, MaskMode};
        let bitmap = |x, y, size, color| {
            Element::new(ElementKind::Bitmap(Bitmap {
                x,
                y,
                image: RgbaImage::new(size, size, color),
            }))
        };
        let mut mask = bitmap(40, 40, 20, Rgba::WHITE);
        mask.effects.push(effects::EffectEntry::from_pairs(&[
            ("EffectMoaID", "{7fe61102-6ce2-11d1-8c76000502701850}"),
            ("BevelType", "4"),
            ("GlowWidth", "8"),
            ("MaskSoftness", "0"),
            ("GlowStartDistance", "0"),
            ("ShadowColor", "#ffffff"),
            ("EffectIsVisible", "true"),
        ]));
        assert!(mask.effects[0].active().is_some());
        let masked = Element::new(ElementKind::Masked {
            content: vec![bitmap(0, 0, 100, Rgba::BLACK)],
            mask: Box::new(mask),
            mode: MaskMode::Alpha,
            cache: None,
            cache_key: 0,
            flags: MaskFlags::default(),
        });
        let mut out = RgbaImage::new(100, 100, Rgba::TRANSPARENT);
        masked.render_onto(&mut out, 0, 0, &RenderCtx::EMPTY);
        // The mask covers 40..60; its 8 px glow reaches 32..68.
        let alpha = |x, y| out.get(x, y).map_or(0, |p| p.a);
        assert_eq!(alpha(50, 50), 255);
        assert!(alpha(50, 36) > 0 && alpha(36, 50) > 0 && alpha(64, 50) > 0, "glow cut off");
    }

    #[test]
    fn new_document_has_layer_and_web_layer() {
        let d = Document::new(500, 500, 72.0, Some(Rgba::WHITE));
        assert_eq!(d.layers.len(), 2);
        assert!(d.layers[1].web);
        assert_eq!(d.render(0).get(10, 10), Some(Rgba::WHITE));
    }

    #[test]
    fn shared_layer_shows_cell_zero_everywhere() {
        let mut l = Layer::new("a");
        l.shared = true;
        l.cells[0].push(Element::new(ElementKind::Bitmap(Bitmap {
            x: 0,
            y: 0,
            image: RgbaImage::new(1, 1, Rgba::BLACK),
        })));
        assert_eq!(l.elements(5).len(), 1);
    }
}
