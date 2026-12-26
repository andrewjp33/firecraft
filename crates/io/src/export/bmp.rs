//! BMP 8 and BMP 24, as Fireworks MX writes them (measured 2026-12-26): a 40-byte header, no
//! compression, bottom row first, BMP 8 always 8 bits per pixel. They have no transparency.

use firecraft_doc::ExportSettings;
use firecraft_raster::RgbaImage;

use super::{Exported, Matte, flatten, indexed_still, opaque_index, still};
use crate::{Error, Result};

/// Centimeters to the inch as Fireworks' BMP plug-in has them (FirePixel's finding).
const INCH: f64 = 2.5406;

/// Pixels per meter for a resolution, from whole pixels per inch as Fireworks MX writes them
/// (72 ppi 2834, 28 1102, 254 9998, 300 11808; 118.11 px/cm, 299 whole ppi: 11769).
fn pixels_per_meter(res: crate::Resolution) -> u32 {
    (f64::from(crate::jfif_dpi(res)) / INCH * 100.0).round() as u32
}

/// The resolution of a BMP file, in whole pixels per inch as Fireworks MX opens it (5019 pixels
/// per meter: 128); 72 when the file has none.
pub(crate) fn resolution(bytes: &[u8]) -> crate::Resolution {
    let u32_at = |i: usize| Some(u32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?));
    // (Not in the oldest header, 12 bytes.)
    let ppm = u32_at(14).filter(|&size| size >= 40).and_then(|_| u32_at(38)).unwrap_or(0);
    let ppi = (f64::from(ppm) / 100.0 * INCH).round();
    // (Below 1 there is no such resolution; a negative or absurd one is read as none.)
    (if (1.0..=65535.0).contains(&ppi) { ppi } else { 72.0 }, false)
}

/// The file: `rows` top to bottom, each `width * bits / 8` bytes, and the palette (BGR0).
fn file(img: &RgbaImage, bits: u16, palette: &[[u8; 4]], rows: &[u8], res: crate::Resolution) -> Result<Vec<u8>> {
    let too_big = || Error::Unsupported("the image is too large for a BMP file".into());
    let row = img.width() as usize * usize::from(bits / 8);
    let stride = row.div_ceil(4) * 4;
    let offset = 54 + palette.len() * 4;
    let size = stride.checked_mul(img.height() as usize).ok_or_else(too_big)?;
    let total = u32::try_from(offset + size).map_err(|_| too_big())?;
    let mut out = Vec::with_capacity(offset + size);
    out.extend(b"BM");
    for v in [total, 0, offset as u32, 40, img.width(), img.height()] {
        out.extend(v.to_le_bytes());
    }
    out.extend(1u16.to_le_bytes());
    out.extend(bits.to_le_bytes());
    let ppm = pixels_per_meter(res);
    let colors = palette.len() as u32;
    for v in [0, size as u32, ppm, ppm, colors, colors] {
        out.extend(v.to_le_bytes());
    }
    out.extend(palette.iter().flatten());
    for r in rows.chunks(row.max(1)).rev() {
        let end = out.len() + stride;
        out.extend(r);
        out.resize(end, 0);
    }
    Ok(out)
}

pub(super) fn bmp24(img: &RgbaImage, matte: Matte, res: crate::Resolution) -> Result<Exported> {
    let flat = flatten(img, matte);
    let rows: Vec<u8> = flat.pixels().iter().flat_map(|p| [p.b, p.g, p.r]).collect();
    Ok(still(file(&flat, 24, &[], &rows, res)?, flat))
}

pub(super) fn bmp8(img: &RgbaImage, s: &ExportSettings, matte: Matte, res: crate::Resolution) -> Result<Exported> {
    let ix = opaque_index(img, s, matte);
    let palette: Vec<[u8; 4]> = ix.palette.iter().map(|c| [c[2], c[1], c[0], 0]).collect();
    let bytes = file(img, 8, &palette, ix.frames.first().map_or(&[][..], |f| f), res)?;
    Ok(indexed_still(bytes, ix, img))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolution_as_fireworks_mx_writes_it() {
        for (ppi, want) in [(14.0, 551), (28.0, 1102), (72.0, 2834), (76.0, 2991), (96.0, 3779), (100.0, 3936), (150.0, 5904), (200.0, 7872), (254.0, 9998), (300.0, 11808), (600.0, 23616)] {
            assert_eq!(pixels_per_meter((ppi, false)), want, "{ppi}");
        }
        assert_eq!(pixels_per_meter((118.11, true)), 11769);
    }

    #[test]
    fn resolution_as_fireworks_mx_reads_it() {
        for (ppm, want) in [(0, 72.0), (807, 21.0), (1000, 25.0), (2835, 72.0), (3000, 76.0), (3800, 97.0), (5019, 128.0), (5098, 130.0), (11811, 300.0)] {
            let mut b = vec![0u8; 54];
            b[14] = 40;
            b[38..42].copy_from_slice(&u32::to_le_bytes(ppm));
            assert_eq!(resolution(&b), (want, false), "{ppm}");
        }
    }
}
