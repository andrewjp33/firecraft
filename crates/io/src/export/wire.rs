//! [`Job`] and [`Exported`] as bytes, to hand them to the browser version's worker and back. Both sides
//! are of the same build, so there's no version, and nothing is ever stored like this.

use std::io::{Error, Read, Result, Write};

use firecraft_doc::export::{PaletteEntry, PaletteSort};
use firecraft_doc::{ExportFormat, ExportSettings, PaletteKind, Transparency};
use firecraft_raster::quantize::Entry;
use firecraft_raster::{Rgba, RgbaImage};

use super::{AnimatedPreview, Exported, FrameTable, Job, Matte, PreviewFrames};

/// Something that goes over the wire.
trait Wire: Sized {
    fn put(&self, w: &mut dyn Write) -> Result<()>;
    fn get(r: &mut dyn Read) -> Result<Self>;
}

fn bytes<const N: usize>(r: &mut dyn Read) -> Result<[u8; N]> {
    let mut b = [0; N];
    r.read_exact(&mut b)?;
    Ok(b)
}

macro_rules! numbers {
    ($($t:ty),*) => {$(
        impl Wire for $t {
            fn put(&self, w: &mut dyn Write) -> Result<()> {
                w.write_all(&self.to_le_bytes())
            }
            fn get(r: &mut dyn Read) -> Result<Self> {
                bytes(r).map(Self::from_le_bytes)
            }
        }
    )*};
}
numbers!(u8, u16, u32, f64);

impl Wire for usize {
    fn put(&self, w: &mut dyn Write) -> Result<()> {
        u32::try_from(*self).map_err(Error::other)?.put(w)
    }
    fn get(r: &mut dyn Read) -> Result<Self> {
        Ok(u32::get(r)? as Self)
    }
}

impl Wire for bool {
    fn put(&self, w: &mut dyn Write) -> Result<()> {
        u8::from(*self).put(w)
    }
    fn get(r: &mut dyn Read) -> Result<Self> {
        Ok(u8::get(r)? != 0)
    }
}

impl<T: Wire> Wire for Option<T> {
    fn put(&self, w: &mut dyn Write) -> Result<()> {
        self.is_some().put(w)?;
        self.as_ref().map_or(Ok(()), |v| v.put(w))
    }
    fn get(r: &mut dyn Read) -> Result<Self> {
        if bool::get(r)? { T::get(r).map(Some) } else { Ok(None) }
    }
}

impl<A: Wire, B: Wire> Wire for (A, B) {
    fn put(&self, w: &mut dyn Write) -> Result<()> {
        self.0.put(w)?;
        self.1.put(w)
    }
    fn get(r: &mut dyn Read) -> Result<Self> {
        Ok((A::get(r)?, B::get(r)?))
    }
}

impl<T: Wire> Wire for Vec<T> {
    fn put(&self, w: &mut dyn Write) -> Result<()> {
        self.len().put(w)?;
        self.iter().try_for_each(|v| v.put(w))
    }
    fn get(r: &mut dyn Read) -> Result<Self> {
        (0..usize::get(r)?).map(|_| T::get(r)).collect()
    }
}

/// Long runs of bytes, all at once.
struct Blob(Vec<u8>);

fn put_blob(b: &[u8], w: &mut dyn Write) -> Result<()> {
    b.len().put(w)?;
    w.write_all(b)
}

impl Wire for Blob {
    fn put(&self, w: &mut dyn Write) -> Result<()> {
        put_blob(&self.0, w)
    }
    fn get(r: &mut dyn Read) -> Result<Self> {
        let mut b = vec![0; usize::get(r)?];
        r.read_exact(&mut b)?;
        Ok(Self(b))
    }
}

impl Wire for Entry {
    fn put(&self, w: &mut dyn Write) -> Result<()> {
        w.write_all(self)
    }
    fn get(r: &mut dyn Read) -> Result<Self> {
        bytes(r)
    }
}

impl Wire for Rgba {
    fn put(&self, w: &mut dyn Write) -> Result<()> {
        [self.r, self.g, self.b, self.a].put(w)
    }
    fn get(r: &mut dyn Read) -> Result<Self> {
        let [r, g, b, a] = Entry::get(r)?;
        Ok(Self::new(r, g, b, a))
    }
}

/// Pixels copied at a time.
const PIECE: usize = 16384;

