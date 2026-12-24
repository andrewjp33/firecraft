//! Rasterung eines [`TextLayout`]: Deckungsmaske, farbiges Bild und Glyphenkonturen
//! („In Pfade konvertieren“, 09 §5.8).
//!
//! Ablauf (09 §6.1): Glyphenkonturen an ihre Lage abbilden, Faux-Fett als verbreiterte Polygone,
//! Unterstreichungen als Rechtecke, alles zusammen mit Punktabtastung N×N zählen (Non-Zero, also
//! Vereinigung), Trefferzahl über die Tonkurve auf Alpha. Die Maske dient fp-render als Deckung für
//! die Füllung des Text-`PATv` (Vollfarbe, Verlauf, Muster); [`render`] liefert direkt das Bild mit
//! den Laufarben (`FCLi`).

// Pixel and geometry math: indices come from image sizes and loop bounds, which
// clippy::indexing_slicing can't see, so it would flag nearly every line.
#![allow(clippy::indexing_slicing)]

use std::sync::Arc;

use crate::support::Rgba8;
use crate::support::{BezierContour, BezierNode, IRect, Point};
use crate::support::{Mask, RgbaImage};

use crate::antialias;
use crate::font::face::HintStyle;
use crate::font::outline::{GlyphOutline, Segment, to_bezier_contour};
use crate::layout::{PositionedGlyph, TextLayout};
use crate::model::AntiAliasMode;
use crate::raster::{
    Affine, Edge, RASTER_TOLERANCE, contours_to_polygons, embolden, push_contour, push_polygon, sample_counts,
};

/// Pixelgrenzen der Tinte (Glyphen inkl. Faux-Fett und Unterstreichungen), nach außen gerundet.
/// Leeres Rechteck, wenn nichts sichtbar ist.
pub fn ink_bounds(layout: &TextLayout) -> IRect {
    let mut r: Option<[f64; 4]> = None;
    let mut add = |x0: f64, y0: f64, x1: f64, y1: f64| {
        r = Some(match r {
            None => [x0, y0, x1, y1],
            Some(o) => [o[0].min(x0), o[1].min(y0), o[2].max(x1), o[3].max(y1)],
        });
    };
    for g in layout.visible_glyphs() {
        if let Some(b) = g.ink_bounds() {
            add(b.left as f64, b.top as f64, b.right as f64, b.bottom as f64);
        }
    }
    for d in &layout.decorations {
        for p in d.quad {
            add(p[0], p[1], p[0], p[1]);
        }
    }
    match r {
        Some(b) if b.iter().all(|v| v.is_finite()) => {
            let c = |v: f64| v.clamp(-1.0e9, 1.0e9);
            IRect::new(
                c(b[0]).floor() as i32,
                c(b[1]).floor() as i32,
                c(b[2]).ceil() as i32,
                c(b[3]).ceil() as i32,
            )
        }
        _ => IRect::new(0, 0, 0, 0),
    }
}

/// Whether the layout is drawn with Fireworks' Strong anti-aliasing.
fn is_strong(layout: &TextLayout) -> bool {
    layout.antialias.enabled && layout.antialias.mode.effective() == AntiAliasMode::Strong
}

/// The hinting a layout is drawn with: full ("mono") at N times the size, N the supersampling,
/// unless hinting is off ([`crate::LayoutOptions::hinting`]) or the text is Fireworks CS's Strong.
fn hint_style(layout: &TextLayout) -> Option<HintStyle> {
    (layout.hinting && (layout.fireworks_mx || !is_strong(layout))).then_some(HintStyle::Mono)
}

/// Supersampling and tone curve of a layout.
fn sampling(layout: &TextLayout) -> (u32, Vec<u8>) {
    if layout.fireworks_mx && is_strong(layout) {
        return (4, antialias::LUT_SMOOTH.to_vec());
    }
    antialias::sampling(&layout.antialias)
}

/// Lage einer gehinteten Glyphe wie in der Schriftmaschine des Originals: Grundlinie auf ganze
/// Pixel gerundet, waagerechter Ursprung auf das Raster der Überabtastung (1/N px).
fn snapped_origin(t: &Affine, nf: f64) -> (f64, f64) {
    ((t.e * nf).round() / nf, t.f.round())
}

