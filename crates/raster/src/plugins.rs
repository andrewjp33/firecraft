//! Built-in versions of the plug-in filters bundled with Fireworks MX, the LE ("light") demo
//! editions of Alien Skin Eye Candy
//! 4000 LE (Bevel Boss, Motion Trail, Marble) and Splat LE (Edges).
//!
//! Clean-room: written from the plug-ins' documented parameters (their scripting dictionary:
//! names, keys and option values) and from renders, not from their code. Files keep the
//! original parameters (Photoshop scripting descriptors, `external_filter_key__XXXX`), so
//! documents still open with the real plug-ins in Fireworks.

// Pixel and geometry math: indices come from image sizes and loop bounds, which
// clippy::indexing_slicing can't see, so it would flag nearly every line.
#![allow(clippy::indexing_slicing)]

use std::collections::HashMap;

use crate::image::{Rgba, RgbaImage};

/// Bevel Boss's EffectMoaID (and the others).
pub const BEVEL_BOSS: &str = "{d810e821-f86b-11d0-656341346564694e}";
pub const MOTION_TRAIL: &str = "{d810e821-f86b-11d0-6563413465646d54}";
pub const MARBLE: &str = "{d810e821-f86b-11d0-6563413465646d41}";
pub const EDGES: &str = "{d810e821-f86b-11d0-7371473173676544}";

/// Plug-in parameters as stored: `external_filter_key__Wdth` or `..__0x466c2020` ('Fl  ').
pub struct Params<'a>(pub &'a HashMap<String, String>);

impl Params<'_> {
    fn raw(&self, code: &str) -> Option<&str> {
        let plain = format!("external_filter_key__{code}");
        let hex = format!(
            "external_filter_key__0x{}",
            code.bytes().map(|b| format!("{b:02x}")).collect::<String>()
        );
        self.0
            .get(&plain)
            .or_else(|| self.0.get(&hex))
            .map(String::as_str)
    }

    pub fn num(&self, code: &str, default: f32) -> f32 {
        self.raw(code)
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(default)
    }

    pub fn flag(&self, code: &str, default: bool) -> bool {
        self.raw(code).map_or(default, |v| v.trim() == "true")
    }

    /// A TEXT value: the first hex word decoded ("79.91 pixels", "RGB: ...", "Bevel: ...").
    pub fn text(&self, code: &str) -> Option<String> {
        let hex = self.raw(code)?.split_whitespace().next()?;
        let bytes: Option<Vec<u8>> = (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok())
            .collect();
        String::from_utf8(bytes?).ok()
    }

    /// An enumeration value (the second hex word, e.g. 'beT1').
    pub fn enumeration(&self, code: &str) -> Option<String> {
        let hex = self.raw(code)?.split_whitespace().nth(1)?.to_owned();
        let bytes: Option<Vec<u8>> = (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok())
            .collect();
        String::from_utf8(bytes?).ok()
    }

    /// "12.5 pixels" -> 12.5.
    pub fn pixels(&self, code: &str, default: f32) -> f32 {
        self.text(code)
            .and_then(|t| t.split_whitespace().next()?.parse::<f32>().ok())
            .unwrap_or(default)
    }

    /// "RGB: 100.0% 0.0% 0.0% (255 0 0)" -> the colour.
    pub fn color(&self, code: &str, default: Rgba) -> Rgba {
        let Some(t) = self.text(code) else { return default };
        let inner = t.split('(').nth(1).and_then(|s| s.split(')').next());
        let v: Vec<u8> = inner
            .map(|s| s.split_whitespace().filter_map(|n| n.parse().ok()).collect())
            .unwrap_or_default();
        match v.as_slice() {
            [r, g, b] => Rgba::new(*r, *g, *b, 255),
            _ => default,
        }
    }
}

/// Eye Candy 4000 Bevel Boss.
#[derive(Clone, Debug, PartialEq)]
pub struct BevelBoss {
    pub width: f32,
    /// Bevel Height Scale, 0..=100.
    pub height: f32,
    /// 0..=100.
    pub smoothness: f32,
    /// Bevel Placement: outside the marquee (the object) instead of inside.
    pub outside: bool,
    pub shade_interior: bool,
    /// Light direction (degrees, counter-clockwise from the right) and inclination (degrees
    /// above the surface).
    pub direction: f32,
    pub inclination: f32,
    /// Highlight Brightness and Highlight Size, 0..=100.
    pub brightness: f32,
    pub highlight_size: f32,
    pub highlight: Rgba,
    pub shadow: Rgba,
    /// Bevel Profile: (position from the edge 0..1, height 0..1) points.
    pub profile: Vec<(f32, f32)>,
    /// Per profile point: a sharp corner (the third number of each point in `BEvl`, 1) or smooth
    /// (0), as Eye Candy's profile editor marks them.
    pub profile_sharp: Vec<bool>,
    /// Darken Deep Areas, 0..=100.
    pub darken: f32,
}

impl BevelBoss {
    pub fn parse(p: &Params) -> BevelBoss {
        // "Bevel: 3/0.000 0.261 0/0.401 0.225 0/1.000 0.000 0": count, then x, y and sharp (1)
        // or smooth (0) per point.
        let points: Vec<(f32, f32, bool)> = p
            .text("BEvl")
            .and_then(|t| {
                let body = t.strip_prefix("Bevel:")?.trim().to_owned();
                let mut parts = body.split('/');
                parts.next()?;
                let pts: Vec<(f32, f32, bool)> = parts
                    .filter_map(|s| {
                        let mut n = s.split_whitespace();
                        let x = n.next()?.parse::<f32>().ok()?;
                        let y = n.next()?.parse::<f32>().ok()?;
                        let sharp = n.next().is_some_and(|f| f.trim() == "1");
                        Some((x, y, sharp))
                    })
                    .collect();
                (pts.len() >= 2).then_some(pts)
            })
            .unwrap_or_else(|| vec![(0.0, 0.0, false), (1.0, 1.0, false)]);
        let profile = points.iter().map(|&(x, y, _)| (x, y)).collect();
        let profile_sharp = points.iter().map(|&(_, _, s)| s).collect();
        BevelBoss {
            width: p.pixels("Wdth", 10.0),
            height: p.num("Cntr", 50.0),
            smoothness: p.num("Smth", 50.0),
            outside: p.enumeration("bvlS").is_some_and(|e| e == "beT1"),
            shade_interior: p.flag("Fl  ", true),
            direction: p.num("Drct", 135.0),
            inclination: p.num("INcl", 45.0),
            brightness: p.num("Brgh", 100.0),
            highlight_size: p.num("Shrp", 25.0),
            highlight: p.color("Clr ", Rgba::WHITE),
            shadow: p.color("sdwC", Rgba::BLACK),
            profile,
            profile_sharp,
            darken: p.num("Drkn", 0.0),
        }
    }

    pub fn margin(&self) -> f32 {
        if self.outside {
            self.width.max(0.0) + 2.0
        } else {
            0.0
        }
    }

    /// The profile height (0..1) at `t` (1 = the object's edge, 0 = the inner end of the
    /// bevel, as measured). The curve is split at sharp points; each piece is the polynomial
    /// through its points (two: a straight line, three: the parabola). Measured on
    /// `rect_bevel_probe` under Wine (tilt within about 1 degree for 3-, 4- and 5-point smooth
    /// profiles, where splines were 3-20 degrees off; sharp points give straight pieces), and
    /// eye2.png / eye3_groove.png. Heights stay within 0..1.
    fn profile_at(&self, t: f32) -> f32 {
        let p = &self.profile;
        let t = t.clamp(0.0, 1.0);
        let n = p.len();
        if n == 0 {
            return 0.0;
        }
        // The piece holding t: from the last sharp point at or before t to the next one after.
        let sharp = |i: usize| i == 0 || i == n - 1 || self.profile_sharp.get(i).copied().unwrap_or(false);
        let k = p.iter().position(|q| q.0 >= t).unwrap_or(n - 1).max(1);
        let start = (0..k).rev().find(|&i| sharp(i)).unwrap_or(0);
        let end = (k..n).find(|&i| sharp(i)).unwrap_or(n - 1);
        let piece = p.get(start..=end).unwrap_or(p);
        piece
            .iter()
            .enumerate()
            .map(|(i, pi)| {
                let l: f32 = piece
                    .iter()
                    .enumerate()
                    .filter(|&(j, _)| j != i)
                    .map(|(_, pj)| (t - pj.0) / (pi.0 - pj.0))
                    .product();
                l * pi.1
            })
            .sum::<f32>()
            // Within the profile graph: eye3_groove.png's centre stays flat where the parabola
            // through (0.194, 1), (0.306, 0.021), (0.568, 0.021) dips below 0.
            .clamp(0.0, 1.0)
    }

