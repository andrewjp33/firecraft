//! The Parameters panel (FireCraft; in the dock where Fireworks MX had Answers): the Live Effect
//! settings marked as parameters (Shift+click a setting's name in an effect's settings popup),
//! each with its own control, a name of the user's choosing (double-click to rename) and a
//! button back to its effect. The document's symbols' parameters are listed too.
//!
//! Each change is one undo step: a drag (slider, colour pop-up) is recorded when the mouse
//! button is released, as elsewhere.

use egui::{Rect, Sense, vec2};
use firecraft_doc::params::Mark;
use firecraft_engine::{Param, ParamRef};

use crate::icons::{self, Glyph};
use crate::{FireCraftApp, theme};

/// The tooltip of a setting's name that can become a parameter.
pub const HINT: &str = tm!("Shift+click: show in the Parameters panel");
/// The same for a setting that is one.
pub const HINT_MARKED: &str = tm!("In the Parameters panel (Shift+click to remove it)");

/// How far right a bold label's second pass is drawn (the UI font has no bold face).
const BOLD_OFFSET: f32 = 0.6;

/// The undo step a panel change is recorded as.
const EDIT_LABEL: &str = tm!("Edit Parameter");

/// How long the setting a parameter's Edit Effect button went to is drawn heavier in its popup,
/// easing back to bold: long enough to outlast the popup's opening animation and be seen.
const FLASH_SECONDS: f64 = 1.0;

fn flash_id() -> egui::Id {
    egui::Id::unique("param_flash")
}

/// Make setting `setting`'s name heavier for a moment in the popup about to open (the Edit Effect
/// button), so it stands out among the other parameters' bold names. It starts when the name is
/// first drawn.
pub fn flash(ctx: &egui::Context, setting: &str) {
    ctx.data_mut(|d| d.insert_temp(flash_id(), (setting.to_owned(), None::<f64>)));
}

/// How much heavier setting `setting`'s name is drawn now (0: not at all, plain bold).
pub fn glow(ui: &egui::Ui, setting: &str) -> f32 {
    let Some((target, start)) = ui.data(|d| d.get_temp::<(String, Option<f64>)>(flash_id())) else {
        return 0.0;
    };
    if target != setting {
        return 0.0;
    }
    let now = ui.input(|i| i.time);
    let Some(start) = start else {
        ui.data_mut(|d| d.insert_temp(flash_id(), (target, Some(now))));
        ui.ctx().request_repaint();
        return 1.0;
    };
    let t = (now - start) / FLASH_SECONDS;
    if t >= 1.0 {
        ui.data_mut(|d| d.remove::<(String, Option<f64>)>(flash_id()));
        return 0.0;
    }
    ui.ctx().request_repaint();
    // Held at first, then eased away (smoothstep, falling).
    (1.0 - t * t * (3.0 - 2.0 * t)) as f32
}

/// Extra weight for text laid out as `galley` at `pos`: copies a fraction of a pixel around it in
/// `color` (the text's own), `strength` (0..1) of the way to their full darkness.
fn paint_heavier(ui: &egui::Ui, pos: egui::Pos2, galley: &std::sync::Arc<egui::Galley>, color: egui::Color32, strength: f32) {
    if strength <= 0.0 {
        return;
    }
    let col = color.gamma_multiply(strength);
    for k in 0..8 {
        let a = k as f32 * std::f32::consts::TAU / 8.0;
        ui.painter().galley(pos + vec2(BOLD_OFFSET + 0.5 * a.cos(), 0.5 * a.sin()), galley.clone(), col);
    }
    ui.painter().galley(pos + vec2(BOLD_OFFSET * 2.0, 0.0), galley.clone(), col);
}

/// [`paint_heavier`] for a label another widget drew at `rect` in `color` (a list's current
/// row).
pub fn heavier_over(ui: &egui::Ui, rect: Rect, text: &str, color: egui::Color32, strength: f32) {
    if strength <= 0.0 {
        return;
    }
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    paint_heavier(ui, rect.min, &galley, color, strength);
}

/// A setting's name in an effect's settings popup: bold when it is a parameter; with `markable`
/// it takes clicks (see [`shift_clicked`]) and says so in its tooltip; `glow` (0..1) draws it
/// heavier ([`flash`]).
pub fn label(ui: &mut egui::Ui, text: &str, bold: bool, markable: bool, glow: f32) -> egui::Response {
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    let extra = if bold { BOLD_OFFSET } else { 0.0 };
    let sense = if markable { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(galley.size() + vec2(extra, 0.0), sense);
    let color = ui.visuals().text_color();
    paint_heavier(ui, rect.min, &galley, color, glow);
    if bold {
        ui.painter().galley(rect.min + vec2(BOLD_OFFSET, 0.0), galley.clone(), color);
    }
    ui.painter().galley(rect.min, galley, color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), text));
    if markable {
        resp.on_hover_text(if bold { tl!(HINT_MARKED) } else { tl!(HINT) })
    } else {
        resp
    }
}

