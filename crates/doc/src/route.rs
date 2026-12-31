//! The way from a Bitmap symbol's own pixels to the canvas: the instance's matrix, after the slices
//! if the symbol has 9-slice guides. The instance is drawn along it, and what is painted on the canvas
//! goes back along it, so both always agree.

use firecraft_raster::nine::AxisMap;
use firecraft_raster::transform::Affine;

use crate::element::Placing;
use crate::retouch::drawn_matrix;
use crate::{Symbol, sheet};

/// Left, top, right, bottom (exclusive).
type Area = (i64, i64, i64, i64);

#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    /// 9-slice scaling: the symbol at the instance's size, but flat and upright. (Slices that change
    /// nothing are left out.)
    slices: Option<(AxisMap, AxisMap)>,
    /// From there, or right from the symbol, to the canvas, and back.
    rest: Affine,
    back: Affine,
}

/// The slices of a symbol whose content is the box `b` (x, y, w, h), with 9-slice guides `nine`, in an
/// instance placed by `matrix`, and its stretch each way: the mean length of opposite sides over the
/// symbol's size.
pub(crate) fn slices(
    nine: (f64, f64, f64, f64),
    (x, y, w, h): (f64, f64, f64, f64),
    matrix: &Affine,
) -> Option<(AxisMap, AxisMap, (f64, f64))> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let (gl, gr, gt, gb) = nine;
    let (x1, y1) = (x + w, y + h);
    let q = [matrix.apply(x, y), matrix.apply(x1, y), matrix.apply(x1, y1), matrix.apply(x, y1)];
    let len = |a: (f64, f64), b: (f64, f64)| ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let sx = (len(q[0], q[1]) + len(q[3], q[2])) / 2.0 / w;
    let sy = (len(q[0], q[3]) + len(q[1], q[2])) / 2.0 / h;
    if !(sx > 1e-9 && sy > 1e-9 && sx.is_finite() && sy.is_finite()) {
        return None;
    }
    let mx = AxisMap::new(x, x1, gl.clamp(x, x1), gr.clamp(x, x1), x * sx, x1 * sx);
    let my = AxisMap::new(y, y1, gt.clamp(y, y1), gb.clamp(y, y1), y * sy, y1 * sy);
    Some((mx, my, (sx, sy)))
}

/// Slices only moved, flipped, or turned by quarters after (`rest`), put on whole canvas pixels: the
/// corners then keep their pixels as they are. `None`: turned otherwise.
fn on_whole_pixels(mx: AxisMap, my: AxisMap, rest: &Affine) -> Option<(AxisMap, AxisMap, Affine)> {
    let m = [rest.a, rest.b, rest.c, rest.d].map(|v| v / rest.i);
    let [a, b, c, d] = m.map(f64::round);
    let quarter = m.iter().zip([a, b, c, d]).all(|(v, r)| (v - r).abs() < 1e-6)
        && a.abs() + b.abs() == 1.0
        && c.abs() + d.abs() == 1.0
        && a.abs() + c.abs() == 1.0;
    if !rest.is_affine() || !quarter {
        return None;
    }
    // The move goes into the slices, so that only the turn is left.
    let (e, f) = (rest.e / rest.i, rest.f / rest.i);
    let whole = |m: AxisMap, by: f64| {
        let near = |v: f64| (v + 0.5 + 1e-6).floor();
        let lo2 = m.lo + near(m.lo2 + by - m.lo);
        let hi2 = m.hi + near(m.hi2 + by - m.hi);
        let least = if m.nine { lo2 + m.m1 + m.m2 } else { lo2 + 1.0 };
        AxisMap { lo2, hi2: hi2.max(least), ..m }
    };
    let turn = Affine { a, b, c, d, ..Affine::IDENTITY };
    Some((whole(mx, a * e + b * f), whole(my, c * e + d * f), turn))
}

