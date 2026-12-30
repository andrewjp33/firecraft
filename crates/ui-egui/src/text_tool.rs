//! The Text tool: making text objects and editing them in place on the canvas, and the Property
//! inspector's text controls (docs/behavior/text.md).

use egui::output::{ImeChangeCause, IMESurroundingText};
use egui::{Color32, DragValue, Event, EventFilter, ImeEvent, Key, Pos2, Rect, Stroke, vec2};
use firecraft_doc::TextRun;
use firecraft_engine::text::{self as engine, char_count};
use firecraft_engine::{DocState, ElementRef, Tool, ToolOptions};
use firecraft_text::clusters;

use crate::font_picker::Pick;
use crate::{FireCraftApp, Viewport};
use crate::fpui::color_picker::{self as cp, ColorChoice, Footer};

/// A text object being edited.
pub struct Editing {
    /// The document it belongs to: several canvases share this tool.
    pub(crate) doc: u64,
    pub r: ElementRef,
    pub caret: usize,
    pub anchor: usize,
    is_new: bool,
    pub(crate) changed: bool,
    selecting: bool,
    /// Formatting chosen with nothing selected: what typing uses next.
    typing: Option<TextRun>,
    /// The IME composition in progress: its character range in the text and what it shows.
    /// Shown in place, replaced by each new preedit, and settled by the commit.
    preedit: Option<(std::ops::Range<usize>, String)>,
    /// The part of the composition the input method is converting, in the text.
    preedit_active: Option<std::ops::Range<usize>>,
    /// This edit's IME context generation (egui's IMEOutput).
    ime_gen: u64,
    /// The committed text last told to the input method, and why it last changed.
    ime_sent: Option<(IMESurroundingText, ImeChangeCause)>,
    /// What changed the text in this frame's events: the input method, anything else.
    changed_by: ChangedBy,
}

/// What changed the text being edited in one frame.
#[derive(Clone, Copy, Default)]
struct ChangedBy {
    input_method: bool,
    other: bool,
}

/// End the composition in progress, keeping what it shows as typed text: the caret moved, the
/// text changed under it, or editing ends. Whether there was one; the input method must then be
/// told to drop its own (`TextTool::ime_reset`), or it would go on composing it.
fn settle(e: &mut Editing) -> bool {
    e.preedit_active = None;
    e.preedit.take().is_some()
}

/// Have the input method drop the composition it has (see [`settle`]).
fn reset_ime(ctx: &egui::Context) {
    let _ = ctx.request_ime_reset(ctx.viewport_id());
}

/// A fresh IME context generation for a new edit.
fn next_ime_gen() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Editing {
    pub(crate) fn range(&self) -> std::ops::Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }
}

/// The tool's state.
/// What the text is laid out with while it's edited: its own fonts, sizes and colours, or (the Text
/// Editor's Show Font / Show Size & Color unticked) plain ones. Edits change the real formatting.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct View {
    pub font: bool,
    pub size_color: bool,
}

impl Default for View {
    fn default() -> Self {
        View {
            font: true,
            size_color: true,
        }
    }
}

/// The layout the caret and selection follow.
fn layout(t: &firecraft_doc::Text, view: View) -> firecraft_text::TextLayout {
    if view == View::default() {
        engine::layout_of(t)
    } else {
        engine::layout_of(&engine::display_copy(t, view.font, view.size_color))
    }
}

#[derive(Default)]
pub struct TextTool {
    pub editing: Option<Editing>,
    /// How the text being edited is laid out (the Text Editor's display options).
    pub(crate) view: View,
    /// The Text Editor's text area: every press is in the text being edited.
    pub(crate) contained: bool,
    /// Where a press that may become a new text block started, and in which document.
    new_at: Option<(u64, f64, f64)>,
    /// The canvas taking the keyboard while text is edited.
    pub(crate) focus: Option<egui::Id>,
    /// Text > Size > Other...: the size being typed.
    pub(crate) other_size: Option<f64>,
    /// The text block's resize handles have the pointer this frame (crate::text_handles): a
    /// press is theirs, not a caret placement.
    pub(crate) handles_busy: bool,
    /// Editing ended during an IME composition: the input method is to drop it.
    ime_reset: bool,
}

impl TextTool {
    /// The text being edited in document `doc`, if any.
    pub(crate) fn editing_in(&self, doc: u64) -> Option<ElementRef> {
        self.editing.as_ref().filter(|e| e.doc == doc).map(|e| e.r)
    }

    /// A text block being edited or drawn, in any document: Ctrl then keeps the Text tool rather
    /// than giving the Pointer (Fireworks MX).
    pub(crate) fn busy(&self) -> bool {
        self.editing.is_some() || self.new_at.is_some()
    }

    /// End editing, keeping the result.
    pub fn finish(&mut self, d: &mut DocState) {
        if let Some(mut e) = self.editing.take() {
            self.ime_reset |= settle(&mut e);
            d.finish_text(e.r, e.is_new, e.changed);
        }
    }

    /// Ask for the IME reset that ending an edit needs (see [`settle`]).
    fn flush_ime_reset(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.ime_reset) {
            reset_ime(ctx);
        }
    }

    pub(crate) fn begin(&mut self, d: &mut DocState, r: ElementRef, caret: usize) {
        d.begin_live_edit(tm!("Edit Text"));
        d.selection = vec![r];
        self.editing = Some(Editing {
            doc: d.id,
            r,
            caret,
            anchor: caret,
            is_new: false,
            changed: false,
            selecting: false,
            typing: None,
            preedit: None,
            preedit_active: None,
            ime_gen: next_ime_gen(),
            ime_sent: None,
            changed_by: ChangedBy::default(),
        });
    }

    /// Edit the text object at `r` with the caret at canvas point `at` (a double-click with the
    /// Subselection tool, which reaches text inside groups: Fireworks MX and CS6, measured
    /// 2026-12-15, nothing selected).
    pub fn edit_at(&mut self, d: &mut DocState, r: ElementRef, at: (f64, f64)) {
        let caret = caret_at(d, r, at, View::default());
        self.begin(d, r, caret);
    }

    /// Edit the text object at `r`, all of it selected (a double-click with the Pointer).
    pub fn edit_all(&mut self, d: &mut DocState, r: ElementRef) {
        self.begin(d, r, 0);
        if let (Some(n), Some(e)) = (d.text_at(r).map(char_count), &mut self.editing) {
            e.caret = n;
        }
    }
}

/// The character position under canvas point (`x`, `y`): never inside an emoji or a letter
/// with its accents.
fn caret_at(d: &DocState, r: ElementRef, (x, y): (f64, f64), view: View) -> usize {
    d.text_at(r).map_or(0, |t| {
        let (x, y) = engine::to_block(t, x, y);
        clusters::snap(&t.text, layout(t, view).hit_test(x, y).char_index)
    })
}

/// The text being edited.
fn text_of(d: &DocState, e: &Editing) -> String {
    d.text_at(e.r).map_or_else(String::new, |t| t.text.clone())
}

/// Replace the selection with `s`.
fn type_text(d: &mut DocState, e: &mut Editing, s: &str) {
    let range = e.range();
    let style = e.typing.take();
    let at = range.start;
    d.change_text(e.r, |t| {
        let inherited =
            style.unwrap_or_else(|| engine::style_at(t, if range.is_empty() { at } else { at + 1 }));
        engine::delete(t, range.clone());
        engine::insert(t, at, s, Some(&inherited));
    });
    e.caret = at + s.chars().count();
    e.anchor = e.caret;
    e.changed = true;
}

