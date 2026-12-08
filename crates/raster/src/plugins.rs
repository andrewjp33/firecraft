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

    /// As Eye Candy 4000 computes it ([`apply_eye_candy`](Self::apply_eye_candy)).
    pub fn apply(&self, img: &mut RgbaImage) {
        let (w, h) = (img.width() as usize, img.height() as usize);
        if w == 0 || h == 0 || self.width <= 0.0 {
            return;
        }
        self.apply_eye_candy(img);
    }
}

impl BevelBoss {
    /// Bevel Boss as Eye Candy 4000 computes it (read from the plug-in, docs/behavior/plugins.md):
    /// - heights: pixels more than half opaque at distance d from the outline
    ///   ([`crate::splat::propagated_distance`]) get (profile(1 − d/W) − profile(1)) × k × W, k = 0.3 +
    ///   Height Scale / 100, W the width (flat at profile(0) beyond W); the rest 0;
    /// - smoothed by a Gaussian exp(−(2i / (r + 1))²), r = Smoothness / 5;
    /// - the slope is the central difference; n = (−gx, −gy, 1) normalised; light L =
    ///   (cos Direction cos Inclination, −sin Direction cos Inclination, sin Inclination);
    /// - the Shadow Color is laid over the pixel at Darken/100 × (1 − profile) and at 1 − n·L
    ///   (fully where n·L ≤ 0), then the Highlight Color at Brightness/100 × r_z^e, r_z the
    ///   reflected light's height (2 (n·L) n_z − L_z) and e = 3 + 2 √(100 − Highlight Size);
    ///   "over" with the pixel's alpha, which is then restored;
    /// - outside the object (Bevel Placement outside): distances over the clear pixels, the
    ///   profile runs from the object's edge (0) out to W (1), the lighting fades over the last
    ///   pixel and the rim keeps the composite's alpha; the object continues the edge's level and
    ///   is lit with Shade Interior; beyond W nothing is drawn.
    fn apply_eye_candy(&self, img: &mut RgbaImage) {
        let (w, h) = (img.width() as usize, img.height() as usize);
        let alpha: Vec<u8> = img.pixels().iter().map(|p| p.a).collect();
        let bw = self.width as f64;
        let dist = crate::splat::propagated_distance_side(&alpha, w, h, bw + 1.0, self.outside);
        let scale = (0.3 + self.height as f64 / 100.0) * bw;
        let edge = self.profile_at(1.0) as f64;
        let flat = self.profile_at(0.0) as f64;
        // The profile tabulated (it is smooth between its sharp points; read linearly between
        // 65536 steps).
        const STEPS: usize = 1 << 16;
        let table: Vec<f64> = (0..=STEPS).map(|i| self.profile_at(i as f32 / STEPS as f32) as f64).collect();
        let profile = |t: f64| -> f64 {
            let f = t.clamp(0.0, 1.0) * STEPS as f64;
            let i = (f as usize).min(STEPS - 1);
            let (a, b) = (table.get(i).copied().unwrap_or(0.0), table.get(i + 1).copied().unwrap_or(0.0));
            a + (b - a) * (f - i as f64)
        };
        // How much of the lighting shows: everything with Shade Interior, otherwise the band,
        // fading over its first and last pixel.
        // Per pixel: the profile level above the edge's and how much of the lighting shows.
        let mut cells = vec![(0.0f64, if self.shade_interior { 1.0f64 } else { 0.0 }); w * h];
        crate::splat::par_rows(&mut cells, w, |first, chunk| {
            for (j, cell) in chunk.iter_mut().enumerate() {
                let i = first + j;
                let object = alpha.get(i).copied().unwrap_or(0) > 127;
                let d = dist.get(i).copied().unwrap_or(f64::INFINITY);
                if self.outside {
                    // Outside: around the object the profile runs from its edge (0) out to the
                    // width (1), fading over the last pixel; the object itself continues the
                    // edge's level (lit with Shade Interior); beyond the width, flat and unlit.
                    let (v, m) = if object {
                        (flat, if self.shade_interior { 1.0 } else { 0.0 })
                    } else if d <= bw {
                        (profile(d / bw), (bw - d).clamp(0.0, 1.0))
                    } else {
                        (edge, 0.0)
                    };
                    *cell = (v - edge, m);
                    continue;
                }
                if !object {
                    continue;
                }
                if !self.shade_interior && d <= bw {
                    cell.1 = d.min(1.0).min((bw - d).min(1.0)).max(0.0);
                }
                let v = if d <= bw { profile(1.0 - d / bw) } else { flat };
                cell.0 = v - edge;
            }
        });
        // Smoothing (linear, so done before scaling by the height): kept for the next call
        // while only the height, the light or the colours change.
        if self.smoothness > 0.0 {
            let r = 0.2 * self.smoothness as f64;
            let mut key = crate::splat::cache_key(&alpha, w, h, self.outside);
            for v in [bw, r, f64::from(u8::from(self.shade_interior))]
                .into_iter()
                .chain(self.profile.iter().flat_map(|p| [p.0 as f64, p.1 as f64]))
                .chain(self.profile_sharp.iter().map(|s| f64::from(u8::from(*s))))
            {
                key = (key ^ v.to_bits()).wrapping_mul(0x0100_0000_01b3);
            }
            let cached = SMOOTH_CACHE
                .lock()
                .ok()
                .and_then(|c| c.as_ref().filter(|(k, _)| *k == key).map(|(_, v)| v.clone()));
            let smooth = cached.unwrap_or_else(|| {
                let raw: Vec<f64> = cells.iter().map(|c| c.0).collect();
                let v = std::sync::Arc::new(eye_candy_blur(&raw, w, h, r));
                if let Ok(mut c) = SMOOTH_CACHE.lock() {
                    *c = Some((key, v.clone()));
                }
                v
            });
            for (c, v) in cells.iter_mut().zip(smooth.iter()) {
                c.0 = *v;
            }
        }
        for c in &mut cells {
            c.0 *= scale;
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
                cells.get(y as usize * w + x as usize).map_or(0.0, |c| c.0)
            }
        };
        let (sh, hl) = (self.shadow, self.highlight);
        crate::splat::par_rows(img.pixels_mut(), w, |first, chunk| {
            for (j, p) in chunk.iter_mut().enumerate() {
                let i = first + j;
                if p.a == 0 && !self.outside {
                    continue;
                }
                let m = cells.get(i).map_or(0.0, |c| c.1);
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
                    // The profile level read back from the (smoothed) height.
                    let level = edge + cells.get(i).map_or(0.0, |c| c.0) / scale.max(1e-12);
                    let deep = darken * (1.0 - level);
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
                let out_a = if self.outside { b(a) } else { p.a };
                *p = Rgba::new(b(c[0]), b(c[1]), b(c[2]), out_a);
            }
        });
    }
}

