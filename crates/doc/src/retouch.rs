//! Bitmap symbols (FireCraft): symbols the Brush, Pencil, Eraser and Rubber Stamp work on right on
//! the canvas. What they do is kept apart from the symbol's own objects (its *art*), in symbol
//! space at the symbol's resolution: the pixels painted, which lie over the art, and how much of
//! the art is erased. So the art can still be edited, and the work on it stays.
//!
//! An instance shows the art with the erased parts taken out and the paint over it as one picture
//! at the symbol's resolution, scaled and turned as a whole (docs/behavior/symbols.md). The work also
//! stays and shows when the symbol's type is changed; it just can't be painted on on the canvas then.

use firecraft_fwpng::Node;
use firecraft_raster::transform::{Affine, Resample, transform_image_in};
use firecraft_raster::{BlendMode, ColorMath, Mask, Rgba, RgbaImage};

use crate::element::{Bitmap, Element, ElementKind, MaskFlags, MaskMode, Placing};
use crate::route::Route;
use crate::{Layer, RenderCtx, Symbol, names};

/// FireCraft's mark (`FCRi`) on what it writes for a Bitmap symbol.
pub const MARK: &str = "FCR";

/// The most pixels a symbol's picture can have.
const MAX_PIXELS: i64 = 40_000_000;

/// The color the erased area shows in when it is looked at in the Symbol Editor.
pub const ERASED_COLOR: Rgba = Rgba::new(255, 0, 0, 255);

/// Left, top, right, bottom (exclusive).
type Area = (i64, i64, i64, i64);

/// What was painted and erased on a Bitmap symbol.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Retouch {
    /// The painted pixels: a bitmap over all the art.
    pub paint: Option<Element>,
    /// The erased area: a bitmap whose alpha is how much of the art is gone. Never drawn itself
    /// on the canvas (hidden).
    pub erased: Option<Element>,
}

fn bitmap(e: Option<&Element>) -> Option<&Bitmap> {
    match e.map(|e| &e.kind) {
        Some(ElementKind::Bitmap(b)) if b.image.width() > 0 && b.image.height() > 0 => Some(b),
        _ => None,
    }
}

fn area_of(b: &Bitmap) -> Area {
    (b.x, b.y, b.x + i64::from(b.image.width()), b.y + i64::from(b.image.height()))
}

fn union(a: Option<Area>, b: Option<Area>) -> Option<Area> {
    match (a, b) {
        (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))),
        (a, b) => a.or(b),
    }
}

/// `v / 255`, rounded, for the product of two bytes.
fn div255(v: u32) -> u8 {
    let v = v + 128;
    ((v + (v >> 8)) >> 8).min(255) as u8
}

impl Retouch {
    pub fn is_empty(&self) -> bool {
        self.paint.is_none() && self.erased.is_none()
    }

    pub fn paint_bitmap(&self) -> Option<&Bitmap> {
        bitmap(self.paint.as_ref())
    }

    pub fn erased_bitmap(&self) -> Option<&Bitmap> {
        bitmap(self.erased.as_ref())
    }

    /// The same work, whatever the objects' ids and nodes.
    pub fn same(&self, other: &Retouch) -> bool {
        let same = |a: &Option<Element>, b: &Option<Element>| match (a, b) {
            (Some(a), Some(b)) => {
                a.kind == b.kind
                    && (a.visible, a.opacity, a.blend, &a.name) == (b.visible, b.opacity, b.blend, &b.name)
                    && a.effects == b.effects
            }
            (None, None) => true,
            _ => false,
        };
        same(&self.paint, &other.paint) && same(&self.erased, &other.erased)
    }

    pub fn translate(&mut self, dx: f64, dy: f64) {
        self.paint.iter_mut().chain(&mut self.erased).for_each(|e| e.translate(dx, dy));
    }

    /// Put `b` in as the painted pixels (`None`: nothing painted), as the same object if there is one.
    pub fn set_paint(&mut self, b: Option<Bitmap>) {
        put(&mut self.paint, b, "Painting");
    }

    /// The same for the erased area.
    pub fn set_erased(&mut self, b: Option<Bitmap>) {
        put(&mut self.erased, b, "Erased Area");
        self.erased.iter_mut().for_each(|e| e.visible = false);
    }

    /// The Painting layer the Symbol Editor shows on top of the art's: locked, so the art's
    /// objects are what is worked on until it is unlocked. Erased Area is always listed, to be
    /// painted on.
    pub fn editor_layer(&self) -> Layer {
        let mut l = self.layer();
        let mut erased = self.erased.clone().unwrap_or_else(Self::nothing_erased);
        mark_erased(&mut erased);
        l.cells = vec![[erased].into_iter().chain(self.paint.clone()).collect()];
        l
    }

    /// The Erased Area with nothing erased: a transparent pixel, hidden.
    pub fn nothing_erased() -> Element {
        let mut e = Element::new(ElementKind::Bitmap(no_pixels()));
        e.name = Some(names::local_name("Erased Area"));
        e.visible = false;
        mark_erased(&mut e);
        e
    }

    /// Whether `e`, on a Painting layer, is its Erased Area.
    pub fn is_erased_area(e: &Element) -> bool {
        // (3: written for a while on 2026-12-30.)
        matches!(e.kind, ElementKind::Bitmap(_)) && e.raw.as_ref().is_some_and(|r| matches!(r.int_of(MARK), Some(2 | 3)))
    }

