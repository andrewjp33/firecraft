//! Color glyphs: glyphs a font draws in its own colors rather than the text's, which is how emoji
//! come: COLR layers and gradients (versions 0 and 1; Windows' Segoe UI Emoji), or CBDT and sbix
//! bitmaps (Noto Color Emoji on Linux, Apple Color Emoji on macOS). They're painted over the
//! text's letters; the text's fill and colors don't touch them, except where a layer asks for the
//! text's color.

// Pixel math over regions sized from the glyph: the indices come from loop bounds over those
// sizes, which clippy::indexing_slicing can't see.
#![allow(clippy::indexing_slicing)]

use std::sync::Arc;

use skrifa::bitmap::{BitmapData, BitmapFormat, BitmapStrikes, Origin};
use skrifa::color::{Brush, ColorPainter, ColorStop, CompositeMode, Extend, Transform};
use skrifa::instance::{LocationRef, Size};
use skrifa::raw::types::BoundingBox;
use skrifa::{FontRef, GlyphId, MetadataProvider};

use crate::font::Font;
use crate::layout::PositionedGlyph;
use crate::font::outline::to_bezier_contour;
use crate::raster::{Affine, Edge, RASTER_TOLERANCE, push_contour, push_polygon, sample_counts};
use crate::support::{BezierContour, BezierNode, Point};
use crate::support::IRect;

/// How a color glyph is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorKind {
    /// COLR layers: outlines filled with colors and gradients.
    Layers,
    /// A picture (CBDT or sbix).
    Bitmap,
}

/// A color glyph of a font.
#[derive(Clone, Debug)]
pub struct ColorGlyph {
    pub kind: ColorKind,
    /// Its ink box in font units: x min, x max, y min, y max (y up), as [`crate::font::outline`]'s.
    pub ink: [f64; 4],
    picture: Option<Arc<Picture>>,
}

/// A bitmap glyph's pixels (premultiplied, 0 to 1) and where they sit in font units.
#[derive(Debug)]
struct Picture {
    w: usize,
    h: usize,
    px: Vec<[f32; 4]>,
    /// The top left corner's position, and the size of a pixel, in font units.
    left: f64,
    top: f64,
    unit_x: f64,
    unit_y: f64,
}

/// Whether the font has color glyphs at all.
pub(crate) fn has_color_tables(data: &[u8], index: u32) -> bool {
    FontRef::from_index(data, index).is_ok_and(|f| {
        [b"COLR", b"CBDT", b"sbix"]
            .iter()
            .any(|t| f.table_data(skrifa::Tag::new(t)).is_some())
    })
}

/// Glyph `gid` of `font` as a color glyph, if it is one.
pub(crate) fn read(font: &Font, gid: u16) -> Option<ColorGlyph> {
    let f = FontRef::from_index(font.data(), font.index()).ok()?;
    if let Some(cg) = f.color_glyphs().get(GlyphId::new(u32::from(gid))) {
        let mut b = Bounds {
            font,
            transforms: vec![Affine::IDENTITY],
            ink: None,
        };
        cg.paint(LocationRef::default(), &mut b).ok()?;
        return b.ink.map(|ink| ColorGlyph {
            kind: ColorKind::Layers,
            ink,
            picture: None,
        });
    }
    let p = picture(font, &f, gid)?;
    let ink = [
        p.left,
        p.left + p.w as f64 * p.unit_x,
        p.top - p.h as f64 * p.unit_y,
        p.top,
    ];
    Some(ColorGlyph {
        kind: ColorKind::Bitmap,
        ink,
        picture: Some(Arc::new(p)),
    })
}

/// The largest bitmap the font has for `gid` (CBDT or sbix), decoded.
fn picture(font: &Font, f: &FontRef, gid: u16) -> Option<Picture> {
    let strikes = BitmapStrikes::with_format(f, BitmapFormat::Cbdt)
        .or_else(|| BitmapStrikes::with_format(f, BitmapFormat::Sbix))?;
    let g = strikes.glyph_for_size(Size::unscaled(), GlyphId::new(u32::from(gid)))?;
    let (w, h, px) = match g.data {
        BitmapData::Png(bytes) => decode_png(bytes)?,
        BitmapData::Bgra(bytes) => {
            let (w, h) = (g.width as usize, g.height as usize);
            let px: Vec<[f32; 4]> = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .take(w * h)
                .map(|p| [p[2], p[1], p[0], p[3]].map(|c| f32::from(c) / 255.0))
                .collect();
            (px.len() == w * h).then_some((w, h, px))?
        }
        BitmapData::Mask(_) => return None,
    };
    if w == 0 || h == 0 || g.ppem_x <= 0.0 || g.ppem_y <= 0.0 {
        return None;
    }
    let upem = f64::from(font.units_per_em());
    let (unit_x, unit_y) = (upem / f64::from(g.ppem_x), upem / f64::from(g.ppem_y));
    let left = f64::from(g.bearing_x) + f64::from(g.inner_bearing_x) * unit_x;
    let top = match g.placement_origin {
        Origin::TopLeft => f64::from(g.bearing_y) + f64::from(g.inner_bearing_y) * unit_y,
        Origin::BottomLeft => f64::from(g.bearing_y) + (f64::from(g.inner_bearing_y) + h as f64) * unit_y,
    };
    Some(Picture {
        w,
        h,
        px,
        left,
        top,
        unit_x,
        unit_y,
    })
}

/// A PNG's pixels, premultiplied.
fn decode_png(bytes: &[u8]) -> Option<(usize, usize, Vec<[f32; 4]>)> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let (w, h) = (reader.info().width as usize, reader.info().height as usize);
    if w * h > 4096 * 4096 {
        return None;
    }
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let data = buf.get(..info.buffer_size())?;
    let channels = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None,
    };
    let px: Vec<[f32; 4]> = data
        .chunks_exact(channels)
        .take(w * h)
        .map(|p| {
            let c = |i: usize| f32::from(p[i]) / 255.0;
            let (r, g, b, a) = match channels {
                1 => (c(0), c(0), c(0), 1.0),
                2 => (c(0), c(0), c(0), c(1)),
                3 => (c(0), c(1), c(2), 1.0),
                _ => (c(0), c(1), c(2), c(3)),
            };
            [r * a, g * a, b * a, a]
        })
        .collect();
    (px.len() == w * h).then_some((w, h, px))
}

/// A skrifa transform as an [`Affine`].
fn affine(t: &Transform) -> Affine {
    Affine {
        a: f64::from(t.xx),
        b: f64::from(t.yx),
        c: f64::from(t.xy),
        d: f64::from(t.yy),
        e: f64::from(t.dx),
        f: f64::from(t.dy),
    }
}

