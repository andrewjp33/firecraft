//! 9-slice symbols as Fireworks CS draws them (Perspective symbols: Classic), measured in Fireworks
//! CS6 on 2026-12-20 (docs/behavior/symbols.md): paths are sliced point by point, but text keeps its
//! size and only moves, and a bitmap is sliced only if it reaches across the slices.

use firecraft_raster::nine::AxisMap;
use firecraft_raster::transform::{Affine, Resample};
use firecraft_stroke::support::geom::Vec2;

use crate::RenderCtx;
use crate::element::{Attributes, BezierPoint, Bitmap, Contour, Element, ElementKind, Text};
use crate::pathops::bezier::CubicBez;
use crate::pathops::geom::quad_roots;

/// The strip of a symbol something is in, along one axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Strip {
    Low,
    Middle,
    High,
}

/// One axis: from symbol space to the symbol drawn at the instance's size.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Axis {
    /// The slices.
    map: AxisMap,
    /// The instance's stretch.
    scale: f64,
    /// The instance grew from its low (`false`) or high (`true`) edge, which is where it was when
    /// the symbol was placed: the middle's stretch then takes in the strip at that edge (though
    /// what is in the strip stays as it is).
    from_edge: Option<bool>,
}

impl Axis {
    /// `placed`: the edges where the instance was placed, less where they are now.
    pub(crate) fn new(map: AxisMap, scale: f64, placed: Option<(f64, f64)>) -> Self {
        let from_edge = placed.filter(|_| scale > 1.0).and_then(|(low, high)| {
            if low.abs() < 1.0 {
                Some(false)
            } else {
                (high.abs() < 1.0).then_some(true)
            }
        });
        Self { map, scale, from_edge }
    }

    pub(crate) fn grown_from(&self) -> Option<bool> {
        self.from_edge
    }

    fn guides(&self) -> (f64, f64) {
        (self.map.lo + self.map.m1, self.map.hi - self.map.m2)
    }

    fn strip(&self, from: f64, to: f64) -> Strip {
        let (low, high) = self.guides();
        if self.map.m1 > 0.0 && to <= low {
            Strip::Low
        } else if self.map.m2 > 0.0 && from >= high {
            Strip::High
        } else {
            Strip::Middle
        }
    }

    fn plain(&self) -> bool {
        (self.scale - 1.0).abs() < 1e-6
    }

    /// What reaches from `from` to `to`, scaled as the whole symbol is.
    fn scaled(&self, from: f64, to: f64) -> AxisMap {
        let (lo2, hi2) = (from * self.scale, to * self.scale);
        AxisMap { lo: from, hi: to, m1: 0.0, m2: 0.0, lo2, hi2, nine: false }
    }

    /// Where a path's point goes.
    fn point(&self, v: f64, sliced: bool) -> f64 {
        let m = &self.map;
        let (low, high) = self.guides();
        if !sliced {
            return v * self.scale;
        }
        match self.from_edge {
            Some(false) if v > low && v < high => m.lo2 + (v - m.lo) * (m.hi2 - m.m2 - m.lo2) / (high - m.lo),
            Some(true) if v > low && v < high => m.lo2 + m.m1 + (v - low) * (m.hi2 - m.lo2 - m.m1) / (m.hi - low),
            _ => m.apply(v),
        }
    }

    /// How far what is in `strip` moves, keeping its distance to the edge there.
    fn with_edge(&self, strip: Strip) -> f64 {
        match strip {
            Strip::High => self.map.hi2 - self.map.hi,
            _ => self.map.lo2 - self.map.lo,
        }
    }
}