    /// Whether `e` is a bitmap with nothing on it but the one pixel of [`nothing_erased`](Self::nothing_erased).
    pub fn is_blank(e: &Element) -> bool {
        matches!(&e.kind, ElementKind::Bitmap(b)
            if (b.image.width(), b.image.height()) == (1, 1) && b.image.get(0, 0).is_none_or(|p| p.a == 0))
    }

    /// After an edit of the Erased Area `e` (`before`: as it was): only how opaque its pixels are
    /// counts, so they are red whatever was put there, drawn as they are.
    pub fn settle_erased(e: &mut Element, before: Option<&Element>) {
        mark_erased(e);
        (e.opacity, e.blend) = (100.0, BlendMode::Normal);
        e.effects.clear();
        let ElementKind::Bitmap(b) = &mut e.kind else { return };
        if let Some(ElementKind::Bitmap(old)) = before.map(|e| &e.kind)
            && old.image.stamp() == b.image.stamp()
        {
            return;
        }
        if !b.image.pixels().iter().any(|p| p.a > 0) {
            *b = no_pixels();
        } else if b.image.pixels().iter().any(|p| p.a > 0 && Rgba { a: 255, ..*p } != ERASED_COLOR) {
            for p in b.image.pixels_mut().iter_mut().filter(|p| p.a > 0) {
                *p = Rgba { a: p.a, ..ERASED_COLOR };
            }
        }
    }

    /// [`editor_layer`](Self::editor_layer) with only what there is.
    fn layer(&self) -> Layer {
        let mut l = Layer::new(names::local_name("Painting"));
        l.shared = true;
        l.locked = true;
        l.raw = Some(Node::vector("LAY", vec![Node::int(MARK, 1)]));
        l.cells = vec![self.erased.iter().chain(&self.paint).cloned().collect()];
        l
    }

    /// Whether `l` is a [`layer`](Self::layer).
    pub fn is_layer(l: &Layer) -> bool {
        !l.web && l.raw.as_ref().is_some_and(|r| r.int_of(MARK).is_some())
    }

    /// Take the work back out of the Symbol Editor's layers, `before` being what the symbol had. The
    /// Painting layer goes; other objects put on it stay, on an ordinary layer in its place.
    pub fn take_from(layers: &mut Vec<Layer>, before: &Retouch) -> Retouch {
        let mut out = Retouch::default();
        let Some(at) = layers.iter().position(Self::is_layer) else { return out };
        let mut l = layers.remove(at);
        let mut objects: Vec<Element> = l.cells.iter_mut().flat_map(std::mem::take).collect();
        let mut take = |known: &Option<Element>| {
            let id = known.as_ref()?.id.number();
            let i = objects.iter().position(|e| e.id.number() == id && matches!(e.kind, ElementKind::Bitmap(_)))?;
            Some(objects.remove(i))
        };
        let known = take(&before.erased);
        out.paint = take(&before.paint);
        out.erased = known.or_else(|| {
            let i = objects.iter().position(Self::is_erased_area)?;
            Some(objects.remove(i))
        });
        if out.paint.is_none() {
            // Painted there with nothing painted before.
            let i = objects.iter().position(|e| matches!(e.kind, ElementKind::Bitmap(_)));
            out.paint = i.map(|i| objects.remove(i));
        }
        out.erased = out.erased.filter(|e| !matches!(&e.kind, ElementKind::Bitmap(b) if b.image.pixels().iter().all(|p| p.a == 0)));
        // (Looked at in the editor, it still isn't drawn on the canvas.)
        out.erased.iter_mut().for_each(|e| e.visible = false);
        // The layer's eye hides the paint.
        out.paint.iter_mut().for_each(|e| e.visible &= l.visible);
        // A second one (the layer duplicated) is an ordinary layer.
        layers.iter_mut().filter(|l| Self::is_layer(l)).for_each(|l| l.raw = None);
        if !objects.is_empty() {
            l.raw = None;
            l.locked = false;
            l.name = names::local_name("From Painting Layer");
            l.cells = vec![objects];
            layers.insert(at, l);
        }
        out
    }
}

impl Layer {
    /// Whether it is the Painting layer of a Bitmap symbol's Symbol Editor.
    pub fn is_painting(&self) -> bool {
        Retouch::is_layer(self)
    }

    /// Whether it is neither the Web Layer nor a Painting layer, which stay on top, shared, and as
    /// they are named.
    pub fn is_ordinary(&self) -> bool {
        !self.web && !self.is_painting()
    }
}

fn no_pixels() -> Bitmap {
    Bitmap { x: 0, y: 0, image: RgbaImage::new(1, 1, Rgba::TRANSPARENT) }
}

fn mark_erased(e: &mut Element) {
    let raw = e.raw.get_or_insert_with(|| Node::vector("IMG", Vec::new()));
    if raw.int_of(MARK) != Some(2) {
        raw.children.retain(|c| !c.is(MARK));
        raw.children.push(Node::int(MARK, 2));
    }
}

