//! A texture scaled or turned with its object (Preferences > Scale textures, Numeric Transform's
//! Scale Textures): a FireCraft addition, off by default, as Fireworks only moves textures.
//!
//! The texture keeps its own tile and remembers the transform ([`Placement`]), so repeated
//! transforms never resample a resampled tile. Fireworks draws from the tile in the file: a saved
//! file carries the result drawn out over the object ([`Texture::baked`]), see
//! docs/behavior/strokes.md.

use firecraft_raster::transform::Affine;

use crate::element::Texture;

/// The largest baked tile's side, in pixels.
const MAX_BAKED: i64 = 4096;

/// Where a texture's tile lies: tile point `t` is drawn at the texture origin + `(a c; b d) t` +
/// `(e, f)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Placement {
    /// Usable: finite and not collapsed.
    pub fn is_valid(&self) -> bool {
        let det = self.a * self.d - self.b * self.c;
        [self.a, self.b, self.c, self.d, self.e, self.f].iter().all(|v| v.is_finite() && v.abs() < 1e7)
            && det.abs() > 1e-9
    }
}

/// Whether `m` changes sizes or directions (a move doesn't), which textures can follow.
/// Perspective they don't, as strokes and effects don't.
pub fn reshapes(m: &Affine) -> bool {
    m.is_affine() && crate::element::plain_move(m).is_none()
}

impl Texture {
    /// Transform the tile with its object. `origin`: the texture origin before; `to`: the one it
    /// gets. An unplaced texture is drawn from the whole pixel at or before its origin, so it
    /// starts from there and keeps its exact position.
    pub fn place(&mut self, m: &Affine, origin: (f64, f64), to: (f64, f64)) {
        let p = self.placement.unwrap_or(Placement {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            e: origin.0.floor() - origin.0,
            f: origin.1.floor() - origin.1,
        });
        let i = m.i;
        let lin = |x: f64, y: f64| ((m.a * x + m.c * y) / i, (m.b * x + m.d * y) / i);
        let ((a, b), (c, d)) = (lin(p.a, p.b), lin(p.c, p.d));
        let at = m.apply(origin.0 + p.e, origin.1 + p.f);
        let placed = Placement { a, b, c, d, e: at.0 - to.0, f: at.1 - to.1 };
        if placed.is_valid() {
            self.placement = Some(placed);
        }
    }

    /// The texture as chosen: its own tile at its own size.
    pub fn unplaced(&self) -> Texture {
        Texture { placement: None, ..self.clone() }
    }

    /// The tile drawn out for a texture origin at `origin`; `None` when it is just tiled.
    pub fn placed(&self, origin: (f64, f64)) -> Option<PlacedTexture<'_>> {
        let p = self.placement.filter(Placement::is_valid)?;
        let det = p.a * p.d - p.b * p.c;
        let inv = [p.d / det, -p.b / det, -p.c / det, p.a / det];
        // Shrunk, each pixel averages the part of the tile it covers.
        let steps = |x: f64, y: f64| (x.hypot(y) - 1e-6).ceil().clamp(1.0, 8.0) as u32;
        Some(PlacedTexture {
            mask: &self.mask,
            size: (i64::from(self.width), i64::from(self.height)),
            inv,
            at: (origin.0 + p.e, origin.1 + p.f),
            steps: (steps(inv[0], inv[1]), steps(inv[2], inv[3])),
        })
    }

    /// A placed texture as a plain one Fireworks can tile from the same origin, right over
    /// `region` (canvas pixels x, y, width, height: what the object draws): a whole number of
    /// repeats when they fall on whole pixels, else one tile covering the region.
    pub fn baked(&self, origin: (f64, f64), region: (i64, i64, i64, i64)) -> Option<Texture> {
        let (p, drawn) = (self.placement?, self.placed(origin)?);
        let (w, h) = (f64::from(self.width), f64::from(self.height));
        let whole = |v: f64| {
            let r = v.abs().round();
            ((v.abs() - r).abs() < 1e-6 && r >= 1.0 && r <= MAX_BAKED as f64).then_some(r as i64)
        };
        let zero = |v: f64| v.abs() < 1e-9;
        let repeat = if zero(p.b) && zero(p.c) {
            whole(p.a * w).zip(whole(p.d * h))
        } else if zero(p.a) && zero(p.d) {
            whole(p.c * h).zip(whole(p.b * w))
        } else {
            None
        };
        let area = (region.2.clamp(1, MAX_BAKED), region.3.clamp(1, MAX_BAKED));
        let (tw, th) = repeat.filter(|(a, b)| a * b <= area.0 * area.1).unwrap_or(area);
        let (ox, oy) = (origin.0.floor() as i64, origin.1.floor() as i64);
        let mut mask = vec![255u8; (tw * th) as usize];
        for y in region.1..region.1 + th {
            for x in region.0..region.0 + tw {
                let k = (y - oy).rem_euclid(th) * tw + (x - ox).rem_euclid(tw);
                if let Some(v) = mask.get_mut(k as usize) {
                    *v = drawn.value(x, y);
                }
            }
        }
        let mut out = Texture::new(self.name.clone(), tw as u32, th as u32, mask)?;
        out.display_name.clone_from(&self.display_name);
        Some(out)
    }
}

