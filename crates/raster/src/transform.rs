//! 2D affine transforms (symbol instances, the Transform tools).

// Pixel and geometry math: indices come from image sizes and loop bounds, which
// clippy::indexing_slicing can't see, so it would flag nearly every line.
#![allow(clippy::indexing_slicing)]

use crate::image::{Rgba, RgbaImage};

/// A 2D transform in Fireworks' `MTXv` form (row vector times a 3x3 matrix): with
/// `w = g*x + h*y + i`, `x' = (a*x + c*y + e) / w`, `y' = (b*x + d*y + f) / w`.
/// a=M00, b=M01, g=M02, c=M10, d=M11, h=M12, e=M20, f=M21, i=M22. `g`, `h` and `i` are the
/// perspective terms (0, 0, 1 for an affine transform; Fireworks' Distort/perspective sets them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
    pub g: f64,
    pub h: f64,
    pub i: f64,
}

impl Default for Affine {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Affine {
    pub const IDENTITY: Affine = Affine {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
        g: 0.0,
        h: 0.0,
        i: 1.0,
    };

    pub fn translate(dx: f64, dy: f64) -> Self {
        Affine {
            e: dx,
            f: dy,
            ..Self::IDENTITY
        }
    }

    /// The transform taking the rectangle (`x`, `y`, `w`, `h`) onto the quadrilateral
    /// `quad` = [top-left, top-right, bottom-right, bottom-left] (a perspective transform in
    /// general; affine when the quad is a parallelogram). `None` for degenerate input.
    pub fn rect_to_quad(rect: (f64, f64, f64, f64), quad: [(f64, f64); 4]) -> Option<Affine> {
        let (x, y, w, h) = rect;
        if w.abs() < 1e-9 || h.abs() < 1e-9 {
            return None;
        }
        // Unit square -> quad (Heckbert's square-to-quad).
        let [(x0, y0), (x1, y1), (x2, y2), (x3, y3)] = quad;
        let (sx, sy) = (x0 - x1 + x2 - x3, y0 - y1 + y2 - y3);
        let unit = if sx.abs() < 1e-9 && sy.abs() < 1e-9 {
            Affine {
                a: x1 - x0,
                b: y1 - y0,
                c: x3 - x0,
                d: y3 - y0,
                e: x0,
                f: y0,
                ..Self::IDENTITY
            }
        } else {
            let (dx1, dx2, dy1, dy2) = (x1 - x2, x3 - x2, y1 - y2, y3 - y2);
            let den = dx1 * dy2 - dx2 * dy1;
            if den.abs() < 1e-12 {
                return None;
            }
            let g = (sx * dy2 - dx2 * sy) / den;
            let hh = (dx1 * sy - sx * dy1) / den;
            Affine {
                a: x1 - x0 + g * x1,
                b: y1 - y0 + g * y1,
                g,
                c: x3 - x0 + hh * x3,
                d: y3 - y0 + hh * y3,
                h: hh,
                e: x0,
                f: y0,
                i: 1.0,
            }
        };
        let to_unit = Affine {
            a: 1.0 / w,
            d: 1.0 / h,
            e: -x / w,
            f: -y / h,
            ..Self::IDENTITY
        };
        Some(unit.then(&to_unit))
    }

    /// Row-major 3x3 (row-vector convention).
    fn rows(&self) -> [[f64; 3]; 3] {
        [
            [self.a, self.b, self.g],
            [self.c, self.d, self.h],
            [self.e, self.f, self.i],
        ]
    }

    fn from_rows(m: [[f64; 3]; 3]) -> Self {
        let [[a, b, g], [c, d, h], [e, f, i]] = m;
        Affine {
            a,
            b,
            c,
            d,
            e,
            f,
            g,
            h,
            i,
        }
    }

    /// True when there is no perspective (the last column is 0, 0, i).
    pub fn is_affine(&self) -> bool {
        self.g.abs() < 1e-12 && self.h.abs() < 1e-12
    }

    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        let w = self.g * x + self.h * y + self.i;
        let w = if w.abs() < 1e-12 { 1e-12_f64.copysign(w) } else { w };
        (
            (self.a * x + self.c * y + self.e) / w,
            (self.b * x + self.d * y + self.f) / w,
        )
    }

    /// `self` after `first`: apply(then(first)) = self.apply(first.apply(p)).
    pub fn then(&self, first: &Affine) -> Affine {
        let (p, q) = (first.rows(), self.rows());
        let mut m = [[0.0; 3]; 3];
        for (r, row) in m.iter_mut().enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                *cell = (0..3).map(|k| p[r][k] * q[k][c]).sum();
            }
        }
        Self::from_rows(m)
    }

    /// This without the float noise turns leave: 45 degrees and back gives a tilt of 1e-16, which
    /// is none (what is upright is drawn and shown differently from what is turned).
    pub fn tidied(self) -> Affine {
        if !self.is_affine() {
            return self;
        }
        let least = 1e-9 * [self.a, self.b, self.c, self.d].iter().fold(0.0, |m: f64, v| m.max(v.abs()));
        let tidy = |v: f64| if v.abs() < least { 0.0 } else { v };
        Affine { a: tidy(self.a), b: tidy(self.b), c: tidy(self.c), d: tidy(self.d), ..self }
    }

    /// The affine transform taking each point of `from` to the same point of `to` (within
    /// `tol` pixels), if there is one (at least three points, not all on a line).
    pub fn fit(from: &[(f64, f64)], to: &[(f64, f64)], tol: f64) -> Option<Affine> {
        if from.len() != to.len() || from.len() < 3 {
            return None;
        }
        // The three points spanning the largest triangle.
        let n = from.len().min(64);
        let mut best = (0.0, 0, 1, 2);
        for i in 0..n {
            for j in i + 1..n {
                for k in j + 1..n {
                    let (p, q, r) = (from[i], from[j], from[k]);
                    let v = ((q.0 - p.0) * (r.1 - p.1) - (r.0 - p.0) * (q.1 - p.1)).abs();
                    if v > best.0 {
                        best = (v, i, j, k);
                    }
                }
            }
        }
        let (v, i, j, k) = best;
        if v < 1e-6 {
            return None;
        }
        let (p, q, r) = (from[i], from[j], from[k]);
        let det = p.0 * (q.1 - r.1) - p.1 * (q.0 - r.0) + (q.0 * r.1 - r.0 * q.1);
        // Solve u = x * s + y * t + w for the three points.
        let solve = |u0: f64, u1: f64, u2: f64| {
            let s = (u0 * (q.1 - r.1) - p.1 * (u1 - u2) + (u1 * r.1 - u2 * q.1)) / det;
            let t = (p.0 * (u1 - u2) - u0 * (q.0 - r.0) + (q.0 * u2 - r.0 * u1)) / det;
            let w = (p.0 * (q.1 * u2 - r.1 * u1) - p.1 * (q.0 * u2 - r.0 * u1)
                + u0 * (q.0 * r.1 - r.0 * q.1))
                / det;
            (s, t, w)
        };
        let (a, c, e) = solve(to[i].0, to[j].0, to[k].0);
        let (b, d, f) = solve(to[i].1, to[j].1, to[k].1);
        let m = Affine {
            a,
            b,
            c,
            d,
            e,
            f,
            ..Affine::IDENTITY
        };
        from.iter()
            .zip(to)
            .all(|(&(x, y), &(tx, ty))| {
                let (mx, my) = m.apply(x, y);
                (mx - tx).abs() <= tol && (my - ty).abs() <= tol
            })
            .then_some(m)
    }

    /// Determinant of the linear (2x2) part, normalised by i.
    pub fn det(&self) -> f64 {
        (self.a * self.d - self.b * self.c) / (self.i * self.i).max(1e-24)
    }

    pub fn invert(&self) -> Option<Affine> {
        let m = self.rows();
        let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
        if det.abs() < 1e-12 || !det.is_finite() {
            return None;
        }
        let cof = |r0: usize, r1: usize, c0: usize, c1: usize| m[r0][c0] * m[r1][c1] - m[r0][c1] * m[r1][c0];
        let inv = [
            [
                cof(1, 2, 1, 2) / det,
                -cof(0, 2, 1, 2) / det,
                cof(0, 1, 1, 2) / det,
            ],
            [
                -cof(1, 2, 0, 2) / det,
                cof(0, 2, 0, 2) / det,
                -cof(0, 1, 0, 2) / det,
            ],
            [
                cof(1, 2, 0, 1) / det,
                -cof(0, 2, 0, 1) / det,
                cof(0, 1, 0, 1) / det,
            ],
        ];
        Some(Self::from_rows(inv))
    }

    /// Average linear scale (for stroke widths and effect sizes).
    pub fn scale(&self) -> f64 {
        self.det().abs().sqrt()
    }

    /// Bounding box (x, y, w, h) of the transformed rectangle.
    pub fn map_rect(&self, x: f64, y: f64, w: f64, h: f64) -> (f64, f64, f64, f64) {
        let pts = [
            self.apply(x, y),
            self.apply(x + w, y),
            self.apply(x, y + h),
            self.apply(x + w, y + h),
        ];
        let x0 = pts.iter().map(|p| p.0).fold(f64::MAX, f64::min);
        let y0 = pts.iter().map(|p| p.1).fold(f64::MAX, f64::min);
        let x1 = pts.iter().map(|p| p.0).fold(f64::MIN, f64::max);
        let y1 = pts.iter().map(|p| p.1).fold(f64::MIN, f64::max);
        (x0, y0, x1 - x0, y1 - y0)
    }
}

