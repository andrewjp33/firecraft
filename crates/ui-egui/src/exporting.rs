//! An export the browser version is working on, or that waits to be saved.
//!
//! A browser opens its save window only right after a click or a key press (Chrome: within 5
//! seconds), and the PNG optimizer, AVIF, animated GIFs, and other formats with large pictures can take longer
//! than that. So there they are made in the background (`background.rs`), with a progress bar and Cancel,
//! and the finished file waits for its own Save button, a new click.
//! Other exports that took too long get the button too. The dialog blocks nothing: what is exported
//! is the document as it was when the export began.
//!
//! The desktop version does it all at once and then asks for the file name.

use firecraft_io::export::{Content, ExportFile};

use crate::background::{Made, Making};
use crate::{FireCraftApp, Platform, SaveTarget, SlowExports, WorkFor};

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
    making: Making,
}

impl Exporting {
    fn new(files: Vec<ExportFile>, group: Option<String>) -> Self {
        let before = files.iter().map(|f| match &f.content {
            Content::Done(bytes) | Content::Png { bytes, .. } => Some(bytes.len()),
            Content::Export(_) => None,
        });
        let count = files.iter().filter(|f| unfinished(f)).count();
        let png = files.iter().any(|f| matches!(f.content, Content::Png { .. }));
        Self { before: before.sum::<Option<usize>>().filter(|_| png), files, group, count, done: 0, work: None, failed: None }
    }

    /// Have the next file finished, if one is left.
    fn work_on_next(&mut self, platform: &mut dyn Platform) {
        let next = self.files.iter().enumerate().find_map(|(file, f)| {
            let making = match &f.content {
                Content::Done(_) => return None,
                Content::Png { bytes, level } => Making::optimize(platform, WorkFor::Export, bytes, *level),
                Content::Export(drawing) => Making::export(platform, WorkFor::Export, (**drawing).clone()),
            };
            Some(Work { file, making })
        });
        if next.is_none() {
            platform.stop_work(WorkFor::Export);
        }
        self.work = next;
    }

    /// Err: an export that can't be finished.
    fn take(&mut self, made: Made, platform: &mut dyn Platform) -> Result<(), firecraft_io::Error> {
        let Some(work) = self.work.take() else { return Ok(()) };
        let bytes = match made {
            Made::Optimized(bytes) => bytes,
            Made::Encoded(e) => e.bytes,
            Made::Failed(e) => {
                platform.stop_work(WorkFor::Export);
                // (Other files are then made here: the app waits for it, but they get exported.)
                self.failed = self.files.iter().any(|f| matches!(f.content, Content::Png { .. })).then_some(e);
                return finish(&mut self.files, Content::finish_plain);
            }
        };
        if let Some(f) = self.files.get_mut(work.file) {
            f.content = Content::Done(bytes);
        }
        self.done += 1;
        self.work_on_next(platform);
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
        e.work_on_next(&mut *app.platform);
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
    app.platform.stop_work(WorkFor::Export);
    app.exporting = None;
}

/// The dialog, and what the work in the background has to say. Call once per frame.
pub(crate) fn show(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(e) = &mut app.exporting else { return };
    let now = ctx.input(|i| i.time);
    if let Some(made) = e.work.as_mut().and_then(|w| w.making.poll(&mut *app.platform, ctx))
        && let Err(error) = e.take(made, &mut *app.platform)
    {
        app.exporting = None;
        return failed(app, &error);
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
                let part = (e.done as f32 + work.making.part(now)) / e.count.max(1) as f32;
                // (The percentage beside the bar, as in the Preview tab: inside, its white text can't be read
                // on a light bar until the filled part is behind it.)
                ui.horizontal(|ui| {
                    crate::theme::progress_bar(ui, egui::ProgressBar::new(part).desired_width(WIDTH - 40.0));
                    ui.label(format!("{:.0}%", part * 100.0));
                });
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
    use crate::{SaveStatus, Task, WorkNews};
    use firecraft_doc::{Document, ExportFormat, ExportSettings};
    use firecraft_io::export::{Drawing, ExportStep};
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A browser: what it was asked, and its answers.
    #[derive(Default)]
    struct Host {
        background: bool,
        click_expired: bool,
        news: Vec<WorkNews>,
        /// The PNG levels (0: another export).
        started: Vec<u8>,
        pictures: usize,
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
        fn start_work(&mut self, _: WorkFor, task: Task<'_>) {
            let mut h = self.0.borrow_mut();
            match task {
                Task::Optimize { level, .. } => h.started.push(level),
                Task::Encode(_) => h.started.push(0),
                Task::Picture(_) => h.pictures += 1,
            }
            h.running = true;
        }
        fn work_news(&mut self, _: WorkFor) -> Vec<WorkNews> {
            std::mem::take(&mut self.0.borrow_mut().news)
        }
        fn stop_work(&mut self, _: WorkFor) {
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
        let doc = Document::new(20, 10, 72.0, Some(firecraft_raster::Rgba::new(200, 0, 0, 255)));
        let s = ExportSettings { format: ExportFormat::Avif, ..ExportSettings::default() };
        let content = Content::Export(Box::new(Drawing::new(&doc, &s, false).unwrap()));
        ExportFile { name: "a.avif".to_owned(), content }
    }

    fn encoded(bytes: Vec<u8>) -> WorkNews {
        let doc = Document::new(1, 1, 72.0, None);
        let e = firecraft_io::export::export(&doc, &doc.export).unwrap();
        WorkNews::Encoded(Box::new(firecraft_io::export::Exported { bytes, ..e }))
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
        frame(&mut app, &host, vec![WorkNews::Optimized(vec![9])]);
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
        frame(&mut app, &host, vec![WorkNews::Optimized(vec![7])]);
        assert_eq!(host.borrow().started, [3, 5]);
        frame(&mut app, &host, vec![WorkNews::Optimized(vec![8])]);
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
        frame(&mut app, &host, Vec::new());
        assert_eq!((host.borrow().started.as_slice(), host.borrow().pictures), (&[0][..], 1));
        frame(&mut app, &host, vec![encoded(vec![5])]);
        save(&mut app);
        assert_eq!(host.borrow().saved, [("a.avif".to_owned(), vec![5])]);
        // The worker fails, or there's none (older browsers): a real file all the same.
        start(&mut app, vec![avif()], None);
        frame(&mut app, &host, Vec::new());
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
}