/// Show an IME composition in place of the last one (or of the selection), `active` the part
/// being converted (characters of `s`): `commit` settles it as ordinary text. An empty one with
/// no composition under way changes nothing: input methods send that as they start and stop.
fn compose(d: &mut DocState, e: &mut Editing, s: &str, active: Option<std::ops::Range<usize>>, commit: bool) {
    match e.preedit.take() {
        Some((range, _)) => {
            e.anchor = range.start;
            e.caret = range.end;
        }
        None if s.is_empty() => return,
        None => {}
    }
    e.preedit_active = None;
    type_text(d, e, s);
    if commit || s.is_empty() {
        return;
    }
    let n = s.chars().count();
    let start = e.caret.saturating_sub(n);
    e.preedit = Some((start..e.caret, s.to_owned()));
    if let Some(a) = active {
        let (a0, a1) = (a.start.min(n), a.end.min(n));
        let (a0, a1) = (a0.min(a1), a0.max(a1));
        // The caret sits where the input method has it (Korean, Chinese, moving in a Japanese
        // composition); a segment being converted is underlined more strongly instead.
        e.caret = start + a0;
        e.anchor = e.caret;
        if a0 < a1 {
            e.preedit_active = Some(start + a0..start + a1);
        }
    }
}

/// Where the composition (or else the selection) starts and ends.
fn composing_span(e: &Editing) -> (usize, usize) {
    match &e.preedit {
        Some((r, _)) => (r.start, r.end),
        None => (e.range().start, e.range().end),
    }
}

/// Delete `before` characters before the composition (or selection) and `after` after it, as an
/// input method does with its commit: an accent picked from macOS's press-and-hold menu replaces
/// the letter typed, a Vietnamese tone mark rewrites the syllable. The composition stays.
fn delete_surrounding(d: &mut DocState, e: &mut Editing, before: usize, after: usize) {
    let len = d.text_at(e.r).map_or(0, char_count);
    let (start, end) = composing_span(e);
    let end = end.min(len);
    let start = start.min(end);
    let after = end..(end + after).min(len);
    let before = start.saturating_sub(before)..start;
    if before.is_empty() && after.is_empty() {
        return;
    }
    let shift = before.len();
    d.change_text(e.r, |t| {
        engine::delete(t, after.clone());
        engine::delete(t, before.clone());
    });
    let back = |i: usize| i.saturating_sub(shift);
    e.caret = back(e.caret.min(end));
    e.anchor = back(e.anchor.min(end));
    if let Some((r, _)) = &mut e.preedit {
        *r = back(r.start)..back(r.end);
    }
    if let Some(a) = &mut e.preedit_active {
        *a = back(a.start)..back(a.end);
    }
    e.changed = true;
}

/// `before` and `after` UTF-8 bytes around the composition (or selection) `span`, as macOS and
/// Wayland input methods count them, in characters of `text`. A count ending inside a character
/// takes all of it.
fn surrounding_chars(text: &str, span: (usize, usize), before: usize, after: usize) -> (usize, usize) {
    let count = |chars: &mut dyn Iterator<Item = char>, bytes: usize| {
        let mut seen = 0;
        chars
            .take_while(|c| {
                let more = seen < bytes;
                seen += c.len_utf8();
                more
            })
            .count()
    };
    let head: Vec<char> = text.chars().take(span.0).collect();
    let before = count(&mut head.into_iter().rev(), before);
    let after = count(&mut text.chars().skip(span.1), after);
    (before, after)
}

fn delete_range(d: &mut DocState, e: &mut Editing, range: std::ops::Range<usize>) {
    if range.is_empty() {
        return;
    }
    let at = range.start;
    d.change_text(e.r, |t| engine::delete(t, range));
    e.caret = at;
    e.anchor = at;
    e.changed = true;
}

fn selected_text(d: &DocState, e: &Editing) -> String {
    let range = e.range();
    d.text_at(e.r).map_or_else(String::new, |t| {
        t.text
            .chars()
            .skip(range.start)
            .take(range.len())
            .map(|c| if c == '\r' { '\n' } else { c })
            .collect()
    })
}

/// Move the caret; `extend` keeps the selection's other end.
fn place(e: &mut Editing, to: usize, extend: bool) {
    e.caret = to;
    if !extend {
        e.anchor = to;
    }
    e.typing = None;
}

