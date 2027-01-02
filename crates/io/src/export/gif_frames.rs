//! An animated GIF with a color table per frame ("Maximize colors per frame"), each made for the
//! pixels that frame draws: with Auto Crop the area that changed, with Auto Difference only the
//! pixels that changed (the rest stay transparent and keep the previous frame's). Whether a pixel
//! changed is decided on the colors themselves (frames' palette indices mean different colors).
//!
//! What a frame draws depends only on the frames beside it, as long as the viewer then shows the
//! colors that were meant. So frames can be coded on several threads ([`gif`]), or while the next ones are
//! still being drawn ([`Stream`]).

use std::borrow::Cow;

use firecraft_doc::PaletteKind;
use firecraft_raster::quantize::Entry;
use firecraft_raster::{Rgba, RgbaImage};

use super::job::in_threads;
use super::{AnimatedPreview, Clear, Exported, FrameTable, Job, Pixels, PreviewFrames, Rect, Teller};
use super::{bounding, clear_mode, index, luma, prepare, union, usage};
use crate::{Error, Result};

/// The colors of a picture, or of what the viewer shows; `None` where it is transparent.
type Colors = Vec<Option<Entry>>;

/// A picture as palette-ready colors.
fn colors(img: &RgbaImage, job: &Job) -> Colors {
    let mode = clear_mode(&job.settings, false);
    let grey = matches!(job.settings.palette, PaletteKind::Grayscale);
    let key = job.matte.key();
    prepare(img, job.matte, mode)
        .into_iter()
        .map(|p| {
            let p = if grey { luma(p) } else { p };
            let keyed = mode == Clear::Key && [p[0], p[1], p[2]] == [key.r, key.g, key.b];
            (p[3] != 0 && !keyed).then_some(p)
        })
        .collect()
}

/// As with one palette: where the next frame turns a shown pixel transparent, this frame is
/// cleared afterwards (and so covers everything it shows).
fn clears(want: &Colors, next: Option<&Colors>) -> bool {
    next.is_some_and(|next| want.iter().zip(next).any(|(x, y)| x.is_some() && y.is_none()))
}

/// A frame ready to be written.
struct Coded {
    rect: Rect,
    /// The pixels in `rect` it writes, and each one's palette entry.
    writes: Vec<bool>,
    indices: Vec<u8>,
    compressed: Vec<u8>,
    palette: Vec<Entry>,
    transparent: Option<u8>,
    /// Cleared after it was shown.
    clears: bool,
    /// Pixels that should show a color but came out transparent (a transparent entry of the color
    /// table was their nearest).
    vanished: Vec<usize>,
}

impl Coded {
    /// What the viewer shows after the frame, which should show `want`; `None`: nothing.
    fn leaves(&self, want: &Colors) -> Option<Colors> {
        (!self.clears).then(|| {
            let mut screen = want.clone();
            for &i in &self.vanished {
                if let Some(p) = screen.get_mut(i) {
                    *p = None;
                }
            }
            screen
        })
    }
}

/// Code a frame that turns `screen` (`None`: nothing shown yet, or cleared) into `want`.
fn code(img: &RgbaImage, screen: Option<&Colors>, want: &Colors, (first, clears): (bool, bool), job: &Job) -> Coded {
    let s = &job.settings;
    let (w, h) = (img.width(), img.height());
    let changed: Vec<bool> = match screen {
        Some(screen) => screen.iter().zip(want).map(|(a, b)| a != b).collect(),
        None => want.iter().map(Option::is_some).collect(),
    };
    // The first frame covers the whole image: with no global color table, decoders fill
    // what it leaves uncovered with an opaque background (ImageMagick, PIL).
    let (left, top, fw, fh) = if !s.auto_crop || first {
        (0, 0, w, h)
    } else {
        let rect = bounding(w, h, |i| changed.get(i).copied().unwrap_or(false));
        let rect = if clears {
            union(rect, bounding(w, h, |i| want.get(i).is_some_and(Option::is_some)))
        } else {
            rect
        };
        rect.unwrap_or((0, 0, 1, 1))
    };
    // The frame's pixels: those it writes (all, or only the changed ones with Auto
    // Difference), and of those the ones that need a color.
    let at = |k: usize| {
        let (x, y) = (k as u32 % fw, k as u32 / fw);
        ((top + y) * w + left + x) as usize
    };
    let mut crop = RgbaImage::new(fw, fh, Rgba::TRANSPARENT);
    let mut writes = Vec::with_capacity((fw * fh) as usize);
    let mut colored = Vec::with_capacity((fw * fh) as usize);
    for (k, p) in crop.pixels_mut().iter_mut().enumerate() {
        let i = at(k);
        let write = !(s.auto_difference && !first) || changed.get(i).copied().unwrap_or(true);
        writes.push(write);
        colored.push(write && want.get(i).is_some_and(Option::is_some));
        *p = img.pixels().get(i).copied().unwrap_or(Rgba::TRANSPARENT);
    }
    let reserve = colored.iter().any(|c| !c);
    let ix = index(&[&crop], s, job.matte, false, reserve, Pixels::Only(&colored), &Teller::silent());
    let t = ix.transparent;
    let mut indices = ix.frames.into_iter().next().unwrap_or_default();
    let mut vanished = Vec::new();
    for (k, v) in indices.iter_mut().enumerate() {
        if !writes.get(k).copied().unwrap_or(false) {
            *v = t.unwrap_or(*v);
        } else if Some(*v) == t && colored.get(k).copied().unwrap_or(false) {
            vanished.push(at(k));
        }
    }
    let mut compressed = gif::Frame { buffer: Cow::Borrowed(&indices), ..gif::Frame::default() };
    compressed.make_lzw_pre_encoded();
    let compressed = compressed.buffer.into_owned();
    Coded { rect: (left, top, fw, fh), writes, indices, compressed, palette: ix.palette, transparent: t, clears, vanished }
}

