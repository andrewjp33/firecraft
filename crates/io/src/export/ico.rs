//! ICO (Windows icons and favicons; Fireworks has no such export): the picture at its full size
//! and at each chosen one in one file. From 256 pixels a size is stored as a PNG, as in Windows'
//! own icons, smaller ones as 32-bit bitmaps, which every program that reads icons takes.
//!
//! The file's directory has a byte for each of a picture's sides, 256 written as 0. A larger one
//! is written as 0 too: programs find its size in the PNG.

use firecraft_doc::{ExportSettings, export::ICO_SIZES};
use firecraft_raster::{Rgba, RgbaImage};

use super::{Exported, png_rgb, still};
use crate::Result;

/// The square sizes the file gets, smallest first: the chosen ones that aren't larger than the
/// picture's longer side, nor the full size over again.
fn sizes(img: &RgbaImage, s: &ExportSettings) -> Vec<u32> {
    let (w, h) = (img.width(), img.height());
    let again = |n| s.ico_full() && (w, h) == (n, n);
    ICO_SIZES.into_iter().filter(|&n| s.has_ico_size(n) && n <= w.max(h) && !again(n)).collect()
}

/// The picture on a transparent square, in the middle (a pixel nearer the top left when it can't be).
fn square(img: &RgbaImage) -> RgbaImage {
    let (w, h) = (img.width(), img.height());
    if w == h {
        return img.clone();
    }
    let side = w.max(h);
    let (dx, dy) = (i64::from((side - w) / 2), i64::from((side - h) / 2));
    let mut out = RgbaImage::new(side, side, Rgba::TRANSPARENT);
    for y in 0..i64::from(h) {
        for x in 0..i64::from(w) {
            if let Some(p) = img.get(x, y) {
                out.set(x + dx, y + dy, p);
            }
        }
    }
    out
}

/// The source pixels under each of `n` pixels across `side`, with how much of each counts.
fn cover(side: u32, n: u32) -> Vec<Vec<(i64, f64)>> {
    let k = f64::from(side) / f64::from(n);
    (0..n)
        .map(|i| {
            let (a, b) = (f64::from(i) * k, f64::from(i + 1) * k);
            (a.floor() as i64..b.ceil() as i64)
                .map(|x| (x, b.min(x as f64 + 1.0) - a.max(x as f64)))
                .filter(|&(_, w)| w > 1e-9)
                .collect()
        })
        .collect()
}

/// A square picture shrunk to `n` pixels: each pixel the average of the area it covers, colors
/// weighted by their alpha (a cubic would skip pixels at the large reductions icons need).
fn shrink(img: &RgbaImage, n: u32) -> RgbaImage {
    if img.width() == n {
        return img.clone();
    }
    let spans = cover(img.width(), n);
    let mut out = RgbaImage::new(n, n, Rgba::TRANSPARENT);
    for (ty, ys) in spans.iter().enumerate() {
        for (tx, xs) in spans.iter().enumerate() {
            let (mut area, mut a, mut c) = (0.0, 0.0, [0.0f64; 3]);
            for &(y, wy) in ys {
                for &(x, wx) in xs {
                    let Some(p) = img.get(x, y) else { continue };
                    let w = wx * wy;
                    let wa = w * f64::from(p.a);
                    area += w;
                    a += wa;
                    for (sum, v) in c.iter_mut().zip([p.r, p.g, p.b]) {
                        *sum += wa * f64::from(v);
                    }
                }
            }
            let alpha = if area > 0.0 { (a / area).round() as u8 } else { 0 };
            if alpha > 0 {
                let [r, g, b] = c.map(|v| (v / a).round() as u8);
                out.set(tx as i64, ty as i64, Rgba::new(r, g, b, alpha));
            }
        }
    }
    out
}

