//! Fireworks MX's Bevel and Emboss effect (`BevelType` 0-3: Inner Bevel, Outer Bevel, Raised
//! Emboss, Inset Emboss). BevelType 4 is the Glow, see `effects`.
//!
//! Fireworks MX's routines (addresses for reference), fitted and checked against Fireworks renders
//! (docs/behavior/bevel.md):
//!
//! - every pixel in the band (inside the object for Inner Bevel, outside it otherwise) gets the
//!   offset to its nearest edge pixel, spread outwards ring by ring (`0x5d9d10`), and its direction
//!   (integer atan2 with Fireworks' table, `0x5649f0`), put on a byte;
//! - edge shape (`0x5dcad0`): `s = profile(t) * SlopeMultiplier`, `t = d / width` (Outer:
//!   `1 - d / width`); |s| > 1 becomes 1/s; Inset Emboss and the Down button states negate it;
//! - lighting (`0x5dcbc0`): `a = LightAngle + n` (minus 180 when s < 0) in (-180, 180];
//!   highlight = 255 * max(0, 1 - |a|/90), shadow = 255 * max(0, |a|/120 - 1/2) (Emboss:
//!   max(0, |a|/90 - 1)), each rounded and then scaled by |s| * contrast (truncated);
//! - AngleSoftness (capped at 10) sums the offsets in a window of that radius (`0x5d9f90`) and
//!   softens the highlight and shadow maps by a triangle filter of half that radius; the shadow
//!   color then the highlight color are composited over the band;
//! - button states: Over adds HitBlendColor over the result, Down inverts and adds
//!   DownBlendColor, Over While Down inverts and adds HitBlendColor.

