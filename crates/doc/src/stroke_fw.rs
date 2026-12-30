//! Path strokes drawn by Fireworks' brush engine (`firecraft-stroke`, adapted from FirePixel):
//! FireCraft's path, stroke and the original Fireworks nodes in, stroke pixels out.
//!
//! The brush comes from the path's brush preset (`BPLv`) when the file has one, else the
//! "1-Pixel Anti-Aliased" pencil FireCraft writes for new strokes; FireCraft's own stroke
//! settings (colour, diameter, softness, anti-aliasing) override it. The outline is Fireworks'
//! stored polyline (`PCLv`, with pen pressure and velocity) while the path is unchanged,
//! otherwise the path flattened the way Fireworks does it.

use firecraft_fwpng::Node;
use firecraft_raster::transform::Affine;
use firecraft_raster::{Rgba, RgbaImage};
use firecraft_stroke::attrs::{
    BrushParams, BrushType, Feedback, PathContour, PointDynamics, Stroke as FwStroke, StrokePlacement,
    StrokeTexture, TipColoringMode, TipShape, TipSpacingMode, VectorPath,
};
use firecraft_stroke::support::color::Argb;
use firecraft_stroke::support::geom::{BezierContour, BezierNode, IRect, Point, Vec2};

use crate::element::{Contour, Path, PolyPoint, Stroke};

/// The brush preset FireCraft writes for new strokes: Fireworks' "1-Pixel Anti-Aliased" pencil
/// with the stroke's diameter, softness and anti-aliasing.
pub fn pencil_preset(stroke: &Stroke) -> Node {
    let i = |t: &str, v: i64| Node::int(t, v);
    Node::vector(
        "BPL",
        vec![
            Node::string("CAT", "bc_Pencil"),
            Node::string("INM", "bn_1-Pixel Anti-Aliased"),
            Node::bool("RDO", false),
            i("BAN", 0),
            i("BAS", 1000),
            i("BDI", stroke.diameter.round().clamp(1.0, 1000.0) as i64),
            i("BMM", 15),
            i("BMS", 10),
            i("BSE", stroke.softness.min(100) as i64 * 10),
            i("BSF", 1),
            i("BSH", 1),
            i("BBL", 0),
            i("BBK", 0),
            i("BCN", 1000),
            i("BEF", 0),
            i("BRT", 1),
            i("BFB", 1),
            i("BFR", 0),
            i("BNT", 1),
            i("BSP", 150),
            i("BTB", 0),
            i("BTE", 0),
            i("BTS", 0),
            i("BSM", 0),
            i("BCM", 0),
            Node::bool("BIA", stroke.anti_alias),
        ],
    )
}

/// Bring a brush preset in step with FireCraft's stroke settings (diameter, softness,
/// anti-aliasing), changing a field only when the stroke's value differs from what it holds.
pub fn sync_preset(bpl: &mut Node, stroke: &Stroke) {
    let dia = stroke.diameter.round().clamp(1.0, 1000.0) as i64;
    if bpl.int_of("BDI") != Some(dia) {
        put(bpl, Node::int("BDI", dia));
    }
    if bpl.int_of("BSE").map(|v| (v.clamp(0, 1000) / 10) as u8) != Some(stroke.softness.min(100)) {
        put(bpl, Node::int("BSE", stroke.softness.min(100) as i64 * 10));
    }
    if bpl.bool_of("BIA") != Some(stroke.anti_alias) {
        put(bpl, Node::bool("BIA", stroke.anti_alias));
    }
}

fn put(parent: &mut Node, node: Node) {
    match parent.children.iter_mut().find(|c| c.tag == node.tag) {
        Some(slot) => *slot = node,
        None => parent.children.push(node),
    }
}

/// Turn a stroke's brush tip with its path (`m` affine): the tip's angle is a direction and goes
/// through the matrix as one, to whole degrees; its aspect stays (measured in Fireworks MX on turns,
/// flips, and stretches: docs/behavior/strokes.md).
pub(crate) fn turn_tip(stroke: &mut Stroke, m: &Affine) {
    let old = stroke.brush.as_ref().and_then(|b| b.int_of("BAN")).unwrap_or(0).rem_euclid(360);
    let (sin, cos) = (old as f64).to_radians().sin_cos();
    let (zero, end) = (m.apply(0.0, 0.0), m.apply(cos, sin));
    let angle = (end.1 - zero.1).atan2(end.0 - zero.0).to_degrees().round();
    if !angle.is_finite() {
        return;
    }
    let angle = (angle as i64).rem_euclid(360);
    if angle != old {
        let mut brush = stroke.brush.take().unwrap_or_else(|| pencil_preset(stroke));
        put(&mut brush, Node::int("BAN", angle));
        stroke.brush = Some(brush);
    }
}