/// The last smoothed profile field of [`BevelBoss`] and what it was made from.
static SMOOTH_CACHE: std::sync::Mutex<Option<(u64, std::sync::Arc<Vec<f64>>)>> = std::sync::Mutex::new(None);

/// Eye Candy's smoothing: a Gaussian exp(−(2i / (r + 1))²) along rows, then columns, zero
/// beyond the image. Up to r = 16 the plug-in convolves directly with taps i < max(2, ⌈r⌉),
/// cut at the first tap below 0.1 (about ±0.76(r + 1)); beyond 16 it convolves by FFT with the
/// whole Gaussian (read from EyeCandy4000.8bf: dispatcher 0x10031140, kernel 0x100312f0).
fn eye_candy_blur(src: &[f64], w: usize, h: usize, r: f64) -> Vec<f64> {
    let c = 2.0 / (r + 1.0);
    let tap = |i: usize| (-(i as f64 * c).powi(2)).exp();
    // Up to a radius of 16 the plug-in convolves directly with taps 0..n (n = max(2, ⌈r⌉)),
    // stopping at the first below 0.1; beyond, by FFT with the whole Gaussian.
    let reach = if r <= 16.0 {
        let n = r.ceil().max(2.0) as usize;
        (1..n).find(|&i| tap(i) < 0.1).unwrap_or(n) - 1
    } else {
        ((r + 1.0) * 2.0).ceil() as usize + 1
    };
    let kernel: Vec<f64> = (0..=2 * reach).map(|i| tap(i.abs_diff(reach))).collect();
    let total: f64 = kernel.iter().sum();
    let kernel: Vec<f64> = kernel.iter().map(|k| k / total).collect();
    // Along every row of `data` (rows of `len`), on several threads.
    let rows = |data: &[f64], len: usize| -> Vec<f64> {
        let mut out = vec![0.0; data.len()];
        crate::splat::par_rows(&mut out, len, |first, chunk| {
            for (j, o) in chunk.iter_mut().enumerate() {
                let i = first + j;
                let (line, t) = (i / len, i % len);
                // The kernel's taps that land inside the row, against those samples.
                let lo = reach.saturating_sub(t);
                let hi = (reach + len - t).min(kernel.len());
                let start = line * len + t + lo - reach;
                let (Some(taps), Some(samples)) = (kernel.get(lo..hi), data.get(start..start + (hi - lo))) else {
                    continue;
                };
                *o = taps.iter().zip(samples).map(|(k, v)| k * v).sum();
            }
        });
        out
    };
    let transpose = |data: &[f64], w: usize, h: usize| -> Vec<f64> {
        let mut out = vec![0.0; data.len()];
        for y in 0..h {
            for x in 0..w {
                if let (Some(o), Some(v)) = (out.get_mut(x * h + y), data.get(y * w + x)) {
                    *o = *v;
                }
            }
        }
        out
    };
    let across = rows(src, w);
    let down = rows(&transpose(&across, w, h), h);
    transpose(&down, h, w)
}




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
            // Eye Candy doesn't allow both: with Smear the trail is drawn everywhere.
            outside_only: p.flag("Fl  ", false) && !p.flag("Edg ", true),
        }
    }

    pub fn margin(&self) -> f32 {
        self.length.max(0.0) + 2.0
    }

    /// The trail, as Eye Candy 4000 draws it (structure read from the plug-in, details fitted to
    /// Fireworks MX's renders; docs/behavior/plugins.md): see [`apply_walk`](Self::apply_walk).
    pub fn apply(&self, img: &mut RgbaImage) {
        self.apply_with(img, crate::ColorMath::Classic);
    }

    /// [`apply`](Self::apply); both colour maths compute in f64 and round once (the plug-in's
    /// own rounding isn't known).
    pub fn apply_with(&self, img: &mut RgbaImage, math: crate::ColorMath) {
        self.apply_walk(img, math);
    }
}

