//! How far a slow export is, for a progress bar: the PNG optimizer and the AVIF encoder. Neither
//! reports that, but `oxipng` logs every compression it has tried and what comes next, and `rav1e` marks
//! its functions as `tracing` spans (with the `profiling` crate's feature for it). The browser version's
//! worker listens to both (`apps/firecraft-web/src/bin/export_worker.rs`), the desktop in `png_process.rs` and
//! `avif/watched.rs`. `tests/export_progress.rs`
//! checks that the messages and spans are still the ones known here.

use firecraft_doc::export::PNG_LEVEL_6_5;
use firecraft_raster::RgbaImage;

/// The stretch of a file's work under way, as parts of the whole (0 to 1). `from` is done; nothing
/// more will be known before `to` is reached.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExportStep {
    pub from: f32,
    pub to: f32,
}

/// Follows one [`super::optimize_png`] by its log messages, and those of its Zopfli compressor.
pub struct PngProgress {
    /// Where trying out filters ends and the one thorough compression begins.
    filters_end: f32,
    step: ExportStep,
    /// Where the compressions still to come in this stage end (`None`: how many there will be isn't known).
    ends: Option<std::vec::IntoIter<f32>>,
    threads: usize,
    /// The picture's size, and its data's in bytes as it's compressed, if known.
    size: (u32, u32),
    data: Option<f64>,
    zopfli: Option<Zopfli>,
}

/// Compressing with Zopfli, which says how much of the data it has done.
struct Zopfli {
    /// Where it began, of the whole.
    from: f32,
    /// Bytes in all: the data once for each filter.
    all: f64,
    done: f64,
    /// Filters compressed at the same time.
    together: f64,
}

/// Whether log messages of this target are for [`PngProgress::heard`].
pub fn png_log_target(target: &str) -> bool {
    target.starts_with("oxipng") || target.starts_with("zopfli")
}

/// The data's size in a PNG of these dimensions, with the filter byte of each row.
fn data_size((width, height): (u32, u32), bits_per_pixel: u32) -> f64 {
    ((f64::from(width) * f64::from(bits_per_pixel) / 8.0).ceil() + 1.0) * f64::from(height)
}

impl PngProgress {
    /// Zopfli takes the data in pieces of so many bytes.
    const PIECE: f64 = 1e6;

    /// `threads`: how many the optimizer has. `png`: the file it gets.
    pub fn new(level: u8, threads: usize, png: &[u8]) -> Self {
        // Measured with two pictures on one thread (2027-01-01), and with four on 4 and 14, where the
        // filters are tried at the same time (2027-01-02). Levels 6 and 7 compress thoroughly with every filter instead.
        let filters_end = match (super::png_level(level), threads > 1) {
            (0 | 1, _) => 1.0,
            (2, false) => 0.28,
            (2, true) => 0.18,
            (3, false) => 0.32,
            (3, true) => 0.17,
            (4, false) => 0.6,
            (4, true) => 0.36,
            (5, false) => 0.46,
            (5, true) => 0.3,
            (PNG_LEVEL_6_5, false) => 0.07,
            (_, false) => 0.05,
            (_, true) => 0.01,
        };
        let number = |at: usize| Some(u32::from_be_bytes(*png.get(at..)?.first_chunk()?));
        let size = number(16).zip(number(20)).unwrap_or_default();
        let depth = png.get(24).copied().unwrap_or(8);
        let channels = match png.get(25) {
            Some(2) => 3,
            Some(4) => 2,
            Some(6) => 4,
            _ => 1,
        };
        let data = (size.0 > 0).then(|| data_size(size, u32::from(depth) * channels));
        // (Smaller color types are tried first, if the picture allows any.)
        let step = ExportStep { from: 0.0, to: filters_end * 0.2 };
        Self { filters_end, step, ends: None, threads, size, data, zopfli: None }
    }

    pub fn step(&self) -> ExportStep {
        self.step
    }

