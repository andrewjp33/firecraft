//! An export in two parts, so that the slow ones needn't stop the app: [`Drawing`] draws the
//! pictures, which needs the document (the browser version draws a few frames between two screen
//! updates), and [`Job`] encodes them, which needs nothing else and can run anywhere: in a thread, or
//! sent to the browser version's worker (`wire.rs`).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use firecraft_doc::{Document, ExportFormat, ExportSettings};
use firecraft_raster::{Rgba, RgbaImage};

use super::{AvifProgress, ExportStep, Exported, Matte};
use crate::{Error, Result};

/// The document as it was when an export began, and its pictures drawn so far.
#[derive(Clone, Debug)]
pub struct Drawing {
    doc: Document,
    /// The document frames to draw, with their delays.
    frames: Vec<(usize, u32)>,
    pictures: Vec<RgbaImage>,
    preview: bool,
}

/// Exports expected to take less than this (in seconds) are made at once.
const QUICK: f64 = 0.25;

/// How long encoding `doc`'s export takes on one thread, roughly, in seconds.
pub fn encoding_time(doc: &Document, s: &ExportSettings) -> f64 {
    let frames = if s.format == ExportFormat::AnimatedGif { doc.frames.iter().filter(|f| f.export).count() } else { 1 };
    let megapixels = f64::from(doc.width) * f64::from(doc.height) / 1e6 * frames as f64;
    // Seconds per megapixel, measured on 769_edit2.png, gym.png, and six animations (2027-01-02;
    // busy pictures take up to twice as long, plain ones half).
    let each = match s.format {
        ExportFormat::AnimatedGif if s.frame_palettes_apply() => 0.15,
        ExportFormat::AnimatedGif => 0.07,
        ExportFormat::Gif | ExportFormat::Tiff8 | ExportFormat::Bmp8 => 0.12,
        ExportFormat::Png8 => 0.2,
        ExportFormat::Png24 | ExportFormat::Png32 | ExportFormat::Ico => 0.35,
        ExportFormat::WebP if s.lossless => 0.45,
        ExportFormat::WebP => 0.1,
        ExportFormat::JpegXl if s.lossless => 0.25,
        ExportFormat::JpegXl | ExportFormat::Avif => 0.7,
        ExportFormat::Jpeg | ExportFormat::Tiff24 | ExportFormat::Tiff32 | ExportFormat::Bmp24 => 0.05,
    };
    let browser = match s.format {
        _ if !cfg!(target_arch = "wasm32") => 1.0,
        // (Its encoder has no assembly code there.)
        ExportFormat::Avif => 10.0,
        _ => 2.5,
    };
    megapixels * each * browser
}

/// Whether an export is better made in the background.
pub fn slow(doc: &Document, s: &ExportSettings) -> bool {
    encoding_time(doc, s) > QUICK
}

impl Drawing {
    /// `preview`: also work out how the file looks ([`Exported::preview`]).
    pub fn new(doc: &Document, s: &ExportSettings, preview: bool) -> Result<Self> {
        let frames: Vec<(usize, u32)> = if s.format == ExportFormat::AnimatedGif {
            doc.frames.iter().enumerate().filter(|(_, f)| f.export).map(|(i, f)| (i, f.delay)).collect()
        } else {
            vec![(super::current_frame(doc), 0)]
        };
        if frames.is_empty() {
            return Err(Error::Unsupported("no frame is set to export".into()));
        }
        let mut doc = doc.clone();
        doc.export = ExportSettings { raw: None, ..s.clone() };
        Ok(Self { doc, frames, pictures: Vec::new(), preview })
    }

    /// Draw the next frame, if one is left.
    pub fn draw_next(&mut self) {
        if let Some(&(frame, _)) = self.frames.get(self.pictures.len()) {
            self.pictures.push(self.doc.render(frame));
        }
    }

    /// How many frames are drawn, and how many there are.
    pub fn drawn(&self) -> (usize, usize) {
        (self.pictures.len(), self.frames.len())
    }

    /// [`encoding_time`] of what will have been drawn.
    pub fn encoding_time(&self) -> f64 {
        encoding_time(&self.doc, &self.doc.export)
    }

    /// How much of the encoding goes by before anything is heard of it.
    pub fn first_step(&self) -> ExportStep {
        let s = &self.doc.export;
        let to = match s.format {
            ExportFormat::AnimatedGif if self.frames.len() > 1 => {
                if s.frame_palettes_apply() { 1.0 / self.frames.len() as f32 } else { super::GIF_MAPPING.0 }
            }
            // (The browser version's worker follows its encoder.)
            ExportFormat::Avif if cfg!(target_arch = "wasm32") => 0.01,
            _ => 1.0,
        };
        ExportStep { from: 0.0, to }
    }