/// Where `f`, a cubic's coordinate, crosses the `guides` between its ends, in order.
fn crossings(p: [f64; 4], guides: &[f64], f: impl Fn(f64) -> f64, out: &mut Vec<f64>) {
    // Between its turning points it goes one way.
    let [d0, d1, d2] = [p[1] - p[0], p[2] - p[1], p[3] - p[2]];
    let mut ends = vec![0.0, 1.0];
    ends.extend(quad_roots(d0 - 2.0 * d1 + d2, 2.0 * (d1 - d0), d0).into_iter().filter(|t| *t > 0.0 && *t < 1.0));
    ends.sort_by(f64::total_cmp);
    for (from, to) in ends.iter().zip(ends.iter().skip(1)) {
        for g in guides {
            let (mut a, mut b) = (*from, *to);
            let below = f(a) < *g;
            if (f(a) - g).abs() < 1e-7 || (f(b) - g).abs() < 1e-7 || below == (f(b) < *g) {
                continue;
            }
            for _ in 0..50 {
                let t = (a + b) / 2.0;
                if (f(t) < *g) == below { a = t } else { b = t }
            }
            out.push((a + b) / 2.0);
        }
    }
}

/// A contour's points mapped by slices, with more where it crosses the guides.
pub(crate) fn sliced_points(
    c: &Contour,
    (xs, ys): (&[f64], &[f64]),
    (fx, fy): (&dyn Fn(f64) -> f64, &dyn Fn(f64) -> f64),
) -> Vec<BezierPoint> {
    // How much its slice stretches what is at `v`.
    let slope = |f: &dyn Fn(f64) -> f64, v: f64, guides: &[f64]| {
        let room = guides.iter().map(|g| (v - g).abs()).fold(1.0, f64::min) / 2.0;
        if room > 1e-7 { (f(v + room) - f(v - room)) / (2.0 * room) } else { 1.0 }
    };
    let near = |v: f64, guides: &[f64]| guides.iter().copied().find(|g| (v - g).abs() < 1e-6).unwrap_or(v);
    let place = |x: f64, y: f64| BezierPoint { x: fx(near(x, xs)), y: fy(near(y, ys)), ..Default::default() };
    let mut out: Vec<BezierPoint> = Vec::with_capacity(c.points.len());
    let Some(first) = c.points.first() else { return out };
    let mut start = place(first.x, first.y);
    if !c.closed {
        // (An open one's outer handles do nothing.)
        let (px, py) = (fx(first.x + first.pred.0), fy(first.y + first.pred.1));
        start.pred = (px - start.x, py - start.y);
    }
    out.push(start);
    let count = c.points.len() - usize::from(!c.closed);
    for (i, (p, n)) in c.points.iter().zip(c.points.iter().cycle().skip(1)).take(count).enumerate() {
        let at = |p: &BezierPoint, by: (f64, f64)| Vec2::new(p.x + by.0, p.y + by.1);
        let s = CubicBez::new(at(p, (0.0, 0.0)), at(p, p.succ), at(n, n.pred), at(n, (0.0, 0.0)));
        let mut cuts = Vec::new();
        crossings([s.p0.x, s.p1.x, s.p2.x, s.p3.x], xs, |t| s.eval(t).x, &mut cuts);
        crossings([s.p0.y, s.p1.y, s.p2.y, s.p3.y], ys, |t| s.eval(t).y, &mut cuts);
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        cuts.push(1.0);
        let mut from = 0.0;
        for to in cuts {
            let q: CubicBez = s.subsegment(from, to);
            let mid = q.eval(0.5);
            let (kx, ky) = (slope(fx, mid.x, xs), slope(fy, mid.y, ys));
            let scaled = |x: f64, y: f64| (x * kx, y * ky);
            if let Some(last) = out.last_mut() {
                last.succ = scaled(q.p1.x - q.p0.x, q.p1.y - q.p0.y);
            }
            let pred = scaled(q.p2.x - q.p3.x, q.p2.y - q.p3.y);
            if c.closed && to == 1.0 && i + 1 == count {
                // Back at the first point.
                if let Some(p) = out.first_mut() {
                    p.pred = pred;
                }
            } else {
                out.push(BezierPoint { pred, ..place(q.p3.x, q.p3.y) });
            }
            from = to;
        }
    }
    if let (false, Some(end), Some(last)) = (c.closed, c.points.last(), out.last_mut()) {
        let (sx, sy) = (fx(end.x + end.succ.0), fy(end.y + end.succ.1));
        last.succ = (sx - last.x, sy - last.y);
    }
    out
}