/// How pixels are resampled when an image is scaled (Fireworks MX's Image Size dialog offers
/// these four; its preference `ImageSizeTransformMode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Resample {
    #[default]
    Bicubic,
    Bilinear,
    /// A softer cubic (B-spline): smooth, slightly blurred.
    Soft,
    NearestNeighbor,
}

impl Resample {
    pub const ALL: [Resample; 4] = [Self::Bicubic, Self::Bilinear, Self::Soft, Self::NearestNeighbor];

    /// As Fireworks MX names it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Bicubic => "Bicubic",
            Self::Bilinear => "Bilinear",
            Self::Soft => "Soft",
            Self::NearestNeighbor => "Nearest Neighbor",
        }
    }

    /// Stable key for preferences.
    pub fn key(self) -> &'static str {
        match self {
            Self::Bicubic => "bicubic",
            Self::Bilinear => "bilinear",
            Self::Soft => "soft",
            Self::NearestNeighbor => "nearest",
        }
    }

    pub fn from_key(k: &str) -> Self {
        Self::ALL.into_iter().find(|m| m.key() == k).unwrap_or_default()
    }

    /// Fireworks' number for it (`EditTransformMode` in its preferences, measured 2026-12-06:
    /// 1 Bicubic, 4 Nearest Neighbor; 2 and 3 in the dialog's order), also FireCraft's `FCIi`.
    pub fn fw_code(self) -> i64 {
        match self {
            Self::Bicubic => 1,
            Self::Bilinear => 2,
            Self::Soft => 3,
            Self::NearestNeighbor => 4,
        }
    }

    pub fn from_fw_code(code: i64) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.fw_code() == code)
    }
}

/// Transform an image placed at (`x`, `y`): returns the new image and its integer position.
/// Bilinear sampling on premultiplied colour. `None` for degenerate or huge results.
pub fn transform_image(img: &RgbaImage, x: i64, y: i64, m: &Affine) -> Option<(RgbaImage, i64, i64)> {
    transform_image_with(img, x, y, m, Resample::Bilinear)
}

/// [`transform_image`] with a choice of resampling.
pub fn transform_image_with(
    img: &RgbaImage,
    x: i64,
    y: i64,
    m: &Affine,
    method: Resample,
) -> Option<(RgbaImage, i64, i64)> {
    transform_image_in(img, x, y, m, method, None)
}

/// [`transform_image_with`] for a bitmap drawn through a symbol instance's matrix: Bicubic as
/// Fireworks MX draws it ([`stretch`], [`turn`]), on whole pixels. (A bitmap moved or resized
/// itself keeps the exact place and size asked for: Ctrl's sub-pixel moves.)
pub fn transform_instance_image(
    img: &RgbaImage,
    x: i64,
    y: i64,
    m: &Affine,
    method: Resample,
) -> Option<(RgbaImage, i64, i64)> {
    m.invert()?;
    if method == Resample::Bicubic && m.is_affine() && !whole_pixels(m) {
        // (Flips are drawn as turns are.)
        let upright = m.b == 0.0 && m.c == 0.0 && m.a > 0.0 && m.d > 0.0;
        return if upright { stretch(img, x, y, m) } else { turn(img, x, y, m) };
    }
    transform_image_in(img, x, y, m, method, None)
}

/// The whole pixels (x, y, w, h) an instance's bitmap, `w` x `h` at (x, y), is drawn on through `m`
/// ([`transform_instance_image`]); `None` where it isn't put on whole ones.
pub fn instance_image_box(x: i64, y: i64, (w, h): (u32, u32), m: &Affine, method: Resample) -> Option<(f64, f64, f64, f64)> {
    (method == Resample::Bicubic && m.is_affine() && m.invert().is_some()).then(|| stretched_box(x, y, (w, h), m))
}

/// Where [`stretch`] and [`turn`] put a picture: its size rounded up, on the whole pixel nearest its place.
fn stretched_box(x: i64, y: i64, (w, h): (u32, u32), m: &Affine) -> (f64, f64, f64, f64) {
    let (bx, by, bw, bh) = m.map_rect(x as f64, y as f64, f64::from(w), f64::from(h));
    // Files keep a matrix to six digits: 300 pixels at 0.666667 are 200, not 201.
    let size = |v: f64| (v - 1e-3).ceil().clamp(1.0, 1e12);
    let place = |v: f64| (v + 0.5 + 1e-6).floor().clamp(-1e12, 1e12);
    (place(bx), place(by), size(bw), size(bh))
}

/// [`transform_image_with`], only the part within `window` (left, top, right, bottom): strong
/// perspective can spread a small picture over a hundred million pixels, few of them on the canvas.
/// With nothing in the window, a single transparent pixel there.
pub fn transform_image_in(
    img: &RgbaImage,
    x: i64,
    y: i64,
    m: &Affine,
    method: Resample,
    window: Option<(i64, i64, i64, i64)>,
) -> Option<(RgbaImage, i64, i64)> {
    let inv = m.invert()?;
    let (bx, by, bw, bh) = m.map_rect(x as f64, y as f64, img.width() as f64, img.height() as f64);
    // A tolerance keeps float noise (an exact 90 degree turn landing on 9.999999) from adding
    // an empty row or column.
    const EPS: f64 = 1e-6;
    // (Next to a perspective's horizon the bounds can be beyond any number of pixels.)
    let px = |v: f64| v.clamp(-1e12, 1e12) as i64;
    let (mut x0, mut y0) = (px((bx + EPS).floor()), px((by + EPS).floor()));
    let (mut x1, mut y1) = (px((bx + bw - EPS).ceil()), px((by + bh - EPS).ceil()));
    if let Some((l, t, r, b)) = window {
        (x0, y0, x1, y1) = (x0.max(l), y0.max(t), x1.min(r), y1.min(b));
        if x1 <= x0 || y1 <= y0 {
            return Some((RgbaImage::new(1, 1, Rgba::TRANSPARENT), l, t));
        }
    }
    let (w, h) = (x1 - x0, y1 - y0);
    if w <= 0 || h <= 0 || w.saturating_mul(h) > 1 << 28 {
        return None;
    }
    let mut out = RgbaImage::new(w as u32, h as u32, Rgba::TRANSPARENT);
    // Turns by 90 degrees, flips and whole-pixel moves put every pixel exactly on another: copy
    // them, whatever the method (a soft kernel would otherwise blur them).
    let method = if whole_pixels(m) { Resample::NearestNeighbor } else { method };
    // Shrinking: every source pixel under the output pixel counts (a kernel stretched over its
    // footprint), not just the 2 x 2 or 4 x 4 nearest its centre, which skipped most of them
    // and left shrunk symbols jagged (bolBadge.png at 20.8%).
    if let Some(shrink) = Shrink::plan(m, method, img) {
        // Scaled without turning: the same weights, one axis at a time (about ten times less
        // work: bolBadge.png's 733 px badge at 20.8% took 60 ms drawn in two dimensions).
        if m.b == 0.0 && m.c == 0.0 && inv.b == 0.0 && inv.c == 0.0 {
            shrink.resample_scaled(&inv, (x, y), (x0, y0), &mut out);
            return Some((out, x0, y0));
        }
        each_pixel(&mut out, |tx, ty| {
            let (sx, sy) = inv.apply((x0 + tx) as f64 + 0.5, (y0 + ty) as f64 + 0.5);
            shrink.sample(sx - x as f64 - 0.5, sy - y as f64 - 0.5)
        });
        return Some((out, x0, y0));
    }
    // Where the picture has pixels lands on a part of the box only: a small one in a strong perspective.
    // (The nearest pixel's color is taken even if it's transparent.)
    let used = if method == Resample::NearestNeighbor {
        (0, 0, img.width(), img.height())
    } else {
        let Some(used) = img.content_rect() else { return Some((out, x0, y0)) };
        used
    };
    // (Three pixels to spare: the kernels reach two.)
    let (l, t) = ((x + i64::from(used.0)) as f64 - 3.0, (y + i64::from(used.1)) as f64 - 3.0);
    let shape = Outline::of((l, t, l + f64::from(used.2) + 6.0, t + f64::from(used.3) + 6.0), m);
    each_pixel_in(&mut out, |ty, w| shape.as_ref().map_or((0, w), |s| s.span((y0 + ty) as f64 + 0.5, x0, w)), |tx, ty| {
        let (sx, sy) = inv.apply((x0 + tx) as f64 + 0.5, (y0 + ty) as f64 + 0.5);
        let (sx, sy) = (sx - x as f64 - 0.5, sy - y as f64 - 0.5);
        match method {
            Resample::Bilinear => sample(img, sx, sy),
            Resample::NearestNeighbor => {
                img.get(sx.round() as i64, sy.round() as i64).unwrap_or(Rgba::TRANSPARENT)
            }
            Resample::Bicubic => sample_cubic(img, sx, sy, catmull_rom, Rim::Clean),
            Resample::Soft => sample_cubic(img, sx, sy, b_spline, Rim::Clean),
        }
    });
    Some((out, x0, y0))
}