    /// Draw what's left, on several threads where the platform has them: an animation of effects-heavy
    /// frames (tubes.png, 103 frames: 3.5 s on one thread) is mostly drawing. `tell` is given
    /// the number of frames drawn each time and may stop it with `false`.
    pub fn finish(mut self, tell: &(dyn Fn(usize) -> bool + Sync)) -> Result<Job> {
        let first = self.pictures.len();
        let left = self.frames.get(first..).unwrap_or_default();
        let (count, stop) = (AtomicUsize::new(first), AtomicBool::new(false));
        let drawn = in_threads(left.len(), &|k| {
            let &(frame, _) = left.get(k)?;
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let picture = self.doc.render(frame);
            if !tell(count.fetch_add(1, Ordering::Relaxed) + 1) {
                stop.store(true, Ordering::Relaxed);
            }
            Some(picture)
        });
        for picture in drawn {
            self.pictures.push(picture.flatten().ok_or_else(stopped)?);
        }
        if self.pictures.iter().any(|p| p.width() == 0 || p.height() == 0) {
            return Err(Error::Unsupported("the document is empty".into()));
        }
        // The preview shows the current frame as the animation shows it (or, when it isn't
        // exported, the exported frame before it).
        let current = super::current_frame(&self.doc);
        let show = self.frames.iter().filter(|&&(i, _)| i <= current).count().saturating_sub(1);
        Ok(Job {
            matte: super::matte(&self.doc, &self.doc.export),
            resolution: (self.doc.resolution, self.doc.resolution_cm),
            settings: self.doc.export,
            exported: self.frames.iter().map(|&(i, _)| i).collect(),
            frames: self.pictures.into_iter().zip(self.frames).map(|(p, (_, delay))| (p, delay)).collect(),
            show,
            preview: self.preview,
        })
    }
}

fn stopped() -> Error {
    Error::Unsupported("stopped".into())
}

/// `make(0)` to `make(n - 1)`, on several threads where the platform has them. `None`: a thread failed.
pub(super) fn in_threads<T: Send>(n: usize, make: &(dyn Fn(usize) -> T + Sync)) -> Vec<Option<T>> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get).min(8);
        if threads > 1 && n > 1 {
            // Interleaved, so each thread gets early and late frames alike.
            let mut out: Vec<Option<T>> = (0..n).map(|_| None).collect();
            std::thread::scope(|scope| {
                let jobs: Vec<_> = (0..threads)
                    .map(|t| scope.spawn(move || (t..n).step_by(threads).map(|k| (k, make(k))).collect::<Vec<_>>()))
                    .collect();
                for (k, made) in jobs.into_iter().filter_map(|job| job.join().ok()).flatten() {
                    if let Some(slot) = out.get_mut(k) {
                        *slot = Some(made);
                    }
                }
            });
            return out;
        }
    }
    (0..n).map(|k| Some(make(k))).collect()
}

/// Pictures to encode, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub(super) settings: ExportSettings,
    pub(super) matte: Matte,
    pub(super) resolution: crate::Resolution,
    /// The pictures with their delays. More than one: an animated GIF.
    pub(super) frames: Vec<(RgbaImage, u32)>,
    /// The document frame each of them shows.
    pub(super) exported: Vec<usize>,
    /// Which one a preview shows.
    pub(super) show: usize,
    /// See [`Drawing::new`].
    pub(super) preview: bool,
}

impl Job {
    /// The file. `tell` is called with how far it is, if the format says so (an animated GIF), and may
    /// stop it with `false`.
    pub fn encode(&self, tell: &(dyn Fn(ExportStep) -> bool + Sync)) -> Result<Exported> {
        let Some((img, _)) = self.frames.first() else {
            return Err(Error::Unsupported("no frame to export".into()));
        };
        let (s, m, res) = (&self.settings, self.matte, self.resolution);
        let mut e = match s.format {
            ExportFormat::Gif | ExportFormat::AnimatedGif => {
                let mut e = super::gif(&self.frames, s, m, self.show, &Teller::new(tell))?;
                if let Some(a) = e.animation.as_mut().and_then(std::sync::Arc::get_mut) {
                    a.exported.clone_from(&self.exported);
                }
                e
            }
            ExportFormat::Png8 => super::png8(img, s, m, res)?,
            ExportFormat::Png24 => {
                let flat = super::flatten(img, m);
                super::still(super::png_rgb(&flat, res, false)?, flat)
            }
            ExportFormat::Png32 => super::still(super::png_rgb(img, res, true)?, img.clone()),
            ExportFormat::Jpeg => super::jpeg(img, s, m, res, self.preview)?,
            ExportFormat::WebP => super::webp(img, s, self.preview)?,
            ExportFormat::Avif => super::avif(img, s, self.preview)?,
            ExportFormat::JpegXl => super::jxl(img, s, self.preview)?,
            ExportFormat::Tiff8 => super::tiff::tiff8(img, s, m, res)?,
            ExportFormat::Tiff24 => super::tiff::tiff24(img, m, res)?,
            ExportFormat::Tiff32 => super::tiff::tiff32(img.clone(), res)?,
            ExportFormat::Bmp8 => super::bmp::bmp8(img, s, m, res)?,
            ExportFormat::Bmp24 => super::bmp::bmp24(img, m, res)?,
            ExportFormat::Ico => super::ico::ico(img, s)?,
        };
        if !self.preview {
            (e.preview, e.animation) = (RgbaImage::new(0, 0, Rgba::TRANSPARENT), None);
        }
        Ok(e)
    }