// Pixel and geometry math: indices come from image sizes and loop bounds, which
// clippy::indexing_slicing can't see, so it would flag nearly every line.
#![allow(clippy::indexing_slicing)]

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use crate::image::{Rgba, RgbaImage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BevelKind {
    Inner,
    Outer,
    RaisedEmboss,
    InsetEmboss,
}

impl BevelKind {
    fn emboss(self) -> bool {
        matches!(self, BevelKind::RaisedEmboss | BevelKind::InsetEmboss)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bevel {
    pub kind: BevelKind,
    pub width: f32,
    /// BevelContrast, 0..=100 (percent).
    pub contrast: f32,
    pub softness: f32,
    /// Degrees, counter-clockwise from the right (Fireworks' LightAngle).
    pub light_angle: f32,
    /// 0 Flat, 1 Smooth, 2 Sloped, 3 Frame 1, 4 Frame 2, 5 Ring, 6 Ruffle.
    pub slope: u8,
    pub multiplier: f32,
    /// 0 Up, 1 Over, 2 Down, 3 Over While Down.
    pub button: u8,
    pub hilite: Rgba,
    pub shadow: Rgba,
    /// Outer Bevel's band colour.
    pub outer_color: Rgba,
    /// Emboss: what shows in place of the object when `show_object` is off.
    pub face: Rgba,
    pub show_object: bool,
    pub hit_color: Rgba,
    pub down_color: Rgba,
}

impl Bevel {
    /// From the effect's parameters (BevelType 0-3).
    pub fn parse(p: &HashMap<String, String>) -> Option<Bevel> {
        let num = |k: &str, d: f32| {
            p.get(k)
                .and_then(|v| v.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(d)
        };
        let color = |k: &str, d: Rgba| p.get(k).and_then(|v| Rgba::from_hex(v)).unwrap_or(d);
        let kind = match num("BevelType", 0.0) as i32 {
            0 => BevelKind::Inner,
            1 => BevelKind::Outer,
            2 => BevelKind::RaisedEmboss,
            3 => BevelKind::InsetEmboss,
            _ => return None,
        };
        Some(Bevel {
            kind,
            width: num("BevelWidth", 10.0),
            contrast: num("BevelContrast", 75.0),
            softness: num("AngleSoftness", 3.0),
            light_angle: num("LightAngle", 135.0),
            slope: num("SlopeType", 0.0).clamp(0.0, 6.0) as u8,
            multiplier: num("SlopeMultiplier", 1.0),
            button: num("ButtonState", 0.0).clamp(0.0, 3.0) as u8,
            hilite: color("HiliteColor", Rgba::WHITE),
            shadow: color("ShadowColor", Rgba::BLACK),
            outer_color: color("OuterBevelColor", Rgba::new(0xdf, 0, 0, 255)),
            face: color("EmbossFaceColor", Rgba::TRANSPARENT),
            show_object: p.get("ShowObject").is_some_and(|v| v == "true" || v == "1"),
            hit_color: color("HitBlendColor", Rgba::new(255, 255, 255, 0x3f)),
            down_color: color("DownBlendColor", Rgba::new(0, 0, 0, 0x3f)),
        })
    }

    /// How far the effect draws outside the object: an Outer Bevel its width (Fireworks MX's
    /// copy of one 10 wide is 10 bigger all round), the others nothing.
    pub fn reach(&self) -> f32 {
        match self.kind {
            BevelKind::Inner => 0.0,
            _ => self.width.max(0.0),
        }
    }

    /// Pixels the effect may draw outside the object.
    pub fn margin(&self) -> f32 {
        match self.kind {
            BevelKind::Inner => 0.0,
            _ => self.width.max(0.0) + 2.0,
        }
    }

    /// Edge shape (Fireworks `0x5dcad0`) at `t` in 0..=1.
    pub fn profile(slope: u8, t: f64) -> f64 {
        match slope {
            0 => 1.0,
            1 => 1.0 - t,
            2 => t,
            3 => {
                if t > 0.65 {
                    -1.0
                } else {
                    1.0
                }
            }
            4 => {
                if t > 0.7 {
                    -1.0
                } else if t > 0.4 {
                    0.0
                } else {
                    1.0
                }
            }
            5 => (std::f64::consts::PI * t).cos(),
            _ => {
                let c = (std::f64::consts::PI * t * 3.0).cos();
                if t > 0.33333 && t < 0.66667 { -c } else { c }
            }
        }
    }

    /// Highlight and shadow alpha (0..=255) for a band pixel at distance `d` with normal `n`.
    /// Signed edge-shape value at distance `d` (Fireworks `0x5dcbc0`, before lighting).
    fn slope_at(&self, d: f64) -> f64 {
        let w = self.width.max(1.0) as f64;
        let t = (if self.kind == BevelKind::Outer {
            1.0 - d / w
        } else {
            d / w
        })
        .clamp(0.0, 1.0);
        // Embosses ignore the edge shape (measured).
        let mut s = if self.kind.emboss() {
            1.0
        } else {
            Self::profile(self.slope, t) * self.multiplier as f64
        };
        if self.kind == BevelKind::InsetEmboss {
            s = -s;
        }
        if self.button >= 2 {
            s = -s;
        }
        if s.abs() > 1.0 {
            s = 1.0 / s;
        }
        s
    }

    /// Highlight and shadow alpha (0..=255) for a surface tilted towards angle `n` (degrees,
    /// y-down) by `strength` (|s|; a negative slope is a normal turned by 180 degrees).
    fn light(&self, n: f64, strength: f64) -> (f32, f32) {
        let a = (self.light_angle.round() as f64 + n + 180.0).rem_euclid(360.0) - 180.0;
        let a = a.abs();
        let round = |x: f64| (x * 255.0).round();
        let hi = round((1.0 - a / 90.0).max(0.0));
        let sh = if self.kind.emboss() {
            round((a / 90.0 - 1.0).max(0.0))
        } else {
            round((a / 120.0 - 0.5).max(0.0))
        };
        let k = strength.min(1.0) * (self.contrast as f64 * 0.01);
        (
            (hi * k).trunc().clamp(0.0, 255.0) as f32,
            (sh * k).trunc().clamp(0.0, 255.0) as f32,
        )
    }

    /// Apply to the object's pixels in `img` (with room around the object for outer bands).
    pub fn apply(&self, img: &mut RgbaImage) {
        self.apply_with(img, crate::ColorMath::Classic);
    }

    /// Apply the bevel with a choice of colour-math precision.
    pub fn apply_with(&self, img: &mut RgbaImage, math: crate::ColorMath) {
        let (w, h) = (img.width() as usize, img.height() as usize);
        if w == 0 || h == 0 || self.width <= 0.0 {
            return;
        }
        // An Inner Bevel starts where the object's last visible pixels end, the others from its
        // fully opaque pixels (measured on anti-aliased curves).
        let least = if self.kind == BevelKind::Inner { 1 } else { 255 };
        let inside: Vec<bool> = img.pixels().iter().map(|p| p.a >= least).collect();
        if !inside.iter().any(|&b| b) {
            return;
        }
        let band = self.band(&inside, w, h);
        let (hi, sh) = self.shading(&band, w, h, math);
        let src = img.clone();
        for (i, p) in img.pixels_mut().iter_mut().enumerate() {
            let px = BandPixel {
                orig: src.pixels().get(i).copied().unwrap_or_default(),
                in_band: band.on.get(i).copied().unwrap_or(false),
                cover: band.cover.get(i).copied().unwrap_or(1.0),
                hi: hi.get(i).copied().unwrap_or(0.0),
                sh: sh.get(i).copied().unwrap_or(0.0),
            };
            *p = self.composite(&px);
        }
    }

    /// Band pixels with their distance, coverage and outward normal.
    fn band(&self, inside: &[bool], w: usize, h: usize) -> Band {
        let inner = self.kind == BevelKind::Inner;
        let mut b = Band {
            on: vec![false; w * h],
            dist: vec![0.0; w * h],
            cover: vec![0.0; w * h],
            normal: vec![0; w * h],
            away: vec![(0, 0); w * h],
        };
        // One pixel more all round: beyond the image there is no object.
        let (gw, gh) = (w + 2, h + 2);
        let mut object = vec![false; gw * gh];
        for y in 0..h {
            object[(y + 1) * gw + 1..][..w].copy_from_slice(&inside[y * w..][..w]);
        }
        let near = spread(&object, gw, gh, !inner, self.width.ceil() as usize);
        for y in 0..h {
            for x in 0..w {
                let (i, n) = (y * w + x, &near[(y + 1) * gw + x + 1]);
                if n.state != State::Filled {
                    continue;
                }
                let d = f64::from(n.d2).sqrt();
                // Anti-aliased at the end away from the edge (it shows in rounded corners).
                let c = (f64::from(self.width) + EDGE_AA - d).clamp(0.0, 1.0);
                // The way out of the object: towards the nearest edge for Inner, away from it
                // otherwise.
                let (away, normal) = if inner {
                    (n.to, n.angle)
                } else {
                    ((-n.to.0, -n.to.1), n.angle + 180)
                };
                b.on[i] = c > 0.0;
                b.dist[i] = d;
                b.cover[i] = c as f32;
                b.away[i] = away;
                b.normal[i] = normal.rem_euclid(360);
            }
        }
        b
    }

    /// Highlight and shadow alpha maps.
    fn shading(&self, b: &Band, w: usize, h: usize, math: crate::ColorMath) -> (Vec<f32>, Vec<f32>) {
        let soft = self.softness.min(10.0);
        let smoothed;
        let normal = if soft > 0.0 {
            smoothed = smooth_normals(b, w, h, soft.round() as i64);
            &smoothed
        } else {
            &b.normal
        };
        let mut hi = vec![0f32; w * h];
        let mut sh = vec![0f32; w * h];
        for i in 0..w * h {
            if !b.on[i] {
                continue;
            }
            let s = self.slope_at(b.dist[i]);
            // A negative edge shape faces the other way.
            let n = byte_direction(normal[i]) + if s < 0.0 { 180.0 } else { 0.0 };
            (hi[i], sh[i]) = self.light(n, s.abs());
        }
        // Bevels also soften their highlight and shadow by half the softness.
        if matches!(self.kind, BevelKind::Inner | BevelKind::Outer) {
            let radius = soft as usize / 2;
            hi = crate::effects::tent_plane(&hi, w as u32, h as u32, radius, math);
            sh = crate::effects::tent_plane(&sh, w as u32, h as u32, radius, math);
        }
        (hi, sh)
    }

    /// One output pixel. Inner Bevel shades the object; the others shade their band and put the
    /// object (or an Emboss's face in its place) on top, which shows at its anti-aliased edge.
    fn composite(&self, p: &BandPixel) -> Rgba {
        let orig = p.orig;
        // The shading over a color: the shadow, then the highlight.
        let shaded = |base: Rgba, scale: f32| -> Rgba {
            [(self.shadow, p.sh), (self.hilite, p.hi)]
                .into_iter()
                .fold(base, |base, (c, level)| {
                    let a = (level * scale).clamp(0.0, 255.0) * f32::from(c.a) / 255.0;
                    base.over(Rgba { a: 255, ..c }, a.round() as u8)
                })
        };
        let mut out = match self.kind {
            BevelKind::Inner | BevelKind::Outer if !p.in_band => orig,
            // Translucent pixels take more of the shading (it goes over what is there), but keep
            // their alpha.
            BevelKind::Inner => Rgba {
                a: orig.a,
                ..shaded(orig, p.cover)
            },
            BevelKind::Outer => {
                let band = Rgba {
                    a: (p.cover * f32::from(self.outer_color.a)).round() as u8,
                    ..self.outer_color
                };
                Rgba {
                    a: band.a,
                    ..shaded(band, 1.0)
                }
                .over(orig, 255)
            }
            BevelKind::RaisedEmboss | BevelKind::InsetEmboss => {
                // The shading itself, over nothing.
                let band = if p.in_band {
                    shaded(Rgba::TRANSPARENT, p.cover)
                } else {
                    Rgba::TRANSPARENT
                };
                if self.show_object {
                    band.over(orig, 255)
                } else {
                    // What the object covers is taken out, and its face put there.
                    let part = |a: u8, of: u8| (u32::from(a) * u32::from(of) / 255) as u8;
                    let left = Rgba {
                        a: part(band.a, 255 - orig.a),
                        ..band
                    };
                    let face = Rgba {
                        a: part(self.face.a, orig.a),
                        ..self.face
                    };
                    left.over(face, 255)
                }
            }
        };
        let overlay = match self.button {
            1 | 3 => Some(self.hit_color),
            2 => Some(self.down_color),
            _ => None,
        };
        if let (Some(c), true) = (overlay, out.a > 0) {
            let alpha = out.a;
            out = Rgba { a: 255, ..out }.over(Rgba { a: 255, ..c }, c.a);
            out.a = alpha;
        }
        out
    }
}

struct Band {
    on: Vec<bool>,
    dist: Vec<f64>,
    cover: Vec<f32>,
    /// The outward normal in whole degrees, 0..=359, y down.
    normal: Vec<i32>,
    /// The offset from the nearest pixel across the edge.
    away: Vec<(i32, i32)>,
}

/// AngleSoftness: every normal becomes the sum of those within `r` pixels that face its way (within
/// 90 degrees), so a stair-stepped edge reads as a straight one. The offsets go in at their full
/// length, so the pixels further from the edge count for more, times a weight that isn't the same
/// all round: `r + 1 - |max(dx, dy)|` (`0x5d9f90`; docs/behavior/bevel.md).
fn smooth_normals(b: &Band, w: usize, h: usize, r: i64) -> Vec<i32> {
    let (on, away, normal) = (&b.on[..], &b.away[..], &b.normal[..]);
    let (wi, hi) = (w as i64, h as i64);
    let mut out = vec![0; w * h];
    // Plain loops stay quick in unoptimized builds.
    let mut i = 0usize;
    while i < w * h {
        if on[i] {
            let (x, y) = ((i % w) as i64, (i / w) as i64);
            let own = normal[i];
            let (mut sx, mut sy) = (0i64, 0i64);
            let mut dy = (-r).max(-y);
            while dy <= r.min(hi - 1 - y) {
                let row = (y + dy) * wi + x;
                let mut dx = (-r).max(-x);
                while dx <= r.min(wi - 1 - x) {
                    let k = (row + dx) as usize;
                    if on[k] {
                        let turn = (own - normal[k]).abs();
                        if turn <= 90 || turn >= 270 {
                            let weight = r + 1 - dx.max(dy).abs();
                            sx += i64::from(away[k].0) * weight;
                            sy += i64::from(away[k].1) * weight;
                        }
                    }
                    dx += 1;
                }
                dy += 1;
            }
            out[i] = fw_angle(sx as i32, sy as i32).rem_euclid(360);
        }
        i += 1;
    }
    out
}

struct BandPixel {
    orig: Rgba,
    in_band: bool,
    cover: f32,
    hi: f32,
    sh: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// Not reached (yet).
    Empty,
    /// In the band: `to` leads to the nearest edge pixel.
    Filled,
    /// On the other side of the edge, right at it: what the band spreads from.
    Edge,
    /// On the other side, further in: never looked at.
    Beyond,
}

#[derive(Clone, Copy)]
struct Near {
    state: State,
    /// Squared distance to the nearest edge pixel.
    d2: i32,
    /// Offset to it.
    to: (i32, i32),
    /// Its direction in whole degrees.
    angle: i32,
}

/// The eight neighbors in the order Fireworks looks at them.
const AROUND: [(i32, i32); 8] = [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)];

/// Fireworks' offsets to the nearest edge pixel (`0x5d9d10`), up to `width` rings away: outside the
/// object if `out`, else inside it. The band grows ring by ring (whole pixels of distance), each in
/// reading order, and each pixel goes by the neighbors reached before it. So which of two edge
/// pixels as near wins, or whether they are averaged, hangs on that order.
fn spread(object: &[bool], w: usize, h: usize, out: bool, width: usize) -> Vec<Near> {
    let near = |i: usize, (dx, dy): (i32, i32)| -> Option<usize> {
        let (x, y) = ((i % w) as i32 + dx, (i / w) as i32 + dy);
        (x >= 0 && y >= 0 && x < w as i32 && y < h as i32).then(|| y as usize * w + x as usize)
    };
    let mut grid: Vec<Near> = (0..w * h)
        .map(|i| {
            let state = if object[i] != out {
                State::Empty
            } else if AROUND.iter().any(|&d| near(i, d).is_some_and(|k| object[k] != out)) {
                State::Edge
            } else {
                State::Beyond
            };
            Near {
                state,
                d2: 0,
                to: (0, 0),
                angle: 0,
            }
        })
        .collect();
    let mut rings: Vec<BinaryHeap<Reverse<usize>>> = vec![BinaryHeap::new(); width + 2];
    if let Some(first) = rings.first_mut() {
        first.extend((0..w * h).filter(|&i| grid[i].state == State::Edge).map(Reverse));
    }
    for ring in 0..width {
        while let Some(Reverse(i)) = rings[ring].pop() {
            for d in AROUND {
                let Some(k) = near(i, d).filter(|&k| grid[k].state == State::Empty) else {
                    continue;
                };
                let Some(n) = reach(&grid, AROUND.map(|d| near(k, d)), ring as i32 + 2) else {
                    continue;
                };
                grid[k] = n;
                let r = f64::from(n.d2).sqrt() as usize;
                // Fireworks goes over the image once a ring: one behind is passed over.
                if r > ring || (r == ring && k > i) {
                    rings[r].push(Reverse(k));
                }
            }
        }
    }
    grid
}

/// A pixel's offset to the edge by its neighbors' (`0x5d9990`), if it is nearer than `limit`.
fn reach(grid: &[Near], around: [Option<usize>; 8], limit: i32) -> Option<Near> {
    let (mut d2, mut to, mut sum, mut ties) = (i32::MAX, (0, 0), (0, 0), 0);
    for (k, (dx, dy)) in around.into_iter().zip(AROUND) {
        let Some(n) = k
            .map(|k| &grid[k])
            .filter(|n| matches!(n.state, State::Filled | State::Edge))
        else {
            continue;
        };
        let v = (n.to.0 + dx, n.to.1 + dy);
        let l2 = v.0 * v.0 + v.1 * v.1;
        if l2 < d2 {
            (d2, to, sum, ties) = (l2, v, v, 1);
        } else if l2 == d2 {
            sum = (sum.0 + v.0, sum.1 + v.1);
            ties += 1;
        }
    }
    if ties == 0 || d2 >= limit * limit {
        return None;
    }
    let mut angle = fw_angle(to.0, to.1).rem_euclid(360);
    let d = f64::from(d2).sqrt();
    // Two as near, within a right angle: the direction between them, at the same distance.
    if ties == 2 && f64::from(sum.0 * sum.0 + sum.1 * sum.1).sqrt() >= CORNER * d {
        angle = fw_angle(sum.0, sum.1).rem_euclid(360);
        let (sin, cos) = f64::from(angle).to_radians().sin_cos();
        to = ((cos * d).round() as i32, (sin * d).round() as i32);
    }
    Some(Near {
        state: State::Filled,
        d2,
        to,
        angle,
    })
}

/// How long the sum of two offsets must be, over their own length, to be taken instead: the square
/// root of 2 (a right angle between them), a hair less.
const CORNER: f64 = 1.414_213_56;

/// The bands' anti-aliased end: coverage = clamp(width + EDGE_AA - d, 0, 1).
const EDGE_AA: f64 = 1.0;

/// The direction Fireworks lights a normal by, in degrees: its whole degrees, 0..=359, put on a
/// byte, rounded down, of 256 to the circle (45 is 31 of them, 43.6 degrees; exact in every direction
/// round a single pixel, docs/behavior/bevel.md). That tilts straight edges by over a degree.
fn byte_direction(degrees: i32) -> f64 {
    f64::from(degrees * 255 / 359) * 360.0 / 256.0
}

/// Fireworks' integer atan2 in degrees for a y-down vector (`0x5649f0`): 0 = right, 90 = down;
/// a 16-segment linear table with rounding to whole degrees.
pub fn fw_angle(dx: i32, dy: i32) -> i32 {
    const BASE: [u32; 16] = [
        8388608, 68389542, 127926546, 186556858, 243877696, 299540828, 353261819, 404823782, 454076210,
        500929980, 545349835, 587345552, 626962845, 664274723, 699373771, 732365571,
    ];
    const SLOPE: [u32; 16] = [
        14649, 14535, 14314, 13994, 13590, 13115, 12588, 12025, 11439, 10845, 10253, 9672, 9109, 8569, 8055,
        7568,
    ];
    let atan = |num: u32, den: u32| -> i32 {
        if den == 0 {
            return 0;
        }
        let r = ((num & 0xffff) << 16) / (den & 0xffff).max(1);
        let (i, f) = ((r >> 12) as usize, r & 0xfff);
        let (b, s) = (
            BASE.get(i).copied().unwrap_or(0),
            SLOPE.get(i).copied().unwrap_or(0),
        );
        (s.wrapping_mul(f).wrapping_add(b) >> 24) as i32
    };
    if dy == 0 {
        return if dx < 0 { 180 } else { 0 };
    }
    if dx == 0 {
        return if dy < 0 { -90 } else { 90 };
    }
    let (mut ax, mut ay) = (dx.unsigned_abs(), dy.unsigned_abs());
    while (ax | ay) >= 0x7fff {
        ax >>= 1;
        ay >>= 1;
    }
    let mut a = if ax == ay {
        45
    } else if ax < ay {
        90 - atan(ax, ay)
    } else {
        atan(ay, ax)
    };
    if dx < 0 {
        a = 180 - a;
    }
    if dy < 0 {
        a = 360 - a;
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angle_table_matches_atan2() {
        for (dx, dy) in [
            (5, 0),
            (0, 5),
            (-5, 0),
            (0, -5),
            (3, 3),
            (-3, -3),
            (7, 2),
            (-2, 9),
        ] {
            let want = (dy as f64).atan2(dx as f64).to_degrees().rem_euclid(360.0);
            let got = (fw_angle(dx, dy) as f64).rem_euclid(360.0);
            assert!((got - want).abs() <= 0.6, "{dx},{dy}: {got} vs {want}");
        }
    }

    fn plain(kind: BevelKind, light: f32) -> Bevel {
        Bevel {
            kind,
            width: 10.0,
            contrast: 100.0,
            softness: 0.0,
            light_angle: light,
            slope: 0,
            multiplier: 1.0,
            button: 0,
            hilite: Rgba::WHITE,
            shadow: Rgba::BLACK,
            outer_color: Rgba::new(0xdf, 0, 0, 255),
            face: Rgba::TRANSPARENT,
            show_object: false,
            hit_color: Rgba::new(255, 255, 255, 0x3f),
            down_color: Rgba::new(0, 0, 0, 0x3f),
        }
    }

    fn square_bevel(kind: BevelKind, light: f32) -> RgbaImage {
        let mut img = RgbaImage::new(80, 80, Rgba::TRANSPARENT);
        for y in 10..70 {
            for x in 10..70 {
                img.set(x, y, Rgba::new(128, 128, 128, 255));
            }
        }
        plain(kind, light).apply(&mut img);
        img
    }

    /// Fireworks MX (bevel_angle_mx): a Raised Emboss 12 wide round one opaque pixel, lit from the
    /// right. Positive is highlight alpha, negative shadow alpha.
    #[test]
    fn normals_round_one_pixel_match_fireworks() {
        let shade = |softness: f32, x: i32, y: i32| {
            let mut img = RgbaImage::new(31, 31, Rgba::TRANSPARENT);
            img.set(15, 15, Rgba::BLACK);
            let b = Bevel {
                width: 12.0,
                softness,
                ..plain(BevelKind::RaisedEmboss, 0.0)
            };
            b.apply(&mut img);
            let p = img.get(i64::from(15 + x), i64::from(15 + y)).unwrap();
            if p.r > 127 { i32::from(p.a) } else { -i32::from(p.a) }
        };
        for (x, y, sharp, soft) in [
            (5, 0, 255, 240),
            (5, 5, 131, 131),
            (2, 1, 179, 195),
            (1, 0, 255, 212),
            (-1, 0, -251, -227),
            (0, 1, 3, -40),
            (0, -1, -4, -35),
        ] {
            for (softness, want) in [(0.0, sharp), (3.0, soft)] {
                let got = shade(softness, x, y);
                assert!((got - want).abs() <= 3, "({x},{y}) softness {softness}: {got}, not {want}");
            }
        }
    }

    /// Fireworks MX (bevel_curves_mx): along a 45 degree staircase below left of an object, every
    /// other pixel is as near to two steps and faces between them; above left of one, the step in
    /// its own row wins.
    #[test]
    fn a_staircase_takes_the_steps_as_fireworks_does() {
        let n = 30;
        let below: Vec<bool> = (0..n * n).map(|i| i % n >= i / n && i % n > 2).collect();
        let above: Vec<bool> = (0..n * n).map(|i| i % n + i / n >= n && i % n < n - 2).collect();
        let (below, above) = (spread(&below, n, n, true, 6), spread(&above, n, n, true, 6));
        let at = |g: &[Near], x: usize, y: usize| (g[y * n + x].d2, g[y * n + x].angle);
        assert_eq!(at(&below, 14, 15), (1, 315));
        assert_eq!(at(&below, 13, 16), (5, 315));
        assert_eq!(at(&above, 14, 15), (1, 0));
        assert_eq!(at(&above, 13, 14), (5, 27));
    }

    /// Fireworks MX (bevel_curves_mx): translucent pixels take more of the shading and keep
    /// their alpha.
    #[test]
    fn shading_goes_over_translucent_pixels() {
        let px = BandPixel {
            orig: Rgba::new(51, 102, 204, 95),
            in_band: true,
            cover: 1.0,
            hi: 93.0,
            sh: 0.0,
        };
        let near = |p: Rgba, q: [u8; 4]| {
            [p.r, p.g, p.b, p.a].iter().zip(q).all(|(a, b)| a.abs_diff(b) <= 2)
        };
        let p = plain(BevelKind::Inner, 0.0).composite(&px);
        assert!(near(p, [175, 195, 235, 95]), "{p:?}");
        let px = BandPixel {
            orig: Rgba::TRANSPARENT,
            cover: 0.343,
            hi: 188.0,
            ..px
        };
        let p = plain(BevelKind::Outer, 0.0).composite(&px);
        assert!(near(p, [251, 227, 227, 87]), "{p:?}");
    }

    /// Fireworks MX (oracle_bevel2): flat Inner Bevel, contrast 100, softness 0, #808080.
    #[test]
    fn inner_bevel_matches_fireworks() {
        let img = square_bevel(BevelKind::Inner, 135.0);
        let v = |x, y| img.get(x, y).unwrap().r;
        // Shadow sides are exact; lit sides within Fireworks' ~2 degree normal tilt.
        assert_eq!(v(69, 40), 48);
        assert!(v(40, 10).abs_diff(190) <= 3, "{}", v(40, 10));
        assert_eq!(v(40, 40), 128);
        let img = square_bevel(BevelKind::Inner, 0.0);
        assert_eq!(img.get(69, 40).unwrap().r, 255);
        assert!(img.get(10, 40).unwrap().r <= 3);
    }

    #[test]
    fn outer_bevel_draws_a_band_outside() {
        let img = square_bevel(BevelKind::Outer, 135.0);
        let p = img.get(5, 40).unwrap();
        assert_eq!(p.a, 255);
        assert!(p.r.abs_diff(239) <= 2, "{p:?}");
        assert_eq!(img.get(40, 40).unwrap().r, 128);
        assert!(img.get(74, 40).unwrap().r.abs_diff(84) <= 2);
    }
}
