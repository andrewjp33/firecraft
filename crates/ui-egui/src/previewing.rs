//! The Preview tab's slow exports, made in the background: the tab shows the last one (or the document)
//! until then, and the document window's status bar how far it is. Quick ones are made at once
//! ([`crate::canvas::refresh_optimized`]).

use firecraft_io::export::Drawing;

use crate::background::{Ending, Made, Making};
use crate::canvas::{Optimized, OptimizeKey, optimize_key};
use crate::{FireCraftApp, SlowExports, WorkFor};

#[derive(Default)]
pub(crate) struct Previewing {
    /// One at a time; other documents' wait.
    current: Option<Current>,
    /// The one given up before.
    ending: Ending,
    /// The next one waits: for that one's end, or for the mouse button to be let go.
    waiting: Option<u64>,
}

struct Current {
    doc: u64,
    /// What it's made of: after any change to that it's given up.
    key: OptimizeKey,
    frame: usize,
    making: Making,
}

impl Previewing {
    /// How far the document's preview is, if one is being made or about to be.
    pub fn part(&self, doc: u64, now: f64) -> Option<f32> {
        let making = self.current.as_ref().filter(|c| c.doc == doc).map(|c| c.making.part(now));
        making.or((self.waiting == Some(doc)).then_some(0.0))
    }
}

/// The Original tab was clicked: give up the document's preview, if one is being made.
pub(crate) fn cancel(app: &mut FireCraftApp, doc: u64) {
    if let Some(c) = app.previewing.current.take_if(|c| c.doc == doc) {
        app.previewing.ending = c.making.stop(&mut *app.platform);
    }
    app.previewing.waiting.take_if(|w| *w == doc);
    if let Some(v) = app.views.get_mut(&doc) {
        v.wants_preview = false;
    }
}

/// Whether previews can be made in the background.
pub(crate) fn possible(app: &FireCraftApp) -> bool {
    match app.platform.slow_exports() {
        SlowExports::Direct => cfg!(not(target_arch = "wasm32")),
        SlowExports::Background => true,
        SlowExports::WithoutOptimizer => false,
    }
}

/// Go on with the preview being made, or begin one. Call once per frame, before the documents are drawn.
pub(crate) fn update(app: &mut FireCraftApp, ctx: &egui::Context) {
    app.previewing.waiting = None;
    if let Some(mut c) = app.previewing.current.take() {
        let doc = app.session.docs.iter().find(|d| d.id == c.doc).filter(|d| optimize_key(d) == c.key);
        if let Some(d) = doc {
            match c.making.poll(&mut *app.platform, ctx) {
                None => {
                    app.previewing.current = Some(c);
                    return;
                }
                Some(made) => {
                    c.making.stop(&mut *app.platform);
                    let made = match made {
                        Made::Encoded(e) => Ok(*e),
                        // Either the document can't be exported, or the browser couldn't run the
                        // worker: made here, it's the reason or the preview.
                        _ => firecraft_io::export::export(&d.doc, &d.doc.export),
                    };
                    let view = app.views.entry(c.doc).or_default();
                    view.optimized = Some(Optimized::new(d, c.key, c.frame, made, ctx));
                    view.wants_preview = false;
                }
            }
        } else {
            app.previewing.ending = c.making.stop(&mut *app.platform);
            // (Edited in the Original tab: not made again before the Preview is opened.)
            if let Some(v) = app.views.get_mut(&c.doc).filter(|v| !v.preview) {
                v.wants_preview = false;
            }
        }
    }
    if possible(app) {
        begin(app, ctx);
    }
}