    /// Bevel Placement inside: as Eye Candy computes it ([`apply_inside`](Self::apply_inside)).
    /// Outside: fitted to Fireworks MX renders (docs/behavior/plugins.md,
    /// crates/io/examples/bevel_probe.rs on Windows): the object is its pixels at least half
    /// opaque; height = profile(x) × width × (0.3 + Height Scale/100), x = 0 at the edge and 1 at
    /// `width` out, smoothed by a Gaussian of 5.25 × Smoothness/100 px; the rim is the Shadow
    /// Color at alpha 1 − lit with the Highlight Color at alpha k over it, painted over the
    /// (usually transparent) pixels; highlight = cos(angle(n, H))^e × Brightness, H halfway
    /// between the light and the viewer, e = 13 + 78 (1 − Size)^0.56.
    pub fn apply(&self, img: &mut RgbaImage) {
        let (w, h) = (img.width() as usize, img.height() as usize);
        if w == 0 || h == 0 || self.width <= 0.0 {
            return;
        }
        if !self.outside {
            self.apply_inside(img);
            return;
        }
        let inside: Vec<bool> = img.pixels().iter().map(|p| p.a >= 128).collect();
        if !inside.iter().any(|&b| b) {
            return;
        }
        let bw = self.width as f64;
        // Measured on rect_bevel_probe (straight profile, Height 10/25/50): the drop over the
        // bevel is width x (0.3 + Height Scale/100) (slopes 0.40, 0.55, 0.80), so even Height 0
        // bevels.
        let scale = bw * (0.3 + self.height as f64 / 100.0);
        let near = crate::bevel::nearest_seed(
            &if self.outside {
                inside.clone()
            } else {
                inside.iter().map(|&b| !b).collect::<Vec<_>>()
            },
            w,
            h,
            !self.outside,
        );
        // Inside, each pixel's distance to the edge is measured to the anti-aliased edge near its
        // nearest outside pixel: along that pixel's alpha gradient, Gustavson's coverage-to-offset
        // (EDTAA) gives the edge's line, and the pixel's perpendicular distance to that line is
        // used. Distances to pixel centres stepped by up to a third of a pixel around large
        // curves and drew radial streaks on eye2.png's dome; this keeps them within 0.07.
        let alpha = |x: i64, y: i64| img.get(x, y).map(|p| p.a as f64 / 255.0).unwrap_or(0.0);
        let dist: Vec<f64> = (0..w * h)
            .map(|i| {
                let (dx, dy) = near.get(i).copied().unwrap_or((0, 0));
                let d = ((dx * dx + dy * dy) as f64).sqrt();
                if self.outside || !inside.get(i).copied().unwrap_or(false) {
                    return d;
                }
                let (sx, sy) = ((i % w) as i64 + dx as i64, (i / w) as i64 + dy as i64);
                edge_line_distance(&alpha, sx, sy, dx as f64, dy as f64).unwrap_or(d)
            })
            .collect();
        // Height field and the region the bevel covers.
        let mut height = vec![0f64; w * h];
        let mut region = vec![false; w * h];
        for i in 0..w * h {
            let ins = inside.get(i).copied().unwrap_or(false);
            let d = dist.get(i).copied().unwrap_or(0.0);
            // x: 1 at the object's edge, 0 at `width` inside (Outside: 0 at the edge, 1 out).
            let (on, x) = if self.outside {
                (ins || d <= bw, if ins { 0.0 } else { d / bw })
            } else {
                (ins, 1.0 - (d / bw).min(1.0))
            };
            if let (Some(hh), Some(r)) = (height.get_mut(i), region.get_mut(i)) {
                *r = on;
                *hh = self.profile_at(x as f32) as f64 * scale;
            }
        }
        if !self.outside {
            // Inside, the fainter pixels beyond the half-opaque edge are shaded too (at the
            // edge's height before smoothing).
            for (r, p) in region.iter_mut().zip(img.pixels()) {
                *r = p.a > 0;
            }
        }
        let sigma = 5.25 * self.smoothness as f64 / 100.0;
        if sigma > 0.3 {
            // Smooth within the region only (normalised), so outside pixels don't pull it down.
            let mask: Vec<f64> = region.iter().map(|&r| if r { 1.0 } else { 0.0 }).collect();
            let weighted: Vec<f64> = height.iter().zip(&mask).map(|(h, m)| h * m).collect();
            let (num, den) = (
                crate::bevel::gaussian_plane(&weighted, w, h, sigma),
                crate::bevel::gaussian_plane(&mask, w, h, sigma),
            );
            for (i, hh) in height.iter_mut().enumerate() {
                let d = den.get(i).copied().unwrap_or(0.0);
                if d > 1e-6 {
                    *hh = num.get(i).copied().unwrap_or(0.0) / d;
                }
            }
        }
        let (az, el) = (
            (self.direction as f64).to_radians(),
            (self.inclination as f64).to_radians(),
        );
        let light = (el.cos() * az.cos(), -el.cos() * az.sin(), el.sin());
        let half = {
            let (x, y, z) = (light.0, light.1, light.2 + 1.0);
            let l = (x * x + y * y + z * z).sqrt().max(1e-9);
            (x / l, y / l, z / l)
        };
        // Highlight: cos(angle(n, H))^e, e = 13 + 78 (1 - Size)^0.56 (fitted on bevel_probe2's cones
        // under Wine: 85, 79, 66, 49, 13 at Size 10, 25, 50, 75, 100).
        let size = (self.highlight_size as f64 / 100.0).clamp(0.0, 1.0);
        let shine = 13.0 + 78.0 * (1.0 - size).powf(0.56);
        let flat = light.2.max(1e-3);
        let src = img.clone();
        let at = |x: i64, y: i64| -> f64 {
            let (x, y) = (x.clamp(0, w as i64 - 1), y.clamp(0, h as i64 - 1));
            height.get(y as usize * w + x as usize).copied().unwrap_or(0.0)
        };
        for y in 0..h as i64 {
            for x in 0..w as i64 {
                let i = y as usize * w + x as usize;
                if !region.get(i).copied().unwrap_or(false) {
                    continue;
                }
                let (gx, gy) = (
                    (at(x + 1, y) - at(x - 1, y)) / 2.0,
                    (at(x, y + 1) - at(x, y - 1)) / 2.0,
                );
                let n = {
                    let l = (gx * gx + gy * gy + 1.0).sqrt();
                    (-gx / l, -gy / l, 1.0 / l)
                };
                let mut diffuse = (n.0 * light.0 + n.1 * light.1 + n.2 * light.2).max(0.0);
                if !self.shade_interior {
                    diffuse = (diffuse / flat).min(1.0);
                }
                let spec = (n.0 * half.0 + n.1 * half.1 + n.2 * half.2).max(0.0).powf(shine)
                    * (self.brightness as f64 / 100.0);
                let p = src.pixels().get(i).copied().unwrap_or_default();
                let deep = (self.darken as f64 / 100.0)
                    * (1.0 - height.get(i).copied().unwrap_or(0.0) / scale.max(1e-6)).clamp(0.0, 1.0)
                    * 0.5;
                let lit = (diffuse * (1.0 - deep)).clamp(0.0, 1.0);
                let k = spec.min(1.0);
                let q = if self.outside && !inside.get(i).copied().unwrap_or(false) {
                    // Measured (bevel_probe on Windows): outside the object the rim is the
                    // Shadow Color at alpha 1 - lit with the Highlight Color at alpha k over it,
                    // painted over the pixel (transparent ones stay see-through where neither
                    // shows; their stored colour doesn't matter).
                    over_f(over_f(p, self.shadow, 1.0 - lit), self.highlight, k)
                } else {
                    // Inside, a semi-transparent pixel's colour is first scaled by
                    // a / (a + 0.2 (1 - a)) (measured on soft_bevel_probe, Windows: 0.42 at alpha
                    // 33, 0.80 at 112, 0.90 at 160, 0.97 at 224). In f64, rounded once.
                    let dim = if p.a < 255 && !self.outside {
                        let a = p.a as f64 / 255.0;
                        a / (a + 0.2 * (1.0 - a))
                    } else {
                        1.0
                    };
                    let (s, hl) = (self.shadow, self.highlight);
                    let ch = |sc: u8, pc: u8, hc: u8| {
                        let base = sc as f64 + (pc as f64 * dim - sc as f64) * lit;
                        (base + (hc as f64 - base) * k).round().clamp(0.0, 255.0) as u8
                    };
                    Rgba::new(ch(s.r, p.r, hl.r), ch(s.g, p.g, hl.g), ch(s.b, p.b, hl.b), p.a)
                };
                if let Some(o) = img.pixels_mut().get_mut(i) {
                    *o = q;
                }
            }
        }
    }
}

