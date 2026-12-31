//! Painting on an instance that is distorted, skewed, sliced, or scaled more one way than the other: a round
//! tip on the canvas is no round one in the symbol, and under a perspective not even the same one
//! everywhere. So the stroke is drawn on a [`Sheet`], the canvas at a finer scale, and each of the
//! symbol's pixels then takes the average of what lies on it there.
//!
//! A perspective has a horizon: symbol points beyond it aren't on the canvas, and dividing by their
//! depth would put them there mirrored. A stroke's buffer lies all in front of it ([`in_front`]), so
//! what a canvas point beyond it maps to is outside the buffer, and draws nothing.

use firecraft_raster::splat::par_rows;
use firecraft_raster::transform::Affine;
use firecraft_raster::{Rgba, RgbaImage};

use crate::route::Route;

/// Left, top, right, bottom (exclusive).
type Area = (i64, i64, i64, i64);

/// The most pixels of a sheet, and its finest scale.
const MAX_SHEET: f64 = 12_000_000.0;
const MAX_SCALE: f64 = 4.0;
/// Up to this much more one way than the other counts as evenly scaled.
const EVEN: f64 = 1.02;

/// How deep the point is in `m`'s perspective: its sign changes at the horizon.
fn depth(m: &Affine, (x, y): (f64, f64)) -> f64 {
    m.g * x + m.h * y + m.i
}

/// The least and the most `m` stretches what is at the point.
#[cfg(test)]
fn stretch(m: &Affine, at: (f64, f64)) -> (f64, f64) {
    stretch_scaled(m, at, (1.0, 1.0))
}

/// The least and the most `m` stretches what is at the point, itself scaled by `by` before.
pub(crate) fn stretch_scaled(m: &Affine, at: (f64, f64), by: (f64, f64)) -> (f64, f64) {
    let (x, y) = m.apply(at.0, at.1);
    let w = depth(m, at);
    let w = if w.abs() < 1e-12 { 1e-12 } else { w };
    let (a, c) = ((m.a - m.g * x) / w * by.0, (m.c - m.h * x) / w * by.1);
    let (b, d) = ((m.b - m.g * y) / w * by.0, (m.d - m.h * y) / w * by.1);
    let (p, q) = ((a + d).hypot(b - c) / 2.0, (a - d).hypot(b + c) / 2.0);
    ((p - q).abs(), p + q)
}

/// What `m` makes of the point `p`; if that lies beyond the horizon, of a point far off on the way
/// there from `like`.
pub fn front_point(m: &Affine, p: (f64, f64), like: (f64, f64)) -> (f64, f64) {
    const NEAR: f64 = 0.01;
    let d = depth(m, p) / depth(m, like);
    if d >= NEAR {
        return m.apply(p.0, p.1);
    }
    let s = (1.0 - NEAR) / (1.0 - d);
    m.apply(like.0 + (p.0 - like.0) * s, like.1 + (p.1 - like.1) * s)
}

/// The box around what `m` makes of the box (left, top, right, bottom), as far as it lies on the same
/// side of the horizon as `like` (a point `m` takes). `None`: all of it lies behind.
pub fn map_box(m: &Affine, area: (f64, f64, f64, f64), like: (f64, f64)) -> Option<(f64, f64, f64, f64)> {
    // (Right at the horizon everything is infinitely far away.)
    box_from(m, area, like, 1e-6)
}

/// [`map_box`] of the points at least `least` as deep as `like`.
fn box_from(m: &Affine, (l, t, r, b): (f64, f64, f64, f64), like: (f64, f64), least: f64) -> Option<(f64, f64, f64, f64)> {
    let front = depth(m, like);
    let near = |p: (f64, f64)| depth(m, p) / front - least;
    let corners = [(l, t), (r, t), (r, b), (l, b)];
    let mut out: Option<(f64, f64, f64, f64)> = None;
    let mut add = |p: (f64, f64)| {
        let (x, y) = m.apply(p.0, p.1);
        let (x, y) = (x.clamp(-1e9, 1e9), y.clamp(-1e9, 1e9));
        out = Some(out.map_or((x, y, x, y), |o| (o.0.min(x), o.1.min(y), o.2.max(x), o.3.max(y))));
    };
    for (p, q) in corners.iter().zip(corners.iter().cycle().skip(1)) {
        let (dp, dq) = (near(*p), near(*q));
        if dp >= 0.0 {
            add(*p);
        }
        if (dp >= 0.0) != (dq >= 0.0) {
            let s = dp / (dp - dq);
            add((p.0 + (q.0 - p.0) * s, p.1 + (q.1 - p.1) * s));
        }
    }
    out
}

