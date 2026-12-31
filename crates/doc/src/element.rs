//! Document elements (Fireworks "objects").

use firecraft_fwpng::Node;
use firecraft_raster::effects::Effect;
use firecraft_raster::gradient::Gradient;
use firecraft_raster::nine::{AxisMap, resample, resample_averaged};

use crate::nine_classic::{Axis, Classic};
use firecraft_raster::path::{Pt, fill_feathered_from, flatten_cubic};
use firecraft_raster::pattern::{PatternFill, web_dither_at};
use firecraft_raster::transform::{
    Outline,
    Affine, Resample, sample, transform_image_in, transform_image_with, transform_instance_image,
};
use firecraft_raster::{BlendMode, Rgba, RgbaImage};

use crate::route::Route;
use crate::{MAX_SYMBOL_DEPTH, RenderCtx};

/// A bitmap object. Pixels are in canvas coordinates starting at (`x`, `y`).
#[derive(Clone, Debug, PartialEq)]
pub struct Bitmap {
    pub x: i64,
    pub y: i64,
    pub image: RgbaImage,
}

/// One bezier anchor. Control points are kept *relative* to the anchor here; Fireworks stores
/// them as absolute coordinates (`XPCf/YPCf` predecessor, `XSCf/YSCf` successor) and omits a
/// control point that coincides with its anchor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BezierPoint {
    pub x: f64,
    pub y: f64,
    pub pred: (f64, f64),
    pub succ: (f64, f64),
}

