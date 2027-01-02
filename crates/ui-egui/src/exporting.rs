//! An export the browser version is working on, or that waits to be saved.
//!
//! A browser opens its save window only right after a click or a key press (Chrome: within 5
//! seconds), and the PNG optimizer and AVIF can take longer than that. So there they run in the background,
//! with a progress bar and Cancel, and the finished file waits for its own Save button, a new click.
//! Other exports that took too long get the button too. The dialog blocks nothing: what is exported
//! is the document as it was when the export began.
//!
//! The desktop version does it all at once and then asks for the file name.

use firecraft_io::export::{Content, ExportFile, ExportStep};

use crate::{FireCraftApp, Platform, SaveTarget, SlowExports, WorkNews};

pub(crate) struct Exporting {
    files: Vec<ExportFile>,
    /// File > Export Pages: the name for all the files together.
    group: Option<String>,
    /// The size of the files together before the PNG optimizer, if that's what they are for.
    before: Option<usize>,
    /// How many files there is work on, and how many of them are done.
    count: usize,
    done: usize,
    /// What it's working on; `None` once everything is ready to save.
    work: Option<Work>,
    /// Why the PNG optimizer didn't do its work. The files are saved without it.
    failed: Option<String>,
}

struct Work {
    /// The file's position in the list.
    file: usize,
    step: ExportStep,
    /// How long the step is expected to take, and when it began (egui's time), in seconds.
    expected: f64,
    since: f64,
}

/// What a whole file is expected to take before anything is known of it, in seconds.
const FIRST_GUESS: f64 = 4.0;

impl Work {
    fn new(file: usize, now: f64) -> Self {
        Self { file, step: ExportStep { from: 0.0, to: 0.0 }, expected: 1.0, since: now }
    }

    /// A step that began `elapsed` seconds into the file: what was done by then says how long it takes.
    fn begin(&mut self, step: ExportStep, elapsed: f64, now: f64) {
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
        let before = files.iter().map(|f| match &f.content {
            Content::Done(bytes) | Content::Png { bytes, .. } => Some(bytes.len()),
            Content::Avif { .. } => None,
        });
        let count = files.iter().filter(|f| unfinished(f)).count();
        let png = files.iter().any(|f| matches!(f.content, Content::Png { .. }));
        Self { before: before.sum::<Option<usize>>().filter(|_| png), files, group, count, done: 0, work: None, failed: None }
    }

    /// Have the next file finished, if one is left.
    fn work_on_next(&mut self, platform: &mut dyn Platform, now: f64) {
        let next = self.files.iter().position(unfinished);
        self.work = next.map(|i| Work::new(i, now));
        match next.and_then(|i| self.files.get(i)) {
            Some(f) => platform.start_work(&f.content),
            None => platform.stop_work(),
        }
    }

    /// Err: an export that can't be finished.
    fn take(&mut self, news: WorkNews, platform: &mut dyn Platform, now: f64) -> Result<(), firecraft_io::Error> {
        let Some(work) = &mut self.work else { return Ok(()) };
        match news {
            WorkNews::Step { step, elapsed } => work.begin(step, elapsed, now),
            WorkNews::Done(bytes) => {
                if let Some(f) = self.files.get_mut(work.file) {
                    f.content = Content::Done(bytes);
                }
                self.done += 1;
                self.work_on_next(platform, now);
            }
            WorkNews::Failed(e) => {
                platform.stop_work();
                self.work = None;
                // (AVIF files are then encoded here: the app waits for it, but they get exported.)
                self.failed = self.files.iter().any(|f| matches!(f.content, Content::Png { .. })).then_some(e);
                finish(&mut self.files, Content::finish_plain)?;
            }
        }
        Ok(())
    }

    fn name(&self) -> String {
        match (&self.group, self.files.first()) {
            (Some(group), _) => format!("{group}.zip"),
            (None, first) => first.map(|f| f.name.clone()).unwrap_or_default(),
        }
    }

    /// The size of the finished files together.
    fn size(&self) -> usize {
        self.files.iter().filter_map(|f| f.bytes()).map(<[u8]>::len).sum()
    }

    fn save(&self, platform: &mut dyn Platform) -> crate::SaveStatus {
        let mut files = self.files.iter().filter_map(|f| Some((&f.name, f.bytes()?)));
        match (&self.group, files.next()) {
            (Some(group), first) => {
                let files: Vec<(String, Vec<u8>)> = first.into_iter().chain(files).map(|(n, b)| (n.clone(), b.to_vec())).collect();
                platform.export_files(group, &files)
            }
            (None, Some((name, bytes))) => platform.export_file(name, bytes),
            (None, None) => crate::SaveStatus::Cancelled,
        }
    }
}

