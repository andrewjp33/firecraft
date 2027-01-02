//! An export in two parts, so that the slow ones needn't stop the app: [`Drawing`] draws the
//! pictures, which needs the document (the browser version draws a few frames between two screen
//! updates), and [`Job`] encodes them, which needs nothing else and can run anywhere: in a thread, or
//! sent to the browser version's worker (`wire.rs`), which gets them one by one as they are drawn
//! ([`Encoding`]).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use firecraft_doc::{Document, ExportFormat, ExportSettings};
use firecraft_raster::{Rgba, RgbaImage};

use super::{AvifProgress, ExportStep, Exported, Matte};
use crate::{Error, Result};

/// The document as it was when an export began, to draw its pictures.
#[derive(Clone, Debug)]
pub struct Drawing {
    doc: Document,
    /// The document frames to draw, with their delays.
    frames: Vec<(usize, u32)>,
    /// How many [`Self::draw_next`] has drawn.
    drawn: usize,
    preview: bool,
}

/// Exports expected to take less than this (in seconds) are made at once.
const QUICK: f64 = 0.25;

/// How many pictures the export has.
fn frames(doc: &Document, s: &ExportSettings) -> usize {
    if s.format == ExportFormat::AnimatedGif { doc.frames.iter().filter(|f| f.export).count() } else { 1 }
}

/// How long encoding `doc`'s export takes, roughly, in seconds.
pub fn encoding_time(doc: &Document, s: &ExportSettings) -> f64 {
    let time = on_one_thread(doc, s);
    #[cfg(not(target_arch = "wasm32"))]
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    // Seconds to begin with and per megapixel, with the preview, measured on pictures of 0.07 to 17 megapixels
    // with 1, 4, and 14 threads (2027-01-02). (More than four gain the JPEG XL encoder next to nothing.)
    #[cfg(not(target_arch = "wasm32"))]
    if let Some((start, each)) = match s.format {
        ExportFormat::JpegXl if s.lossless => Some((0.02, if threads > 1 { 0.08 } else { 0.25 })),
        ExportFormat::JpegXl => Some((0.03, if threads > 1 { 0.19 } else { 0.45 })),
        ExportFormat::Png8 => Some((0.05, 0.05)),
        ExportFormat::Png24 | ExportFormat::Png32 | ExportFormat::Ico => Some((0.05, 0.16)),
        _ => None,
    } {
        return start + each * f64::from(doc.width) * f64::from(doc.height) / 1e6;
    }
    // (Coded on up to eight threads, which took a fifth of the time.)
    #[cfg(not(target_arch = "wasm32"))]
    if streams(s, frames(doc, s)) {
        return if threads > 1 { time * 1.6 / threads.min(8) as f64 } else { time };
    }
    time
}