    /// An AVIF's progress, for the spans of its encoder.
    pub fn avif_progress(&self) -> Option<AvifProgress> {
        let (picture, _) = self.frames.first()?;
        (self.settings.format == ExportFormat::Avif).then(|| AvifProgress::new(picture))
    }
}

/// Passes on how far an encoder is, about once per percent, and whether to stop.
pub(super) struct Teller<'a> {
    tell: &'a (dyn Fn(ExportStep) -> bool + Sync),
    /// Percent told.
    told: AtomicU32,
    stop: AtomicBool,
}

impl<'a> Teller<'a> {
    pub fn new(tell: &'a (dyn Fn(ExportStep) -> bool + Sync)) -> Self {
        Self { tell, told: AtomicU32::new(0), stop: AtomicBool::new(false) }
    }

    /// For what isn't worth reporting.
    pub fn silent() -> Self {
        Self::new(&|_| true)
    }

    /// `done` of `count` pieces of the work between `from` and `to` (of the whole, 0 to 1) are done.
    pub fn reached(&self, (from, to): (f32, f32), done: usize, count: usize) {
        let each = (to - from) / count.max(1) as f32;
        let part = (from + each * done as f32).min(1.0);
        let percent = (part * 100.0) as u32;
        if self.told.fetch_max(percent, Ordering::Relaxed) < percent
            && !(self.tell)(ExportStep { from: part, to: (part + each.max(0.01)).min(1.0) })
        {
            self.stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    pub fn check(&self) -> Result<()> {
        if self.stopped() { Err(stopped()) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_doc::Frame;
    use std::sync::Mutex;

    #[test]
    fn an_animation_tells_how_far_it_is_and_can_be_stopped() {
        let mut doc = Document::new(60, 40, 72.0, None);
        doc.frames = (0..50).map(|_| Frame::default()).collect();
        for frame_palettes in [false, true] {
            let s = ExportSettings { format: ExportFormat::AnimatedGif, frame_palettes, ..ExportSettings::default() };
            let mut drawing = Drawing::new(&doc, &s, false).unwrap();
            // A few frames one by one, as the browser version draws them, then the rest.
            drawing.draw_next();
            drawing.draw_next();
            assert_eq!(drawing.drawn(), (2, 50));
            let drawn = Mutex::new(Vec::new());
            let job = drawing.clone().finish(&|n| { drawn.lock().unwrap().push(n); true }).unwrap();
            let mut drawn = drawn.into_inner().unwrap();
            drawn.sort_unstable();
            assert_eq!(drawn, (3..=50).collect::<Vec<_>>());
            let steps = Mutex::new(Vec::new());
            let e = job.encode(&|step| { steps.lock().unwrap().push(step); true }).unwrap();
            assert!(e.animation.is_none() && e.bytes == super::super::export(&doc, &s).unwrap().bytes);
            let steps = steps.into_inner().unwrap();
            assert!(steps.len() >= 40 && steps.len() <= 100 && steps.iter().all(|s| s.from < s.to || s.to >= 1.0), "{steps:?}");
            assert!(steps.iter().any(|s| s.from > 0.98));
            assert!(job.encode(&|step| step.from < 0.8).is_err());
            assert!(drawing.finish(&|n| n < 10).is_err());
        }
    }

    #[test]
    fn only_long_exports_go_to_the_background() {
        let doc = |side| Document::new(side, side, 72.0, None);
        let s = |format| ExportSettings { format, ..ExportSettings::default() };
        assert!(!slow(&doc(400), &s(ExportFormat::Jpeg)) && !slow(&doc(400), &s(ExportFormat::Png8)));
        assert!(slow(&doc(1000), &s(ExportFormat::Avif)) && slow(&doc(1000), &s(ExportFormat::JpegXl)));
    }
}