impl Wire for RgbaImage {
    fn put(&self, w: &mut dyn Write) -> Result<()> {
        (self.width(), self.height()).put(w)?;
        let mut buf = Vec::with_capacity(PIECE * 4);
        for piece in self.pixels().chunks(PIECE) {
            buf.clear();
            buf.extend(piece.iter().flat_map(|p| [p.r, p.g, p.b, p.a]));
            w.write_all(&buf)?;
        }
        Ok(())
    }
    fn get(r: &mut dyn Read) -> Result<Self> {
        let (width, height) = <(u32, u32)>::get(r)?;
        let count = width as usize * height as usize;
        let mut pixels = Vec::with_capacity(count);
        let mut buf = vec![0; PIECE.min(count) * 4];
        while pixels.len() < count {
            let n = PIECE.min(count - pixels.len()) * 4;
            let piece = buf.get_mut(..n).unwrap_or_default();
            r.read_exact(piece)?;
            pixels.extend(piece.as_chunks::<4>().0.iter().map(|&[r, g, b, a]| Rgba::new(r, g, b, a)));
        }
        Self::from_pixels(width, height, pixels).ok_or_else(|| Error::other("a picture is incomplete"))
    }
}

/// A choice as its place in the list of all.
macro_rules! choices {
    ($($t:ty: $all:expr;)*) => {$(
        impl Wire for $t {
            fn put(&self, w: &mut dyn Write) -> Result<()> {
                $all.iter().position(|c| c == self).ok_or_else(|| Error::other("an unknown choice"))?.put(w)
            }
            fn get(r: &mut dyn Read) -> Result<Self> {
                $all.get(usize::get(r)?).copied().ok_or_else(|| Error::other("an unknown choice"))
            }
        }
    )*};
}
const CUSTOM: [PaletteKind; 1] = [PaletteKind::Custom];
choices! {
    ExportFormat: ExportFormat::ALL;
    PaletteKind: [PaletteKind::ALL.as_slice(), CUSTOM.as_slice()].concat();
    Transparency: Transparency::ALL;
    PaletteSort: PaletteSort::ALL;
}

/// A struct as its fields in turn. Each must be listed (a new one doesn't compile until it is); those
/// after `skip` aren't sent and are made anew.
macro_rules! fields {
    ($t:ident { $($f:ident),* $(; skip $($s:ident),*)? }) => {
        impl Wire for $t {
            fn put(&self, w: &mut dyn Write) -> Result<()> {
                let Self { $($f,)* $($($s: _,)*)? } = self;
                $($f.put(w)?;)*
                Ok(())
            }
            fn get(r: &mut dyn Read) -> Result<Self> {
                Ok(Self { $($f: Wire::get(r)?,)* $($($s: Default::default(),)*)? })
            }
        }
    };
}
fields!(PaletteEntry { color, original, locked, transparent });
fields!(ExportSettings {
    format, palette, colors, websnap_tolerance, dither, transparency, smooth_alpha, matte, interlaced, png_optimize,
    loops, auto_crop, auto_difference, frame_palettes, jpeg_quality, jpeg_smoothing, progressive, jpeg_full_color,
    quality, alpha_quality, lossless, ico_sizes, remove_unused, table, sort; skip raw
});
fields!(Matte { blend, background });
fields!(Job { settings, matte, resolution, pictures, delays, exported, show, preview });
fields!(FrameTable { palette, transparent, usage });
fields!(AnimatedPreview { frames, size, exported, tables });

impl Wire for PreviewFrames {
    fn put(&self, w: &mut dyn Write) -> Result<()> {
        match self {
            Self::Indexed { indices, palette } => {
                (true, indices.len()).put(w)?;
                indices.iter().try_for_each(|f| put_blob(f, w))?;
                palette.put(w)
            }
            Self::Pictures(p) => {
                false.put(w)?;
                p.put(w)
            }
        }
    }
    fn get(r: &mut dyn Read) -> Result<Self> {
        if bool::get(r)? {
            let indices = Vec::<Blob>::get(r)?.into_iter().map(|b| b.0).collect();
            Ok(Self::Indexed { indices, palette: Wire::get(r)? })
        } else {
            Wire::get(r).map(Self::Pictures)
        }
    }
}

impl Wire for Exported {
    fn put(&self, w: &mut dyn Write) -> Result<()> {
        let Self { bytes, preview, palette, transparent, usage, animation } = self;
        put_blob(bytes, w)?;
        preview.put(w)?;
        palette.put(w)?;
        transparent.put(w)?;
        usage.put(w)?;
        animation.is_some().put(w)?;
        animation.as_ref().map_or(Ok(()), |a| a.put(w))
    }
    fn get(r: &mut dyn Read) -> Result<Self> {
        Ok(Self {
            bytes: Blob::get(r)?.0,
            preview: Wire::get(r)?,
            palette: Wire::get(r)?,
            transparent: Wire::get(r)?,
            usage: Wire::get(r)?,
            animation: Option::<AnimatedPreview>::get(r)?.map(std::sync::Arc::new),
        })
    }
}