fn put(slot: &mut Option<Element>, b: Option<Bitmap>, name: &str) {
    match (slot.as_mut(), b) {
        (_, None) => *slot = None,
        (Some(e), Some(b)) => e.kind = ElementKind::Bitmap(b),
        (None, Some(b)) => {
            let mut e = Element::new(ElementKind::Bitmap(b));
            e.name = Some(names::local_name(name));
            *slot = Some(e);
        }
    }
}

/// Whole-pixel area the objects draw on. `Err`: one has no known size, or it is too much.
fn extent<'a>(objects: impl Iterator<Item = &'a Element>, ctx: &RenderCtx) -> Result<Option<Area>, ()> {
    let mut all = None;
    for e in objects.filter(|e| e.visible && e.opacity > 0.0 && e.deep_bounds(ctx).is_some()) {
        let (x, y, w, h) = e.full_region(ctx).ok_or(())?;
        all = union(all, Some((x, y, x + i64::from(w), y + i64::from(h))));
    }
    match all {
        Some((l, t, r, b)) if (r - l).saturating_mul(b - t) > MAX_PIXELS => Err(()),
        _ => Ok(all),
    }
}

/// The objects drawn as one picture, cut to what it holds. `Err` as [`extent`]; `Ok(None)`: nothing.
fn draw(objects: &[Element], ctx: &RenderCtx) -> Result<Option<Bitmap>, ()> {
    let Some((l, t, r, b)) = extent(objects.iter(), ctx)? else { return Ok(None) };
    let mut image = RgbaImage::new((r - l) as u32, (b - t) as u32, Rgba::TRANSPARENT);
    objects.iter().for_each(|e| e.render_onto(&mut image, l, t, ctx));
    Ok(trimmed(Bitmap { x: l, y: t, image }))
}

/// `b` cut to its pixels; `None` without any.
fn trimmed(b: Bitmap) -> Option<Bitmap> {
    b.image.content_rect()?;
    let (image, dx, dy) = b.image.trimmed();
    Some(Bitmap { x: b.x + dx, y: b.y + dy, image })
}

/// What a Bitmap symbol with `art` shows: the erased area taken out, the paint over it. `None`: it
/// can't be drawn as one picture (too big).
pub(crate) fn picture(art: &[Element], retouch: &Retouch, ctx: &RenderCtx) -> Option<Option<Bitmap>> {
    let mut base = draw(art, ctx).ok()?;
    if let (Some(b), Some(gone)) = (&mut base, retouch.erased_bitmap()) {
        let (dx, dy, w) = (b.x - gone.x, b.y - gone.y, i64::from(b.image.width()));
        for (i, p) in b.image.pixels_mut().iter_mut().enumerate().filter(|(_, p)| p.a > 0) {
            let (x, y) = (i as i64 % w + dx, i as i64 / w + dy);
            p.a = left_of(p.a, gone.image.get(x, y).map_or(0, |g| g.a));
        }
    }
    let Some(paint) = &retouch.paint else { return Some(base.and_then(trimmed)) };
    let under = base.map(|b| Element::new(ElementKind::Bitmap(b)));
    let both: Vec<Element> = under.into_iter().chain([paint.clone()]).collect();
    draw(&both, ctx).ok()
}

/// What is left of alpha `a` with `gone` of it erased.
fn left_of(a: u8, gone: u8) -> u8 {
    div255(u32::from(a) * u32::from(255 - gone))
}

/// The matrix a Bitmap symbol's picture is drawn by. Its place is rounded to whole pixels as a
/// whole, and the picture then goes exactly where the matrix says: Fireworks' way, which rounds the
/// place and the size of the picture itself, would shift all of it when painting makes it bigger.
pub fn drawn_matrix(matrix: &Affine, placing: &Placing) -> Affine {
    if *placing == Placing::Exact || !matrix.is_affine() {
        return *matrix;
    }
    let (dx, dy) = placing.off_grid(matrix);
    let whole = |v: f64, off: f64| (v - off + 0.5 + 1e-6).floor() + off;
    Affine { e: whole(matrix.e, dx), f: whole(matrix.f, dy), ..*matrix }
}

impl Symbol {
    /// The symbol's own objects shown in `frame`, bottom to top.
    pub(crate) fn art(&self, frame: usize) -> Vec<Element> {
        let shown = self.layers.iter().filter(|l| l.visible_in(frame) && !l.web);
        shown.flat_map(|l| l.elements(frame).iter().cloned()).collect()
    }

    /// The symbol's layers with what was painted and erased made of ordinary objects, as Fireworks
    /// and Break Apart take them: the art behind bitmap masks, a Painting layer over it. With `file`
    /// also what only FireCraft reads: marks on those masks and the erased area as it is, hidden.
    pub fn plain_layers(&self, ctx: &RenderCtx, file: bool) -> Vec<Layer> {
        self.plain_layers_with(ctx, file, 0)
    }

