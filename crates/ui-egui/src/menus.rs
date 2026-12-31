//! Menu bar (Fireworks MX's menus, in order) and keyboard shortcuts.
//!
//! Items FireCraft does not implement yet are shown disabled so the menus read like Fireworks'
//! and the gaps are visible. "Send to"/"Launch and Edit" integrations with other applications are
//! intentionally out of scope (see docs/roadmap.md).

use egui::{Button, Key, KeyboardShortcut, Modifiers};
use firecraft_doc::auto_shape::ShapeKind;
use firecraft_engine::{Align, Arrange, DocState, Tool, Turn};

use crate::FireCraftApp;
use crate::SaveTarget;

pub(crate) fn item(ui: &mut egui::Ui, label: &str, shortcut: &str, enabled: bool) -> bool {
    let clicked = ui
        .add_enabled(enabled, Button::new(label).shortcut_text(crate::i18n::shortcut(shortcut)))
        .clicked();
    if clicked {
        ui.close();
    }
    clicked
}

pub(crate) fn todo(ui: &mut egui::Ui, label: &str, shortcut: &str) {
    ui.add_enabled(false, Button::new(label).shortcut_text(crate::i18n::shortcut(shortcut)))
        .on_disabled_hover_text(tl!("Not implemented yet"));
}