/// Take keyboard input: whether editing should end.
fn keyboard(d: &mut DocState, e: &mut Editing, ctx: &egui::Context, view: View) -> bool {
    let events = ctx.input(|i| i.events.clone());
    let mut done = false;
    for ev in events {
        // Typing, pasting or a key of its own ends a composition, keeping what it shows.
        if matches!(ev, Event::Text(_) | Event::Paste(_) | Event::Cut | Event::Key { pressed: true, .. }) {
            if settle(e) {
                reset_ime(ctx);
            }
            e.changed_by.other = true;
        }
        if matches!(ev, Event::Ime(_)) {
            e.changed_by.input_method = true;
        }
        let len = d.text_at(e.r).map_or(0, char_count);
        match ev {
            Event::Text(s) if !s.chars().any(char::is_control) => type_text(d, e, &s),
            Event::Ime(ImeEvent::Preedit {
                text,
                active_range_chars,
            }) => compose(d, e, &text, active_range_chars, false),
            Event::Ime(ImeEvent::Commit(text)) => compose(d, e, &text, None, true),
            Event::Ime(ImeEvent::DeleteSurrounding {
                before_chars,
                after_chars,
            }) => delete_surrounding(d, e, before_chars, after_chars),
            // What macOS and Wayland input methods send (in UTF-8 bytes).
            Event::Ime(ImeEvent::DeleteSurroundingBytes {
                before_bytes,
                after_bytes,
            }) => {
                let text = d.text_at(e.r).map_or_else(String::new, |t| t.text.clone());
                let (before, after) = surrounding_chars(&text, composing_span(e), before_bytes, after_bytes);
                delete_surrounding(d, e, before, after);
            }
            Event::Ime(_) => {}
            Event::Paste(s) => {
                let clean = s.replace("\r\n", "\r").replace('\n', "\r");
                type_text(d, e, &clean);
            }
            Event::Copy => ctx.copy_text(selected_text(d, e)),
            Event::Cut => {
                ctx.copy_text(selected_text(d, e));
                let range = e.range();
                delete_range(d, e, range);
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                let extend = modifiers.shift;
                let layout = || d.text_at(e.r).map(|t| layout(t, view));
                match key {
                    Key::Escape => done = true,
                    Key::Enter => type_text(d, e, "\r"),
                    Key::Tab => type_text(d, e, "\t"),
                    Key::A if modifiers.command => {
                        e.anchor = 0;
                        e.caret = len;
                    }
                    // A whole emoji, or a letter with its accents, at a time.
                    Key::Backspace => {
                        let range = e.range();
                        if range.is_empty() {
                            let from = clusters::previous_boundary(&text_of(d, e), e.caret);
                            delete_range(d, e, from..e.caret);
                        } else {
                            delete_range(d, e, range);
                        }
                    }
                    Key::Delete => {
                        let range = e.range();
                        if range.is_empty() {
                            let to = clusters::next_boundary(&text_of(d, e), e.caret).min(len);
                            delete_range(d, e, e.caret..to);
                        } else {
                            delete_range(d, e, range);
                        }
                    }
                    Key::ArrowLeft => {
                        let range = e.range();
                        let to = if !extend && !range.is_empty() {
                            range.start
                        } else {
                            clusters::previous_boundary(&text_of(d, e), e.caret)
                        };
                        place(e, to, extend);
                    }
                    Key::ArrowRight => {
                        let range = e.range();
                        let to = if !extend && !range.is_empty() {
                            range.end
                        } else {
                            clusters::next_boundary(&text_of(d, e), e.caret).min(len)
                        };
                        place(e, to, extend);
                    }
                    Key::ArrowUp | Key::ArrowDown => {
                        let delta = if key == Key::ArrowUp { -1 } else { 1 };
                        if let Some(l) = layout() {
                            let to = clusters::snap(&text_of(d, e), l.move_vertical(e.caret, delta));
                            place(e, to, extend);
                        }
                    }
                    Key::Home | Key::End => {
                        if let Some(line) = layout().and_then(|l| l.line_range(e.caret)) {
                            let to = if key == Key::Home {
                                line.start
                            } else {
                                // Before the line's break, if it ends with one.
                                let text = d.text_at(e.r).map_or_else(String::new, |t| t.text.clone());
                                let last = line.end.saturating_sub(1);
                                if text.chars().nth(last) == Some('\r') {
                                    last
                                } else {
                                    line.end
                                }
                            };
                            place(e, to.min(len), extend);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    done
}

/// End editing in a document that is no longer the active one, or has closed. Each frame.
pub fn tidy(app: &mut FireCraftApp, ctx: &egui::Context) {
    // An edit that ended during an IME composition (by any route) has the input method drop it.
    app.text_tool.flush_ime_reset(ctx);
    let Some(id) = app.text_tool.editing.as_ref().map(|e| e.doc) else {
        return;
    };
    let active = app.session.active_doc().map(|d| d.id);
    if active == Some(id) {
        return;
    }
    let FireCraftApp {
        session, text_tool, ..
    } = app;
    match session.docs.iter_mut().find(|d| d.id == id) {
        Some(d) => text_tool.finish(d),
        None => {
            if let Some(mut e) = text_tool.editing.take() {
                text_tool.ime_reset |= settle(&mut e);
            }
        }
    }
}

/// The tool on the canvas. `true`: it took the input (the rest of the canvas leaves it alone).
pub fn canvas(
    state: &mut TextTool,
    d: &mut DocState,
    tool: Tool,
    options: &ToolOptions,
    resp: &egui::Response,
    painter: &egui::Painter,
    vp: Viewport,
) -> bool {
    let ctx = resp.ctx.clone();
    // Every open document's canvas comes through here: only the one being edited may act on it.
    let busy_elsewhere = state
        .editing
        .as_ref()
        .map(|e| e.doc)
        .or(state.new_at.map(|n| n.0));
    if busy_elsewhere.is_some_and(|id| id != d.id) {
        return tool == Tool::Text;
    }
    if state.editing.is_some() && tool != Tool::Text {
        state.finish(d);
    }
    if tool != Tool::Text {
        return false;
    }
    follow_undo(state, d);
    // Presses and drags.
    let (pressed, down, press_at, pointer) = ctx.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.press_origin(),
            i.pointer.interact_pos(),
        )
    });
    // A press on the block's resize handles is theirs (crate::text_handles).
    if pressed
        && !state.handles_busy
        && resp.hovered()
        && let Some(p) = press_at.or(pointer)
    {
        // A click ends a composition, keeping its text (the caret moves, or editing ends).
        if let Some(e) = &mut state.editing {
            state.ime_reset |= settle(e);
        }
        press(state, d, vp.to_doc(p), &ctx);
    }
    if let Some(e) = &mut state.editing
        && e.selecting
    {
        if down {
            if let Some(p) = pointer {
                let (x, y) = vp.to_doc(p);
                e.caret = caret_at(d, e.r, (x, y), state.view);
            }
        } else {
            e.selecting = false;
        }
    }
    // A press on empty canvas: a click starts a growing block, a drag sets the width.
    if let Some((_, x0, y0)) = state.new_at {
        let now = pointer.map_or((x0, y0), |q| vp.to_doc(q));
        if down {
            let (a, b) = (vp.to_screen((x0, y0)), vp.to_screen((now.0, now.1)));
            painter.rect_stroke(
                Rect::from_two_pos(a, b),
                0.0,
                Stroke::new(1.0, Color32::from_gray(90)),
                egui::StrokeKind::Inside,
            );
        } else {
            state.new_at = None;
            start_block(state, d, options, (x0, y0), now);
        }
    }
    typing(state, d, resp, &ctx, vp);
    state.flush_ime_reset(&ctx);
    paint_editing(state, d, painter, &ctx, vp);
    // A selected text block not being edited shows its handles too (Fireworks MX).
    if state.editing.is_none() {
        for r in crate::text_handles::targets(d, None) {
            crate::text_handles::draw(painter, d, r, vp, false);
        }
    }
    true
}

/// Undo can take the object away, or end the edit under way. A composition whose text changed
/// under it (undo, a panel's edit) ends: its range would point at other characters.
fn follow_undo(state: &mut TextTool, d: &mut DocState) {
    if let Some(e) = &mut state.editing {
        let composed = e.preedit.as_ref().map(|(r, s)| {
            let now: Option<String> = d.text_at(e.r).map(|t| t.text.chars().skip(r.start).take(r.len()).collect());
            now.as_ref() == Some(s)
        });
        if composed == Some(false) || d.editable_text_at(e.r).is_none() {
            state.ime_reset |= settle(e);
        }
        match d.editable_text_at(e.r).map(char_count) {
            Some(n) => {
                e.caret = e.caret.min(n);
                e.anchor = e.anchor.min(n);
                if !d.in_live_edit() {
                    d.begin_live_edit(tm!("Edit Text"));
                    e.is_new = false;
                    e.changed = false;
                }
            }
            None => state.editing = None,
        }
    }
}

/// A press on the canvas at (x, y): moves the caret inside the text being edited, else ends
/// that edit and starts editing the text there (inside a group too), or a new block.
fn press(state: &mut TextTool, d: &mut DocState, (x, y): (f64, f64), ctx: &egui::Context) {
    let view = state.view;
    let inside = state.contained
        || state.editing.as_ref().is_some_and(|e| {
            d.text_at(e.r).is_some_and(|t| {
                // Text on a path: anywhere on its characters.
                if t.path.is_some() {
                    return d.hit_sub(x, y) == Some(e.r);
                }
                let (x, y) = engine::to_block(t, x, y);
                x >= t.rect.0 - 3.0 && x <= t.rect.2 + 3.0 && y >= t.rect.1 - 3.0 && y <= t.rect.3 + 3.0
            })
        });
    if inside {
        if let Some(e) = &mut state.editing {
            let shift = ctx.input(|i| i.modifiers.shift);
            let at = caret_at(d, e.r, (x, y), view);
            place(e, at, shift);
            e.selecting = true;
        }
    } else {
        state.finish(d);
        // Text inside a group too, where it's under the press; a press anywhere else (a group's
        // other members included) starts new text, at the top (Fireworks MX, measured 2026-12-15).
        match d.hit_sub(x, y).filter(|r| d.editable_text_at(*r).is_some()) {
            Some(r) => {
                let at = caret_at(d, r, (x, y), view);
                state.begin(d, r, at);
                if let Some(e) = &mut state.editing {
                    e.selecting = true;
                }
            }
            None => state.new_at = Some((d.id, x, y)),
        }
    }
}

/// A press on empty canvas let go: a click starts a growing block at (x0, y0), a drag to `now`
/// a block of that width.
fn start_block(
    state: &mut TextTool,
    d: &mut DocState,
    options: &ToolOptions,
    (x0, y0): (f64, f64),
    now: (f64, f64),
) {
    let size = options.text_style.size;
    let wide = (now.0 - x0).abs() >= 8.0;
    let (left, top, right) = if wide {
        (x0.min(now.0), y0.min(now.1), x0.max(now.0))
    } else {
        (x0, y0 - size / 2.0, x0 + 1.0)
    };
    let text = engine::new_text((left, top, right, top + size), !wide, options);
    let r = d.start_new_text(text);
    state.editing = Some(Editing {
        doc: d.id,
        r,
        caret: 0,
        anchor: 0,
        is_new: true,
        changed: false,
        selecting: false,
        typing: None,
        preedit: None,
        preedit_active: None,
        ime_gen: next_ime_gen(),
        ime_sent: None,
        changed_by: ChangedBy::default(),
    });
}

/// Where the IME's candidate window belongs, and the committed text around the caret for it
/// to work with (the composition itself left out, as egui's TextEdit reports it).
fn ime_spots(
    d: &DocState,
    e: &Editing,
    view: View,
    vp: Viewport,
    fallback: Rect,
) -> (Rect, Rect, IMESurroundingText) {
    let Some(t) = d.text_at(e.r) else {
        return (fallback, fallback, IMESurroundingText::Unavailable);
    };
    let at = |x: f64, y: f64| {
        let (x, y) = engine::from_block(t, x, y);
        vp.to_screen((x, y))
    };
    let (l, top, r, b) = t.rect;
    let rect = Rect::from_two_pos(at(l, top), at(r, b));
    let layout = layout(t, view);
    // The candidate window goes under the segment being converted, else at the caret.
    let spot = e.preedit_active.as_ref().map_or(e.caret, |a| a.start);
    let cursor_rect = match layout.caret(spot) {
        Some(c) => Rect::from_two_pos(at(c.top[0], c.top[1]), at(c.bottom[0], c.bottom[1])),
        None => Rect::from_two_pos(at(l, top), at(l, top + t.size)),
    };
    // The text with the composition taken out, and the caret and anchor as byte offsets in it.
    let pre = e.preedit.as_ref().map_or(e.caret..e.caret, |(r, _)| r.clone());
    let committed: String = t
        .text
        .chars()
        .enumerate()
        .filter(|(i, _)| !pre.contains(i))
        .map(|(_, c)| c)
        .collect();
    let byte_at = |char_at: usize| -> usize {
        let kept = if char_at <= pre.start {
            char_at
        } else if char_at >= pre.end {
            char_at - pre.len()
        } else {
            pre.start
        };
        committed
            .char_indices()
            .nth(kept)
            .map_or(committed.len(), |(byte, _)| byte)
    };
    let surrounding = IMESurroundingText::from_text(&committed, byte_at(e.caret), byte_at(e.anchor), None);
    (rect, cursor_rect, surrounding)
}

/// Why the committed text the input method is told about changed: the input method's own
/// commit or deletion only when nothing else touched the text in this frame. Unchanged text
/// keeps the cause it was last sent with; the first is always `Other`.
fn change_cause(e: &Editing, now: &IMESurroundingText) -> ImeChangeCause {
    match &e.ime_sent {
        Some((sent, cause)) if sent == now => *cause,
        Some(_) if e.changed_by.input_method && !e.changed_by.other => ImeChangeCause::InputMethod,
        _ => ImeChangeCause::Other,
    }
}

/// Typing, while no other control has the keyboard.
fn typing(
    state: &mut TextTool,
    d: &mut DocState,
    resp: &egui::Response,
    ctx: &egui::Context,
    vp: Viewport,
) {
    let mut done = false;
    if let Some(e) = &mut state.editing {
        let focused = ctx.memory(egui::Memory::focused);
        if focused.is_none() || focused == Some(resp.id) {
            resp.request_focus();
            state.focus = Some(resp.id);
            ctx.memory_mut(|m| {
                m.set_focus_lock_filter(
                    resp.id,
                    EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                );
            });
            if focused != Some(resp.id) {
                // The keyboard (back) here: a new IME context, as egui asks of each focus.
                e.ime_gen = next_ime_gen();
                e.ime_sent = None;
            }
            e.changed_by = ChangedBy::default();
            done = focused == Some(resp.id) && keyboard(d, e, ctx, state.view);
            if !done {
                // Own the IME while editing, so an input method composes here (Japanese,
                // Korean, Chinese, accents) instead of its keystrokes landing as plain letters.
                let (rect, cursor_rect, surrounding) = ime_spots(d, e, state.view, vp, resp.rect);
                let mut ime = egui::output::IMEOutput::new(
                    resp.id,
                    e.ime_gen,
                    egui::IMEPurpose::Normal,
                    rect,
                    cursor_rect,
                );
                ime.change_cause = change_cause(e, &surrounding);
                e.ime_sent = Some((surrounding.clone(), ime.change_cause));
                ime.surrounding_text = surrounding;
                ctx.output_mut(|o| o.ime = Some(ime));
            }
        } else {
            // Another control has the keyboard: egui ends the composition, its text stays.
            settle(e);
        }
    }
    if done {
        state.finish(d);
        resp.surrender_focus();
    }
}

/// The block (or the path text runs along), the selection and the caret.
fn paint_editing(
    state: &TextTool,
    d: &DocState,
    painter: &egui::Painter,
    ctx: &egui::Context,
    vp: Viewport,
) {
    if let Some(e) = &state.editing
        && let Some(t) = d.text_at(e.r)
    {
        // Drawn through the text's matrix: a scaled or rotated block shows as it is on the canvas.
        let at = |x: f64, y: f64| {
            let (x, y) = engine::from_block(t, x, y);
            vp.to_screen((x, y))
        };
        let quad = |l: f64, top: f64, r: f64, b: f64| vec![at(l, top), at(r, top), at(r, b), at(l, b)];
        let (l, top, r, b) = t.rect;
        let outline = Stroke::new(1.0, Color32::from_rgb(0x33, 0x99, 0xff));
        match t.path.as_ref().map(|tp| &tp.path.kind) {
            // Text on a path: the path it runs along.
            Some(firecraft_doc::ElementKind::Path(p)) => {
                for c in &p.contours {
                    let pts: Vec<Pos2> = c.flatten(0.0, 0.0).iter().map(|q| at(q.0, q.1)).collect();
                    let shape = if c.closed {
                        egui::Shape::closed_line(pts, outline)
                    } else {
                        egui::Shape::line(pts, outline)
                    };
                    painter.add(shape);
                }
            }
            // A block that can be resized: its box and six handles (Fireworks MX).
            _ if !state.contained && d.resizable_text_at(e.r).is_some() => {
                crate::text_handles::draw(painter, d, e.r, vp, true);
            }
            _ if !state.contained => {
                painter.add(egui::Shape::closed_line(
                    quad(l - 1.0, top - 1.0, r + 1.0, b + 1.0),
                    outline,
                ));
            }
            _ => {}
        }
        let layout = layout(t, state.view);
        let range = e.range();
        if !range.is_empty() {
            for s in layout.selection_rects(range.start, range.end) {
                let corners = quad(
                    f64::from(s.left),
                    f64::from(s.top),
                    f64::from(s.right),
                    f64::from(s.bottom),
                );
                painter.add(egui::Shape::convex_polygon(
                    corners,
                    Color32::from_rgba_unmultiplied(0x33, 0x99, 0xff, 90),
                    Stroke::NONE,
                ));
            }
        }
        // The IME composition in progress is underlined as in other editors, the segment being
        // converted more strongly; in the editing blue, which shows on any text colour.
        if let Some((pre, _)) = &e.preedit {
            let segments = std::iter::once((pre, 1.0)).chain(e.preedit_active.as_ref().map(|a| (a, 2.0)));
            for (span, width) in segments {
                for s in layout.selection_rects(span.start, span.end) {
                    painter.line_segment(
                        [at(f64::from(s.left), f64::from(s.bottom)), at(f64::from(s.right), f64::from(s.bottom))],
                        Stroke::new(width, outline.color),
                    );
                }
            }
        }
        let blink_on = (ctx.input(|i| i.time) * 1.6).fract() < 0.6;
        if blink_on && range.is_empty() && e.preedit_active.is_none() {
            let (a, b) = match layout.caret(e.caret) {
                Some(c) => (at(c.top[0], c.top[1]), at(c.bottom[0], c.bottom[1])),
                // Empty text has no lines yet.
                None => (at(l, top), at(l, top + t.size)),
            };
            painter.line_segment([a, b], Stroke::new(1.0, Color32::BLACK));
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(120));
    }
}

// ---- Property inspector ------------------------------------------------------------------------

/// What the controls show: the selection in the text being edited, a selected text object, or new
/// text's formatting.
pub(crate) fn current_style(app: &FireCraftApp) -> (TextRun, u8, bool) {
    let o = &app.session.options;
    let tool_style = (o.text_style.clone(), o.text_anti_alias, o.text_auto_kern);
    let Some(d) = app.session.active_doc() else {
        return tool_style;
    };
    if let Some(e) = &app.text_tool.editing
        && let Some(t) = d.text_at(e.r)
    {
        return (editing_style(e, t), t.anti_alias, t.auto_kern);
    }
    d.selection
        .iter()
        .find_map(|r| d.text_at(*r))
        .map_or(tool_style, |t| (engine::style_at(t, 0), t.anti_alias, t.auto_kern))
}

/// Whether bold and italic follow Fireworks MX's rules here: the active document's Text setting,
/// else the one for new documents.
pub(crate) fn mx_text(app: &FireCraftApp) -> bool {
    app.session.active_doc().map_or(app.prefs.mx_text, |d| d.doc.mx_text)
}

/// Apply a formatting change to the text being edited: its selection, or what's typed next.
pub(crate) fn apply_editing(e: &mut Editing, d: &mut DocState, f: &dyn Fn(&mut TextRun)) {
    let range = e.range();
    if range.is_empty() {
        let empty = d.text_at(e.r).is_some_and(|t| t.text.is_empty());
        if empty {
            d.change_text(e.r, |t| t.runs.iter_mut().for_each(f));
            e.changed = true;
        } else {
            let mut style = e
                .typing
                .clone()
                .or_else(|| d.text_at(e.r).map(|t| engine::style_at(t, e.caret)))
                .unwrap_or_else(engine::default_style);
            f(&mut style);
            e.typing = Some(style);
        }
    } else {
        d.change_text(e.r, |t| engine::format(t, range, f));
        e.changed = true;
    }
}

/// [`apply_editing`] for paragraph settings: they change the whole paragraphs the selection or the
/// caret is in, and what is typed next.
pub(crate) fn apply_editing_paragraphs(e: &mut Editing, d: &mut DocState, f: &dyn Fn(&mut TextRun)) {
    let range = e.range();
    d.change_text(e.r, |t| engine::format_paragraphs(t, range, f));
    if let Some(style) = &mut e.typing {
        f(style);
    }
    e.changed = true;
}

/// The formatting the controls show for text being edited.
pub(crate) fn editing_style(e: &Editing, t: &firecraft_doc::Text) -> TextRun {
    let at = e.range().start + usize::from(!e.range().is_empty());
    e.typing.clone().unwrap_or_else(|| engine::style_at(t, at))
}

/// Apply a formatting change to whatever the controls show.
pub(crate) fn apply(app: &mut FireCraftApp, label: &str, f: &dyn Fn(&mut TextRun)) {
    let FireCraftApp {
        session, text_tool, ..
    } = app;
    let editing = text_tool.editing.as_mut();
    let Some(d) = session.active_doc_mut() else {
        f(&mut session.options.text_style);
        return;
    };
    if let Some(e) = editing
        && d.text_at(e.r).is_some()
    {
        apply_editing(e, d, f);
        return;
    }
    if d.selection.iter().any(|r| d.editable_text_at(*r).is_some()) {
        d.format_selected_text(label, false, f);
    } else {
        f(&mut session.options.text_style);
    }
}

/// [`apply`] for paragraph settings (alignment, indent, the space before and after).
pub(crate) fn apply_paragraph(app: &mut FireCraftApp, label: &str, f: &dyn Fn(&mut TextRun)) {
    if let Some(e) = app.text_tool.editing.as_mut()
        && let Some(d) = app.session.active_doc_mut()
        && d.text_at(e.r).is_some()
    {
        apply_editing_paragraphs(e, d, f);
    } else {
        apply(app, label, f);
    }
}

/// Apply a number field's change. Selected objects change as it's dragged, with one History state
/// on mouse up; text being edited records its changes when editing ends.
fn apply_value(app: &mut FireCraftApp, field: &egui::Response, label: &str, f: &dyn Fn(&mut TextRun)) {
    apply_value_to(app, field, label, f, false);
}

/// [`apply_value`], to whole paragraphs (`paragraph`) or just the characters selected.
fn apply_value_to(
    app: &mut FireCraftApp,
    field: &egui::Response,
    label: &str,
    f: &dyn Fn(&mut TextRun),
    paragraph: bool,
) {
    let editing = app.text_tool.editing.as_ref().map(|e| e.r);
    if let Some(d) = app.session.active_doc_mut()
        && !editing.is_some_and(|r| d.text_at(r).is_some())
        && d.selection.iter().any(|r| d.editable_text_at(*r).is_some())
    {
        crate::inspector::value_drag(d, field, label, |d, live| {
            d.format_selected_text(label, live, f);
        });
    } else if field.changed() {
        if paragraph {
            apply_paragraph(app, label, f);
        } else {
            apply(app, label, f);
        }
    }
}

/// The paragraph fields, as Fireworks MX orders them: label, what it is, History step, and the
/// setting. Its own names for them are longer; here those are the tooltips.
pub(crate) type ParagraphField = (&'static str, &'static str, &'static str, fn(&mut TextRun) -> &mut f64);
pub(crate) fn paragraph_fields() -> [ParagraphField; 3] {
    [
        (tl!("paragraph", "Indent:"), tl!("Paragraph indent: moves its first line in"), tm!("Paragraph Indent"), |r| &mut r.indent),
        (tl!("paragraph", "Before:"), tl!("Space before the paragraph"), tm!("Space Before Paragraph"), |r| &mut r.space_before),
        (tl!("paragraph", "After:"), tl!("Space after the paragraph"), tm!("Space After Paragraph"), |r| &mut r.space_after),
    ]
}

/// What the paragraph fields take: from 0 (Fireworks MX draws negative ones as 0), or from what
/// a file has.
pub(crate) fn paragraph_range(value: f64) -> std::ops::RangeInclusive<f64> {
    value.min(0.0)..=500.0
}

fn set_object(app: &mut FireCraftApp, label: &str, f: &dyn Fn(&mut firecraft_doc::Text)) {
    let FireCraftApp { session, .. } = app;
    let Some(d) = session.active_doc_mut() else {
        return;
    };
    if d.selection.iter().any(|r| d.editable_text_at(*r).is_some()) {
        d.change_selected_text_objects(label, f);
    }
}

fn number(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    suffix: &str,
    mixed: bool,
) -> egui::Response {
    number_with_tip(ui, label, "", value, range, suffix, mixed)
}

/// [`number`] with a tooltip on its label and field (none when empty).
fn number_with_tip(
    ui: &mut egui::Ui,
    label: &str,
    tip: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    suffix: &str,
    mixed: bool,
) -> egui::Response {
    let name = ui.label(label);
    let field = DragValue::new(value)
        .range(range)
        .max_decimals(0)
        .update_while_editing(false);
    // Blank when the selection has several values (Fireworks MX).
    let field = if mixed {
        field.custom_formatter(|_, _| String::new())
    } else {
        field.suffix(suffix)
    };
    let field = ui.add(field);
    if tip.is_empty() {
        return field;
    }
    name.on_hover_text(tip);
    field.on_hover_text(tip)
}

/// Which of the controls' values differ across what a change would apply to: the characters
/// selected in the text being edited, or every run of the selected text objects. Fireworks MX
/// shows those controls blank.
#[derive(Clone, Copy, Default)]
pub(crate) struct Mixed {
    pub font: bool,
    pub style: bool,
    pub size: bool,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub tracking: bool,
    pub leading: bool,
    pub h_scale: bool,
    pub shift: bool,
    pub align: bool,
    /// Indent, space before and space after, as [`paragraph_fields`].
    pub paragraph: [bool; 3],
}

pub(crate) fn mixed(app: &FireCraftApp) -> Mixed {
    let Some(d) = app.session.active_doc() else {
        return Mixed::default();
    };
    let mut runs: Vec<&TextRun> = Vec::new();
    if let Some(e) = &app.text_tool.editing
        && let Some(t) = d.text_at(e.r)
    {
        let range = e.range();
        let mut at = 0;
        for r in &t.runs {
            let n = r.text.chars().count();
            if at < range.end && at + n > range.start {
                runs.push(r);
            }
            at += n;
        }
    } else {
        for r in &d.selection {
            if let Some(t) = d.text_at(*r) {
                runs.extend(t.runs.iter().filter(|r| !r.text.is_empty()));
            }
        }
    }
    let Some(first) = runs.first() else {
        return Mixed::default();
    };
    let differs = |f: &dyn Fn(&TextRun) -> bool| runs.iter().any(|r| !f(r));
    let (family, style) = engine::font_label(first);
    let mx = mx_text(app);
    let shown = engine::shown_style(first, mx);
    Mixed {
        font: differs(&|r| engine::font_label(r).0 == family),
        style: differs(&|r| engine::font_label(r) == (family.clone(), style.clone())),
        size: differs(&|r| r.size == first.size),
        bold: differs(&|r| engine::shown_style(r, mx).0 == shown.0),
        italic: differs(&|r| engine::shown_style(r, mx).1 == shown.1),
        underline: differs(&|r| r.underline == first.underline),
        tracking: differs(&|r| r.tracking == first.tracking),
        leading: differs(&|r| r.leading == first.leading && r.leading_px == first.leading_px),
        h_scale: differs(&|r| r.h_scale == first.h_scale),
        shift: differs(&|r| r.baseline_shift == first.baseline_shift),
        align: differs(&|r| r.align == first.align),
        paragraph: [
            differs(&|r| r.indent == first.indent),
            differs(&|r| r.space_before == first.space_before),
            differs(&|r| r.space_after == first.space_after),
        ],
    }
}

/// The text controls of the Property inspector.
pub fn inspector(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let (style, anti_alias, auto_kern) = current_style(app);
    let mix = mixed(app);
    let (family, face_style) = engine::font_label(&style);
    app.platform.load_installed_font(&family);
    let fonts = app.font_list();
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            match crate::font_picker::font_combo(
                ui,
                "text_font",
                170.0,
                400.0,
                if mix.font { "" } else { &family },
                &fonts,
                app.platform.font_access(),
            ) {
                Some(Pick::Font(name)) => {
                    app.platform.load_installed_font(&name);
                    apply(app, tm!("Text Font"), &move |r| engine::set_family(r, &name));
                }
                Some(Pick::GetFonts) => app.get_fonts(),
                None => {}
            }
            // The family's styles (Fireworks CS's second font list): Thin .. Black.
            let styles = if mix.font { Vec::new() } else { engine::family_styles(&family) };
            if !styles.is_empty() {
                let shown = if mix.style { "" } else { face_style.as_deref().unwrap_or("") };
                let mut picked = None;
                crate::theme::combo("text_font_style")
                    .width(90.0)
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for s in &styles {
                            if ui.selectable_label(s.as_str() == shown, s.as_str()).clicked() {
                                picked = Some(s.clone());
                            }
                        }
                    })
                    .response
                    .on_hover_text(tl!("Style"));
                if let Some(s) = picked {
                    apply(app, tm!("Text Style"), &move |r| engine::set_style(r, &s));
                }
            }
            let mut size = style.size;
            let mut size_field = DragValue::new(&mut size)
                .range(1.0..=1000.0)
                .max_decimals(1)
                .update_while_editing(false);
            if mix.size {
                size_field = size_field.custom_formatter(|_, _| String::new());
            }
            let field = ui.add(size_field).on_hover_text(tl!("Size"));
            apply_value(app, &field, tm!("Text Size"), &move |r| r.size = size);
            // A selected text object's fill: a gradient, pattern or dither shows as a swatch that
            // opens its editor; plain colour is the characters' own.
            let object_fill = app
                .session
                .active_doc()
                .filter(|d| d.selection.iter().any(|r| d.text_at(*r).is_some()))
                .and_then(|d| d.selected_fill().map(|f| f.cloned()));
            let fancy = object_fill
                .clone()
                .flatten()
                .filter(|f| !crate::fill_ui::is_plain(f));
            match &fancy {
                Some(f) => {
                    let resp = crate::fill_ui::swatch(ui, vec2(22.0, 14.0), f);
                    if resp.clicked() {
                        let solid = egui::Id::unique("text_color");
                        crate::fill_ui::open(app, crate::gradient_ui::Target::Selection, f, &resp, solid);
                    }
                }
                None => {
                    // A selected text object's box offers the other kinds of fill, as the Tools
                    // panel's (Fireworks MX); while typing, only the characters' color.
                    let footer = if object_fill.is_some() { Footer::Fill { kinds: true } } else { Footer::Plain };
                    let (color, r) = cp::color_box_at(ui, "text_color", vec2(22.0, 14.0), Some(style.color), footer);
                    match color {
                        Some(ColorChoice::Color(c)) => {
                            let c = cp::to_rgba(c);
                            apply(app, tm!("Text Color"), &move |r| r.color = c);
                        }
                        // Text always has a fill: None leaves it, as in the Tools panel.
                        Some(ColorChoice::None) | None => {}
                        Some(kind) => {
                            let solid = egui::Id::unique("text_color");
                            crate::fill_ui::footer_kind(app, crate::gradient_ui::Target::Selection, kind, r, solid);
                        }
                    }
                }
            }
            if let Some(fill) = &object_fill {
                let label = fill
                    .as_ref()
                    .map_or(tm!("Solid"), |f| firecraft_engine::fill_label(&f.category));
                if let Some(pick) = crate::fill_ui::fill_options(ui, "text_fill_kind", label, false) {
                    crate::fill_ui::choose(app, crate::gradient_ui::Target::Selection, pick);
                }
            }
            // Mixed: shown off, and a click turns it on for all.
            let mx = mx_text(app);
            let (shown_bold, shown_italic) = engine::shown_style(&style, mx);
            let bold = shown_bold && !mix.bold;
            let italic = shown_italic && !mix.italic;
            let underline = style.underline && !mix.underline;
            if ui.selectable_label(bold, tl!("B")).on_hover_text(tl!("Bold")).clicked() {
                apply(app, tm!("Text Style"), &move |r| engine::set_bold(r, !bold, mx));
            }
            if ui.selectable_label(italic, tl!("I")).on_hover_text(tl!("Italic")).clicked() {
                apply(app, tm!("Text Style"), &move |r| engine::set_italic(r, !italic, mx));
            }
            if ui
                .selectable_label(underline, tl!("U"))
                .on_hover_text(tl!("Underline"))
                .clicked()
            {
                apply(app, tm!("Text Style"), &move |r| r.underline = !underline);
            }
        });
        let orientation = app
            .session
            .active_doc()
            .and_then(|d| d.selected_text_orientation());
        let vertical = matches!(orientation, Some(1 | 3));
        ui.horizontal(|ui| {
            let names: [(u8, &str, &str); 5] = if vertical {
                [
                    (0, tl!("Top"), tl!("Align top")),
                    (1, tl!("Center"), tl!("Center vertically")),
                    (2, tl!("Bottom"), tl!("Align bottom")),
                    (3, tl!("Justify"), tl!("Justify vertically")),
                    (4, tl!("Stretch"), tl!("Stretch vertically")),
                ]
            } else {
                [
                    (0, tl!("Left"), tl!("Align left")),
                    (1, tl!("Center"), tl!("Center")),
                    (2, tl!("Right"), tl!("Align right")),
                    (3, tl!("Justify"), tl!("Justify")),
                    (4, tl!("Stretch"), tl!("Stretch")),
                ]
            };
            // Fireworks MX's text orientation (the selected text objects).
            if let Some(o) = orientation {
                const ORIENTATIONS: [(u8, &str); 4] = [
                    (0, tm!("Horizontal, left to right")),
                    (2, tm!("Horizontal, right to left")),
                    (3, tm!("Vertical, left to right")),
                    (1, tm!("Vertical, right to left")),
                ];
                let mut pick = None;
                let name = ORIENTATIONS.iter().find(|(v, _)| *v == o).map_or("", |(_, n)| tl!(n));
                crate::theme::combo("text_orientation")
                    .width(160.0)
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        for (v, n) in ORIENTATIONS {
                            if ui.selectable_label(v == o, tl!(n)).clicked() {
                                pick = Some(v);
                            }
                        }
                    });
                if let Some(v) = pick
                    && let Some(d) = app.session.active_doc_mut()
                {
                    d.set_text_orientation(v);
                }
            }
            for (value, label, tip) in names {
                if ui
                    .selectable_label(style.align == value && !mix.align, label)
                    .on_hover_text(tip)
                    .clicked()
                {
                    apply_paragraph(app, tm!("Text Align"), &move |r| r.align = value);
                }
            }
        });
        ui.horizontal(|ui| {
            let mut tracking = style.tracking * 100.0;
            let field = number(ui, tl!("Kerning:"), &mut tracking, -100.0..=100.0, "%", mix.tracking);
            apply_value(app, &field, tm!("Text Kerning"), &move |r| {
                r.tracking = tracking / 100.0
            });
            let mut leading = if style.leading_px {
                style.leading
            } else {
                style.leading * 100.0
            };
            let suffix = if style.leading_px { " px" } else { "%" };
            let field = number(ui, tl!("Leading:"), &mut leading, 0.0..=1000.0, suffix, mix.leading);
            let px = style.leading_px;
            apply_value(app, &field, tm!("Text Leading"), &move |r| {
                r.leading = if px { leading } else { leading / 100.0 }
            });
            let mut scale = style.h_scale * 100.0;
            let field = number(ui, tl!("Scale:"), &mut scale, 1.0..=1000.0, "%", mix.h_scale);
            apply_value(app, &field, tm!("Text Scale"), &move |r| r.h_scale = scale / 100.0);
            let mut shift = style.baseline_shift;
            let tip = tl!("Baseline shift: raises the characters, or lowers them when negative");
            let field = number_with_tip(ui, tl!("Baseline:"), tip, &mut shift, -500.0..=500.0, " px", mix.shift);
            apply_value(app, &field, tm!("Text Baseline"), &move |r| r.baseline_shift = shift);
        });
        // Text on a path: how far along the path it starts (Fireworks MX's Text Offset).
        if let Some(d) = app.session.active_doc_mut()
            && let Some((_, offset)) = d.text_path_settings()
        {
            ui.horizontal(|ui| {
                ui.label(tl!("Text offset:"));
                let mut v = offset;
                let field = ui.add(DragValue::new(&mut v).max_decimals(0).suffix(" px"));
                crate::inspector::value_drag(d, &field, tm!("Text Offset"), |d, live| {
                    d.edit_text_path(tm!("Text Offset"), live, |tp| tp.offset = v);
                });
            });
        }
        ui.horizontal(|ui| {
            const MODES: [(u8, &str); 3] = [
                (0, tm!("Smooth Anti-Alias")),
                (1, tm!("Crisp Anti-Alias")),
                (2, tm!("Strong Anti-Alias")),
            ];
            let mut pick = None;
            let name = MODES
                .iter()
                .find(|(v, _)| *v == anti_alias)
                .map_or(MODES[0].1, |(_, n)| n);
            crate::theme::combo("text_aa")
                .width(130.0)
                .selected_text(tl!(name))
                .show_ui(ui, |ui| {
                    for (v, n) in MODES {
                        if ui.selectable_label(v == anti_alias, tl!(n)).clicked() {
                            pick = Some(v);
                        }
                    }
                });
            if let Some(v) = pick {
                app.session.options.text_anti_alias = v;
                set_object(app, tm!("Text Anti-Alias"), &move |t| t.anti_alias = v);
            }
            let mut auto = auto_kern;
            if ui.checkbox(&mut auto, tl!("Auto Kern")).changed() {
                app.session.options.text_auto_kern = auto;
                set_object(app, tm!("Auto Kern"), &move |t| t.auto_kern = auto);
            }
            ui.add_space(8.0);
            for ((label, tip, step, setting), mixed) in paragraph_fields().into_iter().zip(mix.paragraph) {
                let mut value = *setting(&mut style.clone());
                let range = paragraph_range(value);
                let field = number_with_tip(ui, label, tip, &mut value, range, " px", mixed);
                apply_value_to(app, &field, step, &move |r| *setting(r) = value, true);
            }
        });
    });
}

