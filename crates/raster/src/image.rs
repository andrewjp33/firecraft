//! Straight-alpha RGBA8 images.

use crate::mask::Mask;

/// One pixel, straight (not premultiplied) alpha.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const TRANSPARENT: Rgba = Rgba {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };
    /// What Fireworks MX leaves in a fully deleted pixel (observed: `00FFFFFF` ARGB).
    pub const CLEARED: Rgba = Rgba {
        r: 255,
        g: 255,
        b: 255,
        a: 0,
    };
    pub const WHITE: Rgba = Rgba {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    pub const BLACK: Rgba = Rgba {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Parse `#rrggbb` or `#rrggbbaa`.
    pub fn from_hex(s: &str) -> Option<Self> {
        let s = s.strip_prefix('#').unwrap_or(s);
        let v = u32::from_str_radix(s, 16).ok()?;
        match s.len() {
            6 => Some(Self::new((v >> 16) as u8, (v >> 8) as u8, v as u8, 255)),
            8 => Some(Self::new(
                (v >> 24) as u8,
                (v >> 16) as u8,
                (v >> 8) as u8,
                v as u8,
            )),
            _ => None,
        }
    }

    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }

    /// Source-over composite of `src` onto `self` with an extra opacity (0..=255), as Fireworks
    /// MX and CS6 do it. Measured onto opaque pixels (21,600 of semi-transparent texture fills
    /// over white, exact), as Color Fill (every opacity on alpha 5..=255, 4 million values, exact)
    /// and for bitmaps over semi-transparent ones (24,576 pixels, 0.2% differ by 1).
    pub fn over(self, src: Rgba, opacity: u8) -> Rgba {
        // round(alpha * opacity / 255) (an image at 50% object opacity).
        let sa = div255(src.a as u32 * opacity as u32);
        if sa == 0 {
            return self;
        }
        let da = self.a as u32;
        // The new alpha is rounded, the source's share in it cut to a byte, the mix rounded.
        let out_a = sa + da - div255(sa * da);
        let share = sa * 255 / out_a.max(1);
        let mix = |s: u8, d: u8| div255(s as u32 * share + d as u32 * (255 - share)).min(255) as u8;
        Rgba::new(mix(src.r, self.r), mix(src.g, self.g), mix(src.b, self.b), out_a as u8)
    }

    /// [`over`](Self::over) for Precise colour math: the same, rounded once.
    pub fn over_precise(self, src: Rgba, opacity: u8) -> Rgba {
        let sa = src.a as f64 * opacity as f64 / (255.0 * 255.0);
        if sa <= 0.0 {
            return self;
        }
        let da = self.a as f64 / 255.0;
        let out_a = sa + da * (1.0 - sa);
        let mix = |s: u8, d: u8| {
            let v = (s as f64 * sa + d as f64 * da * (1.0 - sa)) / out_a;
            v.round().clamp(0.0, 255.0) as u8
        };
        Rgba::new(mix(src.r, self.r), mix(src.g, self.g), mix(src.b, self.b), (out_a * 255.0).round() as u8)
    }
}

/// `v / 255`, rounded, for the product of two bytes.
pub(crate) fn div255(v: u32) -> u32 {
    let v = v + 128;
    (v + (v >> 8)) >> 8
}

/// A rectangular RGBA image. Pixels are shared copy-on-write: cloning is cheap (undo snapshots
/// share unchanged bitmaps) and the first write to a shared image copies it.
#[derive(Clone)]
pub struct RgbaImage {
    width: u32,
    height: u32,
    pixels: std::sync::Arc<Vec<Rgba>>,
    /// See [`stamp`](Self::stamp).
    stamp: u64,
}

impl PartialEq for RgbaImage {
    fn eq(&self, other: &Self) -> bool {
        (self.width, self.height) == (other.width, other.height) && self.pixels == other.pixels
    }
}

impl Eq for RgbaImage {}