/// `outline`'s points across from `wide`, the same letter hinted at the size of its width: how a font is
/// hinted when it is drawn wider or narrower than its height asks. `None` if they don't match.
fn hinted_each_way(outline: &GlyphOutline, wide: &GlyphOutline, aspect: f64) -> Option<GlyphOutline> {
    let mix = |x: [f64; 2], y: [f64; 2]| [x[0] / aspect, y[1]];
    let mut contours = Vec::with_capacity(outline.contours.len());
    if outline.contours.len() != wide.contours.len() {
        return None;
    }
    for (c, w) in outline.contours.iter().zip(&wide.contours) {
        if c.len() != w.len() {
            return None;
        }
        let mixed: Option<Vec<Segment>> = c
            .iter()
            .zip(w)
            .map(|(s, w)| match (*s, *w) {
                (Segment::Line(a, b), Segment::Line(p, q)) => Some(Segment::Line(mix(p, a), mix(q, b))),
                (Segment::Quad(a, b, c), Segment::Quad(p, q, r)) => Some(Segment::Quad(mix(p, a), mix(q, b), mix(r, c))),
                (Segment::Cubic(a, b, c, d), Segment::Cubic(p, q, r, t)) => {
                    Some(Segment::Cubic(mix(p, a), mix(q, b), mix(r, c), mix(t, d)))
                }
                _ => None,
            })
            .collect();
        contours.push(mixed?);
    }
    Some(GlyphOutline::new(contours))
}

/// How far a letter is scaled across and along its own height when it stands straight: scaled (each way by
/// itself), mirrored, or turned by quarters, but not slanted or turned otherwise. Only such letters
/// are hinted, at the size they're drawn (Fireworks CS6, measured 2026-12-24).
fn upright_scale(t: &Affine) -> Option<(f64, f64)> {
    let none = |v: f64, of: f64| v.abs() <= 1e-9 * of.abs();
    if none(t.b, t.a) && none(t.c, t.d) && t.a != 0.0 {
        Some((t.a.abs(), t.d.abs()))
    } else if none(t.a, t.b) && none(t.d, t.c) && t.b != 0.0 {
        Some((t.b.abs(), t.c.abs()))
    } else {
        None
    }
}

/// A letter's edges from the origin (ox, oy), `n` samples a pixel each way; `layout_turned`: the text
/// is drawn through a matrix ([`TextLayout::transformed`]).
fn glyph_edges(
    g: &PositionedGlyph,
    ox: f64,
    oy: f64,
    n: u32,
    hint: Option<HintStyle>,
    layout_turned: bool,
    edges: &mut Vec<Edge>,
) {
    // Color glyphs (emoji) are painted in their own colors instead (see [`color_layer`]).
    if !g.visible || g.is_tab || g.is_color() {
        return;
    }
    let outline = g.font.outline(g.glyph_id);
    if outline.is_empty() {
        return;
    }
    let t = g.transform;
    if let Some(style) = hint
        && let Some((across, scale)) = upright_scale(&t).filter(|s| s.1 > 0.0)
    {
        let nf = n.max(1) as f64;
        let ppem = scale * g.font.units_per_em() as f64 * nf;
        if let Some(h) = g.font.hinted_outline(g.glyph_id, ppem as f32, style) {
            let aspect = across / scale;
            let each_way = ((aspect - 1.0).abs() > 1e-9)
                .then(|| g.font.hinted_outline(g.glyph_id, (ppem * aspect) as f32, style))
                .flatten()
                .and_then(|w| hinted_each_way(&h, &w, aspect));
            let h = each_way.map_or(h, Arc::new);
            // Letters as typed sit on the grid; scaled and turned ones where the matrix puts them.
            let as_typed = t.a > 0.0 && t.d < 0.0 && !layout_turned;
            let (ex, fy) = if as_typed { snapped_origin(&t, nf) } else { (t.e, t.f) };
            let k = 1.0 / (scale * nf);
            let m = Affine {
                a: t.a * k,
                b: t.b * k,
                c: t.c * k,
                d: t.d * k,
                e: ex - ox,
                f: fy - oy,
            };
            if g.faux_bold {
                let mut polys = contours_to_polygons(&h.contours, &m, RASTER_TOLERANCE);
                embolden(&mut polys, g.bold_stroke);
                for p in &polys {
                    push_polygon(edges, p);
                }
            } else {
                for c in &h.contours {
                    push_contour(edges, c, &m, RASTER_TOLERANCE);
                }
            }
            return;
        }
    }
    // Unhinted letters as typed sit on the same grid.
    let mut t = t;
    if !layout_turned && t.a > 0.0 && t.d < 0.0 && upright_scale(&t).is_some() {
        (t.e, t.f) = snapped_origin(&t, f64::from(n.max(1)));
    }
    let m = t.translated(-ox, -oy);
    if g.faux_bold {
        let mut polys = contours_to_polygons(&outline.contours, &m, RASTER_TOLERANCE);
        embolden(&mut polys, g.bold_stroke);
        for p in &polys {
            push_polygon(edges, p);
        }
    } else {
        for c in &outline.contours {
            push_contour(edges, c, &m, RASTER_TOLERANCE);
        }
    }
}