impl Route {
    /// The way an instance of `sym` placed by `matrix` shows its picture. `None`: flattened to nothing.
    pub fn new(sym: &Symbol, matrix: &Affine, placing: &Placing) -> Option<Route> {
        let sub_pixel = placing.sub_pixel(matrix);
        let matrix = drawn_matrix(matrix, placing);
        let plain = Route { slices: None, rest: matrix, back: matrix.invert()? };
        let Some((mx, my, (sx, sy))) = sym.nine.and_then(|n| slices(n, sym.content_bounds()?, &matrix)) else {
            return Some(plain);
        };
        let even = |m: &AxisMap, s: f64| !m.nine || m.m1 + m.m2 == 0.0 || (s - 1.0).abs() < 1e-9;
        if even(&mx, sx) && even(&my, sy) {
            return Some(plain);
        }
        let rest = matrix.then(&Affine { a: 1.0 / sx, d: 1.0 / sy, ..Affine::IDENTITY });
        // (A sub-pixel place or size the user chose stays.)
        let on_grid = if sub_pixel { None } else { on_whole_pixels(mx, my, &rest) };
        let (mx, my, rest) = on_grid.unwrap_or((mx, my, rest));
        // (Painted on, the picture can reach past the box the slices are made for.)
        Some(Route { slices: Some((mx.endless(), my.endless())), rest, back: rest.invert()? })
    }

    /// A plain matrix. `None`: it flattens to nothing.
    pub fn plain(matrix: &Affine) -> Option<Route> {
        Some(Route { slices: None, rest: *matrix, back: matrix.invert()? })
    }

    pub fn slices(&self) -> Option<(&AxisMap, &AxisMap)> {
        self.slices.as_ref().map(|(x, y)| (x, y))
    }

    /// What comes after the slices, or all of it.
    pub fn rest(&self) -> &Affine {
        &self.rest
    }

    /// Whether it is all one affine matrix: no slices, no perspective.
    pub fn is_affine(&self) -> bool {
        self.slices.is_none() && self.rest.is_affine()
    }

    /// This, and then `m`.
    pub fn and_then(&self, m: &Affine) -> Option<Route> {
        let rest = m.then(&self.rest);
        Some(Route { slices: self.slices, rest, back: rest.invert()? })
    }

    fn flat(&self, (x, y): (f64, f64)) -> (f64, f64) {
        self.slices.as_ref().map_or((x, y), |(mx, my)| (mx.apply(x), my.apply(y)))
    }

    fn unsliced(&self, (x, y): (f64, f64)) -> (f64, f64) {
        self.slices.as_ref().map_or((x, y), |(mx, my)| (mx.invert(x), my.invert(y)))
    }

    /// The box `a` with its corners taken through `f`, whole pixels.
    fn area(a: Area, f: impl Fn((f64, f64)) -> (f64, f64)) -> Area {
        // (Float noise mustn't add a pixel.)
        const EPS: f64 = 1e-6;
        let ((l, t), (r, b)) = (f((a.0 as f64, a.1 as f64)), f((a.2 as f64, a.3 as f64)));
        ((l + EPS).floor() as i64, (t + EPS).floor() as i64, (r - EPS).ceil() as i64, (b - EPS).ceil() as i64)
    }

