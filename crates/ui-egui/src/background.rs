//! One slow export being made without stopping the app, and how far it is: for File > Export's dialog
//! (`exporting.rs`) and the Preview tab (`previewing.rs`).
//!
//! In the browser the frames are drawn here, a few between two screen updates, as drawing needs the
//! document, and go to a worker one by one ([`Platform::start_work`]), which encodes them as they come or once
//! all are there. On the desktop a thread does it all.

use firecraft_io::export::{Drawing, ExportStep, Exported};

use crate::{Platform, Task, WorkFor, WorkNews};

pub(crate) struct Making {
    what: WorkFor,
    stage: Stage,
    bar: Bar,
    /// The part of the whole that drawing took, before the rest.
    drawing: f32,
    /// What the rest is expected to take before anything is known of it, in seconds.
    guess: f64,
    /// How much of the rest goes by before the first news.
    first: ExportStep,
    /// When there was input last (egui's time).
    input: f64,
}

enum Stage {
    /// The frames are being drawn here, for so many seconds now.
    Drawing(Box<Drawing>, f64),
    /// The platform has all of the work.
    Platform,
    #[cfg(not(target_arch = "wasm32"))]
    Thread(thread::Thread),
}

/// What came of it.
pub(crate) enum Made {
    /// The optimized PNG file.
    Optimized(Vec<u8>),
    Encoded(Box<Exported>),
    /// Why there's nothing.
    Failed(String),
}

/// How long frames are drawn in one screen update (at least one frame is), in seconds: while the app is
/// being used, and otherwise. A screen update costs time too, and the browser waits for the screen with
/// each: one for every frame made drawing tubes.png take half as long again.
const DRAWING_TIME: (f64, f64) = (0.03, 0.15);
/// Used: there was input this recently, in seconds.
const IN_USE: f64 = 0.5;

impl Making {
    /// Have the platform optimize a PNG file.
    pub fn optimize(platform: &mut dyn Platform, what: WorkFor, png: &[u8], level: u8) -> Self {
        platform.start_work(what, Task::Optimize { png, level });
        let nothing = ExportStep { from: 0.0, to: 0.0 };
        Self { what, stage: Stage::Platform, bar: Bar::default(), drawing: 0.0, guess: 4.0, first: nothing, input: 0.0 }
    }

    /// Draw here, and have the platform encode.
    pub fn export(platform: &mut dyn Platform, what: WorkFor, drawing: Drawing) -> Self {
        // (At once, so that the worker is ready when the first frame is.)
        platform.start_work(what, Task::Encode(&drawing.plan()));
        let (guess, first) = (drawing.encoding_time(), drawing.first_step());
        let stage = Stage::Drawing(Box::new(drawing), 0.0);
        Self { what, stage, bar: Bar::default(), drawing: 0.0, guess, first, input: 0.0 }
    }

