//! File > Export under way, or waiting to be saved.
//!
//! The PNG optimizer, AVIF, animated GIFs, and other formats with large pictures can take a while, so they are
//! made in the background (`background.rs`), with a progress bar and Cancel. The dialog blocks nothing: what is
//! exported is the document as it was when the export began.
//!
//! On the desktop the system's file picker then opens by itself, with the dialog behind it saying how large
//! the file is; Cancel there gives the export up (the user's design, 2027-01-02).
//!
//! A browser opens its save window only right after a click or a key press (Chrome: within 5
//! seconds). So there the finished file waits for its own Save button, a new click. Other exports that took too
//! long get the button too.

use firecraft_io::export::{Content, ExportFile};

use crate::background::{Made, Making};
use crate::{FireCraftApp, Platform, SaveTarget, SlowExports, WorkFor};

pub(crate) struct Exporting {
    files: Vec<ExportFile>,
    /// File > Export Pages: the name for all the files together.
    group: Option<String>,
    /// The size of the files together before the PNG optimizer, of those known so far, and whether it was
    /// used at all.
    before: usize,
    optimized: bool,
    /// How many files there is work on, and how many of them are done.
    count: usize,
    done: usize,
    /// What it's working on; `None` once everything is ready to save.
    work: Option<Work>,
    /// Why the PNG optimizer didn't do its work. The files are saved without it.
    failed: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    picker: Picker,
}

/// The desktop: when to open the file picker.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct Picker {
    /// When the export began.
    began: Option<f64>,
    /// When the finished files were first shown, and the screen updates since.
    shown: Option<(f64, u32)>,
    /// The user was told that the files are ready, being in another program.
    called: bool,
    /// The files couldn't be written there. They wait for the Save button, to be saved elsewhere.
    unsaved: bool,
}

/// How long an export runs before its dialog comes up, in seconds: quick ones go by without.
#[cfg(not(target_arch = "wasm32"))]
const UNNOTICED: f64 = 0.3;
/// How long the dialog says the size before the file picker opens, which stops the app's drawing: time for it
/// to fade in, in seconds.
#[cfg(not(target_arch = "wasm32"))]
const FADING_IN: f64 = 0.2;

struct Work {
    /// The file's position in the list.
    file: usize,
    making: Making,
}

impl Exporting {
    fn new(files: Vec<ExportFile>, group: Option<String>) -> Self {
        let before = files.iter().map(|f| match &f.content {
            Content::Done(bytes) | Content::Png { bytes, .. } => bytes.len(),
            Content::Export(..) => 0,
        });
        let count = files.iter().filter(|f| unfinished(f)).count();
        let optimized = files.iter().any(|f| matches!(f.content, Content::Png { .. } | Content::Export(_, 1..)));
        let before = before.sum();
        Self {
            files,
            group,
            before,
            optimized,
            count,
            done: 0,
            work: None,
            failed: None,
            #[cfg(not(target_arch = "wasm32"))]
            picker: Picker::default(),
        }
    }

    /// Have the next file finished, if one is left.
    fn work_on_next(&mut self, platform: &mut dyn Platform, ctx: &egui::Context) {
        let next = self.files.iter().enumerate().find_map(|(file, f)| {
            let making = match &f.content {
                Content::Done(_) => return None,
                Content::Png { bytes, level } => Making::optimize(platform, WorkFor::Export, bytes, *level),
                #[cfg(not(target_arch = "wasm32"))]
                Content::Export(drawing, level) if platform.slow_exports() == SlowExports::Threads => {
                    Making::in_thread(WorkFor::Export, (**drawing).clone(), (*level, platform.png_optimizer()), ctx)
                }
                Content::Export(drawing, _) => Making::export(platform, WorkFor::Export, (**drawing).clone()),
            };
            Some(Work { file, making })
        });
        if next.is_none() {
            platform.stop_work(WorkFor::Export);
        }
        ctx.request_repaint();
        self.work = next;
    }