#[cfg(test)]
mod ime_tests {
    use super::*;
    use firecraft_doc::Document;

    /// A new text block being edited, empty.
    fn editing() -> (TextTool, DocState) {
        let mut d = DocState::new(Document::new(200, 100, 72.0, None));
        let mut state = TextTool::default();
        start_block(&mut state, &mut d, &ToolOptions::default(), (10.0, 40.0), (10.0, 40.0));
        (state, d)
    }

    fn text(d: &DocState, state: &TextTool) -> String {
        state.editing.as_ref().and_then(|e| d.text_at(e.r)).map_or_else(String::new, |t| t.text.clone())
    }

    /// Feed `events` (Preedit with no active range) through the composition handling.
    fn feed(d: &mut DocState, e: &mut Editing, events: &[ImeEvent]) {
        for ev in events {
            match ev.clone() {
                ImeEvent::Preedit { text, active_range_chars } => compose(d, e, &text, active_range_chars, false),
                ImeEvent::Commit(text) => compose(d, e, &text, None, true),
                ImeEvent::DeleteSurrounding { before_chars, after_chars } => {
                    delete_surrounding(d, e, before_chars, after_chars);
                }
                ImeEvent::DeleteSurroundingBytes { before_bytes, after_bytes } => {
                    let all = d.text_at(e.r).map_or_else(String::new, |t| t.text.clone());
                    let (b, a) = surrounding_chars(&all, composing_span(e), before_bytes, after_bytes);
                    delete_surrounding(d, e, b, a);
                }
                _ => {}
            }
        }
    }