/// Counts what is written.
struct Count(usize);

impl Write for Count {
    fn write(&mut self, b: &[u8]) -> Result<usize> {
        self.0 += b.len();
        Ok(b.len())
    }
    fn flush(&mut self) -> Result<()> {
        Ok(())
    }
}

macro_rules! sent {
    ($($t:ty),*) => {$(
        impl $t {
            /// How many bytes [`Self::write`] writes.
            pub fn written_len(&self) -> Result<usize> {
                let mut count = Count(0);
                self.put(&mut count)?;
                Ok(count.0)
            }
            /// Write it for the worker's side to [`Self::read`].
            pub fn write(&self, w: &mut dyn Write) -> Result<()> {
                self.put(w)
            }
            pub fn read(r: &mut dyn Read) -> Result<Self> {
                Self::get(r)
            }
        }
    )*};
}
sent!(Job, Exported);

/// How many bytes [`write_picture`] writes.
pub fn picture_len(p: &RgbaImage) -> usize {
    8 + p.pixels().len() * 4
}

/// Write a picture for the worker's side to [`read_picture`].
pub fn write_picture(p: &RgbaImage, w: &mut dyn Write) -> Result<()> {
    p.put(w)
}

pub fn read_picture(r: &mut dyn Read) -> Result<RgbaImage> {
    Wire::get(r)
}

#[cfg(test)]
mod tests {
    use super::super::{Drawing, Encoding, export};
    use super::*;
    use firecraft_doc::{Document, Frame};

    fn document() -> Document {
        let mut doc = Document::new(40, 30, 72.0, Some(Rgba::new(10, 200, 30, 255)));
        doc.frames = (0..3u8).map(|i| Frame { delay: 5 + u32::from(i), ..Frame::default() }).collect();
        doc
    }

    /// Every format gives the same file and preview after the trip to the worker and back.
    #[test]
    fn exports_survive_the_trip() {
        let mut doc = document();
        let entry = PaletteEntry { original: Some(Rgba::new(10, 200, 30, 255)), locked: true, ..PaletteEntry::new(Rgba::new(9, 9, 9, 255)) };
        for format in ExportFormat::ALL {
            for palette in [PaletteKind::Adaptive, PaletteKind::Custom] {
                let s = ExportSettings { format, palette, frame_palettes: palette == PaletteKind::Adaptive, table: vec![entry], ..doc.export.clone() };
                doc.export = s;
                // As the browser version does it: the plan, then one picture after another.
                let mut drawing = Drawing::new(&doc, &doc.export, true).unwrap();
                let plan = drawing.plan();
                let mut sent = Vec::new();
                plan.write(&mut sent).unwrap();
                assert_eq!(sent.len(), plan.written_len().unwrap());
                let arrived = Job::read(&mut sent.as_slice()).unwrap();
                assert!(arrived == plan, "{format:?}");
                let mut encoding = Encoding::new(arrived);
                while let Some(picture) = drawing.draw_next() {
                    assert!(encoding.complete().is_none());
                    let mut sent = Vec::new();
                    write_picture(&picture, &mut sent).unwrap();
                    assert_eq!(sent.len(), picture_len(&picture));
                    encoding.add(read_picture(&mut sent.as_slice()).unwrap(), &|_| true).unwrap();
                }
                assert!(encoding.complete().is_some());
                let made = encoding.finish(&|_| true).unwrap();
                let mut back = Vec::new();
                made.write(&mut back).unwrap();
                let (made, direct) = (Exported::read(&mut back.as_slice()).unwrap(), export(&doc, &doc.export).unwrap());
                assert!(made.bytes == direct.bytes && made.preview == direct.preview, "{format:?}");
                assert_eq!((&made.palette, made.transparent, &made.usage), (&direct.palette, direct.transparent, &direct.usage));
                assert_eq!(made.animation.is_some(), format == ExportFormat::AnimatedGif);
                if let (Some(a), Some(b)) = (made.animation, direct.animation) {
                    assert!((0..3).all(|f| a.frame(f) == b.frame(f) && a.table(f).map(|t| &t.palette) == b.table(f).map(|t| &t.palette)));
                }
            }
        }
        assert!(Job::read(&mut [1u8, 2, 3].as_slice()).is_err());
    }
}