/// Set each pixel (x, y) of `out` to what `f` makes of its place, on several threads if it's big.
fn each_pixel(out: &mut RgbaImage, f: impl Fn(i64, i64) -> Rgba + Sync) {
    each_pixel_in(out, |_, w| (0, w), f);
}

/// [`each_pixel`], in each row only from..to, which `span` tells for (y, the width).
fn each_pixel_in(out: &mut RgbaImage, span: impl Fn(i64, usize) -> (usize, usize) + Sync, f: impl Fn(i64, i64) -> Rgba + Sync) {
    let w = out.width().max(1) as usize;
    crate::splat::par_bands(out.pixels_mut(), w, |first, part| {
        for (k, row) in part.chunks_mut(w).enumerate() {
            let y = (first / w + k) as i64;
            let (from, to) = span(y, row.len());
            for (x, p) in row.iter_mut().enumerate().take(to).skip(from) {
                *p = f(x as i64, y);
            }
        }
    });
}

/// Where a matrix puts a rectangle, to draw only there: in a perspective that can be a small, slanted part
/// of the box around it.
pub struct Outline([(f64, f64); 4]);

impl Outline {
    /// `rect` (left, top, right, bottom) through `m`; `None` if not all of it is on this side of the
    /// perspective's horizon.
    pub fn of((x0, y0, x1, y1): (f64, f64, f64, f64), m: &Affine) -> Option<Self> {
        let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        let depth = |p: &(f64, f64)| (m.g * p.0 + m.h * p.1 + m.i) * m.i.signum();
        corners.iter().all(|p| depth(p) > 1e-6).then(|| Self(corners.map(|p| m.apply(p.0, p.1))))
    }

    /// The pixels from..to it may touch in the row whose middle is at `y`, of `width` pixels from `left`
    /// on; a pixel or more to spare each way.
    pub fn span(&self, y: f64, left: i64, width: usize) -> (usize, usize) {
        let (top, bottom) = (y - 1.5, y + 1.5);
        let (mut from, mut to) = (f64::MAX, f64::MIN);
        for (a, b) in self.0.iter().zip(self.0.iter().cycle().skip(1)) {
            let (a, b) = if a.1 <= b.1 { (a, b) } else { (b, a) };
            if b.1 < top || a.1 > bottom {
                continue;
            }
            // The part of this side within the row.
            let at = |y: f64| a.0 + (b.0 - a.0) * ((y - a.1) / (b.1 - a.1)).clamp(0.0, 1.0);
            for x in if b.1 > a.1 { [at(top), at(bottom)] } else { [a.0, b.0] } {
                (from, to) = (from.min(x), to.max(x));
            }
        }
        if from > to {
            return (0, 0);
        }
        let place = |x: f64| (x - left as f64).clamp(0.0, width as f64) as usize;
        (place((from - 1.5).floor()), place((to + 1.5).ceil()))
    }
}

/// One output pixel of [`stretch`] along an axis: the first source pixel and the weights from
/// there, adding up to 1.
type Taps = (usize, Vec<f64>);

/// The [`Taps`] that stretch `from` pixels to `to`. The first pixel's centre lands on the first
/// one's and the last one's on the last one's; the kernel (Keys, a = -1) widens when shrinking,
/// and past the ends its weight goes to the pixels there are.
fn stretch_taps(from: usize, to: usize) -> Vec<Taps> {
    let last = from.saturating_sub(1) as f64;
    let step = if to > 1 { last / (to - 1) as f64 } else { from as f64 };
    let wide = step.max(1.0);
    (0..to)
        .map(|i| {
            // (Shrunk to a single pixel: the middle; not measured.)
            let c = if to > 1 { step * i as f64 } else { last / 2.0 };
            let lo = (c - 2.0 * wide).ceil().max(0.0) as usize;
            let hi = (c + 2.0 * wide).floor().min(last) as usize;
            let mut weights: Vec<f64> = (lo..=hi).map(|u| keys_sharp((u as f64 - c) / wide)).collect();
            let sum: f64 = weights.iter().sum();
            weights.iter_mut().for_each(|w| *w /= sum);
            (lo, weights)
        })
        .collect()
}

/// One pass of [`stretch`]: the weighted mean of a line's pixels, colour weighted by alpha, in
/// whole levels.
fn weigh(taps: &Taps, at: impl Fn(usize) -> Rgba) -> Rgba {
    let mut acc = [0f64; 4];
    for (i, w) in taps.1.iter().enumerate() {
        let c = at(taps.0 + i);
        let pa = f64::from(c.a) * w;
        acc[0] += pa;
        acc[1] += f64::from(c.r) * pa;
        acc[2] += f64::from(c.g) * pa;
        acc[3] += f64::from(c.b) * pa;
    }
    let level = |v: f64| (v + 1e-9).round().clamp(0.0, 255.0) as u8;
    let a = level(acc[0]);
    if a == 0 {
        return Rgba::TRANSPARENT;
    }
    let ch = |v: f64| level(v / acc[0]);
    Rgba::new(ch(acc[1]), ch(acc[2]), ch(acc[3]), a)
}

/// Scales without turning as Fireworks MX's Bicubic does, measured on
/// `crates/engine/examples/shrink_probe.rs` (2026-12-24, scales 0.25 to 1.3, docs/behavior/symbols.md):
/// the picture is stretched to a whole number of pixels, its size rounded up, and put on the whole
/// pixel nearest its place. Across first, then down, with whole levels between: a cubic's negative
/// side lobes end there, where they would multiply to faint specks off a slanted edge.
fn stretch(
    img: &RgbaImage,
    x: i64,
    y: i64,
    m: &Affine,
) -> Option<(RgbaImage, i64, i64)> {
    let (left, top, w, h) = stretched_box(x, y, (img.width(), img.height()), m);
    let (w, h) = (w as i64, h as i64);
    if w.saturating_mul(h) > 1 << 28 || img.width() == 0 || img.height() == 0 {
        return None;
    }
    let out = stretched(img, (w, h));
    Some((out, left as i64, top as i64))
}