impl MotionTrail {
    /// The trail as Eye Candy 4000 draws it: in a frame turned to the direction (rows along it,
    /// sampled bilinearly from the image), walking along the rows with a running alpha and
    /// colour per column, then sampled back (bilinearly) into the image. Each step the row is
    /// resampled (linearly) outward from the object's centre line by 1 + Taper/5000 (so the
    /// trail narrows exponentially and softens a little each step), loses Opacity × 255 / Length
    /// of alpha, and is pulled towards Opacity × 255 by the object's alpha squared
    /// ([`take_object`](Self::take_object)). With Smear Color from Edges the trail goes behind
    /// the object, without it over the object.
    fn apply_walk(&self, img: &mut RgbaImage, _math: crate::ColorMath) {
        let src = img.clone();
        let Some(frame) = self.frame(&src) else { return };
        let trail = self.walk(&src, &frame);
        self.draw_back(img, &src, &frame, &trail);
    }

    /// The frame turned to the direction, covering the object and its trail, and the centre line
    /// the trail narrows towards: the middle of the frame columns holding the object's shape
    /// (pixels at least half opaque), moved by [`centre_offset`](Self::centre_offset).
    fn frame(&self, src: &RgbaImage) -> Option<TrailFrame> {
        let (w, h) = (src.width() as i64, src.height() as i64);
        let steps = self.length.round().clamp(0.0, 2000.0) as i64;
        if steps < 1 || w == 0 || h == 0 {
            return None;
        }
        let a = (self.direction as f64).to_radians();
        let mut f = TrailFrame {
            u: (a.cos(), -a.sin()),
            v: (a.sin(), a.cos()),
            i0: 0,
            j0: 0,
            rows: 0,
            cols: 0,
            centre: 0.0,
        };
        let (mut i_lo, mut i_hi, mut j_lo, mut j_hi) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for (k, p) in src.pixels().iter().enumerate() {
            if p.a > 0 {
                let (fi, fj) = f.to_frame((k as i64 % w) as f64 + 0.5, (k as i64 / w) as f64 + 0.5);
                (i_lo, i_hi, j_lo, j_hi) = (i_lo.min(fi), i_hi.max(fi), j_lo.min(fj), j_hi.max(fj));
            }
        }
        if i_lo > i_hi {
            return None;
        }
        f.i0 = i_lo.floor() as i64 - 2;
        f.j0 = j_lo.floor() as i64 - 2;
        f.rows = (i_hi.ceil() as i64 + steps + 2 - f.i0 + 1) as usize;
        f.cols = (j_hi.ceil() as i64 + 2 - f.j0 + 1) as usize;
        let (mut k_lo, mut k_hi) = (i64::MAX, i64::MIN);
        for r in 0..f.rows as i64 {
            for c in 0..f.cols as i64 {
                let (x, y) = f.point(f.i0 + r, (f.j0 + c) as f64);
                if premul_sample(src, x, y)[3] >= 127.5 {
                    (k_lo, k_hi) = (k_lo.min(f.j0 + c), k_hi.max(f.j0 + c));
                }
            }
        }
        if k_lo > k_hi {
            return None;
        }
        f.centre = (k_lo + k_hi) as f64 / 2.0 + self.centre_offset();
        Some(f)
    }