const SENSE_SOURCES: &[u8] = b"PSHVR";
const SENSE_TARGETS: &[u8] = b"ZAOBRHLS";

/// A brush preset (`BPLv`) as the engine's parameters (FirePixel's `read_brush` +
/// `brush_params`).
pub fn brush_params(bpl: &Node) -> BrushParams {
    let g = |t: &str| bpl.int_of(t).unwrap_or(0).max(0) as u32;
    let mut p = BrushParams {
        diameter: g("BDI"),
        angle: g("BAN"),
        min_size: g("BMS"),
        aspect: g("BAS"),
        max_count: g("BMM"),
        softness: g("BSE"),
        shape: if g("BSH") == 1 {
            TipShape::Circle
        } else {
            TipShape::Square
        },
        bell_curve: g("BSF") == 1,
        kind: if g("BRT") == 0 {
            BrushType::Natural
        } else {
            BrushType::Simple
        },
        feedback: Feedback::from_u32(g("BFB")),
        tip_spacing_mode: match g("BSM") {
            1 => TipSpacingMode::Diagonal,
            2 => TipSpacingMode::Circular,
            _ => TipSpacingMode::Random,
        },
        tip_coloring_mode: match g("BCM") {
            1 => TipColoringMode::Uniform,
            2 => TipColoringMode::Complementary,
            3 => TipColoringMode::Hue,
            4 => TipColoringMode::Shadow,
            _ => TipColoringMode::Random,
        },
        alpha_remap: g("BEF"),
        spacing: g("BSP"),
        flow_rate: g("BFR"),
        tip_count: g("BNT"),
        tip_spacing: g("BTS"),
        blackness: g("BBK"),
        concentration: g("BCN"),
        texture_blend: g("BTB"),
        texture_edge: g("BTE"),
        antialiased: bpl.bool_of("BIA").unwrap_or(false),
        dashes: Vec::new(),
        sense: [[0; 5]; 8],
    };
    let dashes = g("NDI").min(3) as usize;
    for (on, off) in [("DO1", "DF1"), ("DO2", "DF2"), ("DO3", "DF3")]
        .into_iter()
        .take(dashes)
    {
        p.dashes.push((g(on), g(off)));
    }
    // Sensitivities: `S<source><target>i` entries (pressure, speed, ... -> size, angle, ...).
    for c in &bpl.children {
        let t = c.tag;
        if t[0] == b'S'
            && let (Some(si), Some(ti)) = (
                SENSE_SOURCES.iter().position(|s| *s == t[1]),
                SENSE_TARGETS.iter().position(|s| *s == t[2]),
            )
            && let Ok(v) = i64::from_str_radix(c.text.trim(), 16)
            && v > 0
            && let Some(row) = p.sense.get_mut(ti)
            && let Some(slot) = row.get_mut(si)
        {
            *slot = BrushParams::sense_from_permille(v as u32);
        }
    }
    p
}

/// How far a stroke can reach beyond the path's outline, in pixels (FirePixel's
/// `stroke_margin`: conservative; a natural brush with scatter throws tips about 10 diameters).
pub fn margin(stroke: &Stroke) -> f64 {
    let b = brush_for(stroke, None);
    let fw = FwStroke::new(b.clone(), Argb(0));
    let placement = StrokePlacement::from_u32(stroke.placement as u32);
    let dp = firecraft_stroke::stroke::effective_diameter(&fw, placement);
    let w = firecraft_stroke::brush::tip_width(dp, b.shape == TipShape::Circle);
    let mut m = w / 2.0 + 3.0;
    if b.kind == BrushType::Natural {
        // Multiple tips spread over `BTSi` percent of the diameter.
        m += b.tip_spacing as f64 * dp / 100.0 + 2.0;
        // Only a brush with scatter throws dabs far from the line.
        if b.row_active(firecraft_stroke::attrs::SenseTarget::Scatter) {
            m += 10.0 * dp;
        }
    }
    if placement == StrokePlacement::Inside {
        m = m.min(w + 3.0);
    }
    m.clamp(0.0, 100_000.0)
}