    /// [`plain_layers`](Self::plain_layers), the masks `room` pixels bigger than what is behind them.
    fn plain_layers_with(&self, ctx: &RenderCtx, file: bool, room: i64) -> Vec<Layer> {
        let mut layers = self.layers.clone();
        if !self.has_painting() {
            return layers;
        }
        if let Some(gone) = self.retouch.erased_bitmap() {
            for l in layers.iter_mut().filter(|l| !l.web) {
                for cell in &mut l.cells {
                    *cell = masked(std::mem::take(cell), gone, ctx, (file, room));
                }
            }
        }
        let mut l = self.retouch.layer();
        l.raw = None;
        l.locked = false;
        if file {
            l.cells = vec![[self.erased_for_file()].into_iter().chain(self.retouch.paint.clone()).collect()];
        } else {
            l.cells.iter_mut().for_each(|c| c.retain(|e| e.visible));
        }
        let at = layers.iter().position(|l| l.web).unwrap_or(layers.len());
        layers.insert(at, l);
        layers
    }

    /// The objects of [`plain_layers`](Self::plain_layers) shown in `frame`, the masks `room` bigger.
    pub(crate) fn plain_objects(&self, frame: usize, ctx: &RenderCtx, room: i64) -> Vec<Element> {
        let layers = self.plain_layers_with(ctx, false, room);
        let shown = layers.iter().filter(|l| l.visible_in(frame) && !l.web);
        shown.flat_map(|l| l.elements(frame).iter().cloned()).collect()
    }
}

pub(crate) fn is_wrapped(raw: &Option<Node>) -> bool {
    raw.as_ref().is_some_and(|r| r.is("GRP") && r.int_of(MARK).is_some())
}

pub(crate) fn is_wrapper(e: &Element) -> bool {
    matches!(e.kind, ElementKind::Masked { .. }) && is_wrapped(&e.raw)
}

/// How much of the art `gone` leaves at (`x`, `y`): the gray of its mask there.
pub(crate) fn left_by(gone: &Bitmap, x: i64, y: i64) -> u8 {
    255 - gone.image.get(x - gone.x, y - gone.y).map_or(0, |g| g.a)
}

/// `objects` behind grayscale bitmap masks (one for each run in the same sublayer) that hide what
/// `gone` erased, `room` pixels bigger than both.
fn masked(objects: Vec<Element>, gone: &Bitmap, ctx: &RenderCtx, (mark, room): (bool, i64)) -> Vec<Element> {
    let mut runs: Vec<Vec<Element>> = Vec::new();
    for e in objects {
        match runs.last_mut() {
            Some(run) if run.last().is_some_and(|l| l.place == e.place) => run.push(e),
            _ => runs.push(vec![e]),
        }
    }
    let wrap = |content: Vec<Element>| {
        // Outside a mask nothing shows: it covers all the objects.
        let reach = extent(content.iter(), ctx).unwrap_or_else(|()| {
            let known = content.iter().filter_map(|e| e.visual_bounds(ctx));
            known.fold(None, |a, (x, y, w, h)| {
                let near = |v: f64| v.clamp(-1e5, 1e5);
                let b = (near(x).floor(), near(y).floor(), near(x + w).ceil(), near(y + h).ceil());
                union(a, Some((b.0 as i64, b.1 as i64, b.2 as i64, b.3 as i64)))
            })
        });
        // (The erased area reaches past them.)
        let (l, t, r, b) = reach.unwrap_or((0, 0, 1, 1));
        let (l, t, r, b) = (l - room, t - room, r + room, b + room);
        let mut image = RgbaImage::new((r - l) as u32, (b - t) as u32, Rgba::WHITE);
        let w = r - l;
        for (i, p) in image.pixels_mut().iter_mut().enumerate() {
            let v = left_by(gone, i as i64 % w + l, i as i64 / w + t);
            *p = Rgba::new(v, v, v, 255);
        }
        let place = content.first().and_then(|e| e.place);
        // Fireworks MX applies a mask over a lone bitmap twice, but not over a group with one in it
        // (docs/behavior/masks.md).
        let lone = mark && matches!(content.as_slice(), [Element { kind: ElementKind::Bitmap(_), .. }]);
        let content = if lone {
            let mut g = Element::new(ElementKind::Group(content));
            g.raw = Some(Node::vector("GRP", vec![Node::int(MARK, 1), Node::int("GRT", 0)]));
            vec![g]
        } else {
            content
        };
        let mut e = Element::new(ElementKind::Masked {
            content,
            mask: Box::new(Element::new(ElementKind::Bitmap(Bitmap { x: l, y: t, image }))),
            mode: MaskMode::Grayscale,
            cache: None,
            cache_key: 0,
            flags: MaskFlags::default(),
        });
        e.place = place;
        e.raw = mark.then(|| Node::vector("GRP", vec![Node::int(MARK, 1)]));
        e
    };
    runs.into_iter().map(wrap).collect()
}

/// Give the pixels of `image` (its top-left at `at` in the others) that are as in `before` those of `rest`.
pub fn unchanged_from(image: &mut RgbaImage, at: (i64, i64), before: &RgbaImage, rest: &RgbaImage) {
    let w = i64::from(image.width()).max(1);
    for (i, p) in image.pixels_mut().iter_mut().enumerate() {
        let (x, y) = (i as i64 % w + at.0, i as i64 / w + at.1);
        if let (Some(b), Some(r)) = (before.get(x, y), rest.get(x, y))
            && *p == b
        {
            *p = r;
        }
    }
}