    /// Take in a log message; the new step if it says something about the progress.
    pub fn heard(&mut self, message: &str) -> Option<ExportStep> {
        let count = |rest: &str| rest.split(' ').next().and_then(|n| n.parse::<u16>().ok());
        let from = self.step.from;
        if let Some(zopfli) = &mut self.zopfli {
            // "compressed block size: 812 (0k) (unc: 65000)"
            let bytes = message.rsplit_once("(unc: ")?.1.trim_end_matches(')').parse::<f64>().ok()?;
            zopfli.done += bytes;
            let part = |bytes: f64| (zopfli.from + (1.0 - zopfli.from) * (bytes / zopfli.all) as f32).min(1.0);
            self.step = ExportStep { from: part(zopfli.done), to: part(zopfli.done + Self::PIECE * zopfli.together) };
            return Some(self.step);
        }
        if let Some(format) = message.strip_prefix("Transformed image to ") {
            self.data = self.data.and(bits_per_pixel(format)).map(|bits| data_size(self.size, bits));
            return None;
        }
        if message.starts_with("Eval: ") {
            // A compression tried.
            self.step = match &mut self.ends {
                Some(ends) => ExportStep { from: self.step.to, to: ends.next().unwrap_or(self.step.to) },
                None => {
                    let from = from + (self.filters_end * 0.5 - from).max(0.0) * 0.3;
                    ExportStep { from, to: (from + self.filters_end * 0.1).min(1.0) }
                }
            };
            return Some(self.step);
        }
        let (end, n) = if let Some(n) = message.strip_prefix("Evaluating ").and_then(count) {
            (self.filters_end, n)
        } else if message.starts_with("Trying filter ") {
            (1.0, 1)
        } else {
            (1.0, message.strip_prefix("Trying ").and_then(count)?)
        };
        self.stage(end, n.max(1));
        if let Some(data) = self.data.filter(|_| message.contains("zopfli")) {
            let together = f64::from(n.max(1)).min(self.threads as f64);
            let all = data * f64::from(n.max(1));
            self.step.to = from + (1.0 - from) * (Self::PIECE * together / all).min(1.0) as f32;
            self.zopfli = Some(Zopfli { from, all, done: 0.0, together });
        }
        Some(self.step)
    }

    /// `n` compressions follow, and with them the work is done up to `end`.
    fn stage(&mut self, end: f32, n: u16) {
        let from = self.step.from;
        let length = (end - from).max(0.0);
        // Level 6's filters, the last of which takes the longest: when each is done, if several are tried
        // at the same time (measured on 14 and on 4 threads).
        let parts: Vec<f32> = match (n, self.threads) {
            (6, 6..) if end == 1.0 => vec![0.34, 0.66, 0.73, 0.77, 0.8, 1.0],
            (6, 2..6) if end == 1.0 => vec![0.2, 0.42, 0.47, 0.51, 0.66, 1.0],
            _ => (1..=n).map(|k| f32::from(k) / f32::from(n)).collect(),
        };
        let mut ends = parts.into_iter().map(|part| from + length * part).collect::<Vec<_>>().into_iter();
        self.step = ExportStep { from, to: ends.next().unwrap_or(end) };
        self.ends = Some(ends);
    }
}

/// Of a format as `oxipng` writes it: "8-bit RGB + Alpha, non-interlaced".
fn bits_per_pixel(format: &str) -> Option<u32> {
    let (depth, color) = format.split_once("-bit ")?;
    let channels = if color.starts_with("RGB") { 3 } else { 1 } + u32::from(color.contains("Alpha"));
    Some(depth.parse::<u32>().ok()? * channels)
}

/// Follows one AVIF encoding by the spans of `rav1e`.
pub struct AvifProgress {
    /// 64 x 64 blocks in the picture: as its area, and counted with the cut ones at the edges.
    area: f32,
    blocks: f32,
    /// How much of the work the colors are; transparency is encoded after them.
    colors: f32,
    /// The transparency is encoded at the same time as the colors: both are counted together.
    together: bool,
    /// The pictures begun: 1 colors, 2 transparency.
    pass: u16,
    decisions: f32,
    filtered: f32,
    finished: f32,
    /// The tiles are done: the filters go over the whole picture.
    finishing: bool,
    told: f32,
}