/// A bitmap's place in whole pixels: its start rounded, its size rounded up.
fn whole(m: AxisMap) -> AxisMap {
    let lo2 = (m.lo2 + 0.5).floor();
    AxisMap { lo2, hi2: lo2 + (m.hi2 - m.lo2 - 1e-6).ceil().max(1.0), ..m }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Classic {
    x: Axis,
    y: Axis,
    /// Not smaller than its corners, else it is scaled plainly.
    sliced: bool,
}

impl Classic {
    pub(crate) fn new(x: Axis, y: Axis) -> Self {
        Self { x, y, sliced: x.map.nine && y.map.nine }
    }

    /// Whether the instance is as big as its symbol.
    pub(crate) fn plain(&self) -> bool {
        self.x.plain() && self.y.plain()
    }

    /// The whole symbol's scale, without slices.
    fn scale(&self, e: &mut Element) {
        let whole = Affine { a: self.x.scale, d: self.y.scale, ..Affine::IDENTITY };
        e.transform_attrs(&whole, Resample::Bilinear, Attributes::INSTANCE);
    }

    /// Map `e`. `open`: what draws an instance, for one that is sliced as if its objects were in the symbol:
    /// one directly in it, or in a mask there. Others, in groups and other symbols, are scaled as the
    /// whole symbol is (measured in Fireworks CS6 on 2026-12-31).
    pub(crate) fn apply(&self, e: &mut Element, open: Option<&RenderCtx>) {
        let shift = match &mut e.kind {
            ElementKind::Path(p) => {
                let guides = |a: &Axis| if self.sliced { vec![a.guides().0, a.guides().1] } else { Vec::new() };
                let maps = (|x| self.x.point(x, self.sliced), |y| self.y.point(y, self.sliced));
                p.slice_points((&guides(&self.x), &guides(&self.y)), maps.0, maps.1);
                return;
            }
            ElementKind::Instance { .. } => {
                let Some(ctx) = open else { return self.scale(e) };
                e.open_instance(ctx);
                return self.apply(e, None);
            }
            ElementKind::Group(children) => return children.iter_mut().for_each(|c| self.apply(c, None)),
            ElementKind::Masked { content, mask, cache, .. } => {
                // A mask is only sliced over a lone path or symbol, else scaled as the whole symbol is.
                let lone = matches!(
                    content.as_slice(),
                    [Element { kind: ElementKind::Path(_) | ElementKind::Instance { .. }, .. }]
                );
                content.iter_mut().for_each(|c| self.apply(c, open));
                match &mask.kind {
                    ElementKind::Path(_) if !lone => self.scale(mask),
                    ElementKind::Bitmap(b) if !lone => {
                        let (x, y) = (b.x as f64, b.y as f64);
                        let (w, h) = (f64::from(b.image.width()), f64::from(b.image.height()));
                        mask.map_nine(&whole(self.x.scaled(x, x + w)), &whole(self.y.scaled(y, y + h)));
                    }
                    _ => self.apply(mask, open),
                }
                if let Some(c) = cache {
                    self.apply(c, open);
                }
                return;
            }
            ElementKind::Text(t) => self.text(t),
            ElementKind::Bitmap(b) | ElementKind::Other { cached: Some(b), .. } => match self.bitmap(b) {
                Ok(by) => Some(by),
                Err((x, y)) => return e.map_nine(&x, &y),
            },
            _ => return,
        };
        match shift {
            Some((dx, dy)) => e.translate(dx, dy),
            None => e.visible = false,
        }
    }

    /// How far a text moves; `None`: it isn't drawn.
    fn text(&self, t: &Text) -> Option<(f64, f64)> {
        // From its first line's start, at the top of the font's size, to its last baseline (the block
        // reaches about a third of the size below that).
        let origin = t.anchor.map_or((t.rect.0, t.rect.1), |(x, y)| (x, y - t.size));
        let (x0, x1) = (t.rect.0, t.rect.2);
        let (y0, y1) = (origin.1, (origin.1 + t.size).max(t.rect.3 - 0.325 * t.size));
        let scaled = (origin.0 * (self.x.scale - 1.0), origin.1 * (self.y.scale - 1.0));
        // Above the upper guide only as a whole, below the lower one by its middle.
        let (column, middle) = (self.x.strip(x0, x1), (y0 + y1) / 2.0);
        let row = match (self.y.strip(y0, y1), self.y.strip(middle, middle)) {
            (Strip::Middle, Strip::Low) => Strip::Middle,
            (_, row) => row,
        };
        if (column != Strip::Middle || self.x.plain()) && (row != Strip::Middle || self.y.plain()) {
            // With its corner; across the guide above or below, its height there is scaled.
            let within = self.y.plain() || self.y.strip(y0, y1) == row;
            return Some((self.x.with_edge(column), if within { self.y.with_edge(row) } else { scaled.1 }));
        }
        if self.x.scale < 1.0 && !self.x.plain() {
            return None;
        }
        let picture = t.cached.as_ref().map_or((t.rect.0, t.rect.1), |b| (b.x as f64, b.y as f64));
        if (picture.0 <= self.x.map.lo || picture.1 <= self.y.map.lo) && !self.x.plain() {
            // One whose stored picture reaches the symbol's left or top edge goes to that corner.
            let dy = if self.y.scale > 1.0 && !self.y.plain() { self.y.map.lo2 - picture.1 } else { scaled.1 };
            return Some((self.x.map.lo2 - picture.0, dy));
        }
        Some(scaled)
    }

    /// How far a bitmap moves, or else how it is stretched.
    fn bitmap(&self, b: &Bitmap) -> Result<(f64, f64), (AxisMap, AxisMap)> {
        let (x0, y0) = (b.x as f64, b.y as f64);
        let (x1, y1) = (x0 + f64::from(b.image.width()), y0 + f64::from(b.image.height()));
        let (column, row) = (self.x.strip(x0, x1), self.y.strip(y0, y1));
        if (column != Strip::Middle || self.x.plain()) && (row != Strip::Middle || self.y.plain()) {
            return Ok((self.x.with_edge(column), self.y.with_edge(row)));
        }
        // Else its box is scaled as the whole symbol is, and it is sliced within that. In a strip along
        // an edge it doesn't grow across it, and stays at its outer side.
        let side = |a: &Axis, strip: Strip, from: f64, to: f64| {
            let (low, high) = a.guides();
            let all = a.scaled(from, to);
            match strip {
                Strip::Middle => {
                    let (m1, m2) = ((low - from).max(0.0), (to - high).max(0.0));
                    let fits = m1 + m2 <= all.hi2 - all.lo2;
                    fits.then_some(AxisMap { m1, m2, nine: m1 + m2 > 0.0, ..all })
                }
                _ if a.scale < 1.0 && !a.plain() => None,
                Strip::Low => Some(AxisMap { hi2: all.lo2 + to - from, ..all }),
                Strip::High => Some(AxisMap { lo2: all.hi2 - to + from, ..all }),
            }
        };
        let (x, y) = match (side(&self.x, column, x0, x1), side(&self.y, row, y0, y1)) {
            (Some(x), Some(y)) if self.sliced => (x, y),
            _ => (self.x.scaled(x0, x1), self.y.scaled(y0, y1)),
        };
        Err((whole(x), whole(y)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_raster::{Rgba, RgbaImage};

    /// 9slicesymbol.png's symbol at `sx`, `sy`: -236..235 x -149..148, guides -166, 161, -44, 50.
    fn slices(sx: f64, sy: f64, placed: Option<(f64, f64)>) -> Classic {
        let x = AxisMap::new(-236.0, 235.0, -166.0, 161.0, -236.0 * sx, 235.0 * sx);
        let y = AxisMap::new(-149.0, 148.0, -44.0, 50.0, -149.0 * sy, 148.0 * sy);
        Classic::new(Axis::new(x, sx, placed), Axis::new(y, sy, placed))
    }

    /// From the instance's top left corner, as measured.
    fn from_corner(sx: f64, sy: f64, x: f64, y: f64) -> (i64, i64) {
        ((x + 236.0 * sx).round() as i64, (y + 149.0 * sy).round() as i64)
    }

    #[test]
    fn paths_slice_as_in_fireworks_cs6() {
        let x = |c: &Classic, v: f64| (c.x.point(v, c.sliced) - c.x.map.lo2).round();
        // The middle square, 219 to 253 from the left, at 200%.
        let c = slices(2.0, 1.5, None);
        assert_eq!((x(&c, -17.0), x(&c, 17.0)), (434.0, 517.0));
        // Grown from the left edge: 479 to 553; from the right: 394 to 468. A corner's stays.
        let c = slices(2.0, 1.5, Some((0.4, 471.0)));
        assert_eq!((x(&c, -17.0), x(&c, 17.0), x(&c, -217.0)), (479.0, 553.0, 19.0));
        let c = slices(2.0, 1.5, Some((-471.0, 0.0)));
        assert_eq!((x(&c, -17.0), x(&c, 17.0)), (394.0, 468.0));
        // Not when it shrinks, nor when the edge has moved.
        assert!(slices(0.8, 0.8, Some((0.0, 94.0))).x.grown_from().is_none());
        assert!(slices(2.0, 1.5, Some((1.2, 471.0))).x.grown_from().is_none());
        // Smaller than its corners: plainly scaled both ways.
        let c = slices(0.5, 0.5, None);
        assert_eq!((x(&c, -217.0), x(&c, -183.0)), (10.0, 27.0));
    }

    /// Lines and curves bend at the guides, each piece stretched as its slice is.
    #[test]
    fn paths_are_cut_at_the_guides() {
        let map = |v: f64| if v <= 40.0 { v } else { 40.0 + (v - 40.0) * 3.0 };
        let same = |v: f64| v;
        let run = |points: Vec<BezierPoint>, closed: bool| {
            sliced_points(&Contour { points, closed }, (&[40.0, 500.0], &[]), (&map, &same))
        };
        let line = run(vec![BezierPoint::corner(0.0, 0.0), BezierPoint::corner(60.0, 30.0)], false);
        let at: Vec<(f64, f64)> = line.iter().map(|p| (p.x.round(), p.y.round())).collect();
        assert_eq!(at, [(0.0, 0.0), (40.0, 20.0), (100.0, 30.0)]);
        // Closed: a triangle crosses it twice, and ends where it began.
        let corners = [(0.0, 0.0), (80.0, 0.0), (0.0, 40.0)].map(|(x, y)| BezierPoint::corner(x, y));
        assert_eq!(run(corners.to_vec(), true).len(), 5);
        // A curve: every point of it is where its slice takes it.
        let p = |x, y, pred, succ| BezierPoint { x, y, pred, succ };
        let curve = vec![p(10.0, 0.0, (0.0, 0.0), (90.0, 0.0)), p(20.0, 60.0, (70.0, 0.0), (0.0, 0.0))];
        let at = |c: &[BezierPoint], t: f64| {
            let v = |p: &BezierPoint, o: (f64, f64)| Vec2::new(p.x + o.0, p.y + o.1);
            let (a, b) = (&c[0], &c[1]);
            CubicBez::new(v(a, (0.0, 0.0)), v(a, a.succ), v(b, b.pred), v(b, (0.0, 0.0))).eval(t)
        };
        let cut = run(curve.clone(), false);
        assert_eq!(cut.len(), 4);
        let shown: Vec<Vec2> = cut.windows(2).flat_map(|w| (0..=200).map(|i| at(w, f64::from(i) / 200.0))).collect();
        for i in 0..=20 {
            let q = at(&curve, f64::from(i) / 20.0);
            let off = shown.iter().map(|s| (s.x - map(q.x)).hypot(s.y - q.y)).fold(f64::MAX, f64::min);
            assert!(off < 1.0, "{i}: {off}");
        }
    }

    #[test]
    fn text_moves_but_keeps_its_size() {
        // The symbol's digits: the stored image at the column's and row's place, baselines at 21,
        // -79 and 121, 80 pixels high.
        let digit = |column: usize, row: usize, shift: (f64, f64)| {
            let left = [-215.0, -22.0, 170.0][column];
            let base = [-80.0, 20.0, 120.0][row];
            let image = RgbaImage::new(57, 121, Rgba::new(255, 0, 0, 255));
            let cached = Bitmap { x: left as i64 - 7, y: base as i64 - 81, image };
            let mut e = Element::new(ElementKind::Text(Text {
                runs: Vec::new(),
                rect: (left, base - 67.0, left + 44.5, base + 26.0),
                auto_kern: false,
                anti_alias: 0,
                cs_layout: true,
                cs_drawing: true,
                matrix: firecraft_raster::transform::Affine::IDENTITY,
                fill: None,
                stroke: None,
                orientation: 0,
                fill_over_stroke: false,
                auto_width: true,
                anchor: Some((left, base)),
                on_path: false,
                path: None,
                edited: false,
                baked_effects: false,
                text: "4".into(),
                font: "Arial".into(),
                size: 80.0,
                color: Rgba::new(255, 0, 0, 255),
                bold: false,
                italic: false,
                underline: false,
                cached: Some(cached),
            }));
            e.translate(shift.0, shift.1);
            e
        };
        // Where each digit's stored image lands at a size (its ink starts 9 right of and 25 below
        // it, give or take one).
        let at = |sx: f64, sy: f64, column: usize, row: usize, shift: (f64, f64)| {
            let mut e = digit(column, row, shift);
            slices(sx, sy, None).apply(&mut e, None);
            let ElementKind::Text(Text { cached: Some(b), .. }) = &e.kind else { panic!("a text") };
            assert_eq!((b.image.width(), b.image.height()), (57, 121), "its size stays");
            e.visible.then(|| from_corner(sx, sy, b.x as f64, b.y as f64))
        };
        let near = |got: Option<(i64, i64)>, want: (i64, i64)| {
            let (x, y) = got.expect("drawn");
            assert!((x - want.0).abs() <= 1 && (y - want.1).abs() <= 1, "{got:?}, Fireworks {want:?}");
        };
        // Corners: with the edge; the lower ones reach over the guide, so their height is scaled.
        near(at(2.0, 1.5, 2, 0, (0.0, 0.0)), (870, -12));
        near(at(2.0, 1.5, 0, 2, (0.0, 0.0)), (14, 282));
        near(at(2.0, 1.5, 0, 2, (0.0, 20.0)), (14, 357));
        // The others: scaled from the text's origin.
        near(at(2.0, 1.5, 1, 1, (0.0, 0.0)), (421, 133));
        near(at(2.0, 1.5, 0, 1, (0.0, 0.0)), (35, 133));
        // Over the top: to the left edge.
        near(at(2.0, 1.5, 1, 0, (0.0, 0.0)), (0, 0));
        near(at(2.0, 1.5, 1, 0, (0.0, 20.0)), (421, 13));
        near(at(2.0, 1.5, 0, 1, (-20.0, 20.0)), (0, 0));
        // Across the upper guide: not a corner's.
        near(at(2.0, 1.5, 0, 1, (0.0, -40.0)), (35, 73));
        // As wide as the symbol, the left column is in place with the rows unscaled.
        near(at(1.5, 1.0, 0, 1, (0.0, 0.0)), (14, 88));
        // Narrower, only the corners' are drawn.
        assert_eq!(at(0.8, 1.5, 1, 1, (0.0, 0.0)), None);
        assert!(at(0.8, 1.5, 0, 2, (0.0, 0.0)).is_some());
    }

    #[test]
    fn bitmaps_are_placed_by_their_slice() {
        let at = |sx: f64, sy: f64, x: i64, y: i64, w: u32, h: u32| {
            let mut e = Element::new(ElementKind::Bitmap(Bitmap { x, y, image: RgbaImage::new(w, h, Rgba::WHITE) }));
            slices(sx, sy, None).apply(&mut e, None);
            let ElementKind::Bitmap(b) = &e.kind else { panic!("a bitmap") };
            let (x, y) = from_corner(sx, sy, b.x as f64, b.y as f64);
            (x, y, b.image.width(), b.image.height())
        };
        // Corners keep their size.
        assert_eq!(at(2.0, 1.5, 190, 100, 30, 20), (897, 398, 30, 20));
        assert_eq!(at(0.8, 0.8, 190, 100, 30, 20), (332, 189, 30, 20));
        // Along an edge the symbol isn't stretched on: as a corner's.
        assert_eq!(at(1.5, 1.0, -225, 10, 36, 24), (11, 159, 36, 24));
        // Along an edge: longer, but no thicker.
        assert_eq!(at(2.0, 1.5, 0, -100, 40, 20), (472, 74, 80, 20));
        assert_eq!(at(0.8, 0.8, 0, -100, 40, 20), (189, 39, 32, 16));
        // The middle, also across one guide.
        assert_eq!(at(2.0, 1.5, 40, -20, 50, 36), (552, 194, 100, 54));
        assert_eq!(at(2.0, 1.5, -200, -10, 80, 20), (72, 209, 160, 30));
        // Along the right and lower edges it stays at the outer side.
        assert_eq!(at(2.0, 1.5, 190, -20, 30, 36), (882, 194, 30, 54));
        assert_eq!(at(2.0, 1.5, 0, 100, 40, 20), (472, 384, 80, 20));
        // Across the symbol: sliced.
        // (Its top is between two pixels.)
        let (x, y, w, h) = at(2.0, 1.5, -236, -149, 471, 297);
        assert!(x == 0 && y.abs() <= 1 && w == 942 && h.abs_diff(446) <= 1, "{x} {y} {w} {h}");
    }

    /// Measured on 2026-12-30 with a symbol of 240 x 160 about its middle, guides at 40 and 27 from it.
    #[test]
    fn bitmaps_are_sliced_within_their_own_boxes() {
        let classic = |sx: f64, sy: f64| {
            let x = AxisMap::new(-120.0, 120.0, -40.0, 40.0, -120.0 * sx, 120.0 * sx);
            let y = AxisMap::new(-80.0, 80.0, -27.0, 27.0, -80.0 * sy, 80.0 * sy);
            Classic::new(Axis::new(x, sx, None), Axis::new(y, sy, None))
        };
        let maps = |sx: f64, sy: f64, (x, y, w, h): (i64, i64, u32, u32)| {
            classic(sx, sy).bitmap(&Bitmap { x, y, image: RgbaImage::new(w, h, Rgba::WHITE) })
        };
        // Its first and last pixels' edges, and how much of it keeps its size at either end.
        let x_of = |sx: f64, sy: f64, b: (i64, i64, u32, u32)| {
            let (x, _) = maps(sx, sy, b).expect_err("mapped");
            (x.lo2.round() as i64, x.hi2.round() as i64, x.m1 as i64, x.m2 as i64)
        };
        // Across one guide, both, and past the symbol's edges.
        assert_eq!(x_of(1.6, 1.25, (-60, -10, 40, 20)), (-96, -32, 20, 0));
        assert_eq!(x_of(1.6, 1.25, (20, -10, 50, 20)), (32, 112, 0, 30));
        assert_eq!(x_of(1.6, 1.25, (-90, -10, 180, 20)), (-144, 144, 50, 50));
        assert_eq!(x_of(1.6, 1.25, (-125, -10, 250, 20)), (-200, 200, 85, 85));
        assert_eq!(x_of(0.75, 0.8, (20, -10, 50, 20)), (15, 53, 0, 30));
        // Along the left and right edges.
        assert_eq!(x_of(1.6, 1.25, (-110, -10, 40, 20)), (-176, -136, 0, 0));
        assert_eq!(x_of(1.6, 1.25, (60, -10, 40, 20)), (120, 160, 0, 0));
        // On whole pixels: the start rounded, the size rounded up.
        let y = maps(1.6, 1.25, (-20, -40, 40, 25)).expect_err("mapped").1;
        assert_eq!((y.lo2, y.hi2), (-50.0, -18.0));
        let y = maps(1.6, 1.25, (-20, -10, 40, 20)).expect_err("mapped").1;
        assert_eq!((y.lo2, y.hi2), (-12.0, 13.0));
        // Along the top, shrunk: not sliced either way.
        let (x, y) = maps(0.75, 0.8, (-120, -70, 240, 30)).expect_err("mapped");
        assert!(!x.nine && !y.nine && (y.lo2, y.hi2) == (-56.0, -32.0), "{x:?} {y:?}");
        // A corner's keeps its size, past the symbol's edge too.
        assert_eq!(maps(1.6, 1.25, (90, -100, 50, 40)).expect("moved"), (72.0, -20.0));
    }

    /// Fireworks CS6, 2026-12-30: over a lone path a bitmap mask is sliced, over anything else (a
    /// bitmap, two paths, a group) scaled as the whole symbol is.
    #[test]
    fn only_a_lone_paths_mask_is_sliced() {
        use crate::element::{MaskFlags, MaskMode};
        let picture = |x: i64| Bitmap { x, y: -149, image: RgbaImage::new(471, 297, Rgba::WHITE) };
        let shown = |content: Vec<Element>| {
            // Its columns' levels tell where they came from.
            let mut mask = picture(-236);
            for (i, p) in mask.image.pixels_mut().iter_mut().enumerate() {
                let v = (i % 471 / 2) as u8;
                *p = Rgba::new(v, v, v, 255);
            }
            let mut e = Element::new(ElementKind::Masked {
                content,
                mask: Box::new(Element::new(ElementKind::Bitmap(mask))),
                mode: MaskMode::Grayscale,
                cache: None,
                cache_key: 0,
                flags: MaskFlags::default(),
            });
            slices(2.0, 1.5, None).apply(&mut e, None);
            let ElementKind::Masked { mask, .. } = &e.kind else { panic!("a mask") };
            let ElementKind::Bitmap(b) = &mask.kind else { panic!("a bitmap") };
            assert_eq!((b.x, b.image.width()), (-472, 942));
            b.image.get(60, 200).map_or(0, |p| i64::from(p.r) * 2)
        };
        let path = || Element::new(ElementKind::Path(Default::default()));
        let bitmap = || Element::new(ElementKind::Bitmap(picture(-236)));
        assert!((58..=62).contains(&shown(vec![path()])), "in the left column: as it is");
        for content in [vec![bitmap()], vec![path(), path()], vec![Element::new(ElementKind::Group(vec![bitmap()]))]] {
            assert!((28..=32).contains(&shown(content)), "twice as wide");
        }
    }
}