/// How far a stroke draws beyond the path's outline, as Fireworks MX sizes a copy's picture by
/// it: half the tip for a centred stroke (a 1-pixel pencil adds half a pixel, lines.png), the
/// tip drawn at the doubled width for an outside one, nothing inside. A natural brush's tips
/// and scatter spread as [`margin`] counts them (not measured).
pub fn reach(stroke: &Stroke) -> f64 {
    let b = brush_for(stroke, None);
    let placement = StrokePlacement::from_u32(stroke.placement as u32);
    if placement == StrokePlacement::Inside {
        return 0.0;
    }
    let fw = FwStroke::new(b.clone(), Argb(0));
    let dp = firecraft_stroke::stroke::effective_diameter(&fw, placement);
    let w = firecraft_stroke::brush::tip_width(dp, b.shape == TipShape::Circle);
    let mut m = w / 2.0;
    if b.kind == BrushType::Natural {
        m += b.tip_spacing as f64 * dp / 100.0;
        if b.row_active(firecraft_stroke::attrs::SenseTarget::Scatter) {
            m += 10.0 * dp;
        }
    }
    m.clamp(0.0, 100_000.0)
}

/// The engine's brush for a FireCraft stroke: the file's preset (or FireCraft's pencil) with the
/// stroke's own settings.
fn brush_for(stroke: &Stroke, raw: Option<&Node>) -> BrushParams {
    let mut bpl = stroke
        .brush
        .clone()
        .or_else(|| {
            raw.and_then(|r| r.child("PAT"))
                .and_then(|a| a.child("BPL"))
                .cloned()
        })
        .unwrap_or_else(|| pencil_preset(stroke));
    sync_preset(&mut bpl, stroke);
    brush_params(&bpl)
}

/// The path's contours for the engine, offset by `off`: Fireworks' stored polyline while it
/// belongs to the current outline, else the outline flattened as Fireworks does.
fn contours(path: &Path, off: (f64, f64)) -> Vec<PathContour> {
    if let Some(pcl) = path.pcl.as_ref().filter(|p| p.source == path.contours) {
        return pcl
            .lines
            .iter()
            .filter(|l| !l.points.is_empty())
            .map(|l| PathContour {
                points: l
                    .points
                    .iter()
                    .map(|q| Vec2::new(q.x + off.0, q.y + off.1))
                    .collect(),
                closed: l.closed,
                dynamics: l
                    .points
                    .iter()
                    .map(|q| PointDynamics {
                        pressure: q.pressure,
                        velocity: q.velocity,
                        seed: q.seed,
                    })
                    .collect(),
            })
            .collect();
    }
    path.contours
        .iter()
        .filter(|c| !c.points.is_empty())
        .map(|c| PathContour::from_bezier(&bezier(c, off), None))
        .collect()
}

fn bezier(c: &Contour, off: (f64, f64)) -> BezierContour {
    let p = |x: f64, y: f64| Point::new((x + off.0) as f32, (y + off.1) as f32);
    BezierContour::new(
        c.points
            .iter()
            .map(|b| {
                BezierNode::new(
                    p(b.x, b.y),
                    p(b.x + b.pred.0, b.y + b.pred.1),
                    p(b.x + b.succ.0, b.y + b.succ.1),
                )
            })
            .collect(),
        c.closed,
    )
}

/// Where `path`'s texture is anchored: its texture origin, else the top-left of its points.
pub fn texture_origin(path: &Path) -> (f64, f64) {
    path.texture_origin.unwrap_or_else(|| {
        let pts = path.contours.iter().flat_map(|c| c.points.iter());
        let x = pts.clone().map(|p| p.x).fold(f64::INFINITY, f64::min);
        let y = pts.map(|p| p.y).fold(f64::INFINITY, f64::min);
        if x.is_finite() && y.is_finite() {
            (x, y)
        } else {
            (0.0, 0.0)
        }
    })
}