    /// Err: an export that can't be finished.
    fn take(&mut self, made: Made, platform: &mut dyn Platform, ctx: &egui::Context) -> Result<(), String> {
        #[cfg_attr(target_arch = "wasm32", expect(unused_mut))]
        let Some(mut work) = self.work.take() else { return Ok(()) };
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(e) = work.making.not_optimized() {
            self.failed = Some(e);
        }
        let bytes = match made {
            Made::Optimized(bytes) => bytes,
            Made::Encoded(e) => e.bytes,
            // (Trying it again here would fail too.)
            Made::Failed(e) if platform.slow_exports() == SlowExports::Threads => return Err(e),
            Made::Failed(e) => {
                platform.stop_work(WorkFor::Export);
                // (Other files are then made here: the app waits for it, but they get exported.)
                self.failed = self.files.iter().any(|f| matches!(f.content, Content::Png { .. })).then_some(e);
                return finish(&mut self.files, Content::finish_plain).map_err(|e| e.to_string());
            }
        };
        if let Some(f) = self.files.get_mut(work.file) {
            if matches!(f.content, Content::Export(..)) {
                self.before += work.making.before().unwrap_or(bytes.len());
            }
            f.content = Content::Done(bytes);
        }
        self.done += 1;
        self.work_on_next(platform, ctx);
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
        SlowExports::Background | SlowExports::Threads => Ok(()),
        SlowExports::WithoutOptimizer => finish(&mut files, Content::finish_plain),
    };
    if let Err(e) = finished {
        return failed(app, &e.to_string());
    }
    let e = Exporting::new(files, group);
    if e.count > 0 || app.platform.slow_exports() == SlowExports::Threads {
        // (`show` begins with it, in this screen update.)
        app.exporting = Some(e);
    } else if app.platform.can_ask_where_to_save() {
        let status = e.save(&mut *app.platform);
        app.save_status(SaveTarget::Export, status);
    } else {
        app.exporting = Some(e);
    }
}

fn failed(app: &mut FireCraftApp, e: &str) {
    app.error(crate::i18n::trf("Export failed: {error}", &[("error", e)]));
}

/// The desktop: ask where to save it, and write it. Cancel gives it up.
#[cfg(not(target_arch = "wasm32"))]
fn pick_and_save(app: &mut FireCraftApp) {
    let Some(mut e) = app.exporting.take() else { return };
    let status = e.save(&mut *app.platform);
    if matches!(status, crate::SaveStatus::Failed(_)) {
        e.picker.unsaved = true;
        app.exporting = Some(e);
    }
    app.save_status(SaveTarget::Export, status);
}

/// The Save button. The export stays until it's saved: after Cancel in the browser's window too.
fn save(app: &mut FireCraftApp) {
    #[cfg(not(target_arch = "wasm32"))]
    if app.platform.slow_exports() == SlowExports::Threads {
        return pick_and_save(app);
    }
    if let Some(e) = app.exporting.as_ref().filter(|e| e.work.is_none() && app.pending_save.is_none()) {
        let status = e.save(&mut *app.platform);
        app.save_status(SaveTarget::Export, status);
    }
}

fn cancel(app: &mut FireCraftApp) {
    if let Some(work) = app.exporting.take().and_then(|e| e.work) {
        work.making.stop(&mut *app.platform);
    }
    app.platform.stop_work(WorkFor::Export);
}

/// Whether the user is in another program. (Not if there is a click or a key press here: a system without a
/// window manager may not say who has the focus.)
#[cfg(not(target_arch = "wasm32"))]
fn elsewhere(ctx: &egui::Context) -> bool {
    ctx.input(|i| {
        let used = |e: &egui::Event| matches!(e, egui::Event::PointerButton { .. } | egui::Event::Key { .. });
        i.viewport().focused == Some(false) && !i.events.iter().any(used)
    })
}

