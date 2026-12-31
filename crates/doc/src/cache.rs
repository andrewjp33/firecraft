//! Per-object render cache.
//!
//! Each top-level object's pixels (after its effects, before opacity and blending) are kept,
//! keyed by a fingerprint of the object *moved to its whole-pixel anchor* (the floor of its
//! bounds' top-left). Moving an object therefore finds its pixels in the cache and only
//! re-blends them at the new place; only objects whose content or effects changed are
//! rendered again. Pass-through groups are entered so their children are cached individually;
//! pass-through symbol instances are cached whole (their children are resampled copies).
//! Least recently used entries are dropped past a memory budget.
//!
//! Refreshes are incremental too: when only some objects changed (moved, edited, shown or
//! hidden), just the area they covered before and cover now is composited again, into the
//! previous picture, and [`RenderCache::dirty`] says which area that was.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use firecraft_raster::{BlendMode, Rgba, RgbaImage};
use instant::Instant;

use crate::effects::EffectParam;
use crate::element::{Element, ElementKind, Text};
use crate::{Document, RenderCtx, fingerprint};

/// Which part of the picture the last [`Document::render_cached`] changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dirty {
    /// All of it (first render, other frame, size or canvas change, objects added/removed).
    #[default]
    Full,
    /// Nothing.
    None,
    /// This rectangle (canvas pixels).
    Rect { x: u32, y: u32, w: u32, h: u32 },
}

#[derive(Default)]
pub struct RenderCache {
    entries: HashMap<u64, Entry>,
    bytes: usize,
    clock: u64,
    /// Total bytes kept before evicting (default 512 MB).
    pub budget: usize,
    /// Statistics of the last render: (cache hits, objects rendered).
    pub last: (usize, usize),
    /// What the last render changed.
    pub dirty: Dirty,
    /// Set before a render: every change since the previous render is inside this rectangle
    /// (x0, y0, x1, y1; canvas pixels), so only that is redrawn when the objects that changed
    /// kept their places (a brush stroke painting into a canvas-sized bitmap). Used once.
    pub changed_within: Option<(i64, i64, i64, i64)>,
    /// The last render: its settings, what it was made of, and the picture.
    previous: Option<(u64, Vec<UnitSig>, RgbaImage)>,
}

struct Entry {
    pieces: Vec<Piece>,
    used: u64,
}

/// One rendered object: a plain object is one piece; a pass-through symbol instance is one per
/// (resampled) child, each keeping its own opacity and blend mode.
struct Piece {
    image: Arc<RgbaImage>,
    /// Position relative to the anchor.
    dx: i64,
    dy: i64,
    /// For an instance's children; `None` uses the object's own opacity and blend mode.
    blend: Option<(u8, BlendMode)>,
}

impl Entry {
    fn bytes(&self) -> usize {
        self.pieces.iter().map(|p| p.image.pixels().len() * 4).sum()
    }
}

/// Something drawn in a render, in order.
enum Unit<'a> {
    /// A cached object at its anchor.
    Cached {
        key: u64,
        ax: i64,
        ay: i64,
        opacity: u8,
        blend: BlendMode,
    },
    /// An object rendered directly each time (unbounded or huge).
    Direct { el: Box<Element>, ctx: RenderCtx<'a> },
}

/// A unit's identity (for finding what changed) and the area it covers (x0, y0, x1, y1);
/// `None` for an unknown area.
#[derive(Clone, Copy, PartialEq)]
struct UnitSig {
    sig: u64,
    rect: Option<(i64, i64, i64, i64)>,
}

impl RenderCache {
    pub fn new() -> Self {
        Self {
            budget: 512 << 20,
            ..Default::default()
        }
    }

    fn evict(&mut self) {
        let budget = if self.budget == 0 { 512 << 20 } else { self.budget };
        while self.bytes > budget {
            let Some((&k, _)) = self.entries.iter().min_by_key(|(_, e)| e.used) else {
                break;
            };
            if let Some(e) = self.entries.remove(&k) {
                self.bytes = self.bytes.saturating_sub(e.bytes());
            }
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
        self.previous = None;
    }

    fn sig_of(&self, u: &Unit) -> UnitSig {
        let mut h = DefaultHasher::new();
        match u {
            Unit::Cached {
                key,
                ax,
                ay,
                opacity,
                blend,
            } => {
                (key, ax, ay, opacity, blend).hash(&mut h);
                let mut r = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
                for p in self.entries.get(key).map_or(&[][..], |e| &e.pieces[..]) {
                    let (x, y) = (ax + p.dx, ay + p.dy);
                    r = (
                        r.0.min(x),
                        r.1.min(y),
                        r.2.max(x + p.image.width() as i64),
                        r.3.max(y + p.image.height() as i64),
                    );
                }
                UnitSig {
                    sig: h.finish(),
                    rect: Some(r),
                }
            }
            Unit::Direct { el, ctx } => {
                (object_key(el, ctx), el.opacity.to_bits(), el.blend).hash(&mut h);
                UnitSig {
                    sig: h.finish(),
                    // Where it draws, when known (a bitmap being painted), so a change redraws
                    // only that much.
                    rect: el.full_region(ctx).map(|(x, y, w, h)| (x, y, x + i64::from(w), y + i64::from(h))),
                }
            }
        }
    }

    /// Composite `units` onto `out`, whose top-left is canvas (`ox`, `oy`).
    fn draw(&self, units: &[Unit], out: &mut RgbaImage, ox: i64, oy: i64, math: firecraft_raster::ColorMath) {
        for u in units {
            match u {
                Unit::Cached {
                    key,
                    ax,
                    ay,
                    opacity,
                    blend,
                } => {
                    for p in self.entries.get(key).map_or(&[][..], |e| &e.pieces[..]) {
                        let (o, b) = p.blend.unwrap_or((*opacity, *blend));
                        out.draw_blend_at(&p.image, (ax + p.dx, ay + p.dy), (ox, oy), o, b, math);
                    }
                }
                Unit::Direct { el, ctx } => el.render_onto(out, ox, oy, ctx),
            }
        }
    }
}

/// Union of non-empty rectangles (x0, y0, x1, y1).
fn union(a: Option<(i64, i64, i64, i64)>, b: (i64, i64, i64, i64)) -> Option<(i64, i64, i64, i64)> {
    if b.2 <= b.0 || b.3 <= b.1 {
        return a;
    }
    Some(match a {
        Some(a) => (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)),
        None => b,
    })
}

