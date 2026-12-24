//! Text objects: from the document's model to pixels, with FirePixel's adapted text engine
//! (`firecraft-text`). A text object keeps the image stored with it until it is edited, so a file's
//! appearance survives even when its fonts aren't installed.

use firecraft_doc::element::apply_fill_texture;
use firecraft_doc::{Bitmap, Element, ElementKind, Fill, Text, TextRun};
use firecraft_raster::pattern::web_dither_at;
use firecraft_raster::transform::Affine;
use firecraft_raster::{Rgba, RgbaImage};
use firecraft_text::font::borrow::{Cjk, cjk_needed};
use firecraft_text::support::{Rect, Rgba8};
use firecraft_text::{
    Alignment, AntiAlias, CharAttrs, FontDb, FrameKind, LayoutOptions, LeadingMode, Orientation, TextBlock,
    TextLayout,
};

use crate::{DocState, ElementRef, ToolOptions};

fn char_attrs(r: &TextRun) -> CharAttrs {
    CharAttrs {
        font: r.font.clone(),
        size: r.size,
        color: Rgba8::new(r.color.r, r.color.g, r.color.b, r.color.a),
        bold: r.bold,
        italic: r.italic,
        faux_bold: r.faux_bold,
        faux_italic: r.faux_italic,
        underline: r.underline,
        h_scale: r.h_scale,
        kerning: 0.0,
        // FireCraft keeps an em fraction (Fireworks MX); the layout counts tenths of one.
        tracking: r.tracking * 10.0,
        baseline_shift: r.baseline_shift,
        leading: r.leading,
        leading_mode: if r.leading_px {
            LeadingMode::Exact
        } else {
            LeadingMode::Percentage
        },
        alignment: match r.align {
            1 => Alignment::Center,
            2 => Alignment::Right,
            3 => Alignment::Justify,
            4 => Alignment::Stretch,
            _ => Alignment::Left,
        },
        indent: r.indent,
        space_before: r.space_before,
        space_after: r.space_after,
    }
}

/// The engine's description of a text object.
pub fn text_block(t: &Text) -> TextBlock {
    let (l, top, r, b) = t.rect;
    let path = t.path.as_ref().and_then(|tp| {
        let ElementKind::Path(p) = &tp.path.kind else {
            return None;
        };
        let pt = |x: f64, y: f64| firecraft_text::support::Point::new(x as f32, y as f32);
        let contours = p
            .contours
            .iter()
            .map(|c| {
                firecraft_text::support::BezierContour::new(
                    c.points
                        .iter()
                        .map(|q| {
                            firecraft_text::support::BezierNode::new(
                                pt(q.x, q.y),
                                pt(q.x + q.pred.0, q.y + q.pred.1),
                                pt(q.x + q.succ.0, q.y + q.succ.1),
                            )
                        })
                        .collect(),
                    c.closed,
                )
            })
            .collect();
        Some(firecraft_text::TextPath {
            mode: firecraft_text::PathTextMode::from_tami(i64::from(tp.mode)),
            offset: tp.offset,
            contours,
            reversed: false,
        })
    });
    // Fireworks' "No Anti-Alias" is a fill with a hard edge.
    let hard = t.fill.as_ref().is_some_and(|f| !f.anti_alias && f.feather == 0);
    let (kind, bounds) = match t.anchor {
        Some((x, y)) => (
            FrameKind::Point,
            Rect::new(x as f32, y as f32, x as f32, y as f32),
        ),
        None => (
            FrameKind::FixedWidth,
            Rect::new(l as f32, top as f32, r as f32, b as f32),
        ),
    };
    TextBlock {
        bounds,
        runs: t
            .runs
            .iter()
            .map(|run| firecraft_text::TextRun::new(run.text.clone(), char_attrs(run)))
            .collect(),
        auto_kern: t.auto_kern,
        story_kerning: None,
        orientation: Orientation::from_orii(i64::from(t.orientation)),
        antialias: AntiAlias::from_tags(i64::from(t.anti_alias), 192, 64, 8, hard.then_some(0)),
        kind: if path.is_some() { FrameKind::OnPath } else { kind },
        path,
        em_box_lines: !t.cs_layout,
        cs_drawing: t.cs_drawing,
        column_wrap: t.anchor.is_none() && (t.cs_layout || !t.auto_width) && matches!(t.orientation, 1 | 3),
        flat_columns: false,
    }
}

/// A text object's layout, for carets, selections and hit testing.
pub fn layout_of(t: &Text) -> TextLayout {
    firecraft_text::layout(&text_block(t), &FontDb::shared(), &LayoutOptions::default())
}

/// The text as the Text Editor shows it with Show Font (`font`) or Show Size & Color
/// (`size_color`) unticked: in one plain font, or at one size in black.
pub fn display_copy(t: &Text, font: bool, size_color: bool) -> Text {
    let plain = default_style();
    let mut c = t.clone();
    for r in &mut c.runs {
        if !font {
            r.font.clone_from(&plain.font);
            (r.bold, r.italic) = (false, false);
            (r.faux_bold, r.faux_italic) = (false, false);
        }
        if !size_color {
            r.size = plain.size;
            r.color = plain.color;
            r.h_scale = 1.0;
            r.baseline_shift = 0.0;
        }
    }
    c
}

/// A canvas point in the text block's own space (before its matrix).
pub fn to_block(t: &Text, x: f64, y: f64) -> (f64, f64) {
    if t.matrix == Affine::IDENTITY {
        return (x, y);
    }
    t.matrix.invert().map_or((x, y), |m| m.apply(x, y))
}

/// Whether canvas point (`x`, `y`) is on one of the text's laid-out lines: from its first
/// character to its last, its tallest letter's top to its deepest one's bottom. Fireworks MX picks
/// text there, between words and inside letters too, but not in the empty rest of its block
/// (measured 2026-12-15: a double-click in the space of "In a group" edited it, a click right of
/// "Top level" inside its block selected nothing). Horizontal text not on a path; others go by
/// their pixels.
pub fn lines_hit(t: &Text, x: f64, y: f64) -> bool {
    if t.text.is_empty() || t.orientation != 0 || t.on_path || t.path.is_some() {
        return false;
    }
    let (bx, by) = to_block(t, x, y);
    layout_of(t).lines.iter().any(|l| {
        bx >= l.start && bx <= l.start + l.width && by >= l.baseline - l.ascent && by <= l.baseline + l.descent
    })
}

/// A point in the text block's own space on the canvas.
pub fn from_block(t: &Text, x: f64, y: f64) -> (f64, f64) {
    t.matrix.apply(x, y)
}

/// The text drawn with the fonts available here, through its matrix. Emoji keep their own colors:
/// they go over the letters after the text's fill (a gradient, a pattern) is put on those.
pub fn rasterize(t: &Text) -> Option<Bitmap> {
    let m = t.matrix;
    if !m.is_affine() {
        return in_perspective(t);
    }
    // Fireworks MX fills transformed letters as paths; as typed, it draws them with its text engine.
    let moved_only = |v: f64, to: f64| (v / m.i - to).abs() < 1e-9;
    let as_typed = moved_only(m.a, 1.0) && moved_only(m.b, 0.0) && moved_only(m.c, 0.0) && moved_only(m.d, 1.0);
    let layout = placed_layout(t);
    if t.stroke.is_some() || !(as_typed || t.drawn_as_cs()) {
        let b = firecraft_text::render::ink_bounds(&layout).inflate(2, 2);
        let emoji = firecraft_text::render::color_layer(&layout, b).and_then(|i| to_bitmap(&i));
        return stroked(t, letter_paths(t), emoji_outlines(t), emoji, None);
    }
    let (letters, emoji) = firecraft_text::render::render_parts(&layout, None);
    let mut drawn = to_bitmap(&letters);
    if let (Some(d), Some(f)) = (drawn.as_mut(), &t.fill) {
        shade(d, f);
    }
    over(drawn, emoji.and_then(|i| to_bitmap(&i)))
}

/// Lend the text engine to the document crate, for texts in scaled and turned symbol instances.
pub fn install() {
    firecraft_doc::set_text_drawer(|t| {
        if t.on_path || t.text.is_empty() || (!t.edited && fonts_missing(t)) {
            return None;
        }
        rasterize(t)
    });
}

/// The text's layout through its (affine) matrix, as it's drawn on the canvas.
fn placed_layout(t: &Text) -> TextLayout {
    let m = t.matrix;
    let mut layout = layout_of(t);
    if m != Affine::IDENTITY {
        let k = m.i;
        let tm = firecraft_text::raster::Affine {
            a: m.a / k,
            b: m.b / k,
            c: m.c / k,
            d: m.d / k,
            e: m.e / k,
            f: m.f / k,
        };
        // Fireworks CS keeps the letters on whole-pixel baselines before the matrix.
        layout.transformed = firecraft_doc::element::plain_move(&m).is_none();
        for g in &mut layout.glyphs {
            if layout.transformed && g.transform.b == 0.0 && g.transform.c == 0.0 {
                g.transform.f = g.transform.f.round();
            }
            g.transform = g.transform.then(&tm);
        }
        for d in &mut layout.decorations {
            for p in &mut d.quad {
                *p = tm.apply(*p);
            }
        }
    }
    layout
}

/// A picture the text renderer drew, as a bitmap; `None` when it has no pixels (spaces alone).
fn to_bitmap(img: &firecraft_text::support::RgbaImage) -> Option<Bitmap> {
    let b = img.bounds();
    let (w, h) = (img.width() as u32, img.height() as u32);
    if w == 0 || h == 0 {
        return None;
    }
    let pixels: Vec<Rgba> = img.data().iter().map(|p| Rgba::new(p[0], p[1], p[2], p[3])).collect();
    let image = RgbaImage::from_pixels(w, h, pixels)?;
    Some(Bitmap {
        x: i64::from(b.left),
        y: i64::from(b.top),
        image,
    })
}

/// `top` drawn over `below`, on a bitmap large enough for both.
fn over(below: Option<Bitmap>, top: Option<Bitmap>) -> Option<Bitmap> {
    let (below, top) = match (below, top) {
        (Some(b), Some(t)) => (b, t),
        (b, t) => return b.or(t),
    };
    let (x0, y0) = (below.x.min(top.x), below.y.min(top.y));
    let x1 = (below.x + i64::from(below.image.width())).max(top.x + i64::from(top.image.width()));
    let y1 = (below.y + i64::from(below.image.height())).max(top.y + i64::from(top.image.height()));
    let (w, h) = ((x1 - x0).clamp(1, 1 << 15) as u32, (y1 - y0).clamp(1, 1 << 15) as u32);
    let mut image = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    image.copy_from(&below.image, below.x - x0, below.y - y0);
    image.draw(&top.image, top.x - x0, top.y - y0, 255);
    Some(Bitmap { x: x0, y: y0, image })
}

/// The text's characters as path objects. Like Fireworks MX's, they're marked as text outlines
/// (`PTTi` 1): a centred stroke of 1 px or less on them is drawn inside.
fn character_paths(t: &Text, paths: Vec<firecraft_doc::Path>) -> Vec<Element> {
    paths
        .into_iter()
        .map(|p| {
            let mut e = Element::new(ElementKind::Path(p));
            e.raw = Some(firecraft_fwpng::Node::vector(
                "PTH",
                vec![
                    firecraft_fwpng::Node::int("PTT", 1),
                    firecraft_fwpng::Node::bool("FOT", t.fill_over_stroke),
                ],
            ));
            e
        })
        .collect()
}

/// Whether object `e`, transformed by `m`, is text in perspective that can be drawn afresh (as
/// Fireworks MX does), its fonts being here.
pub(crate) fn drawn_in_perspective(e: &Element, m: &Affine) -> bool {
    matches!(&e.kind, ElementKind::Text(t)
        if !t.on_path && t.path.is_none() && !m.then(&t.matrix).is_affine() && (t.edited || !fonts_missing(t)))
}

/// Object `e` transformed by `m`; with `redraw`, text drawn afresh through its new matrix
/// instead of its picture resampled.
pub(crate) fn transformed(
    e: &Element,
    m: &Affine,
    method: firecraft_raster::transform::Resample,
    attrs: firecraft_doc::Attributes,
    redraw: bool,
) -> Element {
    let mut out = e.clone();
    match &mut out.kind {
        ElementKind::Text(t) if redraw => t.cached = None,
        _ => {}
    }
    out.transform_by_attrs(m, method, attrs);
    if redraw && let ElementKind::Text(t) = &mut out.kind {
        refresh(t);
    }
    out
}

/// Text in perspective: its characters' outlines through the matrix, as Fireworks MX draws it
/// (sharp however much it's enlarged). A perspective has a horizon, where it goes on for ever: only
/// the side the middle of the text is on is drawn, as far as [`perspective_window`] (Fireworks MX
/// draws nonsense for text across its horizon, measured 2026-12-18).
fn in_perspective(t: &Text) -> Option<Bitmap> {
    let m = t.matrix;
    let mut flat = t.clone();
    flat.matrix = Affine::IDENTITY;
    let middle = ((t.rect.0 + t.rect.2) / 2.0, (t.rect.1 + t.rect.3) / 2.0);
    let depth = |(x, y): (f64, f64)| m.g * x + m.h * y + m.i;
    let here = depth(middle);
    if here.abs() < 1e-12 {
        return None;
    }
    // 1 at the middle of the text, 0 at the horizon.
    let depth = |p: (f64, f64)| depth(p) / here;
    const NEAREST: f64 = 1.0 / 256.0;
    let (cx, cy) = m.apply(middle.0, middle.1);
    let window = firecraft_doc::element::perspective_window(cx, cy);
    // What is cut off there is cut past the edge, where its stroke doesn't show.
    let past = t.stroke.as_ref().map_or(0.0, firecraft_doc::stroke_fw::margin) + 8.0;
    let sides = [
        (window.0 as f64 - past, window.1 as f64 - past),
        (window.2 as f64 + past, window.3 as f64 + past),
    ];
    let [(l, top), (r, b)] = sides;
    let shown = |(x, y): (f64, f64)| x >= l && x <= r && y >= top && y <= b;
    // Letters as outlines; emoji drawn flat and warped (below), so their colors follow.
    let warp = |mut paths: Vec<firecraft_doc::Path>| {
        for path in &mut paths {
            for c in &mut path.contours {
                let whole = c.points.iter().all(|p| {
                    [(p.x, p.y), (p.x + p.pred.0, p.y + p.pred.1), (p.x + p.succ.0, p.y + p.succ.1)]
                        .into_iter()
                        .all(|q| depth(q) >= NEAREST && shown(m.apply(q.0, q.1)))
                });
                if whole {
                    for p in &mut c.points {
                        let at = m.apply(p.x, p.y);
                        let (pred, succ) = (
                            m.apply(p.x + p.pred.0, p.y + p.pred.1),
                            m.apply(p.x + p.succ.0, p.y + p.succ.1),
                        );
                        p.pred = (pred.0 - at.0, pred.1 - at.1);
                        p.succ = (succ.0 - at.0, succ.1 - at.1);
                        (p.x, p.y) = at;
                    }
                } else {
                    *c = cut_contour(c, &m, &depth, NEAREST, (l, top, r, b));
                }
            }
            path.contours.retain(|c| c.points.len() > 2);
        }
        paths.retain(|p| !p.contours.is_empty());
        paths
    };
    let emoji = emoji_in_perspective(&flat, &m, &depth, NEAREST, window);
    stroked(t, warp(letter_paths(&flat)), warp(emoji_outlines(&flat)), emoji, Some(window))
}

/// Text `flat`'s emoji in perspective `m`: drawn flat in their own colors (enlarged up to 4 times
/// where the perspective enlarges them, so they stay sharp), then the picture warped through `m`
/// within `window`. Nothing beyond `nearest` of the way to the horizon (`depth`), as for the
/// letters.
fn emoji_in_perspective(
    flat: &Text,
    m: &Affine,
    depth: &dyn Fn((f64, f64)) -> f64,
    nearest: f64,
    window: (i64, i64, i64, i64),
) -> Option<Bitmap> {
    let mut layout = layout_of(flat);
    layout.glyphs.retain(|g| g.visible && !g.is_tab && g.is_color());
    if layout.glyphs.is_empty() {
        return None;
    }
    layout.decorations.clear();
    // How much the perspective enlarges the text, at its most (where it's nearer than the horizon).
    let (l, top, r, b) = flat.rect;
    let mut k: f64 = 1.0;
    for p in [(l, top), (r, top), (l, b), (r, b), ((l + r) / 2.0, (top + b) / 2.0)] {
        if depth(p) < nearest {
            continue;
        }
        let at = m.apply(p.0, p.1);
        let (dx, dy) = (m.apply(p.0 + 1.0, p.1), m.apply(p.0, p.1 + 1.0));
        let grow = ((dx.0 - at.0).hypot(dx.1 - at.1)).max((dy.0 - at.0).hypot(dy.1 - at.1));
        if grow.is_finite() {
            k = k.max(grow);
        }
    }
    let k = k.ceil().clamp(1.0, 4.0);
    let enlarge = firecraft_text::raster::Affine {
        a: k,
        b: 0.0,
        c: 0.0,
        d: k,
        e: 0.0,
        f: 0.0,
    };
    for g in &mut layout.glyphs {
        g.transform = g.transform.then(&enlarge);
    }
    let bounds = firecraft_text::render::ink_bounds(&layout).inflate(2, 2);
    let drawn = to_bitmap(&firecraft_text::render::color_layer(&layout, bounds)?)?;
    let shrink = Affine {
        a: 1.0 / k,
        d: 1.0 / k,
        ..Affine::IDENTITY
    };
    let through = m.then(&shrink);
    let (mut image, x, y) = firecraft_raster::transform::transform_image_in(
        &drawn.image,
        drawn.x,
        drawn.y,
        &through,
        firecraft_raster::transform::Resample::Bilinear,
        Some(window),
    )?;
    // Past the horizon the perspective maps back onto the text: leave that out.
    if let Some(inv) = m.invert() {
        let w = i64::from(image.width());
        for (i, p) in image.pixels_mut().iter_mut().enumerate() {
            let (px, py) = ((x + i as i64 % w) as f64 + 0.5, (y + i as i64 / w) as f64 + 0.5);
            if p.a != 0 && depth(inv.apply(px, py)) < nearest {
                *p = Rgba::TRANSPARENT;
            }
        }
    }
    Some(Bitmap { x, y, image })
}