/// Take in what the work in the background has to say, and go on with the next file. Call once per frame, and
/// while the window is minimized or hidden.
#[cfg_attr(target_arch = "wasm32", expect(clippy::needless_return))]
pub(crate) fn update(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(e) = &mut app.exporting else { return };
    if e.work.is_none() && e.files.iter().any(unfinished) {
        e.work_on_next(&mut *app.platform, ctx);
    }
    if let Some(made) = e.work.as_mut().and_then(|w| w.making.poll(&mut *app.platform, ctx))
        && let Err(error) = e.take(made, &mut *app.platform, ctx)
    {
        app.exporting = None;
        return failed(app, &error);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if e.work.is_none() && app.platform.slow_exports() == SlowExports::Threads && !e.picker.called && elsewhere(ctx) {
        // The taskbar button flashes.
        e.picker.called = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
    }
}

/// The dialog. Call once per frame, after [`update`].
pub(crate) fn show(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(e) = &mut app.exporting else { return };
    let now = ctx.input(|i| i.time);
    #[cfg(not(target_arch = "wasm32"))]
    let picks = app.platform.slow_exports() == SlowExports::Threads && !e.picker.unsaved;
    #[cfg(target_arch = "wasm32")]
    let picks = false;
    #[cfg(not(target_arch = "wasm32"))]
    if picks {
        let began = *e.picker.began.get_or_insert(now);
        if e.work.is_some() && now - began < UNNOTICED {
            return;
        }
        if e.work.is_none() {
            let (since, updates) = e.picker.shown.get_or_insert((now, 0));
            *updates += 1;
            ctx.request_repaint();
            // Not in the middle of a brush stroke, under another question, or behind another program's windows
            // (Windows lets no program bring up a window over the one in use).
            let busy = ctx.input(|i| i.pointer.any_down()) || app.closing.is_some() || elsewhere(ctx);
            if *updates > 3 && now - *since >= FADING_IN && !busy {
                return pick_and_save(app);
            }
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
                let png = file.is_some_and(|f| matches!(f.content, Content::Png { .. } | Content::Export(_, 1..)));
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
                    ui.weak(match e.optimized.then(|| crate::canvas::file_size(e.before)) {
                        Some(before) => {
                            let args = [("before", before.as_str()), ("after", after.as_str())];
                            crate::i18n::trf("Optimized from {before} to {after}.", &args)
                        }
                        None => after,
                    });
                }
            }
            // (With the file picker open nothing here can be clicked.)
            if picks && e.work.is_none() {
                return;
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

    /// As in a screen update.
    fn show(app: &mut FireCraftApp, ctx: &egui::Context) {
        update(app, ctx);
        super::show(app, ctx);
    }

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
        let content = Content::Export(Box::new(Drawing::new(&doc, &s, false).unwrap()), 0);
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

    /// A desktop: what its file picker answers, and what was written.
    #[derive(Default)]
    struct Files {
        answers: Vec<SaveStatus>,
        asked: Vec<(String, usize)>,
    }

    struct Desktop(Rc<RefCell<Files>>);

    impl Platform for Desktop {
        fn open_file(&mut self) -> Option<(String, Vec<u8>)> {
            None
        }
        fn save_file(&mut self, name: &str, bytes: &[u8]) -> SaveStatus {
            let mut f = self.0.borrow_mut();
            f.asked.push((name.to_owned(), bytes.len()));
            f.answers.pop().unwrap_or_else(|| SaveStatus::Saved(name.to_owned()))
        }
    }

    /// Of a window: in use or not, and minimized or not.
    fn window(focused: bool, minimized: bool, time: f64) -> egui::RawInput {
        let info = egui::ViewportInfo { focused: Some(focused), minimized: Some(minimized), ..Default::default() };
        let viewports = std::iter::once((egui::ViewportId::ROOT, info)).collect();
        egui::RawInput { time: Some(time), focused, viewports, ..Default::default() }
    }

    fn calls(commands: &[egui::ViewportCommand]) -> usize {
        commands.iter().filter(|c| matches!(c, egui::ViewportCommand::RequestUserAttention(_))).count()
    }

    /// The file is ready while the user is in another program: the taskbar button flashes once, and the file
    /// picker waits for them to come back.
    #[test]
    fn the_file_picker_waits_for_the_user() {
        let (mut app, files) = desktop(Vec::new());
        start(&mut app, vec![png(2).0], None);
        let ctx = egui::Context::default();
        let (mut called, mut since_ready) = (0, 0);
        for k in 0..2000 {
            let mut out = ctx.run_ui(window(false, false, f64::from(k) * 0.05), |ui| show(&mut app, ui.ctx()));
            out.textures_delta.clear();
            called += calls(&out.viewport_output[&egui::ViewportId::ROOT].commands);
            since_ready += usize::from(app.exporting.as_ref().is_some_and(|e| e.work.is_none()));
            if since_ready > 20 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(since_ready > 20 && called == 1, "{since_ready} {called}");
        assert!(files.borrow().asked.is_empty());
        let mut out = ctx.run_ui(window(true, false, 200.0), |ui| show(&mut app, ui.ctx()));
        out.textures_delta.clear();
        assert!(files.borrow().asked.len() == 1 && app.exporting.is_none());
    }

    /// With the window minimized only `FireCraftApp::logic` runs: all pages get done.
    #[test]
    fn an_export_goes_on_while_minimized() {
        let (mut app, files) = desktop(Vec::new());
        start(&mut app, vec![png(2).0, avif(), png(3).0], Some("doc".to_owned()));
        let ctx = egui::Context::default();
        let mut called = 0;
        for _ in 0..2000 {
            let out = ctx.run_logic(&window(false, true, 1.0), |ctx| app.logic(ctx));
            called += out.viewport_commands.get(&egui::ViewportId::ROOT).map_or(0, |c| calls(c));
            if called > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.exporting.as_ref().is_some_and(|e| e.done == 3 && e.work.is_none()) && called == 1);
        assert!(files.borrow().asked.is_empty());
    }

    /// Screen updates every 50 ms until the file picker was open so many times. Whether the progress bar and the
    /// size were shown.
    fn until_asked(app: &mut FireCraftApp, files: &Rc<RefCell<Files>>, times: usize) -> (bool, bool) {
        let ctx = egui::Context::default();
        let mut shown = (false, false);
        for k in 0..2000 {
            let input = egui::RawInput { time: Some(f64::from(k) * 0.05), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| show(app, ui.ctx()));
            out.textures_delta.clear();
            if files.borrow().asked.len() == times {
                return shown;
            }
            let e = app.exporting.as_ref().expect("under way");
            (shown.0, shown.1) = (shown.0 || e.work.is_some(), shown.1 || e.picker.shown.is_some());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("no file picker");
    }

    fn desktop(answers: Vec<SaveStatus>) -> (FireCraftApp, Rc<RefCell<Files>>) {
        let files = Rc::new(RefCell::new(Files { answers, ..Files::default() }));
        (FireCraftApp::new(Box::new(Desktop(files.clone()))), files)
    }

    fn png(level: u8) -> (ExportFile, usize, usize) {
        let mut doc = Document::new(300, 200, 72.0, Some(firecraft_raster::Rgba::new(200, 0, 0, 255)));
        (doc.export.format, doc.export.png_optimize) = (ExportFormat::Png32, 0);
        let plain = firecraft_io::export::export_file(&doc, &doc.export).unwrap().len();
        doc.export.png_optimize = level;
        let optimized = firecraft_io::export::export_file(&doc, &doc.export).unwrap().len();
        (ExportFile::new("a.png".to_owned(), &doc, &doc.export).unwrap(), plain, optimized)
    }

    /// The size is shown before the file picker opens by itself, and Cancel there ends the export.
    #[test]
    fn the_desktop_asks_by_itself_once_the_file_is_done() {
        let (mut app, files) = desktop(vec![SaveStatus::Cancelled]);
        let (file, plain, optimized) = png(2);
        assert!(optimized < plain);
        start(&mut app, vec![file.clone()], None);
        assert!(until_asked(&mut app, &files, 1).1);
        assert!(app.exporting.is_none(), "given up");
        start(&mut app, vec![file], None);
        until_asked(&mut app, &files, 2);
        assert!(app.exporting.is_none(), "saved");
        assert_eq!(files.borrow().asked, vec![("a.png".to_owned(), optimized); 2]);
        // What takes no time as well.
        start(&mut app, vec![self::file("b.gif", 0)], None);
        assert_eq!(until_asked(&mut app, &files, 3), (false, true));
    }

    #[test]
    fn the_desktop_keeps_a_file_it_couldnt_write() {
        let (mut app, files) = desktop(vec![SaveStatus::Failed("the disk is full".to_owned())]);
        start(&mut app, vec![avif(), png(3).0], Some("doc".to_owned()));
        until_asked(&mut app, &files, 1);
        assert!(app.exporting.as_ref().is_some_and(|e| e.picker.unsaved && e.done == 2 && e.before > e.size()));
        // (Not asked again by itself.)
        for _ in 0..10 {
            let mut out = egui::Context::default().run_ui(egui::RawInput::default(), |ui| show(&mut app, ui.ctx()));
            out.textures_delta.clear();
        }
        assert_eq!(files.borrow().asked.len(), 1);
        save(&mut app);
        assert!(app.exporting.is_none() && files.borrow().asked.iter().all(|(n, _)| n == "doc.zip"));
    }

    #[test]
    fn the_desktops_export_can_be_cancelled() {
        let (mut app, files) = desktop(Vec::new());
        start(&mut app, vec![png(7).0], None);
        let mut out = egui::Context::default().run_ui(egui::RawInput::default(), |ui| show(&mut app, ui.ctx()));
        out.textures_delta.clear();
        assert!(app.exporting.as_ref().is_some_and(|e| e.work.is_some()));
        cancel(&mut app);
        assert!(app.exporting.is_none() && files.borrow().asked.is_empty());
    }
}