/// A size as the icon's 32-bit bitmap: a header of twice the height, the pixels bottom row first,
/// then a 1-bit mask of the clear pixels for programs that don't read the alpha.
fn bitmap(img: &RgbaImage) -> Vec<u8> {
    let (w, h) = (img.width(), img.height());
    let mut out = Vec::new();
    let stride = (w as usize).div_ceil(32) * 4;
    let size = w * h * 4 + stride as u32 * h;
    for v in [40, w, h * 2, 1 | (32 << 16), 0, size, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    let rows = || img.pixels().chunks(w.max(1) as usize).rev();
    out.extend(rows().flatten().flat_map(|p| [p.b, p.g, p.r, p.a]));
    for row in rows() {
        let end = out.len() + stride;
        out.extend(row.chunks(8).map(|c| c.iter().enumerate().fold(0u8, |m, (i, p)| m | (u8::from(p.a < 128) << (7 - i)))));
        out.resize(end, 0);
    }
    out
}

/// The largest size as the document shows it: over the picture's area, pixels enlarged as needed.
fn preview(icon: &RgbaImage, img: &RgbaImage) -> RgbaImage {
    let (w, h) = (img.width(), img.height());
    let side = w.max(h);
    let (dx, dy) = ((side - w) / 2, (side - h) / 2);
    let at = |v: u32| i64::from((u64::from(v) * u64::from(icon.width()) / u64::from(side.max(1))) as u32);
    let mut out = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    for y in 0..h {
        for x in 0..w {
            if let Some(p) = icon.get(at(x + dx), at(y + dy)) {
                out.set(i64::from(x), i64::from(y), p);
            }
        }
    }
    out
}

pub(super) fn ico(img: &RgbaImage, s: &ExportSettings) -> Result<Exported> {
    let whole = square(img);
    let mut icons: Vec<RgbaImage> = sizes(img, s).into_iter().map(|n| shrink(&whole, n)).collect();
    // (Also when nothing else is left.)
    let full = s.ico_full() || icons.is_empty();
    if full {
        icons.push(img.clone());
    }
    let mut out = Vec::new();
    for v in [0, 1, icons.len() as u16] {
        out.extend(v.to_le_bytes());
    }
    let mut data = Vec::new();
    let start = 6 + 16 * icons.len();
    for icon in &icons {
        let (w, h) = (icon.width(), icon.height());
        let bytes = if w.max(h) >= 256 { png_rgb(icon, (72.0, false), true)? } else { bitmap(icon) };
        // 256 is written as 0, and so is anything larger.
        let side = |n: u32| u8::try_from(n).unwrap_or(0);
        out.extend([side(w), side(h), 0, 0]);
        out.extend(1u16.to_le_bytes());
        out.extend(32u16.to_le_bytes());
        out.extend((bytes.len() as u32).to_le_bytes());
        out.extend(((start + data.len()) as u32).to_le_bytes());
        data.extend(bytes);
    }
    out.extend(data);
    let shown = icons.last().filter(|_| !full).map_or_else(|| img.clone(), |icon| preview(icon, img));
    Ok(still(out, shown))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba = Rgba::new(255, 0, 0, 255);

    /// Full size, 16, 32, 48 and 256.
    fn several() -> ExportSettings {
        ExportSettings { ico_sizes: 0b1100_1101, ..ExportSettings::default() }
    }

    /// Each picture in an icon: (size, bits, the entry's bytes).
    fn entries(b: &[u8]) -> Vec<(u32, u16, Vec<u8>)> {
        let u16_at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        assert_eq!((u16_at(0), u16_at(2)), (0, 1));
        (0..usize::from(u16_at(4)))
            .map(|i| {
                let e = 6 + 16 * i;
                let (len, at) = (u32_at(e + 8), u32_at(e + 12));
                (if b[e] == 0 { 256 } else { u32::from(b[e]) }, u16_at(e + 6), b[at..at + len].to_vec())
            })
            .collect()
    }

    #[test]
    fn holds_the_chosen_sizes_that_fit() {
        let s = several();
        let sizes = |w, h, s: &ExportSettings| {
            let e = ico(&RgbaImage::new(w, h, RED), s).unwrap_or_else(|e| unreachable!("{e}"));
            assert_eq!((e.preview.width(), e.preview.height()), (w, h));
            entries(&e.bytes).iter().map(|e| e.0).collect::<Vec<_>>()
        };
        assert_eq!(sizes(256, 256, &s), [16, 32, 48, 256], "256 once");
        assert_eq!(sizes(64, 40, &s), [16, 32, 48, 64], "none larger than the picture");
        assert_eq!(sizes(10, 10, &s), [10]);
        let mut chosen = s.clone();
        chosen.set_ico_full(false);
        assert_eq!(sizes(64, 40, &chosen), [16, 32, 48]);
        assert_eq!(sizes(10, 10, &chosen), [10], "none fits: the full size");
        assert_eq!(sizes(64, 64, &ExportSettings::default()), [64], "at first the full size only");
        let none = ExportSettings { ico_sizes: 0, ..s };
        assert_eq!(sizes(60, 60, &none), [60]);
    }

    #[test]
    fn the_full_size_stays_as_it_is() {
        let mut s = ExportSettings { ico_sizes: 0, ..ExportSettings::default() };
        s.set_ico_full(true);
        for (w, h, png) in [(300, 200, true), (30, 20, false), (20, 300, true)] {
            let mut img = RgbaImage::new(w, h, RED);
            img.set(3, 1, Rgba::new(10, 20, 30, 128));
            let e = ico(&img, &s).unwrap_or_else(|e| unreachable!("{e}"));
            assert_eq!(e.preview, img);
            // More than 256 is 0 in the directory.
            assert_eq!(e.bytes[6..8], [w, h].map(|n| if n > 255 { 0 } else { n as u8 }));
            assert_eq!(entries(&e.bytes)[0].2.starts_with(b"\x89PNG"), png);
            let back = crate::icon::pictures(&e.bytes).unwrap_or_else(|e| unreachable!("{e}"));
            assert!(back == [img], "{w} x {h}");
        }
    }

    #[test]
    fn small_sizes_are_bitmaps_and_256_a_png() {
        let mut img = RgbaImage::new(256, 256, RED);
        for y in 0..256 {
            for x in 0..128 {
                img.set(x, y, Rgba::TRANSPARENT);
            }
        }
        let e = ico(&img, &several()).unwrap_or_else(|e| unreachable!("{e}"));
        let all = entries(&e.bytes);
        assert!(all[3].2.starts_with(b"\x89PNG"));
        let small = &all[0].2;
        assert_eq!(small.len(), 40 + 16 * 16 * 4 + 4 * 16);
        assert_eq!(small[8..12], 32u32.to_le_bytes(), "picture and mask");
        assert_eq!(small[40..44], [0; 4]);
        assert_eq!(small[40 + 15 * 4..40 + 16 * 4], [0, 0, 255, 255]);
        assert_eq!(small[40 + 1024..][..4], [0xFF, 0, 0, 0], "the mask: its left half clear");
    }

    #[test]
    fn shrinking_averages_and_keeps_the_color_of_soft_edges() {
        // 3 pixels of 4 clear: a quarter opaque, still pure red.
        let mut img = RgbaImage::new(4, 4, Rgba::new(0, 255, 0, 0));
        img.set(0, 0, RED);
        let out = shrink(&img, 2);
        assert_eq!(out.get(0, 0), Some(Rgba::new(255, 0, 0, 64)));
        assert_eq!(out.get(1, 1), Some(Rgba::TRANSPARENT));
        // By a fraction: 3 to 2 pixels, the middle one shared.
        let mut img = RgbaImage::new(3, 3, Rgba::new(0, 0, 0, 255));
        for y in 0..3 {
            img.set(1, y, Rgba::new(255, 255, 255, 255));
        }
        assert_eq!(shrink(&img, 2).get(0, 0), Some(Rgba::new(85, 85, 85, 255)));
    }

    #[test]
    fn a_wide_picture_sits_in_the_middle() {
        let s = square(&RgbaImage::new(4, 2, RED));
        assert_eq!((s.width(), s.height()), (4, 4));
        assert_eq!([0, 1, 2, 3].map(|y| s.get(0, y).map(|p| p.a)), [Some(0), Some(255), Some(255), Some(0)]);
    }
}