/// The inverse of `m`, if it has one.
fn invert(m: &Affine) -> Option<Affine> {
    let det = m.a * m.d - m.b * m.c;
    if det.abs() < 1e-12 || !det.is_finite() {
        return None;
    }
    Some(Affine {
        a: m.d / det,
        b: -m.b / det,
        c: -m.c / det,
        d: m.a / det,
        e: (m.c * m.f - m.d * m.e) / det,
        f: (m.b * m.e - m.a * m.f) / det,
    })
}

/// Collects a COLR glyph's ink box: the boxes of the outlines and clip boxes it paints in.
struct Bounds<'a> {
    font: &'a Font,
    transforms: Vec<Affine>,
    ink: Option<[f64; 4]>,
}

impl Bounds<'_> {
    fn add(&mut self, corners: [[f64; 2]; 4]) {
        let m = self.transforms.last().copied().unwrap_or(Affine::IDENTITY);
        for p in corners {
            let [x, y] = m.apply(p);
            self.ink = Some(match self.ink {
                None => [x, x, y, y],
                Some([x0, x1, y0, y1]) => [x0.min(x), x1.max(x), y0.min(y), y1.max(y)],
            });
        }
    }
}

impl ColorPainter for Bounds<'_> {
    fn push_transform(&mut self, t: Transform) {
        let top = self.transforms.last().copied().unwrap_or(Affine::IDENTITY);
        self.transforms.push(affine(&t).then(&top));
    }

    fn pop_transform(&mut self) {
        self.transforms.pop();
    }

    fn push_clip_glyph(&mut self, glyph_id: GlyphId) {
        let Ok(gid) = u16::try_from(glyph_id.to_u32()) else { return };
        if let Some([x0, x1, y0, y1]) = self.font.outline(gid).ink {
            self.add([[x0, y0], [x1, y0], [x0, y1], [x1, y1]]);
        }
    }

    fn push_clip_box(&mut self, b: BoundingBox<f32>) {
        let (x0, y0, x1, y1) = (f64::from(b.x_min), f64::from(b.y_min), f64::from(b.x_max), f64::from(b.y_max));
        self.add([[x0, y0], [x1, y0], [x0, y1], [x1, y1]]);
    }

    fn pop_clip(&mut self) {}

    fn fill(&mut self, _brush: Brush<'_>) {}

    fn push_layer(&mut self, _mode: CompositeMode) {}
}

/// Paints a COLR glyph into a region of pixels, premultiplied.
struct Painter<'a> {
    font: &'a Font,
    w: usize,
    h: usize,
    /// Samples per pixel side for outlines.
    n: u32,
    /// Paint space (font units at first) to the region's pixels.
    transforms: Vec<Affine>,
    /// The clip in force: coverage per pixel in a rectangle, none outside it.
    clips: Vec<Clip>,
    layers: Vec<(Vec<[f32; 4]>, CompositeMode)>,
    /// The font's colors, premultiplied, and the text's (palette index 0xFFFF).
    palette: Vec<[f32; 4]>,
    foreground: [f32; 4],
}

/// A clip of [`Painter`]: the coverage of the pixels `x0..x1` × `y0..y1` of its region, row by
/// row; the pixels outside are clipped away.
struct Clip {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    cov: Vec<f32>,
}

impl Clip {
    fn width(&self) -> usize {
        self.x1 - self.x0
    }
}

impl Painter<'_> {
    fn transform(&self) -> Affine {
        self.transforms.last().copied().unwrap_or(Affine::IDENTITY)
    }

    /// Coverage of `edges` (in region pixels) times the clip in force, worked out only where both
    /// can cover: layers are mostly small parts of the glyph.
    fn clip_with(&self, edges: &[Edge]) -> Clip {
        let none = |x0, y0| Clip { x0, y0, x1: x0, y1: y0, cov: Vec::new() };
        let Some(prev) = self.clips.last() else { return none(0, 0) };
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for e in edges {
            b = [b[0].min(e.x0.min(e.x1)), b[1].min(e.y0.min(e.y1)), b[2].max(e.x0.max(e.x1)), b[3].max(e.y0.max(e.y1))];
        }
        if !b.iter().all(|v| v.is_finite()) {
            return none(prev.x0, prev.y0);
        }
        let x0 = (b[0].floor().max(0.0) as usize).max(prev.x0);
        let y0 = (b[1].floor().max(0.0) as usize).max(prev.y0);
        let x1 = (b[2].ceil().max(0.0) as usize).min(prev.x1);
        let y1 = (b[3].ceil().max(0.0) as usize).min(prev.y1);
        if x1 <= x0 || y1 <= y0 {
            return none(prev.x0, prev.y0);
        }
        // Moved by whole pixels, the samples fall where they would in the whole region.
        let (dx, dy) = (x0 as f64, y0 as f64);
        let moved: Vec<Edge> = edges
            .iter()
            .map(|e| Edge {
                x0: e.x0 - dx,
                y0: e.y0 - dy,
                x1: e.x1 - dx,
                y1: e.y1 - dy,
            })
            .collect();
        let (w, h) = (x1 - x0, y1 - y0);
        let counts = sample_counts(&moved, w, h, self.n);
        let full = (self.n * self.n) as f32;
        let pw = prev.width();
        let cov = counts
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                let (x, y) = (x0 + i % w, y0 + i / w);
                (f32::from(c) / full).min(1.0) * prev.cov[(y - prev.y0) * pw + (x - prev.x0)]
            })
            .collect();
        Clip { x0, y0, x1, y1, cov }
    }

    fn color(&self, palette_index: u16, alpha: f32) -> [f32; 4] {
        let c = if palette_index == 0xFFFF {
            self.foreground
        } else {
            self.palette.get(usize::from(palette_index)).copied().unwrap_or([0.0; 4])
        };
        c.map(|v| v * alpha.clamp(0.0, 1.0))
    }

    fn stops(&self, stops: &[ColorStop]) -> Vec<(f32, [f32; 4])> {
        stops
            .iter()
            .map(|s| (s.offset, self.color(s.palette_index, s.alpha)))
            .collect()
    }
}

/// `t` on a color line, by its extend mode.
fn extended(t: f32, extend: Extend) -> f32 {
    match extend {
        Extend::Repeat => t - t.floor(),
        Extend::Reflect => {
            let m = t.rem_euclid(2.0);
            if m > 1.0 { 2.0 - m } else { m }
        }
        _ => t,
    }
}