/// An outline through a perspective matrix, cut where its `depth` falls to `nearest` and at the
/// sides of `area` (left, top, right, bottom): straight lines, fine enough to look curved enlarged.
fn cut_contour(
    c: &firecraft_doc::Contour,
    m: &Affine,
    depth: &dyn Fn((f64, f64)) -> f64,
    nearest: f64,
    area: (f64, f64, f64, f64),
) -> firecraft_doc::Contour {
    const FINER: f64 = 16.0;
    let mut big = c.clone();
    for p in &mut big.points {
        (p.x, p.y) = (p.x * FINER, p.y * FINER);
        p.pred = (p.pred.0 * FINER, p.pred.1 * FINER);
        p.succ = (p.succ.0 * FINER, p.succ.1 * FINER);
    }
    let outline: Vec<(f64, f64)> = big.flatten(0.0, 0.0).iter().map(|p| (p.0 / FINER, p.1 / FINER)).collect();
    let mut pts = cut_polygon(&outline, &|p| depth(p) - nearest);
    for p in &mut pts {
        *p = m.apply(p.0, p.1);
    }
    let (l, top, r, b) = area;
    pts = cut_polygon(&pts, &|p| p.0 - l);
    pts = cut_polygon(&pts, &|p| r - p.0);
    pts = cut_polygon(&pts, &|p| p.1 - top);
    pts = cut_polygon(&pts, &|p| b - p.1);
    firecraft_doc::Contour {
        closed: true,
        points: pts
            .into_iter()
            .map(|(x, y)| firecraft_doc::BezierPoint { x, y, pred: (0.0, 0.0), succ: (0.0, 0.0) })
            .collect(),
    }
}

/// The part of a polygon where `inside` (linear along its sides) isn't negative.
fn cut_polygon(pts: &[(f64, f64)], inside: &dyn Fn((f64, f64)) -> f64) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(pts.len() + 4);
    let Some(&last) = pts.last() else { return out };
    let (mut a, mut da) = (last, inside(last));
    for &b in pts {
        let db = inside(b);
        if (da < 0.0) != (db < 0.0) {
            let k = da / (da - db);
            out.push((a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k));
        }
        if db >= 0.0 {
            out.push(b);
        }
        (a, da) = (b, db);
    }
    out
}

/// Stroked text drawn from its letters' paths, its emoji (`emoji`, drawn) and its emoji's
/// outlines (stroked, unfilled), within `window` if given. The emoji are the fill there: with Fill
/// over Stroke they cover the stroke around them, without it the stroke goes over their edges, as
/// on the letters.
fn stroked(
    t: &Text,
    letters: Vec<firecraft_doc::Path>,
    outlines: Vec<firecraft_doc::Path>,
    emoji: Option<Bitmap>,
    window: Option<(i64, i64, i64, i64)>,
) -> Option<Bitmap> {
    if t.fill_over_stroke || emoji.is_none() {
        let mut all = letters;
        all.extend(outlines);
        return over(draw_characters(t, character_paths(t, all), window), emoji);
    }
    let below = over(draw_characters(t, character_paths(t, letters), window), emoji);
    over(below, draw_characters(t, character_paths(t, outlines), window))
}

/// Text drawn from its characters' paths, within `window` if given. Stroked text is drawn this way
/// as Fireworks MX draws it: as its Convert to Paths result, each character filled from its outline
/// and stroked in turn (MX's own stroked text and its converted paths differ by a handful of pixels).
fn draw_characters(t: &Text, chars: Vec<Element>, window: Option<(i64, i64, i64, i64)>) -> Option<Bitmap> {
    let group = Element::new(ElementKind::Group(chars));
    let (x, y, w, h) = group.bounds()?;
    let m = t.stroke.as_ref().map_or(0.0, |s| firecraft_doc::stroke_fw::margin(s).ceil()) + 2.0;
    let (mut x0, mut y0) = ((x - m).floor() as i64, (y - m).floor() as i64);
    let (mut x1, mut y1) = ((x + w + m).ceil() as i64, (y + h + m).ceil() as i64);
    if let Some((l, top, r, b)) = window {
        (x0, y0, x1, y1) = (x0.max(l), y0.max(top), x1.min(r), y1.min(b));
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
    }
    let (w, h) = (
        (x1 - x0).clamp(1, 16_384) as u32,
        (y1 - y0).clamp(1, 16_384) as u32,
    );
    let mut image = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    if t.fill_over_stroke {
        // "Draw fill over stroke": every character's stroke, then every character's fill over all
        // of them (MX keeps the whole text clear of a wide stroke, as in gym3).
        let ElementKind::Group(chars) = group.kind else {
            return None;
        };
        let part = |keep_fill: bool| {
            let only: Vec<Element> = chars
                .iter()
                .cloned()
                .map(|mut e| {
                    if let ElementKind::Path(p) = &mut e.kind {
                        if keep_fill {
                            p.stroke = None;
                        } else {
                            p.fill = None;
                        }
                    }
                    e
                })
                .collect();
            Element::new(ElementKind::Group(only))
        };
        part(false).render_onto(&mut image, x0, y0, &firecraft_doc::RenderCtx::EMPTY);
        part(true).render_onto(&mut image, x0, y0, &firecraft_doc::RenderCtx::EMPTY);
    } else {
        group.render_onto(&mut image, x0, y0, &firecraft_doc::RenderCtx::EMPTY);
    }
    Some(Bitmap { x: x0, y: y0, image })
}

/// Text > Convert to Paths: one path per character (none for spaces) and one per underline, as
/// Fireworks MX makes them: the fonts' outlines on whole-pixel baselines, through the
/// text's matrix, each filled with the text's fill or its character's colour. Emoji become their
/// colored shapes (see [`emoji_paths`]) or pictures ([`emoji_pictures`]) over the letters; a
/// stroke goes around them as [`stroked`] draws it, under them with Fill over Stroke, else over.
fn converted(t: &Text) -> Vec<Element> {
    let (letters, outlines) = (letter_paths(t), emoji_outlines(t));
    let mut shapes = letters;
    if t.fill_over_stroke {
        shapes.extend(outlines.iter().cloned());
    }
    shapes.extend(emoji_paths(t));
    let mut out = character_paths(t, shapes);
    if let Some(b) = emoji_pictures(t) {
        out.push(Element::new(ElementKind::Bitmap(b)));
    }
    if !t.fill_over_stroke {
        out.extend(character_paths(t, outlines));
    }
    out
}

/// The text's layout as its paths are made: baselines on whole pixels, and in Fireworks MX text
/// each character too.
fn path_layout(t: &Text) -> TextLayout {
    let mut layout = layout_of(t);
    for g in &mut layout.glyphs {
        if g.transform.b == 0.0 && g.transform.c == 0.0 {
            g.transform.f = g.transform.f.round();
            if !t.drawn_as_cs() {
                g.transform.e = g.transform.e.round();
            }
        }
    }
    layout
}

/// A path's contours from the text renderer's, through matrix `m`.
fn contours_through(shape: &[firecraft_text::support::BezierContour], m: &Affine) -> Vec<firecraft_doc::Contour> {
    let at = |p: firecraft_text::support::Point| m.apply(f64::from(p.x), f64::from(p.y));
    shape
        .iter()
        .map(|c| firecraft_doc::Contour {
            closed: c.closed,
            points: c
                .nodes
                .iter()
                .map(|n| {
                    let (x, y) = at(n.pt);
                    let (px, py) = at(n.ctrl_in);
                    let (sx, sy) = at(n.ctrl_out);
                    firecraft_doc::BezierPoint {
                        x,
                        y,
                        pred: (px - x, py - y),
                        succ: (sx - x, sy - y),
                    }
                })
                .collect(),
        })
        .collect()
}

/// A plain solid fill.
fn solid_fill(color: Rgba) -> Fill {
    Fill {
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
    }
}

/// The emoji of the text as paths, through its matrix: each layer of a color emoji (Windows' kind)
/// a path in its color or gradient, bottom first, no stroke. Emoji that are pictures (Linux's
/// and macOS' kind) aren't paths: see [`emoji_pictures`].
pub fn emoji_paths(t: &Text) -> Vec<firecraft_doc::Path> {
    use firecraft_raster::gradient::{Gradient, GradientKind};
    use firecraft_text::color::ShapeFill;
    let layout = path_layout(t);
    let m = t.matrix;
    let rgba = |c: [u8; 4]| Rgba::new(c[0], c[1], c[2], c[3]);
    let gradient = |kind: GradientKind, category: &str, stops: &[(f32, [u8; 4])], start, end, side| {
        let colors: Vec<(f32, Rgba)> = stops.iter().map(|(o, c)| (*o, Rgba::new(c[0], c[1], c[2], 255))).collect();
        let first = colors.first().map_or(Rgba::TRANSPARENT, |c| c.1);
        let mut f = solid_fill(first);
        f.category = category.into();
        f.gradient = Some(Gradient {
            kind,
            colors,
            opacity: stops.iter().map(|(o, c)| (*o, c[3])).collect(),
            start,
            end,
            side,
        });
        f
    };
    let at = |p: [f64; 2]| m.apply(p[0], p[1]);
    let mut out = Vec::new();
    for g in layout.visible_glyphs().filter(|g| !g.is_tab && g.is_color()) {
        for shape in firecraft_text::color::shapes(g) {
            let fill = match &shape.fill {
                ShapeFill::Solid(c) => solid_fill(rgba(*c)),
                ShapeFill::Linear { start, end, stops } => {
                    let (s, e) = (at(*start), at(*end));
                    // Fireworks' third handle: square to the line, as long.
                    let side = (s.0 - (e.1 - s.1), s.1 + (e.0 - s.0));
                    gradient(GradientKind::Linear, "fc_Linear", stops, s, e, side)
                }
                ShapeFill::Radial { center, x, y, stops } => {
                    gradient(GradientKind::Elliptical, "fc_Elliptical", stops, at(*center), at(*x), at(*y))
                }
            };
            out.push(firecraft_doc::Path {
                contours: contours_through(&shape.contours, &m),
                fill: Some(fill),
                stroke: None,
                rect: None,
                pcl: None,
                texture_origin: None,
            });
        }
    }
    out
}

/// The text's emoji that are pictures (Linux's and macOS' emoji fonts), drawn through its matrix,
/// for Convert to Paths: they can't be paths, so they stay a bitmap.
pub fn emoji_pictures(t: &Text) -> Option<Bitmap> {
    if !t.matrix.is_affine() {
        return None;
    }
    let mut layout = placed_layout(t);
    layout.glyphs.retain(|g| {
        g.font
            .color_glyph(g.glyph_id)
            .is_some_and(|c| c.kind == firecraft_text::color::ColorKind::Bitmap)
    });
    layout.decorations.clear();
    let b = firecraft_text::render::ink_bounds(&layout).inflate(2, 2);
    firecraft_text::render::color_layer(&layout, b).and_then(|i| to_bitmap(&i))
}

/// The text's letters (and underlines) as paths, as Convert to Paths makes them.
fn letter_paths(t: &Text) -> Vec<firecraft_doc::Path> {
    let layout = path_layout(t);
    let rgba = |c: Rgba8| Rgba::new(c.r, c.g, c.b, c.a);
    // The colours and runs in the order `glyph_contours` lists the shapes.
    let info: Vec<(Rgba, usize)> = layout
        .visible_glyphs()
        .filter(|g| !g.is_tab && !g.is_color() && !g.font.outline(g.glyph_id).is_empty())
        .map(|g| (rgba(g.color), g.run))
        .chain(layout.decorations.iter().map(|d| (rgba(d.color), d.run)))
        .collect();
    let glyphs = info.len() - layout.decorations.len();
    let m = t.matrix;
    let contours = if t.drawn_as_cs() {
        firecraft_text::render::glyph_contours(&layout)
    } else {
        firecraft_text::render::fireworks_glyph_contours(&layout)
    };
    let shapes: Vec<_> = contours
        .into_iter()
        .zip(info)
        .collect();
    // Fireworks MX puts each underline after its run's characters.
    let (mut order, underlines) = shapes.split_at(glyphs.min(shapes.len()));
    let mut ordered: Vec<_> = Vec::with_capacity(shapes.len());
    let mut pending: Vec<_> = underlines.iter().collect();
    while let Some((first, rest)) = order.split_first() {
        ordered.push(first);
        let run = first.1.1;
        if rest.first().is_none_or(|next| next.1.1 != run) {
            ordered.extend(pending.iter().filter(|u| u.1.1 <= run));
            pending.retain(|u| u.1.1 > run);
        }
        order = rest;
    }
    ordered.extend(pending);
    ordered
        .into_iter()
        .map(|(shape, (color, _))| {
            let fill = match &t.fill {
                Some(f) => {
                    // The characters' own colors count, as when drawn without a stroke.
                    let mut f = Fill { color: *color, ..f.clone() };
                    // Each character tiles its texture from its own corner.
                    if let Some(p) = f.texture.as_mut().and_then(|t| t.placement.as_mut()) {
                        (p.e, p.f) = (0.0, 0.0);
                    }
                    f
                }
                None => solid_fill(*color),
            };
            firecraft_doc::Path {
                contours: contours_through(shape, &m),
                fill: Some(fill),
                // Fireworks MX keeps the text's stroke on every character.
                stroke: t.stroke.clone(),
                rect: None,
                pcl: None,
                texture_origin: None,
            }
        })
        .collect()
}

/// With a stroke, each emoji's outline as a path, stroked and unfilled, for the stroke to go
/// around the emoji; none without. See [`emoji_outline`].
fn emoji_outlines(t: &Text) -> Vec<firecraft_doc::Path> {
    let mut paths = Vec::new();
    if t.stroke.is_some() {
        let (layout, m) = (path_layout(t), t.matrix);
        for g in layout.visible_glyphs().filter(|g| !g.is_tab && g.is_color()) {
            let shape = emoji_outline(g);
            if shape.is_empty() {
                continue;
            }
            paths.push(firecraft_doc::Path {
                contours: contours_through(&shape, &m),
                fill: None,
                stroke: t.stroke.clone(),
                rect: None,
                pcl: None,
                texture_origin: None,
            });
        }
    }
    paths
}

/// The emoji outlines worked out so far ([`emoji_outline`]), by font, glyph and size (at the
/// origin): uniting an emoji's layers takes a while (a third of a second for Segoe UI Emoji's
/// woman with red hair), and text is drawn again with each key typed. Each entry keeps its font,
/// so the font's address stays its own.
type OutlineKey = (usize, u16, [u64; 4]);
type KeptOutline = (std::sync::Arc<firecraft_text::Font>, std::sync::Arc<Vec<firecraft_doc::pathops::Contour>>);
static EMOJI_OUTLINES: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<OutlineKey, KeptOutline>>> =
    std::sync::LazyLock::new(Default::default);

/// Emoji `g`'s outline, in the layout's pixels: the union of its layers' shapes (those with any
/// color to show), in the font's own curves; for a picture emoji, its edge traced from its
/// pixels ([`firecraft_text::color::silhouette`]).
fn emoji_outline(g: &firecraft_text::PositionedGlyph) -> Vec<firecraft_text::support::BezierContour> {
    use firecraft_doc::pathops::{Contour, FillRule, GRID, Node, union_all};
    use firecraft_text::color::{ColorKind, ShapeFill};
    if g.font.color_glyph(g.glyph_id).is_none_or(|c| c.kind != ColorKind::Layers) {
        return firecraft_text::color::silhouette(g);
    }
    let tm = g.transform;
    let key: OutlineKey = (
        std::sync::Arc::as_ptr(&g.font) as usize,
        g.glyph_id,
        [tm.a, tm.b, tm.c, tm.d].map(f64::to_bits),
    );
    let kept = EMOJI_OUTLINES.lock().unwrap_or_else(|e| e.into_inner()).get(&key).map(|(_, o)| o.clone());
    let outline = kept.unwrap_or_else(|| {
        let mut at_origin = g.clone();
        (at_origin.transform.e, at_origin.transform.f) = (0.0, 0.0);
        let shows = |f: &ShapeFill| match f {
            ShapeFill::Solid(c) => c[3] > 0,
            ShapeFill::Linear { stops, .. } | ShapeFill::Radial { stops, .. } => stops.iter().any(|(_, c)| c[3] > 0),
        };
        let shapes: Vec<(Vec<Contour>, FillRule)> = firecraft_text::color::shapes(&at_origin)
            .iter()
            .filter(|s| shows(&s.fill))
            .map(|s| (s.contours.iter().map(Contour::from_bezier).collect(), FillRule::NonZero))
            .collect();
        let united = std::sync::Arc::new(union_all(shapes, GRID));
        let mut cache = EMOJI_OUTLINES.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= 256 {
            cache.clear();
        }
        cache.insert(key, (g.font.clone(), united.clone()));
        united
    });
    if outline.is_empty() {
        return firecraft_text::color::silhouette(g);
    }
    let d = firecraft_stroke::support::geom::Vec2::new(tm.e, tm.f);
    outline
        .iter()
        .map(|c| {
            let moved = c.nodes.iter().map(|n| Node::new(n.anchor + d, n.ctrl_in + d, n.ctrl_out + d)).collect();
            Contour::new(moved, c.closed).to_bezier()
        })
        .collect()
}