    /// Where the centre line sits, in frame columns, from the middle of the object's shape: fitted
    /// on Wine renders of a soft-edged disc at every 15° and bars at the axis directions (exact
    /// there). Off the axes it follows −½ + 0.296 cos θ + 0.451 sin θ (mean residual 0.11
    /// columns); the four axis directions, which the plug-in treats apart, sit off that curve.
    fn centre_offset(&self) -> f64 {
        let d = (self.direction as f64).rem_euclid(360.0);
        let axes = [(0.0, 0.5), (90.0, 0.0), (180.0, -0.5), (270.0, -1.5)];
        if let Some(&(_, c)) = axes.iter().find(|(a, _)| *a == d) {
            return c;
        }
        let a = d.to_radians();
        -0.5 + 0.296 * a.cos() + 0.451 * a.sin()
    }

    /// The walk along the frame's rows: per column a running alpha and (premultiplied) colour.
    fn walk(&self, src: &RgbaImage, f: &TrailFrame) -> Vec<[f64; 4]> {
        let opacity = (self.opacity as f64 / 100.0).clamp(0.0, 1.0);
        let grow = 1.0 + (self.taper as f64 / 100.0).clamp(0.0, 1.0) * 0.02;
        let fade = opacity * 255.0 / self.length.max(1e-3) as f64;
        let mut trail = vec![[0.0f64; 4]; f.rows * f.cols];
        let mut state = vec![[0.0f64; 4]; f.cols];
        for r in 0..f.rows {
            if grow != 1.0 {
                state = f.widen(&state, grow);
            }
            for (c, st) in state.iter_mut().enumerate() {
                // Fade; the colour stays.
                let before = st[3];
                let k = if before > 0.0 { (before - fade).max(0.0) / before } else { 0.0 };
                for v in st.iter_mut() {
                    *v *= k;
                }
                let (x, y) = f.point(f.i0 + r as i64, (f.j0 + c as i64) as f64);
                self.take_object(st, premul_sample(src, x, y), opacity);
            }
            if let Some(row) = trail.get_mut(r * f.cols..(r + 1) * f.cols) {
                row.copy_from_slice(&state);
            }
        }
        trail
    }

    /// The object's pixel joins the running state: the alpha moves towards Opacity × 255 by
    /// the pixel's alpha squared (exact on a soft-edged disc, the halo probes, to rounding).
    /// With Smear the colour moves the same way (premultiplied); without it the colour follows
    /// the alpha the pixel adds, so an opaque object passes 1/Length of its colour a step.
    fn take_object(&self, st: &mut [f64; 4], obj: [f64; 4], opacity: f64) {
        let rate = (obj[3] / 255.0).powi(2);
        let cur = st[3];
        let target = 255.0 * opacity;
        if rate <= 0.0 || target <= cur {
            return;
        }
        let new_a = cur + (target - cur) * rate;
        let ocol = [0, 1, 2].map(|q| obj[q] / obj[3] * 255.0);
        if self.smear {
            for q in 0..3 {
                if let (Some(v), Some(c)) = (st.get_mut(q), ocol.get(q)) {
                    *v = *v * (1.0 - rate) + c * target / 255.0 * rate;
                }
            }
            st[3] = new_a;
        } else {
            let gain = new_a - cur;
            let col = [0, 1, 2].map(|q| if cur > 0.0 { (st[q] / cur * 255.0 * cur + ocol[q] * gain) / new_a } else { ocol[q] });
            *st = [col[0] * new_a / 255.0, col[1] * new_a / 255.0, col[2] * new_a / 255.0, new_a];
        }
    }