/// Draw `text` again just right of where a label drew it at `rect`: bold, for a label drawn by
/// another widget (a list's current row).
pub fn overstrike(ui: &egui::Ui, rect: Rect, text: &str, color: egui::Color32) {
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    ui.painter().galley(rect.min + vec2(BOLD_OFFSET, 0.0), galley, color);
}

/// Whether a label was Shift+clicked (make its setting a parameter, or stop).
pub fn shift_clicked(ui: &egui::Ui, resp: &egui::Response) -> bool {
    resp.clicked() && ui.input(|i| i.modifiers.shift)
}

/// A new parameter's name: its setting's label without the colon.
pub fn default_name(label: &str) -> String {
    let name = label.trim().trim_end_matches(':').trim();
    if name.is_empty() { tl!("Parameter").to_owned() } else { name.to_owned() }
}

/// The panel's state between frames.
#[derive(Default)]
pub struct ParamsUi {
    /// The parameter being renamed (its mark id) and the name being typed.
    renaming: Option<(u64, String)>,
    /// The parameter being dragged to another place in the list (its mark id).
    dragging: Option<u64>,
    /// The document (id) whose live edit the panel began: recorded when the mouse is released.
    gesture: Option<u64>,
}

/// A parameter's new mark (`None`: no longer a parameter).
type MarkChange = (ParamRef, Option<Mark>);

/// What the user did in the panel this frame.
enum Action {
    Change(usize, firecraft_doc::EffectEntry),
    Rename(usize, String),
    Remove(usize),
    Reveal(usize),
    /// Move item `from` to just before position `to`.
    Move(usize, usize),
}

/// The panel's contents.
pub fn panel(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let active = app.session.active;
    let Some(d) = app.session.docs.get(active) else {
        ui.weak(tl!("No document is open."));
        return;
    };
    let params = d.parameters();
    if params.is_empty() {
        ui.weak(tl!("Shift+click a value's name in an effect's settings to show it here."));
        return;
    }
    let symbol_name = |at: &ParamRef| {
        at.symbol
            .and_then(|id| d.doc.symbols.iter().find(|s| s.id == id))
            .map(|s| s.name.clone())
    };
    let st = &mut app.params_ui;
    let mut action = None;
    let mut rows: Vec<Rect> = Vec::with_capacity(params.len());
    let pal = theme::pal();
    for (i, p) in params.iter().enumerate() {
        let where_ = match symbol_name(&p.at) {
            Some(s) => crate::i18n::trf(
                "{effect} on {object}, in symbol {symbol}",
                &[("effect", crate::i18n::tr_any(&p.entry.name()).trim_end_matches("...")), ("object", &p.object_name), ("symbol", &s)],
            ),
            None => crate::i18n::trf(
                "{effect} on {object}",
                &[("effect", crate::i18n::tr_any(&p.entry.name()).trim_end_matches("...")), ("object", &p.object_name)],
            ),
        };
        let resp = ui.push_id(p.mark.id, |ui| {
            let dragged_here = st.dragging == Some(p.mark.id);
            let fill = if dragged_here { pal.button_active } else { egui::Color32::TRANSPARENT };
            egui::Frame::new()
                .fill(fill)
                .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                .corner_radius(if pal.modern { 4 } else { 0 })
                .inner_margin(egui::Margin::symmetric(3, 2))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    header(ui, st, p, i, &where_, &mut action);
                    let mut e = p.entry.clone();
                    ui.horizontal(|ui| {
                        ui.add_space(GRIP_W);
                        // Long enough a track to set values finely, room left for the number.
                        ui.spacing_mut().slider_width = (ui.available_width() - 64.0).max(48.0);
                        match crate::effects_ui::param_widget(ui, &mut e, &p.at.setting) {
                            Some(true) => action = Some(Action::Change(i, e)),
                            Some(false) => {}
                            None => {
                                ui.weak(tl!("No control for this setting yet"));
                            }
                        }
                    });
                })
                .response
        });
        rows.push(resp.inner.rect);
        ui.add_space(2.0);
    }
    // Dragging a row by its grip: a line where it would go; dropped there on release.
    if let Some(id) = st.dragging
        && let Some(from) = params.iter().position(|p| p.mark.id == id)
    {
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let to = pointer.map(|pos| {
            rows.iter()
                .position(|r| pos.y < r.center().y)
                .unwrap_or(rows.len())
        });
        if let Some(to) = to {
            // In the gap between two rows (above the first, below the last), in the selection
            // colour, as the Layers panel shows where a drag lands.
            let above = to.checked_sub(1).and_then(|i| rows.get(i));
            let y = match (above, rows.get(to)) {
                (Some(a), Some(b)) => (a.bottom() + b.top()) / 2.0,
                (None, Some(b)) => b.top() - 1.0,
                (Some(a), None) => a.bottom() + 1.0,
                (None, None) => 0.0,
            };
            let x = rows.first().map_or(ui.min_rect().x_range(), |r| r.x_range());
            ui.painter().hline(x, y, egui::Stroke::new(2.0, theme::select()));
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if ui.input(|i| !i.pointer.any_down()) {
            st.dragging = None;
            if let Some(to) = to {
                action = Some(Action::Move(from, to));
            }
        }
    } else {
        st.dragging = None;
    }
    if let Some(a) = action {
        apply(app, ui.ctx(), &params, a);
    }
}