/// The color at `t` on a line through `stops` (sorted by offset), premultiplied.
fn line_color(stops: &[(f32, [f32; 4])], t: f32) -> [f32; 4] {
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
        return [0.0; 4];
    };
    if t <= first.0 {
        return first.1;
    }
    if t >= last.0 {
        return last.1;
    }
    for pair in stops.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if t <= b.0 {
            let span = b.0 - a.0;
            let k = if span > 0.0 { (t - a.0) / span } else { 1.0 };
            return [0, 1, 2, 3].map(|i| a.1[i] + (b.1[i] - a.1[i]) * k);
        }
    }
    last.1
}

/// Where pixels fall on a gradient's color line: the brush's figures worked out once.
enum Line {
    Linear { x0: f32, y0: f32, dx: f32, dy: f32, len: f32 },
    Radial { x0: f32, y0: f32, r0: f32, cdx: f32, cdy: f32, dr: f32, a: f32 },
    Sweep { x0: f32, y0: f32, start: f32, span: f32 },
    Solid,
}

impl Line {
    fn of(brush: &Brush<'_>) -> Line {
        match brush {
            Brush::LinearGradient { p0, p1, .. } => {
                let (dx, dy) = (p1.x - p0.x, p1.y - p0.y);
                Line::Linear {
                    x0: p0.x,
                    y0: p0.y,
                    dx,
                    dy,
                    len: dx * dx + dy * dy,
                }
            }
            Brush::RadialGradient { c0, r0, c1, r1, .. } => {
                let (cdx, cdy, dr) = (c1.x - c0.x, c1.y - c0.y, r1 - r0);
                Line::Radial {
                    x0: c0.x,
                    y0: c0.y,
                    r0: *r0,
                    cdx,
                    cdy,
                    dr,
                    a: cdx * cdx + cdy * cdy - dr * dr,
                }
            }
            Brush::SweepGradient {
                c0, start_angle, end_angle, ..
            } => Line::Sweep {
                x0: c0.x,
                y0: c0.y,
                start: *start_angle,
                span: end_angle - start_angle,
            },
            Brush::Solid { .. } => Line::Solid,
        }
    }

    /// Where point `p` (paint space) falls on the color line (`None`: outside a radial
    /// gradient's cone).
    fn t(&self, p: [f64; 2]) -> Option<f32> {
        let (x, y) = (p[0] as f32, p[1] as f32);
        match *self {
            Line::Linear { x0, y0, dx, dy, len } => {
                Some(if len > 0.0 { ((x - x0) * dx + (y - y0) * dy) / len } else { 0.0 })
            }
            Line::Radial {
                x0, y0, r0, cdx, cdy, dr, a,
            } => {
                // Two-point conical: the largest t whose circle passes through p with r(t) ≥ 0.
                let (pdx, pdy) = (x - x0, y - y0);
                let b = pdx * cdx + pdy * cdy + r0 * dr;
                let c = pdx * pdx + pdy * pdy - r0 * r0;
                let ok = |t: f32| r0 + t * dr >= 0.0;
                if a.abs() < 1e-6 {
                    let t = if b.abs() < 1e-12 { return None } else { c / (2.0 * b) };
                    return ok(t).then_some(t);
                }
                let disc = b * b - a * c;
                if disc < 0.0 {
                    return None;
                }
                let s = disc.sqrt();
                let (t1, t2) = ((b + s) / a, (b - s) / a);
                let (hi, lo) = (t1.max(t2), t1.min(t2));
                if ok(hi) {
                    Some(hi)
                } else if ok(lo) {
                    Some(lo)
                } else {
                    None
                }
            }
            Line::Sweep { x0, y0, start, span } => {
                // Clockwise degrees, as skrifa gives the angles, in the font's y-up space.
                let angle = (-(y - y0).atan2(x - x0).to_degrees()).rem_euclid(360.0);
                Some(if span.abs() > 0.0 { (angle - start) / span } else { 0.0 })
            }
            Line::Solid => Some(0.0),
        }
    }
}

impl ColorPainter for Painter<'_> {
    fn push_transform(&mut self, t: Transform) {
        let top = self.transform();
        self.transforms.push(affine(&t).then(&top));
    }

    fn pop_transform(&mut self) {
        self.transforms.pop();
    }

    fn push_clip_glyph(&mut self, glyph_id: GlyphId) {
        let mut edges = Vec::new();
        if let Ok(gid) = u16::try_from(glyph_id.to_u32()) {
            let m = self.transform();
            for c in &self.font.outline(gid).contours {
                push_contour(&mut edges, c, &m, RASTER_TOLERANCE);
            }
        }
        let clip = self.clip_with(&edges);
        self.clips.push(clip);
    }

    fn push_clip_box(&mut self, b: BoundingBox<f32>) {
        let m = self.transform();
        let (x0, y0, x1, y1) = (f64::from(b.x_min), f64::from(b.y_min), f64::from(b.x_max), f64::from(b.y_max));
        let quad: Vec<[f64; 2]> = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].iter().map(|&p| m.apply(p)).collect();
        let mut edges = Vec::new();
        push_polygon(&mut edges, &quad);
        let clip = self.clip_with(&edges);
        self.clips.push(clip);
    }

    fn pop_clip(&mut self) {
        // The first is the whole region, never popped.
        if self.clips.len() > 1 {
            self.clips.pop();
        }
    }

    fn fill(&mut self, brush: Brush<'_>) {
        let Some(inv) = invert(&self.transform()) else { return };
        let (solid, stops, extend) = match &brush {
            Brush::Solid { palette_index, alpha } => (Some(self.color(*palette_index, *alpha)), Vec::new(), Extend::Pad),
            Brush::LinearGradient { color_stops, extend, .. }
            | Brush::RadialGradient { color_stops, extend, .. }
            | Brush::SweepGradient { color_stops, extend, .. } => (None, self.stops(color_stops), *extend),
        };
        let line = Line::of(&brush);
        let w = self.w;
        let Some(clip) = self.clips.last() else { return };
        let Some((layer, _)) = self.layers.last_mut() else { return };
        let cw = clip.width();
        for (i, &cov) in clip.cov.iter().enumerate() {
            if cov <= 0.0 {
                continue;
            }
            let (x, y) = (clip.x0 + i % cw, clip.y0 + i / cw);
            let Some(dst) = layer.get_mut(y * w + x) else { continue };
            let src = match solid {
                Some(c) => c,
                None => {
                    let p = inv.apply([x as f64 + 0.5, y as f64 + 0.5]);
                    match line.t(p) {
                        Some(t) => line_color(&stops, extended(t, extend)),
                        None => continue,
                    }
                }
            };
            let k = 1.0 - src[3] * cov;
            *dst = [0, 1, 2, 3].map(|c| src[c] * cov + dst[c] * k);
        }
    }

    fn push_layer(&mut self, mode: CompositeMode) {
        self.layers.push((vec![[0.0; 4]; self.w * self.h], mode));
    }

    fn pop_layer(&mut self) {
        if self.layers.len() < 2 {
            return;
        }
        let Some((src, mode)) = self.layers.pop() else { return };
        let Some((dst, _)) = self.layers.last_mut() else { return };
        for (d, s) in dst.iter_mut().zip(&src) {
            *d = composite(*s, *d, mode);
        }
    }
}

