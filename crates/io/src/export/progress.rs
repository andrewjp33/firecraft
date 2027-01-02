//! How far a slow export is, for a progress bar: the PNG optimizer and the AVIF encoder. Neither
//! reports that, but `oxipng` logs every compression it has tried and what comes next, and `rav1e` marks
//! its functions as `tracing` spans (with the `profiling` crate's feature for it). The browser version's
//! worker listens to both (`apps/firecraft-web/src/bin/export_worker.rs`). `tests/export_progress.rs`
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

/// Follows one [`super::optimize_png`] by its log messages.
pub struct PngProgress {
    /// Where trying out filters ends and the one thorough compression begins.
    filters_end: f32,
    step: ExportStep,
    /// How much of the whole each compression tried in this stage is (`None`: how many there will
    /// be isn't known).
    each: Option<f32>,
}

/// The log messages to hand to [`PngProgress::heard`] are those of this target and its modules.
pub const PNG_LOG_TARGET: &str = "oxipng";

impl PngProgress {
    pub fn new(level: u8) -> Self {
        // Measured on one thread with two pictures, each within a few percent of these (2027-01-01).
        // Levels 6 and 7 compress thoroughly with every filter instead.
        let filters_end = match super::png_level(level) {
            0 | 1 => 1.0,
            2 => 0.28,
            3 => 0.32,
            4 => 0.6,
            5 => 0.46,
            PNG_LEVEL_6_5 => 0.07,
            _ => 0.05,
        };
        // (Smaller color types are tried first, if the picture allows any.)
        Self { filters_end, step: ExportStep { from: 0.0, to: filters_end * 0.2 }, each: None }
    }

    pub fn step(&self) -> ExportStep {
        self.step
    }

    /// Take in a log message; the new step if it says something about the progress.
    pub fn heard(&mut self, message: &str) -> Option<ExportStep> {
        let count = |rest: &str| rest.split(' ').next().and_then(|n| n.parse::<u16>().ok());
        let from = self.step.from;
        if message.starts_with("Eval: ") {
            // A compression tried.
            let (from, each) = match self.each {
                Some(each) => (self.step.to, each),
                None => (from + (self.filters_end * 0.5 - from).max(0.0) * 0.3, self.filters_end * 0.1),
            };
            self.step = ExportStep { from, to: (from + each).min(1.0) };
            return Some(self.step);
        }
        let (end, n) = if let Some(n) = message.strip_prefix("Evaluating ").and_then(count) {
            (self.filters_end, n)
        } else if message.starts_with("Trying filter ") {
            (1.0, 1)
        } else {
            (1.0, message.strip_prefix("Trying ").and_then(count)?)
        };
        self.stage(end, n);
        Some(self.step)
    }

    /// `n` compressions follow, and with them the work is done up to `end`.
    fn stage(&mut self, end: f32, n: u16) {
        let from = self.step.from;
        let each = (end - from).max(0.0) / f32::from(n.max(1));
        self.each = Some(each);
        self.step = ExportStep { from, to: from + each };
    }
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
