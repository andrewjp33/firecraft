//! The Text menu, in Fireworks MX's order, and its formatting shortcuts. Font, Size, Style and Align
//! change the text being edited, the selected text objects, or the Text tool's settings, like the
//! Property inspector's controls.

use egui::{Button, Key, KeyboardShortcut, Modifiers, ScrollArea};

use firecraft_engine::DocState;
use firecraft_engine::text as engine;

use crate::FireCraftApp;
use crate::menus::{item, todo};
use crate::text_tool::{apply, current_style};

/// Size > presets (Fireworks MX).
const SIZES: [f64; 12] = [
    8.0, 9.0, 10.0, 12.0, 14.0, 18.0, 24.0, 36.0, 48.0, 72.0, 96.0, 120.0,
];
/// Align: value, label, shortcut key (with Ctrl+Alt+Shift).
const ALIGN: [(u8, &str, Key); 5] = [
    (0, tm!("Left"), Key::L),
    (1, tm!("Centered Horizontally"), Key::C),
    (2, tm!("Right"), Key::R),
    (3, tm!("Justified"), Key::J),
    (4, tm!("Stretched"), Key::S),
];
const BIGGEST: f64 = 1000.0;

/// An item with a check mark when `checked`.
fn check(ui: &mut egui::Ui, checked: bool, label: &str, shortcut: &str) -> bool {
    let clicked = ui
        .add(Button::selectable(checked, label).shortcut_text(shortcut))
        .clicked();
    if clicked {
        ui.close();
    }
    clicked
}

fn set_size(app: &mut FireCraftApp, size: f64) {
    apply(app, tm!("Text Size"), &move |r| r.size = size);
}

fn plain(app: &mut FireCraftApp) {
    let mx = crate::text_tool::mx_text(app);
    apply(app, tm!("Text Style"), &move |r| {
        engine::set_bold(r, false, mx);
        engine::set_italic(r, false, mx);
        r.underline = false;
    });
}

fn align(app: &mut FireCraftApp, value: u8) {
    crate::text_tool::apply_paragraph(app, tm!("Text Align"), &move |r| r.align = value);
}

