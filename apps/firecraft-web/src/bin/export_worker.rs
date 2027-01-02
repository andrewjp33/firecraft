//! What takes long about an export (the PNG optimizer, encoding AVIF) as a program of its own, which
//! the browser version runs in a Web Worker: the page stays usable, and Cancel just ends the worker.
//! `startExportWork` in main.rs runs it. Only the modern build has it: the one for older browsers
//! exports PNG files without optimizing them, and encodes AVIF in the page.

#[cfg(target_arch = "wasm32")]
mod worker {
    use std::cell::RefCell;

    use firecraft_io::export::{AvifProgress, ExportStep, PNG_LOG_TARGET, PngProgress};
    use firecraft_raster::RgbaImage;
    use js_sys::Function;
    use tracing::span;
    use tracing::subscriber::Interest;
    use wasm_bindgen::prelude::*;

    enum Progress {
        Png(PngProgress),
        Avif(AvifProgress),
    }

    thread_local! {
        /// The work under way, and the JavaScript function told how far it is.
        static PROGRESS: RefCell<Option<(Progress, Function)>> = const { RefCell::new(None) };
    }

    /// Pass on the new step, if what was heard is one.
    fn heard(step: impl FnOnce(&mut Progress) -> Option<ExportStep>) {
        PROGRESS.with_borrow_mut(|p| {
            if let Some((progress, tell)) = p
                && let Some(step) = step(progress)
            {
                report(tell, step);
            }
        });
    }

    fn report(tell: &Function, step: ExportStep) {
        // (Without the progress bar the work goes on all the same.)
        let _ = tell.call2(&JsValue::NULL, &step.from.into(), &step.to.into());
    }

    /// Hears the PNG optimizer's log messages, the only sign of its progress.
    struct Messages;

    impl log::Log for Messages {
        fn enabled(&self, m: &log::Metadata<'_>) -> bool {
            m.target().starts_with(PNG_LOG_TARGET)
        }

        fn log(&self, r: &log::Record<'_>) {
            if self.enabled(r.metadata()) {
                heard(|p| if let Progress::Png(p) = p { p.heard(&r.args().to_string()) } else { None });
            }
        }

        fn flush(&self) {}
    }

    /// Sees the AVIF encoder's functions begin.
    struct Spans;

    impl tracing::Subscriber for Spans {
        /// Asked once for each place in the code: the spans not needed cost nothing after that.
        fn register_callsite(&self, m: &'static tracing::Metadata<'static>) -> Interest {
            if self.enabled(m) { Interest::always() } else { Interest::never() }
        }

        fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
            m.is_span() && AvifProgress::SPANS.contains(&m.name())
        }

        fn new_span(&self, span: &span::Attributes<'_>) -> span::Id {
            heard(|p| if let Progress::Avif(p) = p { p.entered(span.metadata().name()) } else { None });
            // (Nothing asks which is which.)
            span::Id::from_u64(1)
        }

        fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
        fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
        fn event(&self, _: &tracing::Event<'_>) {}
        fn enter(&self, _: &span::Id) {}
        fn exit(&self, _: &span::Id) {}
    }

    /// The PNG optimized at `level`. `tell(from, to)` is called at each [`ExportStep`].
    #[wasm_bindgen(js_name = optimizePng)]
    pub fn optimize_png(png: Vec<u8>, level: u8, tell: Function) -> Vec<u8> {
        // (Set already for a second file.)
        let _ = log::set_logger(&Messages);
        log::set_max_level(log::LevelFilter::Trace);
        let progress = PngProgress::new(level);
        report(&tell, progress.step());
        PROGRESS.set(Some((Progress::Png(progress), tell)));
        let out = firecraft_io::export::optimize_png(png, level);
        PROGRESS.set(None);
        out
    }

    /// The picture (RGBA) as an AVIF file. `tell`: as for [`optimize_png`].
    #[wasm_bindgen(js_name = encodeAvif)]
    pub fn encode_avif(rgba: &[u8], width: u32, height: u32, quality: u8, alpha_quality: u8, tell: Function) -> Result<Vec<u8>, JsError> {
        let _ = tracing::subscriber::set_global_default(Spans);
        let picture = RgbaImage::from_rgba_bytes(width, height, rgba).ok_or_else(|| JsError::new("the picture is incomplete"))?;
        PROGRESS.set(Some((Progress::Avif(AvifProgress::new(&picture)), tell)));
        let out = firecraft_io::export::encode_avif(&picture, quality, alpha_quality);
        PROGRESS.set(None);
        out.map_err(JsError::from)
    }
}

fn main() {}
