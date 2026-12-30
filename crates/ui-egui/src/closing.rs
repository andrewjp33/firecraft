//! Closing documents and quitting with unsaved changes, as Fireworks MX does (measured
//! 2026-12-30): each unsaved document is shown and asked about on its own, "Save changes to
//! one.png?" with Yes, No and Cancel.
//!
//! - Closing one document (File > Close, its shortcut, a tab's or window's close button) asks
//!   about that one.
//! - Quitting asks about every unsaved document in the order they were opened. Yes saves at once.
//!   No only counts for this attempt: the documents stay open, still marked unsaved, until all
//!   have been answered. Cancel stops the whole thing.
//!
//! A save that is cancelled (its file dialog) or fails stops closing too, so nothing is lost.
//!
//! In the browser, leaving the page can't be asked about here: the web app has the browser warn
//! while [`FireCraftApp::has_unsaved_changes`].

use crate::canvas::WinState;
use crate::{FireCraftApp, dialogs, menus};

/// A close or quit waiting for answers.
pub(crate) struct Closing {
    /// Quitting; otherwise closing the one document.
    quit: bool,
    /// The document asked about.
    doc: u64,
    /// Documents answered with No while quitting.
    discarded: Vec<u64>,
    /// The document that was active when another one's close button was clicked.
    back: Option<u64>,
    /// Yes was clicked: waiting for the save to end (a browser's file picker takes a while).
    saving: bool,
    /// The question is new: its Yes button takes the keyboard.
    fresh: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Yes,
    No,
    Cancel,
}

impl FireCraftApp {
    /// Whether closing the app now would lose anything (a stroke being painted included).
    pub fn has_unsaved_changes(&self) -> bool {
        self.session.docs.iter().any(|d| d.dirty || d.is_painting())
    }

    /// Close document `i`, asking first if it has unsaved changes.
    pub(crate) fn request_close(&mut self, i: usize) {
        if self.closing.is_some() {
            return;
        }
        let Some(id) = self.session.docs.get(i).map(|d| d.id) else { return };
        let back = self.session.active_doc().map(|d| d.id).filter(|a| *a != id);
        self.settle_documents();
        let Some(i) = self.doc_index(id) else { return };
        if self.session.docs.get(i).is_some_and(|d| d.dirty) {
            self.closing = Some(Closing { quit: false, doc: id, discarded: Vec::new(), back, saving: false, fresh: true });
            self.show_document(id);
        } else {
            self.session.close(i);
        }
    }

    /// Whether the app may quit now. Otherwise the first unsaved document is asked about, and
    /// [`Self::close_prompt`] closes the window once all have been.
    pub(crate) fn request_quit(&mut self) -> bool {
        if self.quit_confirmed {
            return true;
        }
        // Already asking: that question comes first.
        if self.closing.is_none() {
            self.settle_documents();
            self.ask_next(Vec::new());
        }
        self.quit_confirmed
    }

    /// Finish what is under way in the documents (typed text, a paused stroke, Symbol Editors not
    /// written back yet), so that it counts as a change and is saved.
    fn settle_documents(&mut self) {
        let editing = self.text_tool.editing.as_ref().map(|e| e.doc);
        for d in &mut self.session.docs {
            if Some(d.id) == editing {
                self.text_tool.finish(d);
            }
            d.finish_stroke();
        }
        self.session.sync_symbols();
    }

    /// Quitting: ask about the next unsaved document, or confirm quitting if there is none.
    fn ask_next(&mut self, discarded: Vec<u64>) {
        let next = self.session.docs.iter().find(|d| d.dirty && !discarded.contains(&d.id)).map(|d| d.id);
        self.closing = next.map(|doc| Closing { quit: true, doc, discarded, back: None, saving: false, fresh: true });
        match next {
            Some(id) => self.show_document(id),
            None => self.quit_confirmed = true,
        }
    }

    fn doc_index(&self, id: u64) -> Option<usize> {
        self.session.docs.iter().position(|d| d.id == id)
    }