    /// The trail sampled back (bilinearly) into the image: behind the object with Smear or
    /// Draw Only Outside Selection, otherwise over it.
    fn draw_back(&self, img: &mut RgbaImage, src: &RgbaImage, f: &TrailFrame, trail: &[[f64; 4]]) {
        let w = img.width() as i64;
        for (k, p) in img.pixels_mut().iter_mut().enumerate() {
            let (x, y) = (k as i64 % w, k as i64 / w);
            let t = f.read(trail, x as f64 + 0.5, y as f64 + 0.5);
            let ta = t[3];
            let own = src.get(x, y).unwrap_or_default();
            if ta <= 0.0 {
                continue;
            }
            let tcol = [0, 1, 2].map(|q| t[q] / ta * 255.0);
            let (oa, tal) = (own.a as f64 / 255.0, (ta / 255.0).min(1.0));
            let oc = [own.r, own.g, own.b].map(f64::from);
            // Behind the object with Smear or Draw Only Outside Selection (which leaves the object as
            // it was: SOLAR_planet.png 100%), otherwise over it.
            let (top, top_a, bot, bot_a) = if self.smear || self.outside_only { (oc, oa, tcol, tal) } else { (tcol, tal, oc, oa) };
            let out_a = top_a + bot_a * (1.0 - top_a);
            if out_a <= 0.0 {
                continue;
            }
            let ch = |q: usize| ((top[q] * top_a + bot[q] * bot_a * (1.0 - top_a)) / out_a).round().clamp(0.0, 255.0) as u8;
            *p = Rgba::new(ch(0), ch(1), ch(2), (out_a * 255.0).round().clamp(0.0, 255.0) as u8);
        }
    }
}

/// Motion Trail's frame: point (i, j) is the image point O + i u + j v (O the first pixel's
/// centre, u along the direction, v across it); rows i0.., columns j0...
struct TrailFrame {
    u: (f64, f64),
    v: (f64, f64),
    i0: i64,
    j0: i64,
    rows: usize,
    cols: usize,
    centre: f64,
}

impl TrailFrame {
    /// Frame cell (i, j) is centred on image point (i + ½) u + (j + ½) v: the frame is the image
    /// turned about its corner, both grids with their pixels' centres at halves (fitted on Wine
    /// renders at 300°: 1.48 → 0.44 levels; the same as before for the axis directions).
    fn origin(&self) -> (f64, f64) {
        (0.5 * (self.u.0 + self.v.0), 0.5 * (self.u.1 + self.v.1))
    }

    fn to_frame(&self, x: f64, y: f64) -> (f64, f64) {
        let (ox, oy) = self.origin();
        let (dx, dy) = (x - ox, y - oy);
        (dx * self.u.0 + dy * self.u.1, dx * self.v.0 + dy * self.v.1)
    }

    fn point(&self, i: i64, j: f64) -> (f64, f64) {
        let (ox, oy) = self.origin();
        (ox + i as f64 * self.u.0 + j * self.v.0, oy + i as f64 * self.u.1 + j * self.v.1)
    }

    /// A row read outward from the centre line by `grow` (linear between columns).
    fn widen(&self, prev: &[[f64; 4]], grow: f64) -> Vec<[f64; 4]> {
        let at = |k: f64| -> [f64; 4] {
            if k < 0.0 || k >= self.cols as f64 { [0.0; 4] } else { prev.get(k as usize).copied().unwrap_or([0.0; 4]) }
        };
        (0..self.cols)
            .map(|c| {
                let j = (self.j0 + c as i64) as f64;
                let s = self.centre + (j - self.centre) * grow - self.j0 as f64;
                let (sf, t) = (s.floor(), s - s.floor());
                let (lo, hi) = (at(sf), at(sf + 1.0));
                [0, 1, 2, 3].map(|q| lo[q] * (1.0 - t) + hi[q] * t)
            })
            .collect()
    }