impl Document {
    /// [`render`](Document::render) using (and filling) `cache`.
    pub fn render_cached(&self, frame: usize, cache: &mut RenderCache) -> RgbaImage {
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
        let canvas = self.canvas.unwrap_or(Rgba::TRANSPARENT);
        cache.last = (0, 0);
        cache.clock += 1;
        let mut units = Vec::new();
        for layer in self.layers.iter().filter(|l| l.visible_in(frame)) {
            for (f, el) in layer.shown(frame, &self.symbols) {
                collect_units(&el, &RenderCtx { frame: f, ..ctx }, cache, &mut units);
            }
        }
        let base = {
            let mut h = DefaultHasher::new();
            (self.width, self.height, canvas, frame, self.color_math as u8).hash(&mut h);
            h.finish()
        };
        let sigs: Vec<UnitSig> = units.iter().map(|u| cache.sig_of(u)).collect();
        let hint = cache.changed_within.take();
        let dirty = match &cache.previous {
            Some((b, prev, _)) if *b == base && prev.len() == sigs.len() => {
                let mut area = None;
                let mut full = false;
                let mut kept_places = true;
                for (p, c) in prev.iter().zip(&sigs).filter(|(p, c)| p != c) {
                    kept_places &= p.rect == c.rect;
                    match (p.rect, c.rect) {
                        (Some(a), Some(b)) => area = union(union(area, a), b),
                        _ => {
                            full = true;
                            break;
                        }
                    }
                }
                if let (Some(h), true) = (hint, kept_places) {
                    area = area.map(|a| (a.0.max(h.0), a.1.max(h.1), a.2.min(h.2), a.3.min(h.3)));
                }
                let clipped = area.map(|r| {
                    (
                        r.0.max(0),
                        r.1.max(0),
                        r.2.min(self.width as i64),
                        r.3.min(self.height as i64),
                    )
                });
                match clipped {
                    _ if full => Dirty::Full,
                    Some((x0, y0, x1, y1)) if x1 > x0 && y1 > y0 => Dirty::Rect {
                        x: x0 as u32,
                        y: y0 as u32,
                        w: (x1 - x0) as u32,
                        h: (y1 - y0) as u32,
                    },
                    _ => Dirty::None,
                }
            }
            _ => Dirty::Full,
        };
        let previous = cache.previous.take().map(|(_, _, img)| img);
        let out = match (dirty, previous) {
            (Dirty::None, Some(img)) => img,
            (Dirty::Rect { x, y, w, h }, Some(mut img)) => {
                let mut part = RgbaImage::new(w, h, canvas);
                cache.draw(&units, &mut part, x as i64, y as i64, ctx.math);
                img.copy_from(&part, x as i64, y as i64);
                img
            }
            _ => {
                let mut img = RgbaImage::new(self.width, self.height, canvas);
                cache.draw(&units, &mut img, 0, 0, ctx.math);
                img
            }
        };
        cache.dirty = dirty;
        cache.previous = Some((base, sigs, out.clone()));
        cache.evict();
        out
    }
}

