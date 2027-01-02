//! An export the browser version is working on, or that waits to be saved.
//!
//! A browser opens its save window only right after a click or a key press (Chrome: within 5
//! seconds), and the PNG optimizer can take longer than that. So there it runs in the background,
//! with a progress bar and Cancel, and the finished file waits for its own Save button, a new click.
//! Other exports that took too long get the button too. The dialog blocks nothing: what is exported
//! is the document as it was when the export began.
//!
//! The desktop version optimizes at once and then asks for the file name.

use firecraft_io::export::{ExportFile, PngStep};

use crate::{FireCraftApp, OptimizerNews, Platform, PngOptimizer, SaveTarget};

pub(crate) struct Exporting {
    files: Vec<ExportFile>,
    /// File > Export Pages: the name for all the files together.
    group: Option<String>,
    /// The size of the files together before the optimizer.
    before: usize,
    /// How many files the optimizer is for, and how many of them are done.
    count: usize,
    done: usize,
    /// What it's working on; `None` once everything is ready to save.
    work: Option<Work>,
    /// Why the optimizer didn't do its work. The files are saved without it.
    failed: Option<String>,
}

struct Work {
    /// The file's position in the list.
    file: usize,
    step: PngStep,
    /// How long the step is expected to take, and when it began (egui's time), in seconds.
    expected: f64,
    since: f64,
}

/// What a whole file is expected to take before anything is known of it, in seconds.
const FIRST_GUESS: f64 = 4.0;

impl Work {
    fn new(file: usize, now: f64) -> Self {
        Self { file, step: PngStep { from: 0.0, to: 0.0 }, expected: 1.0, since: now }
    }

    /// A step that began `elapsed` seconds into the file: what was done by then says how long it takes.
    fn begin(&mut self, step: PngStep, elapsed: f64, now: f64) {
        let whole = if step.from > 0.02 { elapsed / f64::from(step.from) } else { FIRST_GUESS };
        let expected = (whole * f64::from(step.to - step.from)).max(0.05);
        *self = Self { step, expected, since: now, ..*self };
    }

    /// How much of the file is done: known at the start of each step, estimated during one (most of the
    /// time goes into one long compression), slower and slower towards its end.
    fn part(&self, now: f64) -> f32 {
        let x = ((now - self.since) / self.expected).max(0.0);
        let x = if x < 0.8 { x } else { 1.0 - 0.2 * (-(x - 0.8) / 0.2).exp() };
        self.step.from + (self.step.to - self.step.from) * x as f32
    }
}

impl Exporting {
    fn new(files: Vec<ExportFile>, group: Option<String>) -> Self {
        let count = files.iter().filter(|f| f.png_level > 0).count();
        Self { before: size(&files), files, group, count, done: 0, work: None, failed: None }
    }

    /// Give the optimizer the next file, if one is left.
    fn work_on_next(&mut self, platform: &mut dyn Platform, now: f64) {
        let next = self.files.iter().position(|f| f.png_level > 0);
        self.work = next.map(|i| Work::new(i, now));
        match next.and_then(|i| self.files.get(i)) {
            Some(f) => platform.start_optimizing(&f.bytes, f.png_level),
            None => platform.stop_optimizing(),
        }
    }

    fn take(&mut self, news: OptimizerNews, platform: &mut dyn Platform, now: f64) {
        let Some(work) = &mut self.work else { return };
        match news {
            OptimizerNews::Step { step, elapsed } => work.begin(step, elapsed, now),
            OptimizerNews::Done(bytes) => {
                if let Some(f) = self.files.get_mut(work.file) {
                    *f = ExportFile { name: std::mem::take(&mut f.name), bytes, png_level: 0 };
                }
                self.done += 1;
                self.work_on_next(platform, now);
            }
            OptimizerNews::Failed(e) => {
                self.failed = Some(e);
                self.work = None;
                platform.stop_optimizing();
            }
        }
    }

    fn name(&self) -> String {
        match (&self.group, self.files.first()) {
            (Some(group), _) => format!("{group}.zip"),
            (None, first) => first.map(|f| f.name.clone()).unwrap_or_default(),
        }
    }

    fn save(&self, platform: &mut dyn Platform) -> crate::SaveStatus {
        match (&self.group, self.files.first()) {
            (Some(group), _) => {
                let files: Vec<(String, Vec<u8>)> = self.files.iter().map(|f| (f.name.clone(), f.bytes.clone())).collect();
                platform.export_files(group, &files)
            }
            (None, Some(f)) => platform.export_file(&f.name, &f.bytes),
            (None, None) => crate::SaveStatus::Cancelled,
        }
    }
}

fn size(files: &[ExportFile]) -> usize {
    files.iter().map(|f| f.bytes.len()).sum()
}