/// How a stroke goes into a Bitmap symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Over what is painted already; the art under it stays as it is.
    Over,
    /// The same with Preserve Transparency: only where the picture has pixels, whose opacity stays.
    /// (Under see-through ones the art goes as far as the paint takes its place.)
    Keep,
    /// The pixels it changes come out as given: painted over the art, which is erased under them
    /// where they are see-through; or, where a pixel only gets fainter, erased. For the Erase blend
    /// mode and for what is made from the picture (Content-Aware Fill).
    Replace,
    /// Erased: the paint fades, and so does the art under it.
    Erase,
}

/// The pixels of a stroke on a Bitmap symbol, all in one buffer in symbol space.
#[derive(Clone, Debug)]
pub struct Work {
    pub way: Way,
    /// Symbol position of the buffer's top-left pixel.
    pub origin: (i64, i64),
    /// The art, nothing erased.
    art: RgbaImage,
    /// The paint and the erased amount before the stroke, and now.
    paint: RgbaImage,
    gone: Vec<u8>,
    now: (RgbaImage, Vec<u8>),
    /// The picture before the stroke, and now.
    before: RgbaImage,
    flat: RgbaImage,
    /// How the paint lies on the art.
    look: (u8, BlendMode),
    math: ColorMath,
    /// Where the picture has pixels, in the buffer.
    held: Option<Area>,
    /// The art's own pixels in the buffer and [`NEAR`] around them: as far as erasing is kept.
    near: Area,
    /// What was erased follows the art's shape: it goes on beside it ([`beside_art`](Self::beside_art)).
    shaped: bool,
}

/// How far around the art (and, for what follows its shape, into the gaps in it) the erased area goes.
/// Nothing is there at the symbol's resolution, but text and paths drawn at another size reach past
/// their pixels here, and a smaller picture mixes the mask's with those around.
const NEAR: i64 = 8;

impl Work {
    /// The buffer for a stroke on `sym` (its frame `frame`), whose instance `to_canvas` draws, reaching
    /// over a canvas of size `canvas` as far as that isn't too big and lies in front of a
    /// perspective's horizon. `None`: the symbol is too big to paint on, or not all in front.
    pub fn new(sym: &Symbol, frame: usize, to_canvas: &Route, canvas: (u32, u32), way: Way, ctx: &RenderCtx) -> Option<Work> {
        let art = draw(&sym.art(frame), ctx).ok()?;
        let r = &sym.retouch;
        let own = [art.as_ref(), r.paint_bitmap(), r.erased_bitmap()];
        let own = own.into_iter().fold(None, |a, b| union(a, b.map(area_of)));
        // (An empty symbol: its middle.)
        let around = own.unwrap_or((0, 0, 0, 0));
        // (All of the canvas can lie beyond the horizon.)
        let mut canvas = to_canvas.canvas_box(around, canvas).or(own)?;
        if !to_canvas.is_affine() {
            canvas = to_canvas.in_front(around, union(own, Some(canvas))?)?;
        }
        let (l, t, rr, b) = room(own, canvas);
        let (w, h) = (rr - l, b - t);
        if w <= 0 || h <= 0 || w.saturating_mul(h) > MAX_PIXELS + MAX_PIXELS / 2 {
            return None;
        }
        let laid = |b: Option<&Bitmap>| {
            let mut image = RgbaImage::new(w as u32, h as u32, Rgba::TRANSPARENT);
            if let Some(b) = b {
                image.copy_from(&b.image, b.x - l, b.y - t);
            }
            image
        };
        let paint = laid(r.paint_bitmap());
        let gone: Vec<u8> = laid(r.erased_bitmap()).pixels().iter().map(|p| p.a).collect();
        let look = r.paint.as_ref().map_or((255, BlendMode::Normal), |p| (p.opacity_byte(), p.blend));
        // On paint that is itself see-through or blended, a pixel can't be put as it comes out: the
        // paint then becomes what it looks like.
        let plain = (255, BlendMode::Normal);
        let settle = way == Way::Replace && look != plain;
        let empty = RgbaImage::new(1, 1, Rgba::TRANSPARENT);
        let mut work = Work {
            way,
            origin: (l, t),
            art: laid(art.as_ref()),
            now: (paint.clone(), gone.clone()),
            paint,
            gone,
            before: empty.clone(),
            flat: empty,
            look,
            math: ctx.math,
            held: None,
            near: (0, 0, 0, 0),
            shaped: way == Way::Replace,
        };
        if let Some((x, y, aw, ah)) = work.art.content_rect() {
            let (x, y) = (i64::from(x), i64::from(y));
            let (r, b) = (x + i64::from(aw) + NEAR, y + i64::from(ah) + NEAR);
            work.near = ((x - NEAR).max(0), (y - NEAR).max(0), r.min(w), b.min(h));
        }
        work.flat = work.compose((0, 0, w, h));
        if settle {
            for ((p, g), shown) in work.paint.pixels_mut().iter_mut().zip(&mut work.gone).zip(work.flat.pixels()) {
                if p.a > 0 {
                    *p = *shown;
                    *g = if shown.a == 255 { *g } else { 255 };
                }
            }
            work.now = (work.paint.clone(), work.gone.clone());
            work.look = plain;
        }
        work.before = work.flat.clone();
        work.held = work.flat.content_rect().map(|(x, y, w, h)| {
            let (x, y) = (i64::from(x), i64::from(y));
            (x, y, x + i64::from(w), y + i64::from(h))
        });
        Some(work)
    }