    fn pre(s: &str) -> ImeEvent {
        ImeEvent::Preedit { text: s.to_owned(), active_range_chars: None }
    }

    fn commit(s: &str) -> ImeEvent {
        ImeEvent::Commit(s.to_owned())
    }

    #[test]
    fn japanese_composes_in_place_and_commits() {
        let (mut state, mut d) = editing();
        let e = state.editing.as_mut().expect("editing");
        feed(&mut d, e, &[pre("か"), pre("かん"), pre("かんじ")]);
        assert_eq!(e.preedit.as_ref().map(|p| p.0.clone()), Some(0..3));
        // Converting: the segment being converted is marked, no caret blinks in it.
        compose(&mut d, e, "漢字", Some(0..2), false);
        assert_eq!(e.preedit_active, Some(0..2));
        feed(&mut d, e, &[commit("漢字")]);
        assert_eq!((e.preedit.is_none(), e.preedit_active.is_none(), e.caret), (true, true, 2));
        assert_eq!(text(&d, &state), "漢字");
    }

    #[test]
    fn korean_commits_each_syllable_and_goes_on_composing() {
        let (mut state, mut d) = editing();
        let e = state.editing.as_mut().expect("editing");
        feed(&mut d, e, &[pre("ㅎ"), pre("하"), pre("한"), commit("한"), pre("ㄱ"), pre("그"), pre("글"), commit("글")]);
        assert_eq!(text(&d, &state), "한글");
    }