impl BezierPoint {
    pub fn corner(x: f64, y: f64) -> Self {
        Self {
            x,
            y,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contour {
    pub points: Vec<BezierPoint>,
    pub closed: bool,
}

impl Contour {
    /// Flatten to a polyline in canvas pixels, offset by (`ox`, `oy`).
    pub fn flatten(&self, ox: f64, oy: f64) -> Vec<Pt> {
        let mut out = Vec::new();
        let Some(first) = self.points.first() else {
            return out;
        };
        out.push((first.x + ox, first.y + oy));
        let n = self.points.len();
        let segs = if self.closed { n } else { n.saturating_sub(1) };
        for i in 0..segs {
            let (Some(a), Some(b)) = (self.points.get(i), self.points.get((i + 1) % n)) else {
                break;
            };
            flatten_cubic(
                (a.x + ox, a.y + oy),
                (a.x + a.succ.0 + ox, a.y + a.succ.1 + oy),
                (b.x + b.pred.0 + ox, b.y + b.pred.1 + oy),
                (b.x + ox, b.y + oy),
                &mut out,
            );
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fill {
    pub color: Rgba,
    /// Fireworks fill category, e.g. "fc_Solid", "fc_Linear".
    pub category: String,
    pub anti_alias: bool,
    /// Feathered edge: its radius in pixels (`FEFi`), 0 for none.
    pub feather: u16,
    /// Gradient fills (handles in canvas coordinates); `None` for solid fills.
    pub gradient: Option<Gradient>,
    /// Pattern fills (`fc_Pattern`).
    pub pattern: Option<PatternFill>,
    /// Web Dither fills (`fc_WebDither`, `FD1i`..`FD4i`): the 2 x 2 tile, by rows.
    pub dither: Option<[Rgba; 4]>,
    /// Web Dither's Transparent option (`FDTb`): every other pixel is left empty.
    pub dither_transparent: bool,
    /// The fill's texture (`TXFv`; Fireworks keeps one on every path, "Grain" by default).
    pub texture: Option<Texture>,
    /// Texture amount in per mille (`FTBi` in the fill preset).
    pub texture_amount: u16,
    /// "Transparent" (`FSMi` 1): the texture takes coverage away; otherwise (`FSMi` 2) it
    /// lightens the colour.
    pub texture_transparent: bool,
}

impl Fill {
    /// The fill's handles (gradients and patterns), canvas coordinates.
    pub fn handles_mut(&mut self) -> Vec<&mut (f64, f64)> {
        match (&mut self.gradient, &mut self.pattern) {
            (Some(g), _) => vec![&mut g.start, &mut g.end, &mut g.side],
            (_, Some(p)) => vec![&mut p.start, &mut p.end, &mut p.side],
            _ => Vec::new(),
        }
    }
}

/// What happens to an object's Live Effect values in a transform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectValues {
    /// They scale and turn with it ([`scale_effects`](crate::effects::scale_effects)).
    Scale,
    /// Only those Fireworks itself scales do.
    Fireworks,
    Keep,
}

/// What a transform does to an object's attributes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attributes {
    pub effects: EffectValues,
    /// Stroke widths scale.
    pub strokes: bool,
    /// Gradient and pattern handles and the texture origin follow the object.
    pub fills: bool,
    /// Textures scale and turn with the object instead of only moving ([`crate::texture`]).
    pub textures: bool,
    /// Bitmaps in symbol instances show the exact place and size, fractions included, and go on
    /// doing so ([`Placing::Exact`]): Ctrl with the Scale tool. (Bitmaps themselves always do.)
    pub exact: bool,
}

impl Attributes {
    /// Fireworks MX's Scale Attributes (the default): strokes and fills follow the object, and
    /// effect values scale and turn with it.
    pub const SCALE: Attributes =
        Attributes { effects: EffectValues::Scale, strokes: true, fills: true, textures: false, exact: false };
    /// Preferences > Scale strokes and effects off: stroke widths and effect values stay, fills
    /// and textures follow the object.
    pub const KEEP_STROKES: Attributes =
        Attributes { effects: EffectValues::Keep, strokes: false, ..Attributes::SCALE };
    /// Scale Attributes off in Numeric Transform, as Fireworks MX does it: stroke widths, fill
    /// handles, texture origins and effect values stay as they were (measured: a 50% scale or a
    /// 90° turn without it keeps an 8 px stroke, a gradient's handles in place on the canvas and a
    /// 10 px shadow).
    pub const KEEP: Attributes = Attributes { fills: false, ..Attributes::KEEP_STROKES };
    /// A symbol's contents drawn through its instance's matrix: as `SCALE`, but only the effects
    /// Fireworks itself scales, so its files look the same here (measured: at 50%, a symbol's
    /// Drop Shadow halves; its Motion Trail in MX and PS Live Effects in CS6 keep their size).
    pub const INSTANCE: Attributes = Attributes { effects: EffectValues::Fireworks, ..Attributes::SCALE };
    /// Drawing at another scale: strokes and fills follow, effect values are left for the caller
    /// to scale exactly.
    pub const DRAWN: Attributes = Attributes { effects: EffectValues::Keep, ..Attributes::SCALE };

    /// With textures scaled or not.
    pub const fn with_textures(self, textures: bool) -> Attributes {
        Attributes { textures, ..self }
    }

    /// With instances' bitmaps at their exact place and size or not.
    pub const fn with_exact(self, exact: bool) -> Attributes {
        Attributes { exact, ..self }
    }
}

/// Below this much perspective Fireworks MX still treats an instance's matrix as a plain scale
/// (measured: 0.00001 scales strokes, 0.0002 doesn't; the value between is a choice).
const MX_PERSPECTIVE_THRESHOLD: f64 = 5e-5;

/// Map `e` through an instance's matrix as Fireworks MX does: strokes scale with a plain matrix
/// but keep their width in perspective (measured on Confetti strokes at 50% and 100%).
fn map_instance_child(e: &mut Element, matrix: &Affine, method: Resample, exact: bool) {
    fn widths(e: &Element, out: &mut Vec<f64>) {
        match &e.kind {
            ElementKind::Path(p) => out.push(p.stroke.as_ref().map_or(0.0, |s| s.diameter)),
            ElementKind::Group(c) => c.iter().for_each(|x| widths(x, out)),
            _ => {}
        }
    }
    fn restore(e: &mut Element, it: &mut std::vec::IntoIter<f64>) {
        match &mut e.kind {
            ElementKind::Path(p) => {
                let width = it.next().unwrap_or(1.0);
                if let Some(s) = &mut p.stroke {
                    s.diameter = width;
                }
            }
            ElementKind::Group(c) => c.iter_mut().for_each(|x| restore(x, it)),
            _ => {}
        }
    }
    let keep = matrix.g.abs() >= MX_PERSPECTIVE_THRESHOLD || matrix.h.abs() >= MX_PERSPECTIVE_THRESHOLD;
    let mut kept = Vec::new();
    if keep {
        widths(e, &mut kept);
    }
    // Bitmaps resampled with the Interpolation preference, as Fireworks MX draws them (Bicubic
    // by default; see `transform_instance_image`).
    e.transform_attrs(matrix, method, Attributes::INSTANCE.with_exact(exact));
    if keep {
        restore(e, &mut kept.into_iter());
    }
}

/// [`map_instance_child`] for an instance placed as `placing` says. Moved off whole pixels, its
/// bitmaps are scaled on them all the same (Fireworks MX's way), and the result moved by the rest.
fn map_placed_child(e: &mut Element, matrix: &Affine, placing: &Placing, method: Resample) {
    let (dx, dy) = placing.off_grid(matrix);
    let exact = *placing == Placing::Exact;
    // Any other way of drawing takes the matrix's exact place already.
    if (dx, dy) == (0.0, 0.0) || method != Resample::Bicubic || !matrix.is_affine() {
        return map_instance_child(e, matrix, method, exact);
    }
    map_instance_child(e, &Affine::translate(-dx, -dy).then(matrix), method, exact);
    e.transform_attrs(&Affine::translate(dx, dy), method, Attributes::SCALE);
}

/// Where `c`, a member of an instance's symbol, reaches once mapped onto the canvas by
/// `matrix` (affine): its strokes and effects at canvas size. A bitmap reaches its mapped box
/// (its pixels at most two beyond it, put on whole ones) and its effects' margin; a group without effects, its
/// members'; anything else is mapped as drawing it would map it.
fn mapped_reach(c: &Element, matrix: &Affine, inner: &RenderCtx) -> Option<(f64, f64, f64, f64)> {
    match &c.kind {
        ElementKind::Bitmap(b) => {
            let (x, y, w, h) =
                matrix.map_rect(b.x as f64, b.y as f64, f64::from(b.image.width()), f64::from(b.image.height()));
            // Its effects as the instance draws them (a copy shares the pixels).
            let mut drawn = c.clone();
            crate::effects::scale_fireworks_effects(&mut drawn.effects, matrix);
            let m = drawn.effect_margin() as f64 + 2.0;
            Some((x - m, y - m, w + 2.0 * m, h + 2.0 * m))
        }
        ElementKind::Group(children) if c.effects.iter().all(|e| !e.visible()) => {
            let (x, y, w, h) = union_rects(&mut children.iter().filter_map(|k| mapped_reach(k, matrix, inner)))?;
            Some((x - 1.0, y - 1.0, w + 2.0, h + 2.0))
        }
        _ => {
            let mut moved = c.clone();
            map_instance_child(&mut moved, matrix, inner.interpolation, false);
            moved.visual_bounds(inner)
        }
    }
}

/// Whether an element redraws faithfully at a larger scale: plain paths, whose fills, simple
/// strokes and resizable effects (colour adjustments, blurs, shadows, glows, bevels) can all be
/// drawn bigger. Textures, natural brushes and the plug-in effects change with scale.
fn redraws_at_any_scale(e: &Element) -> bool {
    let ElementKind::Path(p) = &e.kind else {
        return false;
    };
    let fill_ok = p.fill.as_ref().is_none_or(|f| f.texture_amount == 0);
    let stroke_ok = p.stroke.as_ref().is_none_or(|s| {
        s.brush
            .as_ref()
            .is_none_or(|b| b.int_of("BRT") != Some(0) && b.int_of("BTB").unwrap_or(0) == 0)
    });
    let effects_ok = e
        .effects
        .iter()
        .all(|x| x.effect.as_ref().is_none_or(|fx| fx.scaled(1.0).is_some()));
    effects_ok && fill_ok && stroke_ok
}

/// Whether `e`, of a symbol that was painted on, is the paint, or plain paths behind the mask of what was
/// erased.
fn is_painted_art(e: &Element, retouch: &crate::Retouch) -> bool {
    match &e.kind {
        ElementKind::Bitmap(_) => retouch.paint.as_ref().is_some_and(|p| p.id.number() == e.id.number()),
        ElementKind::Masked { content, .. } => e.effects.is_empty() && content.iter().all(redraws_at_any_scale),
        _ => false,
    }
}

/// The most a perspective matrix enlarges at the corners of a rectangle in front of its horizon.
fn max_stretch(matrix: &Affine, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> f64 {
    let side = matrix.i.signum();
    let in_front = |x: f64, y: f64| (matrix.g * x + matrix.h * y + matrix.i) * side > 0.0;
    let stretch = |x: f64, y: f64| {
        let p = matrix.apply(x, y);
        let (right, down) = (matrix.apply(x + 1.0, y), matrix.apply(x, y + 1.0));
        ((right.0 - p.0).hypot(right.1 - p.1)).max((down.0 - p.0).hypot(down.1 - p.1))
    };
    [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
        .into_iter()
        .filter(|(x, y)| in_front(*x, *y))
        .map(|(x, y)| stretch(x, y))
        .filter(|s| s.is_finite())
        .fold(1.0, f64::max)
}

/// How much larger than symbol space to draw so the most enlarged part of the instance has a
/// pixel for each pixel on screen: a whole number up to 32, within a budget of pixels, so a small
/// symbol can go as far as it needs and a large one at least as far as memory allows.
fn warp_detail(matrix: &Affine, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> f64 {
    let most = max_stretch(matrix, (x0, y0, x1, y1));
    let mut detail = most.ceil().clamp(1.0, 32.0);
    while detail > 1.0 && (x1 - x0) * (y1 - y0) * detail * detail > (1 << 24) as f64 {
        detail -= 1.0;
    }
    detail
}

/// The canvas rectangle (x0, y0, x1, y1) that `children` reach, effects and strokes included.
fn contents_extent(children: &[Element], inner: &RenderCtx) -> Option<(f64, f64, f64, f64)> {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for (rx, ry, rw, rh) in children.iter().filter_map(|c| c.full_region(inner)) {
            x0 = x0.min(rx as f64);
            y0 = y0.min(ry as f64);
            x1 = x1.max((rx + i64::from(rw)) as f64);
            y1 = y1.max((ry + i64::from(rh)) as f64);
        }
        (x0 <= x1).then_some((x0, y0, x1, y1))
}

/// Warps `flat` (its pixel (0, 0) at (`fx`, `fy`), drawn `detail` times enlarged) through `matrix`
/// into the output area (`ox`, `oy`, `w`, `h`). Each output pixel is mapped back; only points in front
/// of the horizon show.
pub(crate) fn warp_pixels(
    flat: &RgbaImage,
    (fx, fy): (i64, i64),
    matrix: &Affine,
    detail: f64,
    (ox, oy, w, h): (i64, i64, u32, u32),
) -> Option<RgbaImage> {
    // Inverse-map each output pixel; only points in front of the horizon (w > 0 on the
    // same side as the matrix's own w) are visible.
    let inv = matrix.invert()?;
    let side = matrix.i.signum();
    let texel = |u: f64, v: f64| {
        let (sx, sy) = inv.apply(u, v);
        (sx * detail - fx as f64 - 0.5, sy * detail - fy as f64 - 0.5)
    };
    let mut layer = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    if w == 0 || h == 0 {
        return Some(layer);
    }
    // (Two pixels to spare for blending at its edges.)
    let (x0, y0) = ((fx - 2) as f64 / detail, (fy - 2) as f64 / detail);
    let size = (f64::from(flat.width()) + 4.0, f64::from(flat.height()) + 4.0);
    let shape = Outline::of((x0, y0, x0 + size.0 / detail, y0 + size.1 / detail), matrix);
    let draw_row = |ty: usize, row: &mut [Rgba]| {
        let v = (oy + ty as i64) as f64 + 0.5;
        let (from, to) = shape.as_ref().map_or((0, row.len()), |s| {
            s.span(v, ox, row.len())
        });
        let Some(shown) = row.get_mut(from..to.max(from)) else { return };
        for (tx, out) in (from as i64..).zip(shown) {
            let u = (ox + tx) as f64 + 0.5;
            let (sx, sy) = inv.apply(u, v);
            if (matrix.g * sx + matrix.h * sy + matrix.i) * side <= 0.0 {
                continue;
            }
            let p = if detail > 1.0 {
                sample_footprint(flat, u, v, &texel)
            } else {
                sample(flat, sx * detail - fx as f64 - 0.5, sy * detail - fy as f64 - 0.5)
            };
            if p.a != 0 {
                *out = p;
            }
        }
    };
    let width = w as usize;
    firecraft_raster::splat::par_bands(layer.pixels_mut(), width, |first, rows| {
        for (k, row) in rows.chunks_mut(width).enumerate() {
            draw_row(first / width + k, row);
        }
    });
    Some(layer)
}

/// An output pixel of a warp over a detailed image: one sample where the image is about pixel
/// sized there, and an average over the pixel where it's denser (the far side of a perspective),
/// which keeps edges anti-aliased.
fn sample_footprint(flat: &RgbaImage, u: f64, v: f64, texel: &impl Fn(f64, f64) -> (f64, f64)) -> Rgba {
    let at = texel(u, v);
    let (right, down) = (texel(u + 1.0, v), texel(u, v + 1.0));
    let across = (right.0 - at.0).abs().max((right.1 - at.1).abs());
    let along = (down.0 - at.0).abs().max((down.1 - at.1).abs());
    let n = (across.max(along).round() as i64).clamp(1, 4);
    if n == 1 {
        return sample(flat, at.0, at.1);
    }
    let (mut sum, mut alpha) = ([0.0f64; 3], 0.0f64);
    for j in 0..n {
        for i in 0..n {
            let offset = |k: i64| (k as f64 + 0.5) / n as f64 - 0.5;
            let (px, py) = texel(u + offset(i), v + offset(j));
            let c = sample(flat, px, py);
            let a = f64::from(c.a);
            alpha += a;
            sum[0] += f64::from(c.r) * a;
            sum[1] += f64::from(c.g) * a;
            sum[2] += f64::from(c.b) * a;
        }
    }
    if alpha <= 0.0 {
        return Rgba::TRANSPARENT;
    }
    let channel = |c: f64| (c / alpha).round().clamp(0.0, 255.0) as u8;
    Rgba::new(
        channel(sum[0]),
        channel(sum[1]),
        channel(sum[2]),
        (alpha / (n * n) as f64).round().clamp(0.0, 255.0) as u8,
    )
}

/// A fill's color at canvas point (`x`, `y`), a pixel's top-left corner (where Fireworks samples
/// gradients): its gradient, pattern or Web Dither there, or its color. Not its texture
/// ([`apply_fill_texture`]).
pub fn fill_color_at(f: &Fill, x: f64, y: f64) -> Rgba {
    match (&f.gradient, &f.pattern, &f.dither) {
        (Some(g), _, _) => g.color_at(x, y),
        (_, Some(pattern), _) => pattern.color_at(x, y),
        (_, _, Some(tile)) => {
            let c = web_dither_at(tile, x, y);
            if f.dither_transparent && (x.round() as i64 + y.round() as i64) % 2 != 0 {
                Rgba { a: 0, ..c }
            } else {
                c
            }
        }
        _ => f.color,
    }
}

/// `round(v / 255)` for `v` up to 255 * 255 (Fireworks' rounding).
fn round255(v: u32) -> u32 {
    ((v + 128) + ((v + 128) >> 8)) >> 8
}

/// Apply a fill's texture to its pixels (FirePixel's `paint.rs`, Apache-2.0): weight
/// `w = FTBi * 255 / 1000`, the mask tiled from the texture origin `(ox, oy)` (canvas pixels;
/// `at` = the layer's top-left canvas pixel). Opaque: colour toward white,
/// `f = round((255 - T) w / 255)`, `c' = c + round((255 - c) f / 255)`. Transparent: coverage
/// `s = T + (255 - w) - round(T (255 - w) / 255)`, `a' = round(s a / 255)`.
pub fn apply_fill_texture(layer: &mut RgbaImage, f: &Fill, origin: (f64, f64), at: (i64, i64)) {
    let Some(t) = &f.texture else { return };
    let w = f.texture_amount.min(1000) as u32 * 255 / 1000;
    if w == 0 || t.width == 0 || t.height == 0 {
        return;
    }
    let placed = t.placed(origin);
    let (tw, th) = (t.width as i64, t.height as i64);
    let (ox, oy) = (origin.0.floor() as i64, origin.1.floor() as i64);
    let (lw, lh) = (layer.width() as i64, layer.height() as i64);
    for ly in 0..lh {
        let v = (ly + at.1 - oy).rem_euclid(th);
        for lx in 0..lw {
            let Some(mut p) = layer.get(lx, ly) else { continue };
            if p.a == 0 {
                continue;
            }
            let u = (lx + at.0 - ox).rem_euclid(tw);
            let tv = match &placed {
                Some(p) => p.value(lx + at.0, ly + at.1),
                None => t.mask.get((v * tw + u) as usize).copied().unwrap_or(255),
            } as u32;
            if f.texture_transparent {
                let s = tv + (255 - w) - round255(tv * (255 - w));
                p.a = round255(s * p.a as u32).min(255) as u8;
            } else {
                let k = (w * (255 - tv) + 127) / 255;
                let ch = |c: u8| (c as u32 + ((255 - c as u32) * k + 127) / 255).min(255) as u8;
                (p.r, p.g, p.b) = (ch(p.r), ch(p.g), ch(p.b));
            }
            layer.set(lx, ly, p);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub color: Rgba,
    /// Brush category and name, e.g. "bc_Pencil" / "bn_1-Pixel Anti-Aliased".
    pub category: String,
    pub name: String,
    pub diameter: f64,
    pub softness: u8,
    /// Anti-aliased tip (the brush preset's `BIAb`): placed at sub-pixel positions; otherwise
    /// it snaps to whole pixels.
    pub anti_alias: bool,
    /// The full brush preset (`BPLv`: tip, spacing, natural brush settings, dashes,
    /// sensitivities); `diameter`, `softness` and `anti_alias` above override its fields.
    /// `None`: Fireworks' 1-Pixel Anti-Aliased pencil.
    pub brush: Option<Node>,
    /// Stroke placement (`BRPi` on the path): 0 inside, 1 centred, 2 outside.
    pub placement: u8,
    /// The stroke's texture (`TXBv`), applied by the brush's texture amounts (`BTBi`, edge
    /// texture `BTEi`); kept when they are 0, as Fireworks does.
    pub texture: Option<Texture>,
}

impl Stroke {
    /// Drawn with a simple brush, whose stamps are all alike (a natural one's vary by chance).
    fn simple_tip(&self) -> bool {
        self.brush.as_ref().is_none_or(|b| b.int_of("BRT") != Some(0))
    }

    /// A centred stroke of preset `index` (see [`crate::brush_presets`]) with `diameter`.
    pub fn from_preset(color: Rgba, index: usize, diameter: f64) -> Stroke {
        let p = crate::brush_presets::BRUSH_PRESETS
            .get(index)
            .or(crate::brush_presets::BRUSH_PRESETS.first());
        let d = diameter.round().clamp(1.0, 1000.0);
        match p {
            Some(p) => Stroke {
                color,
                category: p.category.into(),
                name: p.name.into(),
                diameter: d,
                softness: (p.softness.clamp(0, 1000) / 10) as u8,
                anti_alias: p.antialiased,
                brush: Some(crate::brush_presets::node(p, d as i32)),
                placement: 1,
                texture: None,
            },
            None => Stroke {
                color,
                category: "bc_Pencil".into(),
                name: "bn_1-Pixel Anti-Aliased".into(),
                diameter: d,
                softness: 0,
                anti_alias: true,
                brush: None,
                placement: 1,
                texture: None,
            },
        }
    }

    /// The texture amount (the brush's `BTBi`, per mille; Fireworks' "Texture" percentage).
    pub fn texture_amount(&self) -> i32 {
        self.brush
            .as_ref()
            .and_then(|b| b.int_of("BTB"))
            .unwrap_or(0)
            .clamp(0, 1000) as i32
    }

    /// Whether the brush shows its texture: an amount, or a textured edge (`BTEi`).
    pub fn shows_texture(&self) -> bool {
        self.texture.is_some()
            && self.brush.as_ref().is_some_and(|b| ["BTB", "BTE"].iter().any(|t| b.int_of(t).unwrap_or(0) > 0))
    }

    /// Set the texture amount (per mille); the brush keeps its other settings.
    pub fn set_texture_amount(&mut self, permille: i32) {
        let base = self
            .brush
            .clone()
            .unwrap_or_else(|| crate::stroke_fw::pencil_preset(self));
        let mut f = crate::brush_presets::BrushFields::from_node(&base);
        f.texture_blend = permille.clamp(0, 1000);
        self.brush = Some(f.to_node(&base));
    }

    /// Switch to preset `index`, keeping colour, size, placement and texture (as Fireworks' stroke
    /// category menu does).
    pub fn set_preset(&mut self, index: usize) {
        let keep = (self.color, self.diameter, self.placement, self.texture.take());
        *self = Stroke::from_preset(keep.0, index, keep.1);
        self.placement = keep.2;
        self.texture = keep.3;
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    pub contours: Vec<Contour>,
    pub fill: Option<Fill>,
    pub stroke: Option<Stroke>,
    /// Drawn with the Rectangle tool: Fireworks' rectangle primitive (`PRIv`), which Fireworks
    /// rebuilds from this record rather than from the points. Moves and transforms keep it;
    /// editing points makes the path a plain one (`None`).
    pub rect: Option<RectShape>,
    /// Fireworks' stored flattened outline (`PCLv`, with pen pressure and velocity per point),
    /// valid while the path's contours equal its `source`.
    pub pcl: Option<StoredPolyline>,
    /// Where its textures are anchored (`TOXf`/`TOYf`, canvas pixels); moves and transforms
    /// with the path. `None`: the top-left of its bounds.
    pub texture_origin: Option<(f64, f64)>,
}

/// A texture (a stroke's `TXBv { INMs, MSKv }`): its name and 8-bit mask, tiled across the
/// path from its texture origin. Fireworks files carry the mask, so a document shows its
/// textures without Fireworks' texture folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    pub name: String,
    /// `UNMs`: the short name Fireworks shows for a texture loaded from a file of the user's own,
    /// whose `name` (`INMs`) is the file's full path (`Disk:Folder:Line-Horiz 2.gif` →
    /// `Line-Horiz 2`). Fireworks' own textures have none.
    pub display_name: Option<String>,
    pub width: u32,
    pub height: u32,
    /// `width` x `height` coverage values, row by row (shared between copies).
    pub mask: std::sync::Arc<Vec<u8>>,
    /// Scaled or turned with its object ([`crate::texture`]); `None`: tiled at its own size.
    pub placement: Option<crate::texture::Placement>,
}

impl Texture {
    /// A texture from a mask; `None` if the sizes don't match or it is empty.
    pub fn new(name: impl Into<String>, width: u32, height: u32, mask: Vec<u8>) -> Option<Texture> {
        (width > 0 && height > 0 && mask.len() == width as usize * height as usize).then(|| Texture {
            name: name.into(),
            display_name: None,
            width,
            height,
            mask: std::sync::Arc::new(mask),
            placement: None,
        })
    }
}

/// One point of Fireworks' stored polyline (`PPTv`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PolyPoint {
    pub x: f64,
    pub y: f64,
    /// Pen pressure (`PRSf`), velocity (`VELf`) and random seed (`RNDi`).
    pub pressure: f32,
    pub velocity: f32,
    pub seed: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PolyLine {
    pub points: Vec<PolyPoint>,
    pub closed: bool,
}

/// Fireworks' flattened outline of a path and the contours it was made from.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredPolyline {
    pub source: Vec<Contour>,
    pub lines: Vec<PolyLine>,
}

impl StoredPolyline {
    /// Whether it holds nothing but the outline: every point drawn alike, as without a pen.
    fn without_pen(&self) -> bool {
        let mut points = self.lines.iter().flat_map(|l| &l.points);
        let Some(first) = points.next() else { return true };
        points.all(|q| q.pressure == first.pressure && q.velocity == first.velocity)
    }

    /// Move it with its path.
    fn map(&mut self, f: impl Fn(f64, f64) -> (f64, f64)) {
        for q in self.lines.iter_mut().flat_map(|l| l.points.iter_mut()) {
            (q.x, q.y) = f(q.x, q.y);
        }
    }
}

/// A Fireworks rectangle primitive: a base rectangle with rounded corners, placed by `matrix`
/// (base space -> canvas).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RectShape {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    /// Corner roundness, 0..=1: the corner radius as a fraction of half the shorter side
    /// (Fireworks' `RDSf`, shown as a percentage).
    pub roundness: f64,
    pub matrix: Affine,
}

impl RectShape {
    /// An axis-aligned rectangle in canvas space.
    pub fn new(left: f64, top: f64, right: f64, bottom: f64, roundness: f64) -> Self {
        Self {
            left: left.min(right),
            top: top.min(bottom),
            right: left.max(right),
            bottom: top.max(bottom),
            roundness: roundness.clamp(0.0, 1.0),
            matrix: Affine::IDENTITY,
        }
    }

    /// The outline as Fireworks builds it: four corners clockwise from top left, or with
    /// rounding eight points, from the left end of the top edge, each corner a quarter circle
    /// (bezier handles 0.5523 of the radius).
    pub fn contour(&self) -> Contour {
        let (l, t, r, b) = (self.left, self.top, self.right, self.bottom);
        let rad = self.roundness.clamp(0.0, 1.0) * (r - l).abs().min((b - t).abs()) / 2.0;
        let k = rad * 0.552_284_75;
        let pts = if rad <= 1e-9 {
            vec![
                BezierPoint::corner(l, t),
                BezierPoint::corner(r, t),
                BezierPoint::corner(r, b),
                BezierPoint::corner(l, b),
            ]
        } else {
            let p = |x, y, pred, succ| BezierPoint { x, y, pred, succ };
            vec![
                p(l + rad, t, (-k, 0.0), (0.0, 0.0)),
                p(r - rad, t, (0.0, 0.0), (k, 0.0)),
                p(r, t + rad, (0.0, -k), (0.0, 0.0)),
                p(r, b - rad, (0.0, 0.0), (0.0, k)),
                p(r - rad, b, (k, 0.0), (0.0, 0.0)),
                p(l + rad, b, (0.0, 0.0), (-k, 0.0)),
                p(l, b - rad, (0.0, k), (0.0, 0.0)),
                p(l, t + rad, (0.0, 0.0), (0.0, -k)),
            ]
        };
        let m = &self.matrix;
        let points = pts
            .into_iter()
            .map(|pt| {
                let (ax, ay) = m.apply(pt.x, pt.y);
                let pr = m.apply(pt.x + pt.pred.0, pt.y + pt.pred.1);
                let su = m.apply(pt.x + pt.succ.0, pt.y + pt.succ.1);
                BezierPoint {
                    x: ax,
                    y: ay,
                    pred: (pr.0 - ax, pr.1 - ay),
                    succ: (su.0 - ax, su.1 - ay),
                }
            })
            .collect();
        Contour { points, closed: true }
    }
}

impl Path {
    /// Map every point, handle and fill handle, each axis by itself (handles as absolute points).
    pub(crate) fn map_points(&mut self, fx: impl Fn(f64) -> f64, fy: impl Fn(f64) -> f64) {
        self.rect = None;
        self.pcl = None;
        for pt in self.contours.iter_mut().flat_map(|c| c.points.iter_mut()) {
            let (x, y) = (fx(pt.x), fy(pt.y));
            let pred = (fx(pt.x + pt.pred.0) - x, fy(pt.y + pt.pred.1) - y);
            let succ = (fx(pt.x + pt.succ.0) - x, fy(pt.y + pt.succ.1) - y);
            *pt = BezierPoint { x, y, pred, succ };
        }
        for h in self.fill.iter_mut().flat_map(Fill::handles_mut) {
            *h = (fx(h.0), fy(h.1));
        }
    }

    /// Map it by 9-slice slices, `fx` and `fy`, whose guides are `xs` and `ys`: its lines and curves are cut
    /// where they cross a guide and each piece stretched as its slice is, so a slanted edge bends there,
    /// as in a picture of it (and in Fireworks CS6, measured 2026-12-31).
    pub(crate) fn slice_points(&mut self, (xs, ys): (&[f64], &[f64]), fx: impl Fn(f64) -> f64, fy: impl Fn(f64) -> f64) {
        self.rect = None;
        self.pcl = None;
        for c in &mut self.contours {
            c.points = crate::nine_classic::sliced_points(c, (xs, ys), (&fx, &fy));
        }
        for h in self.fill.iter_mut().flat_map(Fill::handles_mut) {
            *h = (fx(h.0), fy(h.1));
        }
    }

    /// The rectangle record in step with the points: as it is when its outline matches them,
    /// else fitted to them by an affine transform (points changed without the record), else
    /// none (the points no longer form that rectangle: a plain path).
    pub fn rect_in_step(&self) -> Option<RectShape> {
        let mut r = self.rect?;
        let anchors = |c: &[Contour]| -> Vec<(f64, f64)> {
            c.iter()
                .flat_map(|c| c.points.iter())
                .map(|p| (p.x, p.y))
                .collect()
        };
        let points = anchors(&self.contours);
        let built = anchors(std::slice::from_ref(&r.contour()));
        let close = built.len() == points.len()
            && built
                .iter()
                .zip(&points)
                .all(|(p, q)| (p.0 - q.0).abs() < 0.5 && (p.1 - q.1).abs() < 0.5);
        if close {
            return Some(r);
        }
        let m = Affine::fit(&built, &points, 0.05)?;
        r.matrix = m.then(&r.matrix);
        Some(r)
    }

    /// Scale and turn the textures the path shows with it (`m` before the points change): the
    /// texture origin becomes a whole pixel near where `m` takes it, the same for Fireworks and
    /// for every later whole-pixel move. `false`: no texture to place, the origin is the caller's.
    fn place_textures(&mut self, m: &Affine) -> bool {
        let origin = crate::stroke_fw::texture_origin(self);
        let at = m.apply(origin.0, origin.1);
        let to = (at.0.round(), at.1.round());
        let fill = self.fill.as_mut().and_then(|f| {
            let shown = f.texture_amount > 0;
            f.texture.as_mut().filter(|t| shown || t.placement.is_some())
        });
        let stroke = self.stroke.as_mut().and_then(|s| {
            let shown = s.shows_texture();
            s.texture.as_mut().filter(|t| shown || t.placement.is_some())
        });
        let mut any = false;
        for t in fill.into_iter().chain(stroke) {
            t.place(m, origin, to);
            any = true;
        }
        if any {
            self.texture_origin = Some(to);
        }
        any
    }

    /// Forget Fireworks' stored polyline if the points have changed since it was made. Moving
    /// or transforming the path carries a polyline that still matches along with it (marking
    /// it as matching the new points), so a stale one must go first: a rectangle from
    /// Fireworks with a corner dragged kept filling its old outline on the canvas.
    pub fn drop_stale_polyline(&mut self) {
        if self.pcl.as_ref().is_some_and(|c| c.source != self.contours) {
            self.pcl = None;
        }
    }

    /// Set a rectangle primitive's roundness (0..=1) and rebuild its outline.
    pub fn set_roundness(&mut self, roundness: f64) {
        if let Some(r) = &mut self.rect {
            r.roundness = roundness.clamp(0.0, 1.0);
            self.contours = vec![r.contour()];
        }
    }
}

/// Text attached to a path (Fireworks MX's `TAPv`).
#[derive(Clone, Debug, PartialEq)]
pub struct TextPath {
    /// `TAMi`: 0 rotate around the path, 1 vertical, 2 skew vertical, 3 skew horizontal.
    pub mode: u8,
    /// `CHOf`: how far along the path the text starts, in pixels.
    pub offset: f64,
    /// The path (`PTHv`), as it was: Detach from Path puts it back.
    pub path: Box<Element>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    /// The characters with their formatting, in order (`TFSv`).
    pub runs: Vec<TextRun>,
    /// The text block, canvas coordinates: left, top, right, bottom (`LFT`..`BOT`).
    pub rect: (f64, f64, f64, f64),
    /// Auto-kerning (`ATKb`).
    pub auto_kern: bool,
    /// Anti-alias mode (`TAAi`): 0 smooth, 1 crisp, 2 strong.
    pub anti_alias: u8,
    /// Laid out by Fireworks CS's rules (its record's block) rather than Fireworks MX's.
    pub cs_layout: bool,
    /// Drawn by Fireworks CS's rules (Strong, transformed letters, underlines) whatever the layout:
    /// the document's Text setting is Modern. Takes effect when the text is drawn again.
    pub cs_drawing: bool,
    /// How the block is drawn on the canvas, as Fireworks MX keeps it (`MTXv`): scaled, rotated,
    /// skewed or distorted text keeps its block and formatting and is drawn through this.
    pub matrix: Affine,
    /// The text's fill when it isn't plain colour: a gradient, pattern or web dither shades the
    /// glyphs, and a texture applies over them. `None`: each run's colour.
    pub fill: Option<Fill>,
    /// A stroke along the characters' outlines (the brush, placement and texture of a path's).
    pub stroke: Option<Stroke>,
    /// `ORIi`: 0 horizontal, 1 vertical with columns right to left, 2 horizontal right to left,
    /// 3 vertical with columns left to right.
    pub orientation: u8,
    /// "Draw fill over stroke" (`FOTb`).
    pub fill_over_stroke: bool,
    /// The block grows with its text instead of wrapping (a click, not a drag, made it).
    pub auto_width: bool,
    /// Fireworks CS point text (`TFTi` 0): its first baseline's start, canvas coordinates
    /// (`LFAf`, `TOAf`). `rect` is then just the area it covers.
    pub anchor: Option<(f64, f64)>,
    /// Text bound to a shape FireCraft can't lay out yet (Fireworks CS text in a path, `TFTi` 3):
    /// shown from its stored image, not editable.
    pub on_path: bool,
    /// Text attached to a path (Text > Attach to Path): it runs along the path's first contour.
    pub path: Option<TextPath>,
    /// Its characters or formatting have changed since the file was read, so the record and its
    /// stored image are rewritten on save.
    pub edited: bool,
    /// The stored image already shows the object's Live Effects: Fireworks draws a text's effects
    /// into its `IMGv` (measured in Fireworks MX: a glowing text's stored image holds the glow).
    /// Until the text is drawn again, its effects aren't applied a second time.
    pub baked_effects: bool,
    pub text: String,
    pub font: String,
    pub size: f64,
    pub color: Rgba,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// Fireworks stores a pre-rendered image of the text; used until FireCraft's own text
    /// engine renders it (a text engine is on the roadmap).
    pub cached: Option<Bitmap>,
}

impl Text {
    /// Whether the letters are drawn by Fireworks CS's rules rather than Fireworks MX's.
    pub fn drawn_as_cs(&self) -> bool {
        self.cs_layout || self.cs_drawing
    }

    /// The textures' part of a transform by `m` (moves are [`shift`](Self::shift)'s): scaled and
    /// turned with the text (`reshaped`), else a placed one only moves. The fill's texture is
    /// tiled from the canvas corner, the stroke's from each character's.
    fn map_textures(&mut self, m: &Affine, reshaped: bool) {
        const CORNER: (f64, f64) = (0.0, 0.0);
        if let Some(f) = &mut self.fill
            && let Some(t) = &mut f.texture
        {
            if reshaped && (f.texture_amount > 0 || t.placement.is_some()) {
                t.place(m, CORNER, CORNER);
            } else if plain_move(m).is_none()
                && let Some(p) = &mut t.placement
            {
                (p.e, p.f) = m.apply(p.e, p.f);
            }
        }
        if reshaped
            && let Some(s) = &mut self.stroke
            && (s.shows_texture() || s.texture.as_ref().is_some_and(|t| t.placement.is_some()))
            && let Some(t) = &mut s.texture
        {
            t.place(m, CORNER, m.apply(0.0, 0.0));
        }
    }

    /// Move the text by (`dx`, `dy`) canvas pixels: its block, or its matrix once it has one.
    pub fn shift(&mut self, dx: f64, dy: f64) {
        for h in self.fill.iter_mut().flat_map(Fill::handles_mut) {
            *h = (h.0 + dx, h.1 + dy);
        }
        // A scaled texture moves with the text (one at its own size is tiled from the canvas
        // corner, as in Fireworks).
        if let Some(p) = self.fill.as_mut().and_then(|f| f.texture.as_mut()?.placement.as_mut()) {
            (p.e, p.f) = (p.e + dx, p.f + dy);
        }
        if let Some(tp) = &mut self.path {
            tp.path.translate(dx, dy);
        }
        if self.matrix == Affine::IDENTITY {
            self.rect = (
                self.rect.0 + dx,
                self.rect.1 + dy,
                self.rect.2 + dx,
                self.rect.3 + dy,
            );
            self.anchor = self.anchor.map(|(x, y)| (x + dx, y + dy));
        } else {
            self.matrix = Affine::translate(dx, dy).then(&self.matrix);
        }
    }
}

impl Bitmap {
    /// Map it by the slices.
    fn stretch(&mut self, mx: &AxisMap, my: &AxisMap) {
        let (x0, y0, x1, y1) = self.sliced_area((mx, my));
        let size = ((x1 - x0) as u32, (y1 - y0) as u32);
        self.image = resample(&self.image, (self.x as f64, self.y as f64), mx, my, (x0, y0), size);
        (self.x, self.y) = (x0, y0);
    }

    /// The whole pixels it covers mapped by the slices: left, top, right, bottom (exclusive).
    fn sliced_area(&self, (mx, my): (&AxisMap, &AxisMap)) -> (i64, i64, i64, i64) {
        let (x0, y0) = (mx.apply(self.x as f64).round(), my.apply(self.y as f64).round());
        let x1 = mx.apply((self.x + i64::from(self.image.width())) as f64).round();
        let y1 = my.apply((self.y + i64::from(self.image.height())) as f64).round();
        (x0 as i64, y0 as i64, x1.max(x0 + 1.0) as i64, y1.max(y0 + 1.0) as i64)
    }

    /// It mapped by the slices, as far as it lies in `window`; `None`: nothing of it does, or it gets
    /// too big.
    pub(crate) fn sliced(&self, maps: (&AxisMap, &AxisMap), window: Option<(i64, i64, i64, i64)>, nearest: bool) -> Option<Bitmap> {
        let mut a = self.sliced_area(maps);
        if let Some(w) = window {
            a = (a.0.max(w.0), a.1.max(w.1), a.2.min(w.2), a.3.min(w.3));
        }
        let (w, h) = (a.2 - a.0, a.3 - a.1);
        if w <= 0 || h <= 0 || w.saturating_mul(h) > 1 << 28 {
            return None;
        }
        let (at, size) = ((self.x, self.y), (w as u32, h as u32));
        let image = resample_averaged(&self.image, at, maps.0, maps.1, (a.0, a.1), size, nearest);
        Some(Bitmap { x: a.0, y: a.1, image })
    }
}

/// How a 9-slice symbol's objects are fitted to an instance: stretched, as if the symbol were one
/// picture (Pixel correct), or as Fireworks CS draws them (Classic; with the edges each axis grew
/// from).
enum Slices {
    Correct(AxisMap, AxisMap),
    Classic(Classic, [Option<bool>; 2]),
    /// A Bitmap symbol, by its [`Route`]; with its pixels as they are (Interpolation: Nearest Neighbor).
    Picture(AxisMap, AxisMap, bool),
}

impl Slices {
    /// Whether they leave everything as it is, or only move it.
    fn idle(&self) -> bool {
        let same = |m: &AxisMap| (m.hi2 - m.lo2 - (m.hi - m.lo)).abs() < 1e-6;
        match self {
            Self::Correct(x, y) | Self::Picture(x, y, _) => same(x) && same(y),
            Self::Classic(c, _) => c.plain(),
        }
    }

    /// Map `e`, an object in the symbol, drawn with `ctx`.
    fn apply(&self, e: &mut Element, ctx: &RenderCtx) {
        // (At the symbol's own size the instances in it can stay what they are.)
        if !self.idle() && !matches!(self, Self::Classic(..)) {
            e.open_instances(ctx);
        }
        match self {
            Self::Correct(mx, my) => e.map_slices(mx, my, true, &|b| b.stretch(mx, my)),
            Self::Classic(c, _) => c.apply(e, (!self.idle()).then_some(ctx)),
            Self::Picture(mx, my, nearest) => e.map_slices(mx, my, true, &|b| {
                if let Some(drawn) = b.sliced((mx, my), None, *nearest) {
                    *b = drawn;
                }
            }),
        }
    }
}

/// The offset `m` moves by, if that's all it does.
pub fn plain_move(m: &Affine) -> Option<(f64, f64)> {
    let plain = [m.a - 1.0, m.b, m.c, m.d - 1.0, m.g, m.h, m.i - 1.0]
        .iter()
        .all(|v| v.abs() < 1e-9);
    plain.then_some((m.e, m.f))
}

/// Whether two instance matrices differ in place only.
fn same_but_place(p: &Affine, q: &Affine) -> bool {
    p.is_affine()
        && q.is_affine()
        && [p.a - q.a, p.b - q.b, p.c - q.c, p.d - q.d, p.i - q.i].iter().all(|v| v.abs() < 1e-9)
}

/// How an instance's bitmaps sit on the pixel grid. Fireworks draws them on whole pixels, at a
/// whole size, whatever fractions the matrix has (scaling leaves many in its files); FireCraft shows
/// the fractions the user asked for. Saved as FireCraft's own `FCXf`, `FCYf` and `FCEb`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Placing {
    /// On whole pixels, as in Fireworks.
    #[default]
    Grid,
    /// The user moved it off whole pixels (Ctrl's sub-pixel moves): this was its matrix before.
    Moved(Affine),
    /// The user gave it a sub-pixel size (Ctrl with the Scale tool, a typed fraction): exactly as
    /// the matrix says, as a bitmap resized itself.
    Exact,
}

impl Placing {
    /// How far the user moved the instance (now at `matrix`) off whole pixels, -0.5 to 0.5 each way.
    pub fn off_grid(&self, matrix: &Affine) -> (f64, f64) {
        let Placing::Moved(from) = self else { return (0.0, 0.0) };
        if !same_but_place(matrix, from) {
            return (0.0, 0.0);
        }
        let rest = |v: f64| {
            let r = v - v.round();
            // (Ten steps of a tenth are a whole one.)
            if r.is_finite() && r.abs() > 1e-6 { r } else { 0.0 }
        };
        (rest(matrix.e - from.e), rest(matrix.f - from.f))
    }

    /// Whether the user put it at a sub-pixel place or size.
    pub fn sub_pixel(&self, matrix: &Affine) -> bool {
        *self == Placing::Exact || self.off_grid(matrix) != (0.0, 0.0)
    }

    /// This for a copy of the instance (now at `matrix`) put at the identity, to be given a new
    /// matrix from there (the transform tools): it keeps where moves count from.
    pub fn from_here(self, matrix: &Affine) -> Placing {
        if self.sub_pixel(matrix) { self } else { Placing::Moved(*matrix) }
    }

    /// This after the user transforms the instance (now at `matrix`) by `m`.
    fn after(self, matrix: &Affine, m: &Affine, exact: bool) -> Placing {
        match self {
            _ if exact => Placing::Exact,
            Placing::Exact => self,
            Placing::Moved(from) if same_but_place(matrix, &from) => {
                // Resized, a sub-pixel place keeps its look. (At the identity it is the transform
                // tools' copy, see `from_here`: they know.)
                let copy = *matrix == Affine::IDENTITY;
                if !copy && plain_move(m).is_none() && self.sub_pixel(matrix) { Placing::Exact } else { self }
            }
            _ if plain_move(m).is_some() => Placing::Moved(*matrix),
            _ => self,
        }
    }

    /// This where the instance is drawn through an enclosing one's matrix `m`.
    fn through(self, m: &Affine, exact: bool) -> Placing {
        match self {
            _ if exact => Placing::Exact,
            Placing::Moved(from) => Placing::Moved(m.then(&from)),
            _ => self,
        }
    }
}

/// Whether the box (x, y, w, h) mapped by `m` covers whole pixels only.
fn covers_whole_pixels((x, y, w, h): (f64, f64, f64, f64), m: &Affine) -> bool {
    let (x, y, w, h) = m.map_rect(x, y, w, h);
    [x, y, w, h].iter().all(|v| (v - v.round()).abs() < 1e-3)
}

/// Move where Fireworks CS placed an instance (`ATMv` in its node `raw`, in the same coordinates as
/// its matrix). It goes along when the instance is moved and stays through every other transform
/// (Fireworks CS6, 2026-12-20); how CS6 stretches a 9-slice symbol's bitmaps depends on it.
pub fn shift_placing(raw: &mut Option<Node>, dx: f64, dy: f64) {
    let Some(at) = raw.as_mut().filter(|r| r.is("ALS")).and_then(|r| r.child_mut("ATM")) else { return };
    for (tag, d) in [("M20", dx), ("M21", dy)] {
        if let Some(v) = at.float_of(tag)
            && let Some(n) = at.child_mut(tag)
        {
            *n = Node::float(tag, v + d);
        }
    }
}

/// A stretch of text with one set of attributes.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRun {
    pub text: String,
    pub font: String,
    pub size: f64,
    pub color: Rgba,
    /// Bold and italic as Fireworks MX means them: the family's bold or italic face, made up
    /// only when it has none.
    pub bold: bool,
    pub italic: bool,
    /// Fireworks CS's bold and italic: made up on top of whatever face the run has, a bold or
    /// italic one too, which stays as it is.
    pub faux_bold: bool,
    pub faux_italic: bool,
    pub underline: bool,
    /// Horizontal scale, 1 = 100% (`HSCf`).
    pub h_scale: f64,
    /// Range kerning, tenths of the size (`RKNf`).
    pub tracking: f64,
    /// Baseline shift in pixels (`BLSf`).
    pub baseline_shift: f64,
    /// Leading (`LEDf`): a multiple of the size, or pixels if `leading_px`.
    pub leading: f64,
    pub leading_px: bool,
    /// Paragraph alignment (`JSTi`): 0 left, 1 center, 2 right, 3 justify, 4 stretch.
    pub align: u8,
    /// First-line indent and space before and after a paragraph, pixels (`PINf`, `PSBf`, `PSAf`).
    pub indent: f64,
    pub space_before: f64,
    pub space_after: f64,
}

/// How a mask hides its content (Fireworks MX element masks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskMode {
    /// Modify > Mask > "mask to image", grayscale: the mask's luminance (times its alpha).
    Grayscale,
    /// "mask to image", alpha channel: the mask's alpha.
    Alpha,
    /// "mask to path": the mask path's outline clips; its fill and stroke are ignored.
    PathOutline,
}

/// A mask's settings besides its mode (Fireworks' `ElementMask`), measured in Fireworks MX
/// (docs/behavior/masks.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaskFlags {
    /// `LNKb` (written only when off): moving or transforming the masked object moves its mask
    /// too; unlinked, only the content moves.
    pub linked: bool,
    /// `MENb` (written only when off): off, the content shows unmasked (Disable Mask).
    pub enabled: bool,
    /// "Show fill and stroke" (`MNAb` = 1 when off, absent when on): a path-outline or
    /// alpha-channel mask's own look is drawn under the content.
    pub show_attrs: bool,
}

impl Default for MaskFlags {
    fn default() -> Self {
        Self {
            linked: true,
            enabled: true,
            show_attrs: false,
        }
    }
}

/// How far from its middle text in perspective is drawn, canvas pixels: text that reaches the
/// perspective's horizon would go on for ever.
pub const PERSPECTIVE_REACH: f64 = 2048.0;

/// The canvas pixels (left, top, right, bottom) that text in perspective with its middle at
/// (`x`, `y`) is drawn on.
pub fn perspective_window(x: f64, y: f64) -> (i64, i64, i64, i64) {
    let at = |v: f64| v.clamp(-1e9, 1e9).round() as i64;
    (at(x - PERSPECTIVE_REACH), at(y - PERSPECTIVE_REACH), at(x + PERSPECTIVE_REACH), at(y + PERSPECTIVE_REACH))
}

#[derive(Clone, Debug, PartialEq)]
pub enum ElementKind {
    Bitmap(Bitmap),
    Path(Path),
    Text(Text),
    Group(Vec<Element>),
    /// An object (or objects) with an element mask. `cache` is Fireworks' pre-rendered mask
    /// bitmap, kept so it is written back as read.
    Masked {
        content: Vec<Element>,
        mask: Box<Element>,
        mode: MaskMode,
        cache: Option<Box<Element>>,
        /// [`element_key`](crate::element_key) of the mask `cache` was made from: when the
        /// mask has changed since, saving draws a new cache.
        cache_key: u64,
        flags: MaskFlags,
    },
    /// An instance of a symbol from the document's library, placed by `matrix` (symbol space ->
    /// canvas). `bounds` is the placed symbol's bounding box, computed when the file is read.
    Instance {
        symbol: u32,
        name: String,
        matrix: Affine,
        bounds: Option<(f64, f64, f64, f64)>,
        /// Animation settings (Fireworks' animation symbols); the default plays nothing.
        anim: Animation,
        /// How this instance resamples its bitmaps: FireCraft's own `FCIi`, written on every
        /// instance it saves, so the file reopens looking as it did. `None` (Fireworks' files)
        /// follows the enclosing instance's, else the document's (Preferences > Interpolation),
        /// as Fireworks draws them.
        interpolation: Option<Resample>,
        /// Whether its bitmaps show fractions of pixels.
        placing: Placing,
    },
    /// Slices, hotspots and anything not yet modelled.
    Other {
        kind: String,
        cached: Option<Bitmap>,
    },
}

/// An instance's animation (Fireworks' "animation symbols", Modify > Animation; `ALSv`'s `ANNi`,
/// `ANXf`, `ANYf`, `ANRi`, `ASCf`, `ASOi`, `AEOi`). The instance sits in one frame's cell and
/// plays across `frames` frames from there: at step `k` (0 in its own frame) it has moved, scaled,
/// turned and faded the fraction `k / (frames - 1)` of the way to these end values, and it shows
/// frame `k` of its symbol. After the last step it isn't drawn. Measured in Fireworks MX on
/// 2026-11-15 (docs/behavior/symbols.md).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Animation {
    /// Frames it plays (`ANNi`); 1 = not animated.
    pub frames: u32,
    /// Movement at the last frame, canvas pixels (`ANXf`, `ANYf`).
    pub dx: f64,
    pub dy: f64,
    /// Size at the last frame in percent (`ASCf`; 100 = unchanged), about the instance's centre.
    pub scale: f64,
    /// Turn at the last frame in degrees, clockwise positive (`ANRi`), about the centre.
    pub rotation: f64,
    /// Opacity at the first and last frame, per mille of full (`ASOi`, `AEOi`; Fireworks stores
    /// an 8-bit alpha this way: 50% is alpha 128, written 501).
    pub start_opacity: u32,
    pub end_opacity: u32,
}

impl Default for Animation {
    fn default() -> Self {
        Animation {
            frames: 1,
            dx: 0.0,
            dy: 0.0,
            scale: 100.0,
            rotation: 0.0,
            start_opacity: 1000,
            end_opacity: 1000,
        }
    }
}

impl Animation {
    /// Whether the instance plays across frames.
    pub fn plays(&self) -> bool {
        self.frames > 1
    }

    /// Step `k`'s extra transform (canvas space, applied after the instance's own placement)
    /// about `center`, and its opacity as an 8-bit alpha.
    pub fn step(&self, k: u32, center: (f64, f64)) -> (Affine, u8) {
        let t = if self.frames > 1 {
            (k.min(self.frames - 1)) as f64 / (self.frames - 1) as f64
        } else {
            0.0
        };
        let s = 1.0 + (self.scale / 100.0 - 1.0) * t;
        let (sin, cos) = (self.rotation * t).to_radians().sin_cos();
        // Turn and scale about the centre, then move by whole pixels: Fireworks MX rounds the
        // movement (mechscene2's 23.125 px over 9 steps matches its frames rounded; truncated or
        // left fractional, every other frame was off by about a pixel).
        let turn = Affine {
            a: cos * s,
            b: sin * s,
            c: -sin * s,
            d: cos * s,
            ..Affine::IDENTITY
        };
        let m = Affine::translate(center.0 + (self.dx * t).round(), center.1 + (self.dy * t).round())
            .then(&turn)
            .then(&Affine::translate(-center.0, -center.1));
        // Measured: the start alpha is rounded first, then the step's alpha (50% -> 100% over five
        // frames: 128, 160, 192, 223, 255).
        let alpha = |v: u32| (v.min(1000) as f64 * 255.0 / 1000.0).round();
        let (a0, a1) = (alpha(self.start_opacity), alpha(self.end_opacity));
        let a = (a0 + (a1 - a0) * t).round().clamp(0.0, 255.0) as u8;
        (m, a)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    /// Which object it is, for undo to find it again. Never saved.
    pub id: crate::ObjectId,
    pub name: Option<String>,
    pub visible: bool,
    /// Locked (Fireworks CS's per-object lock, `LCKb`): can't be selected or edited. Fireworks
    /// MX ignores it.
    pub locked: bool,
    /// Percent, 0..=100 (Fireworks stores tenths of a percent in `OPAi`).
    pub opacity: f32,
    pub blend: BlendMode,
    /// Live Effects, in order (as stored; see `effects::EffectEntry`).
    pub effects: Vec<crate::effects::EffectEntry>,
    pub kind: ElementKind,
    /// Original Fireworks node (effects, textures, gradients...), re-emitted on save.
    pub raw: Option<Node>,
    /// The sublayer of its layer the object is in; `None`: a new object, or a layer without
    /// sublayers.
    pub place: Option<crate::Place>,
    /// A picture drawn in place of the object's own rendering (its effects included), at canvas
    /// position (x, y): a transform tool's quick preview of a slow object during a drag. The
    /// object stays what it is (a rectangle stays a rectangle in the Layers panel and Property
    /// inspector); the real transform replaces it when the drag ends. Never saved.
    pub preview: Option<std::sync::Arc<Bitmap>>,
    /// Being painted (a Brush, Pencil or Eraser stroke in progress): it changes at every update,
    /// so the render cache draws the part that changed straight from it rather than keeping a
    /// copy (which made every update copy the whole bitmap: 8 MB at 1920 x 1080). Never saved.
    pub live: bool,
}

impl Element {
    /// The fill of a path or text object (`None` for other kinds; `Some(None)`: no fill).
    pub fn fill_slot(&self) -> Option<Option<&Fill>> {
        match &self.kind {
            ElementKind::Path(p) => Some(p.fill.as_ref()),
            ElementKind::Text(t) => Some(t.fill.as_ref()),
            _ => None,
        }
    }

    /// The stroke of a path or text object (`None` for other kinds; `Some(None)`: no stroke).
    pub fn stroke_slot(&self) -> Option<Option<&Stroke>> {
        match &self.kind {
            ElementKind::Path(p) => Some(p.stroke.as_ref()),
            ElementKind::Text(t) => Some(t.stroke.as_ref()),
            _ => None,
        }
    }

    /// [`stroke_slot`](Self::stroke_slot), to change.
    pub fn stroke_slot_mut(&mut self) -> Option<&mut Option<Stroke>> {
        match &mut self.kind {
            ElementKind::Path(p) => Some(&mut p.stroke),
            ElementKind::Text(t) => Some(&mut t.stroke),
            _ => None,
        }
    }

    /// [`fill_slot`](Self::fill_slot), to change.
    pub fn fill_slot_mut(&mut self) -> Option<&mut Option<Fill>> {
        match &mut self.kind {
            ElementKind::Path(p) => Some(&mut p.fill),
            ElementKind::Text(t) => Some(&mut t.fill),
            _ => None,
        }
    }

    pub fn new(kind: ElementKind) -> Self {
        Self {
            id: crate::ObjectId::new(),
            name: None,
            visible: true,
            locked: false,
            opacity: 100.0,
            blend: BlendMode::Normal,
            effects: Vec::new(),
            kind,
            raw: None,
            place: None,
            preview: None,
            live: false,
        }
    }

    /// The label the Layers panel shows.
    pub fn label(&self) -> String {
        if let Some(n) = &self.name {
            return n.clone();
        }
        match &self.kind {
            ElementKind::Bitmap(_) => "Bitmap".into(),
            ElementKind::Path(p) if p.rect.is_some() => "Rectangle".into(),
            ElementKind::Path(_) => "Path".into(),
            ElementKind::Text(t) => t.text.chars().take(24).collect(),
            ElementKind::Group(_) => "Group".into(),
            ElementKind::Masked { content, .. } => match content.as_slice() {
                [one] => format!("{} (masked)", one.label()),
                _ => "Masked Group".into(),
            },
            ElementKind::Instance { name, .. } => name.clone(),
            ElementKind::Other { kind, .. } => kind.clone(),
        }
    }

    /// Bounding box (x, y, w, h) in canvas pixels, if known.
    pub fn bounds(&self) -> Option<(f64, f64, f64, f64)> {
        match &self.kind {
            ElementKind::Bitmap(b) => Some((
                b.x as f64,
                b.y as f64,
                b.image.width() as f64,
                b.image.height() as f64,
            )),
            ElementKind::Text(Text { cached: Some(b), .. }) | ElementKind::Other { cached: Some(b), .. } => {
                Some((
                    b.x as f64,
                    b.y as f64,
                    b.image.width() as f64,
                    b.image.height() as f64,
                ))
            }
            ElementKind::Path(p) => {
                let pts: Vec<Pt> = p.contours.iter().flat_map(|c| c.flatten(0.0, 0.0)).collect();
                let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
                for (x, y) in pts {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
                (x0 <= x1).then_some((x0, y0, x1 - x0, y1 - y0))
            }
            // Only what the mask reveals can show: its bounds bound the result.
            // A disabled mask shows all of the content.
            ElementKind::Masked { content, flags, .. } if !flags.enabled => {
                union_rects(&mut content.iter().filter_map(Element::bounds))
            }
            ElementKind::Masked { mask, .. } => mask.bounds(),
            ElementKind::Instance { bounds, .. } => *bounds,
            ElementKind::Group(children) => {
                let bs: Vec<_> = children.iter().filter_map(Element::bounds).collect();
                let x0 = bs.iter().map(|b| b.0).fold(f64::MAX, f64::min);
                let y0 = bs.iter().map(|b| b.1).fold(f64::MAX, f64::min);
                let x1 = bs.iter().map(|b| b.0 + b.2).fold(f64::MIN, f64::max);
                let y1 = bs.iter().map(|b| b.1 + b.3).fold(f64::MIN, f64::max);
                (!bs.is_empty()).then_some((x0, y0, x1 - x0, y1 - y0))
            }
            _ => None,
        }
    }

    /// Move by (`dx`, `dy`) canvas pixels.
    /// Move the object as the user moves it: like [`translate`](Self::translate), except that a
    /// masked object whose mask is unlinked moves only its content (Fireworks MX, measured).
    /// Canvas-wide moves (cropping, the canvas origin) use `translate`.
    pub fn move_by(&mut self, dx: f64, dy: f64) {
        match &mut self.kind {
            ElementKind::Masked { content, flags, .. } if !flags.linked => {
                content.iter_mut().for_each(|c| c.move_by(dx, dy));
            }
            _ => self.translate(dx, dy),
        }
    }

    /// Move by exactly (`dx`, `dy`), fractions included (Ctrl with the Pointer, Ctrl+Alt+arrow
    /// keys): whole steps as [`move_by`](Self::move_by); a fraction transforms the object,
    /// resampling bitmaps with `method` (their pixels sit on the grid), as Ctrl with the Scale
    /// tool does.
    pub fn move_exact(&mut self, dx: f64, dy: f64, method: Resample) {
        if dx.fract() == 0.0 && dy.fract() == 0.0 {
            self.move_by(dx, dy);
        } else {
            self.transform_by(&Affine::translate(dx, dy), method);
        }
    }

    /// Transform the object as the user transforms it: an unlinked mask stays as it is (see
    /// [`move_by`](Self::move_by)).
    pub fn transform_by(&mut self, m: &Affine, method: Resample) {
        self.transform_by_attrs(m, method, Attributes::SCALE);
    }

    /// [`transform_by`](Self::transform_by), with what happens to the attributes chosen
    /// (Numeric Transform's Scale Attributes).
    pub fn transform_by_attrs(&mut self, m: &Affine, method: Resample, attrs: Attributes) {
        match &mut self.kind {
            ElementKind::Masked { content, flags, .. } if !flags.linked => {
                content.iter_mut().for_each(|c| c.transform_by_attrs(m, method, attrs));
            }
            _ => self.transform_attrs(m, method, attrs),
        }
    }

    pub fn translate(&mut self, dx: f64, dy: f64) {
        // A transform preview moves with the object (the render cache moves objects to their
        // whole-pixel anchor to key and draw them).
        if let Some(b) = &mut self.preview {
            let (x, y) = (b.x + dx.round() as i64, b.y + dy.round() as i64);
            *b = std::sync::Arc::new(Bitmap { x, y, image: b.image.clone() });
        }
        if matches!(self.kind, ElementKind::Instance { .. }) {
            shift_placing(&mut self.raw, dx, dy);
        }
        match &mut self.kind {
            ElementKind::Text(t) => {
                t.shift(dx, dy);
                if let Some(b) = &mut t.cached {
                    b.x = (b.x as f64 + dx).round() as i64;
                    b.y = (b.y as f64 + dy).round() as i64;
                }
            }
            ElementKind::Bitmap(b) => {
                b.x += dx.round() as i64;
                b.y += dy.round() as i64;
            }
            ElementKind::Path(p) => {
                p.drop_stale_polyline();
                for pt in p.contours.iter_mut().flat_map(|c| c.points.iter_mut()) {
                    pt.x += dx;
                    pt.y += dy;
                }
                for h in p.fill.iter_mut().flat_map(Fill::handles_mut) {
                    h.0 += dx;
                    h.1 += dy;
                }
                if let Some(r) = &mut p.rect {
                    r.matrix = Affine::translate(dx, dy).then(&r.matrix);
                }
                if let Some(pcl) = &mut p.pcl {
                    pcl.map(|x, y| (x + dx, y + dy));
                    pcl.source.clone_from(&p.contours);
                }
                if let Some(o) = &mut p.texture_origin {
                    *o = (o.0 + dx, o.1 + dy);
                }
            }
            ElementKind::Other { cached: Some(b), .. } => {
                b.x += dx.round() as i64;
                b.y += dy.round() as i64;
            }
            ElementKind::Group(children) => {
                crate::auto_shape::shift(&mut self.raw, dx, dy);
                children.iter_mut().for_each(|c| c.translate(dx, dy));
            }
            ElementKind::Masked {
                content, mask, cache, ..
            } => {
                content.iter_mut().for_each(|c| c.translate(dx, dy));
                mask.translate(dx, dy);
                if let Some(c) = cache {
                    c.translate(dx, dy);
                }
            }
            ElementKind::Instance { matrix, bounds, placing, .. } => {
                *matrix = Affine::translate(dx, dy).then(matrix);
                if let Placing::Moved(from) = placing {
                    *from = Affine::translate(dx, dy).then(from);
                }
                if let Some(b) = bounds {
                    b.0 += dx;
                    b.1 += dy;
                }
            }
            _ => {}
        }
    }

    /// After a transform made from a copy taken earlier (or of the symbol itself): an instance's
    /// `ATMv` (see [`shift_placing`]) as it follows from `before`, the instance as it was until now.
    pub fn keep_placing(&mut self, before: &Element) {
        let (ElementKind::Instance { matrix: was, .. }, ElementKind::Instance { matrix: now, .. }) = (&before.kind, &self.kind) else {
            return;
        };
        let moved = was.invert().and_then(|w| plain_move(&now.then(&w)));
        let at = before.raw.as_ref().and_then(|r| r.child("ATM")).cloned();
        if let (Some(at), Some(slot)) = (at, self.raw.as_mut().and_then(|r| r.child_mut("ATM"))) {
            *slot = at;
            if let Some((dx, dy)) = moved {
                shift_placing(&mut self.raw, dx, dy);
            }
        }
    }

    /// Apply an affine transform to the element's geometry: path anchors and handles, gradient
    /// handles and stroke widths are transformed; bitmaps are resampled (bilinear).
    pub fn transform(&mut self, m: &Affine) {
        self.transform_with(m, Resample::Bilinear);
    }

    /// [`transform`](Self::transform) resampling bitmaps with `method` (Image Size). Effect
    /// sizes and directions follow the object (Fireworks MX's Scale Attributes; see
    /// [`scale_effects`](crate::effects::scale_effects)), as stroke widths do.
    pub fn transform_with(&mut self, m: &Affine, method: Resample) {
        self.transform_attrs(m, method, Attributes::SCALE);
    }

    /// [`transform_with`](Self::transform_with), with what happens to the attributes chosen.
    pub fn transform_attrs(&mut self, m: &Affine, method: Resample, attrs: Attributes) {
        match attrs.effects {
            EffectValues::Scale => crate::effects::scale_effects(&mut self.effects, m),
            EffectValues::Fireworks => crate::effects::scale_fireworks_effects(&mut self.effects, m),
            EffectValues::Keep => {}
        }
        if let (ElementKind::Instance { .. }, Some((dx, dy))) = (&self.kind, plain_move(m)) {
            shift_placing(&mut self.raw, dx, dy);
        }
        let reshaped = attrs.textures && crate::texture::reshapes(m);
        let map_bitmap = |b: &mut Bitmap| {
            // An instance's bitmaps go on whole pixels, as in Fireworks MX (unless the user asked
            // for fractions).
            let whole = attrs.effects == EffectValues::Fireworks && !attrs.exact;
            let draw = if whole { transform_instance_image } else { transform_image_with };
            if let Some((img, x, y)) = draw(&b.image, b.x, b.y, m, method) {
                *b = Bitmap { x, y, image: img };
            }
        };
        match &mut self.kind {
            ElementKind::Text(t) => {
                if let Some(b) = &mut t.cached {
                    if m.is_affine() {
                        map_bitmap(b);
                    } else {
                        // In perspective only as much as text is drawn (see `PERSPECTIVE_REACH`).
                        let (w, h) = (f64::from(b.image.width()), f64::from(b.image.height()));
                        let (cx, cy) = m.apply(b.x as f64 + w / 2.0, b.y as f64 + h / 2.0);
                        let window = perspective_window(cx, cy);
                        if let Some((img, x, y)) = transform_image_in(&b.image, b.x, b.y, m, method, Some(window)) {
                            *b = Bitmap { x, y, image: img };
                        }
                    }
                }
                t.map_textures(m, reshaped);
                // As in Fireworks MX, the block and its formatting stay as they were and the
                // transformation joins the text's matrix.
                match plain_move(m) {
                    Some((dx, dy)) => t.shift(dx, dy),
                    // Text on a path follows the path.
                    None if t.path.is_some() => {
                        for h in t.fill.iter_mut().flat_map(Fill::handles_mut) {
                            *h = m.apply(h.0, h.1);
                        }
                        if let Some(tp) = &mut t.path {
                            tp.path.transform(m);
                        }
                        let (l, top, r, b) = t.rect;
                        let (x, y, w, h) = m.map_rect(l, top, r - l, b - top);
                        t.rect = (x, y, x + w, y + h);
                    }
                    None => {
                        for h in t.fill.iter_mut().flat_map(Fill::handles_mut) {
                            *h = m.apply(h.0, h.1);
                        }
                        t.matrix = m.then(&t.matrix).tidied();
                    }
                }
                // In a scaled or turned instance Fireworks MX draws the characters again rather than
                // resample their picture.
                if attrs.effects == EffectValues::Fireworks
                    && m.is_affine()
                    && plain_move(m).is_none()
                    && let Some(b) = crate::text_draw::draw(t)
                {
                    t.cached = Some(b);
                    t.baked_effects = false;
                }
            }
            ElementKind::Bitmap(b) => map_bitmap(b),
            ElementKind::Path(p) => {
                p.drop_stale_polyline();
                let textures = reshaped && p.place_textures(m);
                for pt in p.contours.iter_mut().flat_map(|c| c.points.iter_mut()) {
                    let (ax, ay) = m.apply(pt.x, pt.y);
                    let pr = m.apply(pt.x + pt.pred.0, pt.y + pt.pred.1);
                    let su = m.apply(pt.x + pt.succ.0, pt.y + pt.succ.1);
                    *pt = BezierPoint {
                        x: ax,
                        y: ay,
                        pred: (pr.0 - ax, pr.1 - ay),
                        succ: (su.0 - ax, su.1 - ay),
                    };
                }
                // Without Scale Attributes Fireworks MX leaves the stroke width and the fill's
                // handles (and so the texture's origin) where they were on the canvas.
                if attrs.fills {
                    for h in p.fill.iter_mut().flat_map(Fill::handles_mut) {
                        *h = m.apply(h.0, h.1);
                    }
                }
                // A perspective (Distort) keeps stroke widths, as in Fireworks MX (its "scale" is
                // no size: it grew strokes past 600 pixels and crashed); others scale them, up to
                // the largest a stroke can be.
                if attrs.strokes
                    && m.is_affine()
                    && let Some(s) = &mut p.stroke
                {
                    let d = s.diameter * m.scale();
                    if d.is_finite() {
                        s.diameter = d.clamp(0.1, 1000.0);
                    }
                    crate::stroke_fw::turn_tip(s, m);
                }
                // A rectangle primitive stays one under transforms, perspective included (as in
                // Fireworks: rotated, skewed, or distorted rectangles remain rectangles).
                if let Some(r) = &mut p.rect {
                    r.matrix = m.then(&r.matrix);
                }
                // Fireworks transforms its stored polyline with the path (keeping pen data),
                // when it still described the path (else it went above).
                // An instance's scaled path is flattened anew at its size.
                if attrs.effects == EffectValues::Fireworks
                    && m.is_affine()
                    && (m.scale() - 1.0).abs() > 1e-6
                    && p.stroke.as_ref().is_none_or(Stroke::simple_tip)
                    && p.pcl.as_ref().is_some_and(StoredPolyline::without_pen)
                {
                    p.pcl = None;
                }
                if let Some(pcl) = &mut p.pcl {
                    pcl.map(|x, y| m.apply(x, y));
                    pcl.source.clone_from(&p.contours);
                }
                if attrs.fills && !textures && let Some(o) = &mut p.texture_origin {
                    *o = m.apply(o.0, o.1);
                }
            }
            ElementKind::Other { cached: Some(b), .. } => map_bitmap(b),
            ElementKind::Group(children) => {
                crate::auto_shape::transform(&mut self.raw, m);
                children.iter_mut().for_each(|c| c.transform_attrs(m, method, attrs));
            }
            ElementKind::Masked {
                content, mask, cache, ..
            } => {
                content.iter_mut().for_each(|c| c.transform_attrs(m, method, attrs));
                mask.transform_attrs(m, method, attrs);
                if let Some(c) = cache {
                    c.transform_attrs(m, method, attrs);
                }
            }
            ElementKind::Instance { matrix, bounds, placing, .. } => {
                *placing = if attrs.effects == EffectValues::Fireworks {
                    placing.through(m, attrs.exact)
                } else {
                    placing.after(matrix, m, attrs.exact)
                };
                *matrix = m.then(matrix).tidied();
                if let Some(b) = bounds {
                    *b = m.map_rect(b.0, b.1, b.2, b.3);
                }
            }
            _ => {}
        }
    }

    /// The objects an instance shows in the current frame, placed on the canvas.
    /// A 9-slice symbol's instance: the slices at the instance's stretch along the symbol's own
    /// width and height (the mean length of opposite sides over the symbol's size; for an affine
    /// transform, its transformed axes' lengths), and the rest of the transform (rotation, skew,
    /// flip, perspective) to apply after. So the slices survive every transform (Fireworks CS
    /// asks to drop them instead).
    fn nine_split(&self, ctx: &RenderCtx) -> Option<(Slices, Affine)> {
        let ElementKind::Instance { symbol, matrix, .. } = &self.kind else {
            return None;
        };
        let sym = ctx.symbols.iter().find(|s| s.id == *symbol)?;
        let nine = sym.nine?;
        let bitmap = sym.is_one_picture();
        if bitmap && !ctx.mx_perspective {
            let route = self.route(ctx)?;
            let nearest = ctx.deeper(self).interpolation == Resample::NearestNeighbor;
            return route.slices().map(|(mx, my)| (Slices::Picture(*mx, *my, nearest), *route.rest()));
        }
        let content = if ctx.mx_perspective { sym.sliced_bounds() } else { sym.content_bounds() }?;
        let (x, y, w, h) = content;
        let (x1, y1) = (x + w, y + h);
        let (mx, my, (sx, sy)) = crate::route::slices(nine, content, matrix)?;
        // (At its own size a Bitmap symbol is the one picture that is painted on.)
        if bitmap && (sx - 1.0).abs() < 1e-9 && (sy - 1.0).abs() < 1e-9 {
            return None;
        }
        let unstretch = Affine {
            a: 1.0 / sx,
            d: 1.0 / sy,
            ..Affine::IDENTITY
        };
        let rest = matrix.then(&unstretch);
        if !ctx.mx_perspective {
            // (What reaches past the box the slices are made for, such as paint, goes on with the
            // outer ones; or it would be filled with the pixels at the box's edge.)
            return Some((Slices::Correct(mx.endless(), my.endless()), rest));
        }
        // Upright, Fireworks CS compares its edges with where the symbol was placed.
        let upright = matrix.is_affine() && matrix.b.abs() < 1e-9 && matrix.c.abs() < 1e-9 && matrix.a > 0.0 && matrix.d > 0.0;
        let placed = self.raw.as_ref().filter(|r| upright && r.is("ALS")).and_then(|r| {
            let at = r.child("ATM")?;
            Some((at.float_of("M20")?, at.float_of("M21")?))
        });
        let edges = |at: f64, now: f64, s: f64, lo: f64, hi: f64| (at + lo - now - lo * s, at + hi - now - hi * s);
        let ax = Axis::new(mx, sx, placed.map(|p| edges(p.0, matrix.e, sx, x, x1)));
        let ay = Axis::new(my, sy, placed.map(|p| edges(p.1, matrix.f, sy, y, y1)));
        Some((Slices::Classic(Classic::new(ax, ay), [ax.grown_from(), ay.grown_from()]), rest))
    }

    /// The way an instance shows its symbol [as one picture](crate::Symbol::is_one_picture).
    pub fn route(&self, ctx: &RenderCtx) -> Option<Route> {
        let ElementKind::Instance { symbol, matrix, placing, .. } = &self.kind else { return None };
        let sym = ctx.symbols.iter().find(|s| s.id == *symbol)?;
        sym.is_one_picture().then(|| Route::new(sym, matrix, placing))?
    }

    /// What a 9-slice instance's look depends on besides its matrix and its symbol's objects, for the
    /// render cache: the guides, and how Classic slices it.
    pub(crate) fn nine_key(&self, ctx: &RenderCtx) -> Option<impl std::hash::Hash + use<>> {
        let ElementKind::Instance { symbol, .. } = &self.kind else { return None };
        let sym = ctx.symbols.iter().find(|s| s.id == *symbol)?;
        let (l, r, t, b) = sym.nine?;
        let edges = match self.nine_split(ctx)?.0 {
            Slices::Classic(_, edges) => Some(edges),
            Slices::Correct(..) | Slices::Picture(..) => None,
        };
        // (A Bitmap symbol's picture doesn't tell where its slices are.)
        let own = sym.content_bounds().filter(|_| sym.has_painting());
        let own = own.map(|(x, y, w, h)| [x, y, w, h].map(f64::to_bits));
        Some(([l, r, t, b].map(f64::to_bits), edges, own))
    }

    /// In Fireworks MX mode a perspective instance's contents are mapped one by one (paths and
    /// fill handles) with their effects applied afterwards at canvas size, as Fireworks MX draws
    /// them. 9-slice guides aren't a Fireworks MX feature and keep the warp.
    fn mapped_in_perspective(&self, ctx: &RenderCtx) -> bool {
        ctx.mx_perspective && self.nine_split(ctx).is_none()
    }

    fn instance_elements(&self, ctx: &RenderCtx) -> Option<Vec<Element>> {
        self.place_children(self.symbol_elements(ctx)?, ctx)
    }

    /// `out`, objects in this instance's symbol space, placed on the canvas as it shows them.
    fn place_children(&self, mut out: Vec<Element>, ctx: &RenderCtx) -> Option<Vec<Element>> {
        let ElementKind::Instance { symbol, matrix, placing, .. } = &self.kind else {
            return None;
        };
        let split = self.nine_split(ctx);
        out.iter_mut().for_each(Element::settle_preview);
        if let Some((slices, rest)) = split {
            let inner = ctx.deeper(self);
            let plain = rest.is_affine()
                && (rest.a - 1.0).abs() < 1e-9
                && rest.b.abs() < 1e-9
                && rest.c.abs() < 1e-9
                && (rest.d - 1.0).abs() < 1e-9;
            if matches!(slices, Slices::Picture(..)) {
                let method = ctx.deeper(self).interpolation;
                out.iter_mut().for_each(|e| {
                    slices.apply(e, &inner);
                    if rest != Affine::IDENTITY {
                        map_instance_child(e, &rest, method, true);
                    }
                });
                return Some(out);
            }
            out.iter_mut().for_each(|e| {
                slices.apply(e, &inner);
                if plain {
                    e.translate(rest.e / rest.i, rest.f / rest.i);
                } else {
                    e.transform_attrs(&rest, Resample::Bilinear, Attributes::INSTANCE);
                }
            });
            return Some(out);
        }
        let method = ctx.deeper(self).interpolation;
        let sym = ctx.symbols.iter().find(|s| s.id == *symbol);
        // A Bitmap symbol's picture stays where it is when painting makes it bigger. Drawn as objects,
        // what was painted and erased stays exactly on the art.
        if sym.is_some_and(crate::Symbol::has_painting) {
            let matrix = crate::retouch::drawn_matrix(matrix, placing);
            out.iter_mut().for_each(|e| map_instance_child(e, &matrix, method, true));
            return Some(out);
        }
        // Given an exact size that covers whole pixels, all its bitmaps go on them (one inside it
        // rarely does by itself): two halves make the same size as a whole one.
        let content = sym.and_then(crate::Symbol::content_bounds);
        let whole = *placing == Placing::Exact && content.is_some_and(|b| covers_whole_pixels(b, matrix));
        let placing = if whole { Placing::Grid } else { *placing };
        out.iter_mut().for_each(|e| map_placed_child(e, matrix, &placing, method));
        Some(out)
    }

    /// Make a transform's preview picture (its own, or of an object in it) the object itself: in an
    /// instance it is placed as any bitmap. (Turning an object in a Symbol Editor, at a zoom where
    /// that is slow, the symbol's instances drew the picture where it was in the symbol.)
    fn settle_preview(&mut self) {
        if let Some(b) = self.preview.take() {
            self.kind = ElementKind::Bitmap(std::sync::Arc::unwrap_or_clone(b));
            self.effects.clear();
            self.raw = None;
            return;
        }
        match &mut self.kind {
            ElementKind::Group(children) => children.iter_mut().for_each(Self::settle_preview),
            ElementKind::Masked { content, mask, .. } => {
                content.iter_mut().for_each(Self::settle_preview);
                mask.settle_preview();
            }
            _ => {}
        }
    }

    /// Make the instances in it, however deep, groups of the objects they show, which slices can stretch.
    fn open_instances(&mut self, ctx: &RenderCtx) {
        match &mut self.kind {
            ElementKind::Group(children) => children.iter_mut().for_each(|c| c.open_instances(ctx)),
            ElementKind::Masked { content, mask, .. } => {
                content.iter_mut().for_each(|c| c.open_instances(ctx));
                mask.open_instances(ctx);
            }
            ElementKind::Instance { .. } => {
                let inner = ctx.deeper(self);
                self.open_instance(ctx);
                self.open_instances(&inner);
            }
            _ => {}
        }
    }

    /// Make an instance a group of the objects it shows. One in perspective becomes its picture.
    pub(crate) fn open_instance(&mut self, ctx: &RenderCtx) {
        let ElementKind::Instance { matrix, .. } = &self.kind else { return };
        self.kind = if matrix.is_affine() {
            ElementKind::Group(self.instance_elements(ctx).unwrap_or_default())
        } else {
            // (Too big for a picture: what is around its middle.)
            let middle = || {
                let (x, y, w, h) = self.deep_bounds(ctx)?;
                let (x0, y0, x1, y1) = perspective_window(x + w / 2.0, y + h / 2.0);
                Some((x0, y0, (x1 - x0) as u32, (y1 - y0) as u32))
            };
            let picture = self.full_region(ctx).or_else(middle).and_then(|(x, y, w, h)| {
                let (image, dx, dy) = self.rasterize(x, y, w, h, ctx)?;
                Some(ElementKind::Bitmap(Bitmap { x: x + dx, y: y + dy, image }))
            });
            picture.unwrap_or(ElementKind::Group(Vec::new()))
        };
        self.raw = None;
    }

    /// The box of what is drawn: a transform's preview picture, or else the [bounds](Self::bounds).
    pub(crate) fn shown_bounds(&self) -> Option<(f64, f64, f64, f64)> {
        let picture = self.preview.as_ref();
        picture.map(|b| (b.x as f64, b.y as f64, b.image.width() as f64, b.image.height() as f64)).or_else(|| self.bounds())
    }

    /// Bounds including symbol instances whose bounds weren't known when the file was read
    /// (instances nested inside symbols): computed from the symbol's contents.
    pub fn deep_bounds(&self, ctx: &RenderCtx) -> Option<(f64, f64, f64, f64)> {
        if ctx.depth >= MAX_SYMBOL_DEPTH {
            return None;
        }
        // What's drawn while a transform is previewed (the render cache anchors on this).
        if self.preview.is_some() {
            return self.shown_bounds();
        }
        let union = union_rects;
        match &self.kind {
            ElementKind::Instance {
                matrix, bounds: None, ..
            } => {
                let inner = ctx.deeper(self);
                let kids = self.symbol_elements(ctx)?;
                let (x, y, w, h) = union(&mut kids.iter().filter_map(|c| c.deep_bounds(&inner)))?;
                Some(matrix.map_rect(x, y, w, h))
            }
            ElementKind::Group(children) => union(&mut children.iter().filter_map(|c| c.deep_bounds(ctx))),
            _ => self.bounds(),
        }
    }

    /// An animation symbol at step `k` of its animation: its placement with the step's movement,
    /// scale and turn added (about the centre of its bounds) and its opacity scaled by the step's.
    /// Other objects are returned unchanged.
    pub fn animation_step(&self, k: usize) -> Element {
        let mut el = self.clone();
        if let ElementKind::Instance {
            matrix, bounds, anim, ..
        } = &mut el.kind
        {
            let center = bounds.map_or((matrix.e, matrix.f), |(x, y, w, h)| (x + w / 2.0, y + h / 2.0));
            let (m, alpha) = anim.step(k.min(u32::MAX as usize) as u32, center);
            *matrix = m.then(matrix);
            *bounds = bounds.map(|(x, y, w, h)| m.map_rect(x, y, w, h));
            el.opacity *= alpha as f32 / 255.0;
        }
        el
    }

    /// The objects an instance's symbol shows in the current frame, in symbol space.
    pub(crate) fn symbol_elements(&self, ctx: &RenderCtx) -> Option<Vec<Element>> {
        let ElementKind::Instance { symbol, .. } = &self.kind else {
            return None;
        };
        if ctx.depth >= MAX_SYMBOL_DEPTH || ctx.inside_symbol(*symbol) {
            return None;
        }
        let sym = ctx.symbols.iter().find(|s| s.id == *symbol)?;
        // Buttons show their Up state; animations play along with the document's frames.
        let frame = if sym.kind == crate::SymbolKind::Button {
            0
        } else {
            ctx.frame % sym.frames.max(1)
        };
        let art = sym.art(frame);
        if !sym.has_painting() {
            return Some(art);
        }
        // One picture at the symbol's resolution. (Too big for that: its objects.) Sliced in Classic
        // its objects too: Fireworks CS slices each for itself.
        let inner = ctx.deeper(self);
        let sliced = matches!(self.nine_split(ctx), Some((Slices::Classic(..), _)));
        // (Scaled up, the edge of a mask as big as the art would soften the art's.)
        let sharp = !sym.is_one_picture() || self.shows_sharp_art(ctx);
        let room = if sliced || !sharp { 0 } else { 2 };
        let objects = || crate::cache::kept_symbol_objects(&art, &sym.retouch, room, &inner, || sym.plain_objects(frame, &inner, room));
        if sliced || sharp {
            return Some(objects());
        }
        let picture = crate::cache::kept_symbol_picture(&art, &sym.retouch, &inner);
        Some(picture.map_or_else(objects, |b| b.map(|b| Element::new(ElementKind::Bitmap(b))).into_iter().collect()))
    }

    /// Whether this instance of a Bitmap symbol is drawn object by object, text and paths sharp at its
    /// size, though it is painted on as one picture: one that is scaled or turned and has any. (In a
    /// perspective or sliced it stays the one picture; without text or paths that looks the same.)
    pub fn shows_sharp_art(&self, ctx: &RenderCtx) -> bool {
        fn drawn(e: &Element) -> bool {
            match &e.kind {
                ElementKind::Bitmap(_) => false,
                ElementKind::Group(children) => children.iter().any(drawn),
                ElementKind::Masked { content, mask, .. } => content.iter().any(drawn) || drawn(mask),
                _ => true,
            }
        }
        let ElementKind::Instance { symbol, matrix: m, .. } = &self.kind else { return false };
        let own_size = [m.a / m.i - 1.0, m.d / m.i - 1.0, m.b, m.c].iter().all(|v| v.abs() < 1e-9);
        let Some(sym) = ctx.symbols.iter().find(|s| s.id == *symbol) else { return false };
        let one = sym.is_one_picture() && sym.nine.is_none() && m.is_affine() && !own_size;
        one && sym.art(ctx.frame % sym.frames.max(1)).iter().any(drawn)
    }

    /// The objects Break Apart makes of an instance, placed as it shows them.
    pub fn broken_apart(&self, ctx: &RenderCtx) -> Vec<Element> {
        let sym = match &self.kind {
            ElementKind::Instance { symbol, .. } => ctx.symbols.iter().find(|s| s.id == *symbol),
            _ => None,
        };
        match sym {
            // What was painted and erased as ordinary objects, not the one picture.
            Some(s) if s.has_painting() && !ctx.inside_symbol(s.id) => {
                let objects = s.plain_objects(ctx.frame % s.frames.max(1), &ctx.deeper(self), 0);
                self.place_children(objects, ctx).unwrap_or_default()
            }
            _ => self.pass_through_children(ctx),
        }
    }

    /// Apply a 9-slice mapping (see `firecraft_raster::nine`) to the element's geometry. Bitmaps
    /// are resampled; path anchors and control handles are mapped (handles as absolute points,
    /// so curves keep their shape in the fixed corners).
    pub fn map_nine(&mut self, mx: &AxisMap, my: &AxisMap) {
        self.map_slices(mx, my, false, &|b| b.stretch(mx, my));
    }

    /// [`map_nine`](Self::map_nine) with bitmaps drawn by `map_bitmap`, and paths `cut` at
    /// the guides ([`Path::slice_points`]; the 9-slice Scaling tool gives the user's paths no more points).
    fn map_slices(&mut self, mx: &AxisMap, my: &AxisMap, cut: bool, map_bitmap: &dyn Fn(&mut Bitmap)) {
        match &mut self.kind {
            ElementKind::Bitmap(b) => map_bitmap(b),
            ElementKind::Path(p) if cut => {
                let guides = |m: &AxisMap| if m.nine { vec![m.lo + m.m1, m.hi - m.m2] } else { Vec::new() };
                p.slice_points((&guides(mx), &guides(my)), |x| mx.apply(x), |y| my.apply(y));
            }
            ElementKind::Path(p) => p.map_points(|x| mx.apply(x), |y| my.apply(y)),
            ElementKind::Text(Text { cached: Some(b), .. }) | ElementKind::Other { cached: Some(b), .. } => {
                map_bitmap(b)
            }
            ElementKind::Group(children) => children.iter_mut().for_each(|c| c.map_slices(mx, my, cut, map_bitmap)),
            ElementKind::Masked {
                content, mask, cache, ..
            } => {
                content.iter_mut().for_each(|c| c.map_slices(mx, my, cut, map_bitmap));
                mask.map_slices(mx, my, cut, map_bitmap);
                if let Some(c) = cache {
                    c.map_slices(mx, my, cut, map_bitmap);
                }
            }
            _ => {}
        }
    }

    /// The element's own pixels before opacity, blend mode and effects, as an image and its
    /// position in `out` coordinates (`out`'s top-left is canvas (`ox`, `oy`), size `w` x `h`).
    pub fn rasterize(
        &self,
        ox: i64,
        oy: i64,
        w: u32,
        h: u32,
        ctx: &RenderCtx,
    ) -> Option<(RgbaImage, i64, i64)> {
        match &self.kind {
            ElementKind::Bitmap(b) => Some((b.image.clone(), b.x - ox, b.y - oy)),
            ElementKind::Text(Text { cached: Some(b), .. }) | ElementKind::Other { cached: Some(b), .. } => {
                Some((b.image.clone(), b.x - ox, b.y - oy))
            }
            ElementKind::Path(p) => self.rasterize_path(p, ox, oy, w, h, ctx),
            ElementKind::Group(children) => {
                let mut layer = RgbaImage::new(w, h, Rgba::TRANSPARENT);
                children
                    .iter()
                    .for_each(|c| c.render_onto(&mut layer, ox, oy, ctx));
                Some((layer, 0, 0))
            }
            ElementKind::Instance { matrix, .. }
                if !matrix.is_affine() && !self.mapped_in_perspective(ctx) =>
            {
                self.rasterize_in_perspective(matrix, ox, oy, w, h, ctx)
            }
            ElementKind::Instance { matrix, .. } => {
                let children = self.instance_elements(ctx)?;
                let mut inner = ctx.deeper(self);
                // Only perspective instances mapped the Fireworks MX way reach here unwarped.
                inner.canvas_textures |= !matrix.is_affine();
                let mut layer = RgbaImage::new(w, h, Rgba::TRANSPARENT);
                children
                    .iter()
                    .for_each(|c| c.render_onto(&mut layer, ox, oy, &inner));
                Some((layer, 0, 0))
            }
            ElementKind::Masked { .. } => self.rasterize_masked(ox, oy, w, h, ctx),
            _ => None,
        }
    }

    /// A path: its fill and stroke, drawn over its bounds clipped to the output.
    fn rasterize_path(
        &self,
        p: &Path,
        ox: i64,
        oy: i64,
        w: u32,
        h: u32,
        ctx: &RenderCtx,
    ) -> Option<(RgbaImage, i64, i64)> {
        // Render only the path's bounds (plus stroke), clipped to the output.
        let (bx, by, bw, bh) = self.bounds()?;
        let feather = p.fill.as_ref().map_or(0.0, |f| f.feather as f64 + 2.0);
        let pad = p
            .stroke
            .as_ref()
            .map_or(2.0, crate::stroke_fw::margin)
            .max(feather);
        let x0 = ((bx - pad).floor() as i64 - ox).max(0);
        let y0 = ((by - pad).floor() as i64 - oy).max(0);
        let x1 = ((bx + bw + pad).ceil() as i64 - ox).min(w as i64);
        let y1 = ((by + bh + pad).ceil() as i64 - oy).min(h as i64);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let mut layer = RgbaImage::new((x1 - x0) as u32, (y1 - y0) as u32, Rgba::TRANSPARENT);
        let (fx, fy) = (-((ox + x0) as f64), -((oy + y0) as f64));
        // "Draw fill over stroke" (`FOTb`): the fill goes on a layer of its own, laid over
        // the stroke afterwards.
        let fill_over = p.stroke.is_some()
            && p.fill.is_some()
            && self.raw.as_ref().and_then(|r| r.bool_of("FOT")).unwrap_or(false);
        let mut stroke_layer = None;
        if fill_over {
            let mut st = RgbaImage::new(layer.width(), layer.height(), Rgba::TRANSPARENT);
            if let Some(s) = &p.stroke {
                crate::stroke_fw::draw(&mut st, p, s, self.raw.as_ref(), (fx, fy));
            }
            stroke_layer = Some(st);
        }
        if let Some(f) = &p.fill {
            self.paint_path_fill(&mut layer, p, f, (fx, fy), (ox + x0, oy + y0), ctx);
        }
        match stroke_layer {
            Some(mut st) => {
                for (d, f) in st.pixels_mut().iter_mut().zip(layer.pixels()) {
                    *d = d.over(*f, 255);
                }
                layer = st;
            }
            None => {
                if let Some(s) = &p.stroke {
                    crate::stroke_fw::draw(&mut layer, p, s, self.raw.as_ref(), (fx, fy));
                }
            }
        }
        Some((layer, x0, y0))
    }

    /// A path's fill on `layer`, whose pixel (0, 0) is canvas `at`; (`fx`, `fy`) is the canvas
    /// origin in layer coordinates.
    fn paint_path_fill(
        &self,
        layer: &mut RgbaImage,
        p: &Path,
        f: &Fill,
        (fx, fy): (f64, f64),
        at: (i64, i64),
        ctx: &RenderCtx,
    ) {
            // Shade in canvas coordinates (the layer's pixel + its canvas offset).
            // Fireworks samples gradients at the pixel's integer coordinate (its
            // top-left corner), not its centre (measured on Folds/Pinch/Waves).
            let shade = |x: f64, y: f64| fill_color_at(f, x - 0.5 - fx, y - 0.5 - fy);
            // Coverage as Fireworks MX rasterizes it (stroke_fw::fill_coverage).
            let (lw, lh) = (layer.width(), layer.height());
            if f.feather > 0 {
                let r = (f.feather as usize).min(1024);
                let cover = crate::stroke_fw::fill_coverage(
                    p,
                    self.raw.as_ref(),
                    (fx + r as f64, fy + r as f64),
                    (lw + 2 * r as u32, lh + 2 * r as u32),
                    true,
                );
                fill_feathered_from(layer, &cover, r, &shade);
            } else {
                let cover =
                crate::stroke_fw::fill_coverage(p, self.raw.as_ref(), (fx, fy), (lw, lh), f.anti_alias);
                for (i, &c) in cover.iter().enumerate() {
                    if c == 0 {
                        continue;
                    }
                    let (x, y) = ((i % lw as usize) as i64, (i / lw as usize) as i64);
                    if let Some(d) = layer.get(x, y) {
                        layer.set(x, y, d.over(shade(x as f64 + 0.5, y as f64 + 0.5), c));
                    }
                }
            }
            let origin = if ctx.canvas_textures {
                (0.0, 0.0)
            } else {
                crate::stroke_fw::texture_origin(p)
            };
            apply_fill_texture(layer, f, origin, at);
    }

    /// A symbol instance in perspective: the symbol drawn flat (sliced first, for a 9-slice symbol),
    /// then its pixels warped.
    fn rasterize_in_perspective(
        &self,
        matrix: &Affine,
        ox: i64,
        oy: i64,
        w: u32,
        h: u32,
        ctx: &RenderCtx,
    ) -> Option<(RgbaImage, i64, i64)> {
        // Perspective: render the symbol flat, then warp its pixels (exact for fills and
        // effects, unlike mapping the geometry, which is the Fireworks MX preference). A 9-slice
        // symbol is rendered sliced at the instance's stretch, then warped by the rest of the
        // transform.
        let mut children = self.symbol_elements(ctx)?;
        children.iter_mut().for_each(Element::settle_preview);
        let nine = self.nine_split(ctx);
        let inner = ctx.deeper(self);
        if let Some((slices, _)) = &nine {
            children.iter_mut().for_each(|c| slices.apply(c, &inner));
        }
        let matrix = nine.as_ref().map_or(*matrix, |(_, rest)| *rest);
        let matrix = &matrix;
        // What the contents reach, effects and strokes included.
        let extent = |children: &[Element]| contents_extent(children, &inner);
        let (x0, y0, x1, y1) = extent(&children)?;
        // Vector contents are drawn at the size they're seen, so an enlarged symbol
        // resolves detail instead of magnifying its pixels.
        // (What was painted and erased is magnified with them.)
        let ElementKind::Instance { symbol, .. } = &self.kind else { return None };
        let painted = ctx.symbols.iter().find(|s| s.id == *symbol && s.has_painting() && !s.is_one_picture());
        let redraws = |c: &Element| redraws_at_any_scale(c) || painted.is_some_and(|s| is_painted_art(c, &s.retouch));
        let detail = if nine.is_none() && children.iter().all(redraws) {
            warp_detail(matrix, (x0, y0, x1, y1))
        } else {
            1.0
        };
        let key = crate::cache::contents_key(&children, &inner, detail);
        let crate::cache::Kept {
            image: flat,
            x: fx,
            y: fy,
            ..
        } = crate::cache::warp_source(key, || {
            let mut children = children.clone();
            if detail > 1.0 {
                let up = Affine {
                    a: detail,
                    d: detail,
                    ..Affine::IDENTITY
                };
                // Drawn larger: every effect at the larger size, exactly (not rounded as Scale
                // Attributes rounds them), members' included.
                fn upscale(c: &mut Element, factor: f32) {
                    for x in &mut c.effects {
                        x.effect = x.effect.as_ref().and_then(|e| e.scaled(factor));
                    }
                    match &mut c.kind {
                        ElementKind::Group(children) => children.iter_mut().for_each(|c| upscale(c, factor)),
                        ElementKind::Masked { content, mask, .. } => {
                            content.iter_mut().for_each(|c| upscale(c, factor));
                            upscale(mask, factor);
                        }
                        _ => {}
                    }
                }
                children.iter_mut().for_each(|c| {
                    c.transform_attrs(&up, Resample::Bilinear, Attributes::DRAWN);
                    upscale(c, detail as f32);
                });
            }
            let (x0, y0, x1, y1) = extent(&children)?;
            let (fx, fy) = (x0.floor() as i64 - 2, y0.floor() as i64 - 2);
            let (fw, fh) = (
                (x1.ceil() as i64 + 2 - fx).max(1),
                (y1.ceil() as i64 + 2 - fy).max(1),
            );
            if fw * fh > 1 << 26 {
                return None;
            }
            let mut flat = RgbaImage::new(fw as u32, fh as u32, Rgba::TRANSPARENT);
            children
                .iter()
                .for_each(|c| c.render_onto(&mut flat, fx, fy, &inner));
            Some(crate::cache::Kept {
                image: std::sync::Arc::new(flat),
                x: fx,
                y: fy,
                ms: 0.0,
            })
        })?;
        let layer = warp_pixels(flat.as_ref(), (fx, fy), matrix, detail, (ox, oy, w, h))?;
        Some((layer, 0, 0))
    }

    /// A masked object: its content through the mask, and the mask's own fill and stroke when it
    /// shows them.
    fn rasterize_masked(
        &self,
        ox: i64,
        oy: i64,
        w: u32,
        h: u32,
        ctx: &RenderCtx,
    ) -> Option<(RgbaImage, i64, i64)> {
        let ElementKind::Masked {
            content,
            mask,
            mode,
            flags,
            ..
        } = &self.kind
        else {
            return None;
        };
        let mut layer = RgbaImage::new(w, h, Rgba::TRANSPARENT);
        content.iter().for_each(|c| c.render_kept(&mut layer, ox, oy, ctx));
        if !flags.enabled {
            return Some((layer, 0, 0));
        }
        let coverage = mask_coverage(mask, *mode, ox, oy, w, h, ctx);
        for (p, &m) in layer.pixels_mut().iter_mut().zip(coverage.pixels()) {
            p.a = (p.a as u32 * m.a as u32 / 255) as u8;
        }
        // "Show fill and stroke": the mask's fill under the content and its stroke over
        // it (path outline and alpha channel masks; a grayscale mask never shows).
        // Measured in Fireworks MX (pasteInside.png): content clipped to the path, the
        // path's wide stroke covering the content's edge.
        if flags.show_attrs && *mode != MaskMode::Grayscale {
            let mut under = RgbaImage::new(w, h, Rgba::TRANSPARENT);
            let mut fill = (**mask).clone();
            fill.visible = true;
            strip_paint(&mut fill, false);
            fill.render_onto(&mut under, ox, oy, ctx);
            under.draw_blend_with(&layer, 0, 0, 255, BlendMode::Normal, ctx.math);
            let mut stroke = (**mask).clone();
            stroke.visible = true;
            if strip_paint(&mut stroke, true) {
                stroke.render_onto(&mut under, ox, oy, ctx);
            }
            return Some((under, 0, 0));
        }
        Some((layer, 0, 0))
    }

    /// Composite this element onto `out` (whose top-left is canvas (`ox`, `oy`)).
    /// Whether drawing passes straight through to the children (a group or symbol instance
    /// with no effects, full opacity and Normal blending): each child blends with what lies
    /// beneath on its own.
    pub fn is_pass_through(&self) -> bool {
        // A transform preview is drawn as its picture: the members aren't drawn (a plain symbol
        // instance, entered here, ignored its preview and was redrawn in place on every frame of
        // a Ctrl move or a Scale tool drag).
        let plain = self.preview.is_none()
            && self.opacity >= 100.0
            && self.blend == BlendMode::Normal
            && self.effects.iter().all(|e| e.active().is_none());
        plain
            && match &self.kind {
                ElementKind::Group(_) => true,
                ElementKind::Instance { matrix, .. } => matrix.is_affine(),
                _ => false,
            }
    }

    /// The children a pass-through element draws (see [`is_pass_through`](Self::is_pass_through)).
    pub fn pass_through_children(&self, ctx: &RenderCtx) -> Vec<Element> {
        match &self.kind {
            ElementKind::Group(children) => children.clone(),
            ElementKind::Instance { .. } => self.instance_elements(ctx).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    /// The opacity byte used when blending.
    pub fn opacity_byte(&self) -> u8 {
        (self.opacity.clamp(0.0, 100.0) as f64 * 255.0 / 100.0).round() as u8
    }

    /// The object's own pixels after its effects, before opacity and blending, as an image and
    /// its position relative to the output area's top-left (canvas (`ox`, `oy`), `w` x `h`).
    pub fn pixels(&self, ox: i64, oy: i64, w: u32, h: u32, ctx: &RenderCtx) -> Option<(RgbaImage, i64, i64)> {
        if let Some(b) = &self.preview {
            return Some((b.image.clone(), b.x - ox, b.y - oy));
        }
        let active: Vec<&Effect> = self.effects.iter().filter_map(|e| e.active()).collect();
        let baked = matches!(&self.kind, ElementKind::Text(t) if t.baked_effects && !t.edited);
        if active.is_empty() || baked {
            return self.rasterize(ox, oy, w, h, ctx);
        }
        // Effects can draw outside the object (shadows, glows, blurs) and are affected by the
        // object's pixels beyond the output's edge (a blur near the canvas edge): rasterize the
        // output area grown by the effect margin, and give the object that margin of padding.
        // (What negative glows cut is cut from the object's edge, not from this area's.)
        let cut = active.iter().map(|e| e.cut()).sum::<f32>().min(500.0).ceil() as i64;
        // Each effect draws around what the ones before it left, so their margins add up.
        let m = i64::from(active.iter().map(|e| e.margin()).sum::<u32>()) + cut;
        let (ew, eh) = (w as i64 + 2 * m, h as i64 + 2 * m);
        if ew * eh > 1 << 28 {
            return None;
        }
        // A symbol's or group's contents can be slow to draw (members' own blurs) and are often
        // the same while only these effects change (tubes.png turns an instance's hue frame by
        // frame): keep them.
        let (img, x, y) = if matches!(
            self.kind,
            ElementKind::Instance { .. } | ElementKind::Group(_) | ElementKind::Masked { .. }
        ) {
            crate::cache::kept_contents(self, (ox - m, oy - m, ew as u32, eh as u32), ctx, || {
                self.rasterize(ox - m, oy - m, ew as u32, eh as u32, ctx)
            })?
        } else {
            self.rasterize(ox - m, oy - m, ew as u32, eh as u32, ctx)?
        };
        let (bx, by) = ((x - m).max(0), (y - m).max(0));
        let bw = ((x + img.width() as i64 + m).min(ew) - bx).max(0) as u32;
        let bh = ((y + img.height() as i64 + m).min(eh) - by).max(0) as u32;
        if bw == 0 || bh == 0 {
            return None;
        }
        let mut buf = RgbaImage::new(bw, bh, Rgba::TRANSPARENT);
        // The object's pixel rectangle, where the classic filters work: a bitmap's own
        // rectangle (its transparent pixels' colour included: Fireworks' filters see it),
        // otherwise its visible pixels. Effects that draw outside it widen it for the next.
        let (dx, dy) = (x - bx, y - by);
        let mut region = if matches!(self.kind, ElementKind::Bitmap(_)) {
            buf.copy_from(&img, dx, dy);
            let (x0, y0) = (dx.max(0), dy.max(0));
            let x1 = (dx + img.width() as i64).min(bw as i64);
            let y1 = (dy + img.height() as i64).min(bh as i64);
            Some((x0 as u32, y0 as u32, (x1 - x0).max(0) as u32, (y1 - y0).max(0) as u32))
        } else {
            buf.draw(&img, dx, dy, 255);
            None
        };
        // Where plug-ins anchor their patterns: a bitmap's own rectangle, otherwise one pixel
        // above and left of the object's visible pixels (Splat's Edges on paths: best fit on
        // plugin_test_windows.png, not exact).
        let origin = match region {
            Some(_) => (dx, dy),
            None => firecraft_raster::filters::alpha_bounds(&buf).map_or((dx, dy), |b| (b.0 as i64 - 1, b.1 as i64 - 1)),
        };
        // The object's picture as Fireworks MX sizes it, which a negative glow cuts (measured,
        // docs/behavior/effects.md): what shows, with a symbol's or group's bitmaps whole, then
        // grown (or cut) by each effect whether or not that shows.
        let corners = |(x, y, w, h): (f64, f64, f64, f64)| (x, y, x + w, y + h);
        let seen = |buf: &RgbaImage| {
            let (x, y, w, h) = firecraft_raster::filters::alpha_bounds(buf)?;
            Some((f64::from(x), f64::from(y), f64::from(w), f64::from(h)))
        };
        // (Without a cut, a glow ends by itself before the picture does.)
        let whole = if cut > 0 { self.drawn_bitmaps(ctx) } else { None };
        let (left, top) = ((ox - m + bx) as f64, (oy - m + by) as f64);
        let whole = whole.map(|(x, y, w, h)| (x - left, y - top, w, h));
        let mut picture = union_rects(&mut whole.into_iter().chain(seen(&buf))).map_or((0.0, 0.0, 0.0, 0.0), corners);
        let own = picture;
        // The picture all the effects need together, where a blur's window ends.
        let mut frame = picture;
        active.iter().fold(picture, |p, e| {
            let p = e.extent(p);
            frame = (frame.0.min(p.0), frame.1.min(p.1), frame.2.max(p.2), frame.3.max(p.3));
            p
        });
        for e in &active {
            let visible = firecraft_raster::filters::alpha_bounds(&buf);
            let r = match (region, visible) {
                (Some(a), Some(b)) => firecraft_raster::filters::union(a, b),
                (a, b) => a.or(b).unwrap_or((0, 0, 0, 0)),
            };
            region = Some(r);
            // Outside the object's own picture Fireworks MX keeps twice as much as the glow leaves
            // of an earlier effect's reach (a shadow reaching 7 px, then an offset of -6: 2 px).
            let now = e.extent(picture);
            let keep = (
                now.0 - (own.0 - now.0).max(0.0),
                now.1 - (own.1 - now.1).max(0.0),
                now.2 + (now.2 - own.2).max(0.0),
                now.3 + (now.3 - own.3).max(0.0),
            );
            let keep = if matches!(e, Effect::GaussianBlur { .. }) { frame } else { keep };
            e.apply_at(&mut buf, ctx.math, r, origin, keep);
            picture = match e {
                Effect::Shadow { .. } | Effect::Glow { .. } | Effect::Bevel(_) | Effect::GaussianBlur { .. } => now,
                _ => seen(&buf).map(corners).map_or(picture, |s| {
                    (picture.0.min(s.0), picture.1.min(s.1), picture.2.max(s.2), picture.3.max(s.3))
                }),
            };
        }
        Some((buf, bx - m, by - m))
    }

    /// The rectangle around the bitmaps this draws, as drawn (whole, turned ones with their empty
    /// corners), itself, in a group or in a symbol. Those with effects of their own count only by
    /// what shows of them (measured with a shadow in a group).
    fn drawn_bitmaps(&self, ctx: &RenderCtx) -> Option<(f64, f64, f64, f64)> {
        let plain = |c: &Element| c.visible && c.effects.iter().all(|e| e.active().is_none());
        match &self.kind {
            ElementKind::Bitmap(b) => Some((b.x as f64, b.y as f64, f64::from(b.image.width()), f64::from(b.image.height()))),
            ElementKind::Group(children) => {
                union_rects(&mut children.iter().filter(|c| plain(c)).filter_map(|c| c.drawn_bitmaps(ctx)))
            }
            ElementKind::Instance { matrix, .. } if matrix.is_affine() => {
                let inner = ctx.deeper(self);
                let children = self.instance_elements(ctx)?;
                union_rects(&mut children.iter().filter(|c| plain(c)).filter_map(|c| c.drawn_bitmaps(&inner)))
            }
            _ => None,
        }
    }

    /// How far the object's effects reach beyond it together: each draws around what the ones
    /// before it left.
    pub fn effect_margin(&self) -> i64 {
        i64::from(self.effects.iter().filter_map(|e| e.active()).map(|e| e.margin()).sum::<u32>())
    }

    /// The area to render the whole object in: its bounds grown by its stroke and effects,
    /// as (x, y, w, h) in canvas pixels. `None` when unknown or huge (then only the visible
    /// part is rendered).
    pub fn full_region(&self, ctx: &RenderCtx) -> Option<(i64, i64, u32, u32)> {
        const MAX_PIXELS: i64 = 40_000_000;
        // Above this it is worth finding out where one in perspective has pixels.
        const LARGE: i64 = 2_000_000;
        if let Some(b) = &self.preview {
            return Some((b.x, b.y, b.image.width(), b.image.height()));
        }
        let (bx, by, bw, bh) = self.deep_bounds(ctx)?;
        if !(bx.is_finite() && by.is_finite() && bw.is_finite() && bh.is_finite()) {
            return None;
        }
        if let Some(reach) = self.perspective_reach(ctx) {
            return Some(reach);
        }
        // A symbol instance or group with effects is drawn whole before the effects run, so the
        // area must hold its members' strokes and effects too (foo3: a 72 px stroke inside a
        // symbol with Brightness/Contrast was cut 30 px short; max_stroke is 0 for instances).
        // A masked object shows what its mask reveals, and the mask's effects reveal too
        // (circles_hi_mask3: a bitmap mask's glow was cut off at the bitmap's edge).
        let reach = || match &self.kind {
            ElementKind::Masked { content, flags, .. } if !flags.enabled => {
                union_rects(&mut content.iter().filter_map(|c| c.visual_bounds(ctx)))
            }
            ElementKind::Masked { mask, .. } => mask.visual_bounds(ctx),
            _ => self.contents_visual_bounds(ctx),
        };
        let (bx, by, bw, bh, stroke) = match &self.kind {
            ElementKind::Instance { .. } | ElementKind::Group(_) | ElementKind::Masked { .. } => {
                let (x, y, w, h) = crate::cache::kept_reach(self, ctx, reach)
                    .filter(|b| b.0.is_finite() && b.1.is_finite() && b.2.is_finite() && b.3.is_finite())
                    .map_or((bx, by, bw, bh), |c| union_rects(&mut [c, (bx, by, bw, bh)].into_iter()).unwrap_or(c));
                (x, y, w, h, 0)
            }
            _ => (bx, by, bw, bh, self.max_stroke().ceil() as i64),
        };
        let m = self.effect_margin() + stroke + 2;
        let region = |(bx, by, bw, bh): (f64, f64, f64, f64), most: i64| {
            let (x, y) = (bx.floor() as i64 - m, by.floor() as i64 - m);
            let (w, h) = ((bx + bw).ceil() as i64 + m - x, (by + bh).ceil() as i64 + m - y);
            (w > 0 && h > 0 && w.saturating_mul(h) <= most).then_some((x, y, w as u32, h as u32))
        };
        let all = (bx, by, bw, bh);
        region(all, LARGE)
            .or_else(|| region(self.warped_pixels_box(ctx)?, MAX_PIXELS))
            .or_else(|| region(all, MAX_PIXELS))
    }

    /// Where an instance in perspective has pixels: a transparent corner of a bitmap in it that comes near
    /// the perspective's horizon makes its box enormous (4569 x 15556 for a shape 220 pixels wide,
    /// circles_hi_bs3_rot2_fc.png). `None`: not in perspective, sliced, or reaching the horizon.
    pub fn warped_pixels_box(&self, ctx: &RenderCtx) -> Option<(f64, f64, f64, f64)> {
        let ElementKind::Instance { matrix, .. } = &self.kind else { return None };
        if matrix.is_affine() || self.nine_split(ctx).is_some() {
            return None;
        }
        let inner = ctx.deeper(self);
        let children = self.symbol_elements(ctx)?;
        let (x, y, w, h) = union_rects(&mut children.iter().filter(|c| c.visible).filter_map(|c| match &c.kind {
            ElementKind::Bitmap(b) if c.effect_margin() == 0 && c.preview.is_none() => {
                let (x, y, w, h) = b.image.content_rect()?;
                Some((b.x as f64 + f64::from(x), b.y as f64 + f64::from(y), f64::from(w), f64::from(h)))
            }
            _ => c.visual_bounds(&inner),
        }))?;
        // All of it on this side of the horizon.
        let depth = |x: f64, y: f64| (matrix.g * x + matrix.h * y + matrix.i) * matrix.i.signum();
        let near = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)].iter().all(|p| depth(p.0, p.1) > 1e-9);
        near.then(|| matrix.map_rect(x, y, w, h))
    }

    /// The region of a perspective instance whose contents have strokes or effects, which reach
    /// past the bounds stored for it. Warped reach is mapped through the instance's matrix.
    fn perspective_reach(&self, ctx: &RenderCtx) -> Option<(i64, i64, u32, u32)> {
        const MAX_PIXELS: i64 = 40_000_000;
        let ElementKind::Instance { matrix, .. } = &self.kind else {
            return None;
        };
        if matrix.is_affine() || !self.effects.is_empty() {
            return None;
        }
        let children = self.symbol_elements(ctx)?;
        if children
            .iter()
            .all(|c| c.effect_margin() == 0 && c.max_stroke() == 0.0)
        {
            return None;
        }
        let inner = ctx.deeper(self);
        let (bx, by, bw, bh) = self.deep_bounds(ctx)?;
        let (mut x0, mut y0, mut x1, mut y1) = (bx, by, bx + bw, by + bh);
        if self.mapped_in_perspective(ctx) {
            for c in &children {
                let mut moved = c.clone();
                map_instance_child(&mut moved, matrix, inner.interpolation, false);
                if let Some((rx, ry, rw, rh)) = moved.full_region(&inner) {
                    x0 = x0.min(rx as f64);
                    y0 = y0.min(ry as f64);
                    x1 = x1.max((rx + i64::from(rw)) as f64);
                    y1 = y1.max((ry + i64::from(rh)) as f64);
                }
            }
        } else {
            // Warped: what reaches past the contents is enlarged as much as they are. (Mapping the
            // reach itself isn't safe: it can land behind the perspective's horizon.)
            let reach = children
                .iter()
                .map(|c| c.effect_margin() as f64 + c.max_stroke())
                .fold(0.0, f64::max);
            let content = children
                .iter()
                .filter_map(|c| c.deep_bounds(&inner))
                .map(|(x, y, w, h)| (x, y, x + w, y + h))
                .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))?;
            let grow = reach * max_stretch(matrix, content).min(64.0);
            (x0, y0, x1, y1) = (x0 - grow, y0 - grow, x1 + grow, y1 + grow);
        }
        if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) || x0 > x1 {
            return None;
        }
        let (x, y) = (x0.floor() as i64 - 2, y0.floor() as i64 - 2);
        let (w, h) = (x1.ceil() as i64 + 2 - x, y1.ceil() as i64 + 2 - y);
        (w > 0 && h > 0 && w * h <= MAX_PIXELS).then_some((x, y, w as u32, h as u32))
    }

    /// The rectangle (x, y, w, h; not rounded) a copy of the object fills on the clipboard, as
    /// Fireworks MX sizes its picture (measured 2026-11-28, docs/behavior/clipboard.md): its
    /// bounds, a path's grown by its stroke ([`crate::stroke_fw::reach`]), a group's its
    /// members', then each of its effects in turn adds what it draws outside
    /// ([`Effect::extent`]: a shadow on its side, a glow all round). A symbol
    /// instance counts what its symbol draws, placed by its transform.
    pub fn picture_bounds(&self, ctx: &RenderCtx) -> Option<(f64, f64, f64, f64)> {
        let (x, y, w, h) = match &self.kind {
            ElementKind::Path(p) => {
                let (x, y, w, h) = self.bounds()?;
                let m = p.stroke.as_ref().map_or(0.0, crate::stroke_fw::reach);
                (x - m, y - m, w + 2.0 * m, h + 2.0 * m)
            }
            ElementKind::Group(children) => {
                union_rects(&mut children.iter().filter_map(|c| c.picture_bounds(ctx)))?
            }
            // What the symbol draws, placed by the instance.
            ElementKind::Instance { matrix, .. } if matrix.is_affine() && ctx.depth < MAX_SYMBOL_DEPTH => {
                let inner = ctx.deeper(self);
                self.symbol_elements(ctx)
                    .and_then(|kids| union_rects(&mut kids.iter().filter_map(|c| c.picture_bounds(&inner))))
                    .map(|(x, y, w, h)| matrix.map_rect(x, y, w, h))
                    .or_else(|| self.bounds())?
            }
            _ => self.bounds()?,
        };
        let r = self
            .effects
            .iter()
            .filter_map(|e| e.active())
            .fold((x, y, x + w, y + h), |r, e| e.extent(r));
        let (x0, y0, x1, y1) = r;
        (x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()).then_some((x0, y0, x1 - x0, y1 - y0))
    }

    /// Where the object can have pixels: its bounds grown by how far its stroke and effects
    /// reach (conservative; for hit testing).
    pub fn visual_bounds(&self, ctx: &RenderCtx) -> Option<(f64, f64, f64, f64)> {
        let (bx, by, bw, bh) = self.contents_visual_bounds(ctx)?;
        let m = self.effect_margin() as f64 + 1.0;
        Some((bx - m, by - m, bw + 2.0 * m, bh + 2.0 * m))
    }

    /// Where the object's own drawing reaches, before its own effects: the strokes, and for a
    /// group or symbol instance its members' strokes and effects too (folds7's glow and stroke
    /// inside a symbol reach far beyond its outline). An instance draws its members either moved
    /// onto the canvas (strokes and effects at canvas size) or drawn in the symbol and the
    /// picture transformed, so both reaches count.
    fn contents_visual_bounds(&self, ctx: &RenderCtx) -> Option<(f64, f64, f64, f64)> {
        match &self.kind {
            ElementKind::Instance { matrix, .. } if ctx.depth < MAX_SYMBOL_DEPTH => {
                let inner = ctx.deeper(self);
                let reach = |kids: Option<Vec<Element>>| {
                    kids.and_then(|k| union_rects(&mut k.iter().filter_map(|c| c.visual_bounds(&inner))))
                };
                let kids = self.symbol_elements(ctx);
                // A sliced picture: where its corners go, which keep their size.
                if let Some(route) = self.route(ctx).filter(|r| !ctx.mx_perspective && r.slices().is_some()) {
                    return reach(kids).map(|(x, y, w, h)| route.map_rect(x, y, w, h)).or_else(|| self.deep_bounds(ctx));
                }
                let drawn_in_symbol = reach(kids.clone()).map(|(x, y, w, h)| matrix.map_rect(x, y, w, h));
                // Moved onto the canvas: worked out without resampling bitmaps (that cost 70 ms
                // per mouse movement on bolBadge.png's 733 px badge, through the hit test, the
                // render cache's regions and the selection box). A 9-slice instance maps its
                // members its own way: those are mapped for real.
                let on_canvas = if !matrix.is_affine() {
                    None
                } else if self.nine_split(ctx).is_some() {
                    reach(self.instance_elements(ctx))
                } else {
                    kids.and_then(|k| {
                        union_rects(&mut k.iter().filter_map(|c| mapped_reach(c, matrix, &inner)))
                    })
                };
                union_rects(&mut drawn_in_symbol.into_iter().chain(on_canvas))
                    .or_else(|| self.deep_bounds(ctx))
            }
            ElementKind::Group(children) => {
                union_rects(&mut children.iter().filter_map(|c| c.visual_bounds(ctx)))
            }
            _ => {
                let (bx, by, bw, bh) = self.deep_bounds(ctx)?;
                let m = self.max_stroke();
                Some((bx - m, by - m, bw + 2.0 * m, bh + 2.0 * m))
            }
        }
    }

    /// Half the widest stroke in the object (strokes reach beyond the geometry's bounds).
    fn max_stroke(&self) -> f64 {
        match &self.kind {
            ElementKind::Path(p) => p
                .stroke
                .as_ref()
                .map_or(0.0, crate::stroke_fw::margin)
                .max(p.fill.as_ref().map_or(0.0, |f| f.feather as f64 + 1.0)),
            ElementKind::Group(children) => children.iter().map(Element::max_stroke).fold(0.0, f64::max),
            ElementKind::Masked { content, mask, .. } => content
                .iter()
                .map(Element::max_stroke)
                .fold(mask.max_stroke(), f64::max),
            _ => 0.0,
        }
    }

    /// [`render_onto`](Self::render_onto), with the object's own pixels kept between calls
    /// while it stays the same (a masked object's content, whose mask may be what changes).
    /// They are kept for the object moved to a whole-pixel origin: the canvas draws a masked
    /// object at its own place, so dragging the mask moves the content within it, and a shift by
    /// whole pixels only shifts the same pixels.
    fn render_kept(&self, out: &mut RgbaImage, ox: i64, oy: i64, ctx: &RenderCtx) {
        if !self.visible || self.opacity <= 0.0 {
            return;
        }
        let shift = self
            .bounds()
            .filter(|b| b.0.is_finite() && b.1.is_finite() && b.0.abs() < 1e7 && b.1.abs() < 1e7)
            .map(|b| (-b.0.floor() as i64, -b.1.floor() as i64));
        let (Some((dx, dy)), false) = (shift, self.is_pass_through()) else {
            self.render_onto(out, ox, oy, ctx);
            return;
        };
        let mut at_origin = self.clone();
        at_origin.translate(dx as f64, dy as f64);
        let Some((rx, ry, rw, rh)) = at_origin.full_region(ctx) else {
            self.render_onto(out, ox, oy, ctx);
            return;
        };
        let kept = crate::cache::kept_pixels(&at_origin, ctx, || {
            at_origin.pixels(rx, ry, rw, rh, ctx).map(|(img, x, y)| (img, rx + x, ry + y))
        });
        if let Some(k) = kept {
            let at = (k.x - dx, k.y - dy);
            out.draw_blend_at(&k.image, at, (ox, oy), self.opacity_byte(), self.blend, ctx.math);
        }
    }

    /// Composite this element onto `out` (whose top-left is canvas (`ox`, `oy`)).
    pub fn render_onto(&self, out: &mut RgbaImage, ox: i64, oy: i64, ctx: &RenderCtx) {
        if !self.visible || self.opacity <= 0.0 {
            return;
        }
        if self.is_pass_through() {
            let inner = if matches!(self.kind, ElementKind::Instance { .. }) {
                ctx.deeper(self)
            } else {
                *ctx
            };
            for c in self.pass_through_children(ctx) {
                c.render_onto(out, ox, oy, &inner);
            }
            return;
        }
        // Render the whole object (as Fireworks does: effects see all of it, not just the part
        // on the canvas), falling back to the visible part for huge or unbounded objects.
        let rendered = match self.full_region(ctx) {
            Some((rx, ry, rw, rh)) => self
                .pixels(rx, ry, rw, rh, ctx)
                .map(|(img, x, y)| (img, rx + x - ox, ry + y - oy)),
            None => self.pixels(ox, oy, out.width(), out.height(), ctx),
        };
        if let Some((img, x, y)) = rendered {
            out.draw_blend_at(&img, (x + ox, y + oy), (ox, oy), self.opacity_byte(), self.blend, ctx.math);
        }
    }
}

/// Fireworks' cached render of a vector mask, the `IMGv` it saves before the content of a
/// "mask to image" group, in the form bitmap masks are saved in: colour channels inverted, alpha
/// kept, fully transparent pixels all 0. It covers the mask's bounds grown by its effects (no
/// stroke or antialiasing margin; 769_edit2: a path and a bitmap with a 5 px glow give their
/// union, the bitmap grown by 5). Measured on caches saved by Fireworks MX (cone3) and CS6.
pub fn mask_cache(mask: &Element, ctx: &RenderCtx) -> Option<Element> {
    let (bx, by, bw, bh) = effect_bounds(mask, ctx)?;
    // Whole pixels, outward, ignoring float noise (9.9999999 is 10).
    const EPS: f64 = 1e-6;
    let (x, y) = ((bx + EPS).floor() as i64, (by + EPS).floor() as i64);
    let (w, h) = ((bx + bw - EPS).ceil() as i64 - x, (by + bh - EPS).ceil() as i64 - y);
    if w <= 0 || h <= 0 || w * h > 40_000_000 {
        return None;
    }
    let mut image = RgbaImage::new(w as u32, h as u32, Rgba::TRANSPARENT);
    mask.render_onto(&mut image, x, y, ctx);
    for p in image.pixels_mut() {
        *p = if p.a == 0 {
            Rgba::TRANSPARENT
        } else {
            Rgba::new(255 - p.r, 255 - p.g, 255 - p.b, p.a)
        };
    }
    Some(Element::new(ElementKind::Bitmap(Bitmap { x, y, image })))
}

/// An object's bounds grown by its effects, a group's the union of its members' (each grown by
/// its own effects), then grown by the group's.
fn effect_bounds(e: &Element, ctx: &RenderCtx) -> Option<(f64, f64, f64, f64)> {
    let (x, y, w, h) = match &e.kind {
        ElementKind::Group(children) => union_rects(&mut children.iter().filter_map(|c| effect_bounds(c, ctx)))?,
        _ => e.deep_bounds(ctx)?,
    };
    let m = e
        .effects
        .iter()
        .filter_map(|f| f.active())
        .map(|f| f.reach().clamp(0.0, 500.0) as f64)
        .fold(0.0, f64::max);
    Some((x - m, y - m, w + 2.0 * m, h + 2.0 * m))
}

/// How much `mask` reveals at each pixel of the area at canvas (`ox`, `oy`), `w` x `h`, in the
/// alpha channel (0 hides, 255 shows), as masking uses it.
pub fn mask_strength(mask: &Element, mode: MaskMode, ox: i64, oy: i64, w: u32, h: u32, ctx: &RenderCtx) -> RgbaImage {
    mask_coverage(mask, mode, ox, oy, w, h, ctx)
}

/// Per-pixel mask strength (in the alpha channel) of `mask` over the output area.
fn mask_coverage(
    mask: &Element,
    mode: MaskMode,
    ox: i64,
    oy: i64,
    w: u32,
    h: u32,
    ctx: &RenderCtx,
) -> RgbaImage {
    let mut m = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    match mode {
        MaskMode::PathOutline => {
            // The outline alone: render the shape as an opaque fill (every path of a group
            // mask, as Paste as Mask makes from several objects).
            let mut shape = mask.clone();
            outline_only(&mut shape);
            shape.render_onto(&mut m, ox, oy, ctx);
        }
        MaskMode::Grayscale | MaskMode::Alpha => {
            let mut shown = mask.clone();
            shown.visible = true;
            shown.render_onto(&mut m, ox, oy, ctx);
            if mode == MaskMode::Grayscale {
                for p in m.pixels_mut() {
                    // Fireworks' luma (Rec. 709 weights x 512), times the mask's own alpha.
                    let luma = (p.r as u32 * 109 + p.g as u32 * 366 + p.b as u32 * 37) >> 9;
                    p.a = (luma * p.a as u32 / 255) as u8;
                }
            }
        }
    }
    m
}

/// Keep only the fills (`keep_stroke` false) or only the strokes (true) of a mask's paths, a
/// group's members too; with only the strokes, effects go too (they belong with the fill).
/// Returns whether any stroke is left.
fn strip_paint(e: &mut Element, keep_stroke: bool) -> bool {
    if keep_stroke {
        e.effects.clear();
    }
    match &mut e.kind {
        ElementKind::Group(children) => {
            // Every child is stripped: not `any`, which would stop at the first.
            let mut any = false;
            for c in children.iter_mut() {
                any |= strip_paint(c, keep_stroke);
            }
            any
        }
        ElementKind::Path(p) => {
            if keep_stroke {
                p.fill = None;
                p.stroke.is_some()
            } else {
                p.stroke = None;
                false
            }
        }
        // A bitmap or text mask shows whole underneath.
        _ => {
            if keep_stroke {
                e.visible = false;
            }
            false
        }
    }
}

/// A path-outline mask's shape: its paths filled opaque white, without strokes, at full
/// opacity (a group's members too).
fn outline_only(shape: &mut Element) {
    // The mask itself always counts (a mask can be stored hidden).
    shape.visible = true;
    outline_member(shape);
}

/// [`outline_only`] for a mask and its members. A hidden member doesn't count (FireCraft's
/// choice, 2026-12-09: Fireworks MX and CS6 still mask with it, but FireCraft's Layers panel
/// hides and shows a mask's members at any time); any shown one counts at full strength, also
/// at 0% opacity (as in Fireworks).
fn outline_member(shape: &mut Element) {
    shape.opacity = 100.0;
    shape.blend = BlendMode::Normal;
    // A symbol instance stays as it draws (Fireworks MX, measured 2026-12-09: an instance in a
    // "mask to path" mask masks by its pixels' alpha, its paths' strokes included).
    match &mut shape.kind {
        ElementKind::Group(children) => children.iter_mut().for_each(outline_member),
        ElementKind::Path(p) => {
            p.fill = Some(Fill {
                    color: Rgba::WHITE,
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
                });
            p.stroke = None;
        }
        _ => {}
    }
}

/// Tile ids (`TIDi`) the element's original Fireworks data refers to (textures, cached text
/// images...), including its children's.
pub fn tile_refs(e: &Element, out: &mut Vec<u32>) {
    fn walk(n: &Node, out: &mut Vec<u32>, depth: usize) {
        if n.is("TID") {
            out.extend(n.as_u32());
        }
        if depth < firecraft_fwpng::tree::MAX_DEPTH {
            n.children.iter().for_each(|c| walk(c, out, depth + 1));
        }
    }
    if let Some(r) = &e.raw {
        walk(r, out, 0);
    }
    for_children(e, &mut |c| tile_refs(c, out));
}

/// Renumber tile references in the element's original Fireworks data (and its children's).
pub fn remap_tiles(e: &mut Element, map: &std::collections::HashMap<u32, u32>) {
    fn walk(n: &mut Node, map: &std::collections::HashMap<u32, u32>, depth: usize) {
        if n.is("TID")
            && let Some(to) = n.as_u32().and_then(|id| map.get(&id))
        {
            *n = Node::int("TID", i64::from(*to));
        }
        if depth < firecraft_fwpng::tree::MAX_DEPTH {
            n.children.iter_mut().for_each(|c| walk(c, map, depth + 1));
        }
    }
    if let Some(r) = &mut e.raw {
        walk(r, map, 0);
    }
    for_children_mut(e, &mut |c| remap_tiles(c, map));
}

fn for_children(e: &Element, f: &mut dyn FnMut(&Element)) {
    match &e.kind {
        ElementKind::Group(children) => children.iter().for_each(f),
        ElementKind::Masked {
            content, mask, cache, ..
        } => {
            content.iter().for_each(&mut *f);
            f(mask);
            if let Some(c) = cache {
                f(c);
            }
        }
        _ => {}
    }
}

fn for_children_mut(e: &mut Element, f: &mut dyn FnMut(&mut Element)) {
    match &mut e.kind {
        ElementKind::Group(children) => children.iter_mut().for_each(f),
        ElementKind::Masked {
            content, mask, cache, ..
        } => {
            content.iter_mut().for_each(&mut *f);
            f(mask);
            if let Some(c) = cache {
                f(c);
            }
        }
        _ => {}
    }
}

/// The smallest rectangle (x, y, w, h) holding all of `items`; `None` when there are none.
fn union_rects(items: &mut dyn Iterator<Item = (f64, f64, f64, f64)>) -> Option<(f64, f64, f64, f64)> {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (bx, by, bw, bh) in items {
        x0 = x0.min(bx);
        y0 = y0.min(by);
        x1 = x1.max(bx + bw);
        y1 = y1.max(by + bh);
    }
    if x0 <= x1 { Some((x0, y0, x1 - x0, y1 - y0)) } else { None }
}

#[cfg(test)]
mod warp_tests {
    use super::*;