pub fn menu_bar(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let has_doc = app.session.active_doc().is_some();
    let can_undo = app.session.active_doc().is_some_and(|d| d.history.can_undo() || d.stroke_paused());
    let can_redo = app.session.active_doc().is_some_and(|d| d.history.can_redo());
    let undo_label = app
        .session
        .active_doc()
        .and_then(|d| d.live_edit_label().filter(|_| d.stroke_paused()).or(d.history.next_undo()).map(|l| crate::i18n::trf("Undo {step}", &[("step", crate::i18n::tr_any(l))])))
        .unwrap_or_else(|| tl!("Can't Undo").into());
    let redo_label = app
        .session
        .active_doc()
        .and_then(|d| d.history.next_redo().map(|l| crate::i18n::trf("Redo {step}", &[("step", crate::i18n::tr_any(l))])))
        .unwrap_or_else(|| tl!("Can't Redo").into());
    let has_pixels = app.session.active_doc().is_some_and(|d| d.pixels.is_some());
    let has_objects = app.session.active_doc().is_some_and(|d| !d.selection.is_empty());
    let several = app.session.active_doc().is_some_and(|d| d.selection.len() >= 2);
    let can_group = app.session.active_doc().is_some_and(|d| d.can_group());
    let can_ungroup = app.session.active_doc().is_some_and(|d| d.can_ungroup());
    let can_flatten = app.session.active_doc().is_some_and(|d| d.can_flatten_selection());
    let can_merge = app.session.active_doc().is_some_and(|d| d.can_merge_down());
    let can_flatten_layers = app.session.active_doc().is_some_and(|d| d.can_flatten_layers());
    let can_paste = has_doc && can_paste(app);
    let has_sel = app
        .session
        .active_doc()
        .is_some_and(|d| !d.selection.is_empty() || d.pixels.is_some());

    egui::MenuBar::new()
        .style(crate::theme::menu_bar_style())
        .config(crate::theme::menu_config())
        .ui(ui, |ui| {
        crate::theme::bar_menu(ui, tl!("File"), |ui| {
            if item(ui, tl!("New..."), NEW_KEY, true) {
                open_new_doc(app);
            }
            if item(ui, tl!("Open..."), "Ctrl+O", true) {
                open(app);
            }
            open_recent_menu(app, ui);
            todo(ui, tl!("Reconstitute Table..."), "");
            todo(ui, tl!("Scan"), "");
            if item(ui, tl!("Close"), CLOSE_KEY, has_doc) {
                let i = app.session.active;
                app.request_close(i);
            }
            ui.separator();
            if item(ui, tl!("Save"), "Ctrl+S", has_doc) {
                save(app, false);
            }
            if item(ui, tl!("Save As..."), "Ctrl+Shift+S", has_doc) {
                save(app, true);
            }
            todo(ui, tl!("Save a Copy..."), "");
            if item(ui, tl!("Revert"), "", app.revert_path().is_some())
                && let Some(d) = app.session.active_doc()
            {
                app.dialogs.revert = Some((d.id, d.doc.title()));
            }
            ui.separator();
            todo(ui, tl!("Import..."), "Ctrl+R");
            if item(ui, tl!("Export..."), "Ctrl+Shift+R", has_doc) {
                export(app);
            }
            let several = app.session.active_doc().is_some_and(|d| d.page_list().len() > 1);
            if item(ui, tl!("Export Pages..."), "", several) {
                export_pages(app, None);
            }
            todo(ui, tl!("Export Preview..."), "Ctrl+Shift+X");
            todo(ui, tl!("Update HTML..."), "");
            ui.separator();
            todo(ui, tl!("Export Wizard..."), "");
            todo(ui, tl!("Batch Process..."), "");
            todo(ui, tl!("Preview in Browser"), "");
            ui.separator();
            todo(ui, tl!("Print..."), "Ctrl+P");
            todo(ui, tl!("HTML Setup..."), "");
            ui.separator();
            if item(ui, tl!("Exit"), "Ctrl+Q", true) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
        crate::theme::bar_menu(ui, tl!("Edit"), |ui| {
            if item(ui, &undo_label, "Ctrl+Z", can_undo) {
                with_doc(app, |d| d.undo());
            }
            if item(ui, &redo_label, "Ctrl+Y", can_redo) {
                with_doc(app, |d| d.redo());
            }
            ui.separator();
            ui.menu_button(tl!("Insert"), |ui| {
                if item(ui, tl!("New Layer"), "", has_doc) {
                    with_doc(app, |d| d.new_layer());
                }
                let can = app.session.active_doc().is_some_and(DocState::can_add_sublayer);
                if item(ui, tl!("New Sublayer"), "", can) {
                    with_doc(app, |d| d.new_sublayer());
                }
                if item(ui, tl!("New Page"), "", app.session.active_doc().is_some_and(|d| d.symbol_link.is_none())) {
                    crate::panels::new_page(app);
                }
                ui.separator();
                if item(ui, tl!("Empty Bitmap"), "", has_doc) {
                    with_doc(app, |d| d.insert_empty_bitmap());
                }
                if item(ui, tl!("Bitmap Via Copy"), "", has_bitmap_pixels(app)) {
                    with_doc(app, |d| d.bitmap_via(false));
                }
                if item(ui, tl!("Bitmap Via Cut"), "", has_bitmap_pixels(app)) {
                    with_doc(app, |d| d.bitmap_via(true));
                }
            });
            todo(ui, tl!("Libraries"), "");
            todo(ui, tl!("Find and Replace..."), "Ctrl+F");
            ui.separator();
            if item(ui, tl!("Cut"), "Ctrl+X", has_sel) {
                copy(app, ui.ctx(), true);
            }
            if item(ui, tl!("Copy"), "Ctrl+C", has_sel) {
                copy(app, ui.ctx(), false);
            }
            if item(ui, tl!("Paste"), "Ctrl+V", can_paste) {
                menu_paste(app, PasteKind::Paste);
            }
            if item(ui, tl!("Clear"), "Backspace", has_sel) {
                delete_selection(app);
            }
            ui.separator();
            paste_mask_items(app, ui, can_paste);
            ui.separator();
            if item(ui, tl!("Duplicate"), "Ctrl+Alt+D", has_objects) {
                with_doc(app, |d| d.duplicate(true));
            }
            if item(ui, tl!("Clone"), "Ctrl+Shift+D", has_objects) {
                with_doc(app, |d| d.duplicate(false));
            }
            ui.separator();
            crop_items(app, ui);
            ui.separator();
            if item(ui, tl!("Preferences..."), "Ctrl+U", true) {
                app.dialogs.prefs = true;
            }
            todo(ui, tl!("Keyboard Shortcuts..."), "");
        });
        crate::theme::bar_menu(ui, tl!("View"), |ui| {
            if item(ui, tl!("Zoom In"), "Ctrl+=", has_doc) {
                zoom(app, 2.0);
            }
            if item(ui, tl!("Zoom Out"), "Ctrl+-", has_doc) {
                zoom(app, 0.5);
            }
            if item(ui, "100%", "Ctrl+1", has_doc) {
                with_doc(app, |d| d.zoom = 1.0);
            }
            if item(ui, tl!("Fit All"), "Ctrl+0", has_doc) {
                fit(app);
            }
            ui.separator();
            todo(ui, tl!("Rulers"), "Ctrl+Alt+R");
            todo(ui, tl!("Grid"), "");
            todo(ui, tl!("Guides"), "");
            ui.separator();
            let tools = app.prefs.show_tools && app.prefs.show_properties && app.prefs.show_dock;
            if item(ui, if tools { tl!("Hide Panels") } else { tl!("Show Panels") }, "F4", true) {
                toggle_panels(app);
            }
            ui.separator();
            // FireCraft: the interface's look (also in Edit > Preferences).
            ui.menu_button(tl!("Theme"), |ui| {
                let system = crate::theme::system_dark(ui.ctx());
                let shown = app.prefs.theme.resolve(app.prefs.theme_follow_system, system);
                for t in crate::theme::ThemeKind::ALL {
                    if ui.radio(shown == t, crate::i18n::tr_any(t.label())).clicked() {
                        app.prefs.choose_theme(t, system);
                        ui.close();
                    }
                }
                ui.separator();
                let follow =
                    egui::Checkbox::new(&mut app.prefs.theme_follow_system, tl!("Read Dark Mode from System"));
                if ui
                    .add_enabled(system.is_some(), follow)
                    .on_hover_text(tl!(FOLLOW_SYSTEM_TIP))
                    .on_disabled_hover_text(tl!(FOLLOW_SYSTEM_UNKNOWN))
                    .changed()
                {
                    ui.close();
                }
            });
        });
        crate::theme::bar_menu(ui, tl!("Select"), |ui| {
            if item(ui, tl!("Select All"), "Ctrl+A", has_doc) {
                with_doc(app, |d| d.select_all());
            }
            if item(ui, tl!("Deselect"), "Ctrl+D", has_sel) {
                with_doc(app, |d| d.deselect());
            }
            if item(ui, tl!("Superselect"), "Ctrl+Right", has_sel) {
                with_doc(app, |d| d.superselect());
            }
            if item(ui, tl!("Subselect"), "Ctrl+Left", has_sel) {
                with_doc(app, |d| d.subselect());
            }
            ui.separator();
            todo(ui, tl!("Select Similar"), "");
            if item(ui, tl!("Select Inverse"), "Ctrl+Shift+I", has_pixels) {
                with_doc(app, |d| d.select_inverse());
            }
            if item(ui, tl!("Feather..."), "", has_pixels) {
                app.dialogs.feather = Some(10);
            }
            ui.separator();
            if item(ui, tl!("Expand Marquee..."), "", has_pixels) {
                crate::dialogs::MarqueeBy::open(app, firecraft_engine::MarqueeResize::Expand);
            }
            if item(ui, tl!("Contract Marquee..."), "", has_pixels) {
                crate::dialogs::MarqueeBy::open(app, firecraft_engine::MarqueeResize::Contract);
            }
            if item(ui, tl!("Border Marquee..."), "", has_pixels) {
                crate::dialogs::MarqueeBy::open(app, firecraft_engine::MarqueeResize::Border);
            }
            if item(ui, tl!("Smooth Marquee..."), "", has_pixels) {
                crate::dialogs::MarqueeBy::open(app, firecraft_engine::MarqueeResize::Smooth);
            }
            // Fireworks CS (not in MX).
            ui.separator();
            let can = app.session.active_doc().is_some_and(DocState::can_convert_marquee_to_path);
            if item(ui, tl!("Convert Marquee to Path..."), "", can) {
                let opts = app.session.options.trace;
                app.dialogs.marquee_path =
                    app.session.active_doc().and_then(|d| crate::dialogs::MarqueePath::open(d, opts));
            }
        });
        crate::theme::bar_menu(ui, tl!("Modify"), |ui| {
            ui.menu_button(tl!("Canvas"), |ui| canvas_items(app, ui));
            ui.menu_button(tl!("Animation"), |ui| animation_items(app, ui));
            ui.menu_button(tl!("Symbol"), |ui| symbol_items(app, ui, has_objects));
            todo(ui, tl!("Pop-up Menu"), "");
            ui.separator();
            ui.menu_button(tl!("Mask"), |ui| mask_items(app, ui));
            todo(ui, tl!("Selective JPEG"), "");
            ui.separator();
            if item(ui, tl!("Flatten Selection"), FLATTEN_KEY, can_flatten) {
                with_doc(app, |d| d.flatten_selection());
            }
            if item(ui, tl!("Merge Down"), "Ctrl+E", can_merge) {
                with_doc(app, |d| d.merge_down());
            }
            if item(ui, tl!("Flatten Layers"), "", can_flatten_layers) {
                with_doc(app, |d| d.flatten_layers());
            }
            ui.separator();
            ui.menu_button(tl!("Transform"), |ui| transform_items(app, ui, has_objects));
            ui.menu_button(tl!("Arrange"), |ui| arrange_items(app, ui, has_objects));
            ui.menu_button(tl!("Align"), |ui| {
                for (label, key, how) in ALIGN {
                    let enabled = match how {
                        Align::DistributeWidths | Align::DistributeHeights => {
                            app.session.active_doc().is_some_and(|d| d.selection.len() >= 3)
                        }
                        _ => has_objects,
                    };
                    if item(ui, tl!(label), key, enabled) {
                        with_doc(app, |d| d.align(how));
                    }
                }
            });
            ui.separator();
            // Fireworks CS (not in MX).
            let can = app.session.active_doc().is_some_and(DocState::can_convert_path_to_marquee);
            if item(ui, tl!("Convert Path to Marquee..."), "", can) {
                app.dialogs.path_marquee = Some(app.session.options.path_marquee_edge);
                // Fireworks CS6 (2026-12-11): the transform tools give way to the Pointer as the
                // dialog opens; the Subselection tool stays.
                if matches!(app.session.tool, Tool::Scale | Tool::Skew | Tool::Distort | Tool::NineSlice) {
                    app.session.tool = Tool::Pointer;
                }
            }
            ui.menu_button(tl!("Combine Paths"), |ui| combine_items(app, ui));
            todo(ui, tl!("Alter Path"), "");
            ui.separator();
            if item(ui, tl!("Group"), "Ctrl+G", can_group) {
                with_doc(app, |d| d.group());
            }
            if item(ui, tl!("Ungroup"), "Ctrl+Shift+G", can_ungroup) {
                with_doc(app, |d| d.ungroup());
            }
            let _ = several;
        });
        crate::theme::bar_menu(ui, tl!("Text"), |ui| crate::text_menu::menu(app, ui));
        crate::theme::bar_menu(ui, tl!("Commands"), |ui| {
            todo(ui, tl!("Manage Saved Commands..."), "");
            todo(ui, tl!("Run Script..."), "");
            ui.separator();
            ui.menu_button(tl!("Creative"), |ui| {
                // Fireworks CS6's Auto Vector Mask: the same eight masks (docs/behavior/masks.md).
                let can = app.session.active_doc().is_some_and(|d| d.fade_target().is_some());
                if item(ui, tl!("Fade Image..."), "", can) {
                    let options = app.session.options.clone();
                    app.dialogs.fade =
                        app.session.active_doc().and_then(|d| crate::fade_dialog::FadeDialog::open(d, options));
                }
            });
            ui.menu_button(tl!("Text"), |ui| crate::text_menu::case_commands(app, ui));
            ui.weak(tl!("JavaScript commands (Fireworks API) are on the roadmap."));
        });
        crate::theme::bar_menu(ui, tl!("Filters"), |ui| crate::effects_ui::filters_menu(app, ui));
        crate::theme::bar_menu(ui, tl!("Window"), |ui| {
            let mut v = app.prefs.show_tools;
            if ui.checkbox(&mut v, tl!("Tools")).changed() {
                app.prefs.show_tools = v;
            }
            let mut v = app.prefs.show_properties;
            if ui.checkbox(&mut v, tl!("Properties")).changed() {
                app.prefs.show_properties = v;
            }
            let mut v = app.prefs.show_dock;
            if ui
                .checkbox(&mut v, tl!("Panels (Optimize, Layers, Frames, History...)"))
                .changed()
            {
                app.prefs.show_dock = v;
            }
            ui.separator();
            if item(ui, tl!("Align"), "", true) {
                crate::panels::show_align(app, ui.ctx());
            }
            ui.separator();
            let mut tabs = app.prefs.tabs;
            if ui.checkbox(&mut tabs, tl!("Documents in Tabs")).changed() {
                app.prefs.tabs = tabs;
            }
            let windows = !app.prefs.tabs && has_doc;
            for (label, how) in [
                (tm!("Cascade"), crate::canvas::Arrangement::Cascade),
                (tm!("Tile Horizontal"), crate::canvas::Arrangement::TileHorizontal),
                (tm!("Tile Vertical"), crate::canvas::Arrangement::TileVertical),
            ] {
                if item(ui, tl!(label), "", windows) {
                    crate::canvas::arrange(app, how);
                }
            }
            ui.separator();
            let titles: Vec<String> = app
                .session
                .docs
                .iter()
                .map(|d| format!("{} @ {:.0}%", d.doc.title(), d.zoom * 100.0))
                .collect();
            for (i, t) in titles.iter().enumerate() {
                if ui
                    .radio(i == app.session.active, format!("{} {t}", i + 1))
                    .clicked()
                {
                    app.session.active = i;
                    ui.close();
                }
            }
        });
        crate::theme::bar_menu(ui, tl!("Help"), |ui| {
            language_menu(app, ui);
            ui.separator();
            if item(ui, tl!("About FireCraft"), "", true) {
                app.dialogs.about = true;
            }
        });
    });
}

/// Help > Language: first in the last menu, where someone searching every menu for it ends up.
/// A globe and the English word beside the translated one, so it is found whatever language the
/// interface is in; each language is listed by its own name.
fn language_menu(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let word = tl!("Language");
    let label = if word == "Language" { word.to_owned() } else { format!("{word} (Language)") };
    // Room for the globe before the text.
    let font = egui::TextStyle::Button.resolve(ui.style());
    let space = ui.fonts_mut(|f| f.glyph_width(&font, ' ')).max(1.0);
    let glyph = font.size;
    let pad = " ".repeat(((glyph + 4.0) / space).ceil() as usize);
    let r = ui.menu_button(format!("{pad}{label}"), |ui| language_items(&mut app.prefs.language, ui));
    // Named by its label, without the room left for the globe.
    r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let rect = r.response.rect;
    let at = egui::Rect::from_min_size(
        egui::pos2(rect.left() + ui.spacing().button_padding.x, rect.center().y - glyph / 2.0),
        egui::vec2(glyph, glyph),
    );
    let color = ui.style().interact(&r.response).text_color();
    crate::icons::paint_glyph(ui.painter(), at, crate::icons::Glyph::Globe, color);
}

/// The interface languages (Help > Language, Preferences): the system's, then each one.
pub(crate) fn language_items(setting: &mut String, ui: &mut egui::Ui) {
    let auto = setting.as_str() == crate::i18n::AUTO;
    let system = crate::i18n::I18N.system_lang();
    let system_name = crate::i18n::languages()
        .into_iter()
        .find(|(l, _)| *l == system)
        .map_or("English", |(_, n)| n);
    let text = crate::i18n::trf("System language ({language})", &[("language", system_name)]);
    if ui.radio(auto, text).clicked() {
        *setting = crate::i18n::AUTO.to_owned();
        ui.close();
    }
    ui.separator();
    let current = crate::i18n::current();
    for (lang, name) in crate::i18n::languages() {
        if ui.radio(!auto && lang == current, name).clicked() {
            *setting = crate::i18n::code(lang).to_owned();
            ui.close();
        }
    }
}

/// Modify > Canvas (also the canvas context menu's Modify Canvas).
fn canvas_items(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let has_doc = app.session.active_doc().is_some();
    // In Fireworks MX's order.
    if item(ui, tl!("Image Size..."), "", has_doc) {
        app.dialogs.open_image_size(app.session.active_doc());
    }
    if item(ui, tl!("Canvas Size..."), "", has_doc) {
        app.dialogs.open_canvas_size(app.session.active_doc());
    }
    if item(ui, tl!("Canvas Color..."), "", has_doc) {
        app.dialogs.canvas_color = true;
    }
    todo(ui, tl!("Fit Canvas"), "");
    todo(ui, tl!("Rotate 180°"), "");
}

/// Modify > Symbol (also in the canvas context menu).
fn symbol_items(app: &mut FireCraftApp, ui: &mut egui::Ui, has_objects: bool) {
    let can_convert = has_objects && app.session.active_doc().is_some_and(firecraft_engine::DocState::can_convert_to_symbol);
    if item(ui, tl!("Convert to Symbol..."), "F8", can_convert) {
        app.dialogs.symbol_properties = Some(crate::dialogs::SymbolProperties::convert());
    }
    let instance = app
        .session
        .active_doc()
        .and_then(|d| d.selection.first().and_then(|r| d.instance_symbol(*r)));
    if item(ui, tl!("Edit Symbol"), "", instance.is_some()) {
        let i = app.session.active;
        if let Some(id) = instance {
            app.session.edit_symbol(i, id);
        }
    }
    todo(ui, tl!("Tween Instances..."), "");
    if item(
        ui,
        tl!("Break Apart"),
        "",
        app.session.active_doc().is_some_and(|d| d.can_break_apart()),
    ) {
        with_doc(app, |d| d.break_apart());
    }
}

/// Modify > Transform (also in the canvas context menu).
fn transform_items(app: &mut FireCraftApp, ui: &mut egui::Ui, has_objects: bool) {
    for (label, key, tool) in [
        (tm!("Free Transform"), TRANSFORM_KEY, Tool::Scale),
        (tm!("Scale"), "", Tool::Scale),
        (tm!("Skew"), "", Tool::Skew),
        (tm!("Distort"), "", Tool::Distort),
    ] {
        if item(ui, tl!(label), key, has_objects) {
            app.session.tool = tool;
        }
    }
    ui.separator();
    if item(ui, tl!("Numeric Transform..."), "Ctrl+Shift+T", has_objects) {
        app.dialogs.open_numeric(app.session.active_doc(), app.prefs.scale_textures);
    }
    ui.separator();
    for (label, key, how) in TURNS {
        if item(ui, tl!(label), key, has_objects) {
            with_doc(app, |d| d.turn(how));
        }
    }
}

/// Modify > Animation (also in the canvas context menu), as in Fireworks MX: Animate Selection
/// for objects, Settings and Remove Animation for an animation symbol.
fn animation_items(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let doc = app.session.active_doc();
    let can_animate = doc.is_some_and(|d| d.can_animate_selection());
    let animation = doc.is_some_and(|d| d.selected_animation().is_some());
    if item(ui, tl!("Animate Selection..."), "Alt+Shift+F8", can_animate) || item(ui, tl!("Settings..."), "", animation) {
        app.dialogs.animate = app.session.active_doc().and_then(crate::dialogs::AnimateDialog::for_doc);
    }
    ui.separator();
    if item(ui, tl!("Remove Animation"), "", animation) {
        with_doc(app, |d| d.remove_animation());
    }
}

/// Modify > Arrange (also in the canvas context menu).
fn arrange_items(app: &mut FireCraftApp, ui: &mut egui::Ui, has_objects: bool) {
    // (A Bitmap symbol's Painting stays over its Erased Area.)
    let movable = |d: &DocState| d.selection.iter().any(|r| !d.on_painting_layer(*r));
    let has_objects = has_objects && app.session.active_doc().is_some_and(movable);
    for (label, key, how) in ARRANGE {
        if item(ui, tl!(label), key, has_objects) {
            with_doc(app, |d| d.arrange(how));
        }
    }
}

/// Pixels selected in a bitmap (Bitmap Via Copy/Cut apply).
fn has_bitmap_pixels(app: &FireCraftApp) -> bool {
    app.session
        .active_doc()
        .is_some_and(|d| d.pixels.as_ref().is_some_and(|p| p.target.is_some()))
}

/// Edit > Crop Selected Bitmap (a crop box around the bitmap) and Crop Document (at once, to
/// the selection's bounds). Both need something selected, as in Fireworks MX.
fn crop_items(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let d = app.session.active_doc();
    let bitmap = d.is_some_and(|d| d.symbol_link.is_none() && d.crop_bitmap_target().is_some());
    let rect = d.filter(|d| d.symbol_link.is_none()).and_then(|d| d.crop_document_rect());
    if item(ui, tl!("Crop Selected Bitmap"), "", bitmap) {
        crate::crop_tool::begin_bitmap_crop(app);
    }
    if item(ui, tl!("Crop Document"), "", rect.is_some())
        && let Some(r) = rect
    {
        with_doc(app, |d| {
            d.crop_document(r);
        });
    }
}

/// The document window's context menu (right-click), as Fireworks MX shows it: one for bitmap
/// editing (a pixel selection), one for selected objects, one for the empty canvas (measured
/// 2026-11-15). Items FireCraft doesn't have yet are shown disabled.
/// "Read dark mode from system" (View > Theme and Edit > Preferences).
pub(crate) const FOLLOW_SYSTEM_UNKNOWN: &str = tm!("FireCraft couldn't detect the system's dark or light mode, so the theme stays as chosen.");

pub(crate) const FOLLOW_SYSTEM_TIP: &str = tm!("Use the light or dark version of the theme (Classic or Classic Dark, Modern or Modern Dark) as the system's dark mode is set, switching when it changes.");

/// The options menu's items about layer `li` and the other pages (Fireworks CS6), in a document that
/// has some.
fn page_layer_items(app: &mut FireCraftApp, ui: &mut egui::Ui, li: usize) {
    let Some(d) = app.session.active_doc().filter(|d| d.page_list().len() > 1) else { return };
    let can = d.can_share_to_pages(li) && d.current_sublayer().is_none();
    let shared = d.doc.layers.get(li).is_some_and(|l| l.page_share().is_some()) && d.current_sublayer().is_none();
    let (id, on, can_add) = (d.id, d.layer_pages(li), d.can_add_master_layer());
    let on_every_page = d.page_list().iter().zip(&on).all(|((_, master), on)| *on || *master);
    let (here, mut some, mut all) = (d.current_page(), shared, shared && on_every_page && d.layer_on_new_pages(li));
    ui.separator();
    if item(ui, tl!("Add Master Page Layer"), "", can_add) {
        with_doc(app, DocState::add_master_layer);
    }
    // Ticked while the layer is shared, as in Fireworks CS6.
    if ui.add_enabled(can, egui::Checkbox::new(&mut some, tl!("Share Layer To Pages..."))).clicked() {
        app.dialogs.share_to_pages = Some(crate::dialogs::ShareToPages { doc: id, layer: li, on: on.clone(), keep_copy: false });
        ui.close();
    }
    if ui.add_enabled(can, egui::Checkbox::new(&mut all, tl!("Share Layer To All Pages"))).clicked() {
        // Turned off, the pages that have it keep it; pages made later don't get it.
        let on = if all { vec![true; on.len()] } else { on.clone() };
        with_doc(app, |d| d.share_layer_to_pages(li, on, all));
        ui.close();
    }
    if item(ui, tl!("Exclude Shared Layer"), "", shared) {
        let on: Vec<bool> = on.iter().enumerate().map(|(k, on)| *on && k != here).collect();
        if on.contains(&true) {
            with_doc(app, |d| d.share_layer_to_pages(li, on, d.layer_on_new_pages(li)));
        } else {
            app.dialogs.share_to_pages = Some(crate::dialogs::ShareToPages { doc: id, layer: li, on, keep_copy: true });
        }
    }
    if item(ui, tl!("Detach Shared Layer"), "", shared) {
        with_doc(app, |d| d.detach_layer(li));
    }
}

/// The Layers panel's options menu, Fireworks MX's items in its order (its panel-group items,
/// Help to Close Panel Group, left out). Items FireCraft doesn't have yet are disabled.
pub(crate) fn layers_options(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let Some(d) = app.session.active_doc() else {
        ui.close();
        return;
    };
    let (id, layer, single_frame) = (d.id, d.doc.current_layer, d.doc.frames.len() <= 1);
    let current = d.doc.layers.get(layer);
    let (shared, name) = current.map_or((false, String::new()), |l| (l.shared, if l.web { tl!("Web Layer").to_owned() } else { l.name.clone() }));
    // The Web Layer's items show Fireworks MX's notice instead, the Painting layer's one like it.
    let fixed = current.is_some_and(|l| !l.is_ordinary());
    let painting = current.is_some_and(firecraft_doc::Layer::is_painting);
    // (Sublayers can't be shared across frames, as in Fireworks CS6: docs/behavior/layers.md.)
    let sub = d.current_sublayer().is_some();
    let can_share = (fixed || d.can_share_layer(layer)) && !sub;
    let can_sub = d.can_add_sublayer();
    let can_delete = fixed || sub || d.doc.layers.iter().filter(|l| l.is_ordinary()).count() > 1;
    let delete_painting = d.can_delete_painting_layer(layer);
    let (can_flatten, can_merge) = (d.can_flatten_selection(), d.can_merge_down());
    let can_mask = d.can_add_mask_from_selection() || d.can_add_mask();
    if item(ui, tl!("New Image"), "", true) {
        with_doc(app, |d| d.insert_empty_bitmap());
    }
    ui.separator();
    if item(ui, tl!("New Layer"), "", true) {
        with_doc(app, |d| d.new_layer());
    }
    if item(ui, tl!("New Sublayer"), "", can_sub) {
        with_doc(app, |d| d.new_sublayer());
    }
    if item(ui, tl!("Duplicate Layer..."), "", fixed || can_sub) {
        if fixed {
            crate::dialogs::offer_layer_notice(app, painting);
        } else {
            app.dialogs.duplicate_layer = Some(crate::dialogs::DuplicateLayer { doc: id, ..Default::default() });
        }
    }
    let mut on = shared;
    let clicked = ui.add_enabled(can_share, egui::Checkbox::new(&mut on, tl!("Share This Layer"))).clicked();
    if clicked && fixed {
        crate::dialogs::offer_layer_notice(app, painting);
        ui.close();
    } else if clicked && single_frame {
        // One frame: nothing to delete or copy, and Fireworks MX doesn't ask.
        with_doc(app, |d| if shared { d.unshare_layer(layer, true) } else { d.share_layer(layer) });
        ui.close();
    } else if clicked {
        // With several frames Fireworks MX asks first, even when the other frames are empty
        // (docs/behavior/layers.md#share-across-frames).
        app.dialogs.share_layer = Some(crate::dialogs::ShareLayer {
            doc: id,
            layer,
            name,
            unshare: shared,
        });
        ui.close();
    }
    todo(ui, tl!("Single Layer Editing"), "");
    if item(ui, tl!("Delete Layer"), "", can_delete) {
        if fixed && !delete_painting {
            crate::dialogs::offer_layer_notice(app, painting);
        } else {
            with_doc(app, |d| d.delete_current_layer());
        }
    }
    page_layer_items(app, ui, layer);
    ui.separator();
    if item(ui, tl!("Flatten Selection"), FLATTEN_KEY, can_flatten) {
        with_doc(app, |d| d.flatten_selection());
    }
    if item(ui, tl!("Merge Down"), "Ctrl+E", can_merge) {
        with_doc(app, |d| d.merge_down());
    }
    ui.separator();
    todo(ui, tl!("Hide All"), "");
    todo(ui, tl!("Show All"), "");
    todo(ui, tl!("Lock All"), "");
    todo(ui, tl!("Unlock All"), "");
    ui.separator();
    if item(ui, tl!("Add Mask"), "", can_mask) {
        // As the panel's Add Mask button: Reveal Selection with a marquee, else Reveal All.
        with_doc(app, |d| {
            if d.can_add_mask_from_selection() {
                d.add_mask_from_selection(true);
            } else {
                d.add_mask(true);
            }
        });
    }
    todo(ui, tl!("Edit Mask"), "");
    todo(ui, tl!("Disable Mask"), "");
    todo(ui, tl!("Delete Mask"), "");
    ui.separator();
    todo(ui, tl!("Thumbnail Options..."), "");
}

pub(crate) fn context_menu(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let Some(d) = app.session.active_doc() else {
        ui.close();
        return;
    };
    let has_pixels = d.pixels.is_some();
    let has_objects = !d.selection.is_empty();
    let (can_group, can_ungroup) = (d.can_group(), d.can_ungroup());
    let can_flatten = d.can_flatten_selection();
    let can_merge = d.can_merge_down();
    let can_flatten_layers = d.can_flatten_layers();
    let can_paste = can_paste(app);
    if has_pixels {
        ui.menu_button(tl!("Edit"), |ui| edit_items(app, ui, can_paste, false));
        ui.menu_button(tl!("Magnification"), |ui| magnification_items(app, ui));
        crop_items(app, ui);
        ui.separator();
        if item(ui, tl!("New Bitmap Via Copy"), "", has_bitmap_pixels(app)) {
            with_doc(app, |d| d.bitmap_via(false));
        }
        if item(ui, tl!("New Bitmap Via Cut"), "", has_bitmap_pixels(app)) {
            with_doc(app, |d| d.bitmap_via(true));
        }
        // Fireworks MX disables it while pixels are selected.
        item(ui, tl!("Merge Down"), "Ctrl+E", false);
        ui.separator();
        if item(ui, tl!("Select All"), "Ctrl+A", true) {
            with_doc(app, |d| d.select_all());
        }
        if item(ui, tl!("Deselect"), "Ctrl+D", true) {
            with_doc(app, |d| d.deselect());
        }
        todo(ui, tl!("Select Similar"), "");
        ui.menu_button(tl!("Modify Marquee"), |ui| {
            if item(ui, tl!("Expand Marquee..."), "", has_pixels) {
                crate::dialogs::MarqueeBy::open(app, firecraft_engine::MarqueeResize::Expand);
            }
            if item(ui, tl!("Contract Marquee..."), "", has_pixels) {
                crate::dialogs::MarqueeBy::open(app, firecraft_engine::MarqueeResize::Contract);
            }
            if item(ui, tl!("Border Marquee..."), "", has_pixels) {
                crate::dialogs::MarqueeBy::open(app, firecraft_engine::MarqueeResize::Border);
            }
            if item(ui, tl!("Smooth Marquee..."), "", has_pixels) {
                crate::dialogs::MarqueeBy::open(app, firecraft_engine::MarqueeResize::Smooth);
            }
        });
        todo(ui, tl!("Hide Edges"), "F9");
        ui.separator();
        todo(ui, tl!("Save Selection"), "");
        todo(ui, tl!("Restore Selection"), "");
        todo(ui, tl!("Selective JPEG"), "");
        ui.separator();
        // Transforming selected pixels isn't built (the transform tools move objects).
        todo(ui, tl!("Free Transform"), TRANSFORM_KEY);
        todo(ui, tl!("Numeric Transform..."), "Ctrl+Shift+T");
    } else if has_objects {
        ui.menu_button(tl!("Edit"), |ui| edit_items(app, ui, can_paste, true));
        ui.separator();
        ui.menu_button(tl!("Magnification"), |ui| magnification_items(app, ui));
        ui.menu_button(tl!("Select"), |ui| {
            if item(ui, tl!("Select All"), "Ctrl+A", true) {
                with_doc(app, |d| d.select_all());
            }
            if item(ui, tl!("Deselect"), "Ctrl+D", true) {
                with_doc(app, |d| d.deselect());
            }
            if item(ui, tl!("Superselect"), "Ctrl+Right", true) {
                with_doc(app, |d| d.superselect());
            }
            if item(ui, tl!("Subselect"), "Ctrl+Left", true) {
                with_doc(app, |d| d.subselect());
            }
            todo(ui, tl!("Select Similar"), "");
        });
        ui.separator();
        todo(ui, tl!("Hide Selection"), "Ctrl+L");
        todo(ui, tl!("Hide Edges"), "F9");
        ui.separator();
        ui.menu_button(tl!("Arrange"), |ui| arrange_items(app, ui, true));
        ui.menu_button(tl!("Transform"), |ui| transform_items(app, ui, true));
        ui.separator();
        if item(ui, tl!("Group"), "Ctrl+G", can_group) {
            with_doc(app, |d| d.group());
        }
        if item(ui, tl!("Ungroup"), "Ctrl+Shift+G", can_ungroup) {
            with_doc(app, |d| d.ungroup());
        }
        ui.separator();
        let can_convert = app.session.active_doc().is_some_and(firecraft_engine::DocState::can_convert_to_symbol);
        if item(ui, tl!("Convert to Symbol"), "F8", can_convert) {
            app.dialogs.symbol_properties = Some(crate::dialogs::SymbolProperties::convert());
        }
        ui.menu_button(tl!("Animation"), |ui| animation_items(app, ui));
        ui.menu_button(tl!("Symbol"), |ui| symbol_items(app, ui, true));
    } else {
        if item(ui, tl!("Paste"), "Ctrl+V", can_paste) {
            menu_paste(app, PasteKind::Paste);
        }
        todo(ui, tl!("Show All"), "Ctrl+Shift+L");
        ui.separator();
        ui.menu_button(tl!("Magnification"), |ui| magnification_items(app, ui));
        if item(ui, tl!("Select All"), "Ctrl+A", true) {
            with_doc(app, |d| d.select_all());
        }
        if item(ui, tl!("Flatten Layers"), "", can_flatten_layers) {
            with_doc(app, |d| d.flatten_layers());
        }
        ui.separator();
        ui.menu_button(tl!("Modify Canvas"), |ui| canvas_items(app, ui));
        ui.separator();
        todo(ui, tl!("Insert New Button..."), "Ctrl+Shift+F8");
        todo(ui, tl!("Insert New Symbol..."), "Ctrl+F8");
        if item(ui, tl!("Insert Empty Bitmap"), "", true) {
            with_doc(app, |d| d.insert_empty_bitmap());
        }
        ui.separator();
        todo(ui, tl!("Import..."), "Ctrl+R");
        if item(ui, tl!("Export..."), "Ctrl+Shift+R", true) {
            export(app);
        }
        todo(ui, tl!("Export Preview..."), "Ctrl+Shift+X");
        ui.separator();
        if item(ui, tl!("Preferences..."), "Ctrl+U", true) {
            app.dialogs.prefs = true;
        }
    }
    if has_pixels || has_objects {
        // Their own group in the bitmap menu; right after Symbol in the object menu.
        if has_pixels {
            ui.separator();
        }
        todo(ui, tl!("Insert Hotspot"), "Ctrl+Shift+U");
        todo(ui, tl!("Insert Slice"), "Alt+Shift+U");
    }
    if has_objects && !has_pixels {
        // Fireworks MX's own wording.
        todo(ui, tl!("Export Select Slice..."), "");
        ui.separator();
        if item(ui, tl!("Flatten Selection"), FLATTEN_KEY, can_flatten) {
            with_doc(app, |d| d.flatten_selection());
        }
        if item(ui, tl!("Merge Down"), "Ctrl+E", can_merge) {
            with_doc(app, |d| d.merge_down());
        }
        if item(ui, tl!("Flatten Layers"), "", can_flatten_layers) {
            with_doc(app, |d| d.flatten_layers());
        }
    }
    ui.separator();
    todo(ui, tl!("Exit Full Screen Mode"), "");
}

/// The context menu's Edit submenu. Duplicate and Clone are for objects (Fireworks MX shows them
/// disabled while pixels are selected), and so are the crop commands here: with pixels selected
/// they are in the context menu itself.
fn edit_items(app: &mut FireCraftApp, ui: &mut egui::Ui, can_paste: bool, objects: bool) {
    if item(ui, tl!("Cut"), "Ctrl+X", true) {
        copy(app, ui.ctx(), true);
    }
    if item(ui, tl!("Copy"), "Ctrl+C", true) {
        copy(app, ui.ctx(), false);
    }
    if item(ui, tl!("Paste"), "Ctrl+V", can_paste) {
        menu_paste(app, PasteKind::Paste);
    }
    ui.separator();
    paste_mask_items(app, ui, can_paste);
    ui.separator();
    if item(ui, tl!("Duplicate"), "Ctrl+Alt+D", objects) {
        with_doc(app, |d| d.duplicate(true));
    }
    if item(ui, tl!("Clone"), "Ctrl+Shift+D", objects) {
        with_doc(app, |d| d.duplicate(false));
    }
    if objects {
        ui.separator();
        crop_items(app, ui);
    }
}

/// The context menu's Magnification submenu: Fireworks MX's zoom levels.
fn magnification_items(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    todo(ui, tl!("Fit Selection"), "");
    if item(ui, tl!("Fit All"), "Ctrl+0", true) {
        fit(app);
    }
    ui.separator();
    let now = app.session.active_doc().map_or(1.0, |d| d.zoom);
    for (label, z) in [
        ("6%", 0.0625),
        ("12%", 0.125),
        ("25%", 0.25),
        ("50%", 0.5),
        ("66%", 0.66),
        ("100%", 1.0),
        ("150%", 1.5),
        ("200%", 2.0),
        ("300%", 3.0),
        ("400%", 4.0),
        ("800%", 8.0),
        ("1600%", 16.0),
        ("3200%", 32.0),
        ("6400%", 64.0),
    ] {
        let key = if z == 1.0 { "Ctrl+1" } else { "" };
        let checked = (now - z).abs() < 1e-3;
        if ui
            .add(Button::new(label).shortcut_text(key).selected(checked))
            .clicked()
        {
            with_doc(app, |d| d.zoom = z);
            ui.close();
        }
    }
}

fn with_doc(app: &mut FireCraftApp, f: impl FnOnce(&mut firecraft_engine::DocState)) {
    if let Some(d) = app.session.active_doc_mut() {
        f(d);
    }
}

fn zoom(app: &mut FireCraftApp, factor: f32) {
    with_doc(app, |d| d.zoom = (d.zoom * factor).clamp(1.0 / 16.0, 64.0));
}

fn fit(app: &mut FireCraftApp) {
    if let Some(id) = app.session.active_doc().map(|d| d.id) {
        if let Some(v) = app.views.get_mut(&id) {
            v.pan = egui::Vec2::ZERO;
        }
        // The canvas view computes the fitting zoom on its next frame.
        with_doc(app, |d| d.zoom = 0.0);
    }
}

fn toggle_panels(app: &mut FireCraftApp) {
    let shown = app.prefs.show_tools && app.prefs.show_properties && app.prefs.show_dock;
    app.prefs.show_tools = !shown;
    app.prefs.show_properties = !shown;
    app.prefs.show_dock = !shown;
}

/// File > Open Recent: Fireworks MX's numbered list of the last files opened or saved (names
/// shortened as MFC shortens them; the full path in the tooltip), and FireCraft's Clear Recent
/// Files. Greyed when the list is empty.
fn open_recent_menu(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let paths = app.recent.paths().to_vec();
    let mut chosen = None;
    let mut clear = false;
    ui.add_enabled_ui(!paths.is_empty(), |ui| {
        ui.menu_button(tl!("Open Recent"), |ui| {
            for (i, path) in paths.iter().enumerate() {
                let full = app.platform.display_path(path);
                let shown = crate::recent::abbreviate(&full, crate::recent::MAX_SHOWN);
                let r = ui.button(format!("{} {shown}", i + 1));
                let r = if shown == full { r } else { r.on_hover_text(&full) };
                if r.clicked() {
                    chosen = Some(path.clone());
                    ui.close();
                }
            }
            ui.separator();
            if item(ui, tl!("Clear Recent Files"), "", true) {
                clear = true;
            }
        });
    })
    .response
    .on_disabled_hover_text(tl!("No files opened or saved yet"));
    if let Some(path) = chosen {
        app.open_recent(&path);
    }
    if clear {
        app.clear_recent();
    }
}

pub fn open(app: &mut FireCraftApp) {
    if let Some((name, bytes)) = app.platform.open_file() {
        app.open_bytes(name, &bytes);
    }
}

pub fn save(app: &mut FireCraftApp, save_as: bool) {
    if app.pending_save.is_some() {
        return;
    }
    with_doc(app, |d| _ = d.finish_stroke());
    // (Paused ones in its Symbol Editors too.)
    if let Some(id) = app.session.active_doc().map(|d| d.id) {
        let editors = app.session.docs.iter_mut().filter(|d| d.symbol_link.is_some_and(|l| l.parent == id));
        editors.for_each(|d| _ = d.finish_stroke());
        app.session.sync_symbols();
    }
    // In the Symbol Editor, Save saves the document the symbol belongs to (Fireworks doesn't
    // save from its Symbol Editor; FireCraft updates the document live, so saving it is the
    // useful meaning here).
    if let Some(link) = app.session.active_doc().and_then(|d| d.symbol_link)
        && let Some(p) = app.session.docs.iter().position(|d| d.id == link.parent)
    {
        app.session.sync_symbols();
        let editor = app.session.active;
        app.session.active = p;
        save(app, save_as);
        app.session.active = editor.min(app.session.docs.len().saturating_sub(1));
        return;
    }
    let Some(d) = app.session.active_doc() else { return };
    let bytes = match firecraft_io::save_fireworks_png(&d.doc) {
        Ok(b) => b,
        Err(e) => return app.error(crate::i18n::trf("Save failed: {error}", &[("error", &e.to_string())])),
    };
    // A document opened from a JPEG, GIF... is saved as a new Fireworks PNG, never over the
    // original (Fireworks asks for a name too).
    let existing = d.doc.path.clone().filter(|p| {
        !save_as && (p.contains('/') || p.contains('\\')) && firecraft_io::saves_in_place(p)
    });
    let id = d.id;
    let status = match existing {
        Some(path) => app.platform.write_file(&path, &bytes),
        None => app.platform.save_file(&firecraft_io::png_name(&d.doc.title()), &bytes),
    };
    app.save_status(SaveTarget::Doc(id), status);
}

pub fn export(app: &mut FireCraftApp) {
    if app.pending_save.is_some() {
        return;
    }
    with_doc(app, |d| _ = d.finish_stroke());
    let Some(d) = app.session.active_doc() else { return };
    // With the Optimize panel's settings, named after the document with the format's extension.
    let name = firecraft_io::export::file_name(&d.doc.title(), d.doc.export.format);
    match firecraft_io::export::export_file(&d.doc, &d.doc.export) {
        Ok(bytes) => {
            let status = app.platform.export_file(&name, &bytes);
            app.save_status(SaveTarget::Export, status);
        }
        Err(e) => app.error(crate::i18n::trf("Export failed: {error}", &[("error", &e.to_string())])),
    }
}

/// File > Export Pages: every page but the master page as a file of its own.
pub(crate) fn export_pages(app: &mut FireCraftApp, only: Option<&[usize]>) {
    if app.pending_save.is_some() {
        return;
    }
    with_doc(app, |d| _ = d.finish_stroke());
    let Some(d) = app.session.active_doc() else { return };
    let title = d.doc.title();
    match firecraft_io::export::export_pages(&d.doc, only) {
        Ok(files) => {
            let status = app.platform.export_files(title.rsplit_once('.').map_or(title.as_str(), |(s, _)| s), &files);
            app.save_status(SaveTarget::Export, status);
        }
        Err(e) => app.error(crate::i18n::trf("Export failed: {error}", &[("error", &e.to_string())])),
    }
}

/// Modify > Flatten Selection's shortcut (Fireworks MX's).
const FLATTEN_KEY: &str = "Ctrl+Alt+Shift+Z";

/// The shortcuts shown for commands whose usual keys a browser keeps for itself.
pub(crate) const NEW_KEY: &str = if cfg!(target_arch = "wasm32") {
    "Ctrl+Alt+N"
} else {
    "Ctrl+N"
};
const CLOSE_KEY: &str = if cfg!(target_arch = "wasm32") {
    "Ctrl+Alt+W"
} else {
    "Ctrl+W"
};
const TRANSFORM_KEY: &str = if cfg!(target_arch = "wasm32") {
    "Ctrl+Alt+T"
} else {
    "Ctrl+T"
};

pub fn shortcuts(app: &mut FireCraftApp, ctx: &egui::Context) {
    // A colour pop-up takes the keyboard (typed HEX/RGB values, Enter, Esc), and so do the marquee
    // commands' dialogs, whose number is typed without a click into its box, and the question
    // about unsaved changes.
    if crate::fpui::color_picker::any_open(ctx) || app.dialogs.marquee_by.is_some() || app.closing.is_some() {
        return;
    }
    // Text formatting keys work while text is being edited too.
    let editing_text = app.text_tool.editing.is_some()
        && app.text_tool.focus.is_some()
        && ctx.memory(egui::Memory::focused) == app.text_tool.focus;
    if editing_text || !ctx.egui_wants_keyboard_input() {
        crate::text_menu::shortcuts(app, ctx);
    }
    // Don't steal keys from text fields.
    if ctx.egui_wants_keyboard_input() {
        return;
    }
    // First: egui matches a shortcut with Alt held too, so Ctrl+Up/Down (Bring Forward, Send
    // Backward; with Shift, to Front and Back) and Ctrl+Left/Right (Subselect, Superselect)
    // would otherwise take Ctrl+Alt+arrow keys.
    fine_nudge_shortcuts(app, ctx);
    clipboard_events(app, ctx);
    crate::text_menu::command_shortcuts(app, ctx);
    crate::effects_ui::filter_shortcuts(app, ctx);
    object_shortcuts(app, ctx);
    combine_shortcuts(app, ctx);
    file_edit_shortcuts(app, ctx);
    select_frame_view_shortcuts(app, ctx);
    delete_nudge_shortcuts(app, ctx);
    // A Selection Brush stroke keeps its tool and tip until it ends or is paused.
    if app.marquee_stroke().is_some_and(|b| !b.paused()) {
        return;
    }
    // What is being drawn keeps its tip, so the one shown mustn't change under it. Paused, the
    // stroke goes on with the new one.
    if !app.session.active_doc().is_some_and(|d| d.is_painting() && !d.stroke_paused()) {
        crate::tip_keys::shortcuts(app.session.tool, &mut app.session.options, ctx);
    }
    tool_shortcuts(app, ctx);
}

/// Modify > Combine Paths.
fn combine_items(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let can_join = app.session.active_doc().is_some_and(|d| d.can_join_paths());
    let can_split = app.session.active_doc().is_some_and(|d| d.can_split_paths());
    if item(ui, tl!("Join"), "Ctrl+J", can_join) {
        join_paths(app);
    }
    if item(ui, tl!("Split"), "Ctrl+Shift+J", can_split) {
        with_doc(app, |d| d.split_paths());
    }
    ui.separator();
    todo(ui, tl!("Union"), "");
    todo(ui, tl!("Intersect"), "");
    todo(ui, tl!("Punch"), "");
    todo(ui, tl!("Crop"), "");
}

/// Modify > Combine Paths > Join: two open paths with an end point selected in each (Subselection
/// and Pen tools) are connected there.
fn join_paths(app: &mut FireCraftApp) {
    let point_tool = matches!(app.session.tool, Tool::Subselect | Tool::Pen);
    let i = app.session.active;
    if let Some(d) = app.session.docs.get_mut(i) {
        crate::path_tool::join(&mut app.path_edit, d, point_tool);
    }
}

/// Modify > Combine Paths' keys: Split's first, as Join's also matches with Shift held.
fn combine_shortcuts(app: &mut FireCraftApp, ctx: &egui::Context) {
    let pressed = |m: Modifiers| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, Key::J)));
    if pressed(Modifiers::COMMAND | Modifiers::SHIFT) {
        with_doc(app, |d| d.split_paths());
    } else if pressed(Modifiers::COMMAND) {
        join_paths(app);
    }
}