    /// Bring a document to the front, out of its title bar if it's minimized.
    fn show_document(&mut self, id: u64) {
        if let Some(i) = self.doc_index(id) {
            self.session.active = i;
        }
        if let Some(v) = self.views.get_mut(&id)
            && v.win == WinState::Minimized
        {
            v.win = WinState::Normal;
        }
    }

    fn answer_close(&mut self, answer: Answer) {
        let Some(c) = &mut self.closing else { return };
        match answer {
            Answer::Cancel => self.closing = None,
            Answer::No => {
                c.discarded.push(c.doc);
                self.document_answered();
            }
            Answer::Yes => {
                c.saving = true;
                let id = c.doc;
                self.show_document(id);
                menus::save(self, false);
                self.follow_save();
            }
        }
    }

    /// After Yes: go on once the document is saved, or stop closing if it wasn't.
    fn follow_save(&mut self) {
        let Some(c) = self.closing.as_ref().filter(|c| c.saving) else { return };
        if self.pending_save.is_some() {
            return;
        }
        let id = c.doc;
        if self.session.docs.iter().any(|d| d.id == id && d.dirty) {
            self.closing = None;
        } else {
            self.document_answered();
        }
    }

    /// The document asked about is saved or given up: close it, or ask about the next.
    fn document_answered(&mut self) {
        let Some(c) = self.closing.take() else { return };
        if c.quit {
            return self.ask_next(c.discarded);
        }
        if let Some(i) = self.doc_index(c.doc) {
            self.session.close(i);
        }
        if let Some(i) = c.back.and_then(|id| self.doc_index(id)) {
            self.session.active = i;
        }
    }