/// Paint a gradient, pattern or web dither fill through the text's coverage in `b`, sampled at
/// each pixel's canvas coordinate as for paths, then apply the fill's texture.
fn shade(b: &mut Bitmap, f: &Fill) {
    if f.gradient.is_some() || f.pattern.is_some() || f.dither.is_some() {
        let w = b.image.width().max(1) as i64;
        let (x0, y0) = (b.x, b.y);
        for (i, p) in b.image.pixels_mut().iter_mut().enumerate() {
            if p.a == 0 {
                continue;
            }
            let (cx, cy) = (x0 + i as i64 % w, y0 + i as i64 / w);
            let (fx, fy) = (cx as f64, cy as f64);
            let c = match (&f.gradient, &f.pattern, &f.dither) {
                (Some(g), _, _) => g.color_at(fx, fy),
                (_, Some(q), _) => q.color_at(fx, fy),
                (_, _, Some(tile)) => {
                    let c = web_dither_at(tile, fx, fy);
                    if f.dither_transparent && (cx + cy) % 2 != 0 {
                        Rgba { a: 0, ..c }
                    } else {
                        c
                    }
                }
                _ => *p,
            };
            let a = (u32::from(p.a) * u32::from(c.a) + 127) / 255;
            *p = Rgba { a: a as u8, ..c };
        }
    }
    apply_fill_texture(&mut b.image, f, (0.0, 0.0), (b.x, b.y));
}

/// Whether one of the text's fonts isn't here (a replacement would draw it).
fn fonts_missing(t: &Text) -> bool {
    let fonts = FontDb::shared();
    t.runs.iter().any(|r| {
        !fonts
            .resolve(&r.font, r.bold, r.italic)
            .is_some_and(|f| !f.substituted)
    })
}

/// Show a change to the text's fill: drawn again, or, while one of its fonts is missing and it
/// hasn't been edited, its stored glyphs shaded afresh (so it keeps Fireworks' appearance).
pub fn restyle(t: &mut Text) {
    if !t.edited && !t.baked_effects && t.stroke.is_none() && fonts_missing(t) {
        let color = t.runs.first().map_or(t.color, |r| r.color);
        if let Some(b) = &mut t.cached {
            for p in b.image.pixels_mut() {
                *p = Rgba { a: p.a, ..color };
            }
            if let Some(f) = &t.fill {
                shade(b, f);
            }
            return;
        }
    }
    refresh(t);
}

/// Formatting for new text.
pub fn default_style() -> TextRun {
    TextRun {
        text: String::new(),
        font: "Arial".into(),
        size: 12.0,
        color: Rgba::BLACK,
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
    }
}

/// A run's font as Fireworks MX (through Windows) names it: the family of four styles plus bold
/// and italic, so "Akrobat-Black" becomes "Akrobat Black" and "Arial-BoldMT" bold "Arial". Fireworks
/// CS finds fonts by these names too. A font that isn't installed keeps its name.
pub fn windows_font(r: &mut TextRun) {
    if let Some(w) = FontDb::shared().windows_name(&r.font, r.bold, r.italic) {
        r.font = w.family;
        r.bold = w.bold;
        r.italic = w.italic;
    }
}

/// The family and style a run's font shows as in the Property inspector ("Akrobat", "Black");
/// a font that isn't installed shows its name and no style.
pub fn font_label(r: &TextRun) -> (String, Option<String>) {
    FontDb::shared()
        .family_and_style(&r.font, r.bold, r.italic)
        .map_or_else(|| (r.font.clone(), None), |(f, s)| (f, Some(s)))
}

/// Bold and italic as the controls show them, by the document's Text setting: Fireworks MX's
/// (`mx`: a four-style family's bold or italic member counts, as Windows names it: Arial Italic is
/// Arial with Italic on) or Fireworks CS's (only bold or slant made up on top of the face: Arial
/// Italic is the style Italic, Italic off). Whatever the file named the font.
pub fn shown_style(r: &TextRun, mx: bool) -> (bool, bool) {
    let fonts = FontDb::shared();
    let named = if mx {
        fonts.windows_name(&r.font, r.bold, r.italic).map(|w| (w.bold, w.italic))
    } else {
        fonts.postscript_name(&r.font, r.bold, r.italic).map(|(_, b, i)| (b, i))
    };
    let (bold, italic) = named.unwrap_or((r.bold, r.italic));
    (bold || r.faux_bold, italic || r.faux_italic)
}

/// A run as the controls show it: its family's name ("Arial", not `Arial-ItalicMT`) and
/// [`shown_style`]'s bold and italic.
pub fn shown_run(r: &TextRun, mx: bool) -> TextRun {
    let (bold, italic) = shown_style(r, mx);
    TextRun {
        font: font_label(r).0,
        bold,
        italic,
        ..r.clone()
    }
}

/// The B button. Fireworks MX's (`mx`) picks the family's bold or regular face. Fireworks CS's
/// leaves the face alone and draws it bolder, a bold one too (CS6, measured 2026-12-17).
pub fn set_bold(r: &mut TextRun, on: bool, mx: bool) {
    if mx {
        windows_font(r);
        r.bold = on;
    } else if !on && made_up(r).0 {
        r.bold = false;
    }
    r.faux_bold = on && !mx;
}

/// The I button, as [`set_bold`]: the family's italic face, or the face slanted.
pub fn set_italic(r: &mut TextRun, on: bool, mx: bool) {
    if mx {
        windows_font(r);
        r.italic = on;
    } else if !on && made_up(r).1 {
        r.italic = false;
    }
    r.faux_italic = on && !mx;
}

/// Whether a run's [`TextRun::bold`] and `italic` are made up, its family having no such face.
fn made_up(r: &TextRun) -> (bool, bool) {
    FontDb::shared()
        .postscript_name(&r.font, r.bold, r.italic)
        .map_or((r.bold, r.italic), |(_, b, i)| (b, i))
}

/// Whether the document's Text setting changes how a text is drawn: Strong, transformed, stroked, and
/// underlined text have rules of their own in Fireworks CS.
fn drawn_by_setting(t: &Text) -> bool {
    t.anti_alias == 2
        || t.stroke.is_some()
        || firecraft_doc::element::plain_move(&t.matrix).is_none()
        || t.runs.iter().any(|r| r.underline)
}

/// Set how a pasted object's texts are drawn when they're drawn again ([`Text::cs_drawing`]).
pub(crate) fn set_cs_drawing(e: &mut Element, cs: bool) {
    match &mut e.kind {
        ElementKind::Text(t) => t.cs_drawing = cs,
        ElementKind::Group(c) => c.iter_mut().for_each(|x| set_cs_drawing(x, cs)),
        ElementKind::Masked { content, mask, .. } => {
            content.iter_mut().for_each(|x| set_cs_drawing(x, cs));
            set_cs_drawing(mask, cs);
        }
        _ => {}
    }
}

/// Turn bold and italic a family has no face for into Fireworks CS's, made up on top of the face
/// (which is how they are saved in Modern mode). Whether any run had them.
fn as_fireworks_cs_styles(t: &mut Text) -> bool {
    let mut any = false;
    for r in &mut t.runs {
        let (bold, italic) = made_up(r);
        if bold || italic {
            (r.bold, r.italic) = (r.bold && !bold, r.italic && !italic);
            (r.faux_bold, r.faux_italic) = (r.faux_bold || bold, r.faux_italic || italic);
            any = true;
        }
    }
    any
}

/// Turn Fireworks CS's bold and italic into Fireworks MX's, which has no others: Arial made bolder
/// becomes Arial Bold. Whether any run had them.
fn as_fireworks_mx_styles(t: &mut Text) -> bool {
    let mut any = false;
    for r in t.runs.iter_mut().filter(|r| r.faux_bold || r.faux_italic) {
        let (bold, italic) = (r.faux_bold, r.faux_italic);
        windows_font(r);
        (r.bold, r.italic) = (r.bold || bold, r.italic || italic);
        (r.faux_bold, r.faux_italic) = (false, false);
        any = true;
    }
    any
}

/// The styles of a font family, lightest first ("Thin" .. "Black").
pub fn family_styles(family: &str) -> Vec<String> {
    FontDb::shared().styles(family).into_iter().map(|s| s.name).collect()
}

/// Give a run font `family`, keeping its style when the family has one of that name.
pub fn set_family(r: &mut TextRun, family: &str) {
    let (_, style) = font_label(r);
    r.font = family.to_owned();
    match style {
        Some(style) if family_styles(family).contains(&style) => set_style(r, &style),
        _ => windows_font(r),
    }
}

/// Give a run style `style` ("Black") of its family.
pub fn set_style(r: &mut TextRun, style: &str) {
    let fonts = FontDb::shared();
    let (family, _) = font_label(r);
    let Some(face) = fonts.styles(&family).into_iter().find(|s| s.name == style) else {
        return;
    };
    let Some(ps) = fonts.face(face.id).map(|f| f.names.ps_name.clone()) else {
        return;
    };
    if let Some(w) = fonts.windows_name(&ps, false, false) {
        r.font = w.family;
        r.bold = w.bold;
        r.italic = w.italic;
    }
}

/// How many characters the text has.
pub fn char_count(t: &Text) -> usize {
    t.runs.iter().map(|r| r.text.chars().count()).sum()
}

/// Make `i` a run boundary: the index of the run starting there.
fn split_at(t: &mut Text, i: usize) -> usize {
    let mut at = 0;
    for k in 0..t.runs.len() {
        let Some(run) = t.runs.get_mut(k) else { break };
        let n = run.text.chars().count();
        if i == at {
            return k;
        }
        if i < at + n {
            let cut: usize = run.text.chars().take(i - at).map(char::len_utf8).sum();
            let tail = run.text.split_off(cut);
            let mut next = run.clone();
            next.text = tail;
            t.runs.insert(k + 1, next);
            return k + 1;
        }
        at += n;
    }
    t.runs.len()
}

/// Tidy runs and the object's summary of them: neighbours that match merge, and one (possibly
/// empty) run always remains to carry the formatting.
fn normalize(t: &mut Text) {
    let keep = t.runs.first().cloned();
    t.runs.retain(|r| !r.text.is_empty());
    let mut merged: Vec<TextRun> = Vec::with_capacity(t.runs.len());
    for r in t.runs.drain(..) {
        match merged.last_mut() {
            Some(last)
                if TextRun {
                    text: String::new(),
                    ..last.clone()
                } == TextRun {
                    text: String::new(),
                    ..r.clone()
                } =>
            {
                last.text.push_str(&r.text);
            }
            _ => merged.push(r),
        }
    }
    if merged.is_empty()
        && let Some(mut first) = keep
    {
        first.text.clear();
        merged.push(first);
    }
    t.runs = merged;
    t.text = t.runs.iter().map(|r| r.text.as_str()).collect();
    if let Some(r) = t.runs.first() {
        t.font.clone_from(&r.font);
        t.size = r.size;
        t.color = r.color;
        t.bold = r.bold;
        t.italic = r.italic;
        t.underline = r.underline;
    }
}

/// Formatting at a caret position: of the character before it, as typing continues it.
pub fn style_at(t: &Text, i: usize) -> TextRun {
    let mut at = 0;
    let mut style = t.runs.first().cloned().unwrap_or_else(default_style);
    for r in &t.runs {
        if at >= i && at > 0 {
            break;
        }
        style = r.clone();
        at += r.text.chars().count();
    }
    style.text.clear();
    style
}

/// Insert characters at `at`, in `style` or the formatting there.
pub fn insert(t: &mut Text, at: usize, s: &str, style: Option<&TextRun>) {
    let mut run = style.cloned().unwrap_or_else(|| style_at(t, at));
    run.text = s.to_owned();
    let k = split_at(t, at);
    t.runs.insert(k, run);
}

/// Remove characters `range`.
pub fn delete(t: &mut Text, range: std::ops::Range<usize>) {
    let start = split_at(t, range.start);
    let end = split_at(t, range.end).max(start);
    let end = end.min(t.runs.len());
    let keep = t.runs.first().cloned();
    t.runs.drain(start.min(end)..end);
    if t.runs.is_empty()
        && let Some(mut run) = keep
    {
        run.text.clear();
        t.runs.push(run);
    }
}

/// Commands > Text: a change of case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextCase {
    /// UPPERCASE.
    Upper,
    /// lowercase.
    Lower,
    /// Title Case: each word's first letter capitalized, the rest lowercased.
    Title,
}

/// Change the case of characters `range`, each run keeping its formatting. Returns the range's
/// new end (a mapping can change the number of characters: "ß" becomes "SS").
///
/// Without `language`, as Fireworks CS6's Commands > Text > Case scripts do (JavaScript's
/// `toUpperCase`/`toLowerCase`: Unicode's default mapping), Title Case capitalizing the character
/// after white space. With an ICU language tag ("tr"), by that language's rules (ICU4X): Turkish
/// and Azerbaijani "i" to "İ" and "I" to "ı", Lithuanian dots, Greek capitals without accents,
/// Dutch "IJ"; Title Case capitalizes each word's first letter past punctuation before it
/// ("«merhaba" to "«Merhaba"; Fireworks CS6 capitalizes the "«"). Title Case lowercases the rest
/// of each word either way ("hELLO" to "Hello"; CS6's leaves it, "HELLO", which the user counts
/// a bug, 2026-12-15).
pub fn change_case(t: &mut Text, range: std::ops::Range<usize>, case: TextCase, language: Option<&str>) -> usize {
    use icu_casemap::options::{LeadingAdjustment, TitlecaseOptions, TrailingCase};
    let lang = language.and_then(|l| l.parse::<icu_locale_core::LanguageIdentifier>().ok());
    // A word starts after white space, or where the text does.
    let mut word_start = range.start == 0
        || t.text.chars().nth(range.start - 1).is_some_and(char::is_whitespace);
    let start = split_at(t, range.start);
    let end = split_at(t, range.end).max(start);
    let mut new_len = 0;
    for run in t.runs.iter_mut().take(end).skip(start) {
        let mapped = match (case, &lang) {
            (TextCase::Upper, None) => run.text.to_uppercase(),
            (TextCase::Lower, None) => run.text.to_lowercase(),
            (TextCase::Upper, Some(l)) => icu_casemap::CaseMapper::new().uppercase_to_string(&run.text, l).into_owned(),
            (TextCase::Lower, Some(l)) => icu_casemap::CaseMapper::new().lowercase_to_string(&run.text, l).into_owned(),
            (TextCase::Title, _) => {
                let mapper = icu_casemap::TitlecaseMapper::new();
                let mut options = TitlecaseOptions::default();
                options.trailing_case = Some(TrailingCase::Lower);
                options.leading_adjustment = Some(LeadingAdjustment::Auto);
                let mut out = String::with_capacity(run.text.len());
                let mut rest = run.text.as_str();
                while !rest.is_empty() {
                    // White space, then a word (to the next white space).
                    let blank = rest.find(|c: char| !c.is_whitespace()).unwrap_or(rest.len());
                    if blank > 0 {
                        word_start = true;
                    }
                    out.push_str(&rest[..blank]);
                    rest = &rest[blank..];
                    let word = rest.find(char::is_whitespace).unwrap_or(rest.len());
                    let (w, tail) = rest.split_at(word);
                    match (&lang, word_start && !w.is_empty()) {
                        // The word's start: its first letter capitalized, the rest lowercased.
                        (Some(l), true) => out.push_str(&mapper.titlecase_segment_to_string(w, l, options)),
                        (None, true) => {
                            let mut chars = w.chars();
                            if let Some(first) = chars.next() {
                                out.extend(first.to_uppercase());
                                out.push_str(&chars.as_str().to_lowercase());
                            }
                        }
                        // The rest of a word begun in an earlier run.
                        (Some(l), false) => {
                            out.push_str(&icu_casemap::CaseMapper::new().lowercase_to_string(w, l));
                        }
                        (None, false) => out.push_str(&w.to_lowercase()),
                    }
                    if word_start && !w.is_empty() {
                        // Punctuation alone (the word's letters in the next run) leaves it open,
                        // by the language's rules; CS6's capitalizes the punctuation and closes it.
                        word_start = lang.is_some() && !w.chars().any(char::is_alphanumeric);
                    }
                    rest = tail;
                }
                out
            }
        };
        // "İ" lowercases to "i" with a combining dot above (U+0307) by Unicode's default rules
        // (JavaScript's too), keeping the dot: an "i" has one already, and fonts that lack the
        // combining mark draw a box after it. Only Lithuanian keeps it on purpose; Turkish and
        // Azerbaijani give a plain "i" themselves.
        let mapped = if case != TextCase::Upper && run.text.contains('İ') && language != Some("lt") {
            mapped.replace("i\u{307}", "i")
        } else {
            mapped
        };
        new_len += mapped.chars().count();
        run.text = mapped;
    }
    normalize(t);
    range.start + new_len
}

/// Format characters `range`.
pub fn format(t: &mut Text, range: std::ops::Range<usize>, f: &dyn Fn(&mut TextRun)) {
    let start = split_at(t, range.start);
    let end = split_at(t, range.end).max(start);
    for r in t.runs.iter_mut().take(end).skip(start) {
        f(r);
    }
}