/// Clipboard and object commands (duplicate, group, arrange, align, rotate). They go first: a
/// shortcut without Shift/Alt also matches with them (Ctrl+D would take Ctrl+Shift+D).
fn object_shortcuts(app: &mut FireCraftApp, ctx: &egui::Context) {
    let cmd = Modifiers::COMMAND;
    let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
    // Native: Ctrl+X/C/V arrive as keys (see FireCraftApp::set_clipboard_keys).
    if app.clipboard_keys && app.session.active_doc().is_some() {
        if pressed(cmd, Key::X) {
            copy(app, ctx, true);
        }
        if pressed(cmd, Key::C) {
            copy(app, ctx, false);
        }
        // Longest first: a shortcut also matches with more modifiers held.
        if pressed(cmd | Modifiers::ALT | Modifiers::SHIFT, Key::V) {
            paste_attributes(app);
        } else if pressed(cmd | Modifiers::SHIFT, Key::V) {
            paste_inside(app);
        } else if pressed(cmd | Modifiers::ALT, Key::V) {
            paste_as_mask_key(app);
        } else if pressed(cmd, Key::V) {
            paste(app);
        }
    }
    let alt = cmd | Modifiers::ALT;
    let shift = cmd | Modifiers::SHIFT;
    if pressed(alt, Key::D) {
        with_doc(app, |d| d.duplicate(true));
    }
    if pressed(shift, Key::D) {
        with_doc(app, |d| d.duplicate(false));
    }
    // Modify > Merge Down.
    if pressed(cmd, Key::E) {
        with_doc(app, |d| d.merge_down());
    }
    // Modify > Flatten Selection, before Redo's Ctrl+Shift+Z takes it.
    if pressed(shift | Modifiers::ALT, Key::Z) {
        with_doc(app, |d| d.flatten_selection());
    }
    if pressed(shift, Key::G) {
        with_doc(app, |d| d.ungroup());
    } else if pressed(cmd, Key::G) {
        with_doc(app, |d| d.group());
    }
    if pressed(shift, Key::T) {
        app.dialogs.open_numeric(app.session.active_doc(), app.prefs.scale_textures);
    } else if (pressed(cmd | Modifiers::ALT, Key::T) || pressed(cmd, Key::T))
        && app.session.active_doc().is_some_and(|d| !d.selection.is_empty())
    {
        app.session.tool = Tool::Scale;
    }
    // To Front and to Back first, whatever the menu's order: Ctrl+Up/Down also match with Shift
    // held.
    for m in [shift, cmd] {
        for (_, _, how, key) in ARRANGE_KEYS {
            let all_the_way = matches!(how, Arrange::BringToFront | Arrange::SendToBack);
            if all_the_way == m.shift && pressed(m, key) {
                with_doc(app, |d| d.arrange(how));
            }
        }
    }
    for (how, key) in [
        (Align::Left, Key::Num1),
        (Align::CenterVertical, Key::Num2),
        (Align::Right, Key::Num3),
        (Align::Top, Key::Num4),
        (Align::CenterHorizontal, Key::Num5),
        (Align::Bottom, Key::Num6),
        (Align::DistributeWidths, Key::Num7),
        (Align::DistributeHeights, Key::Num9),
    ] {
        if pressed(alt, key) {
            with_doc(app, |d| d.align(how));
        }
    }
    if pressed(shift, Key::Num9) {
        with_doc(app, |d| d.turn(Turn::Rotate90Cw));
    }
    if pressed(shift, Key::Num7) {
        with_doc(app, |d| d.turn(Turn::Rotate90Ccw));
    }
}