/// `s` composited onto `d` (both premultiplied) by a COLR composite mode.
fn composite(s: [f32; 4], d: [f32; 4], mode: CompositeMode) -> [f32; 4] {
    let (sa, da) = (s[3], d[3]);
    let pd = |fs: f32, fd: f32| [0, 1, 2, 3].map(|i| s[i] * fs + d[i] * fd);
    use CompositeMode as M;
    match mode {
        M::Clear => [0.0; 4],
        M::Src => s,
        M::Dest => d,
        M::DestOver => pd(1.0 - da, 1.0),
        M::SrcIn => pd(da, 0.0),
        M::DestIn => pd(0.0, sa),
        M::SrcOut => pd(1.0 - da, 0.0),
        M::DestOut => pd(0.0, 1.0 - sa),
        M::SrcAtop => pd(da, 1.0 - sa),
        M::DestAtop => pd(1.0 - da, sa),
        M::Xor => pd(1.0 - da, 1.0 - sa),
        M::Plus => [0, 1, 2, 3].map(|i| (s[i] + d[i]).min(1.0)),
        M::Screen
        | M::Overlay
        | M::Darken
        | M::Lighten
        | M::ColorDodge
        | M::ColorBurn
        | M::HardLight
        | M::SoftLight
        | M::Difference
        | M::Exclusion
        | M::Multiply
        | M::HslHue
        | M::HslSaturation
        | M::HslColor
        | M::HslLuminosity => blend(s, d, mode),
        _ => pd(1.0, 1.0 - sa),
    }
}

/// The W3C blend modes, on premultiplied colors.
fn blend(s: [f32; 4], d: [f32; 4], mode: CompositeMode) -> [f32; 4] {
    let (sa, da) = (s[3], d[3]);
    let un = |c: [f32; 4]| {
        let a = c[3];
        if a > 0.0 { [c[0] / a, c[1] / a, c[2] / a] } else { [0.0; 3] }
    };
    let (cs, cb) = (un(s), un(d));
    use CompositeMode as M;
    let mixed: [f32; 3] = match mode {
        M::HslHue => set_lum(set_sat(cs, sat(cb)), lum(cb)),
        M::HslSaturation => set_lum(set_sat(cb, sat(cs)), lum(cb)),
        M::HslColor => set_lum(cs, lum(cb)),
        M::HslLuminosity => set_lum(cb, lum(cs)),
        _ => [0, 1, 2].map(|i| separable(cb[i], cs[i], mode)),
    };
    let a = sa + da - sa * da;
    let c = [0, 1, 2].map(|i| s[i] * (1.0 - da) + d[i] * (1.0 - sa) + sa * da * mixed[i]);
    [c[0], c[1], c[2], a]
}

fn separable(cb: f32, cs: f32, mode: CompositeMode) -> f32 {
    use CompositeMode as M;
    let hard_light = |cb: f32, cs: f32| {
        if cs <= 0.5 {
            cb * 2.0 * cs
        } else {
            let s = 2.0 * cs - 1.0;
            cb + s - cb * s
        }
    };
    match mode {
        M::Multiply => cb * cs,
        M::Screen => cb + cs - cb * cs,
        M::Overlay => hard_light(cs, cb),
        M::Darken => cb.min(cs),
        M::Lighten => cb.max(cs),
        M::ColorDodge => {
            if cb <= 0.0 {
                0.0
            } else if cs >= 1.0 {
                1.0
            } else {
                (cb / (1.0 - cs)).min(1.0)
            }
        }
        M::ColorBurn => {
            if cb >= 1.0 {
                1.0
            } else if cs <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - cb) / cs).min(1.0)
            }
        }
        M::HardLight => hard_light(cb, cs),
        M::SoftLight => {
            if cs <= 0.5 {
                cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb)
            } else {
                let d = if cb <= 0.25 { ((16.0 * cb - 12.0) * cb + 4.0) * cb } else { cb.sqrt() };
                cb + (2.0 * cs - 1.0) * (d - cb)
            }
        }
        M::Difference => (cb - cs).abs(),
        M::Exclusion => cb + cs - 2.0 * cb * cs,
        _ => cs,
    }
}

fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    let c = c.map(|v| v + d);
    let l = lum(c);
    let (n, x) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    c.map(|v| {
        let mut v = v;
        if n < 0.0 && l - n != 0.0 {
            v = l + (v - l) * l / (l - n);
        }
        if x > 1.0 && x - l != 0.0 {
            v = l + (v - l) * (1.0 - l) / (x - l);
        }
        v
    })
}

fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let (n, x) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    if x > n { c.map(|v| (v - n) * s / (x - n)) } else { [0.0; 3] }
}

/// A color glyph painted: premultiplied pixels, `w` wide, whose top left one is (`left`, `top`)
/// from the whole pixel the glyph's origin falls in.
pub(crate) struct Painted {
    left: i64,
    top: i64,
    w: usize,
    px: Vec<[f32; 4]>,
}

/// What a painted glyph looks like depends on: the glyph, its transform with the origin's whole
/// pixels taken out, the samples per pixel side and the text's color.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
struct PaintKey {
    gid: u16,
    m: [u64; 6],
    n: u32,
    color: [u8; 4],
}

/// A font's color glyphs as painted, so text drawn again (each key typed) paints again only the
/// ones that changed size or moved by a fraction of a pixel: dozens of layers and gradients make
/// an emoji many times dearer to paint than a letter.
#[derive(Default)]
pub(crate) struct PaintCache {
    glyphs: std::collections::HashMap<PaintKey, Arc<Painted>>,
    pixels: usize,
}

/// The largest glyph kept painted, in pixels; larger ones are painted where they're needed.
const KEPT_AREA: usize = 512 * 512;
/// The pixels a font keeps painted before it starts afresh.
const KEPT_PIXELS: usize = 1 << 21;