/// The engine's stroke for a FireCraft stroke.
fn engine_stroke(stroke: &Stroke, raw: Option<&Node>) -> FwStroke {
    let c = stroke.color;
    let mut fw = FwStroke::new(
        brush_for(stroke, raw),
        Argb(((c.a as u32) << 24) | ((c.r as u32) << 16) | ((c.g as u32) << 8) | c.b as u32),
    );
    fw.texture = stroke.texture.as_ref().and_then(|t| {
        let r = IRect::new(0, 0, t.width as i32, t.height as i32);
        firecraft_stroke::support::raster::Mask::from_raw(r, t.mask.to_vec())
            .map(|m| StrokeTexture {
                mask: std::sync::Arc::new(m),
            })
    });
    fw
}

/// A brush stroke drawn point by point: only new points cost anything, however long it is.
#[derive(Clone, Debug)]
pub struct LiveDraw {
    ink: firecraft_stroke::stroke::LiveInk,
    fw: FwStroke,
    /// Where the texture is anchored, in the stroke's pixels.
    texture_offset: Vec2,
}

impl LiveDraw {
    /// A stroke over a `width` x `height` buffer, with its texture anchored at the buffer's
    /// pixel `anchor`.
    pub fn new(stroke: &Stroke, width: u32, height: u32, anchor: (f64, f64)) -> Self {
        Self {
            ink: firecraft_stroke::stroke::LiveInk::new(IRect::new(0, 0, width as i32, height as i32)),
            fw: engine_stroke(stroke, None),
            texture_offset: Vec2::new(anchor.0, anchor.1),
        }
    }

    pub fn reset(&mut self) {
        self.ink.reset();
    }

    /// Go on somewhere else, not joined to the last point, with `stroke`: the same one but for its
    /// diameter and softness.
    pub fn start_segment(&mut self, stroke: &Stroke) {
        self.ink.start_segment();
        self.fw = engine_stroke(stroke, None);
    }

    /// Add the next points, buffer coordinates; `points` starts at the previous call's last
    /// point. Returns the buffer area (left, top, right, bottom) that may have changed.
    pub fn feed(&mut self, points: &[PolyPoint]) -> Option<(i64, i64, i64, i64)> {
        let path = VectorPath {
            contours: vec![PathContour {
                points: points.iter().map(|q| Vec2::new(q.x, q.y)).collect(),
                closed: false,
                dynamics: points
                    .iter()
                    .map(|q| PointDynamics {
                        pressure: q.pressure,
                        velocity: q.velocity,
                        seed: q.seed,
                    })
                    .collect(),
            }],
            even_odd: true,
            agm: false,
            fill: None,
            stroke: None,
            fill_over_stroke: false,
            placement: StrokePlacement::Center,
            ptt: false,
            texture_offset: self.texture_offset,
            random_seed: 0,
        };
        let r = self.ink.feed(&path, &self.fw)?;
        Some((r.left as i64, r.top as i64, r.right as i64, r.bottom as i64))
    }

    /// The stroke so far over the buffer area (left, top, right, bottom).
    pub fn layer(&self, area: (i64, i64, i64, i64)) -> RgbaImage {
        let (l, t, r, b) = area;
        let rect = IRect::new(l as i32, t as i32, r as i32, b as i32);
        let px = self.ink.layer(&self.fw, rect);
        let flat: Vec<u8> = px.iter().flatten().copied().collect();
        RgbaImage::from_rgba_bytes((r - l) as u32, (b - t) as u32, &flat)
            .unwrap_or_else(|| RgbaImage::new(0, 0, Rgba::TRANSPARENT))
    }
}

/// The polygons [`fill_coverage`] fills: the path's contours offset by `off`, flattened as
/// Fireworks flattens them (or its stored polyline).
pub fn fill_polygons(path: &Path, off: (f64, f64)) -> Vec<Vec<Vec2>> {
    contours(path, off).into_iter().map(|c| c.points).collect()
}