impl BevelBoss {
    /// Bevel Placement inside the marquee with Shade Interior, as Eye Candy 4000 computes it
    /// (read from the plug-in, docs/behavior/plugins.md):
    /// - heights: pixels more than half opaque at distance d from the outline
    ///   ([`crate::splat::propagated_distance`]) get (profile(1 − d/W) − profile(1)) × k × W, k = 0.3 +
    ///   Height Scale / 100, W the width (flat at profile(0) beyond W); the rest 0;
    /// - smoothed by a Gaussian exp(−(2i / (r + 1))²), r = Smoothness / 5;
    /// - the slope is the central difference; n = (−gx, −gy, 1) normalised; light L =
    ///   (cos Direction cos Inclination, −sin Direction cos Inclination, sin Inclination);
    /// - the Shadow Color is laid over the pixel at Darken/100 × (1 − profile) and at 1 − n·L
    ///   (fully where n·L ≤ 0), then the Highlight Color at Brightness/100 × r_z^e, r_z the
    ///   reflected light's height (2 (n·L) n_z − L_z) and e = 3 + 2 √(100 − Highlight Size);
    ///   "over" with the pixel's alpha, which is then restored.
    fn apply_inside(&self, img: &mut RgbaImage) {
        let (w, h) = (img.width() as usize, img.height() as usize);
        let alpha: Vec<u8> = img.pixels().iter().map(|p| p.a).collect();
        let bw = self.width as f64;
        let dist = crate::splat::propagated_distance(&alpha, w, h, bw + 1.0);
        let scale = (0.3 + self.height as f64 / 100.0) * bw;
        let edge = self.profile_at(1.0) as f64;
        let flat = self.profile_at(0.0) as f64;
        // The profile value per pixel (for Darken), the height and how much of the lighting
        // shows (everything with Shade Interior; otherwise the band, fading over its first and
        // last pixel).
        let mut prof = vec![edge; w * h];
        let mut height = vec![0.0f64; w * h];
        let mut shown = vec![if self.shade_interior { 1.0 } else { 0.0 }; w * h];
        for i in 0..w * h {
            let object = alpha.get(i).copied().unwrap_or(0) > 127;
            if !object {
                continue;
            }
            let d = dist.get(i).copied().unwrap_or(f64::INFINITY);
            if !self.shade_interior
                && d <= bw
                && let Some(m) = shown.get_mut(i)
            {
                *m = d.min(1.0).min((bw - d).min(1.0)).max(0.0);
            }
            let v = if d <= bw { self.profile_at((1.0 - d / bw) as f32) as f64 } else { flat };
            if let (Some(p), Some(hh)) = (prof.get_mut(i), height.get_mut(i)) {
                *p = v;
                *hh = (v - edge) * scale;
            }
        }
        if self.smoothness > 0.0 {
            let r = 0.2 * self.smoothness as f64;
            height = eye_candy_blur(&height, w, h, r);
        }
        let (az, el) = ((self.direction as f64).to_radians(), (self.inclination as f64).to_radians());
        let light = (az.cos() * el.cos(), -az.sin() * el.cos(), el.sin());
        let shine = 3.0 + 2.0 * (100.0 - self.highlight_size as f64).max(0.0).sqrt();
        let bright = self.brightness as f64 / 100.0;
        let darken = self.darken as f64 / 100.0;
        let at = |x: i64, y: i64| -> f64 {
            if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                0.0
            } else {
                height.get(y as usize * w + x as usize).copied().unwrap_or(0.0)
            }
        };
        let (sh, hl) = (self.shadow, self.highlight);
        for (i, p) in img.pixels_mut().iter_mut().enumerate() {
            if p.a == 0 {
                continue;
            }
            let m = shown.get(i).copied().unwrap_or(0.0);
            if m <= 0.0 {
                continue;
            }
            let (x, y) = ((i % w) as i64, (i / w) as i64);
            let gx = (at(x + 1, y) - at(x - 1, y)) * 0.5;
            let gy = (at(x, y + 1) - at(x, y - 1)) * 0.5;
            let mut c = [p.r as f64, p.g as f64, p.b as f64];
            let mut a = p.a as f64;
            let mut over = |col: Rgba, alpha: f64| {
                let rest = a * (255.0 - alpha) / 255.0;
                let na = alpha + rest;
                if na > 0.0 {
                    for (v, k) in c.iter_mut().zip([col.r, col.g, col.b]) {
                        *v = (k as f64 * alpha + *v * rest) / na;
                    }
                }
                a = na;
            };
            let num = -gx * light.0 - gy * light.1 + light.2;
            if num <= 0.0 {
                over(sh, 255.0 * m);
            } else {
                let deep = darken * (1.0 - prof.get(i).copied().unwrap_or(edge));
                if deep != 0.0 {
                    over(sh, deep * 255.0 * m);
                }
                let q = 1.0 + gx * gx + gy * gy;
                over(sh, (1.0 - num / q.sqrt()) * 255.0 * m);
                let rz = 2.0 * num / q - light.2;
                if rz > 0.0 {
                    over(hl, rz.powf(shine) * bright * 255.0 * m);
                }
            }
            let b = |v: f64| (v + 0.5).floor().clamp(0.0, 255.0) as u8;
            *p = Rgba::new(b(c[0]), b(c[1]), b(c[2]), p.a);
        }
    }
}

/// Eye Candy's smoothing: a Gaussian exp(−(2i / (r + 1))²) along rows, then columns, zero
/// beyond the image.
fn eye_candy_blur(src: &[f64], w: usize, h: usize, r: f64) -> Vec<f64> {
    let c = 2.0 / (r + 1.0);
    let reach = ((r + 1.0) * 2.0).ceil() as usize + 1;
    let kernel: Vec<f64> = (0..=2 * reach)
        .map(|i| {
            let t = (i as f64 - reach as f64) * c;
            (-t * t).exp()
        })
        .collect();
    let total: f64 = kernel.iter().sum();
    let kernel: Vec<f64> = kernel.iter().map(|k| k / total).collect();
    let pass = |data: &[f64], len: usize, count: usize, stride: usize, step: usize| -> Vec<f64> {
        let mut out = vec![0.0; data.len()];
        for line in 0..count {
            for t in 0..len {
                let mut acc = 0.0;
                for (j, k) in kernel.iter().enumerate() {
                    let s = t as i64 + j as i64 - reach as i64;
                    if s >= 0 && (s as usize) < len {
                        acc += k * data.get(line * stride + s as usize * step).copied().unwrap_or(0.0);
                    }
                }
                if let Some(o) = out.get_mut(line * stride + t * step) {
                    *o = acc;
                }
            }
        }
        out
    };
    let rows = pass(src, w, h, w, 1);
    pass(&rows, h, w, 1, w)
}

/// Distance from a pixel to the anti-aliased edge through its nearest outside pixel `(sx, sy)`,
/// `(dx, dy)` from the pixel to it: the edge's normal from the Sobel gradient of alpha there, its
/// offset from that pixel's centre from its coverage (Gustavson's EDTAA `edgedf`), and the
/// perpendicular distance to that line. `None` where alpha has no gradient.
fn edge_line_distance(alpha: &impl Fn(i64, i64) -> f64, sx: i64, sy: i64, dx: f64, dy: f64) -> Option<f64> {
    let gx = (alpha(sx + 1, sy - 1) + 2.0 * alpha(sx + 1, sy) + alpha(sx + 1, sy + 1))
        - (alpha(sx - 1, sy - 1) + 2.0 * alpha(sx - 1, sy) + alpha(sx - 1, sy + 1));
    let gy = (alpha(sx - 1, sy + 1) + 2.0 * alpha(sx, sy + 1) + alpha(sx + 1, sy + 1))
        - (alpha(sx - 1, sy - 1) + 2.0 * alpha(sx, sy - 1) + alpha(sx + 1, sy - 1));
    let gl = gx.hypot(gy);
    // Only at a real edge: a hard or anti-aliased one gives about 4, a soft alpha ramp far less
    // (and its noise would steer the normal).
    if gl < 1.0 {
        return None;
    }
    let (nx, ny) = (gx / gl, gy / gl);
    let a = alpha(sx, sy);
    let (mut ax, mut ay) = (nx.abs(), ny.abs());
    if ax < ay {
        std::mem::swap(&mut ax, &mut ay);
    }
    let off = if ay < 1e-9 {
        0.5 - a
    } else {
        let a1 = 0.5 * ay / ax;
        if a < a1 {
            0.5 * (ax + ay) - (2.0 * ax * ay * a).sqrt()
        } else if a < 1.0 - a1 {
            (0.5 - a) * ax
        } else {
            -0.5 * (ax + ay) + (2.0 * ax * ay * (1.0 - a)).sqrt()
        }
    };
    let (ex, ey) = (dx + nx * off, dy + ny * off);
    Some((ex * nx + ey * ny).abs())
}

/// `colour` (opaque) at `alpha` 0..1 over `base`, straight alpha, rounded once.
fn over_f(base: Rgba, colour: Rgba, alpha: f64) -> Rgba {
    let sa = alpha.clamp(0.0, 1.0);
    if sa <= 0.0 {
        return base;
    }
    let ba = base.a as f64 / 255.0;
    let out_a = sa + ba * (1.0 - sa);
    let ch = |s: u8, b: u8| ((s as f64 * sa + b as f64 * ba * (1.0 - sa)) / out_a).round().clamp(0.0, 255.0) as u8;
    Rgba::new(
        ch(colour.r, base.r),
        ch(colour.g, base.g),
        ch(colour.b, base.b),
        (out_a * 255.0).round() as u8,
    )
}

/// Motion Trail's narrowing: each pixel along squeezes the copy by another factor of
/// 1 − taper·RATE (taper 0..=1), so copy k is (1 − taper·RATE)^k as wide as the object
/// (measured in Fireworks MX on a 400 px bar, tapers 25–100%, lengths 40–274).
const TAPER_RATE: f64 = 0.02;

/// Eye Candy 4000 Motion Trail.
#[derive(Clone, Debug, PartialEq)]
pub struct MotionTrail {
    pub direction: f32,
    pub length: f32,
    /// 0..=100: how much the trail fades towards its end.
    pub taper: f32,
    /// 0..=100.
    pub opacity: f32,
    /// Smear Color from Edges.
    pub smear: bool,
    /// Draw Only Outside Selection.
    pub outside_only: bool,
}