    /// Do all of it in a thread.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn in_thread(what: WorkFor, drawing: Drawing, ctx: &egui::Context) -> Self {
        let (guess, first) = (drawing.encoding_time(), drawing.first_step());
        let stage = Stage::Thread(thread::Thread::new(drawing, ctx.clone()));
        Self { what, stage, bar: Bar::default(), drawing: 0.0, guess, first, input: 0.0 }
    }

    /// Go on with it, and take in the news. Call once per frame.
    pub fn poll(&mut self, platform: &mut dyn Platform, ctx: &egui::Context) -> Option<Made> {
        let now = ctx.input(|i| i.time);
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        match &mut self.stage {
            Stage::Drawing(drawing, spent) => {
                if ctx.input(|i| !i.events.is_empty() || i.pointer.any_down()) {
                    self.input = now;
                }
                let time = if now - self.input < IN_USE { DRAWING_TIME.0 } else { DRAWING_TIME.1 };
                let start = instant::Instant::now();
                while let Some(picture) = drawing.draw_next() {
                    platform.start_work(self.what, Task::Picture(&picture));
                    if start.elapsed().as_secs_f64() > time {
                        break;
                    }
                }
                *spent += start.elapsed().as_secs_f64();
                let (drawn, spent, streams) = (drawing.drawn(), *spent, drawing.streams());
                ctx.request_repaint();
                if drawn.0 == drawn.1 {
                    self.stage = Stage::Platform;
                }
                // Encoded meanwhile, the frames are counted when that's done.
                if !streams {
                    self.drew(drawn, spent, now);
                }
                self.hear(platform, now)
            }
            Stage::Platform => self.hear(platform, now),
            #[cfg(not(target_arch = "wasm32"))]
            Stage::Thread(thread) => {
                for news in thread.news() {
                    match news {
                        thread::News::Drew(drawn, spent) => self.drew(drawn, spent, now),
                        thread::News::Step(step, elapsed) => self.step(step, elapsed, now),
                        thread::News::Done(made) => return Some(made),
                    }
                }
                None
            }
        }
    }

    /// Take in what the platform says.
    fn hear(&mut self, platform: &mut dyn Platform, now: f64) -> Option<Made> {
        for news in platform.work_news(self.what) {
            match news {
                WorkNews::Step { step, elapsed } => self.step(step, elapsed, now),
                WorkNews::Optimized(bytes) => return Some(Made::Optimized(bytes)),
                WorkNews::Encoded(e) => return Some(Made::Encoded(e)),
                WorkNews::Failed(e) => return Some(Made::Failed(e)),
            }
        }
        None
    }

    /// How much of it is done, 0 to 1 (never quite 1: then it's gone).
    pub fn part(&self, now: f64) -> f32 {
        self.bar.part(now).min(0.99)
    }

    /// So many frames of all are drawn, which took `spent` seconds: that says what the others take, and with
    /// the guess for encoding, how much of the whole drawing is.
    fn drew(&mut self, (done, all): (usize, usize), spent: f64, now: f64) {
        let each = spent / done.max(1) as f64;
        // (The one frame of a still picture is drawn by now.)
        if all > 1 {
            let whole = each * all as f64 + self.guess;
            let part = |n: usize| ((each * n as f64 / whole.max(1e-6)) as f32).max(self.bar.step.from);
            self.bar = Bar { step: ExportStep { from: part(done), to: part((done + 1).min(all)) }, expected: each, since: now };
        }
        if done == all {
            self.drawing = self.bar.step.from;
            self.step(self.first, 0.0, now);
        }
    }

    /// A step of the rest, which began `elapsed` seconds into it: what was done by then says how long
    /// the step takes.
    fn step(&mut self, step: ExportStep, elapsed: f64, now: f64) {
        let whole = if step.from > 0.02 { elapsed / f64::from(step.from) } else { self.guess };
        let expected = (whole * f64::from(step.to - step.from)).max(0.05);
        let of_all = |part: f32| self.drawing + (1.0 - self.drawing) * part;
        self.bar = Bar { step: ExportStep { from: of_all(step.from), to: of_all(step.to) }, expected, since: now };
    }

    /// Give it up. What comes back is a thread that takes a moment to end.
    pub fn stop(self, platform: &mut dyn Platform) -> Ending {
        match self.stage {
            Stage::Drawing(..) | Stage::Platform => {
                platform.stop_work(self.what);
                Ending::default()
            }
            #[cfg(not(target_arch = "wasm32"))]
            Stage::Thread(thread) => Ending(Some(thread.stop())),
        }
    }
}