/// Paints glyph `g`, color glyph `cg`, into `out`: `bounds`-sized, premultiplied. Its run's color
/// goes to the layers that take the text's color; `n` is the samples per pixel side for outlines.
pub(crate) fn paint(g: &PositionedGlyph, cg: &ColorGlyph, bounds: IRect, n: u32, out: &mut [[f32; 4]]) {
    let t = &g.transform;
    if !(t.e.abs() < 1e9 && t.f.abs() < 1e9) {
        return;
    }
    // Painted at its origin's fraction of a pixel, then put at its whole pixels: the same glyph
    // looks the same wherever it falls on the same fraction.
    let (ox, oy) = (t.e.floor(), t.f.floor());
    let local = Affine {
        e: t.e - ox,
        f: t.f - oy,
        ..*t
    };
    let (ox, oy) = (ox as i64, oy as i64);
    let [x0, x1, y0, y1] = cg.ink;
    let corners = [[x0, y0], [x1, y0], [x0, y1], [x1, y1]].map(|p| local.apply(p));
    let fold = |f: fn(f64, f64) -> f64, k: usize| corners.iter().map(|p| p[k]).fold(corners[0][k], f);
    let (left, top) = (fold(f64::min, 0).floor() - 1.0, fold(f64::min, 1).floor() - 1.0);
    let (right, bottom) = (fold(f64::max, 0).ceil() + 1.0, fold(f64::max, 1).ceil() + 1.0);
    if !(right > left && bottom > top && (right - left) * (bottom - top) <= f64::from(1 << 24)) {
        return;
    }
    let (left, top, right, bottom) = (left as i64, top as i64, right as i64, bottom as i64);
    let (w, h) = ((right - left) as usize, (bottom - top) as usize);
    // Its pixels within `bounds`.
    let cl = (left + ox).max(i64::from(bounds.left));
    let ct = (top + oy).max(i64::from(bounds.top));
    let cr = (right + ox).min(i64::from(bounds.right));
    let cb = (bottom + oy).min(i64::from(bounds.bottom));
    if cr <= cl || cb <= ct {
        return;
    }
    let painted = if w * h <= KEPT_AREA {
        let c = g.color;
        let key = PaintKey {
            gid: g.glyph_id,
            m: [local.a, local.b, local.c, local.d, local.e, local.f].map(f64::to_bits),
            n,
            color: [c.r, c.g, c.b, c.a],
        };
        let kept = g.font.painted().glyphs.get(&key).cloned();
        match kept {
            Some(p) => p,
            None => {
                let Some(px) = region(g, cg, &local.translated(-(left as f64), -(top as f64)), w, h, n) else { return };
                let p = Arc::new(Painted { left, top, w, px });
                let mut cache = g.font.painted();
                if cache.pixels + w * h > KEPT_PIXELS {
                    cache.glyphs.clear();
                    cache.pixels = 0;
                }
                cache.pixels += w * h;
                cache.glyphs.insert(key, p.clone());
                p
            }
        }
    } else {
        // Only the part needed.
        let (left, top) = (cl - ox, ct - oy);
        let (w, h) = ((cr - cl) as usize, (cb - ct) as usize);
        let m = local.translated(-(left as f64), -(top as f64));
        let Some(px) = region(g, cg, &m, w, h, n) else { return };
        Arc::new(Painted { left, top, w, px })
    };
    let bw = bounds.width() as usize;
    let (pl, pt) = (painted.left + ox, painted.top + oy);
    for y in ct..cb {
        for x in cl..cr {
            let Some(&s) = painted.px.get((y - pt) as usize * painted.w + (x - pl) as usize) else { continue };
            if s[3] <= 0.0 {
                continue;
            }
            let (bx, by) = ((x - i64::from(bounds.left)) as usize, (y - i64::from(bounds.top)) as usize);
            if let Some(d) = out.get_mut(by * bw + bx) {
                let k = 1.0 - s[3];
                *d = [0, 1, 2, 3].map(|c| s[c] + d[c] * k);
            }
        }
    }
}

/// Glyph `g`, color glyph `cg`, painted through `m` (font units to the region's pixels) in a
/// `w`×`h` region, premultiplied.
fn region(g: &PositionedGlyph, cg: &ColorGlyph, m: &Affine, w: usize, h: usize, n: u32) -> Option<Vec<[f32; 4]>> {
    if let Some(p) = &cg.picture {
        return Some(draw_picture(p, m, w, h));
    }
    let (font, foreground) = (&*g.font, g.color);
    let f = FontRef::from_index(font.data(), font.index()).ok()?;
    let glyph = f.color_glyphs().get(GlyphId::new(u32::from(g.glyph_id)))?;
    let palette = f
        .color_palettes()
        .get(0)
        .map(|p| {
            p.colors()
                .iter()
                .map(|c| {
                    let a = f32::from(c.alpha) / 255.0;
                    let v = |c: u8| f32::from(c) / 255.0 * a;
                    [v(c.red), v(c.green), v(c.blue), a]
                })
                .collect()
        })
        .unwrap_or_default();
    let fa = f32::from(foreground.a) / 255.0;
    let fg = [foreground.r, foreground.g, foreground.b].map(|v| f32::from(v) / 255.0 * fa);
    let mut painter = Painter {
        font,
        w,
        h,
        n: n.max(4),
        transforms: vec![*m],
        clips: vec![Clip {
            x0: 0,
            y0: 0,
            x1: w,
            y1: h,
            cov: vec![1.0; w * h],
        }],
        layers: vec![(vec![[0.0; 4]; w * h], CompositeMode::SrcOver)],
        palette,
        foreground: [fg[0], fg[1], fg[2], fa],
    };
    glyph.paint(LocationRef::default(), &mut painter).ok()?;
    painter.layers.into_iter().next().map(|(layer, _)| layer)
}

/// A bitmap glyph's pixels through `m` (font units to the region's pixels), `w`×`h`,
/// premultiplied: each pixel the average of 4×4 bilinear samples.
fn draw_picture(p: &Picture, m: &Affine, w: usize, h: usize) -> Vec<[f32; 4]> {
    let mut out = vec![[0.0f32; 4]; w * h];
    let Some(inv) = invert(m) else { return out };
    let sample = |u: f64, v: f64| -> [f32; 4] {
        // Pixel centres at half-integers; outside the picture is transparent.
        let (u, v) = (u - 0.5, v - 0.5);
        let (x0, y0) = (u.floor(), v.floor());
        let (fx, fy) = ((u - x0) as f32, (v - y0) as f32);
        let at = |x: f64, y: f64| -> [f32; 4] {
            if x < 0.0 || y < 0.0 || x >= p.w as f64 || y >= p.h as f64 {
                return [0.0; 4];
            }
            p.px[y as usize * p.w + x as usize]
        };
        let (a, b, c, d) = (at(x0, y0), at(x0 + 1.0, y0), at(x0, y0 + 1.0), at(x0 + 1.0, y0 + 1.0));
        [0, 1, 2, 3].map(|i| {
            let top = a[i] + (b[i] - a[i]) * fx;
            let bottom = c[i] + (d[i] - c[i]) * fx;
            top + (bottom - top) * fy
        })
    };
    const S: usize = 4;
    for (i, px) in out.iter_mut().enumerate() {
        let (x, y) = ((i % w) as f64, (i / w) as f64);
        let mut acc = [0.0f32; 4];
        for sy in 0..S {
            for sx in 0..S {
                let q = inv.apply([x + (sx as f64 + 0.5) / S as f64, y + (sy as f64 + 0.5) / S as f64]);
                let s = sample((q[0] - p.left) / p.unit_x, (p.top - q[1]) / p.unit_y);
                for c in 0..4 {
                    acc[c] += s[c];
                }
            }
        }
        *px = acc.map(|v| v / (S * S) as f32);
    }
    out
}