impl MotionTrail {
    pub fn parse(p: &Params) -> MotionTrail {
        MotionTrail {
            direction: p.num("Drct", 0.0),
            length: p.pixels("Lngt", 40.0),
            taper: p.num("TApe", 40.0),
            opacity: p.num("Opct", 95.0),
            smear: p.flag("Edg ", true),
            outside_only: p.flag("Fl  ", false),
        }
    }

    pub fn margin(&self) -> f32 {
        self.length.max(0.0) + 2.0
    }

    /// The trail: copies of the object's shape (its pixels at least half opaque) shifted
    /// k = 1..=length pixels towards `direction`, each squeezed across the direction by
    /// (1 − taper·0.02)^k about the object's centre line and faded to opacity·(1 − k/length).
    /// Each trail pixel takes the strongest copy, coloured by the object's pixel it maps to (its
    /// edge, for the nearest copy) smeared slightly along the edge; the trail is then softened by
    /// a Gaussian of sigma 1 and drawn behind the object. Fitted to Fireworks MX on Windows
    /// (crates/io/examples/trail_probe.rs, the user's render), SOLAR.png and Wine renders of
    /// wide objects (helloLinesBG.png): the fade is linear over exactly `length` whatever the
    /// taper; the narrowing is exponential and depends on the taper only, not on length or
    /// object size, so wide objects trail in curves converging on their centre line; a
    /// soft-edged object trails from its half-opaque outline at full strength. Not matched yet:
    /// "Smear Color from Edges" off (Fireworks MX then draws the trail over the object, colours
    /// dragged from its far side).
    pub fn apply(&self, img: &mut RgbaImage) {
        self.apply_with(img, crate::ColorMath::Classic);
    }

    /// [`apply`](Self::apply) with a choice of colour math: Precise keeps the trail in f64
    /// through the softening and the compositing and rounds once (Classic stores it in bytes and
    /// softens with Fireworks MX's blur, which rounds down after each pass).
    pub fn apply_with(&self, img: &mut RgbaImage, math: crate::ColorMath) {
        let (w, h) = (img.width() as i64, img.height() as i64);
        let steps = self.length.round().clamp(0.0, 2000.0) as i64;
        if steps < 1 {
            return;
        }
        let a = (self.direction as f64).to_radians();
        // Along the trail (y down) and across it.
        let (ux, uy) = (a.cos(), -a.sin());
        let (vx, vy) = (-uy, ux);
        let src = img.clone();
        let opacity = (self.opacity as f64 / 100.0).clamp(0.0, 1.0);
        let taper = (self.taper as f64 / 100.0).clamp(0.0, 1.0);
        // The object's shape (pixels at least half opaque): its box, its centre line across
        // the direction and its extent along it.
        let solid_px: Vec<bool> = src.pixels().iter().map(|p| p.a >= 128).collect();
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        let (mut along_lo, mut along_hi) = (f64::MAX, f64::MIN);
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, -1i64, -1i64);
        for (i, _) in solid_px.iter().enumerate().filter(|(_, s)| **s) {
            let (x, y) = (i as i64 % w, i as i64 / w);
            let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
            let pe = cx * vx + cy * vy;
            lo = lo.min(pe - 0.5);
            hi = hi.max(pe + 0.5);
            let pa = cx * ux + cy * uy;
            along_lo = along_lo.min(pa);
            along_hi = along_hi.max(pa);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        if lo > hi {
            return;
        }
        let mid = (lo + hi) / 2.0;
        let len = steps as f64;
        let sample = |x: f64, y: f64| crate::transform::sample(&src, x - 0.5, y - 0.5);
        // Where the copies can hit: the object's extent along the trail and half its width
        // across, grown by the bilinear sample's reach.
        let (along_lo, along_hi) = (along_lo - 1.5, along_hi + 1.5);
        let half = (hi - lo) / 2.0 + 1.5;
        let plane: Vec<f32> = src.pixels().iter().map(|p| p.a as f32).collect();
        // `sample(x, y).a >= 128` without the colour: bilinear alpha at least 127.5.
        let solid = |x: f64, y: f64| -> bool {
            let (x, y) = (x - 0.5, y - 0.5);
            let (fx0, fy0) = (x.floor(), y.floor());
            let (fx, fy) = ((x - fx0) as f32, (y - fy0) as f32);
            let (xi, yi) = (fx0 as i64, fy0 as i64);
            let at = |dx: i64, dy: i64| -> f32 {
                let (xx, yy) = (xi + dx, yi + dy);
                if xx < 0 || yy < 0 || xx >= w || yy >= h {
                    return 0.0;
                }
                plane.get((yy * w + xx) as usize).copied().unwrap_or(0.0)
            };
            let top = at(0, 0) * (1.0 - fx) + at(1, 0) * fx;
            let bottom = at(0, 1) * (1.0 - fx) + at(1, 1) * fx;
            top * (1.0 - fy) + bottom * fy >= 127.5
        };
        // A lower bound on how far (x, y) is from any point the sample calls solid: the distance
        // from its nearest pixel to the shape (measured within the shape's box, which holds every
        // solid pixel; outside it, the distance to the box), less that pixel's offset (0.71) and
        // the sample's reach (sqrt 2).
        let (sw, sh) = (x1 - x0 + 1, y1 - y0 + 1);
        let boxed: Vec<bool> = (y0..=y1)
            .flat_map(|y| (x0..=x1).map(move |x| (x, y)))
            .map(|(x, y)| solid_px.get((y * w + x) as usize).copied().unwrap_or(false))
            .collect();
        let dist = crate::effects::distance_to_pub(&boxed, sw as u32, sh as u32);
        let clear_by = |x: f64, y: f64| -> f64 {
            let (xi, yi) = (x.floor() as i64 - x0, y.floor() as i64 - y0);
            let (cx, cy) = (xi.clamp(0, sw - 1), yi.clamp(0, sh - 1));
            let d = if (cx, cy) == (xi, yi) {
                dist.get((cy * sw + cx) as usize).copied().unwrap_or(0.0) as f64
            } else {
                ((xi - cx) as f64).hypot((yi - cy) as f64)
            };
            d - 0.71 - std::f64::consts::SQRT_2
        };
        let factor = 1.0 - taper * TAPER_RATE;
        // How far the copy's pixel moves per step at most while it stays within `half` across:
        // one along, and the unsqueezing across.
        let speed = (1.0 + (half * (1.0 / factor - 1.0)).powi(2)).sqrt();
        // The work box: the object swept `steps` along, grown by the sample's reach and twice
        // the softening's (3 px), so cutting the blur's window at the box's sides only cuts
        // zeros. Outside it there is no trail.
        let (sx, sy) = (ux * len, uy * len);
        let bx0 = ((x0 as f64 + sx.min(0.0)).floor() as i64 - 9).clamp(0, w);
        let bx1 = ((x1 as f64 + 1.0 + sx.max(0.0)).ceil() as i64 + 9).clamp(0, w);
        let by0 = ((y0 as f64 + sy.min(0.0)).floor() as i64 - 9).clamp(0, h);
        let by1 = ((y1 as f64 + 1.0 + sy.max(0.0)).ceil() as i64 + 9).clamp(0, h);
        let (bw, bh) = (bx1 - bx0, by1 - by0);
        if bw <= 0 || bh <= 0 {
            return;
        }
        // Drawn on its own first (under the object's opaque pixels too, so the softening sees
        // the whole trail): alpha 0..=255 and colour, unrounded.
        let (wu, hu) = (bw as usize, bh as usize);
        let mut alpha = vec![0.0f64; wu * hu];
        let mut colour = vec![[0.0f64; 3]; wu * hu];
        // One row of the box: alpha and colour of each trail pixel.
        let row = |y: i64, alpha: &mut [f64], colour: &mut [[f64; 3]]| {
            for x in bx0..bx1 {
                if self.outside_only && src.get(x, y).is_some_and(|p| p.a > 0) {
                    continue;
                }
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let across = px * vx + py * vy - mid;
                let along = px * ux + py * uy;
                // The nearest copy covering this pixel is the strongest. Copies nearer than
                // `first` lie wholly ahead of the object's back; past the object's front or
                // its widened sides no later copy can cover the pixel; while the copy's pixel
                // is clear of the shape by more than it can move, steps are skipped.
                let mut k = (along - along_hi).ceil().max(1.0) as i64;
                let mut squeeze = factor.powi(k.min(i32::MAX as i64) as i32);
                let mut hit = None;
                while k <= steps {
                    if along - (k as f64) < along_lo || across.abs() > half * squeeze || squeeze <= 0.0 {
                        break;
                    }
                    // The copy's pixel here, in the object: back k along, unsqueezed across.
                    let back = across / squeeze - across;
                    let (qx, qy) = (px - ux * k as f64 + vx * back, py - uy * k as f64 + vy * back);
                    let clear = clear_by(qx, qy);
                    if clear <= 0.0 {
                        if solid(qx, qy) {
                            hit = Some((k, qx, qy));
                            break;
                        }
                        k += 1;
                        squeeze *= factor;
                    } else {
                        let skip = (clear / speed - 1e-6).floor().max(0.0) as i64 + 1;
                        k += skip;
                        squeeze *= factor.powi(skip.min(i32::MAX as i64) as i32);
                    }
                }
                let Some((k, qx, qy)) = hit else { continue };
                let i = (x - bx0) as usize;
                if let (Some(a), Some(c)) = (alpha.get_mut(i), colour.get_mut(i)) {
                    *a = opacity * (1.0 - k as f64 / len) * 255.0;
                    *c = smeared_colour(&sample, qx, qy, vx, vy);
                }
            }
        };
        let rows: Vec<Row<'_, [f64; 3]>> = alpha
            .chunks_mut(wu)
            .zip(colour.chunks_mut(wu))
            .enumerate()
            .map(|(r, (a, c))| (by0 + r as i64, a, c))
            .collect();
        for_rows(rows, &row);
        if math == crate::ColorMath::Precise {
            blur_plane_f64(&mut alpha, &mut colour, wu, hu, 1.0);
        } else {
            // In bytes, softened with Fireworks MX's blur.
            let mut trail = RgbaImage::new(bw as u32, bh as u32, Rgba::TRANSPARENT);
            for (p, (a, c)) in trail.pixels_mut().iter_mut().zip(alpha.iter().zip(&colour)) {
                let b = |v: f64| v.round().clamp(0.0, 255.0) as u8;
                if b(*a) > 0 {
                    *p = Rgba::new(b(c[0]), b(c[1]), b(c[2]), b(*a));
                }
            }
            crate::effects::gaussian_blur(&mut trail, 1.0);
            for (p, (a, c)) in trail.pixels().iter().zip(alpha.iter_mut().zip(colour.iter_mut())) {
                *a = p.a as f64;
                *c = [p.r, p.g, p.b].map(f64::from);
            }
        }
        for y in by0..by1 {
            for x in bx0..bx1 {
                let i = ((y - by0) * bw + (x - bx0)) as usize;
                let own = src.get(x, y).unwrap_or_default();
                let ta = alpha.get(i).copied().unwrap_or(0.0);
                if own.a == 255 || ta <= 0.0 || (self.outside_only && own.a > 0) {
                    continue;
                }
                let tc = colour.get(i).copied().unwrap_or_default();
                let Some(p) = img.pixels_mut().get_mut((y * w + x) as usize) else { continue };
                // Behind the object: the object's own (partial) pixel stays on top.
                if math == crate::ColorMath::Precise {
                    let (oa, ta) = (own.a as f64 / 255.0, ta / 255.0);
                    let out_a = oa + ta * (1.0 - oa);
                    let oc = [own.r, own.g, own.b].map(f64::from);
                    let ch = |c: usize| {
                        ((oc[c] * oa + tc[c] * ta * (1.0 - oa)) / out_a).round().clamp(0.0, 255.0) as u8
                    };
                    *p = Rgba::new(ch(0), ch(1), ch(2), (out_a * 255.0).round() as u8);
                } else {
                    let b = |v: f64| v.round().clamp(0.0, 255.0) as u8;
                    let t = Rgba::new(b(tc[0]), b(tc[1]), b(tc[2]), b(ta));
                    *p = t.over(own, 255);
                }
            }
        }
    }
}

