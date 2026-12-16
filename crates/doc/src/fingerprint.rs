//! Hashing what a path draws, for the render cache's keys. The canvas, the Pointer's hit test and
//! the Layers panel ask for every object's key on every step of a drag, so this goes over the
//! values themselves (formatting them as text took a third of a drag's time on
//! strawb_b6_p_2xTest2_leaf_fc.png, whose textured fills printed thousands of numbers each).
//!
//! The structures are taken apart field by field: a new field doesn't compile until it is hashed.

use std::hash::{Hash, Hasher};

use firecraft_fwpng::Node;
use firecraft_raster::gradient::Gradient;
use firecraft_raster::transform::Affine;
use firecraft_raster::RgbaImage;

use crate::element::{Contour, Fill, Path, PolyLine, PolyPoint, RectShape, StoredPolyline, Stroke, Texture};
use crate::texture::Placement;

/// A number to 1/10000 (far below a visible difference), so float noise from moving there and back
/// doesn't change a key.
pub fn number(v: f64, h: &mut impl Hasher) {
    let r = (v * 10_000.0).round();
    // Not -0, which has other bits than 0.
    (if r == 0.0 { 0.0 } else { r }).to_bits().hash(h);
}

pub fn numbers(v: &[f64], h: &mut impl Hasher) {
    v.iter().for_each(|&v| number(v, h));
}

fn point(p: (f64, f64), h: &mut impl Hasher) {
    numbers(&[p.0, p.1], h);
}

pub fn affine(m: &Affine, h: &mut impl Hasher) {
    let &Affine { a, b, c, d, e, f, g, h: m_h, i } = m;
    numbers(&[a, b, c, d, e, f, g, m_h, i], h);
}

/// The same stamp means the same pixels (addresses can be reused once freed).
pub fn image(img: &RgbaImage, h: &mut impl Hasher) {
    (img.stamp(), img.width(), img.height()).hash(h);
}

pub fn node(n: &Node, h: &mut impl Hasher) {
    let Node { tag, kind, text, children } = n;
    (tag, *kind as u8, text, children.len()).hash(h);
    children.iter().for_each(|c| node(c, h));
}

fn contours(list: &[Contour], by: (f64, f64), h: &mut impl Hasher) {
    list.len().hash(h);
    for Contour { points, closed } in list {
        (points.len(), closed).hash(h);
        for p in points {
            numbers(&[p.x + by.0, p.y + by.1, p.pred.0, p.pred.1, p.succ.0, p.succ.1], h);
        }
    }
}

fn texture(t: &Texture, h: &mut impl Hasher) {
    let Texture { name, display_name, width, height, mask, placement } = t;
    (name, display_name, width, height, mask.as_slice(), placement.is_some()).hash(h);
    if let &Some(Placement { a, b, c, d, e, f }) = placement {
        // Exact: a small difference in scale moves the far end of a texture.
        [a, b, c, d].map(f64::to_bits).hash(h);
        numbers(&[e, f], h);
    }
}

fn gradient(g: &Gradient, by: (f64, f64), h: &mut impl Hasher) {
    let Gradient { kind, colors, opacity, start, end, side } = g;
    std::mem::discriminant(kind).hash(h);
    colors.len().hash(h);
    for (at, c) in colors {
        (at.to_bits(), c.r, c.g, c.b, c.a).hash(h);
    }
    opacity.len().hash(h);
    for (at, o) in opacity {
        (at.to_bits(), o).hash(h);
    }
    [*start, *end, *side].into_iter().for_each(|p| point((p.0 + by.0, p.1 + by.1), h));
}

fn fill(f: &Fill, by: (f64, f64), h: &mut impl Hasher) {
    let Fill {
        color,
        category,
        anti_alias,
        feather,
        gradient: g,
        pattern,
        dither,
        dither_transparent,
        texture: t,
        texture_amount,
        texture_transparent,
    } = f;
    ([color.r, color.g, color.b, color.a], category, anti_alias, feather).hash(h);
    (g.is_some(), pattern.is_some(), t.is_some()).hash(h);
    if let Some(g) = g {
        gradient(g, by, h);
    }
    if let Some(firecraft_raster::pattern::PatternFill { name, image: img, start, end, side }) = pattern {
        name.hash(h);
        image(img, h);
        [*start, *end, *side].into_iter().for_each(|p| point((p.0 + by.0, p.1 + by.1), h));
    }
    dither.map(|d| d.map(|c| [c.r, c.g, c.b, c.a])).hash(h);
    dither_transparent.hash(h);
    if let Some(t) = t {
        texture(t, h);
    }
    (texture_amount, texture_transparent).hash(h);
}