/// The units `el` draws, rendering (and caching) the ones not cached yet.
fn collect_units<'a>(el: &Element, ctx: &RenderCtx<'a>, cache: &mut RenderCache, units: &mut Vec<Unit<'a>>) {
    if !el.visible || el.opacity <= 0.0 {
        return;
    }
    let instance = matches!(el.kind, ElementKind::Instance { .. });
    let pass_through = el.is_pass_through();
    // A pass-through group's children are stable objects: cache each one. A pass-through
    // instance's children are resampled copies made on every render: cache it as a whole.
    if pass_through && !instance {
        if let ElementKind::Group(children) = &el.kind {
            children.iter().for_each(|c| collect_units(c, ctx, cache, units));
        }
        return;
    }
    let direct = |units: &mut Vec<Unit<'a>>| {
        units.push(Unit::Direct {
            el: Box::new(el.clone()),
            ctx: *ctx,
        });
    };
    let bounds = el.deep_bounds(ctx).filter(|b| b.0.is_finite() && b.1.is_finite());
    let Some((bx, by, _, _)) = bounds.filter(|_| !el.live) else {
        return direct(units);
    };
    // Whole pixels; the epsilon keeps float noise (6.9999999 after moving by 7) from moving the
    // anchor by a pixel.
    let (ax, ay) = ((bx + 1e-6).floor() as i64, (by + 1e-6).floor() as i64);
    // The key of the object moved to its anchor: the same content anywhere has the same key.
    let plain_key = moved_key(el, (-ax, -ay), true, ctx);
    // A pass-through instance is kept as its children, each with its own opacity and blend
    // mode; otherwise as one picture drawn with the instance's. The fingerprint leaves opacity
    // and blend mode out, so without the flag an instance turned from 100% to 50% reused its
    // children drawn at their own 100% (it showed fully opaque at any opacity but 0). A
    // whole picture keeps the plain fingerprint: the Pointer's hit test looks it up by that.
    let key = if pass_through {
        let mut h = DefaultHasher::new();
        (plain_key, "pass-through").hash(&mut h);
        h.finish()
    } else {
        plain_key
    };
    let clock = cache.clock;
    // Only objects with a known region are kept.
    let kept = cache.entries.contains_key(&key);
    if !kept && !pass_through && el.full_region(ctx).is_none() {
        return direct(units);
    }
    units.push(Unit::Cached {
        key,
        ax,
        ay,
        opacity: el.opacity_byte(),
        blend: el.blend,
    });
    if let Some(e) = cache.entries.get_mut(&key) {
        e.used = clock;
        cache.last.0 += 1;
        return;
    }
    let mut local = el.clone();
    local.translate(-ax as f64, -ay as f64);
    let mut pieces = Vec::new();
    if pass_through {
        let inner = ctx.deeper(&local);
        let children = local.pass_through_children(ctx);
        if !children.iter().all(|c| collect_pieces(c, &inner, &mut pieces)) {
            // One is too big to keep (a perspective near its horizon): what shows of it is drawn each time.
            units.pop();
            return direct(units);
        }
    } else if let Some((rx, ry, rw, rh)) = local.full_region(ctx) {
        // The same whole-object region as an uncached render.
        let start = Instant::now();
        let drawn = local.pixels(rx, ry, rw, rh, ctx);
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        if let Some((img, x, y)) = drawn {
            // Without the empty room effects ask for: a move redraws (and uploads) what the
            // pieces cover.
            let (img, cut_x, cut_y) = img.trimmed();
            let (x, y) = (x + cut_x, y + cut_y);
            let image = Arc::new(img);
            // The Pointer's hit test asks for the same pixels: hand them over (shared, not
            // copied), so an object that is slow to draw isn't drawn again for it.
            HIT_SHAPES.with(|m| {
                m.borrow_mut().put(
                    key,
                    Kept {
                        image: image.clone(),
                        x: rx + x,
                        y: ry + y,
                        ms,
                    },
                )
            });
            pieces.push(Piece {
                image,
                dx: rx + x,
                dy: ry + y,
                blend: None,
            });
        }
    }
    cache.last.1 += 1;
    let entry = Entry { pieces, used: clock };
    cache.bytes += entry.bytes();
    cache.entries.insert(key, entry);
}

/// The pixels a pass-through instance's child draws, as pieces (in the anchor-relative space
/// the child is in), entering nested pass-through objects as [`Element::render_onto`] does.
/// `false`: one with something to show has no known size, or is too big. (They were left out until
/// 2026-12-31: a symbol in a strong perspective inside another vanished at some angles.)
fn collect_pieces(el: &Element, ctx: &RenderCtx, out: &mut Vec<Piece>) -> bool {
    if !el.visible || el.opacity <= 0.0 {
        return true;
    }
    if el.is_pass_through() {
        let inner = if matches!(el.kind, ElementKind::Instance { .. }) {
            ctx.deeper(el)
        } else {
            *ctx
        };
        return el.pass_through_children(ctx).iter().all(|c| collect_pieces(c, &inner, out));
    }
    let Some((rx, ry, rw, rh)) = el.full_region(ctx) else {
        // (Without bounds there is nothing to see: an empty symbol.)
        return el.deep_bounds(ctx).is_none();
    };
    if let Some((img, x, y)) = el.pixels(rx, ry, rw, rh, ctx) {
        let (img, cut_x, cut_y) = img.trimmed();
        out.push(Piece {
            image: Arc::new(img),
            dx: rx + x + cut_x,
            dy: ry + y + cut_y,
            blend: Some((el.opacity_byte(), el.blend)),
        });
    }
    true
}

/// A key for what a symbol's contents look like, independent of where its instance puts them.
pub(crate) fn contents_key(children: &[Element], ctx: &RenderCtx, detail: f64) -> u64 {
    let mut h = DefaultHasher::new();
    for c in children {
        hash_element(c, (0, 0), ctx, &mut h);
        c.opacity.to_bits().hash(&mut h);
        c.blend.hash(&mut h);
    }
    (ctx.frame, ctx.depth, ctx.math as u8, detail.to_bits()).hash(&mut h);
    ctx.canvas_textures.hash(&mut h);
    h.finish()
}

/// Rendered pixels and where they start.
#[derive(Clone)]
pub(crate) struct Kept {
    pub image: Arc<RgbaImage>,
    pub x: i64,
    pub y: i64,
    /// How long drawing it took, in milliseconds (0: not measured).
    pub ms: f64,
}

/// The most recently used entries of a small memory, by key.
struct Memory {
    entries: Vec<(u64, Kept)>,
    limit: usize,
}

impl Memory {
    const fn new(limit: usize) -> Self {
        Self {
            entries: Vec::new(),
            limit,
        }
    }

    fn get(&mut self, key: u64) -> Option<Kept> {
        let at = self.entries.iter().position(|(k, _)| *k == key)?;
        let entry = self.entries.remove(at);
        let kept = entry.1.clone();
        self.entries.push(entry);
        Some(kept)
    }

    fn put(&mut self, key: u64, kept: Kept) {
        const MAX_BYTES: usize = 256 << 20;
        self.entries.push((key, kept));
        let bytes = |e: &[(u64, Kept)]| {
            e.iter()
                .map(|(_, k)| k.image.width() as usize * k.image.height() as usize * 4)
                .sum::<usize>()
        };
        while self.entries.len() > 1 && (self.entries.len() > self.limit || bytes(&self.entries) > MAX_BYTES)
        {
            self.entries.remove(0);
        }
    }
}