/// File, Edit and zoom commands.
fn file_edit_shortcuts(app: &mut FireCraftApp, ctx: &egui::Context) {
    let cmd = Modifiers::COMMAND;
    let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
    if pressed(cmd | Modifiers::SHIFT, Key::S) {
        save(app, true);
    } else if pressed(cmd, Key::S) {
        save(app, false);
    }
    if pressed(cmd, Key::Q) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
    // Browsers keep Ctrl+N, Ctrl+W and Ctrl+T for themselves: these work there.
    let cmd_alt = cmd | Modifiers::ALT;
    if pressed(cmd_alt, Key::N) || pressed(cmd, Key::N) {
        open_new_doc(app);
    }
    if pressed(cmd, Key::O) {
        open(app);
    }
    if pressed(cmd_alt, Key::W) || pressed(cmd, Key::W) {
        let i = app.session.active;
        app.request_close(i);
    }
    if pressed(cmd | Modifiers::SHIFT, Key::R) {
        export(app);
    }
    if pressed(cmd | Modifiers::SHIFT, Key::Z) || pressed(cmd, Key::Y) {
        with_doc(app, |d| d.redo());
    } else if pressed(cmd, Key::Z) {
        with_doc(app, |d| d.undo());
    }
    if pressed(cmd, Key::A) {
        with_doc(app, |d| d.select_all());
    }
    if pressed(cmd, Key::D) {
        with_doc(app, |d| d.deselect());
    }
    if pressed(cmd | Modifiers::SHIFT, Key::I) {
        with_doc(app, |d| d.select_inverse());
    }
    if pressed(cmd, Key::U) {
        app.dialogs.prefs = true;
    }
    if pressed(cmd, Key::Equals) || pressed(cmd, Key::Plus) {
        zoom(app, 2.0);
    }
    if pressed(cmd, Key::Minus) {
        zoom(app, 0.5);
    }
}