fn unfinished(f: &ExportFile) -> bool {
    f.bytes().is_none()
}

/// Finish what's left of `files`, now.
fn finish(files: &mut [ExportFile], how: fn(Content) -> Result<Vec<u8>, firecraft_io::Error>) -> Result<(), firecraft_io::Error> {
    for f in files.iter_mut().filter(|f| unfinished(f)) {
        f.content = Content::Done(how(std::mem::replace(&mut f.content, Content::Done(Vec::new())))?);
    }
    Ok(())
}

/// Export `files`: do the slow part of it, then ask where to save them. `group`: the name for them
/// together (File > Export Pages). It takes the place of an export still waiting.
pub(crate) fn start(app: &mut FireCraftApp, mut files: Vec<ExportFile>, group: Option<String>) {
    cancel(app);
    let finished = match app.platform.slow_exports() {
        SlowExports::Background => Ok(()),
        // (The browser version leaves the optimizer out of the app: its worker has it.)
        #[cfg(not(target_arch = "wasm32"))]
        SlowExports::Direct => finish(&mut files, Content::finish),
        _ => finish(&mut files, Content::finish_plain),
    };
    if let Err(e) = finished {
        return failed(app, &e);
    }
    let mut e = Exporting::new(files, group);
    if e.count > 0 {
        e.work_on_next(&mut *app.platform, 0.0);
        app.exporting = Some(e);
    } else if app.platform.can_ask_where_to_save() {
        let status = e.save(&mut *app.platform);
        app.save_status(SaveTarget::Export, status);
    } else {
        app.exporting = Some(e);
    }
}

fn failed(app: &mut FireCraftApp, e: &firecraft_io::Error) {
    app.error(crate::i18n::trf("Export failed: {error}", &[("error", &e.to_string())]));
}

/// The Save button. The export stays until it's saved: after Cancel in the browser's window too.
fn save(app: &mut FireCraftApp) {
    if let Some(e) = app.exporting.as_ref().filter(|e| e.work.is_none() && app.pending_save.is_none()) {
        let status = e.save(&mut *app.platform);
        app.save_status(SaveTarget::Export, status);
    }
}

fn cancel(app: &mut FireCraftApp) {
    app.platform.stop_work();
    app.exporting = None;
}