/// Export `files`: optimize them where that's asked for, then ask where to save them. `group`: the
/// name for them together (File > Export Pages). It takes the place of an export still waiting.
pub(crate) fn start(app: &mut FireCraftApp, files: Vec<ExportFile>, group: Option<String>) {
    app.platform.stop_optimizing();
    app.exporting = None;
    let optimizer = app.platform.png_optimizer();
    // (Left out of the browser version, where the optimizer is a program of its own.)
    #[cfg(not(target_arch = "wasm32"))]
    let files = if optimizer == PngOptimizer::Direct { files.into_iter().map(ExportFile::optimized).collect() } else { files };
    let mut e = Exporting::new(files, group);
    if optimizer == PngOptimizer::Background && e.count > 0 {
        e.work_on_next(&mut *app.platform, 0.0);
        app.exporting = Some(e);
    } else if app.platform.can_ask_where_to_save() {
        let status = e.save(&mut *app.platform);
        app.save_status(SaveTarget::Export, status);
    } else {
        app.exporting = Some(e);
    }
}

/// The Save button. The export stays until it's saved: after Cancel in the browser's window too.
fn save(app: &mut FireCraftApp) {
    if let Some(e) = app.exporting.as_ref().filter(|e| e.work.is_none() && app.pending_save.is_none()) {
        let status = e.save(&mut *app.platform);
        app.save_status(SaveTarget::Export, status);
    }
}

fn cancel(app: &mut FireCraftApp) {
    app.platform.stop_optimizing();
    app.exporting = None;
}