    pub fn size(&self) -> (u32, u32) {
        (self.art.width(), self.art.height())
    }

    /// The picture as it was before the stroke.
    pub fn before(&self) -> &RgbaImage {
        &self.before
    }

    /// What the stroke is drawn onto: the paint alone, or the picture.
    pub fn base(&self) -> &RgbaImage {
        if matches!(self.way, Way::Over | Way::Keep) { &self.paint } else { &self.before }
    }

    /// How much of the art's pixel `at` isn't shown.
    fn hidden(&self, at: usize) -> u8 {
        self.now.1.get(at).copied().unwrap_or(0)
    }

    /// The picture in `area` of the buffer, from the art, the erased amount and the paint now.
    fn compose(&self, (l, t, r, b): Area) -> RgbaImage {
        let (w, h) = ((r - l).max(0) as u32, (b - t).max(0) as u32);
        let mut out = RgbaImage::new(w, h, Rgba::TRANSPARENT);
        out.copy_from(&self.art, -l, -t);
        let (aw, bw) = (i64::from(w).max(1), i64::from(self.art.width()));
        for (i, p) in out.pixels_mut().iter_mut().enumerate().filter(|(_, p)| p.a > 0) {
            let at = (t + i as i64 / aw) * bw + l + i as i64 % aw;
            p.a = left_of(p.a, self.hidden(at as usize));
        }
        let mut paint = RgbaImage::new(w, h, Rgba::TRANSPARENT);
        paint.copy_from(&self.now.0, -l, -t);
        out.draw_blend_at(&paint, (0, 0), (0, 0), self.look.0, self.look.1, self.math);
        out
    }

    /// The stroke came out as `part` in `area` of the buffer (drawn onto [`base`](Self::base)).
    pub fn paint(&mut self, area: Area, part: &RgbaImage) {
        let (l, t, r, _) = area;
        if self.way == Way::Over {
            self.now.0.copy_from(part, l, t);
        } else {
            let (aw, bw) = ((r - l).max(1), i64::from(self.art.width()));
            let mut paint = part.clone();
            for (i, p) in paint.pixels_mut().iter_mut().enumerate() {
                let (x, y) = (l + i as i64 % aw, t + i as i64 / aw);
                let at = (y * bw + x) as usize;
                let was = self.before.get(x, y).unwrap_or(Rgba::TRANSPARENT);
                let old = self.paint.get(x, y).unwrap_or(Rgba::TRANSPARENT);
                let gone = self.gone.get(at).copied().unwrap_or(0);
                if self.way == Way::Keep {
                    let (kept, hidden) = self.kept((x, y), old, *p, gone);
                    *p = kept;
                    if let Some(g) = self.now.1.get_mut(at) {
                        *g = hidden;
                    }
                    continue;
                }
                let fainter = p.a < was.a && (p.a == 0 || (p.r, p.g, p.b) == (was.r, was.g, was.b));
                let hidden = if was == *p || was.a == 0 && p.a == 0 {
                    *p = old;
                    gone
                } else if fainter {
                    let e = 1.0 - f64::from(p.a) / f64::from(was.a);
                    let (paint, hidden) = self.faded((x, y), old, gone, e);
                    *p = paint;
                    hidden
                } else if p.a == 255 {
                    gone
                } else {
                    255
                };
                if let Some(g) = self.now.1.get_mut(at) {
                    *g = hidden;
                }
            }
            self.now.0.copy_from(&paint, l, t);
        }
        self.refresh(area);
    }

    /// Preserve Transparency: the buffer's pixel (x, y), its paint `old` having become `new`, with
    /// the picture as opaque there as it was. Returns its paint and how much of the art is gone,
    /// `gone` before.
    ///
    /// Painted over, a picture of opacity `a` would get opacity `b`; all of it fades by `a / b`.
    /// Where it was opaque that is nothing: the paint is just the stroke's, the art is left alone.
    fn kept(&self, (x, y): (i64, i64), old: Rgba, mut new: Rgba, gone: u8) -> (Rgba, u8) {
        if new == old {
            return (old, gone);
        }
        let look = f64::from(self.look.0) / 255.0;
        let art = self.art.get(x, y).map_or(0.0, |p| f64::from(p.a) / 255.0);
        let shown = art * (1.0 - f64::from(gone) / 255.0);
        let with = |paint: u8| {
            let p = f64::from(paint) / 255.0 * look;
            p + shown * (1.0 - p)
        };
        let (a, b) = (with(old.a), with(new.a));
        if a <= 0.0 || b <= 0.0 {
            return (old, gone);
        }
        if a >= b {
            return (new, gone);
        }
        new.a = (f64::from(new.a) * a / b).round() as u8;
        if new.a == 0 {
            return (old, gone);
        }
        let p = f64::from(new.a) / 255.0 * look;
        // What is left of the art fills up to the opacity there was.
        let room = art * (1.0 - p);
        if room <= 0.0 {
            return (new, gone);
        }
        let left = ((a - p) / room).clamp(0.0, 1.0);
        (new, gone.max(255 - (left * 255.0).round() as u8))
    }