impl std::fmt::Debug for RgbaImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RgbaImage")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("pixels", &self.pixels)
            .finish()
    }
}

/// A stamp no image has had yet.
fn fresh_stamp() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Images larger than this many pixels are refused (64k x 64k guards hostile sizes).
pub const MAX_PIXELS: u64 = 1 << 32;

impl RgbaImage {
    /// A new image filled with `fill`. Sizes above [`MAX_PIXELS`] produce an empty image.
    pub fn new(width: u32, height: u32, fill: Rgba) -> Self {
        let n = width as u64 * height as u64;
        if n > MAX_PIXELS {
            return Self {
                width: 0,
                height: 0,
                pixels: Default::default(),
                stamp: fresh_stamp(),
            };
        }
        Self {
            width,
            height,
            pixels: std::sync::Arc::new(vec![fill; n as usize]),
            stamp: fresh_stamp(),
        }
    }

    /// Wrap pixels; `None` if the length does not match.
    pub fn from_pixels(width: u32, height: u32, pixels: Vec<Rgba>) -> Option<Self> {
        (pixels.len() as u64 == width as u64 * height as u64).then(|| Self {
            width,
            height,
            pixels: std::sync::Arc::new(pixels),
            stamp: fresh_stamp(),
        })
    }

    /// From tightly packed RGBA bytes.
    pub fn from_rgba_bytes(width: u32, height: u32, bytes: &[u8]) -> Option<Self> {
        let px = bytes
            .as_chunks::<4>().0.iter()
            .map(|c| Rgba::new(c[0], c[1], c[2], c[3]))
            .collect();
        Self::from_pixels(width, height, px)
    }

    pub fn to_rgba_bytes(&self) -> Vec<u8> {
        self.pixels.iter().flat_map(|p| [p.r, p.g, p.b, p.a]).collect()
    }

    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn pixels(&self) -> &[Rgba] {
        &self.pixels
    }
    pub fn pixels_mut(&mut self) -> &mut [Rgba] {
        self.writable().as_mut_slice()
    }

    /// Identifies these pixels: images with the same stamp have the same pixels (copies share
    /// it), and every write gives a new one. Unlike the buffer's address, a stamp is never
    /// reused, so caches can key on it safely (a freed buffer's address can come back for
    /// different pixels).
    pub fn stamp(&self) -> u64 {
        self.stamp
    }

    /// The pixels, to change: copied first if shared, and stamped anew.
    fn writable(&mut self) -> &mut Vec<Rgba> {
        self.stamp = fresh_stamp();
        std::sync::Arc::make_mut(&mut self.pixels)
    }

    fn index(&self, x: i64, y: i64) -> Option<usize> {
        (x >= 0 && y >= 0 && x < self.width as i64 && y < self.height as i64)
            .then(|| y as usize * self.width as usize + x as usize)
    }

    pub fn get(&self, x: i64, y: i64) -> Option<Rgba> {
        self.index(x, y).and_then(|i| self.pixels.get(i).copied())
    }

    pub fn set(&mut self, x: i64, y: i64, p: Rgba) {
        if let Some(i) = self.index(x, y)
            && let Some(d) = self.writable().get_mut(i)
        {
            *d = p;
        }
    }

    /// Remove the selected pixels (Edit > Clear / Delete). Partial coverage scales alpha;
    /// fully removed pixels become [`Rgba::CLEARED`] as in Fireworks MX.
    pub fn clear_masked(&mut self, mask: &Mask) {
        for (p, &m) in self.writable().iter_mut().zip(mask.data()) {
            if m == 0 {
                continue;
            }
            let a = p.a as u32 * (255 - m as u32) / 255;
            *p = if a == 0 {
                Rgba::CLEARED
            } else {
                Rgba { a: a as u8, ..*p }
            };
        }
    }

