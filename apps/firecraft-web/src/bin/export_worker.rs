//! What takes long about an export (encoding, the PNG optimizer) as a program of its own, which the
//! browser version runs in a Web Worker, for File > Export and for the Preview tab: the page stays usable,
//! and Cancel just ends the worker. `startExportWork` in main.rs runs it. Only the modern build has
//! it: the one for older browsers exports PNG files without optimizing them, and encodes in the page.

#[cfg(target_arch = "wasm32")]
#[path = "../js_bytes.rs"]
mod js_bytes;

#[cfg(target_arch = "wasm32")]
mod worker {
    use std::cell::RefCell;

    use firecraft_io::export::{AvifProgress, Encoding, ExportStep, Job, PNG_LOG_TARGET, PngProgress, read_picture};
    use js_sys::{Function, Uint8Array};
    use tracing::span;
    use tracing::subscriber::Interest;
    use wasm_bindgen::prelude::*;

    use crate::js_bytes::JsBytes;

    enum Progress {
        Png(PngProgress),
        Avif(AvifProgress),
        /// The encoder says it itself, or nobody knows.
        Other,
    }

    thread_local! {
        /// The work under way, and the JavaScript function told how far it is.
        static PROGRESS: RefCell<Option<(Progress, Function)>> = const { RefCell::new(None) };
        static ENCODING: RefCell<Option<Encoding>> = const { RefCell::new(None) };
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

    /// Begin to encode a [`Job`] whose pictures follow, each given to [`picture`]. True: they are encoded as
    /// they come, so the time counts from here; false: from the last one.
    #[wasm_bindgen]
    pub fn encode(plan: Uint8Array) -> Result<bool, JsError> {
        let _ = tracing::subscriber::set_global_default(Spans);
        let encoding = Encoding::new(Job::read(&mut JsBytes::new(plan))?);
        let streams = encoding.streams();
        ENCODING.set(Some(encoding));
        Ok(streams)
    }

    /// The next picture; after the last one the answer, an `Exported`. The plan, the pictures and the answer
    /// are as they write themselves. `tell`: as for [`optimize_png`].
    #[wasm_bindgen]
    pub fn picture(picture: Uint8Array, tell: Function) -> Result<Option<Uint8Array>, JsError> {
        let mut encoding = ENCODING.take().ok_or_else(|| JsError::new("a picture without a plan"))?;
        PROGRESS.set(Some((Progress::Other, tell.clone())));
        let step = |step| {
            heard(|_| Some(step));
            true
        };
        encoding.add(read_picture(&mut JsBytes::new(picture))?, &step)?;
        let Some(job) = encoding.complete() else {
            ENCODING.set(Some(encoding));
            return Ok(None);
        };
        if let Some(avif) = job.avif_progress() {
            PROGRESS.set(Some((Progress::Avif(avif), tell)));
        }
        let made = encoding.finish(&step);
        PROGRESS.set(None);
        let made = made?;
        Ok(Some(JsBytes::filled(made.written_len()?, |w| made.write(w))?))
    }
}

fn main() {}