/// The edge of glyph `g` as its colors draw it (where they're at least half opaque), in the
/// layout's pixels like [`shapes`]: one contour around each part and each hole, for a stroke to
/// go around the colored glyph, layers or picture. Traced from it painted 192 px or more across;
/// empty if it isn't a color glyph.
pub fn silhouette(g: &PositionedGlyph) -> Vec<BezierContour> {
    let Some(cg) = g.font.color_glyph(g.glyph_id) else { return Vec::new() };
    let [x0, x1, y0, y1] = cg.ink;
    let corners = [[x0, y0], [x1, y0], [x0, y1], [x1, y1]].map(|p| g.transform.apply(p));
    let span = |k: usize| {
        let (lo, hi) = corners.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[k]), hi.max(p[k])));
        hi - lo
    };
    let size = span(0).max(span(1));
    if !(size > 0.0 && size < 1e5) {
        return Vec::new();
    }
    let k = (192.0 / size).ceil().clamp(1.0, 8.0);
    let mut big = g.clone();
    big.transform = g.transform.then(&Affine {
        a: k,
        b: 0.0,
        c: 0.0,
        d: k,
        e: 0.0,
        f: 0.0,
    });
    let corners = corners.map(|p| [p[0] * k, p[1] * k]);
    let fold = |f: fn(f64, f64) -> f64, i: usize| corners.iter().map(|p| p[i]).fold(corners[0][i], f);
    let (left, top) = (fold(f64::min, 0).floor() as i32 - 2, fold(f64::min, 1).floor() as i32 - 2);
    let (right, bottom) = (fold(f64::max, 0).ceil() as i32 + 2, fold(f64::max, 1).ceil() as i32 + 2);
    let bounds = IRect::new(left, top, right, bottom);
    let (w, h) = (bounds.width() as usize, bounds.height() as usize);
    let mut px = vec![[0.0f32; 4]; w * h];
    paint(&big, &cg, bounds, 4, &mut px);
    let alpha: Vec<f32> = px.iter().map(|p| p[3]).collect();
    // Back to the layout's pixels, within a tenth of a pixel of the traced edge.
    let at = |p: [f64; 2]| Point::new(((f64::from(left) + p[0]) / k) as f32, ((f64::from(top) + p[1]) / k) as f32);
    trace(&alpha, w, h, 0.5)
        .into_iter()
        .map(|ring| simplify(&ring, 0.1 * k))
        .filter(|ring| ring.len() > 2)
        .map(|ring| {
            let nodes = ring.iter().map(|&p| BezierNode::new(at(p), at(p), at(p))).collect();
            BezierContour::new(nodes, true)
        })
        .collect()
}

/// Where `values` (`w`×`h`, at pixel centres) crosses `level`, as closed rings of points (marching
/// squares; beyond the edges counts as 0): each with the inside on the same side, so holes run
/// against the parts around them.
fn trace(values: &[f32], w: usize, h: usize, level: f32) -> Vec<Vec<[f64; 2]>> {
    // Ordered, so the rings and where they start are the same on every run.
    use std::collections::BTreeMap;
    // Grid point (x, y), from -1 to w and h.
    let v = |x: i64, y: i64| -> f32 {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            return 0.0;
        }
        values[y as usize * w + x as usize]
    };
    let inside = |x: i64, y: i64| v(x, y) >= level;
    // An edge between grid points: (x, y, across), `across` from (x, y) to (x + 1, y), else to
    // (x, y + 1). Where `level` falls along it.
    let point = |(x, y, across): (i64, i64, bool)| -> [f64; 2] {
        let (x2, y2) = if across { (x + 1, y) } else { (x, y + 1) };
        let (a, b) = (v(x, y), v(x2, y2));
        let t = if (b - a).abs() > 1e-6 { f64::from((level - a) / (b - a)) } else { 0.5 };
        let t = t.clamp(1e-3, 1.0 - 1e-3);
        let (fx, fy) = (x as f64 + 0.5, y as f64 + 0.5);
        if across { [fx + t, fy] } else { [fx, fy + t] }
    };
    type EdgeKey = (i64, i64, bool);
    let mut next: BTreeMap<EdgeKey, EdgeKey> = BTreeMap::new();
    for y in -1..h as i64 {
        for x in -1..w as i64 {
            let corners = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
            let ins = corners.map(|(cx, cy)| inside(cx, cy));
            if ins.iter().all(|&i| i) || ins.iter().all(|&i| !i) {
                continue;
            }
            // Top, right, bottom, left; each between corners i and i + 1.
            let edges: [EdgeKey; 4] = [(x, y, true), (x + 1, y, false), (x, y + 1, true), (x, y, false)];
            let crossed: Vec<usize> = (0..4).filter(|&i| ins[i] != ins[(i + 1) % 4]).collect();
            // Pairs of crossed edges, each with the corner it cuts off.
            let pairs: Vec<(usize, usize, usize)> = match crossed.as_slice() {
                &[a, b] => vec![(a, b, 0)],
                _ => {
                    let centre = corners.iter().map(|&(cx, cy)| v(cx, cy)).sum::<f32>() / 4.0 >= level;
                    // Corner i lies between edges i - 1 and i.
                    if centre == ins[0] {
                        vec![(0, 1, 1), (2, 3, 3)]
                    } else {
                        vec![(3, 0, 0), (1, 2, 2)]
                    }
                }
            };
            for (a, b, c) in pairs {
                let (p, q) = (point(edges[a]), point(edges[b]));
                let (cx, cy) = corners[c];
                let r = [cx as f64 + 0.5, cy as f64 + 0.5];
                let cross = (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
                // The inside to the left (y down: a positive cross product).
                if (cross > 0.0) == ins[c] {
                    next.insert(edges[a], edges[b]);
                } else {
                    next.insert(edges[b], edges[a]);
                }
            }
        }
    }
    let mut rings = Vec::new();
    while let Some(&start) = next.keys().next() {
        let mut ring = Vec::new();
        let mut at = start;
        while let Some(to) = next.remove(&at) {
            ring.push(point(at));
            at = to;
        }
        if ring.len() > 2 {
            rings.push(ring);
        }
    }
    rings
}