/// `img` stretched to `w` x `h` ([`stretch`]).
fn stretched(img: &RgbaImage, (w, h): (i64, i64)) -> RgbaImage {
    let cols = stretch_taps(img.width() as usize, w as usize);
    let rows = stretch_taps(img.height() as usize, h as usize);
    let mut mid = RgbaImage::new(w as u32, img.height(), Rgba::TRANSPARENT);
    for v in 0..i64::from(img.height()) {
        for (tx, taps) in cols.iter().enumerate() {
            let c = weigh(taps, |u| img.get(u as i64, v).unwrap_or(Rgba::TRANSPARENT));
            mid.set(tx as i64, v, c);
        }
    }
    let mut out = RgbaImage::new(w as u32, h as u32, Rgba::TRANSPARENT);
    for (ty, taps) in rows.iter().enumerate() {
        for tx in 0..w {
            let c = weigh(taps, |v| mid.get(tx, v as i64).unwrap_or(Rgba::TRANSPARENT));
            out.set(tx, ty as i64, c);
        }
    }
    out
}

/// Turns (slants) a picture as Fireworks MX's Bicubic does, measured on
/// `crates/engine/examples/turn_probe.rs` (2026-12-24, docs/behavior/symbols.md): first it is
/// scaled upright and to whole pixels ([`stretch`]), evenly, by how much its area grows (not at all
/// near 1), then turned (flipped, slanted, scaled the rest of the way) with the plain
/// kernel (Keys, a = -1), and the box around it put on the whole pixel nearest its place. The
/// faint specks off its edges ([`Rim::Specks`]) are Fireworks' too: a Glow shows them as dots.
fn turn(img: &RgbaImage, x: i64, y: i64, m: &Affine) -> Option<(RgbaImage, i64, i64)> {
    let inv = m.invert()?;
    let (iw, ih) = (f64::from(img.width()), f64::from(img.height()));
    let scale = (m.a * m.d - m.b * m.c).abs().sqrt();
    // (Skipped at 0.95, done at 1.05, both six digits in the file.)
    let scale = if (0.949_999..1.049_999).contains(&scale) { 1.0 } else { scale };
    let whole = |v: f64| (v - 1e-3).ceil().clamp(1.0, 1e12) as i64;
    let size = (whole(iw * scale), whole(ih * scale));
    let (bx, by, ..) = m.map_rect(x as f64, y as f64, iw, ih);
    let (left, top, w, h) = stretched_box(x, y, (img.width(), img.height()), m);
    let (w, h) = (w as i64, h as i64);
    if w.saturating_mul(h) > 1 << 28 || size.0.saturating_mul(size.1) > 1 << 28 || iw < 1.0 || ih < 1.0 {
        return None;
    }
    let same = size == (i64::from(img.width()), i64::from(img.height()));
    let upright = if same { None } else { Some(stretched(img, size)) };
    let from = upright.as_ref().unwrap_or(img);
    let (kx, ky) = (size.0 as f64 / iw, size.1 as f64 / ih);
    let mut out = RgbaImage::new(w as u32, h as u32, Rgba::TRANSPARENT);
    for ty in 0..h {
        for tx in 0..w {
            let (sx, sy) = inv.apply(bx + tx as f64 + 0.5, by + ty as f64 + 0.5);
            let (u, v) = ((sx - x as f64) * kx - 0.5, (sy - y as f64) * ky - 0.5);
            out.set(tx, ty, sample_cubic(from, u, v, keys_sharp, Rim::Specks));
        }
    }
    Some((out, left as i64, top as i64))
}

/// Shrinking an image: each output pixel weighs the source pixels under its footprint with a
/// kernel stretched over it. Symbol instances scaled without a turn go through [`stretch`]
/// instead, measured in Fireworks MX. Bicubic takes the same kernel (Keys, a = -1), Bilinear stretches a tent, Soft a B-spline. Enlarging keeps the plain kernels.
struct Shrink {
    /// The source, box-halved `halvings` times when the footprint was very large.
    img: RgbaImage,
    halvings: u32,
    kernel: fn(f64) -> f64,
    radius: f64,
    /// Source offsets (in the possibly halved source's pixels) to kernel units: the transform's
    /// linear part with its stretching (singular values over 1) taken out, so only shrinking
    /// widens the kernel.
    to_kernel: [[f64; 2]; 2],
    /// How far the kernel reaches in source pixels, x and y.
    reach: (f64, f64),
}

impl Shrink {
    /// Most source pixels one output pixel may weigh before the source is halved first.
    const MAX_TAPS: f64 = 1024.0;

    fn plan(m: &Affine, method: Resample, img: &RgbaImage) -> Option<Shrink> {
        let (kernel, radius): (fn(f64) -> f64, f64) = match method {
            Resample::Bicubic => (keys_sharp, 2.0),
            Resample::Bilinear => (tent, 1.0),
            Resample::Soft => (b_spline, 2.0),
            Resample::NearestNeighbor => return None,
        };
        if !m.is_affine() {
            return None;
        }
        // Linear part (source offset -> canvas offset): L = [[a, c], [b, d]].
        let l = [[m.a, m.c], [m.b, m.d]];
        let (s1, s2, v) = singular(l)?;
        // Enlarging every way keeps the plain kernel; a direction that shrinks widens it there.
        if s1 >= 1.0 - 1e-9 && s2 >= 1.0 - 1e-9 {
            return None;
        }
        // Lc = L V diag(min(s, 1) / s) V^T.
        let k = [s1.min(1.0) / s1, s2.min(1.0) / s2];
        let mut vd = [[0.0; 2]; 2];
        for (i, row) in vd.iter_mut().enumerate() {
            for (j, x) in row.iter_mut().enumerate() {
                *x = v[i][0] * k[0] * v[j][0] + v[i][1] * k[1] * v[j][1];
            }
        }
        let mut lc = mul(l, vd);
        let mut img = img.clone();
        let mut halvings = 0;
        loop {
            let li = invert2(lc)?;
            let reach = (
                radius * (li[0][0].abs() + li[0][1].abs()),
                radius * (li[1][0].abs() + li[1][1].abs()),
            );
            if (2.0 * reach.0 + 1.0) * (2.0 * reach.1 + 1.0) <= Self::MAX_TAPS || img.width() <= 1 && img.height() <= 1 {
                return Some(Shrink { img, halvings, kernel, radius, to_kernel: lc, reach });
            }
            img = halve(&img);
            halvings += 1;
            lc = [[lc[0][0] * 2.0, lc[0][1] * 2.0], [lc[1][0] * 2.0, lc[1][1] * 2.0]];
        }
    }

    /// Taps along one axis for output positions `0..n`: for each, the first source index, the
    /// weights from there, and their sum. `at(t)` maps output `t`'s centre to source pixel
    /// coordinates; `k` turns a source offset into kernel units.
    fn taps(&self, n: usize, at: impl Fn(usize) -> f64, k: f64, reach: f64) -> Vec<(i64, Vec<f64>, f64)> {
        let f = f64::from(1u32 << self.halvings.min(30));
        (0..n)
            .map(|t| {
                let c = (at(t) + 0.5) / f - 0.5;
                let (lo, hi) = ((c - reach).floor() as i64, (c + reach).ceil() as i64);
                let weights: Vec<f64> = (lo..=hi)
                    .map(|u| {
                        let d = k * (u as f64 - c);
                        if d.abs() >= self.radius { 0.0 } else { (self.kernel)(d) }
                    })
                    .collect();
                let sum = weights.iter().sum();
                (lo, weights, sum)
            })
            .collect()
    }