pub fn menu(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let mx = crate::text_tool::mx_text(app);
    let mut style = engine::shown_run(&current_style(app).0, mx);
    // Nothing is checked for a value the selection has several of.
    let mix = crate::text_tool::mixed(app);
    if mix.font {
        style.font.clear();
    }
    if mix.size {
        style.size = -1.0;
    }
    if mix.align {
        style.align = u8::MAX;
    }
    style.bold &= !mix.bold;
    style.italic &= !mix.italic;
    style.underline &= !mix.underline;
    let mut font = None;
    ui.menu_button(tl!("Font"), |ui| {
        let fonts = app.font_list();
        ScrollArea::vertical().max_height(480.0).show(ui, |ui| {
            for name in fonts.names.iter() {
                if check(ui, *name == style.font, fonts.shown(name), "") {
                    font = Some(name.clone());
                }
            }
        });
    });
    if let Some(name) = font {
        app.platform.load_installed_font(&name);
        apply(app, tm!("Text Font"), &move |r| engine::set_family(r, &name));
    }
    ui.menu_button(tl!("Size"), |ui| {
        if item(ui, tl!("Other..."), "", true) {
            app.text_tool.other_size = Some(style.size);
        }
        if item(ui, tl!("Smaller"), "", true) {
            apply(app, tm!("Text Size"), &|r| r.size = (r.size - 1.0).max(1.0));
        }
        if item(ui, tl!("Larger"), "", true) {
            apply(app, tm!("Text Size"), &|r| r.size = (r.size + 1.0).min(BIGGEST));
        }
        ui.separator();
        for size in SIZES {
            if check(ui, style.size == size, &format!("{size}"), "") {
                set_size(app, size);
            }
        }
    });
    ui.menu_button(tl!("Style"), |ui| {
        let none =
            !style.bold && !style.italic && !style.underline && !(mix.bold || mix.italic || mix.underline);
        if check(ui, none, tl!("Plain"), "Ctrl+Alt+Shift+P") {
            plain(app);
        }
        ui.separator();
        let (bold, italic, underline) = (style.bold, style.italic, style.underline);
        if check(ui, bold, tl!("Bold"), "Ctrl+Alt+Shift+B") {
            apply(app, tm!("Text Style"), &move |r| engine::set_bold(r, !bold, mx));
        }
        if check(ui, italic, tl!("Italic"), "Ctrl+Alt+Shift+I") {
            apply(app, tm!("Text Style"), &move |r| engine::set_italic(r, !italic, mx));
        }
        if check(ui, underline, tl!("Underline"), "Ctrl+Alt+Shift+U") {
            apply(app, tm!("Text Style"), &move |r| r.underline = !underline);
        }
    });
    ui.menu_button(tl!("Align"), |ui| {
        for (value, label, key) in ALIGN {
            if check(
                ui,
                style.align == value,
                tl!(label),
                &format!("Ctrl+Alt+Shift+{key:?}"),
            ) {
                align(app, value);
            }
        }
        ui.separator();
        // For vertical text (same alignment values, down the columns).
        let vertical = matches!(
            app.session
                .active_doc()
                .and_then(|d| d.selected_text_orientation()),
            Some(1 | 3)
        );
        for (value, label) in [
            (0u8, tl!("Top")),
            (1, tl!("Centered Vertically")),
            (2, tl!("Bottom")),
            (3, tl!("Justified Vertically")),
            (4, tl!("Stretched Vertically")),
        ] {
            let clicked = ui
                .add_enabled(
                    vertical,
                    Button::selectable(vertical && style.align == value, label),
                )
                .clicked();
            if clicked {
                ui.close();
                align(app, value);
            }
        }
    });
    ui.separator();
    if item(ui, tl!("Editor..."), "", crate::text_editor::can_open(app)) {
        crate::text_editor::open(app);
    }
    ui.separator();
    let (can_attach, on_path, mode) = app.session.active_doc().map_or((false, false, None), |d| {
        (
            d.can_attach_text(),
            d.has_text_on_path(),
            d.text_path_settings().map(|(m, _)| m),
        )
    });
    if item(ui, tl!("Attach to Path"), "Ctrl+Shift+Y", can_attach) {
        attach(app);
    }
    if item(ui, tl!("Detach from Path"), "", on_path) {
        with_doc(app, DocState::detach_text_from_path);
    }
    ui.menu_button(tl!("Orientation"), |ui| {
        for (value, label) in [
            (0u8, tl!("Rotate Around Path")),
            (1, tl!("Vertical")),
            (2, tl!("Skew Vertical")),
            (3, tl!("Skew Horizontal")),
        ] {
            let clicked = ui
                .add_enabled(on_path, Button::selectable(mode == Some(value), label))
                .clicked();
            if clicked {
                ui.close();
                with_doc(app, |d| {
                    d.edit_text_path(tm!("Text Orientation"), false, |tp| tp.mode = value)
                });
            }
        }
    });
    if item(ui, tl!("Reverse Direction"), "", on_path) {
        with_doc(app, DocState::reverse_text_path);
    }
    ui.separator();
    let can_convert = app.session.active_doc().is_some_and(|d| d.can_convert_text());
    if item(ui, tl!("Convert to Paths"), "Ctrl+Shift+P", can_convert) {
        convert_to_paths(app);
    }
    ui.separator();
    todo(ui, tl!("Check Spelling..."), "Shift+F7");
    todo(ui, tl!("Spelling Setup..."), "");
}

/// Size > Other...: a size to type; and the Text Editor.
pub fn dialogs(app: &mut FireCraftApp, ctx: &egui::Context) {
    crate::text_editor::show(app, ctx);
    let Some(mut size) = app.text_tool.other_size else {
        return;
    };
    let (mut ok, mut cancel) = (false, false);
    egui::Window::new(tl!("Text Size"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(tl!("Size:"));
                let field = ui.add(
                    egui::DragValue::new(&mut size)
                        .range(1.0..=BIGGEST)
                        .max_decimals(1),
                );
                if !field.has_focus() && !field.lost_focus() && ui.memory(|m| m.focused().is_none()) {
                    field.request_focus();
                }
                ok = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            });
            ui.horizontal(|ui| {
                ok |= ui.button(tl!("OK")).clicked();
                cancel = ui.button(tl!("Cancel")).clicked();
            });
        });
    cancel |= ctx.input(|i| i.key_pressed(Key::Escape));
    app.text_tool.other_size = Some(size);
    if ok {
        app.text_tool.other_size = None;
        set_size(app, size);
    } else if cancel {
        app.text_tool.other_size = None;
    }
}