    #[test]
    fn the_caret_follows_the_input_method_inside_a_composition() {
        let (mut state, mut d) = editing();
        let e = state.editing.as_mut().expect("editing");
        type_text(&mut d, e, "ab");
        compose(&mut d, e, "xyz", Some(1..1), false);
        assert_eq!((e.caret, e.anchor, e.preedit_active.clone()), (3, 3, None));
        assert_eq!(text(&d, &state), "abxyz");
    }

    #[test]
    fn nothing_composed_leaves_the_selection_alone() {
        // Input methods send an empty composition as they start: it mustn't delete a selection.
        let (mut state, mut d) = editing();
        let e = state.editing.as_mut().expect("editing");
        type_text(&mut d, e, "abc");
        e.anchor = 0;
        feed(&mut d, e, &[pre(""), commit("")]);
        assert_eq!((e.anchor, e.caret), (0, 3));
        assert_eq!(text(&d, &state), "abc");
    }

    #[test]
    fn an_accent_picked_replaces_the_letter_typed() {
        // macOS press-and-hold: "e" typed, then "é" committed with 1 byte before it deleted.
        let (mut state, mut d) = editing();
        let e = state.editing.as_mut().expect("editing");
        type_text(&mut d, e, "ne");
        feed(&mut d, e, &[ImeEvent::DeleteSurroundingBytes { before_bytes: 1, after_bytes: 0 }, commit("é")]);
        assert_eq!(text(&d, &state), "né");
        // Bytes of a character of two count as one character.
        let e = state.editing.as_mut().expect("editing");
        feed(&mut d, e, &[ImeEvent::DeleteSurroundingBytes { before_bytes: 2, after_bytes: 0 }, commit("e")]);
        assert_eq!(text(&d, &state), "ne");
        // Characters, as the browser counts them.
        let e = state.editing.as_mut().expect("editing");
        feed(&mut d, e, &[ImeEvent::DeleteSurrounding { before_chars: 2, after_chars: 0 }, commit("ủ")]);
        assert_eq!(text(&d, &state), "ủ");
    }