    /// [`warp_pixels`] draws each pixel as if it went through the whole area, one by one.
    #[test]
    fn a_warp_is_the_same_drawn_in_parts() {
        let mut flat = RgbaImage::new(120, 90, Rgba::TRANSPARENT);
        for (x, y) in (0..120).flat_map(|x| (0..90).map(move |y| (x, y))) {
            flat.set(x, y, Rgba::new((x * 2) as u8, (y * 2) as u8, 60, if (x + y) % 4 == 0 { 120 } else { 255 }));
        }
        let mut drawn = 0;
        for k in 0..40 {
            let (sin, cos) = (f64::from(k) * 0.41).sin_cos();
            let far = f64::from(k % 5) * 0.004;
            let matrix = Affine { a: 1.4 * cos, b: sin, c: -sin, d: 1.7 * cos, e: 5.2, f: 3.9, g: far * sin, h: far * cos, i: 0.9 };
            let (inv, side) = (matrix.invert().expect("it turns back"), matrix.i.signum());
            for detail in [1.0, 3.0] {
                let ((fx, fy), (ox, oy, w, h)) = ((-60, -45), (-200, -180, 390, 370));
                let out = warp_pixels(&flat, (fx, fy), &matrix, detail, (ox, oy, w, h)).expect("drawn");
                let texel = |u: f64, v: f64| {
                    let (sx, sy) = inv.apply(u, v);
                    (sx * detail - fx as f64 - 0.5, sy * detail - fy as f64 - 0.5)
                };
                for (ty, tx) in (0..i64::from(h)).flat_map(|y| (0..i64::from(w)).map(move |x| (y, x))) {
                    let (u, v) = ((ox + tx) as f64 + 0.5, (oy + ty) as f64 + 0.5);
                    let (sx, sy) = inv.apply(u, v);
                    let shows = (matrix.g * sx + matrix.h * sy + matrix.i) * side > 0.0;
                    let plain = if !shows {
                        Rgba::TRANSPARENT
                    } else if detail > 1.0 {
                        sample_footprint(&flat, u, v, &texel)
                    } else {
                        let (px, py) = texel(u, v);
                        sample(&flat, px, py)
                    };
                    let plain = if plain.a == 0 { Rgba::TRANSPARENT } else { plain };
                    assert_eq!(out.get(tx, ty), Some(plain), "{k} x{detail} at {tx}, {ty}");
                    drawn += usize::from(plain.a > 0);
                }
            }
        }
        assert!(drawn > 100_000, "{drawn}");
    }
}