/// Format the whole paragraphs that characters `range` (or the caret there, when empty) are in,
/// their breaks included: alignment, indent and the space before and after belong to paragraphs.
pub fn format_paragraphs(t: &mut Text, range: std::ops::Range<usize>, f: &dyn Fn(&mut TextRun)) {
    let chars: Vec<char> = t.runs.iter().flat_map(|r| r.text.chars()).collect();
    let is_break = |c: &char| *c == '\r';
    let first = range.start.min(chars.len());
    let last = range.end.max(first + 1) - 1;
    let start = chars.iter().take(first).rposition(is_break).map_or(0, |i| i + 1);
    let end = chars.iter().skip(last).position(is_break).map_or(chars.len(), |i| last + i + 1);
    if start < end {
        format(t, start..end, f);
    } else if let Some(r) = t.runs.last_mut() {
        // An empty last paragraph has no characters of its own: its line takes the last break's.
        f(r);
    }
}

/// Redraw a text object after a change, and size its block to it.
pub fn refresh(t: &mut Text) {
    for run in &mut t.runs {
        windows_font(run);
    }
    normalize(t);
    // The fill's copy of the color follows the characters', which the Text tool sets. A Web Dither
    // has a source color of its own, the average of its tile, until the fill is another again.
    if let (Some(f), Some(run)) = (&mut t.fill, t.runs.first())
        && f.dither.is_none()
    {
        f.color = run.color;
    }
    t.edited = true;
    t.baked_effects = false;
    // Text on a path keeps its block (the one it had, which Detach centres on the path).
    if t.path.is_some() {
        t.cached = if t.text.is_empty() { None } else { rasterize(t) };
        return;
    }
    // A vertical block of fixed height keeps its height and is as wide as its columns, which
    // wrap at its bottom; right-to-left columns keep its right edge (Fireworks MX, measured
    // 2026-12-06: shortened to 240 px, LFT 60 to 24, RIT 78 kept).
    let columns = matches!(t.orientation, 1 | 3);
    // Fireworks CS's block holds its columns, whatever their size.
    if columns && t.cs_layout && t.anchor.is_none() {
        t.cached = if t.text.is_empty() { None } else { rasterize(t) };
        return;
    }
    let vertical = columns && !t.cs_layout;
    if vertical && t.anchor.is_none() && !t.auto_width {
        if !t.text.is_empty() {
            let f = layout_of(t).frame;
            let w = f64::from(f.right - f.left);
            if t.orientation == 1 {
                t.rect.0 = t.rect.2 - w;
            } else {
                t.rect.2 = t.rect.0 + w;
            }
        }
        t.cached = if t.text.is_empty() { None } else { rasterize(t) };
        return;
    }
    // Point text, and vertical text growing with its text: the block is what it lays out
    // (Fireworks MX).
    if t.anchor.is_some() || vertical {
        let mut f = layout_of(t).frame;
        // Right-to-left columns keep their right edge here too (Fireworks MX, 2026-12-17).
        if vertical && t.orientation == 1 && !t.text.is_empty() {
            let w = f64::from(f.right - f.left);
            t.rect.0 = t.rect.2 - w;
            f = layout_of(t).frame;
        }
        if !t.text.is_empty() {
            t.rect = (
                f64::from(f.left),
                f64::from(f.top),
                f64::from(f.right),
                f64::from(f.bottom),
            );
        }
        t.cached = if t.text.is_empty() { None } else { rasterize(t) };
        return;
    }
    if t.auto_width {
        let mut wide = t.clone();
        wide.rect.2 = wide.rect.0 + 1e6;
        let measured = layout_of(&wide).lines.iter().map(|l| l.width).fold(0.0, f64::max);
        // Fireworks MX's blocks are 2 px wider than their characters, not rounded (measured on its
        // own files: fallback_probe.png's 75 texts, welcomeBevel.png, inTransit.png, UIQ.png).
        t.rect.2 = t.rect.0 + if t.cs_layout { measured.ceil().max(1.0) } else { measured + 2.0 };
    }
    let bottom = f64::from(layout_of(t).frame.bottom);
    t.rect.3 = if bottom > t.rect.1 {
        bottom
    } else {
        t.rect.1 + t.size
    };
    t.cached = if t.text.is_empty() { None } else { rasterize(t) };
}

/// Changing only the colour of text whose font is missing keeps its glyphs: the stored image is
/// recoloured rather than redrawn in a replacement font. Whether it did that.
fn recolor_stored_image(before: &Text, t: &mut Text) -> bool {
    // Everything but the colours (and the drawing itself).
    let plain = |x: &Text| -> Text {
        let mut c = x.clone();
        c.cached = None;
        c.color = Rgba::BLACK;
        c.edited = false;
        for r in &mut c.runs {
            r.color = Rgba::BLACK;
        }
        c
    };
    let Some(color) = t.runs.first().map(|r| r.color) else {
        return false;
    };
    if !fonts_missing(t)
        || t.stroke.is_some()
        || t.fill
            .as_ref()
            .is_some_and(|f| f.gradient.is_some() || f.pattern.is_some() || f.dither.is_some())
        || before.cached.is_none()
        || plain(before) != plain(t)
        || before.rect != t.rect
        || t.runs.iter().any(|r| r.color != color)
    {
        return false;
    }
    if let Some(b) = &mut t.cached {
        for p in b.image.pixels_mut() {
            *p = Rgba { a: p.a, ..color };
        }
    }
    t.color = color;
    t.edited = true;
    true
}

/// A new, empty text object. `auto`: the block grows with the text, else `rect`'s width wraps it.
pub fn new_text(rect: (f64, f64, f64, f64), auto: bool, opts: &ToolOptions) -> Text {
    let mut style = opts.text_style.clone();
    style.text.clear();
    style.color = opts.fill.unwrap_or(style.color);
    Text {
        runs: vec![style.clone()],
        rect,
        auto_kern: opts.text_auto_kern,
        anti_alias: opts.text_anti_alias,
        auto_width: auto,
        cs_layout: false,
        cs_drawing: false,
        matrix: Affine::IDENTITY,
        fill: None,
        stroke: None,
        orientation: 0,
        fill_over_stroke: false,
        anchor: None,
        on_path: false,
        path: None,
        edited: true,
        baked_effects: false,
        text: String::new(),
        font: style.font,
        size: style.size,
        color: style.color,
        bold: style.bold,
        italic: style.italic,
        underline: style.underline,
        cached: None,
    }
}

/// Visit every text object of a document's first frame and of its symbols, groups' and masked
/// objects' members too.
fn visit_texts(d: &DocState, f: &mut dyn FnMut(&Text)) {
    fn visit(e: &Element, f: &mut dyn FnMut(&Text)) {
        match &e.kind {
            ElementKind::Text(t) => f(t),
            ElementKind::Group(c) => c.iter().for_each(|x| visit(x, f)),
            ElementKind::Masked { content, .. } => content.iter().for_each(|x| visit(x, f)),
            _ => {}
        }
    }
    let layers = d
        .doc
        .layers
        .iter()
        .chain(d.doc.symbols.iter().flat_map(|s| s.layers.iter()));
    for l in layers {
        l.elements(0).iter().for_each(|e| visit(e, f));
    }
}

/// The fonts a document's text asks for that aren't installed here.
pub fn missing_fonts(d: &DocState) -> Vec<String> {
    let fonts = FontDb::shared();
    let mut out = Vec::new();
    visit_texts(d, &mut |t| {
        for r in &t.runs {
            let found = fonts
                .resolve(&r.font, r.bold, r.italic)
                .is_some_and(|f| !f.substituted);
            if !found && !out.contains(&r.font) {
                out.push(r.font.clone());
            }
        }
    });
    out.sort();
    out
}

/// Where fonts have to be asked for (the browser): for each character that neither its text's
/// font nor any loaded one has, the families that may have it, best first. Characters with the
/// same families are listed once.
pub fn wanted_lenders(d: &DocState) -> Vec<Vec<&'static str>> {
    let fonts = FontDb::shared();
    let mut out: Vec<Vec<&'static str>> = Vec::new();
    visit_texts(d, &mut |t| {
        for c in lacking(t, &fonts) {
            let lenders = FontDb::lenders(c);
            if !out.contains(&lenders) {
                out.push(lenders);
            }
        }
    });
    out
}

/// The characters of a text that neither its own fonts nor any other loaded one has.
fn lacking(t: &Text, fonts: &FontDb) -> Vec<char> {
    let mut out = Vec::new();
    for r in t.runs.iter().filter(|r| !r.text.is_ascii()) {
        let Some(own) = fonts.resolve(&r.font, r.bold, r.italic) else {
            continue;
        };
        let mut chars: Vec<char> = r
            .text
            .chars()
            .filter(|&c| firecraft_text::font::borrow::is_borrowed(c) && !own.font.has_glyph(c))
            .collect();
        chars.sort_unstable();
        chars.dedup();
        let found = fonts.borrow(&chars, r.bold, r.italic);
        out.extend(chars.into_iter().filter(|c| !found.contains_key(c)));
        // An emoji no loaded emoji font draws asks for one (whose families come first for it),
        // even if a black and white font has its characters.
        for (_, cluster) in firecraft_text::clusters::clusters(&r.text) {
            if firecraft_text::clusters::is_emoji(cluster)
                && fonts.emoji_font(cluster).is_none()
                && let Some(c) = cluster.chars().find(|&c| firecraft_text::clusters::is_emoji_char(c))
                && !out.contains(&c)
            {
                out.push(c);
            }
        }
    }
    out
}

/// The languages whose fonts a browser would have to download to draw the document's text: their
/// characters are in no loaded font, nor may they be in one of the families `offered`, still to be
/// loaded. Only text FireCraft draws itself counts, not text shown by the image Fireworks stored,
/// which needs no font until it is edited.
pub fn needed_cjk(d: &DocState, offered: &[String]) -> Vec<Cjk> {
    let fonts = FontDb::shared();
    let here = |family: &str| fonts.find_family(family, false, false).is_some();
    let mut out = Vec::new();
    visit_texts(d, &mut |t| {
        if !t.edited && t.cached.is_some() {
            return;
        }
        let mut chars = lacking(t, &fonts);
        chars.retain(|&c| {
            !FontDb::lenders(c)
                .iter()
                .any(|f| !here(f) && offered.iter().any(|o| o == f))
        });
        out.extend(cjk_needed(&t.text, &chars, |l| here(l.family())));
    });
    out.sort_unstable();
    out.dedup();
    out
}

impl DocState {
    /// The text object at `r`.
    pub fn text_at(&self, r: ElementRef) -> Option<&Text> {
        match self.element(r).map(|e| &e.kind) {
            Some(ElementKind::Text(t)) => Some(t),
            _ => None,
        }
    }

    /// The text object at `r`, if the Text tool can edit it.
    pub fn editable_text_at(&self, r: ElementRef) -> Option<&Text> {
        self.text_at(r).filter(|t| !t.on_path)
    }

    /// Start a new text object, selected, as one History step ending with
    /// [`finish_text`](Self::finish_text).
    pub fn start_new_text(&mut self, mut t: Text) -> ElementRef {
        self.begin_live_edit("Text");
        // The Text tool's style may come from a document with the other Text setting.
        if self.doc.mx_text {
            as_fireworks_mx_styles(&mut t);
        } else {
            as_fireworks_cs_styles(&mut t);
        }
        t.cs_drawing = !self.doc.mx_text;
        let layer = self.writable_layer();
        let new = self.push_new(layer, vec![Element::new(ElementKind::Text(t))]).pop();
        let r = new.unwrap_or(ElementRef::new(layer, 0));
        self.selection = vec![r];
        self.pixels = None;
        self.mark_changed();
        r
    }

    /// Change a text object during editing and redraw it.
    pub fn change_text(&mut self, r: ElementRef, f: impl FnOnce(&mut Text)) {
        let cs = !self.doc.mx_text;
        if let Some(Element {
            kind: ElementKind::Text(t),
            ..
        }) = self.element_mut(r)
        {
            let before = t.clone();
            f(t);
            t.cs_drawing = cs;
            if !recolor_stored_image(&before, t) {
                refresh(t);
            }
        }
        self.mark_changed();
    }

    /// Call `f` on every text object in the document and its symbols; `true`: FireCraft drew it
    /// (edited here, or saved by FireCraft), so it isn't a picture of Fireworks' to be kept.
    fn for_each_text(&mut self, f: &mut dyn FnMut(&mut Text, bool)) {
        fn visit(e: &mut Element, f: &mut dyn FnMut(&mut Text, bool)) {
            let ours = e.raw.as_ref().is_none_or(|n| n.child("FML").is_some());
            match &mut e.kind {
                ElementKind::Text(t) => {
                    let ours = ours || t.edited;
                    f(t, ours);
                }
                ElementKind::Group(c) => c.iter_mut().for_each(|x| visit(x, f)),
                ElementKind::Masked { content, .. } => content.iter_mut().for_each(|x| visit(x, f)),
                _ => {}
            }
        }
        let frames = self.doc.frames.len().max(1);
        for layer in &mut self.doc.layers {
            for frame in 0..frames {
                if let Some(list) = layer.elements_mut(frame) {
                    list.iter_mut().for_each(|e| visit(e, f));
                }
            }
        }
        for symbol in std::sync::Arc::make_mut(&mut self.doc.symbols) {
            let frames = symbol.frames.max(1);
            for layer in &mut symbol.layers {
                for frame in 0..frames {
                    if let Some(list) = layer.elements_mut(frame) {
                        list.iter_mut().for_each(|e| visit(e, f));
                    }
                }
            }
        }
    }

    /// The document's Text setting changed: bold and italic become what the new one means by them.
    /// Set to Fireworks MX, texts with them made up on top of their face take the family's own
    /// faces instead. Texts FireCraft drew are drawn again by the new one's rules where those differ.
    pub(crate) fn match_text_setting(&mut self) {
        let mx = self.doc.mx_text;
        self.for_each_text(&mut |t, ours| {
            let restyled = if mx { as_fireworks_mx_styles(t) } else { t.edited && as_fireworks_cs_styles(t) };
            let changes = t.cs_drawing == mx && !t.cs_layout && !t.text.is_empty() && drawn_by_setting(t);
            t.cs_drawing = !mx;
            if restyled || (changes && ours && (t.edited || !fonts_missing(t))) {
                refresh(t);
            }
        });
    }

    /// Use other fonts in place of missing ones throughout the document: (missing, replacement).
    pub fn replace_fonts(&mut self, map: &[(String, String)]) {
        self.for_each_text(&mut |t, _| {
            let mut changed = false;
            for run in &mut t.runs {
                if let Some((_, to)) = map.iter().find(|(from, _)| *from == run.font) {
                    run.font.clone_from(to);
                    changed = true;
                }
            }
            if changed {
                refresh(t);
            }
        });
        self.mark_changed();
    }

    /// Draw the texts a file has no stored image for (Fireworks shows a text's stored image, and
    /// FireCraft draws only that): laid out where the file puts them, in a replacement font where
    /// theirs is missing. Not an edit; the document doesn't count as changed.
    pub(crate) fn draw_unstored_text(&mut self) {
        self.for_each_text(&mut |t, _| {
            if t.cached.is_none() && !t.text.is_empty() {
                t.cached = rasterize(t);
            }
        });
    }

