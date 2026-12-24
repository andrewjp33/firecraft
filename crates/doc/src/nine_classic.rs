//! 9-slice symbols as Fireworks CS draws them (Perspective symbols: Classic), measured in Fireworks
//! CS6 on 2026-12-20 (docs/behavior/symbols.md): paths are sliced point by point, but text keeps its
//! size and only moves, and a bitmap is sliced only if it reaches across the slices.

use firecraft_raster::nine::AxisMap;

use crate::element::{Bitmap, Element, ElementKind, Text};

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

    pub(crate) fn apply(&self, e: &mut Element) {
        let shift = match &mut e.kind {
            ElementKind::Path(p) => {
                p.map_points(|x| self.x.point(x, self.sliced), |y| self.y.point(y, self.sliced));
                return;
            }
            ElementKind::Group(children) => return children.iter_mut().for_each(|c| self.apply(c)),
            ElementKind::Masked { content, mask, cache, .. } => {
                content.iter_mut().for_each(|c| self.apply(c));
                self.apply(mask);
                if let Some(c) = cache {
                    self.apply(c);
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
        let across = |a: &Axis, from: f64, to: f64| from < a.guides().0 && to > a.guides().1;
        if across(&self.x, x0, x1) || across(&self.y, y0, y1) {
            let whole = |a: &Axis| AxisMap { nine: self.sliced, ..a.map };
            return Err((whole(&self.x), whole(&self.y)));
        }
        let (column, row) = (self.x.strip(x0, x1), self.y.strip(y0, y1));
        if (column != Strip::Middle || self.x.plain()) && (row != Strip::Middle || self.y.plain()) {
            return Ok((self.x.with_edge(column), self.y.with_edge(row)));
        }
        // Placed as the whole symbol is scaled; in a strip along an edge it doesn't grow across it.
        let side = |a: &Axis, strip: Strip, from: f64, to: f64| {
            let scale = if strip == Strip::Middle { a.scale } else { a.scale.min(1.0) };
            let at = from * a.scale;
            AxisMap { lo: from, hi: to, m1: 0.0, m2: 0.0, lo2: at, hi2: at + (to - from) * scale, nine: false }
        };
        Err((side(&self.x, column, x0, x1), side(&self.y, row, y0, y1)))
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
            slices(sx, sy, None).apply(&mut e);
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
            slices(sx, sy, None).apply(&mut e);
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
        // Across the symbol: sliced.
        // (Its top is between two pixels.)
        let (x, y, w, h) = at(2.0, 1.5, -236, -149, 471, 297);
        assert!(x == 0 && y.abs() <= 1 && w == 942 && h.abs_diff(446) <= 1, "{x} {y} {w} {h}");
    }
}
