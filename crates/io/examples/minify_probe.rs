//! How Fireworks shrinks a symbol instance's bitmap: `minify_probe <file.png> [out_dir]`.
//! Takes the first top-level instance whose symbol holds one bitmap and an axis-aligned matrix,
//! redraws it with candidate methods (FireCraft's bilinear, area averaging, mipmaps,
//! supersampling) and scores each against Fireworks' own render stored in the file (over white,
//! inside the instance's box; match = within 8 levels).
use firecraft_doc::{ElementKind, Symbol};
use firecraft_raster::transform::{Resample, sample, transform_image_with};
use firecraft_raster::{Rgba, RgbaImage};

/// Premultiplied colour, 0..1 per channel.
#[derive(Clone, Copy, Default)]
struct P([f64; 4]);

impl P {
    fn of(c: Rgba) -> P {
        let a = f64::from(c.a) / 255.0;
        P([f64::from(c.r) / 255.0 * a, f64::from(c.g) / 255.0 * a, f64::from(c.b) / 255.0 * a, a])
    }
    fn add(&mut self, o: P, w: f64) {
        for i in 0..4 {
            self.0[i] += o.0[i] * w;
        }
    }
    fn scaled(self, w: f64) -> P {
        P(self.0.map(|v| v * w))
    }
    fn rgba(self) -> Rgba {
        let a = self.0[3];
        if a <= 0.0 {
            return Rgba::TRANSPARENT;
        }
        let c = |v: f64| ((v / a) * 255.0).round().clamp(0.0, 255.0) as u8;
        Rgba::new(c(self.0[0]), c(self.0[1]), c(self.0[2]), (a * 255.0).round().clamp(0.0, 255.0) as u8)
    }
}

/// Exact area average: each output pixel is the mean of the source over its footprint.
fn area(img: &RgbaImage, sx: f64, ox: f64, sy: f64, oy: f64, w: u32, h: u32) -> RgbaImage {
    // Canvas X = sx * u + ox (u: source pixel coordinate, a pixel covering [u, u+1)).
    let mut out = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    let span = |t: i64, s: f64, o: f64| ((t as f64 - o) / s, (t as f64 + 1.0 - o) / s);
    for ty in 0..i64::from(h) {
        let (v0, v1) = span(ty, sy, oy);
        for tx in 0..i64::from(w) {
            let (u0, u1) = span(tx, sx, ox);
            let mut acc = P::default();
            for v in v0.floor() as i64..v1.ceil() as i64 {
                let wy = (v1.min(v as f64 + 1.0) - v0.max(v as f64)).max(0.0);
                for u in u0.floor() as i64..u1.ceil() as i64 {
                    let wx = (u1.min(u as f64 + 1.0) - u0.max(u as f64)).max(0.0);
                    acc.add(P::of(img.get(u, v).unwrap_or(Rgba::TRANSPARENT)), wx * wy);
                }
            }
            out.set(tx, ty, acc.scaled(1.0 / ((u1 - u0) * (v1 - v0))).rgba());
        }
    }
    out
}

/// Halve an image with a 2 x 2 box (odd sizes: the last row/column averaged with transparency,
/// as a texture pyramid padded to even sizes would).
fn halve(img: &RgbaImage) -> RgbaImage {
    let (w, h) = (img.width().div_ceil(2), img.height().div_ceil(2));
    let mut out = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    for y in 0..i64::from(h) {
        for x in 0..i64::from(w) {
            let mut acc = P::default();
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                acc.add(P::of(img.get(2 * x + dx, 2 * y + dy).unwrap_or(Rgba::TRANSPARENT)), 0.25);
            }
            out.set(x, y, acc.rgba());
        }
    }
    out
}

/// Sample `img` (scaled `k` from the source) with the output mapping: bilinear at each output
/// pixel centre.
fn bilinear_level(img: &RgbaImage, k: f64, sx: f64, ox: f64, sy: f64, oy: f64, w: u32, h: u32) -> RgbaImage {
    let mut out = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    for ty in 0..i64::from(h) {
        for tx in 0..i64::from(w) {
            let u = (tx as f64 + 0.5 - ox) / sx * k - 0.5;
            let v = (ty as f64 + 0.5 - oy) / sy * k - 0.5;
            out.set(tx, ty, sample(img, u, v));
        }
    }
    out
}