    /// The selected pixels as a new image (alpha scaled by coverage); unselected pixels are
    /// transparent. Used by Cut/Copy and "Cut to new layer".
    pub fn extract_masked(&self, mask: &Mask) -> RgbaImage {
        let pixels = self
            .pixels
            .iter()
            .zip(mask.data())
            .map(|(p, &m)| {
                let a = p.a as u32 * m as u32 / 255;
                if a == 0 {
                    Rgba::TRANSPARENT
                } else {
                    Rgba { a: a as u8, ..*p }
                }
            })
            .collect();
        RgbaImage {
            width: self.width,
            height: self.height,
            pixels: std::sync::Arc::new(pixels),
            stamp: fresh_stamp(),
        }
    }

    /// Composite `src` onto this image at offset (`dx`, `dy`).
    /// Composite `src` at (`dx`, `dy`) with a blend mode.
    pub fn draw_blend(
        &mut self,
        src: &RgbaImage,
        dx: i64,
        dy: i64,
        opacity: u8,
        mode: crate::blend::BlendMode,
    ) {
        self.draw_blend_with(src, dx, dy, opacity, mode, crate::ColorMath::Classic);
    }

    /// [`draw_blend`](Self::draw_blend) with a choice of colour-math precision.
    /// The part of `src` placed at (`dx`, `dy`) that lands on this image: (source x, source
    /// y, destination x, destination y, width, height).
    fn clip(&self, src: &RgbaImage, dx: i64, dy: i64) -> Option<(usize, usize, usize, usize, usize, usize)> {
        let x0 = dx.max(0);
        let y0 = dy.max(0);
        let x1 = (dx + src.width as i64).min(self.width as i64);
        let y1 = (dy + src.height as i64).min(self.height as i64);
        (x1 > x0 && y1 > y0).then(|| {
            (
                (x0 - dx) as usize,
                (y0 - dy) as usize,
                x0 as usize,
                y0 as usize,
                (x1 - x0) as usize,
                (y1 - y0) as usize,
            )
        })
    }

    /// Apply `f(destination, source)` to each overlapping pixel pair, row by row.
    fn blend_rows(&mut self, src: &RgbaImage, dx: i64, dy: i64, mut f: impl FnMut(&mut Rgba, Rgba)) {
        let Some((sx, sy, tx, ty, w, h)) = self.clip(src, dx, dy) else {
            return;
        };
        let (sw, tw) = (src.width as usize, self.width as usize);
        let dst = self.writable();
        for row in 0..h {
            let s0 = (sy + row) * sw + sx;
            let t0 = (ty + row) * tw + tx;
            let (Some(srow), Some(trow)) = (src.pixels.get(s0..s0 + w), dst.get_mut(t0..t0 + w)) else {
                continue;
            };
            for (d, &sp) in trow.iter_mut().zip(srow) {
                f(d, sp);
            }
        }
    }

    pub fn draw_blend_with(
        &mut self,
        src: &RgbaImage,
        dx: i64,
        dy: i64,
        opacity: u8,
        mode: crate::blend::BlendMode,
        math: crate::ColorMath,
    ) {
        self.draw_blend_at(src, (dx, dy), (0, 0), opacity, mode, math);
    }

    /// Composite `src`, placed at canvas (`x`, `y`), onto this image, whose top-left is canvas
    /// (`ox`, `oy`). Dissolve's pattern belongs to the canvas, so it stays put however the canvas
    /// is cut up for drawing.
    pub fn draw_blend_at(
        &mut self,
        src: &RgbaImage,
        (x, y): (i64, i64),
        (ox, oy): (i64, i64),
        opacity: u8,
        mode: crate::blend::BlendMode,
        math: crate::ColorMath,
    ) {
        use crate::blend::{BlendMode, dissolve_shows};
        let (dx, dy) = (x - ox, y - oy);
        if opacity == 0 {
            return;
        }
        if mode == BlendMode::Normal && math == crate::ColorMath::Precise {
            return self.blend_rows(src, dx, dy, |d, s| match (s.a, opacity) {
                (0, _) => {}
                (255, 255) => *d = s,
                _ => *d = d.over_precise(s, opacity),
            });
        }
        if mode == BlendMode::Normal {
            return self.draw(src, dx, dy, opacity);
        }
        if mode == BlendMode::Dissolve {
            // The pixels that show, each with its own alpha.
            let mut shown = src.clone();
            let w = i64::from(src.width()).max(1);
            for (i, p) in shown.pixels_mut().iter_mut().enumerate() {
                let i = i as i64;
                if p.a != 0 && !dissolve_shows(x + i % w, y + i / w, p.a, opacity) {
                    *p = Rgba::TRANSPARENT;
                }
            }
            return self.draw(&shown, dx, dy, 255);
        }
        self.blend_rows(src, dx, dy, |d, s| {
            if s.a != 0 {
                *d = mode.composite_with(*d, s, opacity, math);
            }
        });
    }