/// Begin the next preview to be made: the active document's, or another's.
fn begin(app: &mut FireCraftApp, ctx: &egui::Context) {
    let active = app.session.active_doc().map(|d| d.id);
    let held = ctx.input(|i| i.pointer.any_down());
    let waits = |d: &&firecraft_engine::DocState| {
        app.views.get(&d.id).is_some_and(|v| {
            v.wants_preview
                // (While a still export's frames play, each would be given up for the next.)
                && !(v.playing && d.doc.export.format != firecraft_doc::ExportFormat::AnimatedGif)
        })
    };
    let docs = || app.session.docs.iter().filter(waits);
    let Some(d) = docs().find(|d| Some(d.id) == active).or_else(|| docs().next()) else { return };
    // Not for every step of a slider's drag, only once the mouse button is up.
    if held || !app.previewing.ending.ended() {
        app.previewing.waiting = Some(d.id);
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        return;
    }
    let (doc, key, frame) = (d.id, optimize_key(d), d.doc.current_frame);
    let drawing = Drawing::new(&d.doc, &d.doc.export, true);
    let view = app.views.entry(doc).or_default();
    view.wants_preview = false;
    match drawing {
        Ok(drawing) => {
            #[cfg(not(target_arch = "wasm32"))]
            let making = if app.platform.slow_exports() == SlowExports::Direct {
                Making::in_thread(WorkFor::Preview, drawing, ctx)
            } else {
                Making::export(&mut *app.platform, WorkFor::Preview, drawing)
            };
            #[cfg(target_arch = "wasm32")]
            let making = Making::export(&mut *app.platform, WorkFor::Preview, drawing);
            app.previewing.current = Some(Current { doc, key, frame, making });
            ctx.request_repaint();
        }
        Err(e) => {
            if let Some(d) = app.session.docs.iter().find(|d| d.id == doc) {
                view.optimized = Some(Optimized::new(d, key, frame, Err(e), ctx));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Platform, SaveStatus, Task, WorkNews};
    use firecraft_doc::{Document, ExportFormat, Frame};
    use std::cell::RefCell;
    use std::rc::Rc;

    /// The browser's worker, which does its work once asked for the news a few times.
    #[derive(Default)]
    struct Worker {
        work: Option<firecraft_io::export::Encoding>,
        started: usize,
        asked: usize,
        broken: bool,
    }

    struct Host(Option<Rc<RefCell<Worker>>>);

    impl Platform for Host {
        fn open_file(&mut self) -> Option<(String, Vec<u8>)> {
            None
        }
        fn save_file(&mut self, _: &str, _: &[u8]) -> SaveStatus {
            SaveStatus::Cancelled
        }
        fn slow_exports(&self) -> SlowExports {
            if self.0.is_some() { SlowExports::Background } else { SlowExports::Direct }
        }
        fn start_work(&mut self, what: WorkFor, task: Task<'_>) {
            assert_eq!(what, WorkFor::Preview);
            let Some(w) = &self.0 else { return };
            let mut w = w.borrow_mut();
            match task {
                Task::Encode(plan) => {
                    w.work = Some(firecraft_io::export::Encoding::new(plan.clone()));
                    (w.started, w.asked) = (w.started + 1, 0);
                }
                Task::Picture(p) => w.work.as_mut().unwrap().add(p.clone(), &|_| true).unwrap(),
                Task::Optimize { .. } => panic!("no PNG here"),
            }
        }
        fn work_news(&mut self, _: WorkFor) -> Vec<WorkNews> {
            let Some(w) = &self.0 else { return Vec::new() };
            let mut w = w.borrow_mut();
            if w.broken && w.work.take().is_some() {
                return vec![WorkNews::Failed("not found".to_owned())];
            }
            let done = |work: firecraft_io::export::Encoding| {
                work.finish(&|_| true).map_or_else(|e| WorkNews::Failed(e.to_string()), |e| WorkNews::Encoded(Box::new(e)))
            };
            w.asked += 1;
            let all = w.asked > 10 && w.work.as_ref().is_some_and(|e| e.complete().is_some());
            w.work.take_if(|_| all).map(done).into_iter().collect()
        }
        fn stop_work(&mut self, _: WorkFor) {
            if let Some(w) = &self.0 {
                w.borrow_mut().work = None;
            }
        }
    }

    /// An animation that is slow to export, its Preview tab open.
    fn app(worker: Option<Rc<RefCell<Worker>>>) -> (FireCraftApp, u64) {
        let mut app = FireCraftApp::new(Box::new(Host(worker)));
        let mut doc = Document::new(600, 400, 72.0, Some(firecraft_raster::Rgba::new(200, 30, 30, 255)));
        doc.frames = (0..20).map(|_| Frame::default()).collect();
        (doc.export.format, doc.export.frame_palettes) = (ExportFormat::AnimatedGif, true);
        app.session.push(doc);
        let id = app.session.docs[0].id;
        app.views.entry(id).or_default().preview = true;
        (app, id)
    }

    /// A screen update: the preview's turn, then the document window's.
    fn frame(app: &mut FireCraftApp, ctx: &egui::Context) {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            update(app, ui.ctx());
            let background = possible(app);
            for d in &app.session.docs {
                let view = app.views.entry(d.id).or_default();
                if view.preview {
                    crate::canvas::refresh_optimized(view, d, background, ui.ctx());
                }
            }
        });
        out.textures_delta.clear();
    }

    fn done(app: &FireCraftApp, id: u64) -> bool {
        let d = app.session.docs.iter().find(|d| d.id == id).unwrap();
        crate::canvas::optimized_current(&app.views[&id], d)
    }

    fn until_done(app: &mut FireCraftApp, ctx: &egui::Context, id: u64) {
        for _ in 0..2000 {
            frame(app, ctx);
            if done(app, id) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("no preview");
    }

    #[test]
    fn a_slow_preview_is_made_in_the_background() {
        let worker = Rc::new(RefCell::new(Worker::default()));
        let ctx = egui::Context::default();
        let (mut app, id) = app(Some(worker.clone()));
        frame(&mut app, &ctx);
        frame(&mut app, &ctx);
        assert!(!done(&app, id) && app.previewing.part(id, 0.0).is_some());
        until_done(&mut app, &ctx, id);
        let o = app.views[&id].optimized.clone().unwrap();
        let direct = firecraft_io::export::export(&app.session.docs[0].doc, &app.session.docs[0].doc.export).unwrap();
        assert_eq!(o.result, Ok((direct.bytes.len(), direct.palette.len())));
        // Once only, and again after a change; the last one stays in between.
        frame(&mut app, &ctx);
        frame(&mut app, &ctx);
        assert!(app.previewing.part(id, 0.0).is_none() && worker.borrow().started == 1);
        app.session.docs[0].doc.export.colors = 16;
        frame(&mut app, &ctx);
        assert!(!done(&app, id) && app.views[&id].optimized.is_some());
        until_done(&mut app, &ctx, id);
        assert_eq!(worker.borrow().started, 2);
        // Without its worker the browser makes it in the page.
        worker.borrow_mut().broken = true;
        app.session.docs[0].doc.export.colors = 32;
        until_done(&mut app, &ctx, id);
        assert!(app.views[&id].optimized.as_ref().is_some_and(|o| o.result.is_ok()));
    }

    #[test]
    fn a_change_or_closing_the_document_gives_it_up() {
        let worker = Rc::new(RefCell::new(Worker::default()));
        let ctx = egui::Context::default();
        let (mut app, id) = app(Some(worker));
        frame(&mut app, &ctx);
        frame(&mut app, &ctx);
        // In the Original tab it goes on, until the document changes.
        app.views.get_mut(&id).unwrap().preview = false;
        frame(&mut app, &ctx);
        assert!(app.previewing.part(id, 0.0).is_some());
        app.session.docs[0].doc.export.colors = 16;
        frame(&mut app, &ctx);
        frame(&mut app, &ctx);
        assert!(app.previewing.part(id, 0.0).is_none());
        app.views.get_mut(&id).unwrap().preview = true;
        frame(&mut app, &ctx);
        frame(&mut app, &ctx);
        assert!(app.previewing.part(id, 0.0).is_some());
        app.session.docs.clear();
        frame(&mut app, &ctx);
        assert!(app.previewing.part(id, 0.0).is_none());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_desktop_makes_it_in_a_thread() {
        let ctx = egui::Context::default();
        let (mut app, id) = app(None);
        frame(&mut app, &ctx);
        frame(&mut app, &ctx);
        // A change while it runs: the thread ends before the next one begins.
        app.session.docs[0].doc.export.colors = 16;
        until_done(&mut app, &ctx, id);
        assert!(app.views[&id].optimized.as_ref().is_some_and(|o| o.result.is_ok()));
    }

    /// A change, or the mouse button held: the bar is there at once, at 0, until the next one begins.
    /// Clicking Original gives it up.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_bar_shows_while_the_next_one_waits() {
        let ctx = egui::Context::default();
        let (mut app, id) = app(None);
        frame(&mut app, &ctx);
        frame(&mut app, &ctx);
        for colors in [16, 32, 64] {
            app.session.docs[0].doc.export.colors = colors;
            for _ in 0..3 {
                frame(&mut app, &ctx);
                assert!(done(&app, id) || app.previewing.part(id, 0.0).is_some(), "{colors}");
            }
        }
        until_done(&mut app, &ctx, id);
        assert!(app.previewing.part(id, 0.0).is_none());

        app.session.docs[0].doc.export.colors = 8;
        let press = egui::Event::PointerButton {
            pos: egui::pos2(5.0, 5.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        };
        let mut held = egui::RawInput { events: vec![press], ..egui::RawInput::default() };
        for _ in 0..3 {
            let mut out = ctx.run_ui(std::mem::take(&mut held), |ui| {
                update(&mut app, ui.ctx());
                let view = app.views.entry(id).or_default();
                crate::canvas::refresh_optimized(view, &app.session.docs[0], true, ui.ctx());
            });
            out.textures_delta.clear();
        }
        assert!(app.previewing.current.is_none() && app.previewing.part(id, 0.0) == Some(0.0));
        app.views.get_mut(&id).unwrap().preview = false;
        cancel(&mut app, id);
        frame(&mut app, &ctx);
        assert!(app.previewing.current.is_none() && app.previewing.part(id, 0.0).is_none());
    }
}