/// A placed texture, read per canvas pixel.
pub struct PlacedTexture<'a> {
    mask: &'a [u8],
    size: (i64, i64),
    /// Canvas to tile: (du/dx, dv/dx, du/dy, dv/dy).
    inv: [f64; 4],
    /// The canvas point of the tile's corner.
    at: (f64, f64),
    steps: (u32, u32),
}

impl PlacedTexture<'_> {
    /// The texture's value at canvas pixel (`x`, `y`): the tile between its pixel centres
    /// (bilinear), averaged over the pixel when shrunk.
    pub fn value(&self, x: i64, y: i64) -> u8 {
        let [ux, vx, uy, vy] = self.inv;
        let (nx, ny) = self.steps;
        let mut sum = 0.0;
        for j in 0..ny {
            let dy = y as f64 - self.at.1 + (f64::from(j) + 0.5) / f64::from(ny);
            for i in 0..nx {
                let dx = x as f64 - self.at.0 + (f64::from(i) + 0.5) / f64::from(nx);
                sum += self.tile(dx * ux + dy * uy - 0.5, dx * vx + dy * vy - 0.5);
            }
        }
        (sum / f64::from(nx * ny)).round().clamp(0.0, 255.0) as u8
    }

    /// The tile at (`u`, `v`) (pixel centres on whole numbers), repeating.
    fn tile(&self, u: f64, v: f64) -> f64 {
        let (u0, v0) = (u.floor(), v.floor());
        let (fu, fv) = (u - u0, v - v0);
        let (w, h) = self.size;
        let px = |du: i64, dv: i64| {
            let (a, b) = ((u0 as i64 + du).rem_euclid(w), (v0 as i64 + dv).rem_euclid(h));
            self.mask.get((b * w + a) as usize).map_or(255.0, |&t| f64::from(t))
        };
        let row = |dv: i64| px(0, dv) * (1.0 - fu) + px(1, dv) * fu;
        row(0) * (1.0 - fv) + row(1) * fv
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tile with every pixel different from its neighbours.
    fn tile(w: u32, h: u32) -> Texture {
        let mask = (0..w * h).map(|i| ((i * 37 + (i / w) * 91) % 251) as u8).collect();
        Texture::new("T", w, h, mask).unwrap_or_else(|| panic!("a texture"))
    }

    fn linear(a: f64, b: f64, c: f64, d: f64) -> Affine {
        Affine { a, b, c, d, ..Affine::IDENTITY }
    }

    fn plain(t: &Texture, origin: (f64, f64), x: i64, y: i64) -> u8 {
        let (w, h) = (i64::from(t.width), i64::from(t.height));
        let (u, v) = ((x - origin.0.floor() as i64).rem_euclid(w), (y - origin.1.floor() as i64).rem_euclid(h));
        t.mask[(v * w + u) as usize]
    }

    #[test]
    fn turns_flips_and_there_and_back_are_exact() {
        let t = tile(7, 5);
        let from = (10.4, 20.7);
        for m in [
            linear(0.0, 1.0, -1.0, 0.0),
            linear(-1.0, 0.0, 0.0, 1.0),
            linear(1.0, 0.0, 0.0, -1.0),
            linear(-1.0, 0.0, 0.0, -1.0),
        ] {
            let mut p = t.clone();
            let to = m.apply(from.0, from.1);
            p.place(&m, from, to);
            let d = p.placed(to).unwrap_or_else(|| panic!("placed"));
            for (x, y) in (0..40).flat_map(|y| (0..40).map(move |x| (x, y))) {
                // The pixel (x, y) covered, after the turn.
                let c = m.apply(x as f64 + 0.5, y as f64 + 0.5);
                assert_eq!(d.value(c.0.floor() as i64, c.1.floor() as i64), plain(&t, from, x, y));
            }
        }
        // Any scale and back: the tile itself again.
        let (there, back) = (linear(0.37, 0.0, 0.0, 2.9), linear(1.0 / 0.37, 0.0, 0.0, 1.0 / 2.9));
        let mut p = t.clone();
        let mid = there.apply(from.0, from.1);
        p.place(&there, from, mid);
        p.place(&back, mid, from);
        let d = p.placed(from).unwrap_or_else(|| panic!("placed"));
        for (x, y) in (-9..30).flat_map(|y| (-9..30).map(move |x| (x, y))) {
            assert_eq!(d.value(x, y), plain(&t, from, x, y));
        }
    }

    #[test]
    fn half_size_averages_and_stays_in_step() {
        // 50%: each pixel is the average of the 2 x 2 it covers, far from the origin too.
        let t = tile(8, 6);
        let mut p = t.clone();
        p.place(&linear(0.5, 0.0, 0.0, 0.5), (4.0, 6.0), (2.0, 3.0));
        let d = p.placed((2.0, 3.0)).unwrap_or_else(|| panic!("placed"));
        for (x, y) in (500..520).flat_map(|y| (900..920).map(move |x| (x, y))) {
            let sum: u32 = [(0, 0), (1, 0), (0, 1), (1, 1)]
                .iter()
                .map(|(i, j)| u32::from(plain(&t, (4.0, 6.0), 2 * x + i, 2 * y + j)))
                .sum();
            assert_eq!(d.value(x, y), (f64::from(sum) / 4.0).round() as u8);
        }
    }

    #[test]
    fn the_baked_tile_is_what_is_drawn() {
        let turn = linear(0.6, 0.8, -0.8, 0.6);
        for (m, size) in [
            // 8 x 6 at 200%: one repeat, 16 x 12.
            (linear(2.0, 0.0, 0.0, 2.0), Some((16, 12))),
            (linear(0.0, 2.0, -2.0, 0.0), Some((12, 16))),
            // 8 px at 37% is 2.96 px: drawn out over the object.
            (linear(0.37, 0.0, 0.0, 0.37), None),
            (turn, None),
        ] {
            let mut p = tile(8, 6);
            let to = (13.0, -4.0);
            p.place(&m, (3.3, 8.9), to);
            let region = (-20, 11, 90, 70);
            let b = p.baked(to, region).unwrap_or_else(|| panic!("baked"));
            assert_eq!((b.width, b.height), size.unwrap_or((90, 70)));
            assert_eq!(b.placement, None);
            let d = p.placed(to).unwrap_or_else(|| panic!("placed"));
            for y in region.1..region.1 + region.3 {
                for x in region.0..region.0 + region.2 {
                    assert_eq!(plain(&b, to, x, y), d.value(x, y), "{m:?} {x},{y}");
                }
            }
        }
    }
}