/// A thread told to stop. (An encoder that can't be interrupted goes on to its end.)
#[derive(Default)]
pub(crate) struct Ending(#[cfg(not(target_arch = "wasm32"))] Option<std::thread::JoinHandle<()>>);

impl Ending {
    pub fn ended(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        return self.0.as_ref().is_none_or(std::thread::JoinHandle::is_finished);
        #[cfg(target_arch = "wasm32")]
        true
    }
}

/// The bar's stretch under way, of the whole.
struct Bar {
    step: ExportStep,
    /// How long it is expected to take, and when it began (egui's time), in seconds.
    expected: f64,
    since: f64,
}

impl Default for Bar {
    fn default() -> Self {
        Self { step: ExportStep { from: 0.0, to: 0.0 }, expected: 1.0, since: 0.0 }
    }
}

impl Bar {
    /// Known at the start of each step, estimated during one (most of the PNG optimizer's time goes
    /// into one long compression), slower and slower towards its end: after twice the time expected at 97%,
    /// after five times at 99%.
    fn part(&self, now: f64) -> f32 {
        let x = ((now - self.since) / self.expected.max(1e-3)).max(0.0);
        let x = if x < 0.8 { x } else { 1.0 - 0.2 / (1.0 + (x - 0.8) / 0.2) };
        self.step.from + (self.step.to - self.step.from) * x as f32
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod thread {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Receiver, TryRecvError, channel};
    use std::thread::JoinHandle;
    use std::time::Instant;

    use super::{Drawing, ExportStep, Made};

    pub(super) enum News {
        /// Frames drawn, of all, and the seconds it took.
        Drew((usize, usize), f64),
        Step(ExportStep, f64),
        Done(Made),
    }

    pub(super) struct Thread {
        news: Receiver<News>,
        stop: Arc<AtomicBool>,
        handle: JoinHandle<()>,
    }

    impl Thread {
        pub fn new(drawing: Drawing, ctx: egui::Context) -> Self {
            let (send, news) = channel();
            let stop = Arc::new(AtomicBool::new(false));
            let stopped = stop.clone();
            let handle = std::thread::spawn(move || {
                // (Nobody listens any more after `stop`.)
                let tell = |news| {
                    let _ = send.send(news);
                    ctx.request_repaint();
                    !stopped.load(Ordering::Relaxed)
                };
                let start = Instant::now();
                let all = drawing.drawn().1;
                let drew = |n| tell(News::Drew((n, all), start.elapsed().as_secs_f64()));
                let made = drawing.finish(&drew).and_then(|job| {
                    let start = Instant::now();
                    job.encode(&|step| tell(News::Step(step, start.elapsed().as_secs_f64())))
                });
                tell(News::Done(match made {
                    Ok(e) => Made::Encoded(Box::new(e)),
                    Err(e) => Made::Failed(e.to_string()),
                }));
            });
            Self { news, stop, handle }
        }

        pub fn news(&self) -> Vec<News> {
            let mut all = Vec::new();
            loop {
                match self.news.try_recv() {
                    Ok(news) => all.push(news),
                    Err(TryRecvError::Empty) => return all,
                    Err(TryRecvError::Disconnected) => {
                        // (Only after a panic does it end without `Done`.)
                        all.push(News::Done(Made::Failed("the encoder stopped".to_owned())));
                        return all;
                    }
                }
            }
        }

        pub fn stop(self) -> JoinHandle<()> {
            self.stop.store(true, Ordering::Relaxed);
            self.handle
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_only_goes_forward_and_waits_for_the_step_to_end() {
        let doc = firecraft_doc::Document::new(10, 10, 72.0, None);
        let drawing = Drawing::new(&doc, &doc.export, true).unwrap();
        struct Nothing;
        impl Platform for Nothing {
            fn open_file(&mut self) -> Option<(String, Vec<u8>)> {
                None
            }
            fn save_file(&mut self, _: &str, _: &[u8]) -> crate::SaveStatus {
                crate::SaveStatus::Cancelled
            }
        }
        let mut m = Making::export(&mut Nothing, WorkFor::Preview, drawing);
        m.guess = 4.0;
        // Four frames at a second each, then 4 seconds of encoding: each half of the whole.
        let mut last = 0.0;
        for n in 1..=4u8 {
            let now = f64::from(n);
            m.drew((usize::from(n), 4), now, now);
            for t in 0..20 {
                let part = m.part(now + f64::from(t) / 20.0);
                assert!(part >= last && part <= 1.0, "{part} after {last}");
                last = part;
            }
        }
        m.step(ExportStep { from: 0.25, to: 0.5 }, 1.0, 5.0);
        assert!((m.part(5.0) - 0.625).abs() < 0.01 && (m.part(5.5) - 0.6875).abs() < 0.01);
        assert!(m.part(60.0) <= 0.75);
    }
}