/// The dialog, and what the optimizer has to say. Call once per frame.
pub(crate) fn show(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(e) = &mut app.exporting else { return };
    let now = ctx.input(|i| i.time);
    for news in app.platform.optimizer_news() {
        e.take(news, &mut *app.platform, now);
    }
    let (mut save_clicked, mut cancel_clicked) = (false, false);
    let can_save = app.pending_save.is_none();
    egui::Window::new(tl!("Export"))
        .id(egui::Id::unique("exporting"))
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            const WIDTH: f32 = 320.0;
            ui.set_width(WIDTH);
            if let Some(work) = &e.work {
                let name = e.files.get(work.file).map_or("", |f| f.name.as_str());
                if e.count > 1 {
                    let (number, count) = ((e.done + 1).to_string(), e.count.to_string());
                    let args = [("name", name), ("number", number.as_str()), ("count", count.as_str())];
                    ui.label(crate::i18n::trf("Optimizing {name} ({number} of {count})...", &args));
                } else {
                    ui.label(crate::i18n::trf("Optimizing {name}...", &[("name", name)]));
                }
                let part = (e.done as f32 + work.part(now)) / e.count.max(1) as f32;
                ui.add(egui::ProgressBar::new(part).desired_width(WIDTH).show_percentage());
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            } else {
                ui.label(crate::i18n::trf("{name} is ready to save.", &[("name", &e.name())]));
                if let Some(error) = &e.failed {
                    let text = crate::i18n::trf("The PNG optimizer stopped, so this isn't fully optimized: {error}", &[("error", error)]);
                    ui.colored_label(crate::theme::pal().error, text);
                } else if e.count > 0 {
                    let (before, after) = (crate::canvas::file_size(e.before), crate::canvas::file_size(size(&e.files)));
                    let args = [("before", before.as_str()), ("after", after.as_str())];
                    ui.weak(crate::i18n::trf("Optimized from {before} to {after}.", &args));
                }
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let button = |text| egui::Button::new(text).min_size(egui::vec2(72.0, 0.0));
                if e.work.is_none() {
                    save_clicked = ui.add_enabled(can_save, button(tl!("Save"))).clicked();
                }
                cancel_clicked = ui.add_enabled(can_save || e.work.is_some(), button(tl!("Cancel"))).clicked();
            });
        });
    if save_clicked {
        save(app);
    } else if cancel_clicked {
        cancel(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SaveStatus;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A browser: what it was asked, and its answers.
    #[derive(Default)]
    struct Host {
        background: bool,
        click_expired: bool,
        news: Vec<OptimizerNews>,
        started: Vec<u8>,
        running: bool,
        /// The next save is cancelled.
        cancels: bool,
        saved: Vec<(String, Vec<u8>)>,
    }

    struct Browser(Rc<RefCell<Host>>);

    impl Platform for Browser {
        fn open_file(&mut self) -> Option<(String, Vec<u8>)> {
            None
        }
        fn save_file(&mut self, name: &str, bytes: &[u8]) -> SaveStatus {
            let mut h = self.0.borrow_mut();
            if std::mem::take(&mut h.cancels) {
                return SaveStatus::Cancelled;
            }
            h.saved.push((name.to_owned(), bytes.to_vec()));
            SaveStatus::Saved(name.to_owned())
        }
        fn png_optimizer(&self) -> PngOptimizer {
            if self.0.borrow().background { PngOptimizer::Background } else { PngOptimizer::Missing }
        }
        fn start_optimizing(&mut self, _png: &[u8], level: u8) {
            let mut h = self.0.borrow_mut();
            h.started.push(level);
            h.running = true;
        }
        fn optimizer_news(&mut self) -> Vec<OptimizerNews> {
            std::mem::take(&mut self.0.borrow_mut().news)
        }
        fn stop_optimizing(&mut self) {
            self.0.borrow_mut().running = false;
        }
        fn can_ask_where_to_save(&self) -> bool {
            !self.0.borrow().click_expired
        }
    }

    fn app(host: Host) -> (FireCraftApp, Rc<RefCell<Host>>) {
        let host = Rc::new(RefCell::new(host));
        (FireCraftApp::new(Box::new(Browser(host.clone()))), host)
    }

    fn file(name: &str, png_level: u8) -> ExportFile {
        ExportFile { name: name.to_owned(), bytes: vec![1, 2, 3], png_level }
    }

    fn frame(app: &mut FireCraftApp, host: &Rc<RefCell<Host>>, news: Vec<OptimizerNews>) {
        host.borrow_mut().news = news;
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| show(app, ui.ctx()));
        out.textures_delta.clear();
    }

    #[test]
    fn an_optimized_png_waits_for_its_save_button() {
        let (mut app, host) = app(Host { background: true, ..Host::default() });
        start(&mut app, vec![file("a.png", 2)], None);
        let step = PngStep { from: 0.3, to: 1.0 };
        frame(&mut app, &host, vec![OptimizerNews::Step { step, elapsed: 1.0 }]);
        save(&mut app);
        assert_eq!((host.borrow().started.as_slice(), host.borrow().saved.len()), (&[2][..], 0), "still working");
        frame(&mut app, &host, vec![OptimizerNews::Done(vec![9])]);
        assert!(host.borrow().saved.is_empty() && !host.borrow().running, "no save window without a click");
        // Cancel in the browser's window doesn't lose the work.
        host.borrow_mut().cancels = true;
        save(&mut app);
        assert!(app.exporting.is_some());
        save(&mut app);
        assert_eq!(host.borrow().saved, [("a.png".to_owned(), vec![9])]);
        assert!(app.exporting.is_none());
    }

    #[test]
    fn pages_are_optimized_one_after_another() {
        let (mut app, host) = app(Host { background: true, ..Host::default() });
        start(&mut app, vec![file("1.png", 3), file("2.gif", 0), file("3.png", 5)], Some("doc".to_owned()));
        frame(&mut app, &host, vec![OptimizerNews::Done(vec![7])]);
        assert_eq!(host.borrow().started, [3, 5]);
        frame(&mut app, &host, vec![OptimizerNews::Done(vec![8])]);
        save(&mut app);
        let files = [("1.png", vec![7]), ("2.gif", vec![1, 2, 3]), ("3.png", vec![8])].map(|(n, b)| (n.to_owned(), b));
        assert_eq!(host.borrow().saved, [("doc.zip".to_owned(), firecraft_io::export::zip(&files))]);
    }

    #[test]
    fn a_failed_optimizer_leaves_the_plain_file() {
        let (mut app, host) = app(Host { background: true, ..Host::default() });
        start(&mut app, vec![file("a.png", 2)], None);
        frame(&mut app, &host, vec![OptimizerNews::Failed("out of memory".to_owned())]);
        save(&mut app);
        assert_eq!(host.borrow().saved, [("a.png".to_owned(), vec![1, 2, 3])]);
    }

    #[test]
    fn cancel_and_a_new_export_stop_the_optimizer() {
        let (mut app, host) = app(Host { background: true, ..Host::default() });
        start(&mut app, vec![file("a.png", 2)], None);
        cancel(&mut app);
        assert!(app.exporting.is_none() && !host.borrow().running);
        start(&mut app, vec![file("a.png", 2)], None);
        start(&mut app, vec![file("b.gif", 0)], None);
        assert!(app.exporting.is_none() && !host.borrow().running);
        assert_eq!(host.borrow().saved, [("b.gif".to_owned(), vec![1, 2, 3])]);
    }

    /// Without an optimizer (the build for older browsers) a PNG is saved as it is, at once if the
    /// click that asked for it still counts.
    #[test]
    fn a_slow_export_gets_a_save_button() {
        let (mut app, host) = app(Host::default());
        start(&mut app, vec![file("a.png", 2)], None);
        assert_eq!((host.borrow().saved.len(), app.exporting.is_none()), (1, true));
        host.borrow_mut().click_expired = true;
        start(&mut app, vec![file("b.avif", 0)], None);
        assert_eq!((host.borrow().saved.len(), app.exporting.is_some()), (1, true));
        frame(&mut app, &host, Vec::new());
        save(&mut app);
        assert_eq!((host.borrow().saved.len(), app.exporting.is_none()), (2, true));
    }

    #[test]
    fn the_bar_only_goes_forward_and_waits_for_the_step_to_end() {
        let mut w = Work::new(0, 10.0);
        w.begin(PngStep { from: 0.25, to: 1.0 }, 2.0, 12.0);
        // A quarter took 2 seconds, so the rest should take 6.
        assert!((w.part(12.0) - 0.25).abs() < 1e-6);
        assert!((w.part(15.0) - 0.625).abs() < 1e-6);
        let parts: Vec<f32> = (0..200).map(|i| w.part(12.0 + f64::from(i) * 0.5)).collect();
        assert!(parts.is_sorted() && parts.iter().all(|p| *p <= 1.0));
        assert!(w.part(18.0) < 0.99);
    }
}