/// How much of each pixel of a `w` x `h` layer (whose pixel (0, 0) is canvas point -`off`) the
/// path's fill covers, row by row, as Fireworks MX rasterizes fills: the same polygons as its
/// stroke (the file's flattened `PCLv` when it still matches, else Fireworks' own flattening)
/// through FirePixel's bit-exact rasterizer (`firecraft_stroke::coverage`): 4 x 4 samples, 16 per
/// sample with one less in the pixel's top sample row (a full pixel 255), even-odd per contour
/// XORed, non-zero winding when `EOFb` is 0, the AGM variant with `AGMb`; `anti_alias` off: one
/// sample at each pixel centre. Measured again in Fireworks MX on 2026-11-24 (edges at every
/// 1/20 pixel; docs/behavior/paths.md "Fill anti-aliasing").
pub fn fill_coverage(path: &Path, raw: Option<&Node>, off: (f64, f64), (w, h): (u32, u32), anti_alias: bool) -> Vec<u8> {
    let cs = contours(path, off);
    let polys: Vec<&[Vec2]> = cs.iter().map(|c| c.points.as_slice()).collect();
    let rect = IRect::new(0, 0, w as i32, h as i32);
    let even_odd = raw.and_then(|r| r.bool_of("EOF")).unwrap_or(true);
    let agm = raw.and_then(|r| r.bool_of("AGM")).unwrap_or(false);
    firecraft_stroke::coverage::fill_coverage(&polys, rect, even_odd, agm, anti_alias).data
}