/// Superselect/Subselect, frames, zoom presets, symbols and panels.
fn select_frame_view_shortcuts(app: &mut FireCraftApp, ctx: &egui::Context) {
    let cmd = Modifiers::COMMAND;
    let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
    // Select > Superselect / Subselect (Fireworks MX shortcuts).
    if pressed(cmd, Key::ArrowRight) {
        with_doc(app, |d| d.superselect());
    }
    if pressed(cmd, Key::ArrowLeft) {
        with_doc(app, |d| d.subselect());
    }
    // Previous/next page.
    for (key, back) in [(Key::PageUp, true), (Key::PageDown, false)] {
        if pressed(Modifiers::NONE, key) {
            crate::panels::step_page(app, back);
        }
    }
    // Previous/next frame (Fireworks MX's shortcut set: Ctrl+Page Up / Ctrl+Page Down).
    for (key, back) in [(Key::PageUp, true), (Key::PageDown, false)] {
        if pressed(cmd, key) {
            // Like the footer's buttons, stepping stops playback.
            if let Some(id) = app.session.active_doc().map(|d| d.id)
                && let Some(view) = app.views.get_mut(&id)
            {
                view.playing = false;
            }
            with_doc(app, |d| {
                let n = d.doc.frames.len().max(1);
                d.doc.current_frame = if back {
                    (d.doc.current_frame + n - 1) % n
                } else {
                    (d.doc.current_frame + 1) % n
                };
            });
        }
    }
    if pressed(cmd, Key::Num1) {
        with_doc(app, |d| d.zoom = 1.0);
    }
    if pressed(cmd, Key::Num0) {
        fit(app);
    }
    // Modify > Animation > Animate Selection (Fireworks MX: Alt+Shift+F8).
    if pressed(Modifiers::ALT | Modifiers::SHIFT, Key::F8) {
        app.dialogs.animate = app
            .session
            .active_doc()
            .filter(|d| d.can_animate_selection())
            .and_then(crate::dialogs::AnimateDialog::for_doc);
    }
    if pressed(Modifiers::NONE, Key::F8) && app.session.active_doc().is_some_and(firecraft_engine::DocState::can_convert_to_symbol)
    {
        app.dialogs.symbol_properties = Some(crate::dialogs::SymbolProperties::convert());
    }
    if pressed(Modifiers::NONE, Key::F4) {
        toggle_panels(app);
    }
}

/// Delete and the arrow keys: path points with the Subselection and Pen tools, the crop box,
/// the marquee, or the selected objects.
fn delete_nudge_shortcuts(app: &mut FireCraftApp, ctx: &egui::Context) {
    let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
    let point_tool = matches!(app.session.tool, Tool::Subselect | Tool::Pen);
    if pressed(Modifiers::NONE, Key::Delete) || pressed(Modifiers::NONE, Key::Backspace) {
        // Selected path points (Subselection/Pen), else the selected objects.
        let i = app.session.active;
        let points = point_tool
            && app
                .session
                .docs
                .get_mut(i)
                .is_some_and(|d| crate::path_tool::delete(&mut app.path_edit, d));
        if !points {
            delete_selection(app);
        }
    }
    // Arrow keys nudge the selection (Shift: 10 px).
    for (k, dx, dy) in [
        (Key::ArrowLeft, -1.0, 0.0),
        (Key::ArrowRight, 1.0, 0.0),
        (Key::ArrowUp, 0.0, -1.0),
        (Key::ArrowDown, 0.0, 1.0),
    ] {
        let step = if pressed(Modifiers::SHIFT, k) {
            10.0
        } else if pressed(Modifiers::NONE, k) {
            1.0
        } else {
            continue;
        };
        // The crop box with the Crop tool; the marquee with the marquee tools and the Magic
        // Wand (Fireworks MX).
        let (sx, sy) = ((dx * step) as i64, (dy * step) as i64);
        if app.session.tool == Tool::Crop {
            crate::crop_tool::nudge(app, sx, sy);
            continue;
        }
        let marquee_tool = matches!(
            app.session.tool,
            Tool::Marquee | Tool::OvalMarquee | Tool::Lasso | Tool::PolygonLasso | Tool::SelectionBrush | Tool::MagicWand
        );
        if marquee_tool && app.session.active_doc().is_some_and(|d| d.pixels.is_some()) {
            with_doc(app, |d| d.move_pixel_selection(sx, sy));
            continue;
        }
        // Selected path points (Subselection/Pen), else the selected objects.
        let i = app.session.active;
        let points = point_tool
            && app
                .session
                .docs
                .get_mut(i)
                .is_some_and(|d| crate::path_tool::nudge(&mut app.path_edit, d, dx * step, dy * step));
        if !points {
            with_doc(app, |d| d.move_selection(dx * step, dy * step, tm!("Move")));
        }
    }
}

