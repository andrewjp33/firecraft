//! The PNG optimizer as a program of its own, which the browser version runs in a Web Worker: the page
//! stays usable, and Cancel just ends the worker. `startPngOptimizer` in main.rs runs it. Only the
//! modern build has it; the one for older browsers exports PNG files without optimizing them.

#[cfg(target_arch = "wasm32")]
mod worker {
    use std::cell::RefCell;

    use firecraft_io::export::{PNG_LOG_TARGET, PngProgress, PngStep};
    use js_sys::Function;
    use wasm_bindgen::prelude::*;

    thread_local! {
        /// The work under way, and the JavaScript function told how far it is.
        static PROGRESS: RefCell<Option<(PngProgress, Function)>> = const { RefCell::new(None) };
    }

    /// Hears the optimizer's log messages, the only sign of its progress.
    struct Listener;

    impl log::Log for Listener {
        fn enabled(&self, m: &log::Metadata<'_>) -> bool {
            m.target().starts_with(PNG_LOG_TARGET)
        }

        fn log(&self, r: &log::Record<'_>) {
            if !self.enabled(r.metadata()) {
                return;
            }
            PROGRESS.with_borrow_mut(|p| {
                if let Some((progress, tell)) = p
                    && let Some(step) = progress.heard(&r.args().to_string())
                {
                    report(tell, step);
                }
            });
        }

        fn flush(&self) {}
    }

    fn report(tell: &Function, step: PngStep) {
        // (Without the progress bar the work goes on all the same.)
        let _ = tell.call2(&JsValue::NULL, &step.from.into(), &step.to.into());
    }

    /// The PNG optimized at `level`. `tell(from, to)` is called at each [`PngStep`].
    #[wasm_bindgen(js_name = optimizePng)]
    pub fn optimize_png(png: Vec<u8>, level: u8, tell: Function) -> Vec<u8> {
        // (Set already for a second file.)
        let _ = log::set_logger(&Listener);
        log::set_max_level(log::LevelFilter::Trace);
        let progress = PngProgress::new(level);
        report(&tell, progress.step());
        PROGRESS.set(Some((progress, tell)));
        let out = firecraft_io::export::optimize_png(png, level);
        PROGRESS.set(None);
        out
    }
}

fn main() {}