/// A row of the trail's box: its y, alpha and colour.
type Row<'a, T> = (i64, &'a mut [f64], &'a mut [T]);

/// Run `row` on every row, on several threads where the platform has them (rows interleaved,
/// so each thread gets busy and empty rows alike).
fn for_rows<T: Send>(rows: Vec<Row<'_, T>>, row: &(impl Fn(i64, &mut [f64], &mut [T]) + Sync)) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get).min(8);
        if threads > 1 && rows.len() > 16 {
            let mut parts: Vec<Vec<Row<'_, T>>> = (0..threads).map(|_| Vec::new()).collect();
            for (i, r) in rows.into_iter().enumerate() {
                if let Some(p) = parts.get_mut(i % threads) {
                    p.push(r);
                }
            }
            std::thread::scope(|scope| {
                for part in parts {
                    scope.spawn(move || {
                        for (y, a, c) in part {
                            row(y, a, c);
                        }
                    });
                }
            });
            return;
        }
    }
    for (y, a, c) in rows {
        row(y, a, c);
    }
}

/// The Gaussian blur of `effects::gaussian_blur` (same kernel, window cut at the edges) in f64,
/// without its rounding down after each pass, and with colour weighted by alpha (premultiplied):
/// Fireworks MX averages the colours of every pixel with any alpha alike, so a nearly
/// transparent pixel can swing an edge colour by tens of levels. `alpha` is 0..=255.
fn blur_plane_f64(alpha: &mut [f64], colour: &mut [[f64; 3]], w: usize, h: usize, sigma: f64) {
    let n = (sigma * 3.0).ceil() as usize;
    let kernel: Vec<f64> = (0..=2 * n)
        .map(|i| {
            let x = i as f64 - n as f64;
            (-(x * x) / (2.0 * sigma * sigma)).exp()
        })
        .collect();
    // One pass along `len` samples at `start + j * stride`.
    let pass = |alpha: &mut [f64], colour: &mut [[f64; 3]], start: usize, stride: usize, len: usize| {
        let a: Vec<f64> = (0..len).map(|j| alpha.get(start + j * stride).copied().unwrap_or(0.0)).collect();
        let c: Vec<[f64; 3]> = (0..len)
            .map(|j| colour.get(start + j * stride).copied().unwrap_or_default())
            .collect();
        for t in 0..len {
            let (lo, hi) = (t.saturating_sub(n), (len - 1).min(t + n));
            let (mut sw, mut sa, mut swc) = (0.0, 0.0, 0.0);
            let mut sc = [0.0f64; 3];
            for j in lo..=hi {
                let k = kernel.get(j + n - t).copied().unwrap_or(0.0);
                let (aj, cj) = (a.get(j).copied().unwrap_or(0.0), c.get(j).copied().unwrap_or_default());
                for (acc, v) in sc.iter_mut().zip(cj) {
                    *acc += v * k * aj;
                }
                swc += k * aj;
                sa += aj * k;
                sw += k;
            }
            let i = start + t * stride;
            if let (Some(ao), Some(co)) = (alpha.get_mut(i), colour.get_mut(i)) {
                *ao = if sw > 0.0 { sa / sw } else { 0.0 };
                *co = if swc > 0.0 { sc.map(|v| v / swc) } else { [0.0; 3] };
            }
        }
    };
    if w == 0 || h == 0 {
        return;
    }
    for y in 0..h {
        pass(alpha, colour, y * w, 1, w);
    }
    for x in 0..w {
        pass(alpha, colour, x, w, h);
    }
}

/// The object's colour at (x, y), averaged across the trail direction (v) with a Gaussian of
/// sigma 2 px, alpha-weighted (fitted on SOLAR.png; the probe is indifferent).
fn smeared_colour(sample: &impl Fn(f64, f64) -> Rgba, x: f64, y: f64, vx: f64, vy: f64) -> [f64; 3] {
    const SIGMA: f64 = 2.0;
    let (mut acc, mut total) = ([0.0f64; 3], 0.0f64);
    for j in -6i32..=6 {
        let g = (-(j * j) as f64 / (2.0 * SIGMA * SIGMA)).exp();
        let q = sample(x + vx * j as f64, y + vy * j as f64);
        let wq = g * q.a as f64;
        acc[0] += wq * q.r as f64;
        acc[1] += wq * q.g as f64;
        acc[2] += wq * q.b as f64;
        total += wq;
    }
    if total <= 0.0 {
        let p = sample(x, y);
        return [p.r, p.g, p.b].map(f64::from);
    }
    acc.map(|v| v / total)
}

/// Splat LE Edges.
#[derive(Clone, Debug, PartialEq)]
pub struct Edges {
    pub width: f32,
    pub margin: f32,
    pub feature: f32,
    pub direction: f32,
    /// 0 Lumpy, 1 Rough, 3 Halftone Dots, 4 Pixels, 5 Halftone Lines, 6 Torn Paper.
    pub mode: u8,
    pub color: Rgba,
    pub transparent: bool,
    pub seed: u32,
}

impl Edges {
    pub fn parse(p: &Params) -> Edges {
        let mode = p
            .enumeration("Edg ")
            .and_then(|e| e.strip_prefix("edM").and_then(|n| n.parse().ok()))
            .unwrap_or(3);
        Edges {
            width: p.pixels("Wdth", 12.0),
            margin: p.pixels("BrdT", 0.0),
            feature: p.num("Scl ", 1.0),
            direction: p.num("Drct", 45.0),
            mode,
            color: p.color("Clr ", Rgba::WHITE),
            transparent: p.flag("Fl  ", true),
            seed: p.num("RndS", 1.0) as u32,
        }
    }

    /// [`apply_with`](Self::apply_with) in Classic colour math.
    pub fn apply(&self, img: &mut RgbaImage) {
        self.apply_with(img, crate::ColorMath::Classic);
    }

    /// How far beyond the output the effect needs to see: a pixel's band depends on the outline
    /// up to Margin + Width away.
    pub fn lookahead(&self) -> f32 {
        (self.margin.max(0.0) + self.width.max(0.0)).min(500.0) + 2.0
    }

    /// [`apply_at`](Self::apply_at) with the object's image at the buffer's top-left.
    pub fn apply_with(&self, img: &mut RgbaImage, math: crate::ColorMath) {
        self.apply_at(img, math, (0, 0));
    }