/// The box a canvas of size `canvas` covers in the symbol `to_canvas` draws, whose picture lies in
/// `own`. In a perspective without what is over three times as far off as the picture: next to the
/// horizon a canvas pixel holds very many of the symbol's. `None`: nothing of it lies in front.
pub fn canvas_box(to_canvas: &Affine, own: Area, canvas: (u32, u32)) -> Option<Area> {
    let middle = ((own.0 + own.2) as f64 / 2.0, (own.1 + own.3) as f64 / 2.0);
    // (A canvas point is as deep on the way back as one over its symbol point on the way there.)
    let least = 1.0 / (3.0 * depths(to_canvas, own, middle).1).max(1.0);
    let seen = (0.0, 0.0, f64::from(canvas.0), f64::from(canvas.1));
    let (l, t, r, b) = box_from(&to_canvas.invert()?, seen, to_canvas.apply(middle.0, middle.1), least)?;
    Some((l.floor() as i64, t.floor() as i64, r.ceil() as i64, b.ceil() as i64))
}

/// The least and the most depth in `area`, 1 being that at `like`.
fn depths(m: &Affine, a: Area, like: (f64, f64)) -> (f64, f64) {
    let corners = [(a.0, a.1), (a.2, a.1), (a.2, a.3), (a.0, a.3)];
    let each = corners.map(|p| depth(m, (p.0 as f64, p.1 as f64)) / depth(m, like));
    each.iter().fold((f64::MAX, f64::MIN), |(least, most), d| (least.min(*d), most.max(*d)))
}

/// The part of the box `all` around `own` in which a picture keeps well in front of `m`'s horizon,
/// so that painting there leaves it drawable. `None`: `own` itself reaches behind it.
pub fn in_front(m: &Affine, own: Area, all: Area) -> Option<Area> {
    let middle = ((own.0 + own.2) as f64 / 2.0, (own.1 + own.3) as f64 / 2.0);
    let least = depths(m, own, middle).0 / 2.0;
    let fits = |a: Area| depths(m, a, middle).0 >= least;
    if least.is_nan() || least <= 1e-3 {
        return None;
    }
    let mut out = own;
    let sides: [fn(&mut Area) -> &mut i64; 4] = [|a| &mut a.0, |a| &mut a.1, |a| &mut a.2, |a| &mut a.3];
    for (k, side) in sides.into_iter().enumerate() {
        let (mut from, mut all) = (out, all);
        let (own, end) = (*side(&mut from), *side(&mut all));
        let far = if k < 2 { own - end.min(own) } else { end.max(own) - own };
        let grown = |g: i64| {
            let mut a = out;
            *side(&mut a) = if k < 2 { own - g } else { own + g };
            a
        };
        if fits(grown(far)) {
            out = grown(far);
            continue;
        }
        let (mut lo, mut hi) = (0, far);
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if fits(grown(mid)) { lo = mid } else { hi = mid }
        }
        out = grown(lo);
    }
    Some(out)
}

/// The average of the picture `get` over what `to_picture` makes of the pixel (x, y), read between its
/// pixels.
fn average<const N: usize>(to_picture: &impl Fn(f64, f64) -> (f64, f64), at: (i64, i64), get: &impl Fn(i64, i64) -> [f32; N]) -> [f32; N] {
    average_in(to_picture, at, [side(to_picture, at.0, at.1), side(to_picture, at.0 + 1, at.1)], get)
}

/// Where `to_picture` takes the top and bottom of the left side of the pixel (x, y).
fn side(to_picture: &impl Fn(f64, f64) -> (f64, f64), x: i64, y: i64) -> [(f64, f64); 2] {
    [to_picture(x as f64, y as f64), to_picture(x as f64, y as f64 + 1.0)]
}