/// Width of a row's drag grip.
const GRIP_W: f32 = 10.0;

/// A row's first line: the grip, the name (double-click to rename) and its buttons.
fn header(ui: &mut egui::Ui, st: &mut ParamsUi, p: &Param, i: usize, where_: &str, action: &mut Option<Action>) {
    ui.horizontal(|ui| {
        let (grip, grip_resp) = ui.allocate_exact_size(vec2(GRIP_W, 16.0), Sense::drag());
        let grip_resp = grip_resp.on_hover_text(tl!("Drag to move it up or down the list"));
        let ink = if grip_resp.hovered() || st.dragging == Some(p.mark.id) {
            ui.visuals().strong_text_color()
        } else {
            theme::pal().text_weak
        };
        for (dx, dy) in [(3.0, 4.0), (7.0, 4.0), (3.0, 8.0), (7.0, 8.0), (3.0, 12.0), (7.0, 12.0)] {
            ui.painter().circle_filled(grip.min + vec2(dx, dy), 1.0, ink);
        }
        if grip_resp.drag_started() {
            st.dragging = Some(p.mark.id);
        }
        // Buttons on the right; the name takes the rest.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let remove = icons::glyph_button(ui, Glyph::Trash, 16.0, true)
                .on_hover_text(tl!("Remove from the Parameters panel (the setting keeps its value)"));
            remove.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Remove Parameter")));
            if remove.clicked() {
                *action = Some(Action::Remove(i));
            }
            let edit = icons::glyph_button(ui, Glyph::Pencil, 16.0, true)
                .on_hover_text(crate::i18n::trf("Edit the effect: {where}", &[("where", where_)]));
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Edit Effect")));
            if edit.clicked() {
                *action = Some(Action::Reveal(i));
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                name(ui, st, p, i, where_, action);
            });
        });
    });
}

/// The parameter's name, or the box it is being renamed in.
fn name(ui: &mut egui::Ui, st: &mut ParamsUi, p: &Param, i: usize, where_: &str, action: &mut Option<Action>) {
    if let Some((id, text)) = st.renaming.as_mut()
        && *id == p.mark.id
    {
        let out = egui::TextEdit::singleline(text)
            .desired_width(ui.available_width())
            .show(ui);
        let r = out.response;
        if !r.has_focus() && !r.lost_focus() {
            // Starting: the whole name selected, so typing replaces it.
            r.request_focus();
            let mut state = out.state;
            let all = egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(text.chars().count()),
            );
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), r.id);
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            st.renaming = None;
        } else if r.lost_focus() {
            let new = text.trim().to_owned();
            if !new.is_empty() && new != p.mark.name {
                *action = Some(Action::Rename(i, new));
            }
            st.renaming = None;
        }
        return;
    }
    let shown = if p.mark.name.is_empty() { "(unnamed)" } else { p.mark.name.as_str() };
    let resp = ui
        .add(egui::Label::new(shown).truncate().sense(Sense::click()))
        .on_hover_text(format!("{where_}\n{}", tl!("Double-click to rename")));
    if resp.double_clicked() {
        st.renaming = Some((p.mark.id, p.mark.name.clone()));
    }
    resp.context_menu(|ui| {
        if ui.button(tl!("Rename")).clicked() {
            st.renaming = Some((p.mark.id, p.mark.name.clone()));
            ui.close();
        }
        if ui.button(tl!("Edit Effect")).clicked() {
            *action = Some(Action::Reveal(i));
            ui.close();
        }
        if ui.button(tl!("Remove Parameter")).clicked() {
            *action = Some(Action::Remove(i));
            ui.close();
        }
    });
}

