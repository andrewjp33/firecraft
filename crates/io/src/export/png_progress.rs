//! How far the PNG optimizer is, for a progress bar. `oxipng` doesn't report that, but it logs every
//! compression it has tried and what comes next, and the browser version's optimizer listens to
//! that (`apps/firecraft-web/src/bin/png_worker.rs`). `tests/png_progress.rs` checks that the messages are still the
//! ones known here.

use firecraft_doc::export::PNG_LEVEL_6_5;

/// The stretch of the work under way, as parts of the whole (0 to 1). `from` is done; nothing more
/// will be known before `to` is reached.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PngStep {
    pub from: f32,
    pub to: f32,
}

/// Follows one [`super::optimize_png`] by its log messages.
pub struct PngProgress {
    /// Where trying out filters ends and the one thorough compression begins.
    filters_end: f32,
    step: PngStep,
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
        Self { filters_end, step: PngStep { from: 0.0, to: filters_end * 0.2 }, each: None }
    }

    pub fn step(&self) -> PngStep {
        self.step
    }

    /// Take in a log message; the new step if it says something about the progress.
    pub fn heard(&mut self, message: &str) -> Option<PngStep> {
        let count = |rest: &str| rest.split(' ').next().and_then(|n| n.parse::<u16>().ok());
        let from = self.step.from;
        if message.starts_with("Eval: ") {
            // A compression tried.
            let (from, each) = match self.each {
                Some(each) => (self.step.to, each),
                None => (from + (self.filters_end * 0.5 - from).max(0.0) * 0.3, self.filters_end * 0.1),
            };
            self.step = PngStep { from, to: (from + each).min(1.0) };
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
        self.step = PngStep { from, to: from + each };
    }
}