    /// The band lies inside the object's half-opaque outline (every pixel less than half opaque
    /// is in it) and takes the edge colour, or is cleared with Transparent Fill; `origin` is the
    /// object's own image's top-left in `img` (the noise is anchored there). Measured in
    /// Fireworks MX and read from the plug-in (docs/behavior/plugins.md, "Edges"):
    /// - band coverage t = clamp(1 − (d − T), 0, 1), d the distance from the pixel's centre to
    ///   the outline ([`crate::splat::OutlineDistance`]) and, for Lumpy and Rough,
    ///   T = Margin + (noise + ½)·Width with the seeded noise of cell 2 × Feature Size
    ///   ([`crate::splat::GradientNoise`]; Rough's has five octaves; Torn Paper blends two
    ///   turbulences, cells 2 × and 0.02 × Feature Size, 0.9 and 0.1); Halftone Dots and Lines
    ///   and Pixels in [`halftone`](Self::halftone) and [`pixelate`](Self::pixelate);
    /// - the plug-in returns colour mixed towards the edge colour by t and alpha mixed towards
    ///   opaque by t (Transparent Fill: alpha × (1 − t), colour kept), and Fireworks MX multiplies
    ///   that alpha by the object's own: the band keeps the object's alpha, the untouched inside
    ///   ends with alpha²/255.
    pub fn apply_at(&self, img: &mut RgbaImage, math: crate::ColorMath, origin: (i64, i64)) {
        let (w, h) = (img.width(), img.height());
        let alpha: Vec<u8> = img.pixels().iter().map(|p| p.a).collect();
        let outline = crate::splat::OutlineDistance::new(&alpha, w as usize, h as usize);
        if matches!(self.mode, 3 | 5) {
            self.halftone(img, math, origin, &outline);
            return;
        }
        if self.mode == 4 {
            self.pixelate(img, math, origin, &outline);
            return;
        }
        let margin = self.margin.max(0.0) as f64;
        let width = self.width.max(0.0) as f64;
        let reach = margin + width;
        // Splat keeps the seed in 16 bits.
        let seed = (self.seed & 0xffff) as i64;
        let cell = 2.0 * self.feature.max(0.0) as f64;
        // Torn Paper blends a coarse and a fine turbulence, 0.9 and 0.1; modes the plug-in
        // doesn't have draw as Lumpy.
        let (noise, fine) = match self.mode {
            1 => (crate::splat::GradientNoise::fractal(seed, cell, 0.5), None),
            6 => (
                crate::splat::GradientNoise::turbulence(seed, cell, 0.5),
                Some(crate::splat::GradientNoise::turbulence(seed, 0.01 * cell, 0.5)),
            ),
            _ => (crate::splat::GradientNoise::new(seed, cell, 0.5), None),
        };
        let dist = outline.all_within(&alpha, reach + 1.0);
        for (i, p) in img.pixels_mut().iter_mut().enumerate() {
            if p.a == 0 {
                continue;
            }
            let (xi, yi) = ((i as u32 % w) as i64, (i as u32 / w) as i64);
            // Band coverage, 0 (the object) ..= 1 (the band).
            let band = if p.a <= 127 {
                1.0
            } else {
                match dist.get(i).copied().flatten() {
                    None => 0.0,
                    Some(d) => {
                        let (ox, oy) = ((xi - origin.0) as f64, (yi - origin.1) as f64);
                        let v = match &fine {
                            Some(f) => 0.9 * noise.at(ox, oy) + 0.1 * f.at(ox, oy),
                            None => noise.at(ox, oy),
                        };
                        let t = margin + (v + 0.5) * width;
                        (1.0 - (d - t)).clamp(0.0, 1.0)
                    }
                }
            };
            *p = self.band_pixel(*p, band, math);
        }
    }

    /// Halftone Dots (mode 3) and Lines (mode 5). A depth map runs from 1 at the outline (and
    /// within the Margin, and wherever the object is less than half opaque or clear) down to 0 at
    /// Margin + Width: (Margin + Width − d) / Width. The band starts solid wherever the depth is
    /// above 0; where it is strictly between 0 and 1 the object shows through the screen:
    /// - Dots sit on the [`HalftoneGrid`]'s corners; a dot's radius is
    ///   spacing × (0.1 + 1.1 × (1 − depth at its centre)), depth read bilinearly (outside the
    ///   image: 1). A pixel within radius − 1 of one of its four nearest dots shows the object,
    ///   within the last pixel of the radius partly (coverage × (distance − radius + 1)).
    /// - Lines run along the grid's u axis at whole v. With D the depth at the nearest line's
    ///   point beside the pixel, s = 2D² (D < ½) or 1 − 2(1 − D)², the line is (1 − s) / 2 grid
    ///   units either side; a pixel f grid units from its middle shows the object by
    ///   min(1, (half width − f) × spacing).
    fn halftone(&self, img: &mut RgbaImage, math: crate::ColorMath, origin: (i64, i64), outline: &crate::splat::OutlineDistance) {
        let (w, h) = (img.width() as i64, img.height() as i64);
        let margin = self.margin.max(0.0) as f64;
        let width = self.width.max(0.0) as f64;
        let reach = margin + width;
        let alpha: Vec<u8> = img.pixels().iter().map(|p| p.a).collect();
        let dist = outline.all_within(&alpha, reach + 1.0);
        let depth: Vec<f64> = img
            .pixels()
            .iter()
            .enumerate()
            .map(|(i, p)| {
                if p.a <= 127 {
                    return 1.0;
                }
                match dist.get(i).copied().flatten() {
                    Some(d) if d <= reach => {
                        if d <= margin || width <= 0.0 {
                            1.0
                        } else {
                            ((reach - d) / width).clamp(0.0, 1.0)
                        }
                    }
                    _ => 0.0,
                }
            })
            .collect();
        // Depth at an image point (object coordinates), bilinear; beyond the buffer: 1.
        let at = |x: f64, y: f64| -> f64 {
            let (x, y) = (x + origin.0 as f64, y + origin.1 as f64);
            let (x0, y0) = (x.floor(), y.floor());
            let (fx, fy) = (x - x0, y - y0);
            let g = |xx: i64, yy: i64| -> f64 {
                if xx < 0 || yy < 0 || xx >= w || yy >= h {
                    1.0
                } else {
                    depth.get((yy * w + xx) as usize).copied().unwrap_or(1.0)
                }
            };
            let (xi, yi) = (x0 as i64, y0 as i64);
            (g(xi, yi) * (1.0 - fx) + g(xi + 1, yi) * fx) * (1.0 - fy) + (g(xi, yi + 1) * (1.0 - fx) + g(xi + 1, yi + 1) * fx) * fy
        };
        let seed = (self.seed & 0xffff) as i64;
        let grid = crate::splat::HalftoneGrid::new(width, self.feature as f64, self.direction as f64, seed);
        let sp = grid.spacing.max(1e-9);
        for (i, p) in img.pixels_mut().iter_mut().enumerate() {
            if p.a == 0 {
                continue;
            }
            let dp = depth.get(i).copied().unwrap_or(0.0);
            let mut band = if dp > 0.0 { 1.0 } else { 0.0 };
            if p.a > 127 && dp > 0.0 && dp < 1.0 {
                let (x, y) = ((i as i64 % w - origin.0) as f64, (i as i64 / w - origin.1) as f64);
                let (u, v) = grid.to_grid(x, y);
                if self.mode == 3 {
                    for gu in [u.floor(), u.ceil()] {
                        for gv in [v.floor(), v.ceil()] {
                            let (qx, qy) = grid.to_image(gu, gv);
                            let r = sp * (0.1 + 1.1 * (1.0 - at(qx, qy)));
                            let dist = (x - qx).hypot(y - qy);
                            if dist < r - 1.0 {
                                band = 0.0;
                            } else if dist > r - 1.0 && dist < r {
                                band *= dist - (r - 1.0);
                            }
                        }
                    }
                } else {
                    let line = if v - v.floor() <= 0.5 { v.floor() } else { v.ceil() };
                    let f = (v - line).abs();
                    let (qx, qy) = grid.to_image(u, line);
                    let d = at(qx, qy).abs();
                    let s = if d < 0.5 { 2.0 * d * d } else { 1.0 - 2.0 * (1.0 - d).powi(2) };
                    let half = (1.0 - s) * 0.5;
                    if f < half {
                        let e = half - f;
                        let pixel = 1.0 / sp;
                        band = if e > 0.0 && e < pixel { 1.0 - e / pixel } else { 0.0 };
                    }
                }
            }
            *p = self.band_pixel(*p, band, math);
        }
    }