/// Draw `path`'s stroke onto `layer` (whose pixel (0, 0) is canvas point -`off`), as Fireworks
/// does. `raw` is the path's original Fireworks node, if any.
pub fn draw(layer: &mut RgbaImage, path: &Path, stroke: &Stroke, raw: Option<&Node>, off: (f64, f64)) {
    let (w, h) = (layer.width(), layer.height());
    if w == 0 || h == 0 || stroke.diameter.is_nan() || stroke.diameter <= 0.0 {
        return;
    }
    let flag = |t: &str| raw.and_then(|r| r.int_of(t));
    let mut vp = VectorPath {
        contours: contours(path, off),
        even_odd: raw.and_then(|r| r.bool_of("EOF")).unwrap_or(true),
        agm: raw.and_then(|r| r.bool_of("AGM")).unwrap_or(false),
        fill: None,
        stroke: None,
        fill_over_stroke: raw.and_then(|r| r.bool_of("FOT")).unwrap_or(false),
        placement: StrokePlacement::from_u32(stroke.placement as u32),
        ptt: flag("PTT") == Some(1),
        texture_offset: {
            let (x, y) = texture_origin(path);
            Vec2::new(x + off.0, y + off.1)
        },
        random_seed: flag("RND").unwrap_or(0) as u32,
    };
    let mut fw = engine_stroke(stroke, raw);
    let rect = IRect::new(0, 0, w as i32, h as i32);
    // A texture scaled with the path: drawn out over the layer, tiled from its corner.
    if stroke.shows_texture()
        && let Some(t) = stroke.texture.as_ref().and_then(|t| t.placed(texture_origin(path)))
    {
        let (dx, dy) = (off.0.round() as i64, off.1.round() as i64);
        let values = (0..i64::from(h)).flat_map(|y| (0..i64::from(w)).map(move |x| (x, y)));
        let mask = values.map(|(x, y)| t.value(x - dx, y - dy)).collect();
        fw.texture = firecraft_stroke::support::raster::Mask::from_raw(rect, mask)
            .map(|m| StrokeTexture { mask: std::sync::Arc::new(m) });
        vp.texture_offset = Vec2::new(0.0, 0.0);
    }
    let px = firecraft_stroke::stroke::stroke_layer(&vp, &fw, rect);
    for (k, p) in px.iter().enumerate() {
        if p[3] == 0 {
            continue;
        }
        let (x, y) = ((k % w as usize) as i64, (k / w as usize) as i64);
        if let Some(d) = layer.get(x, y) {
            layer.set(x, y, d.over(Rgba::new(p[0], p[1], p[2], 255), p[3]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::BezierPoint;

    /// A white "1-Pixel Anti-Aliased" pencil line on black, measured in Fireworks MX
    /// (docs/behavior/strokes.md): 191 in the row a line through pixel centres covers; 112/111
    /// on a row boundary, the last pixel before the end 64; 1/16-px steps (y + 1/16: 183/16).
    #[test]
    fn one_pixel_pencil_matches_fireworks_mx() {
        let at = |y: f64| {
            let path = Path {
                contours: vec![Contour {
                    points: vec![BezierPoint::corner(20.0, y), BezierPoint::corner(60.0, y)],
                    closed: false,
                }],
                ..Path::default()
            };
            let stroke = Stroke {
                color: Rgba::WHITE,
                category: "bc_Pencil".into(),
                name: "bn_1-Pixel Anti-Aliased".into(),
                diameter: 1.0,
                softness: 0,
                anti_alias: true,
                brush: None,
                placement: 1,
                texture: None,
            };
            let mut img = RgbaImage::new(80, 10, Rgba::BLACK);
            draw(&mut img, &path, &stroke, None, (0.0, 0.0));
            img
        };
        let r = |img: &RgbaImage, x: i64, y: i64| img.get(x, y).map(|p| p.r);
        let c = at(4.5);
        assert_eq!((r(&c, 40, 4), r(&c, 40, 3)), (Some(191), Some(0)));
        let b = at(5.0);
        assert_eq!((r(&b, 40, 4), r(&b, 40, 5)), (Some(111), Some(112)));
        assert_eq!((r(&b, 59, 4), r(&b, 60, 4)), (Some(64), Some(0)));
        let q = at(4.5625);
        assert_eq!((r(&q, 40, 4), r(&q, 40, 5)), (Some(183), Some(16)));
    }

    /// A square from Fireworks with its stored polyline, the corner at 0,0 then dragged to 60,60
    /// (the Subselection tool) and the path moved: the outline is the points, not the old
    /// square the polyline still traces.
    #[test]
    fn a_stale_stored_polyline_stays_unused_after_a_move() {
        use crate::element::{Element, ElementKind, PolyLine, StoredPolyline};
        let square = |c: [(f64, f64); 4]| Contour {
            points: c.iter().map(|&(x, y)| BezierPoint::corner(x, y)).collect(),
            closed: true,
        };
        let corners = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)];
        let poly = |c: [(f64, f64); 4]| PolyLine {
            points: c
                .iter()
                .map(|&(x, y)| PolyPoint {
                    x,
                    y,
                    pressure: 1.0,
                    velocity: 0.0,
                    seed: 0,
                })
                .collect(),
            closed: true,
        };
        let path = Path {
            contours: vec![square(corners)],
            pcl: Some(StoredPolyline {
                source: vec![square(corners)],
                lines: vec![poly(corners)],
            }),
            ..Path::default()
        };
        let first = |e: &Element| match &e.kind {
            ElementKind::Path(p) => contours(p, (0.0, 0.0))[0].points[0],
            _ => Vec2::new(-1.0, -1.0),
        };
        // In step, the polyline moves with the path and stays in use.
        let mut kept = Element::new(ElementKind::Path(path.clone()));
        kept.translate(5.0, 0.0);
        assert!(matches!(&kept.kind, ElementKind::Path(p) if p.pcl.is_some()));
        assert_eq!(first(&kept), Vec2::new(5.0, 0.0));
        // A point dragged, then moved (as the canvas cache moves every object to its origin).
        let mut edited = path;
        edited.contours[0].points[0] = BezierPoint::corner(60.0, 60.0);
        let mut e = Element::new(ElementKind::Path(edited));
        e.translate(0.0, 0.0);
        assert_eq!(first(&e), Vec2::new(60.0, 60.0));
        e.transform(&firecraft_raster::transform::Affine::translate(1.0, 0.0));
        assert_eq!(first(&e), Vec2::new(61.0, 60.0));
    }

    /// Fireworks MX's own values (brush_angle_mx): brush angle after a transform.
    #[test]
    fn a_tip_turns_with_its_path() {
        let turn = |d: f64| {
            let (s, c) = d.to_radians().sin_cos();
            Affine { a: c, b: s, c: -s, d: c, e: 7.0, f: -3.0, ..Affine::IDENTITY }
        };
        let scale = |x: f64, y: f64| Affine { a: x, d: y, ..Affine::IDENTITY };
        for (from, m, want) in [
            (0, turn(30.0), 30),
            (0, turn(-30.0), 330),
            (0, turn(30.6), 31),
            (20, turn(200.0), 220),
            (0, scale(-1.0, 1.0), 180),
            (20, scale(-1.0, 1.0), 160),
            (20, scale(1.0, -1.0), 340),
            (20, scale(1.5, 1.0), 14),
            (350, scale(1.0, 1.5), 345),
            (20, scale(1.5, 1.5), 20),
        ] {
            let mut s = Stroke::from_preset(Rgba::BLACK, 0, 8.0);
            let mut b = pencil_preset(&s);
            put(&mut b, Node::int("BAN", from));
            s.brush = Some(b);
            turn_tip(&mut s, &m);
            assert_eq!(s.brush.as_ref().and_then(|b| b.int_of("BAN")), Some(want), "{from} {m:?}");
        }
    }
}