    /// The walked trail at image point (x, y), bilinear between frame cells.
    fn read(&self, trail: &[[f64; 4]], x: f64, y: f64) -> [f64; 4] {
        let (fi, fj) = self.to_frame(x, y);
        let (ri, cj) = (fi - self.i0 as f64, fj - self.j0 as f64);
        let (rf, cf) = (ri.floor(), cj.floor());
        let (tr, tc) = (ri - rf, cj - cf);
        let at = |r: f64, c: f64| -> [f64; 4] {
            if r < 0.0 || c < 0.0 || r >= self.rows as f64 || c >= self.cols as f64 {
                [0.0; 4]
            } else {
                trail.get(r as usize * self.cols + c as usize).copied().unwrap_or([0.0; 4])
            }
        };
        let mut t = [0.0f64; 4];
        for (dr, dc, wt) in [(0.0, 0.0, (1.0 - tr) * (1.0 - tc)), (1.0, 0.0, tr * (1.0 - tc)), (0.0, 1.0, (1.0 - tr) * tc), (1.0, 1.0, tr * tc)] {
            if wt > 0.0 {
                let v = at(rf + dr, cf + dc);
                for (o, q) in t.iter_mut().zip(v) {
                    *o += q * wt;
                }
            }
        }
        t
    }
}

