//! The PNG optimizer's progress is read from `oxipng`'s log messages (`export::PngProgress`): this
//! fails if a new version words them differently. A test program of its own, as a program has one
//! logger.
#![allow(clippy::unwrap_used)]

use std::sync::Mutex;

use firecraft_io::export::{PNG_LOG_TARGET, PngProgress, optimize_png};

static HEARD: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Listener;

impl log::Log for Listener {
    fn enabled(&self, m: &log::Metadata<'_>) -> bool {
        m.target().starts_with(PNG_LOG_TARGET)
    }

    fn log(&self, r: &log::Record<'_>) {
        if self.enabled(r.metadata()) {
            HEARD.lock().unwrap().push(r.args().to_string());
        }
    }

    fn flush(&self) {}
}

/// A PNG of 90 x 70 pixels.
fn picture(pixel: impl Fn(usize, usize) -> [u8; 4]) -> Vec<u8> {
    let pixels: Vec<u8> = (0..70).flat_map(|y| (0..90).map(move |x| (x, y))).flat_map(|(x, y)| pixel(x, y)).collect();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 90, 70);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    out
}

#[test]
fn every_level_reports_its_progress() {
    log::set_logger(&Listener).unwrap();
    log::set_max_level(log::LevelFilter::Trace);
    // These take different ways through the optimizer: many colors with soft alpha, and a few
    // opaque ones, which it first tries as a palette.
    let soft = picture(|x, y| [(x * 2) as u8, (y * 3) as u8, (x * y % 251) as u8, (x + y) as u8]);
    let few = picture(|x, y| [(x % 7 * 30) as u8, (y % 3 * 80) as u8, 9, 255]);
    for (png, level) in [&soft, &few].into_iter().flat_map(|p| (1..=8).map(move |l| (p, l))) {
        HEARD.lock().unwrap().clear();
        optimize_png(png.clone(), level);
        let heard = HEARD.lock().unwrap().clone();
        let mut progress = PngProgress::new(level);
        let mut last = progress.step();
        let mut steps = 0;
        for message in &heard {
            let Some(step) = progress.heard(message) else { continue };
            let onward = step.from >= last.from && step.to >= step.from && step.to <= 1.0;
            assert!(onward, "level {level}: {step:?} after {last:?}");
            (last, steps) = (step, steps + 1);
        }
        assert!(steps >= 2, "level {level}: {heard:#?}");
        // The thorough compression was recognized: with it, all is done. (Level 1 may have none.)
        assert!(last.to > 0.999 || level == 1, "level {level} ends at {last:?}: {heard:#?}");
    }
}