/// n x n bilinear samples per output pixel, averaged.
fn supersample(img: &RgbaImage, n: u32, sx: f64, ox: f64, sy: f64, oy: f64, w: u32, h: u32) -> RgbaImage {
    let mut out = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    let nf = f64::from(n);
    for ty in 0..i64::from(h) {
        for tx in 0..i64::from(w) {
            let mut acc = P::default();
            for j in 0..n {
                for i in 0..n {
                    let cx = tx as f64 + (f64::from(i) + 0.5) / nf;
                    let cy = ty as f64 + (f64::from(j) + 0.5) / nf;
                    let u = (cx - ox) / sx - 0.5;
                    let v = (cy - oy) / sy - 0.5;
                    acc.add(P::of(sample(img, u, v)), 1.0 / (nf * nf));
                }
            }
            out.set(tx, ty, acc.rgba());
        }
    }
    out
}

/// A filter kernel and its radius (in its own units).
type Kernel = (fn(f64) -> f64, f64);

fn cubic(b: f64, c: f64, x: f64) -> f64 {
    // Mitchell-Netravali family (b = 0: Keys cubics with a = -c).
    let x = x.abs();
    if x < 1.0 {
        ((12.0 - 9.0 * b - 6.0 * c) * x * x * x + (-18.0 + 12.0 * b + 6.0 * c) * x * x + (6.0 - 2.0 * b)) / 6.0
    } else if x < 2.0 {
        ((-b - 6.0 * c) * x * x * x + (6.0 * b + 30.0 * c) * x * x + (-12.0 * b - 48.0 * c) * x + (8.0 * b + 24.0 * c))
            / 6.0
    } else {
        0.0
    }
}
fn catmull(x: f64) -> f64 { cubic(0.0, 0.5, x) }
fn keys75(x: f64) -> f64 { cubic(0.0, 0.75, x) }
fn keys100(x: f64) -> f64 { cubic(0.0, 1.0, x) }
fn mitchell(x: f64) -> f64 { cubic(1.0 / 3.0, 1.0 / 3.0, x) }
fn bspline(x: f64) -> f64 { cubic(1.0, 0.0, x) }
fn tent(x: f64) -> f64 { (1.0 - x.abs()).max(0.0) }
fn boxk(x: f64) -> f64 { if x.abs() <= 0.5 { 1.0 } else { 0.0 } }
fn lanczos(n: f64, x: f64) -> f64 {
    if x == 0.0 { return 1.0; }
    if x.abs() >= n { return 0.0; }
    let px = std::f64::consts::PI * x;
    n * px.sin() * (px / n).sin() / (px * px)
}
fn lanczos2(x: f64) -> f64 { lanczos(2.0, x) }
fn lanczos3(x: f64) -> f64 { lanczos(3.0, x) }

/// Resample one axis with `k` stretched over the output pixel's footprint (`stretch` source
/// pixels per kernel unit, at least 1). Output t's centre maps to source `(t + 0.5 - o) / s - 0.5`.
fn axis(src: &[P], len_out: usize, s: f64, o: f64, k: Kernel, stretch: f64) -> Vec<P> {
    let (f, r) = k;
    (0..len_out)
        .map(|t| {
            let c = (t as f64 + 0.5 - o) / s - 0.5;
            let reach = r * stretch;
            let (lo, hi) = ((c - reach).floor() as i64, (c + reach).ceil() as i64);
            let (mut acc, mut sum) = (P::default(), 0.0);
            for u in lo..=hi {
                let wgt = f((u as f64 - c) / stretch);
                if wgt == 0.0 { continue; }
                sum += wgt;
                if let Some(p) = usize::try_from(u).ok().and_then(|u| src.get(u)) {
                    acc.add(*p, wgt);
                }
            }
            if sum == 0.0 { P::default() } else { acc.scaled(1.0 / sum) }
        })
        .collect()
}