/// How long encoding `doc`'s export takes on one thread, roughly, in seconds.
fn on_one_thread(doc: &Document, s: &ExportSettings) -> f64 {
    let frames = frames(doc, s);
    let megapixels = f64::from(doc.width) * f64::from(doc.height) / 1e6 * frames as f64;
    // Seconds per megapixel, measured on 769_edit2.png, gym.png, and six animations (2027-01-02;
    // busy pictures take up to twice as long, plain ones half).
    let each = match s.format {
        ExportFormat::AnimatedGif if s.frame_palettes_apply() => 0.15,
        ExportFormat::AnimatedGif => 0.05,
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

/// Whether an export is better made in the background. (Going by one thread, as a large one takes time to
/// draw as well.)
pub fn slow(doc: &Document, s: &ExportSettings) -> bool {
    on_one_thread(doc, s) > QUICK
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
        Ok(Self { doc, frames, drawn: 0, preview })
    }

    /// Draw the next frame, if one is left.
    pub fn draw_next(&mut self) -> Option<RgbaImage> {
        let &(frame, _) = self.frames.get(self.drawn)?;
        self.drawn += 1;
        Some(self.doc.render(frame))
    }

    /// How many frames are drawn, and how many there are.
    pub fn drawn(&self) -> (usize, usize) {
        (self.drawn, self.frames.len())
    }

    /// The job without its pictures, for an [`Encoding`].
    pub fn plan(&self) -> Job {
        // The preview shows the current frame as the animation shows it (or, when it isn't
        // exported, the exported frame before it).
        let current = super::current_frame(&self.doc);
        Job {
            settings: self.doc.export.clone(),
            matte: super::matte(&self.doc, &self.doc.export),
            resolution: (self.doc.resolution, self.doc.resolution_cm),
            pictures: Vec::new(),
            delays: self.frames.iter().map(|f| f.1).collect(),
            exported: self.frames.iter().map(|f| f.0).collect(),
            show: self.frames.iter().filter(|&&(i, _)| i <= current).count().saturating_sub(1),
            preview: self.preview,
        }
    }

    /// Whether the frames can be encoded while the next ones are still being drawn.
    pub fn streams(&self) -> bool {
        streams(&self.doc.export, self.frames.len())
    }

    /// [`encoding_time`] of what will have been drawn.
    pub fn encoding_time(&self) -> f64 {
        encoding_time(&self.doc, &self.doc.export)
    }

    /// How long the PNG optimizer takes for it at this level, roughly, in seconds: measured on pictures of 0.06 to
    /// 9 megapixels with 1, 4, and 14 threads (2027-01-02).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn optimizing_time(&self, level: u8) -> f64 {
        let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
        let (one, four, many) = match super::png_level(level) {
            0 => return 0.0,
            1 => (0.09, 0.06, 0.06),
            2 => (0.4, 0.35, 0.34),
            3 => (0.75, 0.56, 0.56),
            4 => (1.3, 0.8, 0.75),
            5 => (1.65, 1.05, 1.0),
            6 => (4.5, 1.75, 1.15),
            7 => (130.0, 40.0, 18.0),
            _ => (15.0, 15.0, 15.0),
        };
        let each = match threads {
            1 => one,
            2..6 => four,
            _ => many,
        };
        each * f64::from(self.doc.width) * f64::from(self.doc.height) / 1e6
    }

    /// What the time depends on, apart from the size: the format, and whether it's lossless.
    pub fn kind(&self) -> (ExportFormat, bool) {
        (self.doc.export.format, self.doc.export.lossless)
    }

    /// How much of the encoding goes by before anything is heard of it.
    pub fn first_step(&self) -> ExportStep {
        let s = &self.doc.export;
        let to = match s.format {
            ExportFormat::AnimatedGif if self.frames.len() > 1 => {
                if s.frame_palettes_apply() { 1.0 / self.frames.len() as f32 } else { super::GIF_MAPPING.0 }
            }
            // (Its encoder is followed.)
            ExportFormat::Avif => 0.01,
            _ => 1.0,
        };
        ExportStep { from: 0.0, to }
    }

    /// Draw all of them, on several threads where the platform has them: an animation of effects-heavy
    /// frames (tubes.png, 103 frames: 3.5 s on one thread) is mostly drawing. `tell` is given
    /// the number of frames drawn each time and may stop it with `false`.
    pub fn finish(self, tell: &(dyn Fn(usize) -> bool + Sync)) -> Result<Job> {
        let (count, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
        let drawn = in_threads(self.frames.len(), &|k| {
            let &(frame, _) = self.frames.get(k)?;
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let picture = self.doc.render(frame);
            if !tell(count.fetch_add(1, Ordering::Relaxed) + 1) {
                stop.store(true, Ordering::Relaxed);
            }
            Some(picture)
        });
        let pictures = drawn.into_iter().map(|p| p.flatten().ok_or_else(stopped)).collect::<Result<_>>()?;
        Ok(Job { pictures, ..self.plan() })
    }
}

/// See [`Drawing::streams`].
fn streams(s: &ExportSettings, frames: usize) -> bool {
    s.format == ExportFormat::AnimatedGif && frames > 1 && s.frame_palettes_apply()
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
    /// More than one: an animated GIF.
    pub(super) pictures: Vec<RgbaImage>,
    /// How long each is shown, in hundredths of a second.
    pub(super) delays: Vec<u32>,
    /// The document frame each of them shows.
    pub(super) exported: Vec<usize>,
    /// Which one a preview shows.
    pub(super) show: usize,
    /// See [`Drawing::new`].
    pub(super) preview: bool,
}

impl Job {
    /// The file. `tell` is called with how far it is, if the format says so (an animated GIF, AVIF), and may
    /// stop it with `false`.
    pub fn encode(&self, tell: &(dyn Fn(ExportStep) -> bool + Sync)) -> Result<Exported> {
        let Some(img) = self.pictures.first() else {
            return Err(Error::Unsupported("no frame to export".into()));
        };
        if self.empty() {
            return Err(Error::Unsupported("the document is empty".into()));
        }
        let (s, m, res) = (&self.settings, self.matte, self.resolution);
        let mut e = match s.format {
            ExportFormat::Gif | ExportFormat::AnimatedGif => {
                if streams(s, self.pictures.len()) {
                    super::gif_frames::gif(&self.pictures, self, &Teller::new(tell))?
                } else {
                    super::gif(&self.pictures, self, None, &Teller::new(tell))?
                }
            }
            ExportFormat::Png8 => super::png8(img, s, m, res)?,
            ExportFormat::Png24 => {
                let flat = super::flatten(img, m);
                super::still(super::png_rgb(&flat, res, false)?, flat)
            }
            ExportFormat::Png32 => super::still(super::png_rgb(img, res, true)?, img.clone()),
            ExportFormat::Jpeg => super::jpeg(img, s, m, res, self.preview)?,
            ExportFormat::WebP => super::webp(img, s, self.preview)?,
            ExportFormat::Avif => super::avif(img, s, self.preview, tell)?,
            ExportFormat::JpegXl => super::jxl(img, s, self.preview)?,
            ExportFormat::Tiff8 => super::tiff::tiff8(img, s, m, res)?,
            ExportFormat::Tiff24 => super::tiff::tiff24(img, m, res)?,
            ExportFormat::Tiff32 => super::tiff::tiff32(img.clone(), res)?,
            ExportFormat::Bmp8 => super::bmp::bmp8(img, s, m, res)?,
            ExportFormat::Bmp24 => super::bmp::bmp24(img, m, res)?,
            ExportFormat::Ico => super::ico::ico(img, s)?,
        };
        self.complete(&mut e);
        Ok(e)
    }

    fn empty(&self) -> bool {
        self.pictures.first().is_none_or(|p| p.width() == 0 || p.height() == 0)
    }

    fn complete(&self, e: &mut Exported) {
        if !self.preview {
            (e.preview, e.animation) = (RgbaImage::new(0, 0, Rgba::TRANSPARENT), None);
        }
        if let Some(a) = e.animation.as_mut().and_then(std::sync::Arc::get_mut) {
            a.exported.clone_from(&self.exported);
        }
    }

    /// An AVIF's progress, for the spans of its encoder.
    pub fn avif_progress(&self) -> Option<AvifProgress> {
        let picture = self.pictures.first()?;
        (self.settings.format == ExportFormat::Avif).then(|| AvifProgress::new(picture))
    }
}

/// A [`Job`] whose pictures come one by one, in order.
pub struct Encoding {
    job: Job,
    /// An animated GIF with a color table per frame: they're encoded as they come.
    stream: Option<super::gif_frames::Stream>,
    /// With one for all: their colors are counted.
    counted: Option<super::Counted>,
    added: usize,
}

impl Encoding {
    /// `plan`: [`Drawing::plan`].
    pub fn new(plan: Job) -> Self {
        let stream = streams(&plan.settings, plan.delays.len()).then(super::gif_frames::Stream::new);
        let animated = plan.settings.format == ExportFormat::AnimatedGif;
        let counted = (animated && stream.is_none()).then(super::Counted::default);
        Self { job: plan, stream, counted, added: 0 }
    }

    pub fn streams(&self) -> bool {
        self.stream.is_some()
    }

    /// Take the next picture. `tell`: as for [`Job::encode`], of the whole.
    pub fn add(&mut self, picture: RgbaImage, tell: &(dyn Fn(ExportStep) -> bool + Sync)) -> Result<()> {
        self.added += 1;
        match &mut self.stream {
            Some(stream) => stream.add(picture, &self.job, &Teller::new(tell))?,
            None => {
                if let Some(counted) = &mut self.counted {
                    counted.add(&picture, &self.job);
                }
                self.job.pictures.push(picture);
            }
        }
        Ok(())
    }

    /// The job, once all its pictures are there (but those encoded already).
    pub fn complete(&self) -> Option<&Job> {
        (self.added == self.job.delays.len()).then_some(&self.job)
    }

    pub fn finish(self, tell: &(dyn Fn(ExportStep) -> bool + Sync)) -> Result<Exported> {
        let tell_gif = Teller::new(tell);
        let mut e = match (self.stream, self.counted) {
            (Some(stream), _) => stream.finish(&self.job, &tell_gif)?,
            (None, Some(counted)) if !self.job.empty() => super::gif(&self.job.pictures, &self.job, Some(counted), &tell_gif)?,
            _ => return self.job.encode(tell),
        };
        self.job.complete(&mut e);
        Ok(e)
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
            let drawing = Drawing::new(&doc, &s, false).unwrap();
            let drawn = Mutex::new(Vec::new());
            let job = drawing.clone().finish(&|n| { drawn.lock().unwrap().push(n); true }).unwrap();
            let mut drawn = drawn.into_inner().unwrap();
            drawn.sort_unstable();
            assert_eq!(drawn, (1..=50).collect::<Vec<_>>());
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