impl AvifProgress {
    /// The spans to hand to [`Self::entered`], by name. The others are far more.
    pub const SPANS: [&str; 5] =
        ["encode_tile_group", "rdo_mode_decision", "rdo_loop_decision", "cdef_filter_tile", "cdef_filter_superblock"];

    // Measured on one thread with 11 pictures at the speed FireCraft uses (2027-01-02): these parts of the
    // work were 39-63%, 27-44%, and 3-4%, with 76-82 decisions in 64 x 64 pixels.
    const DECIDING: f32 = 0.54;
    const FILTERING: f32 = 0.42;
    const FINISHING: f32 = 0.04;
    const DECISIONS: f32 = 80.0;

    /// An encoding on several threads.
    pub fn on_threads(picture: &RgbaImage) -> Self {
        let one = Self::new(picture);
        if one.colors == 1.0 {
            return one;
        }
        Self { area: one.area * 2.0, blocks: one.blocks * 2.0, colors: 1.0, together: true, ..one }
    }

    /// An encoding on one thread.
    pub fn new(picture: &RgbaImage) -> Self {
        let (w, h) = (picture.width(), picture.height());
        let transparent = picture.pixels().iter().any(|p| p.a != 255);
        Self {
            area: (w as f32 / 64.0 * (h as f32 / 64.0)).max(0.01),
            blocks: w.div_ceil(64) as f32 * h.div_ceil(64) as f32,
            // (73-82%)
            colors: if transparent { 0.77 } else { 1.0 },
            together: false,
            pass: 0,
            decisions: 0.0,
            filtered: 0.0,
            finished: 0.0,
            finishing: false,
            told: 0.0,
        }
    }

    /// Take in a span that began; the new step about once per percent.
    pub fn entered(&mut self, span: &str) -> Option<ExportStep> {
        match span {
            "encode_tile_group" if self.together => self.pass = 1,
            "encode_tile_group" => {
                self.pass += 1;
                (self.decisions, self.filtered, self.finished, self.finishing) = (0.0, 0.0, 0.0, false);
            }
            "rdo_mode_decision" => self.decisions += 1.0,
            "rdo_loop_decision" => self.filtered += 1.0,
            "cdef_filter_tile" => self.finishing = true,
            "cdef_filter_superblock" if self.finishing => self.finished += 1.0,
            _ => return None,
        }
        let pass = Self::DECIDING * (self.decisions / (Self::DECISIONS * self.area)).min(1.0)
            + Self::FILTERING * (self.filtered / self.blocks).min(1.0)
            + Self::FINISHING * (self.finished / self.blocks).min(1.0);
        let done = if self.pass < 2 { self.colors * pass } else { self.colors + (1.0 - self.colors) * pass };
        if done < self.told + 0.01 {
            return None;
        }
        self.told = done;
        Some(ExportStep { from: done, to: (done + 0.01).min(1.0) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_raster::Rgba;

    /// Colors, then transparency, each block by block: the bar goes on evenly through both.
    #[test]
    fn avif_with_transparency_goes_through_two_pictures() {
        let mut progress = AvifProgress::new(&RgbaImage::new(640, 640, Rgba::new(1, 2, 3, 100)));
        let mut steps = Vec::new();
        for _ in 0..2 {
            steps.extend(progress.entered("encode_tile_group"));
            for _ in 0..100 {
                steps.extend((0..80).filter_map(|_| progress.entered("rdo_mode_decision")));
                steps.extend(progress.entered("rdo_loop_decision"));
            }
            steps.extend(progress.entered("cdef_filter_tile"));
            steps.extend((0..100).filter_map(|_| progress.entered("cdef_filter_superblock")));
        }
        assert!(steps.len() > 60 && steps.len() <= 100, "{}", steps.len());
        assert!(steps.is_sorted_by(|a, b| a.from < b.from) && steps.iter().all(|s| s.from <= 1.0 && s.to <= 1.0));
        assert!(steps.last().is_some_and(|s| s.from > 0.98), "{:?}", steps.last());
    }
}