/// [`average`] with the pixel's left and right [`side`]s known.
#[inline]
fn average_in<const N: usize>(
    to_picture: &impl Fn(f64, f64) -> (f64, f64),
    (x, y): (i64, i64),
    [left, right]: [[(f64, f64); 2]; 2],
    get: &impl Fn(i64, i64) -> [f32; N],
) -> [f32; N] {
    let (x, y) = (x as f64, y as f64);
    let at = |dx: f64, dy: f64| to_picture(x + dx, y + dy);
    let corners = [left[0], right[0], left[1], right[1]];
    let long = |p: (f64, f64), q: (f64, f64)| (q.0 - p.0).hypot(q.1 - p.1);
    let n = |a: f64, b: f64| a.max(b).ceil().clamp(1.0, 16.0);
    let (nx, ny) = (n(long(corners[0], corners[1]), long(corners[2], corners[3])), n(long(corners[0], corners[2]), long(corners[1], corners[3])));
    let mut sum = [0.0f32; N];
    for j in 0..ny as i64 {
        for i in 0..nx as i64 {
            let (px, py) = at((i as f64 + 0.5) / nx, (j as f64 + 0.5) / ny);
            let (px, py) = ((px - 0.5).clamp(-1e9, 1e9), (py - 0.5).clamp(-1e9, 1e9));
            let (fx, fy) = ((px - px.floor()) as f32, (py - py.floor()) as f32);
            let (px, py) = (px.floor() as i64, py.floor() as i64);
            for (dx, dy, share) in [
                (0, 0, (1.0 - fx) * (1.0 - fy)),
                (1, 0, fx * (1.0 - fy)),
                (0, 1, (1.0 - fx) * fy),
                (1, 1, fx * fy),
            ] {
                if share > 0.0 {
                    let v = get(px + dx, py + dy);
                    sum.iter_mut().zip(v).for_each(|(s, v)| *s += v * share);
                }
            }
        }
    }
    let all = (nx * ny) as f32;
    sum.map(|s| s / all)
}

/// The picture `image` (its top-left pixel at `at`) as the pixels of `area` see it that `to_picture`
/// takes there.
pub fn seen(image: &RgbaImage, at: (i64, i64), to_picture: impl Fn(f64, f64) -> (f64, f64) + Sync, area: Area) -> RgbaImage {
    let get = |x: i64, y: i64| {
        let p = image.get(x - at.0, y - at.1).unwrap_or(Rgba::TRANSPARENT);
        let a = f32::from(p.a);
        [f32::from(p.r) * a, f32::from(p.g) * a, f32::from(p.b) * a, a]
    };
    let mut out = RgbaImage::new((area.2 - area.0).max(0) as u32, (area.3 - area.1).max(0) as u32, Rgba::TRANSPARENT);
    let w = (area.2 - area.0).max(1) as usize;
    par_rows(out.pixels_mut(), w, |first, part| {
        for (row, line) in part.chunks_mut(w).enumerate() {
            let y = area.1 + (first / w + row) as i64;
            let mut left = side(&to_picture, area.0, y);
            for (i, p) in line.iter_mut().enumerate() {
                let x = area.0 + i as i64;
                let right = side(&to_picture, x + 1, y);
                let [r, g, b, a] = average_in(&to_picture, (x, y), [left, right], &get);
                left = right;
                let alpha = a.round() as u8;
                if alpha > 0 {
                    let c = |v: f32| (v / a).round().clamp(0.0, 255.0) as u8;
                    *p = Rgba::new(c(r), c(g), c(b), alpha);
                }
            }
        }
    });
    out
}

/// The canvas at a finer scale, to draw a stroke on for a symbol whose instance isn't evenly scaled.
#[derive(Clone, Debug)]
pub struct Sheet {
    /// Its pixels to a canvas pixel.
    pub scale: f64,
    /// Where its top-left pixel is, in its pixels from the canvas' corner, and its size.
    pub origin: (i64, i64),
    pub size: (u32, u32),
    /// From symbol space to its pixels; a point there it is in front at.
    to_sheet: Route,
    like: (f64, f64),
}