/// The image at point (x, y) (pixel centres at half coordinates), bilinear, premultiplied colour,
/// 0..=255.
fn premul_sample(src: &RgbaImage, px: f64, py: f64) -> [f64; 4] {
    let (x, y) = (px - 0.5, py - 0.5);
    let (xf, yf) = (x.floor(), y.floor());
    let (fx, fy) = (x - xf, y - yf);
    let mut acc = [0.0f64; 4];
    for (dx, dy, wt) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
        if wt <= 0.0 {
            continue;
        }
        if let Some(q) = src.get(xf as i64 + dx, yf as i64 + dy) {
            let a = q.a as f64;
            acc[0] += q.r as f64 * a / 255.0 * wt;
            acc[1] += q.g as f64 * a / 255.0 * wt;
            acc[2] += q.b as f64 * a / 255.0 * wt;
            acc[3] += a * wt;
        }
    }
    acc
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
    /// Seamless Tile: the pattern repeats across the object's image.
    pub tile: bool,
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
            tile: p.flag("TIle", false),
        }
    }

    pub fn apply(&self, img: &mut RgbaImage) {
        let (w, h) = (img.width(), img.height());
        self.apply_at(img, (0, 0), (w, h));
    }

    /// Marble over an object whose pixel rectangle starts at `origin` in `img` and is `size`
    /// big: the pattern is anchored at the rectangle's top-left, and Seamless Tile repeats it
    /// across the rectangle.
    ///
    /// As Eye Candy 4000 computes it (read from the plug-in; every probe matches Fireworks MX
    /// exactly): two noise fields of Vein Size cells, the veins' [`GradientNoise::eye_candy`]
    /// fractal (octave persistence 0.25 + Roughness/200) and, seeded 4 higher, a one-octave
    /// field c that thins them. A pixel's bedrock amount is
    /// v = 1 − (1 − clamp(|veins| + max(0, c + 0.7 − Coverage/100), 0, 1))^(10 − 0.09·Thickness),
    /// its colour the vein colour moved towards the bedrock's by v (rounded), its alpha kept.
    ///
    /// [`GradientNoise::eye_candy`]: crate::splat::GradientNoise::eye_candy
    pub fn apply_at(&self, img: &mut RgbaImage, origin: (i64, i64), size: (u32, u32)) {
        let w = img.width() as usize;
        if w == 0 || img.height() == 0 {
            return;
        }
        let seed = self.seed as i64;
        let cell = (self.vein_size as f64).max(1.0);
        let tile = self.tile.then_some((size.0.max(1) as f64, size.1.max(1) as f64));
        let persistence = 0.25 + (self.roughness as f64).clamp(0.0, 100.0) * 0.005;
        let veins = crate::splat::GradientNoise::eye_candy(seed, cell, persistence, tile);
        let thin = crate::splat::GradientNoise::eye_candy(seed + 4, cell, persistence, tile);
        let shift = 0.7 - (self.coverage as f64).clamp(0.0, 100.0) * 0.01;
        let power = 10.0 - (self.thickness as f64).clamp(0.0, 100.0) * 0.09;
        let (bed, vein) = (self.bedrock, self.vein);
        crate::splat::par_rows(img.pixels_mut(), w, |first, chunk| {
            for (k, p) in chunk.iter_mut().enumerate() {
                if p.a == 0 {
                    continue;
                }
                let i = first + k;
                let x = (i % w) as i64 - origin.0;
                let y = (i / w) as i64 - origin.1;
                let (x, y) = (x as f64, y as f64);
                let c = thin.single(x, y);
                let b = (veins.at(x, y).abs() + (c + shift).max(0.0)).clamp(0.0, 1.0);
                let v = 1.0 - (1.0 - b).powf(power);
                let ch = |vc: u8, bc: u8| (vc as f64 + (bc as f64 - vc as f64) * v + 0.5).floor().clamp(0.0, 255.0) as u8;
                *p = Rgba::new(ch(vein.r, bed.r), ch(vein.g, bed.g), ch(vein.b, bed.b), p.a);
            }
        });
    }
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
        // A 200 px bar trailing down at taper 100: each step widens the read by 1.02, and the
        // trail's summed width follows 0.98^k as measured in Fireworks MX.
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
    fn motion_trail_soft_pixels_pull_by_alpha_squared() {
        // A half-opaque row trailing down at Opacity 100, Length 100, Taper 0: the row pulls the
        // trail to 255 × (128/255)² = 64.25, which then fades by 2.55 a pixel.
        let mut img = RgbaImage::new(40, 40, Rgba::TRANSPARENT);
        for x in 10..30 {
            img.set(x, 5, Rgba::new(0, 0, 0, 128));
        }
        let kv = params(&[
            ("external_filter_key__Drct", "270"),
            ("external_filter_key__Lngt", "3130302e303020706978656c73 0"),
            ("external_filter_key__TApe", "0"),
            ("external_filter_key__Opct", "100"),
        ]);
        MotionTrail::parse(&Params(&kv)).apply(&mut img);
        assert_eq!(img.get(20, 6).unwrap().a, 62);
        assert_eq!(img.get(20, 15).unwrap().a, 39);
    }

    #[test]
    fn marble_matches_fireworks_mx() {
        // Fireworks MX's defaults (size 50, coverage 50, thickness 30, roughness 50, seed 1) on
        // an opaque 400 x 300 bitmap, black bedrock and yellow veins: pixels of its render, with
        // and without Seamless Tile.
        let marble = |tile| Marble {
            bedrock: Rgba::new(0, 0, 0, 255),
            vein: Rgba::new(255, 255, 0, 255),
            vein_size: 50.0,
            coverage: 50.0,
            thickness: 30.0,
            roughness: 50.0,
            seed: 1,
            tile,
        };
        for (tile, want) in [
            (false, [((0, 0), 159), ((57, 33), 8), ((176, 150), 207), ((250, 120), 0), ((399, 299), 1)]),
            (true, [((0, 0), 52), ((57, 33), 5), ((176, 150), 188), ((399, 299), 46), ((399, 299), 46)]),
        ] {
            let mut img = RgbaImage::new(400, 300, Rgba::new(128, 128, 128, 255));
            marble(tile).apply(&mut img);
            for ((x, y), v) in want {
                assert_eq!(img.get(x, y).unwrap(), Rgba::new(v, v, 0, 255), "tile {tile} at {x},{y}");
            }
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
    fn motion_trail_without_smear_carries_the_colour() {
        // A bar, red at its back (left) and blue at its front, trailing right with Smear off: the
        // colour walks from red towards blue by 1/40 a pixel over the blue half, and the trail
        // beyond carries that mix.
        let mut img = RgbaImage::new(90, 40, Rgba::TRANSPARENT);
        for y in 5..35 {
            for x in 10..30 {
                let c = if x < 20 { Rgba::new(255, 0, 0, 255) } else { Rgba::new(0, 0, 255, 255) };
                img.set(x, y, c);
            }
        }
        let kv = params(&[
            ("external_filter_key__Drct", "0"),
            ("external_filter_key__Lngt", "34302e303020706978656c73 0"),
            ("external_filter_key__TApe", "0"),
            ("external_filter_key__Opct", "100"),
            ("external_filter_key__0x45646720", "false"),
        ]);
        let m = MotionTrail::parse(&Params(&kv));
        assert!(!m.smear);
        m.apply_with(&mut img, crate::ColorMath::Precise);
        let blue = 1.0 - (39.0f64 / 40.0).powi(10);
        let p = img.get(40, 20).unwrap();
        assert!((p.b as f64 - 255.0 * blue).abs() < 3.0, "{p:?}");
        assert!((p.r as f64 - 255.0 * (1.0 - blue)).abs() < 3.0, "{p:?}");
        // Over the object too: its front pixel shows the carried colour, not plain blue.
        assert!(img.get(29, 20).unwrap().r > 150);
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