/// Ctrl+Alt+arrow keys: move the selected objects (or, with the Subselection and Pen tools, the
/// selected path points) one **screen** pixel, so zoomed in less than a canvas pixel; zoomed out,
/// never more than one canvas pixel (the user's design, 2026-12-06; not in Fireworks MX, whose
/// Ctrl+Left/Right are Subselect/Superselect). Shift: ten of each. The crop box and the marquee
/// move by whole pixels only, so these keys leave them be.
fn fine_nudge_shortcuts(app: &mut FireCraftApp, ctx: &egui::Context) {
    let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
    let ctrl_alt = Modifiers::COMMAND | Modifiers::ALT;
    for (k, dx, dy) in [
        (Key::ArrowLeft, -1.0, 0.0),
        (Key::ArrowRight, 1.0, 0.0),
        (Key::ArrowUp, 0.0, -1.0),
        (Key::ArrowDown, 0.0, 1.0),
    ] {
        let screen_pixels = if pressed(ctrl_alt | Modifiers::SHIFT, k) {
            10.0
        } else if pressed(ctrl_alt, k) {
            1.0
        } else {
            continue;
        };
        let Some(zoom) = app.session.active_doc().map(|d| f64::from(d.zoom)) else { continue };
        let step = fine_step(screen_pixels, zoom);
        let tool = app.session.tool;
        let marquee_tool = matches!(
            tool,
            Tool::Marquee | Tool::OvalMarquee | Tool::Lasso | Tool::PolygonLasso | Tool::SelectionBrush | Tool::MagicWand
        );
        if tool == Tool::Crop || marquee_tool && app.session.active_doc().is_some_and(|d| d.pixels.is_some()) {
            continue;
        }
        let i = app.session.active;
        let points = matches!(tool, Tool::Subselect | Tool::Pen)
            && app
                .session
                .docs
                .get_mut(i)
                .is_some_and(|d| crate::path_tool::nudge(&mut app.path_edit, d, dx * step, dy * step));
        if !points {
            with_doc(app, |d| d.move_selection_exact(dx * step, dy * step, tm!("Move")));
        }
    }
}

/// How far `screen_pixels` screen pixels are on the canvas at `zoom` (1: 100%), at most as many
/// canvas pixels.
fn fine_step(screen_pixels: f64, zoom: f64) -> f64 {
    if zoom > 0.0 { (screen_pixels / zoom).min(screen_pixels) } else { screen_pixels }
}

/// Single-letter tool keys.
fn tool_shortcuts(app: &mut FireCraftApp, ctx: &egui::Context) {
    let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
    // Single-letter tool shortcuts (the first press goes back to a shared slot's last tool, the
    // next ones cycle it; keys from
    // Fireworks MX's shortcut file).
    let rectangles: Vec<Tool> = [Tool::Rectangle, Tool::Ellipse].into_iter().chain(ShapeKind::ALL.map(Tool::Shape)).collect();
    let letters: [(Key, &[Tool]); 19] = [
        (Key::V, &[Tool::Pointer, Tool::SelectBehind]),
        (Key::A, &[Tool::Subselect]),
        (Key::C, &[Tool::Crop]),
        (Key::Q, &[Tool::Scale, Tool::Skew, Tool::Distort, Tool::NineSlice]),
        (Key::M, &[Tool::Marquee, Tool::OvalMarquee]),
        (Key::W, &[Tool::MagicWand]),
        (Key::I, &[Tool::Eyedropper]),
        (Key::N, &[Tool::Line]),
        (Key::U, &rectangles),
        (Key::H, &[Tool::Hand]),
        (Key::Z, &[Tool::Zoom]),
        (Key::L, &[Tool::Lasso, Tool::PolygonLasso, Tool::SelectionBrush]),
        (Key::P, &[Tool::Pen]),
        (Key::T, &[Tool::Text]),
        (Key::B, &[Tool::Brush]),
        (Key::Y, &[Tool::Pencil]),
        (Key::E, &[Tool::Eraser]),
        (Key::S, &[Tool::RubberStamp, Tool::ContentBrush]),
        (Key::G, &[Tool::PaintBucket, Tool::Gradient, Tool::ContentFill]),
    ];
    // P pauses a stroke being drawn (`content_brush::follow_pointer`).
    let painting = app.session.active_doc().is_some_and(firecraft_engine::DocState::is_painting) || app.marquee_stroke().is_some();
    for (k, tools) in letters {
        if k == Key::P && painting {
            continue;
        }
        if pressed(Modifiers::NONE, k)
            && let Some(t) = crate::tools_panel::key_tool(&app.slot_tools, tools, app.session.tool)
        {
            app.session.tool = t;
        }
    }
}

const TURNS: [(&str, &str, Turn); 5] = [
    (tm!("Rotate 180°"), "", Turn::Rotate180),
    (tm!("Rotate 90° CW"), "Ctrl+Shift+9", Turn::Rotate90Cw),
    (tm!("Rotate 90° CCW"), "Ctrl+Shift+7", Turn::Rotate90Ccw),
    (tm!("Flip Horizontal"), "", Turn::FlipHorizontal),
    (tm!("Flip Vertical"), "", Turn::FlipVertical),
];

const ARRANGE_KEYS: [(&str, &str, Arrange, Key); 4] = [
    (
        tm!("Bring to Front"),
        "Ctrl+Shift+Up",
        Arrange::BringToFront,
        Key::ArrowUp,
    ),
    (tm!("Bring Forward"), "Ctrl+Up", Arrange::BringForward, Key::ArrowUp),
    (
        tm!("Send Backward"),
        "Ctrl+Down",
        Arrange::SendBackward,
        Key::ArrowDown,
    ),
    (
        tm!("Send to Back"),
        "Ctrl+Shift+Down",
        Arrange::SendToBack,
        Key::ArrowDown,
    ),
];

const ARRANGE: [(&str, &str, Arrange); 4] = [
    (ARRANGE_KEYS[0].0, ARRANGE_KEYS[0].1, ARRANGE_KEYS[0].2),
    (ARRANGE_KEYS[1].0, ARRANGE_KEYS[1].1, ARRANGE_KEYS[1].2),
    (ARRANGE_KEYS[2].0, ARRANGE_KEYS[2].1, ARRANGE_KEYS[2].2),
    (ARRANGE_KEYS[3].0, ARRANGE_KEYS[3].1, ARRANGE_KEYS[3].2),
];

const ALIGN: [(&str, &str, Align); 8] = [
    (tm!("Left"), "Ctrl+Alt+1", Align::Left),
    (tm!("Center Vertical"), "Ctrl+Alt+2", Align::CenterVertical),
    (tm!("Right"), "Ctrl+Alt+3", Align::Right),
    (tm!("Top"), "Ctrl+Alt+4", Align::Top),
    (tm!("Center Horizontal"), "Ctrl+Alt+5", Align::CenterHorizontal),
    (tm!("Bottom"), "Ctrl+Alt+6", Align::Bottom),
    (tm!("Distribute Widths"), "Ctrl+Alt+7", Align::DistributeWidths),
    (tm!("Distribute Heights"), "Ctrl+Alt+9", Align::DistributeHeights),
];

/// What Copy puts on the system clipboard where it can't put a picture (a browser without the
/// Clipboard API's ClipboardItem): a note that FireCraft holds the copied objects. Pasting that
/// text back (Ctrl+V) pastes the objects.
fn clipboard_note(n: usize) -> String {
    let what = if n == 1 {
        "1 object".to_owned()
    } else {
        format!("{n} objects")
    };
    format!("FireCraft: {what} (paste in FireCraft)")
}

/// Edit > Cut / Copy. The objects also go to the system clipboard as a Fireworks PNG (the
/// "PNG" format Fireworks MX copies and pastes; other applications see a picture).
fn copy(app: &mut FireCraftApp, ctx: &egui::Context, cut: bool) {
    let Some(d) = app.session.active_doc_mut() else {
        return;
    };
    d.finish_stroke();
    let res = (d.doc.resolution, d.doc.resolution_cm);
    let clip = if cut { d.cut() } else { d.copy() };
    let Some(clip) = clip else { return };
    let bounds = clip.picture;
    // The PNG's flat image is the objects' picture: also offered as a DIB (Windows). The
    // browser takes the PNG as a picture (other applications paste it).
    let png = bounds.and_then(|b| firecraft_io::clipboard_png(&clip.elements, &clip.symbols, &clip.tiles, b, res).ok());
    let picture = png.as_deref().and_then(|png| firecraft_io::decode_png(png).ok());
    let shared = match (png, &picture) {
        (Some(png), _) if !firecraft_sysclip::available() => app.platform.copy_picture(&png),
        (Some(png), Some(picture)) => firecraft_sysclip::set_png_and_dib(png, firecraft_io::encode_dib(picture)),
        (Some(png), None) => firecraft_sysclip::set_png(png),
        (None, _) => false,
    };
    let note = clipboard_note(clip.elements.len());
    // Without a system clipboard for pictures (an old browser), a note comes back as a paste.
    if !shared && !app.clipboard_keys {
        ctx.copy_text(note.clone());
    }
    app.clipboard = Some((clip, note));
    app.clipboard_picture = picture.filter(|_| shared);
}

/// Whether a picture pasted from the system clipboard is FireCraft's last copy coming back. The
/// browser keeps only a copied PNG's picture, decoded and encoded again: a fully transparent
/// pixel may lose its colour, a partly transparent one may round (premultiplied alpha).
fn is_own_copy(app: &FireCraftApp, image: &firecraft_raster::RgbaImage) -> bool {
    app.clipboard.is_some() && app.clipboard_picture.as_ref().is_some_and(|copied| same_picture(copied, image))
}

/// `a` and `b` are the same picture, allowing for what a browser's re-encoding changes.
fn same_picture(a: &firecraft_raster::RgbaImage, b: &firecraft_raster::RgbaImage) -> bool {
    let near = |p: &firecraft_raster::Rgba, q: &firecraft_raster::Rgba| {
        let alpha = p.a.min(q.a);
        if p.a.abs_diff(q.a) > 1 {
            return false;
        }
        if alpha == 0 {
            return true;
        }
        let slack = 255 / u16::from(alpha) + 1;
        let close = |x: u8, y: u8| u16::from(x.abs_diff(y)) <= slack;
        close(p.r, q.r) && close(p.g, q.g) && close(p.b, q.b)
    };
    (a.width(), a.height()) == (b.width(), b.height()) && a.pixels().iter().zip(b.pixels()).all(|(p, q)| near(p, q))
}

/// The picture on the system clipboard (`firecraft_sysclip::get_image`). Objects a browser's
/// FireCraft copied come first: their Fireworks PNG is in the HTML beside the picture, which the
/// browser re-encoded without Fireworks' data.
fn system_picture() -> Option<Vec<u8>> {
    firecraft_sysclip::get_html()
        .and_then(|html| firecraft_io::fireworks_png_in_html(&html))
        .or_else(firecraft_sysclip::get_image)
}

/// Edit > Paste: objects or a picture on the system clipboard (from Fireworks MX, another
/// FireCraft, a screenshot, any application), else FireCraft's own last copy.
fn paste(app: &mut FireCraftApp) {
    if firecraft_sysclip::available()
        && !firecraft_sysclip::owns()
        && let Some(data) = system_picture()
    {
        match firecraft_io::read_clipboard(&data) {
            Ok(firecraft_io::Pasted::Objects(elements, symbols, tiles)) => {
                let clip = firecraft_engine::Clipboard {
                    elements,
                    symbols,
                    tiles,
                    picture: firecraft_io::clipboard_picture(&data),
                };
                with_doc(app, |d| d.paste(&clip));
            }
            Ok(firecraft_io::Pasted::Image(image)) => paste_image(app, image),
            Err(e) => app.status = Some((crate::i18n::trf("Can't paste the clipboard's image: {error}", &[("error", &e.to_string())]), true)),
        }
        return;
    }
    if firecraft_sysclip::available() {
        let files = copied_pictures();
        if !files.is_empty() {
            paste_files(app, &files);
            return;
        }
    }
    if let (Some((clip, _)), Some(d)) = (&app.clipboard, app.session.docs.get_mut(app.session.active)) {
        d.paste(clip);
    }
}

/// Copied files (from Explorer or a file manager) that File > Open would take, by extension.
/// Copied files exist only where the system clipboard does (the desktop app).
fn copied_pictures() -> Vec<std::path::PathBuf> {
    firecraft_sysclip::copied_files()
        .into_iter()
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| firecraft_io::formats::OPEN_EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
        })
        .collect()
}