    /// Turn this layer, whose top-left is at (`x`, `y`) of `base`, into what `mode` makes of it
    /// there: drawn as with Normal at the returned opacity, over `base` or over a layer lying on
    /// it, it gives what `mode` gives at `opacity`. Pixels that change nothing become transparent.
    /// (Not for Erase, which takes away.)
    pub fn blend_against(
        &mut self,
        base: &RgbaImage,
        (x, y): (i64, i64),
        opacity: u8,
        mode: crate::blend::BlendMode,
        math: crate::ColorMath,
    ) -> u8 {
        use crate::blend::{BlendMode, dissolve_shows};
        let w = i64::from(self.width).max(1);
        for (i, p) in self.pixels_mut().iter_mut().enumerate().filter(|(_, p)| p.a != 0) {
            let at = (x + i as i64 % w, y + i as i64 / w);
            if mode == BlendMode::Dissolve {
                if !dissolve_shows(at.0, at.1, p.a, opacity) {
                    *p = Rgba::TRANSPARENT;
                }
                continue;
            }
            let under = base.get(at.0, at.1).unwrap_or(Rgba::TRANSPARENT);
            *p = mode.blended(under, *p, math);
            let shown = match math {
                crate::ColorMath::Classic => under.over(*p, opacity),
                crate::ColorMath::Precise => under.over_precise(*p, opacity),
            };
            if shown == under {
                *p = Rgba::TRANSPARENT;
            }
        }
        if mode == BlendMode::Dissolve { 255 } else { opacity }
    }

    /// The smallest rectangle (x, y, width, height) holding every pixel that isn't fully
    /// transparent; `None` when they all are.
    pub fn content_rect(&self) -> Option<(u32, u32, u32, u32)> {
        let w = self.width() as usize;
        let rows = || self.pixels().chunks_exact(w.max(1));
        let shown = |row: &[Rgba]| row.iter().any(|p| p.a != 0);
        let top = rows().position(shown)?;
        let bottom = rows().rposition(shown)?;
        let (mut left, mut right) = (w, 0);
        for row in rows().skip(top).take(bottom - top + 1) {
            // Only what lies outside the columns found so far.
            if let Some(x) = row.iter().take(left).position(|p| p.a != 0) {
                left = x;
            }
            if let Some(x) = row.iter().skip(right).rposition(|p| p.a != 0) {
                right += x + 1;
            }
        }
        Some((left as u32, top as u32, (right - left) as u32, (bottom - top + 1) as u32))
    }

    /// The image without the fully transparent pixels around its content, and where that lies in
    /// it. Drawing it there gives the same picture.
    pub fn trimmed(self) -> (RgbaImage, i64, i64) {
        match self.content_rect() {
            None => (RgbaImage::new(0, 0, Rgba::TRANSPARENT), 0, 0),
            Some((0, 0, w, h)) if (w, h) == (self.width(), self.height()) => (self, 0, 0),
            Some((x, y, w, h)) => {
                let mut out = RgbaImage::new(w, h, Rgba::TRANSPARENT);
                out.copy_from(&self, -i64::from(x), -i64::from(y));
                (out, i64::from(x), i64::from(y))
            }
        }
    }