    /// The buffer's pixel (x, y) with `e` (0 to 1) of it erased: its paint `px` and how much of the art
    /// is gone, `gone` before.
    ///
    /// The picture there fades by that much. Fading the paint alone would let the art under it
    /// through, so the art goes further: what is left of it is `m (1-e)(1-p) / (1 - (1-e)p)`, `p`
    /// the paint's alpha, `m` what was left and `e` the cover. The picture's alpha is then
    /// `(1-e)` of what it was, its color the same, whatever the art's alpha.
    fn faded(&self, (x, y): (i64, i64), mut px: Rgba, gone: u8, e: f64) -> (Rgba, u8) {
        if e <= 0.0 {
            return (px, gone);
        }
        let p = f64::from(px.a) / 255.0 * f64::from(self.look.0) / 255.0;
        let m = 1.0 - f64::from(gone) / 255.0;
        let left = if e >= 1.0 { 0.0 } else { m * (1.0 - e) * (1.0 - p) / (1.0 - (1.0 - e) * p) };
        px.a = (f64::from(px.a) * (1.0 - e)).round() as u8;
        if px.a == 0 {
            px = Rgba::TRANSPARENT;
        }
        // All of the stroke, the gaps in the art too (NEAR), but not the empty room far from it.
        let (l, t, r, b) = self.near;
        let near = (l..r).contains(&x) && (t..b).contains(&y);
        (px, if near { 255 - (left * 255.0).round() as u8 } else { gone })
    }

    /// Erase what `mask` (of the buffer's size) selects.
    pub fn erase_mask(&mut self, mask: &Mask) {
        let Some((l, t, w, h)) = mask.bounds() else { return };
        let (l, t) = (i64::from(l), i64::from(t));
        let area = (l, t, l + i64::from(w), t + i64::from(h));
        // (The Magic Wand's follows the art.)
        self.shaped = true;
        self.erase(area, |x, y| f64::from(mask.get(x, y)) / 255.0);
    }

    /// Erase `area`: `cover` says how much of the buffer's pixel (x, y) goes, 0 to 1.
    pub fn erase(&mut self, area: Area, cover: impl Fn(i64, i64) -> f64) {
        let (l, t, r, b) = area;
        let bw = i64::from(self.art.width());
        let mut paint = RgbaImage::new((r - l).max(0) as u32, (b - t).max(0) as u32, Rgba::TRANSPARENT);
        paint.copy_from(&self.paint, -l, -t);
        let aw = (r - l).max(1);
        for (i, px) in paint.pixels_mut().iter_mut().enumerate() {
            let (x, y) = (l + i as i64 % aw, t + i as i64 / aw);
            let at = (y * bw + x) as usize;
            let gone = self.gone.get(at).copied().unwrap_or(0);
            let (faded, hidden) = self.faded((x, y), *px, gone, cover(x, y).clamp(0.0, 1.0));
            *px = faded;
            if let Some(now) = self.now.1.get_mut(at) {
                *now = hidden;
            }
        }
        self.now.0.copy_from(&paint, l, t);
        self.refresh(area);
    }

    fn refresh(&mut self, area: Area) {
        let part = self.compose(area);
        if let Some((x, y, w, h)) = part.content_rect() {
            let (x, y) = (area.0 + i64::from(x), area.1 + i64::from(y));
            self.held = union(self.held, Some((x, y, x + i64::from(w), y + i64::from(h))));
        }
        self.flat.copy_from(&part, area.0, area.1);
    }

    /// Whether the stroke changed anything: erasing does only on the art or right beside it.
    pub fn changed(&self) -> bool {
        let bw = i64::from(self.art.width()).max(1);
        let on_art = |i: usize| {
            let (x, y) = (i as i64 % bw, i as i64 / bw);
            (y - 1..=y + 1).any(|y| (x - 1..=x + 1).any(|x| self.art.get(x, y).is_some_and(|p| p.a > 0)))
        };
        let erased = || self.now.1.iter().zip(&self.gone).enumerate().any(|(i, (now, was))| now != was && on_art(i));
        self.now.0 != self.paint || erased()
    }