    #[test]
    fn deleting_around_a_composition_keeps_it() {
        let (mut state, mut d) = editing();
        let e = state.editing.as_mut().expect("editing");
        type_text(&mut d, e, "abc");
        e.caret = 2;
        e.anchor = 2;
        feed(&mut d, e, &[pre("x"), ImeEvent::DeleteSurrounding { before_chars: 1, after_chars: 1 }]);
        assert_eq!(e.preedit.as_ref().map(|p| p.0.clone()), Some(1..2));
        assert_eq!(text(&d, &state), "ax");
        let e = state.editing.as_mut().expect("editing");
        feed(&mut d, e, &[commit("y")]);
        assert_eq!(text(&d, &state), "ay");
    }

    #[test]
    fn surrounding_bytes_are_counted_in_characters() {
        assert_eq!(surrounding_chars("aé漢b", (3, 3), 5, 0), (2, 0));
        assert_eq!(surrounding_chars("aé漢b", (1, 1), 0, 3), (0, 2), "half of é takes all of it");
        assert_eq!(surrounding_chars("ab", (1, 1), 9, 9), (1, 1), "no further than the text");
        assert_eq!(surrounding_chars("ab", (5, 5), 1, 1), (1, 0), "a span past the end");
    }

    #[test]
    fn a_composition_whose_text_changed_ends_keeping_the_text() {
        let (mut state, mut d) = editing();
        let e = state.editing.as_mut().expect("editing");
        feed(&mut d, e, &[pre("かな")]);
        let r = e.r;
        d.change_text(r, |t| engine::delete(t, 0..1));
        follow_undo(&mut state, &mut d);
        assert!(state.editing.as_ref().is_some_and(|e| e.preedit.is_none()));
        assert!(state.ime_reset, "the input method is told to drop its composition");
        assert_eq!(text(&d, &state), "な");
    }