/// The dialog, and what the work in the background has to say. Call once per frame.
pub(crate) fn show(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(e) = &mut app.exporting else { return };
    let now = ctx.input(|i| i.time);
    for news in app.platform.work_news() {
        if let Err(error) = e.take(news, &mut *app.platform, now) {
            app.exporting = None;
            return failed(app, &error);
        }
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
                let file = e.files.get(work.file);
                let name = file.map_or("", |f| f.name.as_str());
                let png = file.is_some_and(|f| matches!(f.content, Content::Png { .. }));
                let (number, count) = ((e.done + 1).to_string(), e.count.to_string());
                let args = [("name", name), ("number", number.as_str()), ("count", count.as_str())];
                ui.label(match (png, e.count > 1) {
                    (true, false) => crate::i18n::trf("Optimizing {name}...", &args),
                    (true, true) => crate::i18n::trf("Optimizing {name} ({number} of {count})...", &args),
                    (false, false) => crate::i18n::trf("Exporting {name}...", &args),
                    (false, true) => crate::i18n::trf("Exporting {name} ({number} of {count})...", &args),
                });
                let part = (e.done as f32 + work.part(now)) / e.count.max(1) as f32;
                ui.add(egui::ProgressBar::new(part).desired_width(WIDTH).show_percentage());
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            } else {
                ui.label(crate::i18n::trf("{name} is ready to save.", &[("name", &e.name())]));
                if let Some(error) = &e.failed {
                    let text = crate::i18n::trf("The PNG optimizer stopped, so this isn't fully optimized: {error}", &[("error", error)]);
                    ui.colored_label(crate::theme::pal().error, text);
                } else {
                    let after = crate::canvas::file_size(e.size());
                    ui.weak(match e.before.map(crate::canvas::file_size) {
                        Some(before) => {
                            let args = [("before", before.as_str()), ("after", after.as_str())];
                            crate::i18n::trf("Optimized from {before} to {after}.", &args)
                        }
                        None => after,
                    });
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
        news: Vec<WorkNews>,
        /// The PNG levels (0: AVIF).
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
        fn slow_exports(&self) -> SlowExports {
            if self.0.borrow().background { SlowExports::Background } else { SlowExports::WithoutOptimizer }
        }
        fn start_work(&mut self, content: &Content) {
            let mut h = self.0.borrow_mut();
            h.started.push(if let Content::Png { level, .. } = content { *level } else { 0 });
            h.running = true;
        }
        fn work_news(&mut self) -> Vec<WorkNews> {
            std::mem::take(&mut self.0.borrow_mut().news)
        }
        fn stop_work(&mut self) {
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
        let bytes = vec![1, 2, 3];
        let content = if png_level > 0 { Content::Png { bytes, level: png_level } } else { Content::Done(bytes) };
        ExportFile { name: name.to_owned(), content }
    }

    fn avif() -> ExportFile {
        let picture = firecraft_raster::RgbaImage::new(20, 10, firecraft_raster::Rgba::new(200, 0, 0, 255));
        ExportFile { name: "a.avif".to_owned(), content: Content::Avif { picture, quality: 80, alpha_quality: 80 } }
    }

    fn frame(app: &mut FireCraftApp, host: &Rc<RefCell<Host>>, news: Vec<WorkNews>) {
        host.borrow_mut().news = news;
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| show(app, ui.ctx()));
        out.textures_delta.clear();
    }

    #[test]
    fn an_optimized_png_waits_for_its_save_button() {
        let (mut app, host) = app(Host { background: true, ..Host::default() });
        start(&mut app, vec![file("a.png", 2)], None);
        let step = ExportStep { from: 0.3, to: 1.0 };
        frame(&mut app, &host, vec![WorkNews::Step { step, elapsed: 1.0 }]);
        save(&mut app);
        assert_eq!((host.borrow().started.as_slice(), host.borrow().saved.len()), (&[2][..], 0), "still working");
        frame(&mut app, &host, vec![WorkNews::Done(vec![9])]);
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
        frame(&mut app, &host, vec![WorkNews::Done(vec![7])]);
        assert_eq!(host.borrow().started, [3, 5]);
        frame(&mut app, &host, vec![WorkNews::Done(vec![8])]);
        save(&mut app);
        let files = [("1.png", vec![7]), ("2.gif", vec![1, 2, 3]), ("3.png", vec![8])].map(|(n, b)| (n.to_owned(), b));
        assert_eq!(host.borrow().saved, [("doc.zip".to_owned(), firecraft_io::export::zip(&files))]);
    }

    #[test]
    fn a_failed_optimizer_leaves_the_plain_file() {
        let (mut app, host) = app(Host { background: true, ..Host::default() });
        start(&mut app, vec![file("a.png", 2)], None);
        frame(&mut app, &host, vec![WorkNews::Failed("out of memory".to_owned())]);
        save(&mut app);
        assert_eq!(host.borrow().saved, [("a.png".to_owned(), vec![1, 2, 3])]);
    }

    #[test]
    fn avif_is_encoded_in_the_background_or_else_here() {
        let (mut app, host) = app(Host { background: true, ..Host::default() });
        start(&mut app, vec![avif()], None);
        assert_eq!(host.borrow().started, [0]);
        frame(&mut app, &host, vec![WorkNews::Done(vec![5])]);
        save(&mut app);
        assert_eq!(host.borrow().saved, [("a.avif".to_owned(), vec![5])]);
        // The worker fails, or there's none (older browsers): a real file all the same.
        start(&mut app, vec![avif()], None);
        frame(&mut app, &host, vec![WorkNews::Failed("not found".to_owned())]);
        assert!(app.exporting.as_ref().is_some_and(|e| e.failed.is_none()));
        save(&mut app);
        host.borrow_mut().background = false;
        start(&mut app, vec![avif()], None);
        let host = host.borrow();
        assert!(host.saved.len() == 3 && host.saved.iter().skip(1).all(|(_, b)| b.get(4..12) == Some(&b"ftypavif"[..])));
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
        start(&mut app, vec![file("b.webp", 0)], None);
        assert_eq!((host.borrow().saved.len(), app.exporting.is_some()), (1, true));
        frame(&mut app, &host, Vec::new());
        save(&mut app);
        assert_eq!((host.borrow().saved.len(), app.exporting.is_none()), (2, true));
    }

    #[test]
    fn the_bar_only_goes_forward_and_waits_for_the_step_to_end() {
        let mut w = Work::new(0, 10.0);
        w.begin(ExportStep { from: 0.25, to: 1.0 }, 2.0, 12.0);
        // A quarter took 2 seconds, so the rest should take 6.
        assert!((w.part(12.0) - 0.25).abs() < 1e-6);
        assert!((w.part(15.0) - 0.625).abs() < 1e-6);
        let parts: Vec<f32> = (0..200).map(|i| w.part(12.0 + f64::from(i) * 0.5)).collect();
        assert!(parts.is_sorted() && parts.iter().all(|p| *p <= 1.0));
        assert!(w.part(18.0) < 0.99);
    }
}