fn err(e: gif::EncodingError) -> Error {
    Error::Png(format!("GIF: {e}"))
}

/// The file, and how it looks, frame after frame.
struct Writer {
    encoder: gif::Encoder<Vec<u8>>,
    size: (u32, u32),
    /// What the viewer shows.
    drawn: Vec<Rgba>,
    pictures: Vec<RgbaImage>,
    /// Each frame's table (for the Optimize panel's color table).
    tables: Vec<FrameTable>,
}

impl Writer {
    fn new(w: u32, h: u32, job: &Job) -> Result<Self> {
        let (gw, gh) = super::gif_size(w, h)?;
        let mut encoder = gif::Encoder::new(Vec::new(), gw, gh, &[]).map_err(err)?;
        encoder.set_repeat(super::gif_repeat(&job.settings)).map_err(err)?;
        let drawn = vec![Rgba::TRANSPARENT; (w * h) as usize];
        Ok(Self { encoder, size: (w, h), drawn, pictures: Vec::new(), tables: Vec::new() })
    }

    fn write(&mut self, c: &Coded, delay: u32, job: &Job) -> Result<()> {
        let (left, top, fw, fh) = c.rect;
        let mut rgb: Vec<u8> = c.palette.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
        rgb.resize(c.palette.len().next_power_of_two().max(2) * 3, 0);
        let frame = gif::Frame {
            left: left as u16,
            top: top as u16,
            width: fw as u16,
            height: fh as u16,
            buffer: Cow::Borrowed(&c.compressed),
            palette: Some(rgb),
            transparent: c.transparent,
            delay: delay.min(65535) as u16,
            dispose: if c.clears { gif::DisposalMethod::Background } else { gif::DisposalMethod::Keep },
            interlaced: job.settings.interlaced,
            ..gif::Frame::default()
        };
        self.encoder.write_lzw_pre_encoded_frame(&frame).map_err(err)?;
        if !job.preview {
            return Ok(());
        }
        let (w, h) = self.size;
        for (k, (&v, _)) in c.indices.iter().zip(&c.writes).enumerate().filter(|(_, (_, write))| **write) {
            let (x, y) = (k as u32 % fw, k as u32 / fw);
            if let Some(p) = self.drawn.get_mut(((top + y) * w + left + x) as usize) {
                *p = if Some(v) == c.transparent {
                    Rgba::TRANSPARENT
                } else {
                    let c = c.palette.get(usize::from(v)).copied().unwrap_or([0, 0, 0, 255]);
                    Rgba::new(c[0], c[1], c[2], 255)
                };
            }
        }
        let empty = || RgbaImage::new(w, h, Rgba::TRANSPARENT);
        self.pictures.push(RgbaImage::from_pixels(w, h, self.drawn.clone()).unwrap_or_else(empty));
        self.tables.push(FrameTable {
            palette: c.palette.clone(),
            transparent: c.transparent.map(usize::from),
            usage: usage(std::slice::from_ref(&c.indices), c.palette.len()),
        });
        if c.clears {
            self.drawn.fill(Rgba::TRANSPARENT);
        }
        Ok(())
    }