    /// [`sample`](Self::sample) for every pixel of `out` (placed at `origin` on the canvas) when
    /// the transform only scales and moves (`inv` its inverse; the source at `src`): the 2-D
    /// weights are a product of one per axis, so rows are filtered first, then columns. What the
    /// kernel's negative side lobes leave below nothing between the two is nothing (as in
    /// [`stretch`]): two of them would multiply to faint specks off a slanted edge.
    fn resample_scaled(&self, inv: &Affine, src: (i64, i64), origin: (i64, i64), out: &mut RgbaImage) {
        let (w, h) = (out.width() as usize, out.height() as usize);
        let cols = self.taps(w, |t| inv.a * ((origin.0 + t as i64) as f64 + 0.5) + inv.e - src.0 as f64 - 0.5, self.to_kernel[0][0], self.reach.0);
        let rows = self.taps(h, |t| inv.d * ((origin.1 + t as i64) as f64 + 0.5) + inv.f - src.1 as f64 - 0.5, self.to_kernel[1][1], self.reach.1);
        let (Some(v0), Some(v1)) = (rows.iter().map(|r| r.0).min(), rows.iter().map(|r| r.0 + r.1.len() as i64).max()) else {
            return;
        };
        // Pass 1: each needed source row filtered across, premultiplied, per output column.
        let span = (v1 - v0).max(0) as usize;
        let mut mid = vec![[0f64; 4]; span * w];
        for (row, v) in (v0..v1).enumerate() {
            if v < 0 || v >= i64::from(self.img.height()) {
                continue;
            }
            for (tx, (lo, weights, sum)) in cols.iter().enumerate() {
                if *sum <= 0.0 {
                    continue;
                }
                let mut acc = [0f64; 4];
                for (i, wgt) in weights.iter().enumerate() {
                    if *wgt == 0.0 {
                        continue;
                    }
                    let Some(c) = self.img.get(lo + i as i64, v) else { continue };
                    let pa = f64::from(c.a) * wgt;
                    acc[0] += pa;
                    acc[1] += f64::from(c.r) * pa;
                    acc[2] += f64::from(c.g) * pa;
                    acc[3] += f64::from(c.b) * pa;
                }
                if acc[0] > 0.0
                    && let Some(cell) = mid.get_mut(row * w + tx)
                {
                    *cell = acc.map(|x| x / sum);
                }
            }
        }
        // Pass 2: down each column.
        for (ty, (lo, weights, sum)) in rows.iter().enumerate() {
            if *sum <= 0.0 {
                continue;
            }
            for tx in 0..w {
                let mut acc = [0f64; 4];
                for (i, wgt) in weights.iter().enumerate() {
                    if *wgt == 0.0 {
                        continue;
                    }
                    let row = (lo + i as i64 - v0) as usize;
                    if let Some(cell) = mid.get(row * w + tx) {
                        for (a, c) in acc.iter_mut().zip(cell) {
                            *a += c * wgt;
                        }
                    }
                }
                let a = acc[0] / sum;
                if a < 0.5 {
                    continue;
                }
                let ch = |v: f64| (v / acc[0]).round().clamp(0.0, 255.0) as u8;
                out.set(tx as i64, ty as i64, Rgba::new(ch(acc[1]), ch(acc[2]), ch(acc[3]), a.round().clamp(0.0, 255.0) as u8));
            }
        }
    }

    /// The output pixel whose centre maps to source pixel coordinates (`x`, `y`) (pixel `u`'s
    /// centre at `u`).
    fn sample(&self, x: f64, y: f64) -> Rgba {
        let f = f64::from(1u32 << self.halvings.min(30));
        let (x, y) = ((x + 0.5) / f - 0.5, (y + 0.5) / f - 0.5);
        let (x0, x1) = ((x - self.reach.0).floor() as i64, (x + self.reach.0).ceil() as i64);
        let (y0, y1) = ((y - self.reach.1).floor() as i64, (y + self.reach.1).ceil() as i64);
        let [[p, q], [r, t]] = self.to_kernel;
        let (mut wsum, mut a, mut cr, mut cg, mut cb) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for v in y0..=y1 {
            let dy = v as f64 - y;
            for u in x0..=x1 {
                let dx = u as f64 - x;
                let (kx, ky) = (p * dx + q * dy, r * dx + t * dy);
                if kx.abs() >= self.radius || ky.abs() >= self.radius {
                    continue;
                }
                let wgt = (self.kernel)(kx) * (self.kernel)(ky);
                if wgt == 0.0 {
                    continue;
                }
                wsum += wgt;
                let c = self.img.get(u, v).unwrap_or(Rgba::TRANSPARENT);
                let pa = f64::from(c.a) * wgt;
                a += pa;
                cr += f64::from(c.r) * pa;
                cg += f64::from(c.g) * pa;
                cb += f64::from(c.b) * pa;
            }
        }
        if wsum <= 0.0 {
            return Rgba::TRANSPARENT;
        }
        let a = a / wsum;
        if a < 0.5 {
            return Rgba::TRANSPARENT;
        }
        // Premultiplied sums over the weights: colour = sum / alpha sum (the weight sums cancel).
        let asum = a * wsum;
        let ch = |v: f64| (v / asum).round().clamp(0.0, 255.0) as u8;
        Rgba::new(ch(cr), ch(cg), ch(cb), a.round().clamp(0.0, 255.0) as u8)
    }
}

/// Singular values of a 2 x 2 matrix and its right singular vectors (columns of `v`).
fn singular(l: [[f64; 2]; 2]) -> Option<(f64, f64, [[f64; 2]; 2])> {
    // Eigen-decomposition of L^T L.
    let ata = [
        [l[0][0] * l[0][0] + l[1][0] * l[1][0], l[0][0] * l[0][1] + l[1][0] * l[1][1]],
        [l[0][0] * l[0][1] + l[1][0] * l[1][1], l[0][1] * l[0][1] + l[1][1] * l[1][1]],
    ];
    let (p, q, r) = (ata[0][0], ata[0][1], ata[1][1]);
    let mean = (p + r) / 2.0;
    let disc = (((p - r) / 2.0).powi(2) + q * q).sqrt();
    let (e1, e2) = (mean + disc, (mean - disc).max(0.0));
    let (s1, s2) = (e1.sqrt(), e2.sqrt());
    if s2 <= 1e-12 || !s1.is_finite() {
        return None;
    }
    // Eigenvector for e1: (q, e1 - p), or the axes when already diagonal.
    let (vx, vy) = if q.abs() > 1e-15 {
        (q, e1 - p)
    } else if p >= r {
        (1.0, 0.0)
    } else {
        (0.0, 1.0)
    };
    let n = (vx * vx + vy * vy).sqrt();
    let (vx, vy) = (vx / n, vy / n);
    Some((s1, s2, [[vx, -vy], [vy, vx]]))
}

fn mul(a: [[f64; 2]; 2], b: [[f64; 2]; 2]) -> [[f64; 2]; 2] {
    [
        [a[0][0] * b[0][0] + a[0][1] * b[1][0], a[0][0] * b[0][1] + a[0][1] * b[1][1]],
        [a[1][0] * b[0][0] + a[1][1] * b[1][0], a[1][0] * b[0][1] + a[1][1] * b[1][1]],
    ]
}

fn invert2(m: [[f64; 2]; 2]) -> Option<[[f64; 2]; 2]> {
    let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
    if det.abs() < 1e-15 {
        return None;
    }
    Some([[m[1][1] / det, -m[0][1] / det], [-m[1][0] / det, m[0][0] / det]])
}

/// Halve an image with a 2 x 2 box on premultiplied colour (odd sizes: the last row or column
/// averaged with transparency).
fn halve(img: &RgbaImage) -> RgbaImage {
    let (w, h) = (img.width().div_ceil(2), img.height().div_ceil(2));
    let mut out = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    for y in 0..i64::from(h) {
        for x in 0..i64::from(w) {
            let (mut a, mut r, mut g, mut b) = (0.0, 0.0, 0.0, 0.0);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let c = img.get(2 * x + dx, 2 * y + dy).unwrap_or(Rgba::TRANSPARENT);
                let pa = f64::from(c.a);
                a += pa;
                r += f64::from(c.r) * pa;
                g += f64::from(c.g) * pa;
                b += f64::from(c.b) * pa;
            }
            if a > 0.0 {
                let ch = |v: f64| (v / a).round().clamp(0.0, 255.0) as u8;
                out.set(x, y, Rgba::new(ch(r), ch(g), ch(b), (a / 4.0).round().clamp(0.0, 255.0) as u8));
            }
        }
    }
    out
}

/// A Keys cubic with a = -1: sharper than Catmull-Rom (a = -0.5); what Fireworks MX's Bicubic
/// shrinking fits best.
fn keys_sharp(t: f64) -> f64 {
    let t = t.abs();
    if t < 1.0 {
        (t - 2.0) * t * t + 1.0
    } else if t < 2.0 {
        -t * t * t + 5.0 * t * t - 8.0 * t + 4.0
    } else {
        0.0
    }
}