    /// Draw edited text again because more fonts have arrived. Text that hasn't been edited keeps
    /// its stored image, and the document doesn't count as changed.
    pub fn redraw_edited_text(&mut self) {
        let mut any = false;
        self.for_each_text(&mut |t, _| {
            if t.edited && !t.text.is_empty() {
                refresh(t);
                any = true;
            }
        });
        if any {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// End editing a text object: empty text goes away; `changed`: keep one History step.
    pub fn finish_text(&mut self, r: ElementRef, is_new: bool, changed: bool) {
        let empty = self.text_at(r).is_none_or(|t| t.text.is_empty());
        if is_new && empty {
            self.cancel_live_edit();
            self.selection.clear();
            self.mark_changed();
            return;
        }
        if empty {
            // Text emptied by editing is deleted, as one step from how it was.
            self.cancel_live_edit();
            self.selection = vec![r];
            self.delete();
            self.selection.clear();
            return;
        }
        if changed || is_new {
            self.commit_live_edit();
        } else {
            self.discard_live_edit();
        }
    }

    /// Change the selected text objects' own settings, one History step.
    /// Commands > Text: change the case of the selected text objects, whole, and of the text
    /// inside selected groups (Fireworks CS6's commands skip groups; FireCraft goes into them,
    /// where labels often are), as one History step `label`.
    pub fn change_case_of_selection(&mut self, label: &str, case: TextCase, language: Option<&str>) {
        fn texts(d: &DocState, r: ElementRef, out: &mut Vec<ElementRef>) {
            match d.element(r).map(|e| &e.kind) {
                Some(ElementKind::Text(_)) if d.editable_text_at(r).is_some() => out.push(r),
                Some(ElementKind::Group(children)) => {
                    for i in 0..children.len() {
                        if let Some(c) = r.child(i) {
                            texts(d, c, out);
                        }
                    }
                }
                _ => {}
            }
        }
        let mut refs = Vec::new();
        for r in self.paint_refs() {
            texts(self, r, &mut refs);
        }
        if refs.is_empty() {
            return;
        }
        self.edit(label, |s| {
            for r in refs {
                s.change_text(r, |t| {
                    let n = char_count(t);
                    change_case(t, 0..n, case, language);
                });
            }
        });
    }

    pub fn change_selected_text_objects(&mut self, label: &str, f: &dyn Fn(&mut Text)) {
        let refs = self.paint_refs();
        self.edit(label, |s| {
            for r in refs {
                if s.editable_text_at(r).is_some() {
                    s.change_text(r, f);
                }
            }
        });
    }

    /// Format the selected text objects, whole (`live`: part of a drag already begun).
    pub fn format_selected_text(&mut self, label: &str, live: bool, f: &dyn Fn(&mut TextRun)) {
        let refs: Vec<ElementRef> = self
            .selection
            .iter()
            .copied()
            .filter(|r| self.editable_text_at(*r).is_some())
            .collect();
        let apply = |s: &mut DocState| {
            for r in &refs {
                s.change_text(*r, |t| {
                    let n = char_count(t);
                    format(t, 0..n, f);
                    if n == 0 {
                        t.runs.iter_mut().for_each(f);
                    }
                });
            }
        };
        if live {
            apply(self);
        } else {
            self.edit(label, apply);
        }
    }
}

impl DocState {
    /// Text > Attach to Path's text object (one not on a path yet) and path: exactly those two
    /// selected, side by side in a layer.
    fn attach_pair(&self) -> Option<(ElementRef, ElementRef)> {
        let top = |r: &ElementRef| r.sub == Default::default();
        let text = self
            .selection
            .iter()
            .copied()
            .find(|r| top(r) && self.editable_text_at(*r).is_some_and(|t| t.path.is_none()))?;
        let path = self.selection.iter().copied().find(|r| {
            top(r)
                && matches!(self.element(*r).map(|e| &e.kind),
                    Some(ElementKind::Path(p)) if p.contours.iter().any(|c| c.points.len() > 1))
        })?;
        (self.selection.len() == 2 && text.layer == path.layer).then_some((text, path))
    }

    /// Whether Text > Attach to Path has a text object and a path to join.
    pub fn can_attach_text(&self) -> bool {
        self.attach_pair().is_some()
    }

    /// Text > Attach to Path: the text runs along the path, which becomes part of it (Fireworks
    /// MX: one object, keeping the text's block and the path for Detach).
    pub fn attach_text_to_path(&mut self) {
        let Some((t, p)) = self.attach_pair() else { return };
        self.edit("Attach to Path", |s| {
            let Some(path) = s.take(&[p]).pop() else { return };
            let t = if p.index < t.index {
                ElementRef::new(t.layer, t.index - 1)
            } else {
                t
            };
            if let Some(Element {
                kind: ElementKind::Text(text),
                ..
            }) = s.element_mut(t)
            {
                text.path = Some(firecraft_doc::TextPath {
                    mode: 0,
                    offset: 0.0,
                    path: Box::new(path),
                });
                refresh(text);
            }
            s.selection = vec![t];
        });
    }

    /// The selected text on a path, top-level.
    fn texts_on_paths(&self) -> Vec<ElementRef> {
        self.selection
            .iter()
            .copied()
            .filter(|r| r.sub == Default::default() && self.text_at(*r).is_some_and(|t| t.path.is_some()))
            .collect()
    }

    /// Whether the selection has text on a path (Detach, Orientation, Reverse Direction).
    pub fn has_text_on_path(&self) -> bool {
        !self.texts_on_paths().is_empty()
    }

    /// The first selected text on a path: its mode and offset.
    pub fn text_path_settings(&self) -> Option<(u8, f64)> {
        self.selection
            .iter()
            .find_map(|r| self.text_at(*r)?.path.as_ref().map(|tp| (tp.mode, tp.offset)))
    }

    /// Text > Detach from Path: the path comes back below the text, whose block is centred on it
    /// (Fireworks MX).
    pub fn detach_text_from_path(&mut self) {
        let mut refs = self.texts_on_paths();
        if refs.is_empty() {
            return;
        }
        refs.sort();
        self.edit("Detach from Path", |s| {
            let f = s.frame();
            let mut selection = Vec::new();
            // From the top down, so earlier indices stay put.
            for r in refs.iter().rev() {
                let Some(Element {
                    kind: ElementKind::Text(text),
                    ..
                }) = s.element_mut(*r)
                else {
                    continue;
                };
                let Some(tp) = text.path.take() else { continue };
                if let Some((x, y, w, h)) = tp.path.bounds() {
                    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
                    let (bw, bh) = (text.rect.2 - text.rect.0, text.rect.3 - text.rect.1);
                    text.rect = (cx - bw / 2.0, cy - bh / 2.0, cx + bw / 2.0, cy + bh / 2.0);
                }
                refresh(text);
                if let Some(cell) = s.doc.layers.get_mut(r.layer).and_then(|l| l.elements_mut(f)) {
                    cell.insert(r.index, *tp.path);
                }
                selection.push(ElementRef::new(r.layer, r.index + 1));
            }
            s.selection = selection;
        });
    }

    /// Change the selected text on paths (`live`: part of a live edit already begun).
    pub fn edit_text_path(&mut self, label: &str, live: bool, f: impl Fn(&mut firecraft_doc::TextPath)) {
        let refs = self.texts_on_paths();
        let apply = |s: &mut DocState| {
            for r in &refs {
                if let Some(Element {
                    kind: ElementKind::Text(text),
                    ..
                }) = s.element_mut(*r)
                    && let Some(tp) = &mut text.path
                {
                    f(tp);
                    refresh(text);
                }
            }
        };
        if live {
            apply(self);
            self.touch();
        } else {
            self.edit(label, apply);
        }
    }

    /// Text > Reverse Direction: the text runs the other way along its path.
    pub fn reverse_text_path(&mut self) {
        self.edit_text_path("Reverse Direction", false, |tp| {
            if let ElementKind::Path(p) = &mut tp.path.kind {
                for c in &mut p.contours {
                    c.points.reverse();
                    for q in &mut c.points {
                        std::mem::swap(&mut q.pred, &mut q.succ);
                    }
                }
                p.rect = None;
                p.pcl = None;
            }
        });
    }

    /// The first selected text object's orientation (`ORIi`).
    pub fn selected_text_orientation(&self) -> Option<u8> {
        self.selection
            .iter()
            .find_map(|r| self.editable_text_at(*r).map(|t| t.orientation))
    }

    /// Set the selected text objects' orientation (0 horizontal, 1 vertical right to left, 2
    /// horizontal right to left, 3 vertical left to right). Text turned horizontal again grows
    /// with its text, so it doesn't wrap at the column's width; text turned vertical grows too,
    /// so its columns don't wrap at the line's height.
    pub fn set_text_orientation(&mut self, orientation: u8) {
        self.change_selected_text_objects("Text Orientation", &move |t| {
            let was_vertical = matches!(t.orientation, 1 | 3);
            t.orientation = orientation.min(3);
            if was_vertical != matches!(t.orientation, 1 | 3) {
                t.auto_width = true;
            }
            // Columns right to left grow from their right edge: turned, the block keeps its left.
            if t.orientation == 1 && t.auto_width && !t.cs_layout {
                let f = layout_of(t).frame;
                t.rect.2 = t.rect.0 + f64::from(f.right - f.left);
            }
        });
    }

    /// Whether Text > Convert to Paths has something to do.
    pub fn can_convert_text(&self) -> bool {
        self.selection.iter().any(|r| self.editable_text_at(*r).is_some())
    }

    /// Text > Convert to Paths: each selected text object becomes a group of paths, one per
    /// character, keeping the object's effects, opacity and blending (Fireworks MX).
    pub fn convert_text_to_paths(&mut self) {
        let refs: Vec<ElementRef> = self
            .selection
            .iter()
            .copied()
            .filter(|r| self.editable_text_at(*r).is_some())
            .collect();
        if refs.is_empty() {
            return;
        }
        self.edit("Convert to Paths", |s| {
            for r in refs {
                let Some(e) = s.element_mut(r) else { continue };
                let ElementKind::Text(t) = &e.kind else { continue };
                e.kind = ElementKind::Group(converted(t));
                e.raw = None;
                e.name = None;
            }
        });
    }
}

/// A text block's resize handles (Fireworks MX; docs/behavior/text.md#resizing-a-text-block):
/// six of them, its corners and the middle of the two sides its lines run between (left and
/// right for horizontal text, top and bottom for vertical).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextHandle {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Left,
    Right,
    Top,
    Bottom,
}

impl TextHandle {
    /// Where it sits on `bx` (left, top, right, bottom).
    pub fn on(self, bx: (f64, f64, f64, f64)) -> (f64, f64) {
        let (l, t, r, b) = bx;
        let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
        match self {
            TextHandle::TopLeft => (l, t),
            TextHandle::TopRight => (r, t),
            TextHandle::BottomLeft => (l, b),
            TextHandle::BottomRight => (r, b),
            TextHandle::Left => (l, cy),
            TextHandle::Right => (r, cy),
            TextHandle::Top => (cx, t),
            TextHandle::Bottom => (cx, b),
        }
    }
}

/// Whether `t` runs in columns (vertical text, laid out the Fireworks MX way).
fn is_vertical(t: &Text) -> bool {
    !t.cs_layout && matches!(t.orientation, 1 | 3)
}

/// The six handles of `t`.
pub fn text_handles(t: &Text) -> [TextHandle; 6] {
    use TextHandle::*;
    if is_vertical(t) {
        [TopLeft, Top, TopRight, BottomLeft, Bottom, BottomRight]
    } else {
        [TopLeft, Left, BottomLeft, TopRight, Right, BottomRight]
    }
}

/// The narrowest a block gets when one side is dragged past the other (Fireworks MX: 5 px).
pub const MIN_TEXT_WIDTH: f64 = 5.0;

/// How far outside the text block its selection box and handles sit (Fireworks MX: 4 px; also
/// the X, Y, W and H it reports for text).
pub const TEXT_BOX_MARGIN: f64 = 4.0;

/// The box a text block's handles sit on: the block grown by [`TEXT_BOX_MARGIN`], in the block's
/// own space ([`from_block`] takes it to the canvas, scaled or rotated with the text).
pub fn text_handle_box(t: &Text) -> (f64, f64, f64, f64) {
    let m = TEXT_BOX_MARGIN;
    (t.rect.0 - m, t.rect.1 - m, t.rect.2 + m, t.rect.3 + m)
}

/// Whether a text object's block can be resized with the handles: text laid out in its block
/// (horizontal, or vertical the Fireworks MX way), scaled, rotated or skewed too, not on a path,
/// not Fireworks CS point text.
pub fn text_resizable(t: &Text) -> bool {
    t.path.is_none()
        && !t.on_path
        && t.anchor.is_none()
        && (matches!(t.orientation, 0 | 2) || is_vertical(t))
        && t.matrix.invert().is_some()
}

/// `t` with handle `h` dragged by (`dx`, `dy`) pixels of its block's own space ([`to_block`]: the
/// canvas's, unless the text is scaled or rotated; Fireworks MX, measured 2026-12-06 and -17). Horizontal text: a left handle moves the left edge, a right one the right edge;
/// a top corner also moves the block up or down (its height still follows its text), a bottom
/// corner's up and down is ignored. Vertical text the same turned round: the top and bottom
/// edges move, the columns wrap at the bottom, and the corners on the side the columns start
/// from (right for right-to-left columns, left for left-to-right) also move the block across.
/// The dragged edge stops [`MIN_TEXT_WIDTH`] from the other. The block keeps its size from then
/// on (it no longer grows with its text). [`refresh`] lays it out again.
pub fn resized(t: &Text, h: TextHandle, dx: f64, dy: f64) -> Text {
    use TextHandle::*;
    let mut out = t.clone();
    let (mut l, mut top, mut r, mut b) = t.rect;
    if is_vertical(t) {
        match h {
            TopLeft | Top | TopRight => top = (top + dy).min(b - MIN_TEXT_WIDTH),
            _ => b = (b + dy).max(top + MIN_TEXT_WIDTH),
        }
        let start_side = if t.orientation == 1 {
            matches!(h, TopRight | BottomRight)
        } else {
            matches!(h, TopLeft | BottomLeft)
        };
        if start_side {
            (l, r) = (l + dx, r + dx);
        }
    } else {
        match h {
            TopLeft | Left | BottomLeft => l = (l + dx).min(r - MIN_TEXT_WIDTH),
            _ => r = (r + dx).max(l + MIN_TEXT_WIDTH),
        }
        if matches!(h, TopLeft | TopRight) {
            (top, b) = (top + dy, b + dy);
        }
    }
    out.rect = (l, top, r, b);
    out.auto_width = false;
    out
}

/// A box (x, y, w, h) in a text block's own space.
type BlockBox = (f64, f64, f64, f64);

/// How far outside a text's lines the transform tools' box runs (Fireworks MX: 5 px, with text
/// the same scaled; measured 2026-12-17).
const TRANSFORM_MARGIN: f64 = 5.0;

/// The transform tools' box around a text (x, y, w, h), in the block's own space: its lines, as far
/// as they run, [`TRANSFORM_MARGIN`] around them and room for its stroke. `None` for text that isn't
/// laid out in a block (on a path, empty).
fn transform_box(t: &Text) -> Option<BlockBox> {
    if t.path.is_some() || t.on_path || t.text.trim().is_empty() {
        return None;
    }
    let (mut l, mut top, mut r, mut b) = t.rect;
    // (A stored picture in a font that's missing here doesn't have the lines where a replacement
    // font puts them.)
    if t.edited || !fonts_missing(t) {
        let lay = layout_of(t);
        if !matches!(t.orientation, 1 | 3) {
            l = lay.lines.iter().map(|x| x.start).fold(f64::INFINITY, f64::min);
            r = lay.lines.iter().map(|x| x.start + x.width).fold(f64::NEG_INFINITY, f64::max);
        }
        (top, b) = (f64::from(lay.frame.top), f64::from(lay.frame.bottom));
    }
    let (w, h) = (r - l, b - top);
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return None;
    }
    // The stroke isn't scaled with the text: what it takes on the canvas, in the block's pixels.
    let stroke = t.stroke.as_ref().map_or(0.0, |s| {
        let c = ((l + r) / 2.0, (top + b) / 2.0);
        let at = |x: f64, y: f64| t.matrix.apply(x, y);
        let (o, x, y) = (at(c.0, c.1), at(c.0 + 1.0, c.1), at(c.0, c.1 + 1.0));
        let area = ((x.0 - o.0) * (y.1 - o.1) - (x.1 - o.1) * (y.0 - o.0)).abs();
        firecraft_doc::stroke_fw::margin(s) / area.sqrt().max(1e-6)
    });
    let m = TRANSFORM_MARGIN + stroke;
    Some((l - m, top - m, w + 2.0 * m, h + 2.0 * m))
}