    fn finish(self, job: &Job) -> Result<Exported> {
        let shown = self.pictures.get(job.show).or(self.pictures.first()).cloned();
        let table = self.tables.get(job.show).cloned().unwrap_or_default();
        Ok(Exported {
            bytes: self.encoder.into_inner().map_err(err)?,
            preview: shown.unwrap_or_else(|| RgbaImage::new(self.size.0, self.size.1, Rgba::TRANSPARENT)),
            palette: table.palette,
            transparent: table.transparent,
            usage: table.usage,
            animation: job.preview.then(|| {
                std::sync::Arc::new(AnimatedPreview {
                    frames: PreviewFrames::Pictures(self.pictures),
                    size: self.size,
                    exported: Vec::new(),
                    tables: self.tables,
                })
            }),
        })
    }
}

/// The whole animation at once: the frames are coded on several threads where the platform has them.
pub(super) fn gif(pictures: &[RgbaImage], job: &Job, tell: &Teller<'_>) -> Result<Exported> {
    let (w, h) = pictures.first().map_or((0, 0), |p| (p.width(), p.height()));
    let mut writer = Writer::new(w, h, job)?;
    let want: Vec<Colors> =
        in_threads(pictures.len(), &|k| pictures.get(k).map(|p| colors(p, job))).into_iter().map(|c| c.flatten().unwrap_or_default()).collect();
    let clears: Vec<bool> = want.iter().enumerate().map(|(j, c)| clears(c, want.get(j + 1))).collect();
    let cleared = |j: usize| clears.get(j).copied().unwrap_or(false);
    let done = std::sync::atomic::AtomicUsize::new(0);
    let coded = in_threads(pictures.len(), &|j| {
        let (Some(img), Some(now), false) = (pictures.get(j), want.get(j), tell.stopped()) else { return None };
        let before = j.checked_sub(1).filter(|&b| !cleared(b)).and_then(|b| want.get(b));
        let coded = code(img, before, now, (j == 0, cleared(j)), job);
        tell.reached((0.0, 1.0), done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1, pictures.len());
        Some(coded)
    });
    tell.check()?;
    // What the viewer really shows, where that isn't what the frame should have shown.
    let mut odd: Option<Colors> = None;
    for (j, (((img, now), coded), &delay)) in pictures.iter().zip(&want).zip(coded).zip(&job.delays).enumerate() {
        let coded = match (odd.take(), coded.flatten()) {
            (None, Some(coded)) => coded,
            (Some(screen), _) => code(img, Some(&screen), now, (false, cleared(j)), job),
            (None, None) => return Err(Error::Unsupported("a frame couldn't be encoded".into())),
        };
        if !coded.vanished.is_empty() {
            odd = coded.leaves(now);
        }
        writer.write(&coded, delay, job)?;
    }
    writer.finish(job)
}

/// The animation from one picture after another.
pub(super) struct Stream {
    writer: Option<Writer>,
    /// What the viewer shows.
    screen: Option<Colors>,
    /// The last picture: how it's coded depends on the next.
    last: Option<(RgbaImage, Colors)>,
    done: usize,
}

impl Stream {
    pub fn new() -> Self {
        Self { writer: None, screen: None, last: None, done: 0 }
    }

    pub fn add(&mut self, img: RgbaImage, job: &Job, tell: &Teller<'_>) -> Result<()> {
        if self.writer.is_none() {
            self.writer = Some(Writer::new(img.width(), img.height(), job)?);
        }
        let want = colors(&img, job);
        if let Some((img, now)) = self.last.take() {
            self.code(&img, &now, Some(&want), job, tell)?;
        }
        self.last = Some((img, want));
        Ok(())
    }

    fn code(&mut self, img: &RgbaImage, now: &Colors, next: Option<&Colors>, job: &Job, tell: &Teller<'_>) -> Result<()> {
        let coded = code(img, self.screen.as_ref(), now, (self.done == 0, clears(now, next)), job);
        let delay = job.delays.get(self.done).copied().unwrap_or(0);
        if let Some(writer) = &mut self.writer {
            writer.write(&coded, delay, job)?;
        }
        self.screen = coded.leaves(now);
        self.done += 1;
        tell.reached((0.0, 1.0), self.done, job.delays.len());
        tell.check()
    }

    pub fn finish(mut self, job: &Job, tell: &Teller<'_>) -> Result<Exported> {
        if let Some((img, now)) = self.last.take() {
            self.code(&img, &now, None, job, tell)?;
        }
        self.writer.ok_or_else(|| Error::Unsupported("no frame to export".into()))?.finish(job)
    }
}