    /// A symbol point on the canvas.
    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        let (x, y) = self.flat((x, y));
        self.rest.apply(x, y)
    }

    /// A canvas point in the symbol.
    pub fn back(&self, x: f64, y: f64) -> (f64, f64) {
        self.unsliced(self.back.apply(x, y))
    }

    /// The same, but of a point beyond a perspective's horizon a far one on the way there from
    /// `like`, a canvas point the picture is at.
    pub fn back_in_front(&self, p: (f64, f64), like: (f64, f64)) -> (f64, f64) {
        self.unsliced(sheet::front_point(&self.back, p, like))
    }

    /// A canvas distance in symbol pixels, where [`is_affine`](Self::is_affine).
    pub fn back_vector(&self, (dx, dy): (f64, f64)) -> (f64, f64) {
        let (m, i) = (&self.back, self.back.i);
        ((m.a * dx + m.c * dy) / i, (m.b * dx + m.d * dy) / i)
    }

    /// The symbol points at which a straight line on the canvas passes from slice to slice, and so
    /// bends in the symbol.
    pub fn bends(&self, from: (f64, f64), to: (f64, f64), like: (f64, f64)) -> Vec<(f64, f64)> {
        let Some((mx, my)) = &self.slices else { return Vec::new() };
        let (p, q) = (sheet::front_point(&self.back, from, like), sheet::front_point(&self.back, to, like));
        let along = |m: &AxisMap, a: f64, b: f64| {
            let guides = if m.nine { vec![m.lo2 + m.m1, m.hi2 - m.m2] } else { Vec::new() };
            guides.into_iter().map(move |g| (g - a) / (b - a)).filter(|s| *s > 0.0 && *s < 1.0)
        };
        let mut at: Vec<f64> = along(mx, p.0, q.0).chain(along(my, p.1, q.1)).collect();
        at.sort_by(f64::total_cmp);
        at.into_iter().map(|s| self.unsliced((p.0 + (q.0 - p.0) * s, p.1 + (q.1 - p.1) * s))).collect()
    }

    /// The box around what the symbol's box (x, y, w, h) becomes on the canvas.
    pub fn map_rect(&self, x: f64, y: f64, w: f64, h: f64) -> (f64, f64, f64, f64) {
        let ((l, t), (r, b)) = (self.flat((x, y)), self.flat((x + w, y + h)));
        self.rest.map_rect(l, t, r - l, b - t)
    }

    /// The box in the symbol around the canvas box (left, top, right, bottom), as far as it lies on
    /// the same side of the horizon as the canvas point `like`. `None`: all of it lies behind.
    pub fn box_back(&self, area: (f64, f64, f64, f64), like: (f64, f64)) -> Option<(f64, f64, f64, f64)> {
        let (l, t, r, b) = sheet::map_box(&self.back, area, like)?;
        let ((l, t), (r, b)) = (self.unsliced((l, t)), self.unsliced((r, b)));
        Some((l, t, r, b))
    }

    /// The part of the flat, sliced picture that a canvas area is made from. `None`: all of it.
    pub(crate) fn flat_part(&self, (l, t, r, b): Area) -> Option<Area> {
        // (More than any way of resampling reaches.)
        const MORE: f64 = 4.0;
        if self.rest == Affine::IDENTITY {
            return Some((l, t, r, b));
        }
        if !self.rest.is_affine() {
            return None;
        }
        let (w, h) = ((r - l) as f64, (b - t) as f64);
        let (x, y, w, h) = self.back.map_rect(l as f64 - MORE, t as f64 - MORE, w + 2.0 * MORE, h + 2.0 * MORE);
        Some(((x - MORE).floor() as i64, (y - MORE).floor() as i64, (x + w + MORE).ceil() as i64, (y + h + MORE).ceil() as i64))
    }

    /// The least and the most it stretches what is at the symbol point.
    pub fn stretch(&self, at: (f64, f64)) -> (f64, f64) {
        let by = self.slices.as_ref().map_or((1.0, 1.0), |(mx, my)| (mx.scale_at(at.0), my.scale_at(at.1)));
        sheet::stretch_scaled(&self.rest, self.flat(at), by)
    }

    /// The most it stretches anything in the symbol's `area`.
    pub fn most_stretch(&self, (l, t, r, b): Area) -> f64 {
        let by = self.slices.as_ref().map_or((1.0, 1.0), |(mx, my)| (mx.most_scale(), my.most_scale()));
        let at = |x: i64, y: i64| sheet::stretch_scaled(&self.rest, self.flat((x as f64, y as f64)), by).1;
        at(l, t).max(at(r, t)).max(at(r, b)).max(at(l, b))
    }

    /// The box a canvas of size `canvas` covers in the symbol, whose picture lies in `own`
    /// ([`sheet::canvas_box`]).
    pub(crate) fn canvas_box(&self, own: Area, canvas: (u32, u32)) -> Option<Area> {
        let flat = sheet::canvas_box(&self.rest, Self::area(own, |p| self.flat(p)), canvas)?;
        Some(Self::area(flat, |p| self.unsliced(p)))
    }

    /// The part of `all` that keeps well in front of the horizon ([`sheet::in_front`]).
    pub(crate) fn in_front(&self, own: Area, all: Area) -> Option<Area> {
        if self.rest.is_affine() {
            return Some(all);
        }
        let to_flat = |a| Self::area(a, |p| self.flat(p));
        let flat = sheet::in_front(&self.rest, to_flat(own), to_flat(all))?;
        Some(Self::area(flat, |p| self.unsliced(p)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bitmap, Element, ElementKind, Layer, SymbolKind};
    use firecraft_raster::{Rgba, RgbaImage};

    /// A 120 x 90 picture about the origin, with guides 20 from each side.
    fn sliced(matrix: Affine) -> Route {
        let image = RgbaImage::new(120, 90, Rgba::WHITE);
        let mut layer = Layer::new("L");
        layer.cells = vec![vec![Element::new(ElementKind::Bitmap(Bitmap { x: -60, y: -45, image }))]];
        let sym = Symbol {
            id: 1,
            name: String::new(),
            kind: SymbolKind::Bitmap,
            layers: vec![layer],
            frames: 1,
            nine: Some((-40.0, 40.0, -25.0, 25.0)),
            retouch: Default::default(),
            raw: None,
        };
        Route::new(&sym, &matrix, &Placing::Grid).expect("a route")
    }

    #[test]
    fn unstretched_or_smaller_than_the_corners_it_is_one_matrix() {
        for s in [1.0, 0.2] {
            assert!(sliced(Affine { a: s, d: s, ..Affine::IDENTITY }).is_affine(), "{s}");
        }
    }

    #[test]
    fn corners_keep_whole_pixels_and_go_on_past_the_edge() {
        let r = sliced(Affine { a: 1.503, d: 0.703, e: 100.0, f: 70.0, ..Affine::IDENTITY });
        assert_eq!(r.rest(), &Affine::IDENTITY);
        let (x, y) = r.apply(-60.0, -45.0);
        assert!((x - x.round()).abs() < 1e-6 && (y - y.round()).abs() < 1e-6, "{x} {y}");
        // Inside the corner and beyond it, a symbol pixel is a canvas pixel.
        for d in [-30.0, 0.0, 15.0] {
            let p = r.apply(-60.0 + d, -45.0 + d);
            assert!((p.0 - x - d).abs() < 1e-6 && (p.1 - y - d).abs() < 1e-6, "{d}: {p:?}");
        }
        assert_eq!(r.stretch((-70.0, -50.0)), (1.0, 1.0));
        let (least, most) = r.stretch((0.0, 0.0));
        assert!(least < 0.6 && most > 1.7, "{least} {most}");
    }

    #[test]
    fn every_point_comes_back() {
        let quad = [(20.0, 30.0), (180.0, 50.0), (210.0, 190.0), (0.0, 150.0)];
        let warped = Affine::rect_to_quad((-60.0, -45.0, 120.0, 90.0), quad).expect("a perspective");
        let turned = Affine { a: 1.2, b: 0.9, c: -0.6, d: 0.8, e: 90.0, f: 80.0, ..Affine::IDENTITY };
        let quarter = Affine { a: 0.0, b: 2.0, c: -1.5, d: 0.0, e: 90.0, f: 80.0, ..Affine::IDENTITY };
        let flipped = Affine { a: -2.0, d: 1.5, e: 90.0, f: 80.0, ..Affine::IDENTITY };
        for m in [warped, turned, quarter, flipped] {
            let r = sliced(m);
            assert!(r.slices().is_some());
            for (x, y) in [(-58.0, -40.0), (0.0, 0.0), (55.0, 10.0), (-10.0, 44.0), (-39.0, 24.0)] {
                let p = r.apply(x, y);
                let q = r.back(p.0, p.1);
                assert!((q.0 - x).abs() < 1e-5 && (q.1 - y).abs() < 1e-5, "{m:?}: ({x}, {y}) came back as {q:?}");
            }
        }
    }

    #[test]
    fn a_line_bends_at_the_guides() {
        let r = sliced(Affine { a: 2.0, d: 1.0, e: 200.0, f: 100.0, ..Affine::IDENTITY });
        let bends = r.bends((90.0, 100.0), (310.0, 100.0), (200.0, 100.0));
        assert_eq!(bends.len(), 2);
        assert!((bends[0].0 + 40.0).abs() < 1e-6 && (bends[1].0 - 40.0).abs() < 1e-6, "{bends:?}");
        assert!(r.bends((150.0, 100.0), (250.0, 100.0), (200.0, 100.0)).is_empty());
    }
}