/// Edit > Paste with image files copied in a file manager (FireCraft's own addition: Fireworks
/// MX can't paste files). Each file pastes as File > Open would read it, centred on the canvas:
/// a picture as a bitmap, a Fireworks PNG as its objects. One undo step per file.
fn paste_files(app: &mut FireCraftApp, files: &[std::path::PathBuf]) {
    let Some(d) = app.session.active_doc_mut() else {
        return;
    };
    let canvas = d.visible_canvas();
    let mut failed = Vec::new();
    for path in files {
        let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let pasted = std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| firecraft_io::file_as_paste(&bytes, &name, canvas).map_err(|e| e.to_string()));
        match pasted {
            Ok((elements, symbols, tiles)) => d.paste(&firecraft_engine::Clipboard {
                elements,
                symbols,
                tiles,
                picture: None,
            }),
            Err(e) => failed.push(format!("{name}: {e}")),
        }
    }
    if !failed.is_empty() {
        app.status = Some((crate::i18n::trf("Can't paste {what}", &[("what", &failed.join("; "))]), true));
    }
}

/// File > New: the last document's settings, or, with a picture on the clipboard, its size and
/// resolution (in its own unit) as in Fireworks MX.
pub(crate) fn open_new_doc(app: &mut FireCraftApp) {
    app.dialogs.new_doc = true;
    app.dialogs.set_new_doc(app.prefs.new_doc);
    app.dialogs.new_res_cm = app.prefs.new_doc_cm;
    if let Some((w, h, res)) = clipboard_canvas(app) {
        let dl = &mut app.dialogs;
        (dl.new_w, dl.new_h) = (w.clamp(1, 32000), h.clamp(1, 32000));
        if let Some((r, cm)) = res {
            (dl.new_res, dl.new_res_cm) = (r.clamp(1.0, 100_000.0), cm);
        }
    }
    let dl = &mut app.dialogs;
    dl.new_doc_opened = Some((dl.new_w, dl.new_h, dl.new_res, dl.new_res_cm));
    app.platform.peek_clipboard();
}

/// The clipboard's picture (file bytes), read by the browser after the New Document dialog
/// opened: its size and resolution go in, unless the dialog is gone or its values were changed.
fn new_doc_from_picture(app: &mut FireCraftApp, bytes: &[u8]) {
    let dl = &mut app.dialogs;
    let opened = dl.new_doc_opened.take();
    if !dl.new_doc || opened != Some((dl.new_w, dl.new_h, dl.new_res, dl.new_res_cm)) {
        return;
    }
    let Some((w, h, (res, cm))) = firecraft_io::clipboard_image_info(bytes) else { return };
    // FireCraft's own copy coming back: the dialog has its size, and its document's resolution,
    // which a browser drops from a picture.
    if app.clipboard_picture.as_ref().is_some_and(|p| (p.width(), p.height()) == (w, h)) {
        return;
    }
    (dl.new_w, dl.new_h) = (w.clamp(1, 32000), h.clamp(1, 32000));
    (dl.new_res, dl.new_res_cm) = (res.clamp(1.0, 100_000.0), cm);
}

/// The size (and resolution, if known) of what Edit > Paste would bring in.
fn clipboard_canvas(app: &FireCraftApp) -> Option<(u32, u32, Option<firecraft_io::Resolution>)> {
    if firecraft_sysclip::available() {
        if let Some(data) = system_picture() {
            return firecraft_io::clipboard_image_info(&data).map(|(w, h, r)| (w, h, Some(r)));
        }
        // A copied file (FireCraft's addition): the first one that opens, at the resolution
        // File > Open gives it.
        if let Some(doc) = copied_pictures().iter().find_map(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
            firecraft_io::open(&std::fs::read(p).ok()?, name).ok()
        }) {
            return Some((doc.width, doc.height, Some((doc.resolution, doc.resolution_cm))));
        }
    }
    // FireCraft's own copy (the browser, where no system clipboard holds it).
    let (clip, _) = app.clipboard.as_ref()?;
    let (_, _, w, h) = clip.picture?;
    let res = app.session.active_doc().map(|d| (d.doc.resolution, d.doc.resolution_cm));
    Some((w as u32, h as u32, res))
}

/// A picture from another application, pasted as Fireworks MX does: a new bitmap object
/// centred on the part of the canvas in view (the canvas keeps its size), selected.
fn paste_image(app: &mut FireCraftApp, image: firecraft_raster::RgbaImage) {
    with_doc(app, |d| {
        let (x, y) = firecraft_io::pasted_image_origin(d.visible_canvas(), (image.width(), image.height()));
        let el = firecraft_doc::Element::new(firecraft_doc::ElementKind::Bitmap(firecraft_doc::Bitmap {
            x,
            y,
            image,
        }));
        d.add_element(el, tm!("Paste"));
    });
}

/// Fireworks MX's message when a symbol dropped from the Library into a Symbol Editor would
/// end up containing itself (the drop is refused).
pub const SELF_NEST: &str = tm!("Could not drag and drop.\nAlthough symbols may contain other symbols, a symbol can not contain a copy of itself.");

/// Ctrl+X / Ctrl+C / Ctrl+V (egui turns them into clipboard events). An image from another
/// application pastes as a new bitmap object in the middle of the canvas (see `paste_image`).
fn clipboard_events(app: &mut FireCraftApp, ctx: &egui::Context) {
    if app.session.active_doc().is_none() {
        return;
    }
    let events = ctx.input(|i| i.events.clone());
    for e in events {
        match e {
            egui::Event::Copy => copy(app, ctx, false),
            egui::Event::Cut => copy(app, ctx, true),
            // Ctrl+Alt+Shift+V, Ctrl+Shift+V and Ctrl+Alt+V come as pastes too: Paste
            // Attributes, Paste Inside and Paste as Mask.
            egui::Event::Paste(_) if ctx.input(|i| i.modifiers.shift && i.modifiers.alt) => paste_attributes(app),
            egui::Event::Paste(_) if ctx.input(|i| i.modifiers.shift) => paste_inside(app),
            egui::Event::Paste(_) if ctx.input(|i| i.modifiers.alt) => paste_as_mask_key(app),
            egui::Event::Paste(text) => {
                if app.clipboard.as_ref().is_some_and(|(_, note)| *note == text) {
                    paste(app);
                } else {
                    // Text pastes into a text block being edited (text_tool.rs takes the
                    // event first); pasting it as a new text object isn't built.
                    app.status = Some((
                        tl!("To paste text, click in a text block with the Text tool, then paste.").into(),
                        false,
                    ));
                }
            }
            egui::Event::PasteImage(img) => {
                let rgba: Vec<u8> = img
                    .pixels
                    .iter()
                    .flat_map(|c| c.to_srgba_unmultiplied())
                    .collect();
                let (w, h) = (img.size[0] as u32, img.size[1] as u32);
                if let Some(image) = firecraft_raster::RgbaImage::from_rgba_bytes(w, h, &rgba) {
                    paste_image(app, image);
                }
            }
            _ => {}
        }
    }
}

/// Delete or Clear: a selected mask asks how to remove it (Delete Mask), anything else goes.
fn delete_selection(app: &mut FireCraftApp) {
    let mask = app.session.active_doc().and_then(|d| match d.selection.as_slice() {
        [r] if r.is_mask() && d.pixels.is_none() => d.mask_owner(*r),
        _ => None,
    });
    match mask {
        Some(owner) => app.dialogs.delete_mask = Some(owner),
        None => with_doc(app, |d| d.delete()),
    }
}

/// Modify > Mask, for the selected masked object (or its mask).
fn mask_items(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let owner = app.session.active_doc().and_then(|d| d.selected_mask_owner());
    let settings = owner.and_then(|o| app.session.active_doc().and_then(|d| d.mask_settings(o)));
    let (can_add, can_group) = app
        .session
        .active_doc()
        .map_or((false, false), |d| (d.can_add_mask(), d.can_group_as_mask()));
    if item(ui, tl!("Reveal All"), "", can_add) {
        with_doc(app, |d| d.add_mask(true));
    }
    if item(ui, tl!("Hide All"), "", can_add) {
        with_doc(app, |d| d.add_mask(false));
    }
    let can_paste = can_paste(app);
    if item(ui, tl!("Paste as Mask"), PASTE_MASK_KEY, can_paste && app.session.active_doc().is_some_and(|d| d.paste_as_mask_target().is_some())) {
        menu_paste(app, PasteKind::Mask);
    }
    if item(ui, tl!("Group as Mask"), "", can_group) {
        with_doc(app, |d| d.group_as_mask());
    }
    ui.separator();
    let can_sel = app.session.active_doc().is_some_and(|d| d.can_add_mask_from_selection());
    if item(ui, tl!("Reveal Selection"), "", can_sel) {
        with_doc(app, |d| d.add_mask_from_selection(true));
    }
    if item(ui, tl!("Hide Selection"), "", can_sel) {
        with_doc(app, |d| d.add_mask_from_selection(false));
    }
    ui.separator();
    let enabled = settings.is_none_or(|s| s.1.enabled);
    if item(ui, if enabled { tl!("Disable Mask") } else { tl!("Enable Mask") }, "", owner.is_some())
        && let Some(o) = owner
    {
        with_doc(app, |d| d.set_mask_enabled(o, !enabled));
    }
    let linked = settings.is_none_or(|s| s.1.linked);
    if item(ui, if linked { tl!("Unlink Mask") } else { tl!("Link Mask") }, "", owner.is_some())
        && let Some(o) = owner
    {
        with_doc(app, |d| d.set_mask_linked(o, !linked));
    }
    if item(ui, tl!("Invert Mask"), "", owner.is_some())
        && let Some(o) = owner
    {
        with_doc(app, |d| d.invert_mask(o));
    }
    if item(ui, tl!("Delete Mask..."), "", owner.is_some()) {
        app.dialogs.delete_mask = owner;
    }
}

/// Edit > Paste as Mask, Paste Inside and Paste Attributes. Fireworks MX enables Paste as Mask
/// for exactly one selected object.
fn paste_mask_items(app: &mut FireCraftApp, ui: &mut egui::Ui, can_paste: bool) {
    let target = app.session.active_doc().and_then(|d| d.paste_as_mask_target());
    if item(ui, tl!("Paste as Mask"), PASTE_MASK_KEY, can_paste && target.is_some()) {
        menu_paste(app, PasteKind::Mask);
    }
    if item(ui, tl!("Paste Inside"), "Ctrl+Shift+V", can_paste && target.is_some()) {
        menu_paste(app, PasteKind::Inside);
    }
    let can_attrs = app.session.active_doc().is_some_and(firecraft_engine::DocState::can_paste_attributes);
    if item(ui, tl!("Paste Attributes"), "Ctrl+Alt+Shift+V", can_paste && can_attrs) {
        menu_paste(app, PasteKind::Attributes);
    }
}

/// Edit > Paste Attributes: the copied top object's opacity, blend mode, effects, fill, stroke
/// and text formatting on the selected objects. Only Fireworks objects have attributes: a
/// picture from another application pastes none.
fn paste_attributes(app: &mut FireCraftApp) {
    if !app.session.active_doc().is_some_and(firecraft_engine::DocState::can_paste_attributes) {
        return;
    }
    if firecraft_sysclip::available()
        && !firecraft_sysclip::owns()
        && let Some(data) = system_picture()
    {
        match firecraft_io::read_clipboard(&data) {
            Ok(firecraft_io::Pasted::Objects(elements, symbols, tiles)) => {
                let clip = firecraft_engine::Clipboard {
                    elements,
                    symbols,
                    tiles,
                    picture: None,
                };
                with_doc(app, |d| d.paste_attributes(&clip));
            }
            Ok(firecraft_io::Pasted::Image(_)) => no_attributes(app),
            Err(e) => app.status = Some((crate::i18n::trf("Can't paste the clipboard's attributes: {error}", &[("error", &e.to_string())]), true)),
        }
        return;
    }
    if let Some((clip, _)) = app.clipboard.clone() {
        with_doc(app, |d| d.paste_attributes(&clip));
    }
}

fn no_attributes(app: &mut FireCraftApp) {
    app.status = Some((
        tl!("The clipboard holds a picture, not objects: there are no attributes to paste.").into(),
        false,
    ));
}

/// Paste as Mask's shortcut: Fireworks CS's (Fireworks MX has none).
const PASTE_MASK_KEY: &str = "Ctrl+Alt+V";

/// Ctrl+Alt+V: Paste as Mask, when there is one object to mask.
fn paste_as_mask_key(app: &mut FireCraftApp) {
    if app.session.active_doc().and_then(|d| d.paste_as_mask_target()).is_some() {
        paste_as_mask(app);
    }
}

/// Edit > Paste Inside: the clipboard's objects inside the selected object, which becomes
/// their mask (or joins an existing mask's content).
fn paste_inside(app: &mut FireCraftApp) {
    if app.session.active_doc().and_then(|d| d.paste_as_mask_target()).is_none() {
        return;
    }
    if let Some(clip) = clipboard_contents(app) {
        paste_inside_clip(app, &clip);
    }
}