/// Closed ring `ring` with the points that are within `tolerance` of the line through their
/// neighbours left out (Douglas-Peucker).
fn simplify(ring: &[[f64; 2]], tolerance: f64) -> Vec<[f64; 2]> {
    fn keep(pts: &[[f64; 2]], tolerance: f64, out: &mut Vec<[f64; 2]>) {
        let (Some(&a), Some(&b)) = (pts.first(), pts.last()) else { return };
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt();
        let far = pts
            .iter()
            .enumerate()
            .skip(1)
            .take(pts.len().saturating_sub(2))
            .map(|(i, p)| {
                let d = if len > 1e-12 {
                    ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / len
                } else {
                    (p[0] - a[0]).hypot(p[1] - a[1])
                };
                (i, d)
            })
            .max_by(|x, y| x.1.total_cmp(&y.1));
        match far {
            Some((i, d)) if d > tolerance => {
                keep(&pts[..=i], tolerance, out);
                keep(&pts[i..], tolerance, out);
            }
            _ => out.push(a),
        }
    }
    let Some(&first) = ring.first() else { return Vec::new() };
    // Split at the point farthest from the first, both halves ending where the other starts.
    let far = ring
        .iter()
        .enumerate()
        .max_by(|x, y| {
            let d = |p: &[f64; 2]| (p[0] - first[0]).hypot(p[1] - first[1]);
            d(x.1).total_cmp(&d(y.1))
        })
        .map_or(0, |(i, _)| i);
    let mut closed = ring.to_vec();
    closed.push(first);
    let mut out = Vec::new();
    keep(&closed[..=far], tolerance, &mut out);
    keep(&closed[far..], tolerance, &mut out);
    out
}

/// A part of a color glyph as a shape for a path: its outline, in the layout's pixels like
/// [`crate::render::glyph_contours`], and what fills it.
#[derive(Clone, Debug)]
pub struct ColorShape {
    pub contours: Vec<BezierContour>,
    pub fill: ShapeFill,
}

/// What fills a [`ColorShape`]: colors are unpremultiplied RGBA, gradient stops (position,
/// color) sorted, points in the layout's pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum ShapeFill {
    Solid([u8; 4]),
    /// The color line runs from `start` (0) to `end` (1), padded beyond.
    Linear {
        start: [f64; 2],
        end: [f64; 2],
        stops: Vec<(f32, [u8; 4])>,
    },
    /// Rings around `center`; `x` and `y` are where its two axes reach 1 (an ellipse when
    /// skewed or stretched), padded beyond.
    Radial {
        center: [f64; 2],
        x: [f64; 2],
        y: [f64; 2],
        stops: Vec<(f32, [u8; 4])>,
    },
}

/// Glyph `g`'s layers as shapes, bottom first: each the outline it's clipped to and its fill.
/// Gradients that paths can't hold (sweeps, two-centred or repeating ones) become their average
/// color, and the rarer ways of combining layers plain stacking. Empty for a picture glyph.
pub fn shapes(g: &PositionedGlyph) -> Vec<ColorShape> {
    let Ok(f) = FontRef::from_index(g.font.data(), g.font.index()) else { return Vec::new() };
    let Some(glyph) = f.color_glyphs().get(GlyphId::new(u32::from(g.glyph_id))) else { return Vec::new() };
    let palette: Vec<[f32; 4]> = f
        .color_palettes()
        .get(0)
        .map(|p| {
            p.colors()
                .iter()
                .map(|c| [c.red, c.green, c.blue, c.alpha].map(|v| f32::from(v) / 255.0))
                .collect()
        })
        .unwrap_or_default();
    let fg = [g.color.r, g.color.g, g.color.b, g.color.a].map(|v| f32::from(v) / 255.0);
    let mut s = Shapes {
        font: &g.font,
        transforms: vec![g.transform],
        clips: Vec::new(),
        palette,
        foreground: fg,
        out: Vec::new(),
    };
    if glyph.paint(LocationRef::default(), &mut s).is_err() {
        return Vec::new();
    }
    s.out
}

/// Collects [`ColorShape`]s.
struct Shapes<'a> {
    font: &'a Font,
    transforms: Vec<Affine>,
    /// Glyph clips with the transform they were set under; clip boxes as `None`.
    clips: Vec<Option<(u16, Affine)>>,
    /// Unpremultiplied colors.
    palette: Vec<[f32; 4]>,
    foreground: [f32; 4],
    out: Vec<ColorShape>,
}

impl Shapes<'_> {
    fn transform(&self) -> Affine {
        self.transforms.last().copied().unwrap_or(Affine::IDENTITY)
    }

    fn color(&self, palette_index: u16, alpha: f32) -> [f32; 4] {
        let c = if palette_index == 0xFFFF {
            self.foreground
        } else {
            self.palette.get(usize::from(palette_index)).copied().unwrap_or([0.0; 4])
        };
        [c[0], c[1], c[2], c[3] * alpha.clamp(0.0, 1.0)]
    }

    fn stops(&self, stops: &[ColorStop]) -> Vec<(f32, [u8; 4])> {
        stops
            .iter()
            .map(|st| (st.offset.clamp(0.0, 1.0), to_u8(self.color(st.palette_index, st.alpha))))
            .collect()
    }

    /// The stops' average color, weighted by their spans and alphas.
    fn average(&self, stops: &[ColorStop]) -> [u8; 4] {
        let cs: Vec<(f32, [f32; 4])> = stops.iter().map(|st| (st.offset, self.color(st.palette_index, st.alpha))).collect();
        let mut acc = [0.0f32; 4];
        let mut total = 0.0;
        for (i, (_, c)) in cs.iter().enumerate() {
            let before = if i == 0 { 0.0 } else { (cs[i].0 - cs[i - 1].0) / 2.0 };
            let after = cs.get(i + 1).map_or(0.0, |n| (n.0 - cs[i].0) / 2.0);
            let wt = (before + after).max(1e-3);
            for k in 0..3 {
                acc[k] += c[k] * c[3] * wt;
            }
            acc[3] += c[3] * wt;
            total += wt;
        }
        if acc[3] <= 0.0 || total <= 0.0 {
            return [0; 4];
        }
        to_u8([acc[0] / acc[3], acc[1] / acc[3], acc[2] / acc[3], acc[3] / total])
    }
}