/// Trefferzahlen je Pixel (0…N²) und N für die Glyphen, die `filter` zulässt.
fn counts_for(
    layout: &TextLayout,
    bounds: IRect,
    n: u32,
    filter: &dyn Fn(&PositionedGlyph) -> bool,
    deco: Option<Rgba8>,
) -> Vec<u16> {
    let (ox, oy) = (bounds.left as f64, bounds.top as f64);
    let mut edges = Vec::new();
    let hint = hint_style(layout);
    for g in layout.glyphs.iter().filter(|g| filter(g)) {
        glyph_edges(g, ox, oy, n, hint, layout.transformed, &mut edges);
    }
    if layout.fireworks_mx && is_strong(layout) {
        // Fireworks MX's Strong: the letters twice, the second time one sample to the left and down.
        let step = 1.0 / f64::from(n.max(1));
        for i in 0..edges.len() {
            let e = &edges[i];
            let again = Edge { x0: e.x0 - step, y0: e.y0 + step, x1: e.x1 - step, y1: e.y1 + step };
            edges.push(again);
        }
    }
    for d in &layout.decorations {
        if deco.is_none_or(|c| c == d.color) {
            let q: Vec<[f64; 2]> = d.quad.iter().map(|p| [p[0] - ox, p[1] - oy]).collect();
            push_polygon(&mut edges, &q);
        }
    }
    sample_counts(&edges, bounds.width() as usize, bounds.height() as usize, n)
}

fn checked(bounds: IRect) -> Option<IRect> {
    let (w, h) = (bounds.width() as u64, bounds.height() as u64);
    if w == 0 || h == 0 || w * h > (1 << 26) {
        None
    } else {
        Some(bounds)
    }
}

/// Rasterbereich ohne Vorgabe: [`ink_bounds`] plus Sicherheitsrand, weil Hinting und die
/// gerundete Grundlinie die Tinte um Bruchteile eines Pixels verschieben.
fn raster_bounds(layout: &TextLayout) -> IRect {
    let b = ink_bounds(layout);
    if b.is_empty() { b } else { b.inflate(2, 2) }
}