    /// Pixels (mode 4). A depth map runs the other way: 0 at the outline (within the Margin
    /// and wherever the object is less than half opaque), (d − Margin) / Width beyond, 1 past
    /// Margin + Width. Square cells of the halftone spacing, turned by the Direction (not
    /// shifted), are band (1) or object (0): band if the depth at all four corners and the
    /// middle (bilinear, 0 off the buffer) is 0, object if all are 1, otherwise band when the
    /// depth at the pixel holding the cell's middle is below the seeded
    /// [`ProbabilityField`](crate::splat::ProbabilityField) value there. A pixel takes the
    /// cells under its footprint (one pixel square, measured in the turned grid) by area.
    fn pixelate(&self, img: &mut RgbaImage, math: crate::ColorMath, origin: (i64, i64), outline: &crate::splat::OutlineDistance) {
        let (w, h) = (img.width() as i64, img.height() as i64);
        let margin = self.margin.max(0.0) as f64;
        let width = self.width.max(0.0) as f64;
        let reach = margin + width;
        let alpha: Vec<u8> = img.pixels().iter().map(|p| p.a).collect();
        let dist = outline.all_within(&alpha, reach + 1.0);
        let depth: Vec<f64> = img
            .pixels()
            .iter()
            .enumerate()
            .map(|(i, p)| {
                if p.a <= 127 {
                    return 0.0;
                }
                match dist.get(i).copied().flatten() {
                    Some(d) if d <= reach => {
                        if d < margin || width <= 0.0 {
                            0.0
                        } else {
                            ((d - margin) / width).clamp(0.0, 1.0)
                        }
                    }
                    _ => 1.0,
                }
            })
            .collect();
        let pixel = |x: i64, y: i64| -> f64 {
            let (x, y) = (x + origin.0, y + origin.1);
            if x < 0 || y < 0 || x >= w || y >= h {
                0.0
            } else {
                depth.get((y * w + x) as usize).copied().unwrap_or(0.0)
            }
        };
        let at = |x: f64, y: f64| -> f64 {
            let (x0, y0) = (x.floor(), y.floor());
            let (fx, fy) = (x - x0, y - y0);
            let (xi, yi) = (x0 as i64, y0 as i64);
            (pixel(xi, yi) * (1.0 - fx) + pixel(xi + 1, yi) * fx) * (1.0 - fy)
                + (pixel(xi, yi + 1) * (1.0 - fx) + pixel(xi + 1, yi + 1) * fx) * fy
        };
        let seed = (self.seed & 0xffff) as i64;
        let mut grid = crate::splat::HalftoneGrid::new(width, self.feature as f64, self.direction as f64, seed);
        grid.offset = (0.0, 0.0);
        let sp = grid.spacing.max(1e-9);
        let field = crate::splat::ProbabilityField::new(seed);
        let mut cells: std::collections::HashMap<(i64, i64), f64> = std::collections::HashMap::new();
        let mut decide = |gx: i64, gy: i64| -> f64 {
            *cells.entry((gx, gy)).or_insert_with(|| {
                let (gu, gv) = (gx as f64, gy as f64);
                let samples = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.5)]
                    .map(|(du, dv)| {
                        let (x, y) = grid.to_image(gu + du, gv + dv);
                        at(x, y)
                    });
                let hi = samples.iter().copied().fold(f64::MIN, f64::max);
                let lo = samples.iter().copied().fold(f64::MAX, f64::min);
                if hi <= 0.0 {
                    1.0
                } else if lo >= 1.0 {
                    0.0
                } else {
                    let (cx, cy) = grid.to_image(gu + 0.5, gv + 0.5);
                    let (px, py) = (cx.floor() as i64, cy.floor() as i64);
                    if pixel(px, py) < field.at(px, py) { 1.0 } else { 0.0 }
                }
            })
        };
        let half = 0.5 / sp;
        let area = (2.0 * half) * (2.0 * half);
        for (i, p) in img.pixels_mut().iter_mut().enumerate() {
            if p.a == 0 {
                continue;
            }
            let band = if p.a <= 127 {
                1.0
            } else {
                let (x, y) = ((i as i64 % w - origin.0) as f64, (i as i64 / w - origin.1) as f64);
                let (u, v) = grid.to_grid(x, y);
                let (u0, u1, v0, v1) = (u - half, u + half, v - half, v + half);
                let mut sum = 0.0;
                for gx in u0.floor() as i64..=u1.floor() as i64 {
                    let ou = u1.min((gx + 1) as f64) - u0.max(gx as f64);
                    if ou <= 0.0 {
                        continue;
                    }
                    for gy in v0.floor() as i64..=v1.floor() as i64 {
                        let ov = v1.min((gy + 1) as f64) - v0.max(gy as f64);
                        if ov > 0.0 {
                            sum += decide(gx, gy) * ou * ov;
                        }
                    }
                }
                (sum / area).clamp(0.0, 1.0)
            };
            *p = self.band_pixel(*p, band, math);
        }
    }

    /// The pixel after the plug-in (band coverage `t`) and Fireworks MX's alpha multiply.
    fn band_pixel(&self, p: Rgba, t: f64, math: crate::ColorMath) -> Rgba {
        let own = p.a as f64;
        let mix = |a: u8, b: u8| a as f64 + (b as f64 - a as f64) * t;
        let (rgb, alpha) = if self.transparent {
            ([p.r, p.g, p.b].map(f64::from), own * (1.0 - t))
        } else {
            (
                [mix(p.r, self.color.r), mix(p.g, self.color.g), mix(p.b, self.color.b)],
                own + (255.0 - own) * t,
            )
        };
        let b = |v: f64| v.round().clamp(0.0, 255.0) as u8;
        let a = if math == crate::ColorMath::Precise {
            b(alpha * own / 255.0)
        } else {
            // In bytes, the multiply rounded down.
            ((b(alpha) as u32 * p.a as u32) / 255) as u8
        };
        Rgba::new(b(rgb[0]), b(rgb[1]), b(rgb[2]), a)
    }
}

/// Eye Candy 4000 Marble: veins through bedrock, filling the object.
#[derive(Clone, Debug, PartialEq)]
pub struct Marble {
    pub bedrock: Rgba,
    pub vein: Rgba,
    pub vein_size: f32,
    /// 0..=100 each.
    pub coverage: f32,
    pub thickness: f32,
    pub roughness: f32,
    pub seed: u32,
}

impl Marble {
    pub fn parse(p: &Params) -> Marble {
        Marble {
            bedrock: p.color("BEco", Rgba::new(200, 200, 200, 255)),
            vein: p.color("VEcl", Rgba::new(60, 60, 60, 255)),
            vein_size: p.pixels("FEsi", 50.0),
            coverage: p.num("VEcv", 50.0),
            thickness: p.num("VEth", 30.0),
            roughness: p.num("VEro", 50.0),
            seed: p.num("RndS", 1.0) as u32,
        }
    }

    pub fn apply(&self, img: &mut RgbaImage) {
        let w = img.width();
        let scale = self.vein_size.max(2.0);
        let noise = |x: f32, y: f32| value_noise(x, y, self.seed);
        for (i, p) in img.pixels_mut().iter_mut().enumerate() {
            if p.a == 0 {
                continue;
            }
            let (x, y) = ((i as u32 % w) as f32 / scale, (i as u32 / w) as f32 / scale);
            // Turbulence: summed octaves of noise; roughness keeps more fine octaves.
            let mut turb = 0.0;
            let (mut amp, mut freq) = (1.0, 1.0);
            let octaves = 2 + (self.roughness / 25.0) as i32;
            for _ in 0..octaves {
                turb += amp * noise(x * freq, y * freq);
                amp *= 0.5;
                freq *= 2.0;
            }
            let v = ((x + y) * 2.0 + turb * (2.0 + self.coverage / 20.0)).sin().abs();
            let line = 1.0 - (v / (0.05 + self.thickness / 200.0)).min(1.0);
            let k = (line * 255.0) as u8;
            *p = Rgba {
                a: p.a,
                ..Rgba {
                    a: 255,
                    ..self.bedrock
                }
                .over(Rgba { a: 255, ..self.vein }, k)
            };
        }
    }
}