    /// The pixels of a rectangle inside the image, as RGBA bytes. (Here rather than in the
    /// interface, whose code debug builds don't optimize.)
    pub fn rect_bytes(&self, x: usize, y: usize, w: usize, h: usize) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(w * h * 4);
        for row in self.pixels().chunks_exact((self.width() as usize).max(1)).skip(y).take(h) {
            bytes.extend(row.iter().skip(x).take(w).flat_map(|p| [p.r, p.g, p.b, p.a]));
        }
        bytes
    }

    /// Replace the pixels under `src` (placed at `dx`, `dy`) with it.
    pub fn copy_from(&mut self, src: &RgbaImage, dx: i64, dy: i64) {
        self.blend_rows(src, dx, dy, |d, s| *d = s);
    }

    pub fn draw(&mut self, src: &RgbaImage, dx: i64, dy: i64, opacity: u8) {
        if opacity == 0 {
            return;
        }
        self.blend_rows(src, dx, dy, |d, s| {
            // `over`'s exact results for fully transparent and fully opaque sources.
            match (s.a, opacity) {
                (0, _) => {}
                (255, 255) => *d = s,
                _ => *d = d.over(s, opacity),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn over_is_correct_at_extremes() {
        let w = Rgba::WHITE;
        assert_eq!(w.over(Rgba::new(255, 0, 0, 255), 255), Rgba::new(255, 0, 0, 255));
        assert_eq!(w.over(Rgba::new(255, 0, 0, 0), 255), w);
        assert_eq!(
            Rgba::TRANSPARENT.over(Rgba::new(10, 20, 30, 128), 255),
            Rgba::new(10, 20, 30, 128)
        );
    }

    /// Fireworks CS6's results (probes/cs6_blend: m_normal and m_multiply; base, top, result).
    #[test]
    fn semi_transparent_pixels_composite_as_in_fireworks() {
        use crate::{BlendMode, ColorMath};
        let c = |v: [u8; 4]| Rgba::new(v[0], v[1], v[2], v[3]);
        for (base, top, normal, multiply) in [
            ([169, 132, 169, 3], [125, 47, 136, 8], [137, 70, 145, 11], [137, 70, 144, 11]),
            ([148, 106, 235, 20], [53, 72, 50, 32], [86, 84, 115, 49], [85, 82, 115, 49]),
            ([156, 47, 205, 90], [210, 227, 34, 64], [182, 135, 122, 131], [168, 103, 121, 131]),
            ([202, 130, 207, 150], [143, 155, 249, 144], [162, 147, 236, 209], [149, 116, 217, 209]),
            ([51, 186, 80, 240], [7, 30, 57, 224], [12, 48, 60, 253], [7, 41, 27, 253]),
        ] {
            let (base, top) = (c(base), c(top));
            assert_eq!(base.over(top, 255), c(normal));
            assert_eq!(BlendMode::Multiply.composite_with(base, top, 255, ColorMath::Classic), c(multiply));
            for (mode, want) in [(BlendMode::Normal, normal), (BlendMode::Multiply, multiply)] {
                let q = mode.composite_with(base, top, 255, ColorMath::Precise);
                let near = |a: u8, b: u8, tol| a.abs_diff(b) <= tol;
                // The byte steps are worth up to 2 levels on faint pixels.
                assert!(near(q.r, want[0], 2) && near(q.g, want[1], 2) && near(q.b, want[2], 2) && q.a == want[3], "{q:?} {want:?}");
            }
        }
    }

    /// Tint over a semi-transparent pixel: Fireworks MX's (classic) and CS6's values (mx_tint, m_tint).
    #[test]
    fn tint_over_transparency_differs_between_mx_and_cs6() {
        use crate::{BlendMode, ColorMath};
        let (base, top) = (Rgba::new(148, 106, 235, 20), Rgba::new(53, 72, 50, 32));
        let tint = |m: BlendMode| m.composite_with(base, top, 255, ColorMath::Classic);
        assert_eq!(tint(BlendMode::TintClassic), Rgba::new(116, 95, 173, 49));
        assert_eq!(tint(BlendMode::Tint), Rgba::new(89, 85, 119, 49));
        let opaque = Rgba { a: 255, ..base };
        let on_opaque = |m: BlendMode| m.composite_with(opaque, top, 255, ColorMath::Classic);
        assert_eq!(on_opaque(BlendMode::TintClassic), on_opaque(BlendMode::Tint));
    }

    #[test]
    fn trimming_keeps_the_content_in_its_place() {
        let mut img = RgbaImage::new(9, 7, Rgba::TRANSPARENT);
        for (x, y) in [(6, 2), (3, 4), (5, 5)] {
            img.set(x, y, Rgba::new(x as u8, y as u8, 9, 1));
        }
        assert_eq!(img.content_rect(), Some((3, 2, 4, 4)));
        let (small, x, y) = img.clone().trimmed();
        assert_eq!((small.width(), small.height(), x, y), (4, 4, 3, 2));
        let mut back = RgbaImage::new(9, 7, Rgba::TRANSPARENT);
        back.copy_from(&small, x, y);
        assert!(back.pixels() == img.pixels());
        assert_eq!(img.rect_bytes(6, 2, 1, 1), vec![6, 2, 9, 1]);
        assert_eq!(RgbaImage::new(5, 5, Rgba::TRANSPARENT).content_rect(), None);
        let full = RgbaImage::new(5, 5, Rgba::WHITE);
        assert_eq!(full.trimmed().0.width(), 5);
    }

    #[test]
    fn hex() {
        assert_eq!(Rgba::from_hex("#df0000"), Some(Rgba::new(0xdf, 0, 0, 255)));
        assert_eq!(Rgba::from_hex("#0000003f"), Some(Rgba::new(0, 0, 0, 0x3f)));
        assert_eq!(Rgba::from_hex("zz"), None);
    }

    #[test]
    fn clones_share_until_written() {
        let a = RgbaImage::new(4, 4, Rgba::WHITE);
        let mut b = a.clone();
        assert!(std::ptr::eq(a.pixels().as_ptr(), b.pixels().as_ptr()));
        b.set(0, 0, Rgba::BLACK);
        assert_eq!(a.get(0, 0), Some(Rgba::WHITE));
        assert_eq!(b.get(0, 0), Some(Rgba::BLACK));
    }

    /// Caches key images on their stamp: a buffer's address came back for different pixels once
    /// the old one was freed (gym3 on Windows: align, undo, then a stroke edit showed the
    /// undone alignment).
    #[test]
    fn stamps_follow_the_pixels_not_the_buffer() {
        let a = RgbaImage::new(4, 4, Rgba::WHITE);
        let mut b = a.clone();
        assert_eq!(a.stamp(), b.stamp(), "a copy shares the pixels");
        b.set(0, 0, Rgba::BLACK);
        assert_ne!(a.stamp(), b.stamp(), "a write");
        // Written in place (the buffer not shared, so not moved): still a new stamp.
        let before = b.stamp();
        b.pixels_mut()[1] = Rgba::BLACK;
        assert_ne!(before, b.stamp());
        // Equal pixels made separately are equal images, with their own stamps.
        let c = RgbaImage::new(4, 4, Rgba::WHITE);
        assert_eq!(a, c);
        assert_ne!(a.stamp(), c.stamp());
        // A buffer freed and allocated again for other pixels: a new stamp whatever its address.
        let first = RgbaImage::new(64, 64, Rgba::WHITE);
        let old = first.stamp();
        drop(first);
        let second = RgbaImage::new(64, 64, Rgba::BLACK);
        assert_ne!(old, second.stamp());
    }

    #[test]
    fn huge_sizes_do_not_allocate() {
        assert_eq!(RgbaImage::new(u32::MAX, u32::MAX, Rgba::WHITE).width(), 0);
    }
}
