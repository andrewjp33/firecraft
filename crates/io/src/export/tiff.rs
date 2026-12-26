//! TIFF 8, TIFF 24 and TIFF 32, laid out as Fireworks MX's (measured 2026-12-26): little-endian,
//! LZW without a predictor, strips of about 8 KB, resolution in whole pixels per inch. Unlike
//! Fireworks MX's, a TIFF 32 says what its fourth channel is (`ExtraSamples`: alpha, colors not
//! multiplied by it), which other programs need to show it, and a TIFF 8's palette spans the
//! full 16 bits (white is 65535, not 65280).

use firecraft_doc::ExportSettings;
use firecraft_raster::RgbaImage;

use super::{Exported, Matte, flatten, indexed_still, opaque_index, still};
use crate::{Error, Result};

const SHORT: u16 = 3;
const LONG: u16 = 4;
const RATIONAL: u16 = 5;

/// A tag's values as the file stores them: (tag, type, count, bytes).
type Field = (u16, u16, u32, Vec<u8>);

fn shorts(tag: u16, v: &[u16]) -> Field {
    (tag, SHORT, v.len() as u32, v.iter().flat_map(|v| v.to_le_bytes()).collect())
}

fn longs(tag: u16, v: &[u32]) -> Field {
    (tag, LONG, v.len() as u32, v.iter().flat_map(|v| v.to_le_bytes()).collect())
}

/// The file for `data`, `samples` bytes per pixel (1: indices into `palette`, 3 RGB, 4 RGBA).
fn file(img: &RgbaImage, samples: u16, palette: Option<&[[u8; 4]]>, data: &[u8], res: crate::Resolution) -> Result<Vec<u8>> {
    let too_big = |_| Error::Unsupported("the image is too large for a TIFF file".into());
    let row = (img.width() as usize * usize::from(samples)).max(1);
    let rows = (8192 / row).max(1);
    let mut out = b"II*\0\0\0\0\0".to_vec();
    let (mut offsets, mut counts) = (Vec::new(), Vec::new());
    for strip in data.chunks(row * rows) {
        let packed = weezl::encode::Encoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8)
            .encode(strip)
            .map_err(|e| Error::Png(format!("TIFF: {e}")))?;
        offsets.push(u32::try_from(out.len()).map_err(too_big)?);
        counts.push(packed.len() as u32);
        out.extend(packed);
        // (Offsets are even.)
        out.resize(out.len().next_multiple_of(2), 0);
    }
    let dpi = [u32::from(crate::jfif_dpi(res)), 1].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let mut fields = vec![
        longs(256, &[img.width()]),
        longs(257, &[img.height()]),
        shorts(258, &vec![8; usize::from(samples)]),
        shorts(259, &[5]),
        shorts(262, &[if palette.is_some() { 3 } else { 2 }]),
        longs(273, &offsets),
        shorts(277, &[samples]),
        longs(278, &[rows as u32]),
        longs(279, &counts),
        (282, RATIONAL, 1, dpi.clone()),
        (283, RATIONAL, 1, dpi),
        shorts(284, &[1]),
        shorts(296, &[2]),
    ];
    if let Some(p) = palette {
        // Every red, then every green, then every blue, for all 256 indices.
        let map: Vec<u16> = (0..3)
            .flat_map(|ch| (0..256).map(move |i| p.get(i).and_then(|c| c.get(ch)).map_or(0, |&v| u16::from(v) * 257)))
            .collect();
        fields.push(shorts(320, &map));
    }
    if samples == 4 {
        fields.push(shorts(338, &[2]));
    }
    // The directory, then the values that don't fit in it.
    let at = out.len();
    let mut free = at + 2 + fields.len() * 12 + 4;
    let mut values = Vec::new();
    out.extend((fields.len() as u16).to_le_bytes());
    for (tag, kind, count, mut bytes) in fields {
        out.extend(tag.to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(count.to_le_bytes());
        if bytes.len() <= 4 {
            bytes.resize(4, 0);
            out.extend(bytes);
        } else {
            out.extend(u32::try_from(free).map_err(too_big)?.to_le_bytes());
            free += bytes.len();
            values.extend(bytes);
        }
    }
    out.extend([0u8; 4]);
    out.extend(values);
    let at = u32::try_from(at).map_err(too_big)?.to_le_bytes();
    if let Some(slot) = out.get_mut(4..8) {
        slot.copy_from_slice(&at);
    }
    Ok(out)
}

pub(super) fn tiff24(img: &RgbaImage, matte: Matte, res: crate::Resolution) -> Result<Exported> {
    let flat = flatten(img, matte);
    let data: Vec<u8> = flat.pixels().iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    Ok(still(file(&flat, 3, None, &data, res)?, flat))
}

pub(super) fn tiff32(img: RgbaImage, res: crate::Resolution) -> Result<Exported> {
    Ok(still(file(&img, 4, None, &img.to_rgba_bytes(), res)?, img))
}

pub(super) fn tiff8(img: &RgbaImage, s: &ExportSettings, matte: Matte, res: crate::Resolution) -> Result<Exported> {
    let ix = opaque_index(img, s, matte);
    let bytes = file(img, 1, Some(&ix.palette), ix.frames.first().map_or(&[][..], |f| f), res)?;
    Ok(indexed_still(bytes, ix, img))
}