    /// The question under way, if any. Call once per frame, before the other dialogs: it takes
    /// their Enter and Escape.
    pub(crate) fn close_prompt(&mut self, ctx: &egui::Context) {
        let was_confirmed = self.quit_confirmed;
        self.follow_save();
        if let Some(c) = self.closing.as_mut().filter(|c| !c.saving) {
            let (id, fresh) = (c.doc, std::mem::take(&mut c.fresh));
            let title = if c.quit { tl!("Quit FireCraft") } else { tl!("Unsaved Changes") };
            match self.session.docs.iter().find(|d| d.id == id).map(|d| d.doc.title()) {
                // (An export still running has the host's save dialog: Yes waits for it.)
                Some(name) => {
                    if let Some(a) = question(ctx, title, &name, fresh, self.pending_save.is_none()) {
                        self.answer_close(a);
                        ctx.request_repaint();
                    }
                }
                None => self.closing = None,
            }
        }
        if self.quit_confirmed && !was_confirmed {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// "Save changes to {name}?" over everything else, which it blocks but doesn't darken: the document
/// asked about stays easy to see. Enter is Yes, Escape Cancel; Y and N answer as in Fireworks.
fn question(ctx: &egui::Context, title: &str, name: &str, fresh: bool, can_save: bool) -> Option<Answer> {
    use egui::{Key, Modifiers};
    let mut answer = None;
    // Takes the clicks and drags meant for what's underneath (the modal layer below only keeps the
    // keyboard and the scroll wheel from it).
    let screen = ctx.content_rect();
    let blocker = egui::Area::new(egui::Id::unique("close_prompt_blocker"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| _ = ui.allocate_response(screen.size(), egui::Sense::click_and_drag()));
    let window = dialogs::dialog(title).id(egui::Id::unique("close_prompt")).order(egui::Order::Foreground);
    let shown = window.show(ctx, |ui| {
        ui.label(crate::i18n::trf("Save changes to {name}?", &[("name", name)]));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let button = |text| egui::Button::new(text).min_size(egui::vec2(72.0, 0.0));
            let yes = ui.add_enabled(can_save, button(tl!("Yes")));
            if fresh || ui.memory(|m| m.focused().is_none()) {
                yes.request_focus();
            }
            if yes.clicked() {
                answer = Some(Answer::Yes);
            }
            if ui.add(button(tl!("No"))).clicked() {
                answer = Some(Answer::No);
            }
            if ui.add(button(tl!("Cancel"))).clicked() {
                answer = Some(Answer::Cancel);
            }
        });
    });
    if let Some(w) = shown {
        ctx.memory_mut(|m| m.set_modal_layer(w.response.layer_id));
        ctx.move_to_top(blocker.response.layer_id);
        ctx.set_sublayer(blocker.response.layer_id, w.response.layer_id);
    }
    // Taken here, so dialogs and tools underneath don't act on them as well.
    let pressed = |k| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    let (yes, no, cancel) = (pressed(Key::Y), pressed(Key::N), pressed(Key::Escape));
    pressed(Key::Enter);
    answer.or(if cancel {
        Some(Answer::Cancel)
    } else if no {
        Some(Answer::No)
    } else if yes && can_save {
        Some(Answer::Yes)
    } else {
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Platform, SaveStatus};
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    struct Host {
        /// How the next saves go; [`SaveStatus::Saved`] when there are no more.
        outcomes: Vec<SaveStatus>,
        saved: Vec<String>,
        later: Option<SaveStatus>,
    }

    struct Disk(Rc<RefCell<Host>>);

    impl Disk {
        fn save(&self, path: &str) -> SaveStatus {
            let mut h = self.0.borrow_mut();
            if !h.outcomes.is_empty() {
                return h.outcomes.remove(0);
            }
            h.saved.push(path.to_owned());
            SaveStatus::Saved(path.to_owned())
        }
    }

    impl Platform for Disk {
        fn open_file(&mut self) -> Option<(String, Vec<u8>)> {
            None
        }
        fn save_file(&mut self, name: &str, _: &[u8]) -> SaveStatus {
            self.save(name)
        }
        fn write_file(&mut self, path: &str, _: &[u8]) -> SaveStatus {
            self.save(path)
        }
        fn take_saved(&mut self) -> Option<SaveStatus> {
            self.0.borrow_mut().later.take()
        }
    }

    /// Documents one, two, three and four, all but three changed; four is active.
    fn app() -> (FireCraftApp, Rc<RefCell<Host>>) {
        let host = Rc::new(RefCell::new(Host::default()));
        let mut app = FireCraftApp::new(Box::new(Disk(host.clone())));
        for name in ["one", "two", "three", "four"] {
            let mut doc = firecraft_doc::Document::new(20, 10, 72.0, None);
            doc.path = Some(format!("/pictures/{name}.png"));
            app.session.docs.push(firecraft_engine::DocState::new(doc));
            let d = app.session.docs.last_mut().expect("just added");
            d.dirty = name != "three";
        }
        app.session.active = 3;
        (app, host)
    }

    fn names(app: &FireCraftApp) -> Vec<String> {
        app.session.docs.iter().map(|d| d.doc.title().replace(".png", if d.dirty { "*" } else { "" })).collect()
    }

    /// The document asked about, which is the one shown.
    fn asked(app: &FireCraftApp) -> Option<String> {
        let id = app.closing.as_ref()?.doc;
        let d = app.session.active_doc().expect("a document");
        assert_eq!(d.id, id, "the document asked about is the active one");
        Some(d.doc.title())
    }

    #[test]
    fn closing_a_document_asks_only_if_it_changed() {
        let (mut app, host) = app();
        app.request_close(2);
        assert!(app.closing.is_none());
        assert_eq!((names(&app), app.session.active), (vec!["one*".into(), "two*".into(), "four*".into()], 2));
        // Cancel keeps it.
        app.request_close(2);
        assert_eq!(asked(&app).as_deref(), Some("four.png"));
        app.answer_close(Answer::Cancel);
        assert!(app.closing.is_none());
        assert_eq!(names(&app), ["one*", "two*", "four*"]);
        // No closes it without saving.
        app.request_close(2);
        app.answer_close(Answer::No);
        assert_eq!(names(&app), ["one*", "two*"]);
        assert!(host.borrow().saved.is_empty());
        // Yes saves it. It was in the background: the active document is active again.
        app.session.active = 1;
        app.request_close(0);
        assert_eq!(asked(&app).as_deref(), Some("one.png"));
        app.answer_close(Answer::Yes);
        assert_eq!(names(&app), ["two*"]);
        assert_eq!(host.borrow().saved, ["/pictures/one.png"]);
        assert!(!app.quit_confirmed);
    }

    #[test]
    fn quitting_asks_about_each_unsaved_document_in_turn() {
        let (mut app, host) = app();
        assert!(app.has_unsaved_changes());
        assert!(!app.request_quit());
        assert_eq!(asked(&app).as_deref(), Some("one.png"));
        app.answer_close(Answer::No);
        assert_eq!(asked(&app).as_deref(), Some("two.png"));
        app.answer_close(Answer::Yes);
        assert_eq!(host.borrow().saved, ["/pictures/two.png"]);
        assert_eq!(asked(&app).as_deref(), Some("four.png"));
        // Quitting again meanwhile changes nothing.
        assert!(!app.request_quit());
        assert_eq!(asked(&app).as_deref(), Some("four.png"));
        // Cancel: all still open, one still unsaved and asked about again.
        app.answer_close(Answer::Cancel);
        assert!(app.closing.is_none() && !app.quit_confirmed);
        assert_eq!(names(&app), ["one*", "two", "three", "four*"]);
        assert!(!app.request_quit());
        assert_eq!(asked(&app).as_deref(), Some("one.png"));
        app.answer_close(Answer::No);
        app.answer_close(Answer::No);
        assert!(app.quit_confirmed && app.request_quit());
    }

    #[test]
    fn quitting_with_everything_saved_doesnt_ask() {
        let (mut app, _) = app();
        for d in &mut app.session.docs {
            d.dirty = false;
        }
        assert!(!app.has_unsaved_changes());
        assert!(app.request_quit());
        assert!(app.closing.is_none());
    }

    #[test]
    fn a_save_that_doesnt_happen_stops_closing() {
        for outcome in [SaveStatus::Cancelled, SaveStatus::Failed("disk full".into())] {
            let (mut app, host) = app();
            host.borrow_mut().outcomes = vec![outcome.clone(), outcome];
            app.request_quit();
            app.answer_close(Answer::Yes);
            assert!(app.closing.is_none() && !app.quit_confirmed);
            app.request_close(0);
            app.answer_close(Answer::Yes);
            assert!(app.closing.is_none());
            assert_eq!(names(&app), ["one*", "two*", "three", "four*"]);
        }
    }

    /// A button in the middle of the screen gets no clicks while the question is shown.
    #[test]
    fn the_question_blocks_what_is_underneath() {
        let ctx = egui::Context::default();
        let (mut app, _) = app();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let mut clicks = 0;
        let mut frame = |app: &mut FireCraftApp, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                app.close_prompt(ui.ctx());
                let all = ui.max_rect();
                clicks += usize::from(ui.put(all, egui::Button::new("underneath")).clicked());
            });
            out.textures_delta.clear();
            clicks
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let corner = egui::pos2(100.0, 100.0);
        let mut click = |app: &mut FireCraftApp| {
            // (egui only measures a new area in its first frame.)
            frame(app, Vec::new());
            frame(app, vec![egui::Event::PointerMoved(corner)]);
            frame(app, vec![button(corner, true)]);
            frame(app, vec![button(corner, false)]);
            frame(app, Vec::new())
        };
        assert_eq!(click(&mut app), 1);
        app.request_close(3);
        // Twice: the first click mustn't bring anything in front.
        assert_eq!((click(&mut app), click(&mut app)), (1, 1));
        assert_eq!(asked(&app).as_deref(), Some("four.png"));
        app.answer_close(Answer::Cancel);
        click(&mut app);
        assert_eq!(click(&mut app), 3);
    }

    #[test]
    fn a_browsers_save_is_waited_for() {
        let ctx = egui::Context::default();
        for (outcome, left) in [(SaveStatus::Saved("one.png".into()), 3), (SaveStatus::Cancelled, 4)] {
            let (mut app, host) = app();
            host.borrow_mut().outcomes = vec![SaveStatus::Pending];
            app.request_close(0);
            app.answer_close(Answer::Yes);
            app.close_prompt(&ctx);
            assert_eq!(app.session.docs.len(), 4);
            host.borrow_mut().later = Some(outcome);
            app.take_platform_results(&ctx);
            app.close_prompt(&ctx);
            assert!(app.closing.is_none());
            assert_eq!(app.session.docs.len(), left);
        }
    }
}