thread_local! {
    static WARP_SOURCES: RefCell<Memory> = const { RefCell::new(Memory::new(6)) };
    /// Objects' pixels for hit tests, keyed like the render cache (the object moved to its
    /// anchor): see [`kept_hit`].
    static HIT_SHAPES: RefCell<Memory> = const { RefCell::new(Memory::new(512)) };

}

/// A perspective symbol's contents drawn flat, made once however often the pointer or a draw asks.
pub(crate) fn warp_source(key: u64, make: impl FnOnce() -> Option<Kept>) -> Option<Kept> {
    if let Some(kept) = WARP_SOURCES.with(|m| m.borrow_mut().get(key)) {
        return Some(kept);
    }
    let kept = make()?;
    WARP_SOURCES.with(|m| m.borrow_mut().put(key, kept.clone()));
    Some(kept)
}

/// Whether a perspective instance has pixels within `tol` of a point. Its shape is rendered once
/// and kept, as the Pointer asks on every mouse movement.
pub fn perspective_hit(el: &Element, px: i64, py: i64, tol: i64, ctx: &RenderCtx) -> bool {
    let key = object_key(el, ctx);
    let kept = HIT_SHAPES.with(|m| m.borrow_mut().get(key)).or_else(|| {
        let (rx, ry, rw, rh) = el.full_region(ctx)?;
        let (image, x, y) = el.pixels(rx, ry, rw, rh, ctx)?;
        let kept = Kept {
            image: Arc::new(image),
            x: rx + x,
            y: ry + y,
            ms: 0.0,
        };
        HIT_SHAPES.with(|m| m.borrow_mut().put(key, kept.clone()));
        Some(kept)
    });
    let Some(k) = kept else {
        return false;
    };
    (py - tol..=py + tol)
        .any(|y| (px - tol..=px + tol).any(|x| k.image.get(x - k.x, y - k.y).is_some_and(|p| p.a > 0)))
}

/// Whether `el`, drawn alone (effects included, before opacity and blending), has pixels within
/// `tol` of a point; `None` if it has no known extent (test it some other way). Its whole
/// rendering is kept, keyed as the render cache keys it (moved to its whole-pixel anchor), so the
/// Pointer, which asks on every mouse movement, draws an object at most once, and not at all
/// when the canvas has just drawn it: an instance of a symbol with a 100 px Gaussian Blur took a
/// second per test (tubes.png). `near`, asked only before drawing the object afresh: whether the
/// point is near enough to the object to be worth drawing it (a kept rendering answers exactly).
pub fn kept_hit(
    el: &Element,
    px: i64,
    py: i64,
    tol: i64,
    ctx: &RenderCtx,
    near: impl FnOnce() -> bool,
) -> Option<bool> {
    let (bx, by, _, _) = el.deep_bounds(ctx).filter(|b| b.0.is_finite() && b.1.is_finite())?;
    let (ax, ay) = ((bx + 1e-6).floor() as i64, (by + 1e-6).floor() as i64);
    let key = moved_key(el, (-ax, -ay), true, ctx);
    let k = match HIT_SHAPES.with(|m| m.borrow_mut().get(key)) {
        Some(k) => k,
        None => {
            if !near() {
                return Some(false);
            }
            let mut local = el.clone();
            local.translate(-ax as f64, -ay as f64);
            // The whole object, members' strokes and effects included (an instance's glow on
            // one of its members reaches past the instance's own region).
            let (rx, ry, rw, rh) = local.full_region(ctx)?;
            let (rx, ry, rw, rh) = match local.visual_bounds(ctx) {
                Some((vx, vy, vw, vh)) if vx.is_finite() && vy.is_finite() && vw.is_finite() && vh.is_finite() => {
                    let x0 = rx.min(vx.floor() as i64);
                    let y0 = ry.min(vy.floor() as i64);
                    let x1 = (rx + rw as i64).max((vx + vw).ceil() as i64);
                    let y1 = (ry + rh as i64).max((vy + vh).ceil() as i64);
                    if (x1 - x0) * (y1 - y0) > 40_000_000 {
                        return None;
                    }
                    (x0, y0, (x1 - x0) as u32, (y1 - y0) as u32)
                }
                _ => (rx, ry, rw, rh),
            };
            let start = Instant::now();
            let drawn = local.pixels(rx, ry, rw, rh, ctx);
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            let kept = match drawn {
                Some((image, x, y)) => {
                    let (image, cut_x, cut_y) = image.trimmed();
                    Kept {
                        image: Arc::new(image),
                        x: rx + x + cut_x,
                        y: ry + y + cut_y,
                        ms,
                    }
                }
                // Nothing drawn.
                None => Kept {
                    image: Arc::new(RgbaImage::new(0, 0, Rgba::TRANSPARENT)),
                    x: 0,
                    y: 0,
                    ms,
                },
            };
            HIT_SHAPES.with(|m| m.borrow_mut().put(key, kept.clone()));
            kept
        }
    };
    let (px, py) = (px - ax - k.x, py - ay - k.y);
    Some((py - tol..=py + tol).any(|y| (px - tol..=px + tol).any(|x| k.image.get(x, y).is_some_and(|p| p.a > 0))))
}

/// [`Element::render_onto`] using the pixels the canvas has drawn, where it has them: the Layers
/// panel's thumbnails (a leaf with ten effects took a second to draw again after every move).
pub fn render_kept_onto(el: &Element, out: &mut RgbaImage, ox: i64, oy: i64, ctx: &RenderCtx) {
    if !el.visible || el.opacity <= 0.0 {
        return;
    }
    if let ElementKind::Group(children) = &el.kind
        && el.is_pass_through()
    {
        return children.iter().for_each(|c| render_kept_onto(c, out, ox, oy, ctx));
    }
    match kept_picture(el, ctx) {
        Some(k) => out.draw_blend_at(&k.image, (k.x, k.y), (ox, oy), el.opacity_byte(), el.blend, ctx.math),
        None => el.render_onto(out, ox, oy, ctx),
    }
}