fn with_doc(app: &mut FireCraftApp, f: impl FnOnce(&mut DocState)) {
    if let Some(d) = app.session.active_doc_mut() {
        app.text_tool.finish(d);
        f(d);
    }
}

/// Text > Attach to Path.
fn attach(app: &mut FireCraftApp) {
    with_doc(app, DocState::attach_text_to_path);
}

/// Text > Convert to Paths (finishing any text being edited first).
fn convert_to_paths(app: &mut FireCraftApp) {
    if let Some(d) = app.session.active_doc_mut() {
        app.text_tool.finish(d);
        d.convert_text_to_paths();
    }
}

/// Text commands' keys that work on the selection, not while typing.
pub fn command_shortcuts(app: &mut FireCraftApp, ctx: &egui::Context) {
    let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
    if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(cmd_shift, Key::P))) {
        convert_to_paths(app);
    }
    if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(cmd_shift, Key::Y))) {
        attach(app);
    }
    // Fireworks MX's shortcut file has Ctrl+Shift+E for the Text Editor.
    if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(cmd_shift, Key::E)))
        && crate::text_editor::can_open(app)
    {
        crate::text_editor::open(app);
    }
}

/// Fireworks MX's formatting keys. They also work while text is being edited.
pub fn shortcuts(app: &mut FireCraftApp, ctx: &egui::Context) {
    let all = Modifiers::COMMAND | Modifiers::ALT | Modifiers::SHIFT;
    let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
    let mx = crate::text_tool::mx_text(app);
    let style = engine::shown_run(&current_style(app).0, mx);
    if pressed(all, Key::P) || pressed(Modifiers::NONE, Key::F5) {
        plain(app);
    }
    let (bold, italic, underline) = (style.bold, style.italic, style.underline);
    if pressed(all, Key::B) || pressed(Modifiers::NONE, Key::F6) {
        apply(app, tm!("Text Style"), &move |r| engine::set_bold(r, !bold, mx));
    }
    if pressed(all, Key::I) || pressed(Modifiers::NONE, Key::F7) {
        apply(app, tm!("Text Style"), &move |r| engine::set_italic(r, !italic, mx));
    }
    if pressed(all, Key::U) {
        apply(app, tm!("Text Style"), &move |r| r.underline = !underline);
    }
    for (value, _, key) in ALIGN {
        if pressed(all, key) {
            align(app, value);
        }
    }
}

/// Commands > Text: the case commands (Fireworks CS6's three, as one section; commands added
/// later go below it) and whether they follow the interface language's rules.
pub fn case_commands(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let editing = app.text_tool.editing.is_some();
    let any = editing || app.session.active_doc().is_some_and(|d| !d.selection.is_empty());
    for (case, label, step) in [
        (engine::TextCase::Upper, tl!("UPPERCASE"), tm!("Uppercase")),
        (engine::TextCase::Lower, tl!("lowercase"), tm!("Lowercase")),
        (engine::TextCase::Title, tl!("Title Case"), tm!("Title Case")),
    ] {
        if item(ui, label, "", any) {
            change_case(app, case, step);
        }
    }
    let mut v = app.prefs.text_case_language;
    if ui
        .checkbox(&mut v, tl!("Use Language for Text Case"))
        .on_hover_text(tl!("Changes case by the selected language's rules (Turkish İ and ı, for example). Off: as Fireworks CS6 does."))
        .changed()
    {
        app.prefs.text_case_language = v;
    }
    // Commands added later (Lorem ipsum...) go below this section, after a separator.
}

/// Change the case of the characters selected in the text being edited (all of it with only a
/// caret), else of the selected text objects and the text in selected groups.
fn change_case(app: &mut FireCraftApp, case: engine::TextCase, step: &'static str) {
    let language = app
        .prefs
        .text_case_language
        .then(|| crate::i18n::code(crate::i18n::current()));
    let FireCraftApp {
        session, text_tool, ..
    } = app;
    let Some(d) = session.active_doc_mut() else {
        return;
    };
    if let Some(e) = text_tool.editing.as_mut()
        && d.text_at(e.r).is_some()
    {
        let mut range = e.range();
        if range.is_empty() {
            range = 0..d.text_at(e.r).map_or(0, engine::char_count);
        }
        let mut end = range.end;
        d.change_text(e.r, |t| end = engine::change_case(t, range.clone(), case, language));
        e.anchor = range.start;
        e.caret = end;
        e.changed = true;
        return;
    }
    d.change_case_of_selection(step, case, language);
}