/// Smooth value noise in -1..1.
fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
    let hash = |a: i32, b: i32| -> f32 {
        let mut z = (a as u32).wrapping_mul(0x27d4_eb2d)
            ^ (b as u32).wrapping_mul(0x1656_67b1)
            ^ seed.wrapping_mul(0x9e37_79b9);
        z ^= z >> 15;
        z = z.wrapping_mul(0x85eb_ca6b);
        z ^= z >> 13;
        (z & 0xFFFF) as f32 / 32767.5 - 1.0
    };
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (xi, yi) = (x0 as i32, y0 as i32);
    let a = hash(xi, yi) + (hash(xi + 1, yi) - hash(xi, yi)) * sx;
    let b = hash(xi, yi + 1) + (hash(xi + 1, yi + 1) - hash(xi, yi + 1)) * sx;
    a + (b - a) * sy
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(kv: &[(&str, &str)]) -> HashMap<String, String> {
        kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn decodes_descriptor_values() {
        // From ball.png's Bevel Boss.
        let kv = params(&[
            ("external_filter_key__Wdth", "37392e393120706978656c73 0"),
            ("external_filter_key__bvlS", "42657469 62655431"),
            (
                "external_filter_key__0x436c7220",
                "5247423a203130302e302520302e302520302e3025202832353520302030292030 0",
            ),
            (
                "external_filter_key__BEvl",
                "426576656c3a20332f302e30303020302e32363120302f302e3430312030",
            ),
            ("external_filter_key__INcl", "45"),
            ("external_filter_key__0x466c2020", "false"),
        ]);
        let b = BevelBoss::parse(&Params(&kv));
        assert!((b.width - 79.91).abs() < 1e-3);
        assert!(b.outside);
        assert_eq!(b.highlight, Rgba::new(255, 0, 0, 255));
        assert_eq!(b.profile.first().copied(), Some((0.0, 0.261)));
        assert_eq!(b.inclination, 45.0);
        assert!(!b.shade_interior);
    }

    #[test]
    fn rotated_halftone_covers_every_edge() {
        // The grid is rotated about the image's top-left: where its coordinates go negative
        // (left side, at 45 degrees) dots must still appear (fract() of negatives lost them).
        let mut img = RgbaImage::new(140, 140, Rgba::TRANSPARENT);
        img.draw(&RgbaImage::new(120, 120, Rgba::new(255, 0, 0, 255)), 10, 10, 255);
        let e = Edges {
            width: 20.0,
            margin: 0.0,
            feature: 1.5,
            direction: 45.0,
            mode: 3,
            color: Rgba::WHITE,
            transparent: true,
            seed: 1,
        };
        e.apply(&mut img);
        let kept = |x0: u32, x1: u32| {
            (10..110)
                .flat_map(|y| (x0..x1).map(move |x| (x, y)))
                .filter(|&(x, y)| img.get(x as i64, y as i64).is_some_and(|p| p.a > 0))
                .count()
        };
        // The outer half of the band: left side (grid coordinates positive) and right side
        // (negative at 45 degrees).
        let (left, right) = (kept(10, 20), kept(120, 130));
        assert!(left > 0 && right > 0, "left {left} right {right}");
        assert!(left * 2 > right && right * 2 > left, "left {left} right {right}");
    }

    #[test]
    fn bevel_boss_matches_measured_lighting() {
        let mut img = RgbaImage::new(60, 60, Rgba::TRANSPARENT);
        for y in 10..50 {
            for x in 10..50 {
                img.set(x, y, Rgba::new(128, 128, 128, 255));
            }
        }
        let kv = params(&[("external_filter_key__Wdth", "382e303020706978656c73 0")]);
        BevelBoss::parse(&Params(&kv)).apply(&mut img);
        // Flat interior: colour x sin(45 degrees) (Fireworks: 196 -> 139).
        assert!(
            img.get(30, 30).unwrap().r.abs_diff(91) <= 2,
            "{:?}",
            img.get(30, 30)
        );
        // The default profile (edge high) makes a dish: the side facing the light (upper left,
        // 135 degrees) is the darker one, as in Fireworks' renders.
        let (l, r) = (img.get(12, 30).unwrap().r, img.get(47, 30).unwrap().r);
        assert!(l < r, "left {l} right {r}");
        assert_eq!(img.get(5, 5).unwrap().a, 0);
    }

    /// Both colour maths draw the same trail; Precise only drops the byte rounding.
    /// Profile pieces: split at sharp points, the polynomial through each piece's points,
    /// clamped to 0..1 (measured on rect_bevel_probe and eye3_groove.png).
    #[test]
    fn bevel_profile_pieces() {
        let kv = params(&[(
            "external_filter_key__BEvl",
            // Bevel: 3/0.000 1.000 0/0.500 0.300 1/1.000 0.000 0 (sharp middle)
            "426576656c3a20332f302e30303020312e30303020302f302e35303020302e33303020312f312e30303020302e3030302030 0",
        )]);
        let b = BevelBoss::parse(&Params(&kv));
        assert_eq!(b.profile_sharp, vec![false, true, false]);
        // Straight pieces either side of the sharp point.
        assert!((b.profile_at(0.75) - 0.15).abs() < 1e-5);
        assert!((b.profile_at(0.25) - 0.65).abs() < 1e-5);
        // All smooth: the parabola through the three points.
        let mut s = b.clone();
        s.profile_sharp = vec![false; 3];
        // Newton form through (0, 1), (0.5, 0.3), (1, 0): 1 - 1.4 x + 0.8 x (x - 0.5).
        let (x, want) = (0.75f32, 1.0 - 1.4 * 0.75 + 0.8 * 0.75 * 0.25);
        assert!((s.profile_at(x) - want).abs() < 1e-5, "{} vs {want}", s.profile_at(x));
        // Clamped to the graph.
        s.profile = vec![(0.194, 1.0), (0.306, 0.021), (0.568, 0.021)];
        assert_eq!(s.profile_at(0.5), 0.0);
    }

    #[test]
    fn motion_trail_precise_matches_classic_shape() {
        let mut img = RgbaImage::new(90, 40, Rgba::TRANSPARENT);
        for y in 10..30 {
            for x in 10..30 {
                img.set(x, y, Rgba::new((x * 8) as u8, 120, (y * 8) as u8, 255));
            }
        }
        let kv = params(&[
            ("external_filter_key__Drct", "0"),
            ("external_filter_key__Lngt", "34302e303020706978656c73 0"),
        ]);
        let m = MotionTrail::parse(&Params(&kv));
        let (mut c, mut q) = (img.clone(), img);
        m.apply_with(&mut c, crate::ColorMath::Classic);
        m.apply_with(&mut q, crate::ColorMath::Precise);
        for (a, b) in c.pixels().iter().zip(q.pixels()) {
            assert!(a.a.abs_diff(b.a) <= 2, "{a:?} vs {b:?}");
        }
        assert!(q.get(50, 20).unwrap().a > 0);
    }

    #[test]
    fn bevel_boss_flat_inside_is_lit_by_the_inclination() {
        // Shade Interior, inside: a flat area takes the Shadow Color at 1 − sin(inclination)
        // (196 -> 139 at 45 degrees, measured), the highlight is too low there to show.
        let mut img = RgbaImage::new(80, 80, Rgba::TRANSPARENT);
        for y in 0..80 {
            for x in 0..80 {
                img.set(x, y, Rgba::new(196, 196, 196, 255));
            }
        }
        let b = BevelBoss {
            width: 10.0,
            height: 50.0,
            smoothness: 0.0,
            outside: false,
            shade_interior: true,
            direction: 135.0,
            inclination: 45.0,
            brightness: 100.0,
            highlight_size: 25.0,
            highlight: Rgba::WHITE,
            shadow: Rgba::BLACK,
            profile: vec![(0.0, 0.0), (1.0, 1.0)],
            profile_sharp: vec![false, false],
            darken: 0.0,
        };
        b.apply(&mut img);
        assert_eq!(img.get(40, 40).unwrap(), Rgba::new(139, 139, 139, 255));
    }

    #[test]
    fn motion_trail_narrows_exponentially() {
        // A 200 px bar trailing down at taper 100: copy k is 0.98^k as wide (Fireworks MX).
        let mut img = RgbaImage::new(240, 140, Rgba::TRANSPARENT);
        for y in 10..20 {
            for x in 20..220 {
                img.set(x, y, Rgba::new(0, 0, 0, 255));
            }
        }
        let kv = params(&[
            ("external_filter_key__Drct", "270"),
            ("external_filter_key__Lngt", "3132302e303020706978656c73 0"),
            ("external_filter_key__TApe", "100"),
        ]);
        MotionTrail::parse(&Params(&kv)).apply(&mut img);
        for k in [10i64, 40, 70] {
            let y = 19 + k;
            let centre = img.get(120, y).unwrap().a as f64;
            let width: f64 = (0..240).map(|x| (img.get(x, y).unwrap().a as f64 / centre).min(1.0)).sum();
            let want = 200.0 * 0.98f64.powi(k as i32);
            assert!((width - want).abs() < 2.0, "k {k}: width {width} want {want}");
        }
    }

    #[test]
    fn edges_band_keeps_alpha_and_inside_squares_it() {
        // Fireworks MX multiplies the plug-in's alpha by the object's: the band (edge colour,
        // opaque in the plug-in) keeps the object's alpha, the untouched inside gets alpha².
        let mut img = RgbaImage::new(80, 80, Rgba::TRANSPARENT);
        for y in 10..70 {
            for x in 10..70 {
                img.set(x, y, Rgba::new(60, 200, 60, 230));
            }
        }
        let e = Edges {
            width: 8.0,
            margin: 0.0,
            feature: 74.0,
            direction: 335.0,
            mode: 0,
            color: Rgba::new(200, 40, 200, 255),
            transparent: false,
            seed: 1,
        };
        let (mut c, mut q) = (img.clone(), img.clone());
        e.apply_with(&mut c, crate::ColorMath::Classic);
        e.apply_with(&mut q, crate::ColorMath::Precise);
        assert_eq!(c.get(10, 40).unwrap(), Rgba::new(200, 40, 200, 230));
        assert_eq!(c.get(40, 40).unwrap(), Rgba::new(60, 200, 60, 207));
        for (a, b) in c.pixels().iter().zip(q.pixels()) {
            assert!(a.a.abs_diff(b.a) <= 1, "{a:?} vs {b:?}");
        }
        let t = Edges { transparent: true, ..e };
        t.apply(&mut img);
        assert_eq!(img.get(10, 40).unwrap().a, 0);
        assert_eq!(img.get(40, 40).unwrap(), Rgba::new(60, 200, 60, 207));
    }

    #[test]
    fn motion_trail_streams_behind() {
        let mut img = RgbaImage::new(80, 20, Rgba::TRANSPARENT);
        for y in 5..15 {
            for x in 50..60 {
                img.set(x, y, Rgba::new(255, 0, 0, 255));
            }
        }
        let kv = params(&[
            ("external_filter_key__Drct", "0"),
            ("external_filter_key__Lngt", "32302e303020706978656c73 0"),
        ]);
        MotionTrail::parse(&Params(&kv)).apply(&mut img);
        // Direction 0: the trail streams to the right.
        assert!(img.get(70, 10).unwrap().a > 0);
        assert_eq!(img.get(40, 10).unwrap().a, 0);
    }
}