fn tent(t: f64) -> f64 {
    (1.0 - t.abs()).max(0.0)
}

/// Resize an image to `w` x `h` with `method` (pixel centres mapped onto pixel centres).
pub fn resize_image(img: &RgbaImage, w: u32, h: u32, method: Resample) -> RgbaImage {
    let mut out = RgbaImage::new(w.max(1), h.max(1), Rgba::TRANSPARENT);
    let (kx, ky) = (
        f64::from(img.width()) / f64::from(w.max(1)),
        f64::from(img.height()) / f64::from(h.max(1)),
    );
    for ty in 0..i64::from(h) {
        for tx in 0..i64::from(w) {
            let (sx, sy) = ((tx as f64 + 0.5) * kx - 0.5, (ty as f64 + 0.5) * ky - 0.5);
            let px = match method {
                Resample::Bilinear => sample(img, sx, sy),
                Resample::NearestNeighbor => {
                    img.get(sx.round() as i64, sy.round() as i64).unwrap_or(Rgba::TRANSPARENT)
                }
                Resample::Bicubic => sample_cubic(img, sx, sy, catmull_rom, Rim::Clean),
                Resample::Soft => sample_cubic(img, sx, sy, b_spline, Rim::Clean),
            };
            out.set(tx, ty, px);
        }
    }
    out
}

/// Whether `m` maps whole pixels onto whole pixels: an affine map made of 90 degree turns,
/// flips and a whole-pixel move.
fn whole_pixels(m: &Affine) -> bool {
    const EPS: f64 = 1e-9;
    let unit = |v: f64| v.abs() < EPS || (v.abs() - 1.0).abs() < EPS;
    let whole = |v: f64| (v - v.round()).abs() < EPS;
    m.is_affine()
        && (m.i - 1.0).abs() < EPS
        && [m.a, m.b, m.c, m.d].into_iter().all(unit)
        && (m.a.abs() + m.b.abs() - 1.0).abs() < EPS
        && (m.c.abs() + m.d.abs() - 1.0).abs() < EPS
        && whole(m.e)
        && whole(m.f)
}

/// Catmull-Rom cubic weight (a = -0.5): sharp, may overshoot slightly.
fn catmull_rom(t: f64) -> f64 {
    let t = t.abs();
    if t < 1.0 {
        1.5 * t * t * t - 2.5 * t * t + 1.0
    } else if t < 2.0 {
        -0.5 * t * t * t + 2.5 * t * t - 4.0 * t + 2.0
    } else {
        0.0
    }
}

/// Cubic B-spline weight: smooth, no overshoot.
fn b_spline(t: f64) -> f64 {
    let t = t.abs();
    if t < 1.0 {
        (4.0 - 6.0 * t * t + 3.0 * t * t * t) / 6.0
    } else if t < 2.0 {
        let u = 2.0 - t;
        u * u * u / 6.0
    } else {
        0.0
    }
}

/// What a cubic does where two of its negative side lobes meet, off a slanted edge.
#[derive(Clone, Copy, PartialEq)]
enum Rim {
    /// Nothing: a row they leave below nothing counts as nothing (see [`Shrink::resample_scaled`]).
    Clean,
    /// They multiply to a faint pixel.
    Specks,
}

/// 4x4 cubic sample on premultiplied colour, transparent outside.
fn sample_cubic(img: &RgbaImage, x: f64, y: f64, k: fn(f64) -> f64, rim: Rim) -> Rgba {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (xi, yi) = (x0 as i64, y0 as i64);
    let across = [-1, 0, 1, 2_i64].map(|i| k(i as f64 - fx));
    let near = around::<4>(img, xi - 1, yi - 1);
    let (mut a, mut r, mut g, mut b) = (0.0, 0.0, 0.0, 0.0);
    for (j, line) in (-1..=2_i64).zip(&near) {
        let wy = k(j as f64 - fy);
        if wy == 0.0 {
            continue;
        }
        let mut row = [0f64; 4];
        for (p, w) in line.iter().zip(across) {
            if w == 0.0 {
                continue;
            }
            let pa = f64::from(p.a) * w;
            row[0] += pa;
            row[1] += f64::from(p.r) * pa;
            row[2] += f64::from(p.g) * pa;
            row[3] += f64::from(p.b) * pa;
        }
        if row[0] > 0.0 || rim == Rim::Specks {
            a += row[0] * wy;
            r += row[1] * wy;
            g += row[2] * wy;
            b += row[3] * wy;
        }
    }
    if a < 0.5 {
        return Rgba::TRANSPARENT;
    }
    let ch = |v: f64| (v / a).round().clamp(0.0, 255.0) as u8;
    Rgba::new(ch(r), ch(g), ch(b), a.round().clamp(0.0, 255.0) as u8)
}

/// The `N` x `N` pixels from (`x`, `y`) on, transparent outside the image.
fn around<const N: usize>(img: &RgbaImage, x: i64, y: i64) -> [[Rgba; N]; N] {
    let mut out = [[Rgba::TRANSPARENT; N]; N];
    let (w, h, n) = (i64::from(img.width()), i64::from(img.height()), N as i64);
    if x >= 0 && x + n <= w && y >= 0 && y + n <= h {
        // (All inside: whole rows at once.)
        let rows = img.pixels().get((y * w + x) as usize..).unwrap_or_default().chunks(w as usize);
        for (line, row) in out.iter_mut().zip(rows) {
            if let Some(row) = row.first_chunk::<N>() {
                *line = *row;
            }
        }
    } else if x + n > 0 && x < w && y + n > 0 && y < h {
        for (dy, line) in (0..).zip(&mut out) {
            for (dx, p) in (0..).zip(line) {
                *p = img.get(x + dx, y + dy).unwrap_or(Rgba::TRANSPARENT);
            }
        }
    }
    out
}