/// The pixels kept for `el` (effects included, before opacity and blending) and where they are on
/// the canvas.
fn kept_picture(el: &Element, ctx: &RenderCtx) -> Option<Kept> {
    let (bx, by, _, _) = el.deep_bounds(ctx).filter(|b| b.0.is_finite() && b.1.is_finite() && !el.live)?;
    let (ax, ay) = ((bx + 1e-6).floor() as i64, (by + 1e-6).floor() as i64);
    let k = HIT_SHAPES.with(|m| m.borrow_mut().get(moved_key(el, (-ax, -ay), true, ctx)))?;
    Some(Kept { x: ax + k.x, y: ay + k.y, ..k })
}

/// How `el` looks now and where it is on the canvas, effects included, before opacity and
/// blending: from what the canvas has drawn, or drawn now.
pub fn picture(el: &Element, ctx: &RenderCtx) -> Option<(RgbaImage, i64, i64)> {
    if let Some(k) = kept_picture(el, ctx) {
        // (A copy shares the pixels.)
        return Some(((*k.image).clone(), k.x, k.y));
    }
    let (rx, ry, rw, rh) = el.full_region(ctx)?;
    if let ElementKind::Group(children) = &el.kind
        && el.is_pass_through()
    {
        let mut out = RgbaImage::new(rw, rh, Rgba::TRANSPARENT);
        children.iter().for_each(|c| render_kept_onto(c, &mut out, rx, ry, ctx));
        return Some((out, rx, ry));
    }
    let (img, x, y) = el.pixels(rx, ry, rw, rh, ctx)?;
    Some((img, rx + x, ry + y))
}

/// How long drawing `el` took when the canvas did, in milliseconds, as far as that is known.
pub fn known_draw_ms(el: &Element, ctx: &RenderCtx) -> f64 {
    match &el.kind {
        _ if !el.visible => 0.0,
        ElementKind::Group(children) if el.is_pass_through() => children.iter().map(|c| known_draw_ms(c, ctx)).sum(),
        // Its flat picture is kept apart, so only the first draw is slow.
        ElementKind::Instance { matrix, .. } if !matrix.is_affine() => 0.0,
        _ => kept_picture(el, ctx).map_or(0.0, |k| k.ms),
    }
}

/// Symbols' and groups' contents before their own effects: see [`kept_contents`]. Shared by all
/// threads, so an export drawing frames on several threads finds what the canvas already drew.
static CONTENTS: std::sync::Mutex<Memory> = std::sync::Mutex::new(Memory::new(8));

/// An object's contents drawn into `region` (before its own effects), made once while they stay
/// the same: the key is the object without its effects, opacity and blend mode, so changing only
/// those (an animated hue) draws the contents again only when they changed.
pub(crate) fn kept_contents(
    el: &Element,
    region: (i64, i64, u32, u32),
    ctx: &RenderCtx,
    make: impl FnOnce() -> Option<(RgbaImage, i64, i64)>,
) -> Option<(RgbaImage, i64, i64)> {
    let mut h = DefaultHasher::new();
    moved_key(el, (0, 0), false, ctx).hash(&mut h);
    region.hash(&mut h);
    let key = h.finish();
    if let Some(k) = CONTENTS.lock().ok().and_then(|mut m| m.get(key)) {
        return Some(((*k.image).clone(), k.x, k.y));
    }
    let (image, x, y) = make()?;
    let kept = Kept {
        image: Arc::new(image),
        x,
        y,
        ms: 0.0,
    };
    if let Ok(mut m) = CONTENTS.lock() {
        m.put(key, kept.clone());
    }
    Some(((*kept.image).clone(), kept.x, kept.y))
}

/// Bitmap symbols' pictures: see [`kept_symbol_picture`].
static SYMBOL_PICTURES: std::sync::Mutex<Memory> = std::sync::Mutex::new(Memory::new(64));

/// What a Bitmap symbol shows, as one picture, made once while its art (`art`, in symbol space) and
/// what was painted and erased stay the same. The same pixels also mean the same picture for the
/// render cache, which goes by the image. `Some(None)`: nothing; `None`: too big to draw.
pub(crate) fn kept_symbol_picture(art: &[Element], retouch: &crate::Retouch, ctx: &RenderCtx) -> Option<Option<crate::Bitmap>> {
    let key = symbol_key(art, retouch, ctx);
    let bitmap = |k: Kept| (k.image.width() > 0).then(|| crate::Bitmap { x: k.x, y: k.y, image: (*k.image).clone() });
    if let Some(k) = SYMBOL_PICTURES.lock().ok().and_then(|mut m| m.get(key)) {
        return Some(bitmap(k));
    }
    let made = crate::retouch::picture(art, retouch, ctx)?;
    let made = made.unwrap_or(crate::Bitmap { x: 0, y: 0, image: RgbaImage::new(0, 0, Rgba::TRANSPARENT) });
    let kept = Kept { image: Arc::new(made.image), x: made.x, y: made.y, ms: 0.0 };
    if let Ok(mut m) = SYMBOL_PICTURES.lock() {
        m.put(key, kept.clone());
    }
    Some(bitmap(kept))
}

/// What they are made of, and how much bigger their masks are.
type ObjectsKey = (u64, i64);

thread_local! {
    /// Bitmap symbols' work as ordinary objects: see [`kept_symbol_objects`].
    static SYMBOL_OBJECTS: RefCell<Vec<(ObjectsKey, Vec<Element>)>> = const { RefCell::new(Vec::new()) };
}