/// Separable resampling with `k` stretched to the footprint (`stretch_by_scale`) or not.
fn separable(img: &RgbaImage, k: Kernel, stretch_by_scale: bool, sx: f64, ox: f64, sy: f64, oy: f64, w: u32, h: u32) -> RgbaImage {
    let (iw, ih) = (img.width() as usize, img.height() as usize);
    let (stx, sty) = if stretch_by_scale { ((1.0 / sx).max(1.0), (1.0 / sy).max(1.0)) } else { (1.0, 1.0) };
    // Rows first.
    let mut mid = vec![P::default(); w as usize * ih];
    for y in 0..ih {
        let row: Vec<P> = (0..iw).map(|x| P::of(img.get(x as i64, y as i64).unwrap_or_default())).collect();
        let out = axis(&row, w as usize, sx, ox, k, stx);
        mid[y * w as usize..(y + 1) * w as usize].copy_from_slice(&out);
    }
    let mut out = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    for x in 0..w as usize {
        let col: Vec<P> = (0..ih).map(|y| mid[y * w as usize + x]).collect();
        for (y, p) in axis(&col, h as usize, sy, oy, k, sty).into_iter().enumerate() {
            // Clamp negative lobes like an 8-bit result would.
            let a = p.0[3].clamp(0.0, 1.0);
            let q = P([p.0[0].clamp(0.0, a), p.0[1].clamp(0.0, a), p.0[2].clamp(0.0, a), a]);
            out.set(x as i64, y as i64, q.rgba());
        }
    }
    out
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("usage: minify_probe <file.png> [out_dir]")?;
    let out_dir = args.next();
    let bytes = std::fs::read(&path)?;
    let doc = firecraft_io::open(&bytes, None)?;
    let fw = firecraft_io::decode_png(&bytes)?;
    let symbols: &[Symbol] = &doc.symbols;
    let (m, bitmap) = doc
        .layers
        .iter()
        .flat_map(|l| l.elements(0))
        .find_map(|e| {
            let ElementKind::Instance { symbol, matrix, .. } = &e.kind else { return None };
            // NAME=...: that instance (by its object name).
            if std::env::var("NAME").is_ok_and(|n| e.name.as_deref() != Some(n.as_str())) {
                return None;
            }
            let s = symbols.iter().find(|s| s.id == *symbol)?;
            let inner: Vec<_> = s.layers.iter().flat_map(|l| l.elements(0)).collect();
            match inner.as_slice() {
                [only] => match &only.kind {
                    ElementKind::Bitmap(b) => Some((*matrix, b.clone())),
                    _ => None,
                },
                _ => None,
            }
        })
        .ok_or("no instance of a one-bitmap symbol")?;
    println!("matrix {m:?}");
    println!("bitmap at {},{} {}x{}", bitmap.x, bitmap.y, bitmap.image.width(), bitmap.image.height());
    if m.b != 0.0 || m.c != 0.0 {
        return Err("not axis-aligned".into());
    }
    // Canvas X = a * (bitmap.x + u) + e.
    let (sx, sy) = (m.a, m.d);
    let (ox, oy) = (m.a * bitmap.x as f64 + m.e, m.d * bitmap.y as f64 + m.f);
    let (w, h) = (fw.width(), fw.height());
    let img = &bitmap.image;
    let kernels: [(&str, Kernel); 9] = [
        ("box", (boxk, 0.5)),
        ("tent", (tent, 1.0)),
        ("catmull-rom", (catmull, 2.0)),
        ("keys a=-0.75", (keys75, 2.0)),
        ("keys a=-1", (keys100, 2.0)),
        ("mitchell", (mitchell, 2.0)),
        ("b-spline", (bspline, 2.0)),
        ("lanczos2", (lanczos2, 2.0)),
        ("lanczos3", (lanczos3, 3.0)),
    ];
    // GRID=1: for each kernel, the offset (0.05 px steps) that fits best.
    if std::env::var_os("GRID").is_some() {
        let (gx0, gy0) = (ox.floor().max(0.0) as i64, oy.floor().max(0.0) as i64);
        let (gx1, gy1) = (
            ((sx * img.width() as f64 + ox).ceil() as i64).min(i64::from(w)),
            ((sy * img.height() as f64 + oy).ceil() as i64).min(i64::from(h)),
        );
        let (cw, ch) = ((gx1 - gx0).max(1) as u32, (gy1 - gy0).max(1) as u32);
        let score = |c: &RgbaImage| {
            let (mut ok, mut sum, mut n) = (0u64, 0u64, 0u64);
            for y in gy0..gy1 {
                for x in gx0..gx1 {
                    // Only where the instance hides whatever is under it.
                    let q = c.get(x - gx0, y - gy0);
                    if q.is_none_or(|p| p.a < 255) {
                        continue;
                    }
                    let a = Rgba::WHITE.over(fw.get(x, y).unwrap_or_default(), 255);
                    let b = Rgba::WHITE.over(q.unwrap_or_default(), 255);
                    let d = [a.r.abs_diff(b.r), a.g.abs_diff(b.g), a.b.abs_diff(b.b)].into_iter().max().unwrap_or(0);
                    sum += u64::from(d);
                    ok += u64::from(d <= 8);
                    n += 1;
                }
            }
            (ok as f64 * 100.0 / n.max(1) as f64, sum as f64 / n.max(1) as f64)
        };
        // HALVE=1: halve the bitmap (2 x 2 box) until the scale left is at least 0.5 (rule
        // "lt": while under 0.5; rule "le": also at exactly 0.5), then one unstretched kernel.
        let halving = std::env::var_os("HALVE").is_some();
        let mut plans: Vec<(String, Kernel, usize, bool)> = Vec::new();
        if halving {
            for (rule, strict) in [("lt", true), ("le", false)] {
                let mut k = 0;
                while if strict { sx * f64::from(1u32 << k) < 0.5 } else { sx * f64::from(1u32 << k) <= 0.5 } {
                    k += 1;
                }
                for (name, kern) in [("tent", (tent as fn(f64) -> f64, 1.0)), ("catmull-rom", (catmull, 2.0)), ("keys a=-0.75", (keys75, 2.0)), ("keys a=-1", (keys100, 2.0)), ("lanczos3", (lanczos3, 3.0))] {
                    plans.push((format!("halve x{k} ({rule}) + {name}"), kern, k, false));
                }
            }
        } else {
            for (name, k) in kernels {
                if matches!(name, "catmull-rom" | "keys a=-0.75" | "keys a=-1" | "tent") {
                    plans.push((format!("stretched {name}"), k, 0, true));
                    plans.push((format!("plain {name}"), k, 0, false));
                }
            }
        }
        let mut levels = vec![img.clone()];
        for _ in 0..6 {
            let next = halve(levels.last().ok_or("no level")?);
            levels.push(next);
        }
        for (name, k, level, stretch) in plans {
            let src = levels.get(level).ok_or("no level")?;
            let f = f64::from(1u32 << level);
            let run = |dx: f64, dy: f64| {
                separable(src, k, stretch, sx * f, ox + dx - gx0 as f64, sy * f, oy + dy - gy0 as f64, cw, ch)
            };
            // Coarse then fine.
            let mut best = (f64::MAX, 0.0, 0.0, 0.0);
            for i in -4..=24 {
                for j in -10..=24 {
                    let (dx, dy) = (f64::from(i) * 0.05, f64::from(j) * 0.05);
                    if i % 2 != 0 || j % 2 != 0 { continue; }
                    let (m, d) = score(&run(dx, dy));
                    if d < best.0 { best = (d, m, dx, dy); }
                }
            }
            let (_, _, bx, by) = best;
            for i in -2..=2 {
                for j in -2..=2 {
                    let (dx, dy) = (bx + f64::from(i) * 0.025, by + f64::from(j) * 0.025);
                    let (m, d) = score(&run(dx, dy));
                    if d < best.0 { best = (d, m, dx, dy); }
                }
            }
            println!("{name:30} best shift {:+.3},{:+.3}: match {:5.1}%  mean delta {:5.2}", best.2, best.3, best.1, best.0);
        }
        return Ok(());
    }
    let mut candidates: Vec<(String, RgbaImage)> = Vec::new();
    // FireCraft's current path: the whole matrix applied with one kernel.
    let place = |method: Resample| {
        let mut canvas = RgbaImage::new(w, h, Rgba::TRANSPARENT);
        if let Some((t, x, y)) = transform_image_with(img, bitmap.x, bitmap.y, &m, method) {
            canvas.copy_from(&t, x, y);
        }
        canvas
    };
    candidates.push(("fc bilinear".into(), place(Resample::Bilinear)));
    candidates.push(("fc bicubic".into(), place(Resample::Bicubic)));
    candidates.push(("area average".into(), area(img, sx, ox, sy, oy, w, h)));
    // Mipmap levels: level k is the source halved k times.
    let mut levels = vec![img.clone()];
    for _ in 0..4 {
        let next = halve(levels.last().ok_or("no level")?);
        levels.push(next);
    }
    for (k, level) in levels.iter().enumerate().skip(1) {
        let f = f64::from(1u32 << k);
        candidates.push((format!("mip level {k} + bilinear"), bilinear_level(level, 1.0 / f, sx, ox, sy, oy, w, h)));
    }
    // Trilinear between the two levels around the scale.
    let lod = (1.0 / sx).log2();
    let (k0, t) = (lod.floor() as usize, lod.fract());
    if let (Some(a), Some(b)) = (levels.get(k0), levels.get(k0 + 1)) {
        let fa = bilinear_level(a, 1.0 / f64::from(1u32 << k0), sx, ox, sy, oy, w, h);
        let fb = bilinear_level(b, 1.0 / f64::from(1u32 << (k0 + 1)), sx, ox, sy, oy, w, h);
        let mut tri = RgbaImage::new(w, h, Rgba::TRANSPARENT);
        for y in 0..i64::from(h) {
            for x in 0..i64::from(w) {
                let mut acc = P::default();
                acc.add(P::of(fa.get(x, y).unwrap_or_default()), 1.0 - t);
                acc.add(P::of(fb.get(x, y).unwrap_or_default()), t);
                tri.set(x, y, acc.rgba());
            }
        }
        candidates.push((format!("trilinear (levels {k0},{})", k0 + 1), tri));
    }
    for n in [2, 4, 5, 8] {
        candidates.push((format!("supersample {n}x{n}"), supersample(img, n, sx, ox, sy, oy, w, h)));
    }
    for (name, k) in kernels {
        candidates.push((format!("stretched {name}"), separable(img, k, true, sx, ox, sy, oy, w, h)));
    }
    if std::env::var_os("SHIFTS").is_some() {
        for (name, k) in kernels {
            for (dx, dy) in [(-0.5, 0.0), (0.5, 0.0), (0.0, -0.5), (0.0, 0.5), (-0.25, -0.25), (0.25, 0.25), (-0.5, -0.5), (0.5, 0.5)] {
                candidates.push((format!("stretched {name} shift {dx},{dy}"), separable(img, k, true, sx, ox + dx, sy, oy + dy, w, h)));
            }
        }
    }
    // Score inside the instance's box.
    let (x0, y0) = (ox.floor().max(0.0) as i64, oy.floor().max(0.0) as i64);
    let (x1, y1) = (
        ((sx * img.width() as f64 + ox).ceil() as i64).min(i64::from(w)),
        ((sy * img.height() as f64 + oy).ceil() as i64).min(i64::from(h)),
    );
    for (name, c) in &candidates {
        let (mut ok, mut sum, mut n) = (0u64, 0u64, 0u64);
        for y in y0..y1 {
            for x in x0..x1 {
                let a = Rgba::WHITE.over(fw.get(x, y).unwrap_or_default(), 255);
                let b = Rgba::WHITE.over(c.get(x, y).unwrap_or_default(), 255);
                let d = [a.r.abs_diff(b.r), a.g.abs_diff(b.g), a.b.abs_diff(b.b)].into_iter().max().unwrap_or(0);
                sum += u64::from(d);
                ok += u64::from(d <= 8);
                n += 1;
            }
        }
        let n = n.max(1) as f64;
        println!("{name:28} match {:5.1}%  mean delta {:5.2}", ok as f64 * 100.0 / n, sum as f64 / n);
        if let Some(dir) = &out_dir {
            std::fs::create_dir_all(dir)?;
            let file = format!("{dir}/{}.png", name.replace([' ', '(', ')', ','], "_"));
            std::fs::write(file, firecraft_io::encode_png(c, 72.0)?)?;
        }
    }
    Ok(())
}
