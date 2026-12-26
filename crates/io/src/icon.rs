//! Reading ICO files (Windows icons and favicons). Fireworks opens none, so there is nothing to
//! match: each size becomes a page (see [`crate::formats`]).

use firecraft_raster::RgbaImage;

use crate::{Error, Result};

/// Most pictures looked at, and most pixels decoded in all; guards hostile files, whose entries
/// can all name the same large picture.
const MAX_ENTRIES: usize = 256;
const MAX_PIXELS: u64 = 1 << 28;

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Whether this starts as an icon does. (A Targa's third byte is 1 only when its second is.)
pub(crate) fn is_icon(b: &[u8]) -> bool {
    b.starts_with(&[0, 0, 1, 0]) && u16_at(b, 4).is_some_and(|n| n > 0) && b.len() >= 22
}

/// The pictures in an icon, the largest first. Of several of one size (icons from before Windows
/// XP have one for each number of colors) the one with the most colors.
pub(crate) fn pictures(b: &[u8]) -> Result<Vec<RgbaImage>> {
    let mut out: Vec<(u16, RgbaImage)> = Vec::new();
    let mut failed = None;
    let mut total = 0u64;
    for i in 0..usize::from(u16_at(b, 4).unwrap_or(0)).min(MAX_ENTRIES) {
        let entry = 6 + 16 * i;
        let picture = u32_at(b, entry + 8).zip(u32_at(b, entry + 12)).and_then(|(len, at)| {
            // (Cut short: what there is may still do.)
            b.get(at as usize..(at as usize).saturating_add(len as usize).min(b.len()))
        });
        let decoded = match picture {
            None => Err(Error::Decode("icon: truncated".into())),
            Some(p) if p.starts_with(b"\x89PNG") => crate::decode_png(p).map(|img| (32, img)),
            // The directory's own number of bits is often 0.
            Some(p) => crate::dib::decode_icon(p).map(|img| (u16_at(p, 14).unwrap_or(0), img)),
        };
        match decoded {
            Ok((bits, img)) => {
                total += u64::from(img.width()) * u64::from(img.height());
                match out.iter_mut().find(|o| (o.1.width(), o.1.height()) == (img.width(), img.height())) {
                    Some(same) if same.0 >= bits => {}
                    Some(same) => *same = (bits, img),
                    None => out.push((bits, img)),
                }
            }
            Err(e) => failed = failed.or(Some(e)),
        }
        if total > MAX_PIXELS {
            break;
        }
    }
    if out.is_empty() {
        return Err(failed.unwrap_or_else(|| Error::Decode("icon: no pictures".into())));
    }
    out.sort_by_key(|(_, img)| std::cmp::Reverse((u64::from(img.width()) * u64::from(img.height()), img.width())));
    Ok(out.into_iter().map(|(_, img)| img).collect())
}