fn to_u8(c: [f32; 4]) -> [u8; 4] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
}

impl ColorPainter for Shapes<'_> {
    fn push_transform(&mut self, t: Transform) {
        let top = self.transform();
        self.transforms.push(affine(&t).then(&top));
    }

    fn pop_transform(&mut self) {
        self.transforms.pop();
    }

    fn push_clip_glyph(&mut self, glyph_id: GlyphId) {
        let clip = u16::try_from(glyph_id.to_u32()).ok().map(|gid| (gid, self.transform()));
        self.clips.push(clip);
    }

    fn push_clip_box(&mut self, _b: BoundingBox<f32>) {
        self.clips.push(None);
    }

    fn pop_clip(&mut self) {
        self.clips.pop();
    }

    fn fill(&mut self, brush: Brush<'_>) {
        // The shape is the innermost glyph clipping it.
        let Some((gid, m)) = self.clips.iter().rev().find_map(|c| *c) else { return };
        let outline = self.font.outline(gid);
        if outline.is_empty() {
            return;
        }
        let contours = outline
            .contours
            .iter()
            .map(|c| to_bezier_contour(&c.iter().map(|s| s.map(|p| m.apply(p))).collect()))
            .collect();
        let t = self.transform();
        let fill = match brush {
            Brush::Solid { palette_index, alpha } => ShapeFill::Solid(to_u8(self.color(palette_index, alpha))),
            Brush::LinearGradient {
                p0,
                p1,
                color_stops,
                extend: Extend::Pad,
            } => ShapeFill::Linear {
                start: t.apply([f64::from(p0.x), f64::from(p0.y)]),
                end: t.apply([f64::from(p1.x), f64::from(p1.y)]),
                stops: self.stops(color_stops),
            },
            Brush::RadialGradient {
                c0, r0, c1, r1, color_stops, extend,
            } if extend == Extend::Pad && (c0.x - c1.x).abs() < 1e-3 && (c0.y - c1.y).abs() < 1e-3 && r0.max(r1) > 0.0 => {
                // One centre: the color line runs from radius r0 to r1; as rings to the larger.
                let big = r0.max(r1);
                let mut stops: Vec<(f32, [u8; 4])> = self
                    .stops(color_stops)
                    .into_iter()
                    .map(|(o, c)| (((r0 + o * (r1 - r0)) / big).clamp(0.0, 1.0), c))
                    .collect();
                stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                let (cx, cy, r) = (f64::from(c0.x), f64::from(c0.y), f64::from(big));
                ShapeFill::Radial {
                    center: t.apply([cx, cy]),
                    x: t.apply([cx + r, cy]),
                    y: t.apply([cx, cy + r]),
                    stops,
                }
            }
            Brush::LinearGradient { color_stops, .. }
            | Brush::RadialGradient { color_stops, .. }
            | Brush::SweepGradient { color_stops, .. } => ShapeFill::Solid(self.average(color_stops)),
        };
        self.out.push(ColorShape { contours, fill });
    }

    fn push_layer(&mut self, _mode: CompositeMode) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_modes_follow_porter_duff() {
        let red = [1.0, 0.0, 0.0, 1.0];
        let half_blue = [0.0, 0.0, 0.5, 0.5];
        assert_eq!(composite(half_blue, red, CompositeMode::SrcOver), [0.5, 0.0, 0.5, 1.0]);
        assert_eq!(composite(half_blue, red, CompositeMode::DestOver), red);
        assert_eq!(composite(half_blue, red, CompositeMode::SrcIn), half_blue);
        assert_eq!(composite(half_blue, red, CompositeMode::DestOut), [0.5, 0.0, 0.0, 0.5]);
        assert_eq!(composite(red, red, CompositeMode::Multiply), red);
        assert_eq!(composite(red, [0.0; 4], CompositeMode::Clear), [0.0; 4]);
    }

    #[test]
    fn color_lines_pad_repeat_and_reflect() {
        let stops = [(0.0, [0.0, 0.0, 0.0, 1.0]), (1.0, [1.0, 1.0, 1.0, 1.0])];
        assert_eq!(line_color(&stops, -1.0), stops[0].1);
        assert_eq!(line_color(&stops, 0.5), [0.5, 0.5, 0.5, 1.0]);
        assert_eq!(extended(1.25, Extend::Repeat), 0.25);
        assert_eq!(extended(1.25, Extend::Reflect), 0.75);
        assert_eq!(extended(1.25, Extend::Pad), 1.25);
    }

    #[test]
    fn traced_rings_go_round_parts_and_holes_opposite_ways() {
        // A ring: 1 within 8 px of the middle of 24×24, 0 within 4 px and beyond.
        let (w, h) = (24, 24);
        let values: Vec<f32> = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f64 - 11.5, (i / w) as f64 - 11.5);
                let r = x.hypot(y);
                if (4.0..=8.0).contains(&r) { 1.0 } else { 0.0 }
            })
            .collect();
        let rings = trace(&values, w, h, 0.5);
        assert_eq!(rings.len(), 2);
        let area = |r: &Vec<[f64; 2]>| {
            r.iter().zip(r.iter().cycle().skip(1)).map(|(p, q)| p[0] * q[1] - q[0] * p[1]).sum::<f64>() / 2.0
        };
        let mut areas: Vec<f64> = rings.iter().map(area).collect();
        areas.sort_by(|a, b| a.abs().total_cmp(&b.abs()));
        // The hole's radius between 3.5 and 4.5 px, the outside's between 7.5 and 8.5 (between the
        // pixel centres in and out), opposite ways round.
        let disc = |r: f64| std::f64::consts::PI * r * r;
        assert!(areas[0] * areas[1] < 0.0, "{areas:?}");
        assert!(areas[0].abs() > disc(3.5) && areas[0].abs() < disc(4.5), "{areas:?}");
        assert!(areas[1].abs() > disc(7.5) && areas[1].abs() < disc(8.5), "{areas:?}");
        // Simplified, still within a tenth of a pixel, in fewer points.
        let fewer = simplify(&rings[0], 0.1);
        assert!(fewer.len() > 8 && fewer.len() < rings[0].len());
    }

    #[test]
    fn affine_inverts() {
        let m = Affine {
            a: 2.0,
            b: 0.5,
            c: -1.0,
            d: 3.0,
            e: 4.0,
            f: -2.0,
        };
        let inv = invert(&m).unwrap_or(Affine::IDENTITY);
        let p = inv.apply(m.apply([1.5, -0.75]));
        assert!((p[0] - 1.5).abs() < 1e-9 && (p[1] + 0.75).abs() < 1e-9);
    }
}