/// What `make` makes of a Bitmap symbol, its objects with masks where it is erased, made once while the
/// same goes in: the masks are as big as the art, and `room` pixels on each side.
pub(crate) fn kept_symbol_objects(
    art: &[Element],
    retouch: &crate::Retouch,
    room: i64,
    ctx: &RenderCtx,
    make: impl FnOnce() -> Vec<Element>,
) -> Vec<Element> {
    const LIMIT: usize = 8;
    let key = (symbol_key(art, retouch, ctx), room);
    if let Some(kept) = SYMBOL_OBJECTS.with_borrow(|m| m.iter().find(|(k, _)| *k == key).map(|e| e.1.clone())) {
        return kept;
    }
    let made = make();
    SYMBOL_OBJECTS.with_borrow_mut(|m| {
        if m.len() >= LIMIT {
            m.remove(0);
        }
        m.push((key, made.clone()));
    });
    made
}

/// What a Bitmap symbol's look depends on.
fn symbol_key(art: &[Element], retouch: &crate::Retouch, ctx: &RenderCtx) -> u64 {
    let mut h = DefaultHasher::new();
    art.len().hash(&mut h);
    for e in art.iter().chain(&retouch.paint) {
        hash_element(e, (0, 0), ctx, &mut h);
        e.opacity.to_bits().hash(&mut h);
        e.blend.hash(&mut h);
    }
    if let Some(b) = retouch.erased_bitmap() {
        (b.x, b.y).hash(&mut h);
        fingerprint::image(&b.image, &mut h);
    }
    (ctx.depth, ctx.math as u8, ctx.interpolation.key(), ctx.mx_perspective).hash(&mut h);
    h.finish()
}

type Rect = (f64, f64, f64, f64);

/// Symbols' and groups' drawing reach: see [`kept_reach`].
static REACH: std::sync::Mutex<Vec<(u64, Option<Rect>)>> = std::sync::Mutex::new(Vec::new());

/// How far a symbol's or group's members draw (their strokes and effects), made once while the
/// object stays the same: working it out copies every member (bitmaps too), and the render asks
/// for it on every frame (tubes.png doubled its frame time without this). The object's own
/// effects, opacity and blend mode don't change it (tubes.png turns an instance's hue frame by
/// frame), so they're left out of the key.
pub(crate) fn kept_reach(el: &Element, ctx: &RenderCtx, make: impl FnOnce() -> Option<Rect>) -> Option<Rect> {
    const LIMIT: usize = 64;
    let key = moved_key(el, (0, 0), false, ctx);
    if let Some(r) = REACH.lock().ok().and_then(|m| m.iter().find(|(k, _)| *k == key).map(|e| e.1)) {
        return r;
    }
    let r = make();
    if let Ok(mut m) = REACH.lock() {
        if m.len() >= LIMIT {
            m.remove(0);
        }
        m.push((key, r));
    }
    r
}

/// Masked objects' content drawn whole (its effects included): see [`kept_pixels`].
static MASKED_CONTENT: std::sync::Mutex<Memory> = std::sync::Mutex::new(Memory::new(8));

/// An object's own pixels over its whole region, effects included, made once while it stays the
/// same. A masked object's content uses them, so moving or editing only the mask (dragging it,
/// painting on it) doesn't draw the content again: circles_hi_mask2_fc.png's blurred 500x500
/// content took 690 ms a frame while its mask was dragged.
pub(crate) fn kept_pixels(
    el: &Element,
    ctx: &RenderCtx,
    make: impl FnOnce() -> Option<(RgbaImage, i64, i64)>,
) -> Option<Kept> {
    let key = object_key(el, ctx) ^ 0x6d61_736b_6564_u64;
    if let Some(k) = MASKED_CONTENT.lock().ok().and_then(|mut m| m.get(key)) {
        return Some(k);
    }
    let (image, x, y) = make()?;
    let kept = Kept {
        image: Arc::new(image),
        x,
        y,
        ms: 0.0,
    };
    if let Ok(mut m) = MASKED_CONTENT.lock() {
        m.put(key, kept.clone());
    }
    Some(kept)
}
/// A hash of everything that affects an object's pixels (not its opacity or blend mode, which
/// apply when compositing).
fn object_key(el: &Element, ctx: &RenderCtx) -> u64 {
    moved_key(el, (0, 0), true, ctx)
}

/// [`object_key`] of the object moved by whole pixels, without making a moved copy; `effects`:
/// its own effects count.
fn moved_key(el: &Element, by: (i64, i64), effects: bool, ctx: &RenderCtx) -> u64 {
    let mut h = DefaultHasher::new();
    // Not the frame: what a symbol shows in it is hashed with its contents, so an object that
    // is the same in every frame (a shared layer's) is drawn once for all of them.
    hash_shown(el, by, effects, ctx, &mut h);
    ctx.depth.hash(&mut h);
    (ctx.math as u8).hash(&mut h);
    ctx.canvas_textures.hash(&mut h);
    ctx.interpolation.key().hash(&mut h);
    h.finish()
}

/// A fingerprint of what the element draws (the same one the render cache keys on).
pub fn element_key(el: &Element, ctx: &RenderCtx) -> u64 {
    let mut h = DefaultHasher::new();
    hash_element(el, (0, 0), ctx, &mut h);
    h.finish()
}

fn hash_element(el: &Element, by: (i64, i64), ctx: &RenderCtx, h: &mut DefaultHasher) {
    hash_shown(el, by, true, ctx, h);
}