/// Bilinear sample with transparent outside (premultiplied interpolation).
pub fn sample(img: &RgbaImage, x: f64, y: f64) -> Rgba {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (xi, yi) = (x0 as i64, y0 as i64);
    let [[p, q], [r, s]] = around::<2>(img, xi, yi);
    let ps = [p, q, r, s];
    let w = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
    let alpha: f64 = ps.iter().zip(w).map(|(p, w)| p.a as f64 * w).sum();
    if alpha < 0.5 {
        return Rgba::TRANSPARENT;
    }
    let ch = |f: fn(&Rgba) -> u8| -> u8 {
        (ps.iter()
            .zip(w)
            .map(|(p, w)| f(p) as f64 * p.a as f64 * w)
            .sum::<f64>()
            / alpha)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Rgba::new(
        ch(|p| p.r),
        ch(|p| p.g),
        ch(|p| p.b),
        alpha.round().clamp(0.0, 255.0) as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1-pixel checkerboard shrunk to a quarter: every source pixel under an output pixel
    /// counts, so it comes out an even grey, straight or turned (the former 4 x 4 sample hit a
    /// few pixels and left black and white patches).
    /// A window only leaves out what is outside it.
    #[test]
    fn a_windowed_transform_is_a_part_of_the_whole() {
        let mut img = RgbaImage::new(40, 30, Rgba::TRANSPARENT);
        for y in 0..30 {
            for x in 0..40 {
                img.set(x, y, Rgba::new((x * 6) as u8, (y * 8) as u8, 90, 255));
            }
        }
        let m = Affine { b: 0.2, c: 0.3, g: 0.004, ..Affine::IDENTITY };
        let (all, ax, ay) = transform_image(&img, 5, 5, &m).expect("drawn");
        let window = (12, 9, 30, 21);
        let (part, x0, y0) = transform_image_in(&img, 5, 5, &m, Resample::Bilinear, Some(window)).expect("drawn");
        assert_eq!((x0, y0, part.width(), part.height()), (12, 9, 18, 12));
        for y in 9..21 {
            for x in 12..30 {
                assert_eq!(part.get(x - x0, y - y0), all.get(x - ax, y - ay));
            }
        }
        // Nothing there: a clear pixel, not no result.
        let (none, ..) = transform_image_in(&img, 5, 5, &m, Resample::Bilinear, Some((900, 900, 950, 950))).expect("empty");
        assert_eq!((none.width(), none.get(0, 0).map(|p| p.a)), (1, Some(0)));
    }

    #[test]
    fn shrinking_averages_the_footprint() {
        let mut img = RgbaImage::new(64, 64, Rgba::BLACK);
        for y in 0..64_i64 {
            for x in 0..64_i64 {
                if (x + y) % 2 == 0 {
                    img.set(x, y, Rgba::WHITE);
                }
            }
        }
        let (c, s) = (0.5_f64.cos(), 0.5_f64.sin());
        let quarter = Affine { a: 0.25, d: 0.25, e: 3.3, f: 1.7, ..Affine::IDENTITY };
        let turned = Affine { a: 0.25 * c, b: 0.25 * s, c: -0.25 * s, d: 0.25 * c, e: 40.0, f: 2.0, ..Affine::IDENTITY };
        for m in [quarter, turned] {
            let Some((out, _, _)) = transform_image_with(&img, 0, 0, &m, Resample::Bicubic) else {
                panic!("no image");
            };
            // Fully covered pixels (opaque) are all near mid grey.
            let opaque: Vec<Rgba> = out.pixels().iter().copied().filter(|p| p.a == 255).collect();
            assert!(opaque.len() > 20);
            for p in opaque {
                assert!(p.r.abs_diff(128) <= 10 && p.r == p.g && p.g == p.b, "{p:?}");
            }
        }
    }

    /// The one-axis-at-a-time path for plain scaling gives what the 2-D one does (within float
    /// rounding: at most one level). With kernels that don't go negative: Bicubic drops what does
    /// between its passes.
    #[test]
    fn scaled_shrinking_matches_the_two_dimensional_path() {
        let mut img = RgbaImage::new(97, 61, Rgba::TRANSPARENT);
        for y in 0..61_i64 {
            for x in 0..97_i64 {
                let v = ((x * 37 + y * 91) % 256) as u8;
                if (x + y) % 7 != 0 {
                    img.set(x, y, Rgba::new(v, 255 - v, (x * 3) as u8, ((x * y) % 256) as u8));
                }
            }
        }
        let scales = [(0.208, 0.208, 3.37, 1.62), (0.5, 0.31, -2.5, 7.25), (0.9, 0.04, 0.0, 0.0)];
        for ((a, d, e, f), method) in scales.into_iter().flat_map(|s| [(s, Resample::Bilinear), (s, Resample::Soft)]) {
            let m = Affine { a, d, e, f, ..Affine::IDENTITY };
            let Some(plan) = Shrink::plan(&m, method, &img) else { panic!("shrinks") };
            let Some((fast, x0, y0)) = transform_image_with(&img, 2, 3, &m, method) else { panic!() };
            let Some(inv) = m.invert() else { panic!() };
            for ty in 0..fast.height() as i64 {
                for tx in 0..fast.width() as i64 {
                    let (sx, sy) = inv.apply((x0 + tx) as f64 + 0.5, (y0 + ty) as f64 + 0.5);
                    let slow = plan.sample(sx - 2.0 - 0.5, sy - 3.0 - 0.5);
                    let quick = fast.get(tx, ty).unwrap_or_default();
                    let near = |p: u8, q: u8| p.abs_diff(q) <= 1;
                    assert!(
                        near(slow.a, quick.a) && (slow.a == 0 || near(slow.r, quick.r) && near(slow.g, quick.g) && near(slow.b, quick.b)),
                        "{a} {d} at {tx},{ty}: {slow:?} vs {quick:?}"
                    );
                }
            }
        }
    }

    /// Lines of 228 on grey 100, 17 px apart, as Fireworks MX drew them (shrink_probe.rs).
    #[test]
    fn scaling_matches_fireworks() {
        let mut img = RgbaImage::new(96, 4, Rgba::new(100, 100, 100, 255));
        for y in 0..4 {
            for x in (9..96).step_by(17) {
                img.set(x, y, Rgba::new(228, 228, 228, 255));
            }
        }
        let half: &[u8] = &[100, 100, 100, 92, 143, 136, 93, 100, 100, 100, 100, 99, 109, 162, 93, 100, 100, 100, 100, 100, 91, 156, 120, 97];
        let nine: &[u8] = &[100, 100, 100, 100, 100, 100, 100, 87, 210, 119, 98, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 87, 169, 180, 84];
        let more: &[u8] = &[100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 81, 168, 219, 105, 93, 100];
        for (s, e, at, width, want) in [(0.5, 75.5, 52, 48, half), (0.9, 75.0, 32, 87, nine), (0.9, 220.3, 177, 87, nine), (1.3, 655.0, 593, 125, more)] {
            let m = Affine { a: s, d: s, e, ..Affine::IDENTITY };
            let (out, x0, _) = transform_instance_image(&img, -48, 0, &m, Resample::Bicubic).expect("drawn");
            assert_eq!((x0, out.width()), (at, width), "{s} at {e}");
            for (x, w) in want.iter().enumerate() {
                let p = out.get(x as i64, 1).unwrap_or_default();
                assert!(p.a == 255 && p.r.abs_diff(*w) <= 1, "{s}: pixel {x} is {p:?}, not {w}");
            }
        }
    }

    /// Dots of 228 on grey 100 and a shape on nothing, turned, as Fireworks MX drew them
    /// (turn_probe.rs): scaled first at 0.9, not at 0.95.
    #[test]
    fn turning_matches_fireworks() {
        let turned = |deg: f64, s: f64, e: f64, f: f64| {
            let (sin, cos) = deg.to_radians().sin_cos();
            Affine { a: s * cos, b: s * sin, c: -s * sin, d: s * cos, e, f, ..Affine::IDENTITY }
        };
        let mut img = RgbaImage::new(96, 96, Rgba::new(100, 100, 100, 255));
        for y in (9..96).step_by(17) {
            for x in (9..96).step_by(17) {
                img.set(x, y, Rgba::new(228, 228, 228, 255));
            }
        }
        let first: [u8; 28] = [100, 100, 135, 176, 103, 101, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 164, 152, 99, 101];
        let second: [u8; 28] = [100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 95, 206, 144, 98, 100, 100, 100, 100, 100];
        for (m, x, y, want) in [(turned(45.0, 0.9, 95.0, 205.0), 81, 188, first), (turned(30.0, 0.95, 475.3, 205.6), 461, 185, second)] {
            let (out, x0, y0) = transform_instance_image(&img, -48, -48, &m, Resample::Bicubic).expect("drawn");
            for (i, w) in want.iter().enumerate() {
                let p = out.get(x + i as i64 - x0, y - y0).unwrap_or_default();
                assert!(p.a == 255 && p.r.abs_diff(*w) <= 1, "{m:?}: pixel {i} is {p:?}, not {w}");
            }
        }
        // The faint pixels off its edges, which a Glow shows as dots.
        let mut img = RgbaImage::new(96, 96, Rgba::TRANSPARENT);
        for y in 10..86 {
            for x in 10..86 {
                if x + y > 50 && 2 * x - y < 120 && !(40..56).contains(&x) | !(40..56).contains(&y) {
                    img.set(x, y, Rgba::new((x * 2) as u8, 200, 50, 255));
                }
            }
        }
        let (out, ..) = transform_instance_image(&img, -48, -48, &turned(45.0, 1.0, 285.0, 585.0), Resample::Bicubic).expect("drawn");
        let count = |f: &dyn Fn(u8) -> bool| out.pixels().iter().filter(|p| f(p.a)).count();
        assert_eq!(count(&|a| a > 0), 4795);
        assert!(count(&|a| a > 0 && a <= 8).abs_diff(41) <= 3);
    }

    /// Off a corner, the cubic's two negative lobes don't multiply to a faint pixel (a Glow of
    /// width 0 made those solid: black specks around mechscene2_loop2.png's robots).
    #[test]
    fn scaling_leaves_no_specks_off_a_corner() {
        let mut img = RgbaImage::new(96, 96, Rgba::TRANSPARENT);
        for y in 30..60 {
            for x in 30..60 {
                img.set(x, y, Rgba::new(200, 180, 0, 255));
            }
        }
        let m = |s: f64| Affine { a: s, d: s, e: 0.3, f: 0.6, ..Affine::IDENTITY };
        // As instances are drawn, and at exactly the size asked for (a symbol or a bitmap).
        for (out, ..) in [
            transform_instance_image(&img, 0, 0, &m(0.9), Resample::Bicubic).expect("drawn"),
            transform_image_with(&img, 0, 0, &m(0.9), Resample::Bicubic).expect("drawn"),
            transform_image_with(&img, 0, 0, &m(1.1), Resample::Bicubic).expect("drawn"),
        ] {
            let (w, h) = (i64::from(out.width()), i64::from(out.height()));
            let seen = |x: i64, y: i64| out.get(x, y).is_some_and(|p| p.a > 0);
            for y in 0..h {
                for x in 0..w {
                    // A square stays one: a pixel shows if its row and its column do.
                    assert_eq!(seen(x, y), seen(x, h / 2) && seen(w / 2, y), "{x},{y}");
                }
            }
        }
    }

    /// Only shrinking takes the stretched kernel: turns, moves and enlargements keep theirs.
    #[test]
    fn stretched_kernel_only_when_shrinking() {
        let img = RgbaImage::new(8, 8, Rgba::WHITE);
        let (c, s) = (0.3_f64.cos(), 0.3_f64.sin());
        let turn = Affine { a: c, b: s, c: -s, d: c, ..Affine::IDENTITY };
        let double = Affine { a: 2.0, d: 2.0, ..Affine::IDENTITY };
        let squash = Affine { a: 2.0, d: 0.5, ..Affine::IDENTITY };
        assert!(Shrink::plan(&turn, Resample::Bicubic, &img).is_none());
        assert!(Shrink::plan(&double, Resample::Bicubic, &img).is_none());
        assert!(Shrink::plan(&Affine::translate(0.4, 0.2), Resample::Bicubic, &img).is_none());
        assert!(Shrink::plan(&squash, Resample::Bicubic, &img).is_some());
        assert!(Shrink::plan(&squash, Resample::NearestNeighbor, &img).is_none());
        // Squashed one way only: the kernel widens along y alone.
        let Some(sh) = Shrink::plan(&squash, Resample::Bicubic, &img) else { panic!() };
        assert!((sh.reach.0 - 2.0).abs() < 1e-9 && (sh.reach.1 - 4.0).abs() < 1e-9, "{:?}", sh.reach);
    }

    #[test]
    fn compose_and_invert() {
        let s = Affine {
            a: 2.0,
            d: 3.0,
            ..Affine::IDENTITY
        };
        let t = Affine::translate(10.0, 5.0);
        let m = t.then(&s);
        assert_eq!(m.apply(1.0, 1.0), (12.0, 8.0));
        let back = m.invert().unwrap().apply(12.0, 8.0);
        assert!((back.0 - 1.0).abs() < 1e-9 && (back.1 - 1.0).abs() < 1e-9);
        assert!(
            Affine {
                a: 0.0,
                d: 0.0,
                ..Affine::IDENTITY
            }
            .invert()
            .is_none()
        );
    }

    /// Drawing only where the picture lands gives the pixels that drawing all of the box does.
    #[test]
    fn only_the_rows_parts_in_use_are_drawn() {
        // Transparent around the middle, as a warped symbol's picture often is.
        let mut img = RgbaImage::new(90, 70, Rgba::new(9, 8, 7, 0));
        for (x, y) in (11..70).flat_map(|x| (5..52).map(move |y| (x, y))) {
            img.set(x, y, Rgba::new((x * 3) as u8, (y * 5) as u8, 90, if x % 3 == 0 { 100 } else { 255 }));
        }
        let window = (-150, -140, 260, 230);
        let mut drawn = 0;
        for k in 0..60 {
            let (sin, cos) = (f64::from(k) * 0.37).sin_cos();
            let far = f64::from(k % 6) * 0.0035;
            let m = Affine { a: 1.6 * cos, b: sin, c: -1.3 * sin, d: cos, e: 7.3, f: -4.1, g: far * cos, h: far * sin, i: 0.8 };
            let inv = m.invert().expect("it turns back");
            for method in [Resample::Bilinear, Resample::Bicubic, Resample::Soft, Resample::NearestNeighbor] {
                if Shrink::plan(&m, method, &img).is_some() {
                    continue;
                }
                let Some((out, x0, y0)) = transform_image_in(&img, -20, -30, &m, method, Some(window)) else { continue };
                for (ty, tx) in (0..i64::from(out.height())).flat_map(|y| (0..i64::from(out.width())).map(move |x| (y, x))) {
                    let (sx, sy) = inv.apply((x0 + tx) as f64 + 0.5, (y0 + ty) as f64 + 0.5);
                    let (sx, sy) = (sx + 20.0 - 0.5, sy + 30.0 - 0.5);
                    let plain = match method {
                        Resample::Bilinear => sample(&img, sx, sy),
                        Resample::NearestNeighbor => img.get(sx.round() as i64, sy.round() as i64).unwrap_or(Rgba::TRANSPARENT),
                        Resample::Bicubic => sample_cubic(&img, sx, sy, catmull_rom, Rim::Clean),
                        Resample::Soft => sample_cubic(&img, sx, sy, b_spline, Rim::Clean),
                    };
                    assert_eq!(out.get(tx, ty), Some(plain), "{k} {method:?} at {tx}, {ty}");
                    drawn += usize::from(plain.a > 0);
                }
            }
        }
        assert!(drawn > 100_000, "{drawn}");
    }

    /// Bands cover all the rows once, whoever draws them.
    #[test]
    fn bands_cover_every_row() {
        for (row, rows) in [(400, 301), (70_000, 1), (3, 20_000), (1, 5)] {
            let mut data = vec![0u32; row * rows];
            crate::splat::par_bands(&mut data, row, |first, part| {
                assert_eq!((first % row, part.len() % row), (0, 0));
                part.iter_mut().enumerate().for_each(|(i, v)| *v += (first + i) as u32 + 1);
            });
            assert!(data.iter().enumerate().all(|(i, v)| *v == i as u32 + 1), "{row} x {rows}");
        }
    }

    #[test]
    fn perspective_maps_and_inverts() {
        let m = Affine {
            a: 1.1,
            b: 0.006,
            g: -1.1e-5,
            c: 0.063,
            d: 0.44,
            h: -0.0013,
            e: 127.7,
            f: 53.15,
            i: 0.83,
        };
        let (x, y) = m.apply(40.0, -25.0);
        let back = m.invert().unwrap().apply(x, y);
        assert!((back.0 - 40.0).abs() < 1e-9 && (back.1 + 25.0).abs() < 1e-9);
        let t = Affine::translate(5.0, -3.0).then(&m);
        let (tx, ty) = t.apply(40.0, -25.0);
        assert!((tx - x - 5.0).abs() < 1e-9 && (ty - y + 3.0).abs() < 1e-9);
        assert!(!m.is_affine() && Affine::IDENTITY.is_affine());
    }

    #[test]
    fn rect_to_quad_hits_the_corners() {
        let rect = (10.0, 20.0, 100.0, 50.0);
        let quad = [(5.0, 25.0), (120.0, 10.0), (100.0, 90.0), (30.0, 60.0)];
        let m = Affine::rect_to_quad(rect, quad).unwrap();
        for ((x, y), (qx, qy)) in [(10.0, 20.0), (110.0, 20.0), (110.0, 70.0), (10.0, 70.0)]
            .into_iter()
            .zip(quad)
        {
            let (px, py) = m.apply(x, y);
            assert!(
                (px - qx).abs() < 1e-9 && (py - qy).abs() < 1e-9,
                "{px},{py} vs {qx},{qy}"
            );
        }
        // A parallelogram stays affine.
        let skew =
            Affine::rect_to_quad(rect, [(10.0, 20.0), (110.0, 20.0), (130.0, 70.0), (30.0, 70.0)]).unwrap();
        assert!(skew.is_affine());
    }

    #[test]
    fn scaling_an_image_doubles_it() {
        let img = RgbaImage::new(4, 4, Rgba::new(255, 0, 0, 255));
        let (out, x, y) = transform_image(
            &img,
            10,
            10,
            &Affine {
                a: 2.0,
                d: 2.0,
                ..Affine::IDENTITY
            },
        )
        .unwrap();
        assert_eq!((x, y, out.width(), out.height()), (20, 20, 8, 8));
        assert_eq!(out.get(4, 4), Some(Rgba::new(255, 0, 0, 255)));
    }
}