    #[test]
    fn finishing_during_a_composition_keeps_its_text() {
        let (mut state, mut d) = editing();
        let e = state.editing.as_mut().expect("editing");
        feed(&mut d, e, &[pre("か")]);
        let r = e.r;
        state.finish(&mut d);
        assert!(state.ime_reset);
        assert_eq!(d.text_at(r).map(|t| t.text.clone()).as_deref(), Some("か"));
    }

    #[test]
    fn only_the_input_methods_own_changes_are_its() {
        let (mut state, _d) = editing();
        let e = state.editing.as_mut().expect("editing");
        let snap = |s: &str| IMESurroundingText::from_text(s, s.len(), s.len(), None);
        assert_eq!(change_cause(e, &snap("a")), ImeChangeCause::Other, "the first is Other");
        e.ime_sent = Some((snap("a"), ImeChangeCause::Other));
        e.changed_by = ChangedBy { input_method: true, other: false };
        assert_eq!(change_cause(e, &snap("ab")), ImeChangeCause::InputMethod);
        e.changed_by.other = true;
        assert_eq!(change_cause(e, &snap("ab")), ImeChangeCause::Other, "typed in the same frame");
        e.ime_sent = Some((snap("ab"), ImeChangeCause::InputMethod));
        assert_eq!(change_cause(e, &snap("ab")), ImeChangeCause::InputMethod, "unchanged keeps its cause");
    }
}