fn paste_inside_clip(app: &mut FireCraftApp, clip: &firecraft_engine::Clipboard) {
    if app.session.active_doc().and_then(|d| d.paste_as_mask_target()).is_some() {
        with_doc(app, |d| d.paste_inside(clip));
    }
}

/// What a paste would bring: the system clipboard's Fireworks objects or picture, copied
/// picture files, or FireCraft's own clipboard (in that order, as Edit > Paste).
fn clipboard_contents(app: &mut FireCraftApp) -> Option<firecraft_engine::Clipboard> {
    use firecraft_engine::Clipboard;
    if firecraft_sysclip::available()
        && !firecraft_sysclip::owns()
        && let Some(data) = system_picture()
    {
        return match firecraft_io::read_clipboard(&data) {
            Ok(pasted) => pasted_clip(app, pasted, firecraft_io::clipboard_picture(&data)),
            Err(e) => {
                app.status = Some((crate::i18n::trf("Can't paste the clipboard's image: {error}", &[("error", &e.to_string())]), true));
                None
            }
        };
    }
    if firecraft_sysclip::available() {
        let files = copied_pictures();
        if !files.is_empty() {
            let canvas = app.session.active_doc().map(firecraft_engine::DocState::visible_canvas)?;
            let mut clip = Clipboard::default();
            for path in &files {
                let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                if let Ok((elements, symbols, tiles)) = std::fs::read(path)
                    .map_err(|e| e.to_string())
                    .and_then(|b| firecraft_io::file_as_paste(&b, &name, canvas).map_err(|e| e.to_string()))
                {
                    clip.elements.extend(elements);
                    clip.symbols.extend(symbols);
                    clip.tiles.extend(tiles);
                }
            }
            return (!clip.elements.is_empty()).then_some(clip);
        }
    }
    app.clipboard.as_ref().map(|(c, _)| c.clone())
}

/// What a paste brings in, as objects: a picture is a bitmap centred on the canvas.
/// `picture`: where the clipboard says the copy's picture came from
/// (`firecraft_io::clipboard_picture`).
fn pasted_clip(
    app: &FireCraftApp,
    pasted: firecraft_io::Pasted,
    picture: Option<(f64, f64, f64, f64)>,
) -> Option<firecraft_engine::Clipboard> {
    use firecraft_engine::Clipboard;
    match pasted {
        firecraft_io::Pasted::Objects(elements, symbols, tiles) => Some(Clipboard {
            elements,
            symbols,
            tiles,
            picture,
        }),
        firecraft_io::Pasted::Image(image) => {
            let d = app.session.active_doc()?;
            let (x, y) = firecraft_io::pasted_image_origin(d.visible_canvas(), (image.width(), image.height()));
            let el = firecraft_doc::Element::new(firecraft_doc::ElementKind::Bitmap(firecraft_doc::Bitmap { x, y, image }));
            Some(Clipboard {
                elements: vec![el],
                ..Clipboard::default()
            })
        }
    }
}

/// Which paste a menu asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PasteKind {
    Paste,
    Inside,
    Mask,
    Attributes,
}

/// Whether there's anything to paste: FireCraft's own copy, or a system clipboard to look in.
fn can_paste(app: &FireCraftApp) -> bool {
    app.clipboard.is_some() || firecraft_sysclip::available() || app.platform.can_read_clipboard()
}

/// A paste chosen from a menu. In the browser the system clipboard is read first and the
/// paste happens when the answer comes (`host_pastes`); Ctrl+V brings its picture in the
/// browser's paste event instead, without asking.
fn menu_paste(app: &mut FireCraftApp, kind: PasteKind) {
    if !firecraft_sysclip::available() && app.platform.can_read_clipboard() {
        app.pending_paste = Some(kind);
        app.platform.read_clipboard();
        return;
    }
    own_or_system_paste(app, kind);
}

fn own_or_system_paste(app: &mut FireCraftApp, kind: PasteKind) {
    match kind {
        PasteKind::Paste => paste(app),
        PasteKind::Inside => paste_inside(app),
        PasteKind::Mask => paste_as_mask(app),
        PasteKind::Attributes => paste_attributes(app),
    }
}

/// Pictures the host read from the system clipboard (the browser): Ctrl+V's, and the answers
/// to a menu's [`menu_paste`]. With no picture there, the menu pastes FireCraft's own copy.
pub(crate) fn host_pastes(app: &mut FireCraftApp) {
    for pasted in app.platform.take_pasted() {
        match pasted {
            crate::HostPaste::Picture(picture) => {
                if let Some(bytes) = picture.into_bytes() {
                    paste_picture(app, PasteKind::Paste, &bytes);
                }
            }
            crate::HostPaste::NewDocument(picture) => {
                if let Some(bytes) = picture.into_bytes() {
                    new_doc_from_picture(app, &bytes);
                }
            }
            crate::HostPaste::Read(read) => {
                let Some(kind) = app.pending_paste.take() else {
                    continue;
                };
                match read.map(|p| p.and_then(crate::ClipboardPicture::into_bytes)) {
                    Ok(Some(bytes)) => paste_picture(app, kind, &bytes),
                    _ if app.clipboard.is_some() => own_or_system_paste(app, kind),
                    Ok(None) => app.status = Some((tl!("The clipboard has no picture to paste.").into(), false)),
                    Err(e) => {
                        app.status = Some((
                            crate::i18n::trf("The browser didn't let FireCraft read the clipboard ({error}). Ctrl+V pastes without asking.", &[("error", &e.to_string())]),
                            true,
                        ));
                    }
                }
            }
        }
    }
}

/// An image file's bytes from the system clipboard, pasted as `kind` says.
fn paste_picture(app: &mut FireCraftApp, kind: PasteKind, bytes: &[u8]) {
    if app.session.active_doc().is_none() {
        return;
    }
    let pasted = firecraft_io::read_clipboard(bytes)
        .or_else(|_| firecraft_io::textures::decode_image(bytes).map(firecraft_io::Pasted::Image));
    match pasted {
        Err(e) => app.status = Some((crate::i18n::trf("Can't paste the clipboard's picture: {error}", &[("error", &e.to_string())]), true)),
        // FireCraft's own copy, as the browser handed it back: paste the objects.
        Ok(firecraft_io::Pasted::Image(image)) if is_own_copy(app, &image) => own_or_system_paste(app, kind),
        Ok(firecraft_io::Pasted::Image(image)) if kind == PasteKind::Paste => paste_image(app, image),
        Ok(firecraft_io::Pasted::Image(_)) if kind == PasteKind::Attributes => no_attributes(app),
        Ok(pasted) => {
            let Some(clip) = pasted_clip(app, pasted, firecraft_io::clipboard_picture(bytes)) else { return };
            match kind {
                PasteKind::Paste => with_doc(app, |d| d.paste(&clip)),
                PasteKind::Inside => paste_inside_clip(app, &clip),
                PasteKind::Mask => paste_as_mask_clip(app, clip),
                PasteKind::Attributes => with_doc(app, |d| d.paste_attributes(&clip)),
            }
        }
    }
}

/// Edit > Paste as Mask: an object that already has a mask asks whether to replace it or add
/// to it (Fireworks MX's question).
fn paste_as_mask(app: &mut FireCraftApp) {
    if let Some(clip) = clipboard_contents(app) {
        paste_as_mask_clip(app, clip);
    }
}

fn paste_as_mask_clip(app: &mut FireCraftApp, clip: firecraft_engine::Clipboard) {
    let masked = app.session.active_doc().is_some_and(|d| {
        d.paste_as_mask_target()
            .and_then(|r| d.mask_owner(r))
            .is_some()
    });
    if masked {
        app.dialogs.paste_mask = Some(clip);
    } else {
        with_doc(app, |d| d.paste_as_mask(&clip, firecraft_engine::MaskPaste::Replace));
    }
}

#[cfg(test)]
mod tests {
    use super::{fine_step, same_picture};

    /// Ctrl+Alt+arrow: one screen pixel, at most one canvas pixel (Shift: ten of each).
    #[test]
    fn fine_nudge_moves_one_screen_pixel_at_most_one_canvas_pixel() {
        assert_eq!(fine_step(1.0, 4.0), 0.25);
        assert_eq!(fine_step(1.0, 1.0), 1.0);
        assert_eq!(fine_step(1.0, 0.5), 1.0);
        assert_eq!(fine_step(10.0, 8.0), 1.25);
        assert_eq!(fine_step(10.0, 0.25), 10.0);
    }
    use firecraft_raster::{Rgba, RgbaImage};

    /// The stacking order (0: the back) of five objects after pressing `key` with `modifiers`,
    /// with object 2 selected.
    fn order_after(modifiers: egui::Modifiers, key: egui::Key) -> Vec<i32> {
        use firecraft_doc::{Bitmap, Document, Element, ElementKind};
        use firecraft_engine::{DocState, ElementRef};
        struct NoPlatform;
        impl crate::Platform for NoPlatform {
            fn open_file(&mut self) -> Option<(String, Vec<u8>)> {
                None
            }
            fn save_file(&mut self, _: &str, _: &[u8]) -> crate::SaveStatus {
                crate::SaveStatus::Cancelled
            }
        }
        let mut d = DocState::new(Document::new(100, 100, 72.0, Some(Rgba::WHITE)));
        for x in 0..5 {
            let image = RgbaImage::new(5, 5, Rgba::new(200, 0, 0, 255));
            d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x, y: 0, image })), "Add");
        }
        d.selection = vec![ElementRef::new(0, 2)];
        let mut app = crate::FireCraftApp::new(Box::new(NoPlatform));
        app.session.docs.push(d);
        app.session.active = 0;
        let event = egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        let input = egui::RawInput { events: vec![event], ..Default::default() };
        let ctx = egui::Context::default();
        ctx.run_ui(input, |ui| super::shortcuts(&mut app, ui.ctx())).textures_delta.clear();
        let elements = &app.session.docs[0].doc.layers[0].elements(0);
        let x = |e: &Element| if let ElementKind::Bitmap(b) = &e.kind { b.x as i32 } else { -1 };
        elements.iter().map(x).collect()
    }

    /// Ctrl+Up/Down also match with Shift held, so they mustn't take Ctrl+Shift+Up/Down.
    #[test]
    fn arrange_keys_with_shift_go_all_the_way() {
        use egui::{Key, Modifiers};
        let cmd = Modifiers::CTRL | Modifiers::COMMAND;
        let shift = cmd | Modifiers::SHIFT;
        assert_eq!(order_after(shift, Key::ArrowDown), [2, 0, 1, 3, 4], "Send to Back");
        assert_eq!(order_after(cmd, Key::ArrowDown), [0, 2, 1, 3, 4], "Send Backward");
        assert_eq!(order_after(cmd, Key::ArrowUp), [0, 1, 3, 2, 4], "Bring Forward");
        assert_eq!(order_after(shift, Key::ArrowUp), [0, 1, 3, 4, 2], "Bring to Front");
    }

    /// What a browser's premultiplied decode and re-encode does to a pixel.
    fn premultiplied(p: Rgba) -> Rgba {
        if p.a == 0 {
            return Rgba::new(0, 0, 0, 0);
        }
        let back = |c: u8| {
            let pre = (u32::from(c) * u32::from(p.a) + 127) / 255;
            ((pre * 255 + u32::from(p.a) / 2) / u32::from(p.a)).min(255) as u8
        };
        Rgba::new(back(p.r), back(p.g), back(p.b), p.a)
    }

    #[test]
    fn own_copy_survives_browser_reencoding() {
        let pixels: Vec<Rgba> = (0..256u32)
            .flat_map(|a| (0..64u32).map(move |c| Rgba::new((c * 4) as u8, 255 - (c * 4) as u8, (c * 7 % 256) as u8, a as u8)))
            .collect();
        let copied = RgbaImage::from_pixels(64, 256, pixels.clone()).unwrap();
        let back = RgbaImage::from_pixels(64, 256, pixels.into_iter().map(premultiplied).collect()).unwrap();
        assert!(same_picture(&copied, &back));
    }

    #[test]
    fn other_pictures_are_not_own_copy() {
        let copied = RgbaImage::new(8, 8, Rgba::new(200, 40, 40, 255));
        assert!(!same_picture(&copied, &RgbaImage::new(8, 8, Rgba::new(200, 40, 44, 255))));
        assert!(!same_picture(&copied, &RgbaImage::new(8, 9, Rgba::new(200, 40, 40, 255))));
        assert!(!same_picture(&copied, &RgbaImage::new(8, 8, Rgba::new(200, 40, 40, 128))));
    }
}