impl DocState {
    /// Text `r`'s box for the transform tools, turned, slanted and scaled as the text is
    /// (Fireworks MX): its corners on the canvas (top-left, top-right, bottom-right,
    /// bottom-left), and the box in the text's own space.
    pub fn text_quad(&self, r: ElementRef) -> Option<([(f64, f64); 4], BlockBox)> {
        let t = self.text_at(r)?;
        t.matrix.invert()?;
        let (x, y, w, h) = transform_box(t)?;
        let q = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|(px, py)| from_block(t, px, py));
        Some((q, (x, y, w, h)))
    }

    /// The box the Property inspector's X, Y, W and H describe for object `r`. Text: its block
    /// grown by [`TEXT_BOX_MARGIN`] (Fireworks MX: 36, 36, 155 x 32 for a block from 40,40 to
    /// 187,64), through its transform when scaled or rotated; text on a path and other objects:
    /// their bounds.
    pub fn inspector_bounds(&self, r: ElementRef) -> Option<(f64, f64, f64, f64)> {
        match self.text_at(r) {
            Some(t) if t.path.is_none() && !t.on_path => {
                let (l, top, rr, b) = text_handle_box(t);
                Some(t.matrix.map_rect(l, top, rr - l, b - top))
            }
            _ => self.element(r)?.bounds(),
        }
    }

    /// The box around all the selected objects' [`inspector_bounds`](Self::inspector_bounds).
    pub fn selection_inspector_bounds(&self) -> Option<(f64, f64, f64, f64)> {
        crate::union(self.selection.iter().filter_map(|r| self.inspector_bounds(*r)))
    }

    /// What the Property inspector's X, Y, W and H show: the pixels the selected objects cover
    /// ([`covered_pixels`](crate::covered_pixels)), symbols where they are drawn (as Fireworks MX:
    /// a robot at 88.15, 48.7 is drawn, and shown, at 88, 49).
    pub fn selection_shown_box(&self) -> Option<(f64, f64, f64, f64)> {
        let shown = |r: &ElementRef| self.drawn_box(self.element(*r)?).or_else(|| self.inspector_bounds(*r));
        crate::union(self.selection.iter().filter_map(shown)).map(crate::covered_pixels)
    }

    /// The text object at `r` if its block can be resized with the handles.
    pub fn resizable_text_at(&self, r: ElementRef) -> Option<&Text> {
        self.editable_text_at(r).filter(|t| text_resizable(t))
    }

    /// Switch text `r` between growing with its text and keeping its width (Fireworks MX: a
    /// double-click on the top-right handle while editing). Growing again sizes the block to its
    /// longest line. Part of the edit in progress, or its own "Text Change" step.
    pub fn toggle_text_auto_width(&mut self, r: ElementRef) {
        let Some(auto) = self.resizable_text_at(r).map(|t| t.auto_width) else {
            return;
        };
        let own_step = self.live_edit.is_none();
        if own_step {
            self.begin_live_edit("Text Change");
        }
        self.change_text(r, |t| t.auto_width = !auto);
        if own_step {
            self.commit_live_edit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transformed_text_is_filled_as_paths_and_a_hard_edge_stays_hard() {
        let mut t = new_text((20.0, 20.0, 21.0, 40.0), true, &ToolOptions::default());
        insert(&mut t, 0, "Hamogi", None);
        let drawn = |t: &Text| rasterize(t).expect("a picture").image;
        let crisp = Text { anti_alias: 1, ..t.clone() };
        assert!(drawn(&t) != drawn(&crisp), "as typed, the anti-alias mode counts");
        let k = Affine { a: 1.5, d: 1.5, ..Affine::IDENTITY };
        let big = |t: &Text| drawn(&Text { matrix: k, ..t.clone() });
        assert!(big(&t) == big(&crisp), "transformed, it doesn't");
        assert!(big(&t).pixels().iter().any(|p| p.a > 0 && p.a < 255));
        t.fill = Some(Fill { anti_alias: false, ..solid_fill(Rgba::BLACK) });
        for image in [drawn(&t), big(&t)] {
            assert!(image.pixels().iter().all(|p| p.a == 0 || p.a == 255));
            assert!(image.pixels().iter().any(|p| p.a == 255));
        }
    }

    #[test]
    fn a_fireworks_mx_underline_goes_by_the_texts_size() {
        // Size, top below the baseline, thickness: measured in Fireworks MX on Windows.
        for (size, depth, thick) in [(9.0, 1, 1), (12.0, 2, 1), (20.0, 3, 1), (26.0, 4, 2), (30.0, 4, 2), (40.0, 6, 3)] {
            let mut t = new_text((20.0, 20.0, 21.0, 40.0), true, &ToolOptions::default());
            t.cs_layout = false;
            insert(&mut t, 0, "Hamogi", None);
            format(&mut t, 0..6, &|r| {
                r.size = size;
                r.underline = true;
            });
            let l = layout_of(&t);
            let quad = l.decorations.first().expect("an underline").quad;
            let base = l.glyphs.first().expect("a letter").y.round();
            assert_eq!((quad[0][1] - base, quad[2][1] - quad[0][1]), (f64::from(depth), f64::from(thick)), "{size}");
        }
    }

    #[test]
    fn strong_text_is_smooth_text_drawn_twice() {
        let mut t = new_text((20.0, 20.0, 21.0, 40.0), true, &ToolOptions::default());
        insert(&mut t, 0, "Hamogi", None);
        let strong = Text { anti_alias: 2, ..t.clone() };
        let ink = |t: &Text| -> u64 {
            let b = rasterize(t).expect("a picture");
            b.image.pixels().iter().map(|p| u64::from(p.a)).sum()
        };
        assert!(ink(&strong) > ink(&t) && ink(&strong) < 2 * ink(&t));
    }

    #[test]
    fn transformed_fireworks_cs_text_keeps_its_hinting_and_anti_aliasing() {
        let mut t = new_text((20.0, 20.0, 21.0, 40.0), true, &ToolOptions::default());
        t.cs_layout = true;
        insert(&mut t, 0, "Hamogi", None);
        refresh(&mut t);
        let drawn = |t: &Text| rasterize(t).expect("a picture").image;
        let tones = |t: &Text| {
            let mut v: Vec<u8> = drawn(t).pixels().iter().map(|p| p.a).filter(|a| *a > 0).collect();
            v.sort_unstable();
            v
        };
        let with = |a: f64, b: f64, c: f64, d: f64| Text {
            matrix: Affine { a, b, c, d, ..Affine::IDENTITY },
            ..t.clone()
        };
        // Turned by quarters, each pixel only moves.
        assert_eq!(tones(&with(-1.0, 0.0, 0.0, -1.0)), tones(&t));
        assert_eq!(tones(&with(0.0, 1.0, -1.0, 0.0)), tones(&t));
        // Unlike Fireworks MX's, transformed text keeps its anti-alias mode.
        let big = with(1.5, 0.0, 0.0, 1.5);
        let strong = Text { anti_alias: 2, ..big.clone() };
        assert!(drawn(&big) != drawn(&strong));
    }

    /// Modern documents' own text is drawn as Fireworks CS6 draws it, Legacy ones' as Fireworks MX does;
    /// its layout stays Fireworks MX's in both (the user's decisions, 2026-12-14 and 2026-12-24).
    #[test]
    fn the_text_setting_picks_whose_rules_draw_a_text() {
        let mut d = DocState::new(firecraft_doc::Document::new(500, 400, 72.0, None));
        let r = d.start_new_text(new_text((20.0, 60.0, 21.0, 80.0), true, &ToolOptions::default()));
        d.change_text(r, |t| {
            insert(t, 0, "Hamogi", None);
            t.matrix = Affine { a: 1.5, d: 1.5, ..Affine::IDENTITY };
        });
        d.commit_live_edit();
        let drawn = |d: &DocState| d.text_at(r).and_then(|t| t.cached.clone()).expect("a picture").image;
        let with_mode = |d: &mut DocState, mode: u8| {
            d.change_text(r, |t| t.anti_alias = mode);
            drawn(d)
        };
        let (smooth, strong) = (with_mode(&mut d, 0), with_mode(&mut d, 2));
        assert!(smooth != strong, "Modern: transformed text keeps its anti-alias mode");
        let at = |d: &DocState| d.text_at(r).map(|t| layout_of(t).glyphs.iter().map(|g| (g.x, g.y)).collect::<Vec<_>>());
        let places = at(&d);
        d.set_mx_text(true);
        let legacy = drawn(&d);
        assert!(legacy != strong, "switched to Legacy, it's drawn again");
        assert!(legacy == with_mode(&mut d, 0), "where the mode makes no difference");
        assert_eq!(at(&d), places, "in the same places");
        d.change_text(r, |t| t.anti_alias = 2);
        d.set_mx_text(false);
        assert!(drawn(&d) == strong, "and back");
        // A text pasted from a Legacy document follows this one's setting.
        let mut e = d.element(r).cloned().expect("the text");
        set_cs_drawing(&mut e, false);
        d.paste(&crate::Clipboard { elements: vec![e], ..Default::default() });
        assert!(d.selection.iter().all(|r| d.text_at(*r).is_some_and(|t| t.cs_drawing)));
    }

    #[test]
    fn text_attaches_to_a_path_and_detaches_centred_on_it() {
        use firecraft_doc::{BezierPoint, Contour, Path};
        let mut d = DocState::new(firecraft_doc::Document::new(500, 400, 72.0, None));
        let line = Path {
            contours: vec![Contour {
                closed: false,
                points: vec![
                    BezierPoint::corner(100.0, 300.0),
                    BezierPoint::corner(400.0, 100.0),
                ],
            }],
            fill: None,
            stroke: None,
            rect: None,
            pcl: None,
            texture_origin: None,
        };
        if let Some(cell) = d.doc.layers[0].elements_mut(0) {
            cell.push(Element::new(ElementKind::Path(line)));
        }
        let r = d.start_new_text(new_text((20.0, 20.0, 21.0, 40.0), true, &ToolOptions::default()));
        d.change_text(r, |t| insert(t, 0, "Along", None));
        d.commit_live_edit();
        let block = d.text_at(r).map(|t| t.rect).expect("text");
        d.selection = vec![ElementRef::new(0, 0), r];
        assert!(d.can_attach_text());
        d.attach_text_to_path();
        assert_eq!(
            d.doc.layers[0].elements(0).len(),
            1,
            "the path is part of the text"
        );
        let t = ElementRef::new(0, 0);
        assert_eq!(d.text_at(t).map(|x| x.rect), Some(block), "the block is kept");
        let ink = d
            .text_at(t)
            .and_then(|x| x.cached.as_ref())
            .map(|b| (b.x, b.y))
            .expect("drawn");
        assert!(
            ink.0 > 90 && ink.1 > 90,
            "along the path, not in the block: {ink:?}"
        );
        assert!(d.text_at(t).is_some_and(|x| x.path.is_some()) && d.editable_text_at(t).is_some());
        d.selection = vec![t];
        d.reverse_text_path();
        d.detach_text_from_path();
        let els = d.doc.layers[0].elements(0);
        assert_eq!(els.len(), 2);
        assert!(
            matches!(els[0].kind, ElementKind::Path(_)),
            "the path comes back below"
        );
        let ElementKind::Text(t) = &els[1].kind else {
            panic!("text")
        };
        let (w, h) = (block.2 - block.0, block.3 - block.1);
        assert_eq!(
            t.rect,
            (250.0 - w / 2.0, 200.0 - h / 2.0, 250.0 + w / 2.0, 200.0 + h / 2.0)
        );
    }

    /// The Tools panel's Fill and Stroke boxes show and change selected text (gym3's main text).
    #[test]
    fn the_tools_colour_boxes_show_and_change_selected_text() {
        let mut d = DocState::new(firecraft_doc::Document::new(300, 200, 72.0, None));
        let r = d.start_new_text(new_text((20.0, 20.0, 21.0, 40.0), true, &ToolOptions::default()));
        d.change_text(r, |t| insert(t, 0, "Hi", None));
        d.commit_live_edit();
        d.selection = vec![r];
        let own = d.text_at(r).and_then(|t| t.runs.first()).map(|run| run.color);
        let (fill, stroke) = d.selected_attributes().expect("text counts");
        assert_eq!(
            fill.map(|f| (f.category, Some(f.color))),
            Some(("fc_Solid".into(), own))
        );
        assert!(stroke.is_none());
        let red = Rgba::new(255, 0, 0, 255);
        d.set_colors("Swap Colors", Some(Rgba::WHITE), Some(red));
        let t = d.text_at(r).expect("text");
        assert!(t.runs.iter().all(|run| run.color == red));
        assert_eq!(t.stroke.as_ref().map(|s| s.color), Some(Rgba::WHITE));
        // Text always has a fill: No Fill leaves it.
        d.set_fill_color(None);
        assert!(
            d.text_at(r)
                .is_some_and(|t| t.runs.iter().all(|run| run.color == red))
        );
        assert_eq!(
            d.selected_attributes().and_then(|(f, _)| f).map(|f| f.color),
            Some(red)
        );
    }

    #[test]
    fn a_stroke_on_text_draws_around_the_characters_and_converts_with_them() {
        let mut d = DocState::new(firecraft_doc::Document::new(300, 200, 72.0, None));
        let r = d.start_new_text(new_text((20.0, 20.0, 21.0, 40.0), true, &ToolOptions::default()));
        d.change_text(r, |t| insert(t, 0, "Hi", None));
        d.commit_live_edit();
        let plain = d.element(r).and_then(Element::bounds).expect("drawn");
        d.selection = vec![r];
        d.set_stroke_color(Some(Rgba::new(0, 0, 200, 255)));
        d.edit_stroke("Stroke Size", false, |s| {
            s.diameter = 6.0;
            s.placement = 2;
        });
        let stroked = d.element(r).and_then(Element::bounds).expect("drawn");
        assert!(d.text_at(r).is_some_and(|t| t.stroke.is_some()));
        assert!(
            stroked.2 > plain.2 + 4.0 && stroked.3 > plain.3 + 4.0,
            "{plain:?} -> {stroked:?}"
        );
        d.convert_text_to_paths();
        let Some(ElementKind::Group(children)) = d.element(r).map(|e| &e.kind) else {
            panic!("a group")
        };
        assert!(
            children
                .iter()
                .all(|c| matches!(&c.kind, ElementKind::Path(p) if p.stroke.is_some()))
        );
    }

    #[test]
    fn vertical_text_stacks_upright_columns_and_turns_back() {
        let mut d = DocState::new(firecraft_doc::Document::new(400, 400, 72.0, None));
        let r = d.start_new_text(new_text((20.0, 20.0, 21.0, 44.0), true, &ToolOptions::default()));
        d.change_text(r, |t| insert(t, 0, "Abc\rDe", None));
        d.change_text(r, |t| t.runs.iter_mut().for_each(|run| run.size = 24.0));
        d.commit_live_edit();
        d.selection = vec![r];
        d.set_text_orientation(3);
        let t = d.text_at(r).expect("text");
        // Two columns one em wide, three rows one em tall.
        assert_eq!((t.rect.2 - t.rect.0, t.rect.3 - t.rect.1), (48.0, 72.0));
        let lay = layout_of(t);
        let a = &lay.glyphs[0];
        let b = &lay.glyphs[1];
        assert_eq!(
            (a.y, b.y - a.y),
            (39.0, 24.0),
            "baselines a whole em apart from top + 0.8 em"
        );
        assert!(
            lay.glyphs.iter().any(|g| g.ch == 'D' && g.x >= 44.0),
            "the second line is the right column"
        );
        d.set_text_orientation(1);
        let lay = layout_of(d.text_at(r).expect("text"));
        assert!(
            lay.glyphs.iter().any(|g| g.ch == 'A' && g.x >= 44.0),
            "right to left: the first line on the right"
        );
        d.set_text_orientation(0);
        assert!(
            d.text_at(r)
                .is_some_and(|t| t.auto_width && t.rect.2 - t.rect.0 > 40.0)
        );
    }

    /// B and I: in Modern mode made up on top of the face, as in Fireworks CS6 (the user's report,
    /// 2026-12-17: B turned Arial Regular into Arial Bold and went off again), in Legacy mode the
    /// family's own faces, as in Fireworks MX. (Needs a family with a bold installed.)
    #[test]
    fn bold_and_italic_follow_the_text_setting() {
        let family = ["DejaVu Sans", "Arial", "Ubuntu"]
            .into_iter()
            .find(|f| family_styles(f).iter().any(|s| s == "Bold"));
        let Some(family) = family else { return };
        let mut d = DocState::new(firecraft_doc::Document::new(400, 300, 72.0, None));
        let mut opts = ToolOptions::default();
        opts.text_style.size = 48.0;
        set_family(&mut opts.text_style, family);
        let r = d.start_new_text(new_text((20.0, 20.0, 21.0, 68.0), true, &opts));
        d.change_text(r, |t| insert(t, 0, "Hamburg", None));
        d.commit_live_edit();
        let run = |d: &DocState| d.text_at(r).expect("text").runs[0].clone();
        let width = |d: &DocState| d.text_at(r).expect("text").rect.2;
        let (regular, plain) = (font_label(&run(&d)).1, width(&d));
        let set = |d: &mut DocState, f: &dyn Fn(&mut TextRun)| d.change_text(r, |t| t.runs.iter_mut().for_each(f));
        set(&mut d, &|r| set_bold(r, true, false));
        assert_eq!(shown_style(&run(&d), false), (true, false), "B stays on");
        assert_eq!(font_label(&run(&d)).1, regular, "the style stays Regular");
        assert!(width(&d) > plain);
        // On top of the Bold style too, each on its own.
        set(&mut d, &|r| set_style(r, "Bold"));
        assert_eq!(shown_style(&run(&d), false), (true, false), "a new style keeps B");
        let double = width(&d);
        set(&mut d, &|r| set_bold(r, false, false));
        assert_eq!((font_label(&run(&d)).1.as_deref(), shown_style(&run(&d), false)), (Some("Bold"), (false, false)));
        assert!(double > width(&d), "bold made bolder");
        set(&mut d, &|r| set_italic(r, true, false));
        assert_eq!((font_label(&run(&d)).1.as_deref(), shown_style(&run(&d), false)), (Some("Bold"), (false, true)));
        set(&mut d, &|r| set_italic(r, false, false));
        // Legacy: B is the family's Bold.
        set(&mut d, &|r| set_bold(r, false, true));
        assert_eq!(font_label(&run(&d)).1, regular);
        set(&mut d, &|r| set_bold(r, true, true));
        assert_eq!((font_label(&run(&d)).1.as_deref(), shown_style(&run(&d), true)), (Some("Bold"), (true, false)));
        set(&mut d, &|r| set_bold(r, false, true));
        // Switched to Legacy, a bold made up becomes that too.
        set(&mut d, &|r| set_bold(r, true, false));
        d.set_mx_text(true);
        assert_eq!((font_label(&run(&d)).1.as_deref(), run(&d).faux_bold), (Some("Bold"), false));
    }

    /// Text across a perspective's horizon (the user's textTest3_1_fc.png, 2026-12-18) made a
    /// picture of 10463 x 9443 pixels at every step of a drag. Only its side of the horizon is
    /// drawn, near its middle; text that stays clear of the horizon is drawn whole.
    #[test]
    fn perspective_text_keeps_to_its_side_of_the_horizon() {
        let m = Affine {
            a: 0.032657,
            b: 0.114018,
            c: -0.002963,
            d: -0.014549,
            e: -7.831301,
            f: -15.583565,
            g: 0.000132,
            h: 0.0,
            i: -0.022233,
        };
        let stroke = firecraft_doc::Stroke::from_preset(
            Rgba::new(255, 0, 0, 255),
            firecraft_doc::brush_presets::default_index(),
            17.0,
        );
        for stroke in [None, Some(stroke)] {
            let mut t = new_text((131.7, 121.8, 144.1, 357.5), false, &ToolOptions::default());
            insert(&mut t, 0, "hj\rok", None);
            t.runs.iter_mut().for_each(|r| r.size = 83.0);
            t.matrix = m;
            let wide = stroke.as_ref().map_or(0.0, firecraft_doc::stroke_fw::margin);
            t.stroke = stroke;
            refresh(&mut t);
            let b = t.cached.as_ref().expect("drawn");
            assert!(b.image.width() <= 4096 && b.image.height() <= 4096);
            // Every pixel comes from in front of the horizon (x = 168.4 in the block).
            let w = i64::from(b.image.width());
            let inked = b.image.pixels().iter().enumerate().filter(|(_, p)| p.a > 0);
            let mut count = 0;
            for (i, _) in inked {
                let (x, y) = (b.x + i as i64 % w, b.y + i as i64 / w);
                let near = (0..8).any(|k| {
                    let turn = f64::from(k) * std::f64::consts::FRAC_PI_4;
                    let at = (x as f64 + 0.5 + wide * turn.cos(), y as f64 + 0.5 + wide * turn.sin());
                    to_block(&t, at.0, at.1).0 < 169.0
                });
                assert!(near, "{x}, {y}");
                count += 1;
            }
            assert!(count > 1000, "{count}");
        }
        // Clear of the horizon the drawing is the whole text, whatever the size.
        let mut t = new_text((20.0, 20.0, 320.0, 60.0), true, &ToolOptions::default());
        insert(&mut t, 0, "Near", None);
        t.runs.iter_mut().for_each(|r| r.size = 40.0);
        t.matrix = Affine { b: 0.1, g: -0.0031, ..Affine::IDENTITY };
        refresh(&mut t);
        let b = t.cached.as_ref().expect("drawn");
        let ends = t.matrix.apply(t.rect.2, t.rect.3).0;
        assert!((b.x as f64 + f64::from(b.image.width()) - ends).abs() < 12.0, "{} {ends}", b.image.width());
    }

    /// A baseline shift raises (or lowers) the characters that have it; the line and its other
    /// characters stay (Fireworks MX and CS6, 2026-12-17: 40 px text, shifts of 20 and -20).
    #[test]
    fn a_baseline_shift_moves_only_its_characters() {
        for cs in [false, true] {
            let mut t = new_text((20.0, 40.0, 300.0, 90.0), false, &ToolOptions::default());
            t.cs_layout = cs;
            insert(&mut t, 0, "HHHH\rHHHH", None);
            t.runs.iter_mut().for_each(|r| r.size = 40.0);
            refresh(&mut t);
            let ys = |t: &Text| layout_of(t).glyphs.iter().map(|g| g.y).collect::<Vec<_>>();
            let plain = ys(&t);
            for shift in [20.0, -20.0] {
                // The whole text, then half of its first line.
                for range in [0..9, 2..4] {
                    let mut s = t.clone();
                    format(&mut s, range.clone(), &|r| r.baseline_shift = shift);
                    refresh(&mut s);
                    let chars = [0, 1, 2, 3, 5, 6, 7, 8];
                    let want: Vec<f64> = plain
                        .iter()
                        .zip(chars)
                        .map(|(y, c)| if range.contains(&c) { y - shift } else { *y })
                        .collect();
                    assert_eq!(ys(&s), want, "shift {shift} of {range:?}, Fireworks CS layout: {cs}");
                }
            }
        }
    }

    /// A character wider than its block is drawn on a line of its own, sticking out (Fireworks MX,
    /// 2026-12-17: 40 px text in blocks of 5 to 60 px; the user's report, textTest_fc.png: a scale
    /// above about 200% made the text disappear). Fireworks CS6 draws nothing of such a block.
    #[test]
    fn characters_wider_than_the_block_stay_visible() {
        let make = |s: &str, cs: bool, f: &dyn Fn(&mut TextRun)| {
            let mut t = new_text((100.0, 20.0, 120.0, 60.0), false, &ToolOptions::default());
            t.cs_layout = cs;
            insert(&mut t, 0, s, None);
            t.runs.iter_mut().for_each(|r| r.size = 40.0);
            t.runs.iter_mut().for_each(f);
            refresh(&mut t);
            t
        };
        let wide = make("HIH", false, &|r| r.h_scale = 9.99);
        assert!(wide.cached.is_some(), "drawn, however wide");
        let lay = layout_of(&wide);
        assert_eq!((lay.lines.len(), lay.glyphs.len()), (3, 3), "one character a line");
        assert!(make("HIH", true, &|r| r.h_scale = 9.99).cached.is_none(), "Fireworks CS");
        // Alignment: past the right edge, both or the left.
        let middle = |align: u8| {
            let g = layout_of(&make("H", false, &|r| (r.align, r.h_scale) = (align, 3.0))).glyphs[0].clone();
            g.x + g.advance / 2.0
        };
        assert!(middle(0) > 111.0 && (middle(1) - 110.0).abs() <= 1.0 && middle(2) < 109.0);
        // Stretch fills the block, squeezing what is too wide.
        let g = layout_of(&make("H", false, &|r| (r.align, r.h_scale) = (4, 3.0))).glyphs[0].clone();
        assert!((g.advance - 20.0).abs() < 0.01, "{}", g.advance);
        // Ending a paragraph, it leaves the break a line of its own.
        let lines = |s: &str| layout_of(&make(s, false, &|r| r.h_scale = 3.0)).lines.len();
        assert_eq!((lines("H"), lines("H\rH"), lines("HH")), (1, 3, 2));
    }

    /// The space after a paragraph is below it, taken from its end; space before, above it
    /// (Fireworks MX and CS6, 2026-12-17: three 30 px paragraphs).
    #[test]
    fn paragraph_spacing_belongs_to_its_paragraph() {
        for cs in [false, true] {
            let lines = |f: &dyn Fn(&mut Text)| {
                let mut t = new_text((20.0, 20.0, 220.0, 270.0), false, &ToolOptions::default());
                t.cs_layout = cs;
                insert(&mut t, 0, "HH\rHH\rHH", None);
                t.runs.iter_mut().for_each(|r| r.size = 30.0);
                f(&mut t);
                refresh(&mut t);
                let l = layout_of(&t);
                [l.lines[1].baseline - l.lines[0].baseline, l.lines[2].baseline - l.lines[1].baseline]
            };
            assert_eq!(lines(&|_| ()), [30.0, 30.0]);
            // The caret (or part of a paragraph) is enough to change the paragraph.
            assert_eq!(lines(&|t| format_paragraphs(t, 1..1, &|r| r.space_after = 20.0)), [50.0, 30.0]);
            assert_eq!(lines(&|t| format_paragraphs(t, 3..4, &|r| r.space_after = 20.0)), [30.0, 50.0]);
            assert_eq!(lines(&|t| format_paragraphs(t, 4..4, &|r| r.space_before = 20.0)), [50.0, 30.0]);
            assert_eq!(lines(&|t| format_paragraphs(t, 1..4, &|r| r.space_after = 20.0)), [50.0, 50.0]);
            assert_eq!(lines(&|t| format_paragraphs(t, 8..8, &|r| r.space_before = 20.0)), [30.0, 50.0]);
            assert_eq!(lines(&|t| format_paragraphs(t, 8..8, &|r| r.space_after = 20.0)), [30.0, 30.0]);
            // Its first character alone doesn't carry it.
            assert_eq!(lines(&|t| format(t, 0..1, &|r| r.space_after = 20.0)), [30.0, 30.0]);
        }
    }

    /// Columns stand apart by their line spacing (Fireworks MX and CS6, 2026-12-17: 30 px
    /// characters at 120%, 36 px), and Fireworks CS's are upright too, right to left, hung from
    /// the block's right edge or on point text's anchor.
    #[test]
    fn vertical_columns_follow_the_line_spacing_and_fireworks_cs_places_them_its_way() {
        let make = |cs: bool, anchor: Option<(f64, f64)>, align: u8| {
            let mut t = new_text((50.0, 50.0, 250.0, 300.0), false, &ToolOptions::default());
            (t.cs_layout, t.anchor, t.orientation) = (cs, anchor, 1);
            insert(&mut t, 0, "HHH\rHH", None);
            t.runs.iter_mut().for_each(|r| (r.size, r.leading, r.align) = (30.0, 1.2, align));
            refresh(&mut t);
            t
        };
        // A character's middle across and its baseline.
        let at = |t: &Text, i: usize| {
            let g = &layout_of(t).glyphs[i];
            (g.x + g.advance / 2.0, g.y)
        };
        let mx = make(false, None, 0);
        assert!((at(&mx, 0).0 - at(&mx, 3).0 - 36.0).abs() < 1.0, "Fireworks MX's columns");
        assert_eq!((mx.rect.2, mx.rect.2 - mx.rect.0), (250.0, 66.0), "the right edge stays");
        let cs = make(true, None, 0);
        assert_eq!(cs.rect, (50.0, 50.0, 250.0, 300.0), "Fireworks CS's block stays");
        assert!((at(&cs, 0).0 - at(&cs, 3).0 - 36.0).abs() < 0.01);
        assert!((235.0..243.0).contains(&at(&cs, 0).0), "by the right edge: {}", at(&cs, 0).0);
        assert!((at(&cs, 0).1 - 76.4).abs() < 0.01 && (at(&cs, 1).1 - 106.4).abs() < 0.01);
        assert!(layout_of(&cs).glyphs.iter().all(|g| g.transform.b == 0.0), "upright");
        // Point text: the first column's middle on the anchor, its bottom there when aligned so.
        let point = make(true, Some((100.0, 200.0)), 2);
        assert!((at(&point, 0).0 - 100.0).abs() < 0.5, "(its advance is in whole pixels)");
        assert_eq!(point.rect, (49.0, 110.0, 115.0, 200.0));
    }

    #[test]
    fn an_emoji_s_stroke_goes_over_it_unless_fill_over_stroke() {
        let blue = |p: &&Rgba| p.b > 200 && p.r < 60 && p.g < 60 && p.a > 200;
        let stroked = |over: bool| {
            let mut t = new_text((20.0, 20.0, 21.0, 90.0), true, &ToolOptions::default());
            t.runs[0].size = 60.0;
            insert(&mut t, 0, "\u{1F600}", None);
            let mut st = firecraft_doc::Stroke::from_preset(
                Rgba::new(0, 0, 255, 255),
                firecraft_doc::brush_presets::default_index(),
                8.0,
            );
            st.placement = 1;
            t.stroke = Some(st);
            t.fill_over_stroke = over;
            refresh(&mut t);
            // No emoji font here, nothing to stroke.
            if emoji_outlines(&t).is_empty() {
                return None;
            }
            let blues = t.cached.as_ref().expect("drawn").image.pixels().iter().filter(blue).count();
            // Converted, the outline's stroke is on top too, or under the emoji.
            let mut d = DocState::new(firecraft_doc::Document::new(300, 200, 72.0, None));
            d.add_element(Element::new(ElementKind::Text(t)), "Text");
            let r = d.selection.first().copied().expect("added");
            d.convert_text_to_paths();
            let top_is_stroke = match &d.element(r).expect("converted").kind {
                ElementKind::Group(c) => {
                    matches!(c.last().map(|e| &e.kind), Some(ElementKind::Path(p)) if p.fill.is_none() && p.stroke.is_some())
                }
                _ => false,
            };
            Some((blues, top_is_stroke))
        };
        let (Some((under, under_top)), Some((over, over_top))) = (stroked(false), stroked(true)) else {
            println!("no emoji font here: skipped");
            return;
        };
        // An 8 px centred stroke: its inner half shows over the emoji's edge only without Fill
        // over Stroke.
        assert!(under > over + 100, "{under} vs {over}");
        assert!(under_top && !over_top);
    }

    #[test]
    fn fill_over_stroke_keeps_the_characters_on_top() {
        let red = Rgba::new(255, 0, 0, 255);
        let reds = |over: bool| {
            let mut opts = ToolOptions::default();
            opts.fill = Some(red);
            let mut t = new_text((20.0, 20.0, 21.0, 60.0), true, &opts);
            t.runs[0].size = 40.0;
            insert(&mut t, 0, "II", None);
            let mut st = firecraft_doc::Stroke::from_preset(
                Rgba::new(0, 0, 255, 255),
                firecraft_doc::brush_presets::default_index(),
                8.0,
            );
            st.placement = 1;
            t.stroke = Some(st);
            t.fill_over_stroke = over;
            refresh(&mut t);
            let b = t.cached.expect("drawn");
            b.image
                .pixels()
                .iter()
                .filter(|p| p.r > 200 && p.b < 60 && p.a > 200)
                .count()
        };
        // An 8 px centred stroke covers the I's stems; drawn under the fill, it leaves them red.
        assert!(
            reds(true) > 10 * reds(false).max(1),
            "{} vs {}",
            reds(true),
            reds(false)
        );
    }

    /// The user's report of 2026-12-17 (hiTextFill_fc.png): blue text given a Web Dither of blue
    /// and transparent, then Solid again, came out lighter (#8080FF, the dither's average, which
    /// had become the fill's color) once it had a stroke.
    #[test]
    fn stroked_text_is_filled_with_its_characters_color() {
        let blue = Rgba::new(0, 0, 255, 255);
        let clear = Rgba::new(255, 255, 255, 0);
        let average = Rgba::new(128, 128, 255, 255);
        let count = |t: &Text, c: Rgba| {
            let b = t.cached.as_ref().expect("drawn");
            b.image.pixels().iter().filter(|p| **p == c).count()
        };
        for over in [false, true] {
            let mut d = DocState::new(firecraft_doc::Document::new(400, 300, 72.0, None));
            let mut opts = ToolOptions {
                fill: Some(blue),
                ..ToolOptions::default()
            };
            opts.text_style.size = 120.0;
            let r = d.start_new_text(new_text((20.0, 20.0, 21.0, 140.0), true, &opts));
            d.change_text(r, |t| insert(t, 0, "HH", None));
            d.commit_live_edit();
            d.selection = vec![r];
            let text = |d: &DocState| d.text_at(r).expect("text").clone();
            d.set_fill_category(crate::fills::WEB_DITHER, &opts);
            d.set_web_dither([blue, clear, clear, blue]);
            assert_eq!(text(&d).fill.map(|f| f.color), Some(average), "the dither's source");
            d.set_fill_category("fc_Solid", &opts);
            assert!(count(&text(&d), blue) > 100);
            d.set_stroke_color(Some(Rgba::new(255, 0, 0, 255)));
            d.set_fill_over_stroke(over);
            assert!(count(&text(&d), blue) > 100, "still blue inside the stroke");
            assert_eq!(count(&text(&d), average), 0);
            // Each character keeps its own color under the one stroke.
            let green = Rgba::new(0, 255, 0, 255);
            d.change_text(r, |t| format(t, 1..2, &|run| run.color = green));
            assert!(count(&text(&d), blue) > 100 && count(&text(&d), green) > 100);
        }
    }

    #[test]
    fn fill_over_stroke_is_set_on_text_and_paths() {
        use firecraft_doc::{BezierPoint, Contour, Path};
        let mut d = DocState::new(firecraft_doc::Document::new(300, 200, 72.0, None));
        let line = Path {
            contours: vec![Contour {
                closed: true,
                points: vec![
                    BezierPoint::corner(10.0, 10.0),
                    BezierPoint::corner(50.0, 10.0),
                    BezierPoint::corner(50.0, 50.0),
                ],
            }],
            fill: None,
            stroke: None,
            rect: None,
            pcl: None,
            texture_origin: None,
        };
        if let Some(cell) = d.doc.layers[0].elements_mut(0) {
            cell.push(Element::new(ElementKind::Path(line)));
        }
        let r = d.start_new_text(new_text((20.0, 80.0, 21.0, 100.0), true, &ToolOptions::default()));
        d.change_text(r, |t| insert(t, 0, "Hi", None));
        d.commit_live_edit();
        d.selection = vec![ElementRef::new(0, 0), r];
        assert_eq!(d.selected_fill_over_stroke(), Some(false));
        d.set_fill_over_stroke(true);
        assert!(d.text_at(r).is_some_and(|t| t.fill_over_stroke));
        let path = d.element(ElementRef::new(0, 0)).expect("path");
        assert_eq!(path.raw.as_ref().and_then(|n| n.bool_of("FOT")), Some(true));
        assert_eq!(d.selected_fill_over_stroke(), Some(true));
        assert!(d.history.can_undo());
        // Without a fill there's nothing to draw over the stroke: the option is hidden, and its
        // setting kept for when the path has a fill again.
        d.selection = vec![ElementRef::new(0, 0)];
        d.set_fill_color(None);
        assert_eq!(d.selected_fill_over_stroke(), None);
        d.set_fill_color(Some(Rgba::new(255, 0, 0, 255)));
        assert_eq!(d.selected_fill_over_stroke(), Some(true));
    }

    #[test]
    fn text_is_picked_between_its_words_but_not_in_the_empty_rest_of_its_block() {
        let mut d = DocState::new(firecraft_doc::Document::new(400, 200, 72.0, None));
        let o = ToolOptions {
            text_style: TextRun { size: 30.0, ..default_style() },
            ..ToolOptions::default()
        };
        // A fixed block 300 wide holding two short words.
        let r = d.start_new_text(new_text((20.0, 20.0, 320.0, 50.0), false, &o));
        d.change_text(r, |t| insert(t, 0, "In    a", None));
        d.commit_live_edit();
        let t = d.text_at(r).expect("the text").clone();
        let line = layout_of(&t).lines[0].clone();
        let mid_y = line.baseline - line.ascent / 3.0;
        // In the run of spaces: on the line, no ink.
        let gap_x = line.start + line.width * 0.5;
        assert_eq!(d.hit_test(gap_x, mid_y), Some(r), "between the words");
        // Right of the last letter, inside the block.
        assert_eq!(d.hit_test(line.start + line.width + 40.0, mid_y), None, "the empty rest of the block");
    }

    /// A text of `s`, its runs split at "|" (the second run bold).
    fn case_text(s: &str) -> Text {
        let mut t = new_text((0.0, 0.0, 300.0, 20.0), false, &ToolOptions::default());
        t.runs = s
            .split('|')
            .enumerate()
            .map(|(i, part)| TextRun {
                text: part.into(),
                bold: i == 1,
                ..default_style()
            })
            .collect();
        normalize(&mut t);
        t
    }

    fn cased(s: &str, case: TextCase, language: Option<&str>) -> String {
        let mut t = case_text(s);
        let n = char_count(&t);
        change_case(&mut t, 0..n, case, language);
        t.runs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("|")
    }

    #[test]
    fn case_commands_without_a_language_do_what_fireworks_cs6_does() {
        // Unicode's default mapping, as JavaScript's toUpperCase / toLowerCase.
        assert_eq!(cased("lavabo seti", TextCase::Upper, None), "LAVABO SETI");
        // Except "İ": Unicode's default (and JavaScript's) gives "i" with a combining dot above,
        // which fonts without the mark draw as a box after it; a plain "i" instead.
        assert_eq!(cased("SETİ", TextCase::Lower, None), "seti");
        assert_eq!(cased("SETİ", TextCase::Lower, Some("en")), "seti");
        assert_eq!(cased("SETİ", TextCase::Title, Some("en")), "Seti");
        assert_eq!(cased("straße", TextCase::Upper, None), "STRASSE");
        // The character after white space, punctuation not skipped; the rest lowercased (CS6's
        // leaves it: "HELLO WORLD").
        assert_eq!(cased("hELLO wORLD «merhaba", TextCase::Title, None), "Hello World «merhaba");
        // Formatting kept, a word going on across runs capitalized once.
        assert_eq!(cased("ab|cd ef", TextCase::Upper, None), "AB|CD EF");
        assert_eq!(cased("ab|cd ef", TextCase::Title, None), "Ab|cd Ef");
        assert_eq!(cased("AB|CD EF", TextCase::Title, None), "Ab|cd Ef");
    }

    #[test]
    fn case_commands_follow_the_languages_rules() {
        assert_eq!(cased("lavabo seti ılık", TextCase::Upper, Some("tr")), "LAVABO SETİ ILIK");
        assert_eq!(cased("SETİ ILIK", TextCase::Lower, Some("tr")), "seti ılık");
        assert_eq!(cased("istanbul", TextCase::Title, Some("tr")), "İstanbul");
        assert_eq!(cased("ijsselmeer", TextCase::Title, Some("nl")), "IJsselmeer");
        assert_eq!(cased("«merhaba dünya", TextCase::Title, Some("tr")), "«Merhaba Dünya");
        assert_eq!(cased("hELLO", TextCase::Title, Some("en")), "Hello");
        assert_eq!(cased("LAVABO SETİ", TextCase::Title, Some("tr")), "Lavabo Seti");
        assert_eq!(cased("IJSSELMEER", TextCase::Title, Some("nl")), "IJsselmeer");
        assert_eq!(cased("όλα", TextCase::Upper, Some("el")), "ΟΛΑ");
    }

    #[test]
    fn a_case_change_of_part_of_a_text_reports_where_it_ends() {
        let mut t = case_text("straße und mehr");
        let end = change_case(&mut t, 0..6, TextCase::Upper, None);
        assert_eq!((t.text.as_str(), end), ("STRASSE und mehr", 7));
    }

    #[test]
    fn case_commands_reach_text_inside_selected_groups() {
        let mut d = DocState::new(firecraft_doc::Document::new(300, 200, 72.0, None));
        let r = d.start_new_text(new_text((20.0, 20.0, 21.0, 40.0), true, &ToolOptions::default()));
        d.change_text(r, |t| insert(t, 0, "seti", None));
        d.commit_live_edit();
        d.selection = vec![r];
        d.group();
        d.change_case_of_selection("Uppercase", TextCase::Upper, Some("tr"));
        let group = d.selection.first().copied().expect("the group");
        let inner = group.child(0).expect("its text");
        assert_eq!(d.text_at(inner).map(|t| t.text.as_str()), Some("SETİ"));
    }

    #[test]
    fn text_saved_without_its_image_is_drawn_when_the_document_opens() {
        let mut d = DocState::new(firecraft_doc::Document::new(300, 200, 72.0, None));
        let r = d.start_new_text(new_text((20.0, 20.0, 21.0, 40.0), true, &ToolOptions::default()));
        d.change_text(r, |t| insert(t, 0, "Hi", None));
        d.commit_live_edit();
        let mut doc = d.doc.clone();
        for l in &mut doc.layers {
            for cell in &mut l.cells {
                for e in cell {
                    if let ElementKind::Text(t) = &mut e.kind {
                        t.cached = None;
                        t.edited = false;
                    }
                }
            }
        }
        let opened = DocState::new(doc);
        let t = opened.text_at(r).expect("the text");
        assert!(t.cached.is_some(), "drawn");
        assert!(!t.edited && !opened.dirty, "not an edit");
    }

    #[test]
    fn a_stored_text_image_already_shows_its_effects() {
        let mut d = DocState::new(firecraft_doc::Document::new(300, 200, 72.0, None));
        let r = d.start_new_text(new_text((20.0, 20.0, 21.0, 40.0), true, &ToolOptions::default()));
        d.change_text(r, |t| insert(t, 0, "Hi", None));
        d.commit_live_edit();
        let glow = |width: &str| {
            firecraft_doc::EffectEntry::from_pairs(&[
                ("EffectMoaID", "{7fe61102-6ce2-11d1-8c76000502701850}"),
                ("EffectIsVisible", "true"),
                ("BevelType", "4"),
                ("GlowWidth", width),
                ("OuterBevelColor", "#ff0000"),
            ])
        };
        // As read from a Fireworks file: the stored image was drawn with the glow.
        if let Some(e) = d.element_mut(r) {
            e.effects = vec![glow("5")];
            if let ElementKind::Text(t) = &mut e.kind {
                t.edited = false;
                t.baked_effects = true;
            }
        }
        let ctx = firecraft_doc::RenderCtx::EMPTY;
        let drawn = |d: &DocState| {
            let e = d.element(r).expect("the text");
            (e.pixels(0, 0, 300, 200, &ctx), e.rasterize(0, 0, 300, 200, &ctx))
        };
        let (with_effects, stored) = drawn(&d);
        assert_eq!(with_effects, stored, "not glowing a second time");
        // A new effect list draws the text afresh, and its effects apply to that.
        d.selection = vec![r];
        d.set_effects(vec![glow("6")], "Glow");
        let ElementKind::Text(t) = &d.element(r).expect("the text").kind else {
            panic!("still text")
        };
        assert!(t.edited && !t.baked_effects);
        let (with_effects, glyphs) = drawn(&d);
        assert_ne!(with_effects, glyphs);
        // Saved, the stored image holds the glow (as Fireworks writes it), and the file opens
        // looking the same.
        let before = d.doc.render(0);
        let bytes = firecraft_io::save_fireworks_png(&d.doc).expect("saves");
        let reopened = firecraft_io::open(&bytes, None).expect("opens");
        assert_eq!(reopened.render(0), before);
    }

    #[test]
    fn convert_to_paths_makes_a_group_of_characters_keeping_effects() {
        let mut d = DocState::new(firecraft_doc::Document::new(300, 200, 72.0, None));
        let opts = ToolOptions::default();
        let r = d.start_new_text(new_text((20.0, 20.0, 21.0, 40.0), true, &opts));
        d.change_text(r, |t| insert(t, 0, "Hi you", None));
        d.change_text(r, |t| format(t, 3..6, &|run| run.underline = true));
        d.commit_live_edit();
        let shadow = firecraft_doc::EffectEntry::new(Vec::new());
        if let Some(e) = d.element_mut(r) {
            e.effects = vec![shadow];
        }
        d.selection = vec![r];
        assert!(d.can_convert_text());
        d.convert_text_to_paths();
        let e = d.element(r).expect("still there");
        let ElementKind::Group(children) = &e.kind else {
            panic!("a group, not {:?}", e.kind)
        };
        // Five characters (no path for the space) and the underline.
        assert_eq!(children.len(), 6);
        assert!(children.iter().all(|c| matches!(c.kind, ElementKind::Path(_))));
        assert_eq!(e.effects.len(), 1);
        assert!(!d.can_convert_text());
    }

    fn sample() -> Text {
        let mut t = new_text((0.0, 0.0, 100.0, 20.0), true, &ToolOptions::default());
        insert(&mut t, 0, "Hello world", None);
        refresh(&mut t);
        t
    }

    #[test]
    fn typing_and_deleting_edit_the_text() {
        let mut t = sample();
        insert(&mut t, 5, ",", None);
        refresh(&mut t);
        assert_eq!(t.text, "Hello, world");
        delete(&mut t, 0..7);
        refresh(&mut t);
        assert_eq!(t.text, "world");
        assert_eq!(t.runs.len(), 1);
    }

    #[test]
    fn formatting_part_of_the_text_splits_and_merges_runs() {
        let mut t = sample();
        format(&mut t, 6..11, &|r| r.bold = true);
        refresh(&mut t);
        assert_eq!(t.runs.len(), 2);
        assert_eq!(
            (t.runs[0].text.as_str(), t.runs[1].text.as_str()),
            ("Hello ", "world")
        );
        assert!(!t.runs[0].bold && t.runs[1].bold);
        format(&mut t, 0..11, &|r| r.bold = true);
        refresh(&mut t);
        assert_eq!(t.runs.len(), 1, "matching runs merge");
    }

    #[test]
    fn deleting_across_runs_keeps_the_rest() {
        let mut t = sample();
        format(&mut t, 2..4, &|r| r.italic = true);
        delete(&mut t, 1..9);
        refresh(&mut t);
        assert_eq!(t.text, "Hld");
    }

    #[test]
    fn point_text_stays_on_its_baseline_when_edited() {
        // Fireworks CS point text: a one-glyph object must not take the area it covers for a block.
        let mut t = sample();
        t.auto_width = false;
        t.anchor = Some((170.0, 120.0));
        t.rect = (170.0, 53.0, 213.0, 146.0);
        format(&mut t, 0..11, &|r| r.size = 78.0);
        refresh(&mut t);
        let image = t.cached.as_ref().expect("an image");
        assert!(t.rect.0 <= 171.0 && t.rect.2 > 400.0, "no wrapping: {:?}", t.rect);
        assert!((image.y as f64) < 120.0 && image.y as f64 + f64::from(image.image.height()) > 120.0);
    }

    #[test]
    fn text_with_nothing_to_draw_has_no_image() {
        let mut t = new_text((0.0, 0.0, 100.0, 20.0), true, &ToolOptions::default());
        insert(&mut t, 0, "   ", None);
        refresh(&mut t);
        assert_eq!(t.text, "   ");
        assert!(
            t.cached
                .as_ref()
                .is_none_or(|b| b.image.width() > 0 && b.image.height() > 0)
        );
    }

    #[test]
    fn emptied_text_keeps_its_formatting() {
        let mut t = sample();
        format(&mut t, 0..11, &|r| r.size = 40.0);
        let n = char_count(&t);
        delete(&mut t, 0..n);
        refresh(&mut t);
        assert_eq!((t.runs.len(), t.runs[0].size), (1, 40.0));
        assert!(t.cached.is_none());
    }

    /// Fireworks MX, 2026-12-06 (docs/behavior/text.md#resizing-a-text-block): the sides move,
    /// a top corner moves the block, a bottom corner's height change is ignored, the width stops
    /// at 5 px and the text rewraps.
    #[test]
    fn dragging_a_text_blocks_handles() {
        let mut opts = ToolOptions::default();
        opts.text_style.size = 24.0;
        let mut t = new_text((40.0, 40.0, 41.0, 64.0), true, &opts);
        insert(&mut t, 0, "Grow with me", None);
        refresh(&mut t);
        let natural = t.rect.2 - t.rect.0;
        let one_line = t.rect.3 - t.rect.1;
        let mut wider = resized(&t, TextHandle::Right, 40.0, 0.0);
        refresh(&mut wider);
        assert!(!wider.auto_width);
        assert_eq!((wider.rect.0, wider.rect.2), (40.0, 40.0 + natural + 40.0));
        let mut down = resized(&wider, TextHandle::BottomRight, 20.0, 30.0);
        refresh(&mut down);
        assert_eq!((down.rect.1, down.rect.3 - down.rect.1), (40.0, one_line));
        let mut up = resized(&down, TextHandle::TopLeft, -10.0, -20.0);
        refresh(&mut up);
        assert_eq!((up.rect.0, up.rect.1, up.rect.3 - up.rect.1), (30.0, 20.0, one_line));
        let mut narrow = resized(&up, TextHandle::Right, -1000.0, 0.0);
        refresh(&mut narrow);
        assert_eq!(narrow.rect.2 - narrow.rect.0, MIN_TEXT_WIDTH);
        assert!(narrow.rect.3 - narrow.rect.1 > 3.0 * one_line, "wrapped: {:?}", narrow.rect);
        let left = resized(&up, TextHandle::BottomLeft, 1000.0, 50.0);
        assert_eq!((left.rect.2 - left.rect.0, left.rect.1), (MIN_TEXT_WIDTH, 20.0));
        assert_eq!(TextHandle::Right.on(text_handle_box(&t)), (t.rect.2 + 4.0, (t.rect.1 + t.rect.3) / 2.0));
    }

    /// Fireworks MX, 2026-12-06: a vertical block's top and bottom handles change its height,
    /// its columns wrap there (between words, one em a character) and right-to-left columns keep
    /// its right edge; the right corners move it across, the left ones don't.
    #[test]
    fn dragging_a_vertical_text_blocks_handles() {
        let mut opts = ToolOptions::default();
        opts.text_style.size = 18.0;
        let mut t = new_text((60.0, 40.0, 78.0, 580.0), false, &opts);
        t.orientation = 1;
        insert(&mut t, 0, "Vertical text in a fixed block", None);
        refresh(&mut t);
        assert_eq!(t.rect, (60.0, 40.0, 78.0, 580.0));
        assert_eq!(text_handles(&t)[1], TextHandle::Top);
        let mut short = resized(&t, TextHandle::Top, 0.0, 300.0);
        refresh(&mut short);
        assert_eq!(short.rect, (24.0, 340.0, 78.0, 580.0));
        let mut moved = resized(&short, TextHandle::TopRight, 20.0, 0.0);
        refresh(&mut moved);
        assert_eq!(moved.rect, (44.0, 340.0, 98.0, 580.0));
        let mut kept = resized(&moved, TextHandle::TopLeft, -20.0, 0.0);
        refresh(&mut kept);
        assert_eq!(kept.rect, moved.rect);
    }

    /// Fireworks MX, 2026-12-06: X, Y, W and H for text are its block grown by 4 px, and a W
    /// typed there scales the text through its matrix about that box's left edge (W 155 to
    /// 200: `M00` 1.290323, `M20` -10.451613 for a box at x = 36).
    #[test]
    fn inspector_box_of_text() {
        let mut d = DocState::new(firecraft_doc::Document::new(400, 300, 72.0, None));
        let mut opts = ToolOptions::default();
        opts.text_style.size = 24.0;
        let r = d.start_new_text(new_text((40.0, 40.0, 41.0, 64.0), true, &opts));
        d.change_text(r, |t| insert(t, 0, "Grow with me", None));
        d.commit_live_edit();
        // The block measured there, 40 to 187 (made by FireCraft, which rounded its width then).
        d.change_text(r, |t| t.auto_width = false);
        d.change_text(r, |t| t.rect.2 = 187.0);
        let (x, y, w, h) = d.inspector_bounds(r).expect("a box");
        assert_eq!((x, y, w, h), (36.0, 36.0, 155.0, 32.0));
        let originals = d.selected_elements();
        d.resize_from(&originals, (x, y, w, h), (200.0, h), false);
        let t = d.text_at(r).expect("text");
        assert!((t.matrix.a - 200.0 / 155.0).abs() < 1e-9 && (t.matrix.e - (36.0 - 36.0 * 200.0 / 155.0)).abs() < 1e-9);
        let (x2, _, w2, _) = d.inspector_bounds(r).expect("a box");
        assert!((x2 - 36.0).abs() < 1e-9 && (w2 - 200.0).abs() < 1e-9);
    }

    /// Fireworks MX, 2026-12-06 (docs/behavior/text.md#justify-and-stretch): Justify spaces out
    /// the characters of every line of a fixed block, the last too; Stretch draws the glyphs
    /// wider. Either fills the block's width, for Fireworks CS text too (CS6 draws them the same).
    #[test]
    fn justify_and_stretch_fill_the_block() {
        let mut opts = ToolOptions::default();
        opts.text_style.size = 18.0;
        let make = |s: &str, align: u8, cs: bool| {
            let mut t = new_text((20.0, 20.0, 320.0, 38.0), false, &opts);
            t.cs_layout = cs;
            insert(&mut t, 0, s, None);
            let n = char_count(&t);
            format(&mut t, 0..n, &|r| r.align = align);
            refresh(&mut t);
            layout_of(&t)
        };
        let last_right = |lay: &TextLayout| {
            let line = lay.lines.last().expect("a line");
            let g = lay.glyphs[line.glyphs.clone()].last().expect("a glyph");
            g.x + g.advance
        };
        let justified = make("A paragraph that wraps over two lines of the block or more", 3, false);
        assert!(justified.lines.len() >= 2);
        assert!((last_right(&justified) - 320.0).abs() < 1.0, "{}", last_right(&justified));
        let cs = make("A paragraph that wraps over two lines of the block or more", 3, true);
        assert!((last_right(&cs) - 320.0).abs() < 1.0, "{}", last_right(&cs));
        let stretched = make("Stretched", 4, false);
        assert!(stretched.glyphs.iter().all(|g| g.h_scale > 1.5));
        assert!((last_right(&stretched) - 320.0).abs() < 1.0, "{}", last_right(&stretched));
    }
}