impl Sheet {
    /// For a symbol with its picture in `own`, drawn by `to_canvas` on a canvas of size `canvas`, at
    /// most `finest` sheet pixels to a canvas pixel. `None`: it is evenly scaled, and a stroke can be
    /// drawn in its own pixels.
    pub fn new(to_canvas: &Route, own: Area, canvas: (u32, u32), finest: f64) -> Option<Sheet> {
        let (cw, ch) = (f64::from(canvas.0.max(1)), f64::from(canvas.1.max(1)));
        let (w, h) = ((own.2 - own.0) as f64, (own.3 - own.1) as f64);
        let middle = (own.0 as f64 + w / 2.0, own.1 as f64 + h / 2.0);
        if to_canvas.is_affine() {
            let (least, most) = to_canvas.stretch(middle);
            if most <= least * EVEN {
                return None;
            }
        }
        // As fine as the symbol is where it's drawn smallest, on the canvas.
        let mut least = f64::MAX;
        for k in 0..81 {
            let p = (own.0 as f64 + w * f64::from(k % 9) / 8.0, own.1 as f64 + h * f64::from(k / 9) / 8.0);
            let (x, y) = to_canvas.apply(p.0, p.1);
            if (0.0..=cw).contains(&x) && (0.0..=ch).contains(&y) || k == 40 {
                least = least.min(to_canvas.stretch(p).0);
            }
        }
        // What of the picture lies beside the canvas can be painted too, unless that is too much.
        let (x, y, bw, bh) = to_canvas.map_rect(own.0 as f64, own.1 as f64, w, h);
        let all = (x.min(0.0).floor(), y.min(0.0).floor(), (x + bw).max(cw).ceil(), (y + bh).max(ch).ceil());
        let pixels = (all.2 - all.0) * (all.3 - all.1);
        let (all, pixels) = if pixels <= 4.0 * cw * ch { (all, pixels) } else { ((0.0, 0.0, cw, ch), cw * ch) };
        let scale = (1.5 / least.max(1e-6)).min(MAX_SCALE).min(finest).min((MAX_SHEET / pixels).sqrt()).max(1.0);
        let origin = ((all.0 * scale).floor(), (all.1 * scale).floor());
        let size = (((all.2 * scale).ceil() - origin.0) as u32, ((all.3 * scale).ceil() - origin.1) as u32);
        let on_sheet = Affine { a: scale, d: scale, e: -origin.0, f: -origin.1, ..Affine::IDENTITY };
        let to_sheet = to_canvas.and_then(&on_sheet)?;
        let like = to_sheet.apply(middle.0, middle.1);
        Some(Sheet { scale, origin: (origin.0 as i64, origin.1 as i64), size, to_sheet, like })
    }

    /// The symbol's pixels that something in `area` of the sheet can lie on.
    pub fn on_symbol(&self, (l, t, r, b): Area) -> Option<Area> {
        let grown = ((l - 1) as f64, (t - 1) as f64, (r + 1) as f64, (b + 1) as f64);
        let (l, t, r, b) = self.to_sheet.box_back(grown, self.like)?;
        Some((l.floor() as i64, t.floor() as i64, r.ceil() as i64, b.ceil() as i64))
    }

    /// The part of the sheet the symbol's pixels in `area` are made from.
    pub fn under(&self, area: Area) -> Area {
        let (x, y, w, h) =
            self.to_sheet.map_rect(area.0 as f64, area.1 as f64, (area.2 - area.0) as f64, (area.3 - area.1) as f64);
        let at = |v: f64, most: u32| v.clamp(0.0, f64::from(most)) as i64;
        let (l, t) = (at(x.floor() - 1.0, self.size.0), at(y.floor() - 1.0, self.size.1));
        let (r, b) = (at((x + w).ceil() + 1.0, self.size.0), at((y + h).ceil() + 1.0, self.size.1));
        (l, t, r.max(l), b.max(t))
    }

    /// What is drawn on the sheet (`image`, its top-left pixel at `at` there) in the symbol's `area`.
    pub fn layer(&self, image: &RgbaImage, at: (i64, i64), area: Area) -> RgbaImage {
        seen(image, at, |x, y| self.to_sheet.apply(x, y), area)
    }

    /// The same for one value to a pixel of the whole sheet, `beside` it `outside`.
    pub fn values(&self, sheet: &[f32], outside: f32, area: Area) -> Vec<f32> {
        self.each(area, |x, y| self.at(x, y).and_then(|i| sheet.get(i).copied()).unwrap_or(outside), |v| v)
    }

    pub fn covers(&self, sheet: &[u8], area: Area) -> Vec<u8> {
        let get = |x, y| self.at(x, y).and_then(|i| sheet.get(i).copied()).map_or(0.0, f32::from);
        self.each(area, get, |v| v.round() as u8)
    }

    fn at(&self, x: i64, y: i64) -> Option<usize> {
        let (w, h) = (i64::from(self.size.0), i64::from(self.size.1));
        ((0..w).contains(&x) && (0..h).contains(&y)).then_some((y * w + x) as usize)
    }