fn stroke(s: &Stroke, h: &mut impl Hasher) {
    let Stroke { color, category, name, diameter, softness, anti_alias, brush, placement, texture: t } = s;
    ([color.r, color.g, color.b, color.a], category, name, softness, anti_alias, placement).hash(h);
    number(*diameter, h);
    (brush.is_some(), t.is_some()).hash(h);
    if let Some(b) = brush {
        node(b, h);
    }
    if let Some(t) = t {
        texture(t, h);
    }
}

/// `p` as it would be moved by `by` (what [`Element::translate`](crate::Element::translate)
/// moves), without making a moved copy.
pub fn path(p: &Path, by: (f64, f64), h: &mut impl Hasher) {
    let Path { contours: lines, fill: f, stroke: s, rect, pcl, texture_origin } = p;
    contours(lines, by, h);
    // A polyline that no longer describes the path isn't drawn (and a move drops it).
    let pcl = pcl.as_ref().filter(|c| c.source == p.contours);
    (f.is_some(), s.is_some(), rect.is_some(), pcl.is_some(), texture_origin.is_some()).hash(h);
    if let Some(f) = f {
        fill(f, by, h);
    }
    if let Some(s) = s {
        stroke(s, h);
    }
    if let Some(RectShape { left, top, right, bottom, roundness, matrix }) = rect {
        numbers(&[*left, *top, *right, *bottom, *roundness], h);
        affine(&Affine::translate(by.0, by.1).then(matrix), h);
    }
    if let Some(StoredPolyline { source: _, lines }) = pcl {
        lines.len().hash(h);
        for PolyLine { points, closed } in lines {
            (points.len(), closed).hash(h);
            for PolyPoint { x, y, pressure, velocity, seed } in points {
                point((*x + by.0, *y + by.1), h);
                (pressure.to_bits(), velocity.to_bits(), seed).hash(h);
            }
        }
    }
    if let Some(o) = texture_origin {
        point((o.0 + by.0, o.1 + by.1), h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(p: &Path) -> u64 {
        let mut h = std::hash::DefaultHasher::new();
        path(p, (0.0, 0.0), &mut h);
        h.finish()
    }

    #[test]
    fn noise_is_ignored_and_changes_are_not() {
        let r = RectShape::new(10.0, 20.0, 110.0, 80.0, 0.2);
        let tile = Texture::new("T", 2, 2, vec![1, 2, 3, 4]).unwrap_or_else(|| panic!("a texture"));
        let mut s = Stroke::from_preset(firecraft_raster::Rgba::BLACK, 0, 4.0);
        s.texture = Some(tile);
        let p = Path { contours: vec![r.contour()], rect: Some(r), stroke: Some(s), ..Path::default() };
        let change = |f: &dyn Fn(&mut Path)| {
            let mut q = p.clone();
            f(&mut q);
            key(&q)
        };
        assert_eq!(key(&p), change(&|q| q.contours[0].points[0].x += 1e-9));
        let changes: [&dyn Fn(&mut Path); 7] = [
            &|q| q.contours[0].points[0].x += 0.01,
            &|q| q.contours[0].closed = false,
            &|q| q.stroke = None,
            &|q| q.stroke.iter_mut().for_each(|s| s.diameter = 5.0),
            &|q| q.stroke.iter_mut().for_each(|s| s.set_texture_amount(300)),
            &|q| {
                let t = q.stroke.as_mut().and_then(|s| s.texture.as_mut());
                t.into_iter().for_each(|t| t.mask = std::sync::Arc::new(vec![1, 2, 3, 5]));
            },
            &|q| q.texture_origin = Some((0.0, 0.0)),
        ];
        let mut keys: Vec<u64> = changes.iter().map(|f| change(f)).chain([key(&p)]).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), 8, "every change has its own key");
    }
}