fn hash_shown(el: &Element, by: (i64, i64), effects: bool, ctx: &RenderCtx, h: &mut DefaultHasher) {
    el.visible.hash(h);
    let bitmap = |b: &crate::Bitmap, h: &mut DefaultHasher| {
        (b.x + by.0, b.y + by.1).hash(h);
        fingerprint::image(&b.image, h);
    };
    // A transform preview is all that's drawn.
    if let Some(b) = &el.preview {
        return bitmap(b, h);
    }
    for e in el.effects.iter().filter(|_| effects) {
        for (k, v) in &e.params {
            k.hash(h);
            match v {
                EffectParam::Text(t) => t.hash(h),
                EffectParam::Node(n) => fingerprint::node(n, h),
            }
        }
    }
    let shift = (by.0 as f64, by.1 as f64);
    let child = |c: &Element, h: &mut DefaultHasher| {
        hash_element(c, by, ctx, h);
        c.opacity.to_bits().hash(h);
        c.blend.hash(h);
    };
    std::mem::discriminant(&el.kind).hash(h);
    match &el.kind {
        ElementKind::Bitmap(b) => bitmap(b, h),
        ElementKind::Text(Text { cached, .. }) | ElementKind::Other { cached, .. } => {
            if let Some(b) = cached {
                bitmap(b, h);
            }
        }
        ElementKind::Path(p) => fingerprint::path(p, shift, h),
        ElementKind::Group(children) => children.iter().for_each(|c| child(c, h)),
        ElementKind::Masked {
            content,
            mask,
            mode,
            cache,
            flags,
            ..
        } => {
            format!("{flags:?}").hash(h);
            content.iter().for_each(|c| child(c, h));
            child(mask, h);
            format!("{mode:?}").hash(h);
            if let Some(c) = cache {
                hash_element(c, by, ctx, h);
            }
        }
        ElementKind::Instance {
            symbol, matrix, interpolation, placing, ..
        } => {
            symbol.hash(h);
            let (nx, ny) = placing.off_grid(matrix);
            (nx.to_bits(), ny.to_bits(), *placing == crate::Placing::Exact).hash(h);
            interpolation.map(firecraft_raster::transform::Resample::key).hash(h);
            (ctx.mx_perspective && !matrix.is_affine()).hash(h);
            el.nine_key(ctx).hash(h);
            let moved = firecraft_raster::transform::Affine::translate(shift.0, shift.1).then(matrix);
            fingerprint::affine(&moved, h);
            // The symbol's contents (what the instance shows in this frame).
            if let Some(children) = el.symbol_elements(ctx) {
                let inner = ctx.deeper(el);
                for c in &children {
                    hash_element(c, (0, 0), &inner, h);
                    c.opacity.to_bits().hash(h);
                    c.blend.hash(h);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::{Bitmap, ElementKind};
    use firecraft_raster::Rgba;

    #[test]
    fn kept_hit_shapes_follow_a_moved_object() {
        let mut el = Element::new(ElementKind::Bitmap(Bitmap {
            x: 10,
            y: 10,
            image: RgbaImage::new(20, 20, Rgba::new(255, 0, 0, 255)),
        }));
        el.effects.push(crate::EffectEntry::from_pairs(&[
            ("EffectIsVisible", "true"),
            ("EffectMoaID", "{d04ef8c0-71b3-11d1-8c8200a024cdc039}"),
            ("gaussian_blur_radius", "4"),
        ]));
        let doc = Document::new(100, 100, 72.0, None);
        let ctx = RenderCtx {
            mx_perspective: false,
            symbols: &doc.symbols,
            frame: 0,
            depth: 0,
            math: doc.color_math,
            interpolation: doc.interpolation,
            chain: [0; crate::MAX_SYMBOL_DEPTH as usize],
            canvas_textures: false,
        };
        let hit = |el: &Element, x, y| kept_hit(el, x, y, 0, &ctx, || true);
        // The blur reaches beyond the bitmap: a pixel there is hit, one far off isn't.
        assert_eq!(hit(&el, 8, 20), Some(true));
        assert_eq!(hit(&el, 60, 20), Some(false));
        // Moved: the kept shape (same key) answers at the new place.
        el.translate(40.0, 0.0);
        assert_eq!(hit(&el, 8, 20), Some(false));
        assert_eq!(hit(&el, 48, 20), Some(true));
        // Not near and not kept yet: not drawn.
        el.translate(0.0, 7.5);
        assert_eq!(kept_hit(&el, 0, 0, 0, &ctx, || false), Some(false));
    }

    /// A document with a red 20 x 20 bitmap symbol placed at (10, 10) on a blue-grey canvas
    /// (so Multiply shows), the instance at 100% and Normal: drawn through to its children.
    fn instance_doc() -> Document {
        use crate::{Animation, Layer, Symbol, SymbolKind};
        use firecraft_raster::transform::Affine;
        let mut doc = Document::new(40, 40, 72.0, Some(Rgba::new(100, 150, 200, 255)));
        let mut l = Layer::new("Layer 1");
        if let Some(c) = l.elements_mut(0) {
            c.push(Element::new(ElementKind::Bitmap(Bitmap {
                x: 0,
                y: 0,
                image: RgbaImage::new(20, 20, Rgba::new(255, 0, 0, 255)),
            })));
        }
        std::sync::Arc::make_mut(&mut doc.symbols).push(Symbol {
            id: 1,
            name: "S".into(),
            kind: SymbolKind::Graphic,
            layers: vec![l],
            frames: 1,
            nine: None,
            retouch: Default::default(),
            raw: None,
        });
        if let Some(v) = doc.layers[0].elements_mut(0) {
            v.push(Element::new(ElementKind::Instance {
                symbol: 1,
                name: "S".into(),
                matrix: Affine::translate(10.0, 10.0),
                bounds: Some((10.0, 10.0, 20.0, 20.0)),
                anim: Animation::default(),
                interpolation: None,
                placing: Default::default(),
            }));
        }
        doc
    }

    /// Change the instance in `steps` one after another, checking the cached render against an
    /// uncached one after each.
    fn check_instance_steps(steps: &[(&str, &dyn Fn(&mut Element))]) {
        let mut doc = instance_doc();
        let mut cache = RenderCache::new();
        assert_eq!(doc.render_cached(0, &mut cache), doc.render(0), "at first");
        for (what, step) in steps {
            if let Some(v) = doc.layers[0].elements_mut(0) {
                step(&mut v[0]);
            }
            assert_eq!(doc.render_cached(0, &mut cache), doc.render(0), "after {what}");
        }
    }

    /// A symbol instance taken out of drawing through to its children (100%, Normal, no
    /// effects) and back: the cached render follows. Taken from 100% to 50%, it reused the
    /// children drawn at their own 100% and showed opaque at any opacity but 0.
    #[test]
    fn instance_opacity_changes_redraw() {
        let set = |o: f32| move |e: &mut Element| e.opacity = o;
        let (o50, o1, o100, o40) = (set(50.0), set(1.0), set(100.0), set(40.0));
        check_instance_steps(&[("50%", &o50), ("1%", &o1), ("100%", &o100), ("50% again", &o50), ("40%", &o40)]);
    }

    /// The same for a blend mode at 100% (the children drawn as Normal on their own would hide
    /// the instance's Multiply).
    #[test]
    fn instance_blend_changes_redraw() {
        let set = |b: BlendMode| move |e: &mut Element| e.blend = b;
        let (mul, normal, screen) = (set(BlendMode::Multiply), set(BlendMode::Normal), set(BlendMode::Screen));
        check_instance_steps(&[("Multiply", &mul), ("Normal", &normal), ("Screen", &screen), ("Multiply", &mul)]);
    }

    /// Color and Color (classic) have one number in the file but look different, and Dissolve's
    /// pattern stays where it is on the canvas when the object moves.
    #[test]
    fn switching_the_version_of_a_blend_mode_redraws() {
        let mut doc = Document::new(60, 60, 72.0, Some(Rgba::new(250, 240, 230, 255)));
        let image = RgbaImage::new(20, 20, Rgba::new(224, 96, 16, 255));
        if let Some(v) = doc.layers[0].elements_mut(0) {
            v.push(Element::new(ElementKind::Bitmap(Bitmap { x: 10, y: 10, image })));
        }
        let mut cache = RenderCache::new();
        let mut seen = Vec::new();
        for blend in [BlendMode::ColorClassic, BlendMode::Color, BlendMode::ColorClassic, BlendMode::Dissolve] {
            if let Some(v) = doc.layers[0].elements_mut(0) {
                v[0].blend = blend;
                v[0].opacity = if blend == BlendMode::Dissolve { 50.0 } else { 100.0 };
            }
            seen.push(doc.render_cached(0, &mut cache));
            assert_eq!(seen.last(), Some(&doc.render(0)), "{blend:?}");
        }
        assert_ne!(seen[0], seen[1]);
        if let Some(v) = doc.layers[0].elements_mut(0) {
            v[0].translate(7.0, 3.0);
        }
        assert_eq!(doc.render_cached(0, &mut cache), doc.render(0), "moved");
    }

    /// The same for a Live Effect on the instance at 100%, then switched off and removed.
    #[test]
    fn instance_effect_changes_redraw() {
        let blur = |visible: &'static str| {
            move |e: &mut Element| {
                e.effects = vec![crate::EffectEntry::from_pairs(&[
                    ("EffectIsVisible", visible),
                    ("EffectMoaID", "{d04ef8c0-71b3-11d1-8c8200a024cdc039}"),
                    ("gaussian_blur_radius", "3"),
                ])];
            }
        };
        let (on, off) = (blur("true"), blur("false"));
        let none = |e: &mut Element| e.effects.clear();
        let half = |e: &mut Element| e.opacity = 50.0;
        check_instance_steps(&[("a blur", &on), ("the blur off", &off), ("no effects", &none), ("a blur", &on), ("50%", &half)]);
    }

    #[test]
    fn moving_an_object_reuses_its_pixels() {
        let mut doc = Document::new(100, 100, 72.0, Some(Rgba::WHITE));
        let img = RgbaImage::new(20, 20, Rgba::new(255, 0, 0, 255));
        let mut el = Element::new(ElementKind::Bitmap(Bitmap {
            x: 10,
            y: 10,
            image: img,
        }));
        el.effects.push(crate::EffectEntry::from_pairs(&[
            ("EffectIsVisible", "true"),
            ("EffectMoaID", "{d04ef8c0-71b3-11d1-8c8200a024cdc039}"),
            ("gaussian_blur_radius", "3"),
        ]));
        if let Some(v) = doc.layers[0].elements_mut(0) {
            v.push(el);
        }
        let mut cache = RenderCache::new();
        let first = doc.render_cached(0, &mut cache);
        assert_eq!(cache.last, (0, 1));
        assert_eq!(first, doc.render(0));
        // Moved: a cache hit, and the same picture as an uncached render.
        if let Some(v) = doc.layers[0].elements_mut(0) {
            v[0].translate(30.0, 25.0);
        }
        let moved = doc.render_cached(0, &mut cache);
        assert_eq!(cache.last, (1, 0));
        assert_eq!(moved, doc.render(0));
        // Only the area it left and the area it moved to were composited again.
        assert!(matches!(cache.dirty, Dirty::Rect { .. }), "{:?}", cache.dirty);
        // Nothing changed: nothing to redo.
        assert_eq!(doc.render_cached(0, &mut cache), moved);
        assert_eq!(cache.dirty, Dirty::None);
    }
}