/// Carry out what the user did, on the document holding the parameter (a symbol's, when it is
/// open in the Symbol Editor; otherwise the real document).
fn apply(app: &mut FireCraftApp, ctx: &egui::Context, params: &[Param], action: Action) {
    let active = app.session.active;
    let home = |app: &FireCraftApp, i: usize| params.get(i).and_then(|p| app.session.param_home(active, &p.at));
    match action {
        Action::Change(i, e) => {
            let Some((h, at)) = home(app, i) else { return };
            let Some(d) = app.session.docs.get_mut(h) else { return };
            // A drag (or a typed value) is one undo step; inside an effect's popup, it is part
            // of the popup's editing.
            if !d.in_live_edit() {
                d.begin_live_edit(EDIT_LABEL);
                app.params_ui.gesture = Some(d.id);
            }
            d.set_param_entry(&at, e);
        }
        Action::Rename(i, name) => {
            let (Some((h, at)), Some(p)) = (home(app, i), params.get(i)) else { return };
            let mark = Mark { name, ..p.mark.clone() };
            if let Some(d) = app.session.docs.get_mut(h) {
                d.set_param_marks(&[(at, Some(mark))], tm!("Rename Parameter"));
            }
        }
        Action::Remove(i) => {
            let Some((h, at)) = home(app, i) else { return };
            if let Some(d) = app.session.docs.get_mut(h) {
                d.set_param_marks(&[(at, None)], tm!("Remove Parameter"));
            }
        }
        Action::Move(from, to) => {
            // Grouped by the document holding them: usually one, one undo step.
            let mut by_doc: Vec<(usize, Vec<MarkChange>)> = Vec::new();
            for (k, rank) in firecraft_engine::reorder_ranks(params, from, to) {
                let (Some((h, at)), Some(p)) = (home(app, k), params.get(k)) else { continue };
                let change = (at, Some(Mark { rank, ..p.mark.clone() }));
                match by_doc.iter_mut().find(|(d, _)| *d == h) {
                    Some((_, list)) => list.push(change),
                    None => by_doc.push((h, vec![change])),
                }
            }
            for (h, changes) in by_doc {
                if let Some(d) = app.session.docs.get_mut(h) {
                    d.set_param_marks(&changes, tm!("Move Parameter"));
                }
            }
        }
        Action::Reveal(i) => reveal(app, ctx, params, i),
    }
}

/// The Edit Effect button: show the parameter's object (opening its symbol in the Symbol
/// Editor if it is in one), selected, and its effect's settings popup, the setting glowing for
/// a moment (PS Live Effects: on its sub-effect's page).
fn reveal(app: &mut FireCraftApp, ctx: &egui::Context, params: &[Param], i: usize) {
    let active = app.session.active;
    let Some((h, mut at)) = params.get(i).and_then(|p| app.session.param_home(active, &p.at)) else {
        return;
    };
    if let Some(id) = at.symbol {
        // Opens it (or goes to it if open) and makes it the active document.
        app.session.edit_symbol(h, id);
        at.symbol = None;
    } else {
        app.session.active = h;
    }
    let doc = app.session.active;
    // The popup open now (another effect's) keeps what was done in it.
    if app.effects_ui.editing.is_some() {
        if let Some(d) = app.session.docs.get_mut(doc) {
            d.commit_live_edit();
        }
        app.effects_ui.editing = None;
    }
    let shown = app.session.docs.get_mut(doc).is_some_and(|d| d.reveal_param(&at));
    if !shown {
        return;
    }
    if crate::effects_ui::open_editor(app, at.effect) {
        crate::psfx_ui::show_page(ctx, &at.setting);
        flash(ctx, &at.setting);
    } else {
        app.info(tl!("This effect has no settings FireCraft can edit yet."));
    }
}

/// Record the panel's change in progress once the mouse button is up (call every frame).
pub fn end_gesture(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(id) = app.params_ui.gesture else { return };
    if ctx.input(|i| i.pointer.any_down()) {
        return;
    }
    app.params_ui.gesture = None;
    if let Some(d) = app.session.docs.iter_mut().find(|d| d.id == id)
        && d.live_edit_label() == Some(EDIT_LABEL)
    {
        d.commit_live_edit();
    }
}
