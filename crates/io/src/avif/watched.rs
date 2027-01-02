//! The AVIF encoder at work on several threads: how far it is, and a way to stop it. It offers neither, but
//! marks its functions as `tracing` spans, which [`AvifProgress`] counts. The threads are this
//! encoding's own, so another one at the same time isn't mixed up with it, nor stopped. (The browser
//! version's worker has one thread, and is ended as a whole: `apps/firecraft-web/src/bin/export_worker.rs`.)

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use tracing::subscriber::Interest;
use tracing::{Dispatch, Event, Metadata, Subscriber, dispatcher, span};

use crate::export::{AvifProgress, ExportStep};

struct Spans {
    progress: Mutex<AvifProgress>,
    steps: Sender<Option<ExportStep>>,
    stop: Arc<AtomicBool>,
    next: AtomicU64,
}

impl Subscriber for Spans {
    /// Asked once for each place in the code: the spans not needed cost nothing after that.
    fn register_callsite(&self, m: &'static Metadata<'static>) -> Interest {
        if self.enabled(m) { Interest::always() } else { Interest::never() }
    }

    fn enabled(&self, m: &Metadata<'_>) -> bool {
        m.is_span() && AvifProgress::SPANS.contains(&m.name())
    }

    fn new_span(&self, span: &span::Attributes<'_>) -> span::Id {
        if self.stop.load(Ordering::Relaxed) {
            // Ends the encoder's work on all threads, as a panic does, but without its message.
            resume_unwind(Box::new("stopped"));
        }
        let step = self.progress.lock().unwrap_or_else(PoisonError::into_inner).entered(span.metadata().name());
        if let Some(step) = step {
            let _ = self.steps.send(Some(step));
        }
        span::Id::from_u64(self.next.fetch_add(1, Ordering::Relaxed))
    }

    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
    fn event(&self, _: &Event<'_>) {}
    fn enter(&self, _: &span::Id) {}
    fn exit(&self, _: &span::Id) {}
}

/// Run the encoder with so many threads. `tell` hears how far it is and may stop it with `false`; `None`: it
/// was stopped, or failed.
pub(super) fn run<R: Send>(
    threads: usize,
    progress: AvifProgress,
    tell: &(dyn Fn(ExportStep) -> bool + Sync),
    work: impl FnOnce() -> R + Send,
) -> Option<R> {
    let (steps, heard) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let (progress, next) = (Mutex::new(progress), AtomicU64::new(1));
    let spans = Dispatch::new(Spans { progress, steps: steps.clone(), stop: stop.clone(), next });
    std::thread::scope(|scope| {
        let encoder = scope.spawn(move || {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(threads);
            let run = || pool.build_scoped(|t| dispatcher::with_default(&spans, || t.run()), |pool| pool.install(work));
            let made = catch_unwind(AssertUnwindSafe(run));
            let _ = steps.send(None);
            made.ok()?.ok()
        });
        while let Ok(Some(step)) = heard.recv() {
            if !tell(step) {
                stop.store(true, Ordering::Relaxed);
            }
        }
        encoder.join().ok()?
    })
}