/// Deckungsmaske (Alpha nach Tonkurve) in `bounds`; ohne `bounds` wie [`render`]: Rechteck der
/// gedeckten Pixel plus 1 px Rand.
pub fn coverage(layout: &TextLayout, bounds: Option<IRect>) -> Mask {
    if let Some(b) = bounds {
        return coverage_in(layout, b);
    }
    let m = coverage_in(layout, raster_bounds(layout));
    let (b, w) = (m.bounds(), m.width());
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for (i, &v) in m.data().iter().enumerate() {
        if v != 0 {
            let (x, y) = (b.left + (i % w) as i32, b.top + (i / w) as i32);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
    }
    if x0 > x1 {
        let ib = ink_bounds(layout);
        return Mask::empty_at(ib.left, ib.top);
    }
    m.copy_rect(IRect::new(x0, y0, x1, y1).inflate(1, 1)).unwrap_or(m)
}

fn coverage_in(layout: &TextLayout, b: IRect) -> Mask {
    let Some(b) = checked(b) else {
        return Mask::empty_at(b.left, b.top);
    };
    let (n, lut) = sampling(layout);
    let counts = counts_for(layout, b, n, &|_| true, None);
    let data: Vec<u8> = counts
        .iter()
        .map(|&c| lut[(c as usize).min(lut.len() - 1)])
        .collect();
    Mask::from_raw(b, data).unwrap_or_else(|| Mask::empty_at(b.left, b.top))
}

/// Run colours of the visible ink (glyphs first, then decorations) in first-seen order: the
/// colours [`render`] mixes per pixel.
pub fn ink_colors(layout: &TextLayout) -> Vec<Rgba8> {
    let mut colors: Vec<Rgba8> = Vec::new();
    for g in layout.visible_glyphs().filter(|g| !g.is_color()) {
        if !colors.contains(&g.color) {
            colors.push(g.color);
        }
    }
    for d in &layout.decorations {
        if !colors.contains(&d.color) {
            colors.push(d.color);
        }
    }
    colors
}

/// Coverage (alpha after the tone curve) in `bounds` of the ink drawn in `color` only: glyphs of
/// that run colour and decorations of that colour. Used by renderers that post-process the fill
/// edge (feather, dither) and need the colour weights of every pixel.
pub fn color_coverage(layout: &TextLayout, bounds: IRect, color: Rgba8) -> Mask {
    let Some(b) = checked(bounds) else {
        return Mask::empty_at(bounds.left, bounds.top);
    };
    let (n, lut) = sampling(layout);
    let counts = counts_for(layout, b, n, &|g| g.color == color, Some(color));
    let data: Vec<u8> = counts
        .iter()
        .map(|&c| lut[(c as usize).min(lut.len() - 1)])
        .collect();
    Mask::from_raw(b, data).unwrap_or_else(|| Mask::empty_at(b.left, b.top))
}

/// Trefferzahlen (0…N²) und N der Glättungseinstellung, z. B. für Vergleiche mit Render-Caches.
pub fn sample_layout(layout: &TextLayout, bounds: IRect) -> (Vec<u16>, u32) {
    let (n, _) = sampling(layout);
    (sample_layout_n(layout, bounds, n), n)
}

/// Trefferzahlen (0…n²) je Pixel in `bounds` mit frei gewählter Überabtastung `n`.
pub fn sample_layout_n(layout: &TextLayout, bounds: IRect, n: u32) -> Vec<u16> {
    match checked(bounds) {
        Some(b) => counts_for(layout, b, n, &|_| true, None),
        None => Vec::new(),
    }
}

/// Rendert den Text mit den Laufarben in ein Bild.
///
/// Mit `bounds` genau in diesem Rechteck. Ohne `bounds` wie das Objektbild des Originals: das
/// Rechteck der sichtbaren Pixel **plus 1 px transparenter Rand** ringsum (FX-1/FX-T: Effekte wie
/// der Massive Schatten und die Weichzeichner rechnen auf diesem Bild; ohne den Rand fehlt eine
/// Zeile/Spalte).
///
/// Alpha = Tonkurve(Treffer der Vereinigung aller Glyphen) · Farbalpha. Bei mehreren Farben
/// mittelt ein Pixel die Farben nach ihren Treffern (wie die Verkleinerungsroutine, die die
/// Farbkanäle der gesetzten Unterpixel mittelt, 09 §6.1).
pub fn render(layout: &TextLayout, bounds: Option<IRect>) -> RgbaImage {
    let (letters, colors) = render_parts(layout, bounds);
    match colors {
        Some(c) => over(&c, &letters),
        None => letters,
    }
}

/// The text's letters (as [`render`] draws them, without the color glyphs) and, if it has any,
/// its color glyphs (emoji) in their own colors, to go over them: the same rectangle for both.
/// A fill (gradient, pattern) goes on the letters only.
pub fn render_parts(layout: &TextLayout, bounds: Option<IRect>) -> (RgbaImage, Option<RgbaImage>) {
    let b = bounds.unwrap_or_else(|| raster_bounds(layout));
    let letters = render_in(layout, b);
    let colors = color_layer(layout, b);
    if bounds.is_some() {
        return (letters, colors);
    }
    let mut ab = letters.alpha_bounds();
    if let Some(c) = &colors {
        let cb = c.alpha_bounds();
        ab = if ab.is_empty() {
            cb
        } else if cb.is_empty() {
            ab
        } else {
            IRect::new(ab.left.min(cb.left), ab.top.min(cb.top), ab.right.max(cb.right), ab.bottom.max(cb.bottom))
        };
    }
    if ab.is_empty() {
        let b = ink_bounds(layout);
        return (RgbaImage::empty_at(b.left, b.top), None);
    }
    let r = ab.inflate(1, 1);
    let crop = |img: RgbaImage| img.copy_rect(r).unwrap_or(img);
    (crop(letters), colors.map(crop))
}

/// The color glyphs (emoji) of `layout` painted in `bounds`, in their own colors; `None` when it
/// has none there.
pub fn color_layer(layout: &TextLayout, bounds: IRect) -> Option<RgbaImage> {
    let b = checked(bounds)?;
    let glyphs: Vec<(&PositionedGlyph, std::sync::Arc<crate::color::ColorGlyph>)> = layout
        .visible_glyphs()
        .filter(|g| !g.is_tab)
        .filter_map(|g| Some((g, g.font.color_glyph(g.glyph_id)?)))
        .collect();
    if glyphs.is_empty() {
        return None;
    }
    let (n, _) = sampling(layout);
    let mut px = vec![[0.0f32; 4]; b.width() as usize * b.height() as usize];
    for (g, cg) in &glyphs {
        crate::color::paint(g, cg, b, n, &mut px);
    }
    let data: Vec<[u8; 4]> = px
        .iter()
        .map(|p| {
            let a = p[3].clamp(0.0, 1.0);
            if a <= 0.0 {
                return [0; 4];
            }
            let c = |v: f32| ((v / a).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            [c(p[0]), c(p[1]), c(p[2]), (a * 255.0 + 0.5) as u8]
        })
        .collect();
    RgbaImage::from_raw(b, data)
}

/// `top` over `below` (same rectangle), unpremultiplied colors.
fn over(top: &RgbaImage, below: &RgbaImage) -> RgbaImage {
    let data: Vec<[u8; 4]> = top
        .data()
        .iter()
        .zip(below.data())
        .map(|(t, d)| {
            let (ta, da) = (f32::from(t[3]) / 255.0, f32::from(d[3]) / 255.0);
            let a = ta + da * (1.0 - ta);
            if a <= 0.0 {
                return [0; 4];
            }
            let c = |i: usize| {
                let v = (f32::from(t[i]) * ta + f32::from(d[i]) * da * (1.0 - ta)) / a;
                (v + 0.5).clamp(0.0, 255.0) as u8
            };
            [c(0), c(1), c(2), (a * 255.0 + 0.5) as u8]
        })
        .collect();
    RgbaImage::from_raw(below.bounds(), data).unwrap_or_else(|| below.clone())
}

fn render_in(layout: &TextLayout, b: IRect) -> RgbaImage {
    let Some(b) = checked(b) else {
        return RgbaImage::empty_at(b.left, b.top);
    };
    let (n, lut) = sampling(layout);
    let colors = ink_colors(layout);
    let total = counts_for(layout, b, n, &|_| true, None);
    let per: Vec<Vec<u16>> = if colors.len() > 1 {
        colors
            .iter()
            .map(|c| counts_for(layout, b, n, &|g| g.color == *c, Some(*c)))
            .collect()
    } else {
        Vec::new()
    };
    let mut data = vec![[0u8; 4]; total.len()];
    for (i, px) in data.iter_mut().enumerate() {
        let t = total[i] as usize;
        if t == 0 {
            continue;
        }
        let alpha = lut[t.min(lut.len() - 1)] as u32;
        let c = if colors.len() <= 1 {
            colors.first().copied().unwrap_or(Rgba8::new(0, 0, 0, 255))
        } else {
            let (mut r, mut g, mut bb, mut a, mut s) = (0u32, 0u32, 0u32, 0u32, 0u32);
            for (ci, c) in colors.iter().enumerate() {
                let k = per[ci][i] as u32;
                r += c.r as u32 * k;
                g += c.g as u32 * k;
                bb += c.b as u32 * k;
                a += c.a as u32 * k;
                s += k;
            }
            let avg = |v: u32| (v + s / 2).checked_div(s).map(|q| q as u8);
            match (avg(r), avg(g), avg(bb), avg(a)) {
                (Some(r), Some(g), Some(bb), Some(a)) => Rgba8::new(r, g, bb, a),
                _ => colors[0],
            }
        };
        let a = (alpha * c.a as u32 + 127) / 255;
        *px = [c.r, c.g, c.b, a as u8];
    }
    RgbaImage::from_raw(b, data).unwrap_or_else(|| RgbaImage::empty_at(b.left, b.top))
}

/// Konturen aller sichtbaren Glyphen in Dokumentkoordinaten (je Glyphe eine Liste), für
/// „In Pfade konvertieren“ und fp-vector. Faux-Fett liefert die verbreiterten Polygone als
/// Eckpunkt-Konturen, Unterstreichungen erscheinen als eigene Rechteck-Konturen am Ende.
pub fn glyph_contours(layout: &TextLayout) -> Vec<Vec<BezierContour>> {
    contours_of(layout, &|g| g.font.outline(g.glyph_id))
}

/// Pixels per em at which Fireworks MX asks Windows for the outlines it draws transformed text
/// and converts text to paths with.
const FIREWORKS_OUTLINE_PPEM: f64 = 1000.0;

/// [`glyph_contours`] with the outlines Fireworks MX uses: hinted by the font at 1000 pixels per
/// em, whatever the text's size, then scaled to it. So stems and heights are whole thousandths of
/// the size. A font without hinting gives its plain outlines.
pub fn fireworks_glyph_contours(layout: &TextLayout) -> Vec<Vec<BezierContour>> {
    contours_of(layout, &|g| {
        let hinted = g.font.hinted_outline(g.glyph_id, FIREWORKS_OUTLINE_PPEM as f32, HintStyle::Mono);
        let Some(h) = hinted.filter(|h| !h.is_empty()) else {
            return g.font.outline(g.glyph_id);
        };
        let k = g.font.units_per_em() as f64 / FIREWORKS_OUTLINE_PPEM;
        let contours = h.contours.iter().map(|c| c.iter().map(|s| s.map(|p| [p[0] * k, p[1] * k])).collect());
        Arc::new(GlyphOutline::new(contours.collect()))
    })
}

fn contours_of(layout: &TextLayout, outline: &dyn Fn(&PositionedGlyph) -> Arc<GlyphOutline>) -> Vec<Vec<BezierContour>> {
    let mut out = Vec::new();
    // Color glyphs (emoji) are shapes of their own ([`crate::color::shapes`]).
    for g in layout.visible_glyphs() {
        if g.is_tab || g.is_color() {
            continue;
        }
        let o = outline(g);
        if o.is_empty() {
            continue;
        }
        let m = g.transform;
        if g.faux_bold {
            let mut polys = contours_to_polygons(&o.contours, &m, RASTER_TOLERANCE);
            embolden(&mut polys, g.bold_stroke);
            out.push(
                polys
                    .iter()
                    .map(|p| {
                        BezierContour::new(
                            p.iter()
                                .map(|q| BezierNode::corner(Point::new(q[0] as f32, q[1] as f32)))
                                .collect(),
                            true,
                        )
                    })
                    .collect(),
            );
        } else {
            out.push(
                o.contours
                    .iter()
                    .map(|c| to_bezier_contour(&c.iter().map(|s| s.map(|p| m.apply(p))).collect()))
                    .collect(),
            );
        }
    }
    for d in &layout.decorations {
        out.push(vec![BezierContour::new(
            d.quad
                .iter()
                .map(|q| BezierNode::corner(Point::new(q[0] as f32, q[1] as f32)))
                .collect(),
            true,
        )]);
    }
    out
}

/// Wie [`glyph_contours`], aber jede Glyphe an das Pixelraster angeglichen
/// ([`crate::outline_hint`], TW-56b): Ergebnis von „Text ▸ In Pfade konvertieren“. Die
/// Textdarstellung selbst bleibt ungehintet.
pub fn hinted_glyph_contours(layout: &TextLayout) -> Vec<Vec<BezierContour>> {
    let mut out = glyph_contours(layout);
    for g in &mut out {
        crate::outline_hint::hint_glyph(g);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_hinted_each_way_takes_its_width_from_one_and_its_height_from_the_other() {
        let line = |x: f64, y: f64| GlyphOutline::new(vec![vec![Segment::Line([0.0, 0.0], [x, y])]]);
        let mixed = hinted_each_way(&line(10.0, 20.0), &line(6.0, 9.0), 0.5).expect("the same letter");
        assert_eq!(mixed.contours, line(12.0, 20.0).contours);
        let none = GlyphOutline::new(vec![]);
        assert!(hinted_each_way(&line(1.0, 1.0), &none, 0.5).is_none());
    }

    #[test]
    fn empty_layout_renders_empty() {
        let lay = crate::layout::layout(
            &crate::model::TextBlock::default(),
            &crate::font::FontDb::new(),
            &crate::layout::LayoutOptions::default(),
        );
        assert!(ink_bounds(&lay).is_empty());
        assert!(render(&lay, None).is_empty());
        assert_eq!(coverage(&lay, None).width(), 0);
        assert!(glyph_contours(&lay).is_empty());
    }
}