    fn each<T>(&self, (l, t, r, b): Area, get: impl Fn(i64, i64) -> f32, made: impl Fn(f32) -> T) -> Vec<T> {
        let one = |x, y| [get(x, y)];
        let row = |y| (l..r).map(move |x| (x, y));
        (t..b).flat_map(row).map(|p| made(average(&|x, y| self.to_sheet.apply(x, y), p, &one)[0])).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 100 x 80 picture leaning back: its top edge half as wide as its bottom one.
    fn leaning() -> Affine {
        let quad = [(45.0, 20.0), (95.0, 20.0), (120.0, 90.0), (20.0, 90.0)];
        Affine::rect_to_quad((0.0, 0.0, 100.0, 80.0), quad).expect("a perspective")
    }

    #[test]
    fn stretch_is_what_small_steps_show() {
        let m = leaning();
        for p in [(50.0, 5.0), (10.0, 70.0)] {
            let o = m.apply(p.0, p.1);
            let (mut least, mut most) = (f64::MAX, 0.0f64);
            for k in 0..360 {
                let (s, c) = f64::from(k).to_radians().sin_cos();
                let q = m.apply(p.0 + c * 1e-4, p.1 + s * 1e-4);
                let far = (q.0 - o.0).hypot(q.1 - o.1) / 1e-4;
                (least, most) = (least.min(far), most.max(far));
            }
            let (a, b) = stretch(&m, p);
            assert!((a - least).abs() < 1e-3 && (b - most).abs() < 1e-3, "{a} {b}, {least} {most}");
        }
    }

    #[test]
    fn boxes_and_room_stop_at_the_horizon() {
        let m = leaning();
        let back = m.invert().expect("a way back");
        // The canvas far above the picture lies behind the horizon.
        let like = m.apply(50.0, 40.0);
        assert!(map_box(&back, (0.0, -900.0, 100.0, -800.0), like).is_none());
        let (_, t, _, b) = map_box(&back, (0.0, -900.0, 100.0, 90.0), like).expect("a box");
        assert!(t < -1000.0 && (b - 80.0).abs() < 1e-6, "{t} {b}");
        // It comes nearer downward, up to the horizon at 160: there is room for half the way.
        let own = (0, 0, 100, 80);
        assert_eq!(in_front(&m, own, (-500, -1000, 600, 200)), Some((-500, -1000, 600, 120)));
        // The picture's upper edge is 160 before it, so what is three times as deep ends 320 above;
        // with the horizon on the canvas the room does too.
        let low = Affine::translate(0.0, 100.0).then(&m);
        let room = canvas_box(&low, own, (200, 260)).expect("a box");
        assert!((-321..=-319).contains(&room.1) && room.3 > 80 && room.0 > -2000 && room.2 < 2000, "{room:?}");
        assert!(in_front(&m, (0, 0, 100, 170), own).is_none());
        // Points beyond it stay on the side they are on.
        let far = front_point(&back, (50.0, -900.0), like);
        assert!(far.1 < -1000.0, "{far:?}");
        let (a, b) = (front_point(&back, (70.0, 50.0), like), back.apply(70.0, 50.0));
        assert_eq!(a, b);
    }

    #[test]
    fn an_even_scale_needs_no_sheet() {
        let turned = Affine { a: 0.3, b: 0.4, c: -0.4, d: 0.3, ..Affine::IDENTITY };
        assert!(Sheet::new(&Route::plain(&turned).expect("a way back"), (0, 0, 100, 80), (200, 160), 9.0).is_none());
        let wide = Affine { a: 0.5, d: 0.25, ..Affine::IDENTITY };
        let s = Sheet::new(&Route::plain(&wide).expect("a way back"), (0, 0, 100, 80), (200, 160), 9.0).expect("a sheet");
        assert_eq!(s.scale, MAX_SCALE);
        // A picture laid on it and back is much as it was.
        let mut image = RgbaImage::new(100, 80, Rgba::TRANSPARENT);
        for (i, p) in image.pixels_mut().iter_mut().enumerate() {
            *p = Rgba::new((i % 100) as u8, (i / 100) as u8, 90, 255);
        }
        let there = seen(&image, (0, 0), |x, y| s.to_sheet.back(x, y), (0, 0, i64::from(s.size.0), i64::from(s.size.1)));
        let again = s.layer(&there, (0, 0), (0, 0, 100, 80));
        for (x, y) in [(10, 10), (50, 40), (90, 70)] {
            let (a, b) = (image.get(x, y).expect("a pixel"), again.get(x, y).expect("a pixel"));
            assert!(a.r.abs_diff(b.r) <= 1 && a.g.abs_diff(b.g) <= 1 && b.a == 255, "{a:?} {b:?}");
        }
    }
}