    /// The erased amounts now. If what was erased follows the art's shape, the empty pixels beside the
    /// art (up to [`NEAR`]) that have none get the mean of those next to them, one row of pixels at a time.
    fn beside_art(&self) -> Vec<u8> {
        let mut gone = self.now.1.clone();
        let bw = i64::from(self.art.width()).max(1);
        // Around what this stroke erased only: the art can be large.
        let new = self.now.1.iter().zip(&self.gone).enumerate().filter(|(_, (now, was))| now != was);
        let new = new.fold(None, |a, (i, _)| {
            let (x, y) = (i as i64 % bw, i as i64 / bw);
            union(a, Some((x, y, x + 1, y + 1)))
        });
        let Some(new) = new.filter(|_| self.shaped) else { return gone };
        let near = self.near;
        let (l, t) = ((new.0 - NEAR).max(near.0), (new.1 - NEAR).max(near.1));
        let (r, b) = ((new.2 + NEAR).min(near.2), (new.3 + NEAR).min(near.3));
        let at = |x: i64, y: i64| (y * bw + x) as usize;
        let mut known: Vec<bool> = self.art.pixels().iter().map(|p| p.a > 0).collect();
        for _ in 0..NEAR {
            let mut found = Vec::new();
            for y in t..b {
                for x in (l..r).filter(|&x| !known.get(at(x, y)).copied().unwrap_or(true)) {
                    let (mut sum, mut n) = (0, 0);
                    for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                        let inside = (l..r).contains(&nx) && (t..b).contains(&ny);
                        if inside && known.get(at(nx, ny)).copied().unwrap_or(false) {
                            sum += u32::from(gone.get(at(nx, ny)).copied().unwrap_or(0));
                            n += 1;
                        }
                    }
                    if let Some(mean) = (sum + n / 2).checked_div(n) {
                        found.push((at(x, y), mean as u8));
                    }
                }
            }
            for (i, v) in found {
                if let (Some(g), Some(k)) = (gone.get_mut(i), known.get_mut(i)) {
                    (*g, *k) = ((*g).max(v), true);
                }
            }
        }
        gone
    }

    /// Write the stroke into the symbol's `retouch`.
    pub fn store(&self, retouch: &mut Retouch) {
        let (l, t) = self.origin;
        retouch.set_paint(trimmed(Bitmap { x: l, y: t, image: self.now.0.clone() }));
        // (Hidden in the Symbol Editor, it shows again once painted on.)
        if let Some(p) = &mut retouch.paint {
            p.visible = true;
            if self.look == (255, BlendMode::Normal) {
                (p.opacity, p.blend) = (100.0, BlendMode::Normal);
            }
        }
        let mut gone = RgbaImage::new(self.art.width(), self.art.height(), Rgba::TRANSPARENT);
        for (p, g) in gone.pixels_mut().iter_mut().zip(&self.beside_art()).filter(|(_, g)| **g > 0) {
            *p = Rgba { a: *g, ..ERASED_COLOR };
        }
        retouch.set_erased(trimmed(Bitmap { x: l, y: t, image: gone }));
    }

    /// The part of the buffer the picture has pixels in.
    pub fn held(&self) -> Option<Area> {
        self.held
    }

    /// The picture now as `route` puts it on the canvas, within `window`. In a perspective without a
    /// `method` it's warped as the document draws such instances. `nearest`: slices take pixels as they
    /// are (Interpolation: Nearest Neighbor).
    pub fn on_canvas(&self, route: &Route, method: Option<Resample>, nearest: bool, window: Area) -> Option<Bitmap> {
        let (l, t, r, b) = self.held?;
        // Cut as the finished picture will be: its edges stay as sharp.
        let mut image = RgbaImage::new((r - l) as u32, (b - t) as u32, Rgba::TRANSPARENT);
        image.copy_from(&self.flat, -l, -t);
        let mut at = (self.origin.0 + l, self.origin.1 + t);
        if let Some(maps) = route.slices() {
            let whole = Bitmap { x: at.0, y: at.1, image };
            let flat = whole.sliced(maps, route.flat_part(window), nearest)?;
            (image, at) = (flat.image, (flat.x, flat.y));
        }
        let matrix = route.rest();
        let Some(method) = method else {
            let size = ((window.2 - window.0).max(0) as u32, (window.3 - window.1).max(0) as u32);
            let image = crate::element::warp_pixels(&image, at, matrix, 1.0, (window.0, window.1, size.0, size.1))?;
            return Some(Bitmap { x: window.0, y: window.1, image });
        };
        let (image, x, y) = transform_image_in(&image, at.0, at.1, matrix, method, Some(window))?;
        Some(Bitmap { x, y, image })
    }
}

/// The room for a stroke: the picture's own area and as much of the canvas around it as fits.
fn room(own: Option<Area>, canvas: Area) -> Area {
    const ROOM: i64 = 16_000_000;
    let all = union(own, Some(canvas)).unwrap_or(canvas);
    let pixels = |a: Area| (a.2 - a.0).saturating_mul(a.3 - a.1);
    if pixels(all) <= ROOM {
        return all;
    }
    let c = ((canvas.0 + canvas.2) / 2, (canvas.1 + canvas.3) / 2);
    let own = own.unwrap_or((c.0, c.1, c.0, c.1));
    let grown = |g: i64| {
        let a = (own.0 - g, own.1 - g, own.2 + g, own.3 + g);
        (a.0.max(all.0), a.1.max(all.1), a.2.min(all.2), a.3.min(all.3))
    };
    // The most room around the picture that keeps the buffer small enough.
    let (mut lo, mut hi) = (0, 1 << 20);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if pixels(grown(mid)) <= ROOM { lo = mid } else { hi = mid }
    }
    grown(lo)
}

/// The pixel selection `mask` (its top-left at canvas `at`) as a buffer in symbol space sees it:
/// `size` pixels from `origin`, each asking the canvas pixel its middle is on.
pub fn mask_in_symbol(mask: &Mask, at: (i64, i64), to_canvas: impl Fn(f64, f64) -> (f64, f64), origin: (i64, i64), size: (u32, u32)) -> Mask {
    let mut out = Mask::new(size.0, size.1);
    let w = i64::from(size.0).max(1);
    for (i, v) in out.data_mut().iter_mut().enumerate() {
        let (x, y) = (origin.0 + i as i64 % w, origin.1 + i as i64 / w);
        let (cx, cy) = to_canvas(x as f64 + 0.5, y as f64 + 0.5);
        *v = mask.get(cx.floor() as i64 - at.0, cy.floor() as i64 - at.1);
    }
    out
}
