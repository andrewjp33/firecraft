//! Fireworks CS's stroke controls in the Property inspector, after FirePixel's `stroke_panel`
//! (`fp-ui/src/inspector/obj_quads.rs`, Apache-2.0): the colour box with the stroke footer
//! (placement for a selection), the tip size, the stroke category menu (None, the categories
//! with their presets, Stroke Options...), the placement buttons, the edge preview and the edge
//! softness. For the selected paths, or for the tools' new strokes.

use egui::{Color32, Rect, Sense, Stroke as Line, StrokeKind, vec2};
use firecraft_doc::brush_presets::{self, BRUSH_PRESETS};
use firecraft_doc::{ElementKind, Stroke};

use crate::FireCraftApp;
use crate::fpui::color_picker::{self as cp, ColorChoice, Footer};
use crate::fpui::{fields, glyphs::Glyph};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// The selected paths.
    Selection,
    /// New strokes (Tools panel / shape tool options).
    Tool,
}

/// What the controls show.
struct Shown {
    has: bool,
    color: Option<firecraft_raster::Rgba>,
    size: f64,
    softness: u8,
    placement: u8,
    label: String,
    preset: Option<usize>,
    /// Texture name and amount (%).
    texture: String,
    texture_amount: i32,
}

fn shown(app: &FireCraftApp, target: Target) -> Option<Shown> {
    match target {
        Target::Tool => {
            let o = &app.session.options;
            let p = BRUSH_PRESETS.get(o.stroke_preset);
            Some(Shown {
                has: o.stroke.is_some(),
                color: o.stroke,
                size: o.stroke_size as f64,
                softness: o.stroke_softness,
                placement: o.stroke_placement,
                label: if o.stroke.is_some() {
                    p.map(brush_presets::label).map(|l| crate::i18n::tr_any(&l).to_owned()).unwrap_or_default()
                } else {
                    tl!("None").into()
                },
                preset: Some(o.stroke_preset),
                texture: o
                    .stroke_texture
                    .as_ref()
                    .map(|t| t.name.clone())
                    .unwrap_or_default(),
                texture_amount: tool_brush(app).int_of("BTB").unwrap_or(0).clamp(0, 1000) as i32 / 10,
            })
        }
        Target::Selection => {
            let d = app.session.active_doc()?;
            // The first selected path or text object's stroke.
            let s: Option<&Stroke> = d.paint_refs().iter().find_map(|r| d.element(*r)?.stroke_slot())?;
            Some(Shown {
                has: s.is_some(),
                color: s.map(|s| s.color),
                size: s.map_or(1.0, |s| s.diameter),
                softness: s.map_or(0, |s| s.softness),
                placement: s.map_or(1, |s| s.placement),
                label: match s {
                    Some(s) => s
                        .brush
                        .as_ref()
                        .map(brush_presets::node_label)
                        .map(|l| crate::i18n::tr_any(&l).to_owned())
                        .unwrap_or_else(|| s.name.trim_start_matches("bn_").to_owned()),
                    None => tl!("None").into(),
                },
                preset: s.and_then(|s| brush_presets::find(&s.category, &s.name)),
                texture: s
                    .and_then(|s| s.texture.as_ref())
                    .map(|t| t.name.clone())
                    .unwrap_or_default(),
                texture_amount: s.map_or(0, |s| s.texture_amount() / 10),
            })
        }
    }
}

/// The tip preview beside "Edge" (FirePixel's `paint_edge_preview`).
fn paint_edge_preview(p: &egui::Painter, pv: Rect, col: Color32, size: f64, soft: u8) {
    let full = (pv.height() / 2.0 - 2.0).max(1.0);
    let r0 = (size.max(1.0) as f32 / 2.0).clamp(0.5, full);
    let steps = if r0 < 2.0 { 1 } else { 4 };
    for k in 0..steps {
        let f = 1.0 - k as f32 / steps as f32;
        let a = if soft == 0 {
            255
        } else {
            (255.0 * (1.0 - f * soft as f32 / 120.0)).clamp(30.0, 255.0) as u8
        };
        p.circle_filled(
            pv.center(),
            r0 * f,
            Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), a),
        );
    }
}

pub fn show(app: &mut FireCraftApp, ui: &mut egui::Ui, target: Target) {
    show_in(app, ui, target, "panel");
}

/// The stroke controls; `place` keeps their ids apart where they show twice (the Stroke Options
/// window over the Property inspector).
pub fn show_in(app: &mut FireCraftApp, ui: &mut egui::Ui, target: Target, place: &'static str) {
    let Some(s) = shown(app, target) else { return };
    let sel = target == Target::Selection;
    let id = egui::Id::unique(("pi-stroke", sel, place));
    ui.vertical(|ui| {
        // Row 1: colour, size, category.
        ui.horizontal(|ui| {
            crate::icons::glyph(ui, crate::icons::Glyph::Pencil, 16.0);
            let footer = Footer::Stroke {
                placement: (sel && s.has).then_some(s.placement),
                // Without a stroke there is nothing to place (as the placement buttons below).
                enabled: sel && s.has,
                options: false,
            };
            match cp::color_box(
                ui,
                ("pi-stroke-color", sel, place),
                vec2(22.0, 14.0),
                s.color,
                footer,
            ) {
                Some(ColorChoice::Color(c)) => set_color(app, target, Some(cp::to_rgba(c))),
                Some(ColorChoice::None) => set_color(app, target, None),
                Some(ColorChoice::Placement(k)) => set_placement(app, k),
                _ => {}
            }
            let mut size = s.size.round();
            let before = size;
            // Fireworks MX's slider goes to 100, but it takes any size typed up to 1000 (5000 and
            // 99999 became 1000; measured 2026-11-28). Dragging stops at 100 likewise.
            let resp = ui.add_enabled(
                s.has,
                egui::DragValue::new(&mut size)
                    .range(1.0..=1000.0)
                    .max_decimals(0)
                    .suffix(" px"),
            );
            let size = fields::cap_drag(&resp, before, size, 100.0);
            if resp.changed() {
                match target {
                    Target::Tool => app.session.options.stroke_size = size as u32,
                    Target::Selection => edit(app, tm!("Stroke Size"), &resp, move |st| st.diameter = size),
                }
            } else if resp.drag_started() {
                begin(app, target, tm!("Stroke Size"));
            }
            finish(app, target, &resp);
            category_menu(app, ui, target, &s);
        });
        // Row 2: placement, edge preview, softness.
        ui.horizontal(|ui| {
            if sel {
                for (g, k, tip) in [
                    (Glyph::StrokeInside, 0u8, tl!("Stroke inside")),
                    (Glyph::StrokeCenter, 1, tl!("Stroke centered")),
                    (Glyph::StrokeOutside, 2, tl!("Stroke outside")),
                ] {
                    let (r, _) = ui.allocate_exact_size(vec2(22.0, 18.0), Sense::hover());
                    // Without a stroke none is chosen, as in the stroke color pop-up.
                    if fields::toggle(ui, id.with(("place", k)), r, g, s.has && s.placement == k, s.has, tip) {
                        set_placement(app, k);
                    }
                }
            }
            ui.add_enabled(s.has, egui::Label::new(tl!("Edge:")));
            let (pv, _) = ui.allocate_exact_size(vec2(22.0, 18.0), Sense::hover());
            ui.painter().rect_filled(pv, 0.0, Color32::WHITE);
            ui.painter().rect_stroke(
                pv,
                0.0,
                Line::new(1.0, Color32::from_gray(140)),
                StrokeKind::Inside,
            );
            if s.has {
                let c = s.color.unwrap_or(firecraft_raster::Rgba::BLACK);
                paint_edge_preview(
                    ui.painter(),
                    pv,
                    Color32::from_rgb(c.r, c.g, c.b),
                    s.size,
                    s.softness,
                );
            }
            let mut soft = s.softness as f64;
            let resp = ui.add_enabled(
                s.has,
                egui::DragValue::new(&mut soft).range(0.0..=100.0).max_decimals(0),
            );
            if resp.changed() {
                let v = soft.round().clamp(0.0, 100.0) as u8;
                match target {
                    Target::Tool => app.session.options.stroke_softness = v,
                    Target::Selection => edit(app, tm!("Stroke Edge"), &resp, move |st| st.softness = v),
                }
            } else if resp.drag_started() {
                begin(app, target, tm!("Stroke Edge"));
            }
            finish(app, target, &resp);
        });
        // Row 3: texture and its amount (Fireworks: "Texture: Grain  0%").
        ui.horizontal(|ui| {
            ui.add_enabled(s.has, egui::Label::new(tl!("Texture:")));
            if let Some(t) = texture_picker(app, ui, TextureSlot::Stroke, &s.texture, s.has) {
                match target {
                    Target::Tool => app.session.options.stroke_texture = Some(t),
                    Target::Selection => {
                        if let Some(d) = app.session.active_doc_mut() {
                            d.edit_stroke(tm!("Stroke Texture"), false, move |st| st.texture = Some(t.clone()));
                        }
                    }
                }
            }
            let mut amount = s.texture_amount as f64;
            let resp = ui.add_enabled(
                s.has,
                egui::DragValue::new(&mut amount)
                    .range(0.0..=100.0)
                    .max_decimals(0)
                    .suffix("%"),
            );
            if resp.changed() {
                let v = (amount.round() as i32).clamp(0, 100) * 10;
                match target {
                    Target::Tool => {
                        let mut f = brush_presets::BrushFields::from_node(&tool_brush(app));
                        let base = tool_brush(app);
                        f.texture_blend = v;
                        app.session.options.stroke_brush = Some(f.to_node(&base));
                    }
                    Target::Selection => {
                        edit(app, tm!("Stroke Texture"), &resp, move |st| st.set_texture_amount(v))
                    }
                }
            } else if resp.drag_started() {
                begin(app, target, tm!("Stroke Texture"));
            }
            finish(app, target, &resp);
        });
        // Row 4 (the selection): Fireworks MX's "Fill over stroke".
        if sel
            && let Some(on) = app
                .session
                .active_doc()
                .and_then(|d| d.selected_fill_over_stroke())
        {
            let mut v = on;
            let resp = ui
                .add_enabled(s.has, egui::Checkbox::new(&mut v, tl!("Fill over stroke")))
                .on_hover_text(tl!("Draw fill color over stroke"));
            if resp.changed()
                && let Some(d) = app.session.active_doc_mut()
            {
                d.set_fill_over_stroke(v);
            }
        }
    });
}

/// The brush new strokes get (an edited one, or the chosen preset's).
fn tool_brush(app: &FireCraftApp) -> firecraft_fwpng::Node {
    let o = &app.session.options;
    o.stroke_brush.clone().unwrap_or_else(|| {
        let st = o.new_stroke(o.stroke.unwrap_or(firecraft_raster::Rgba::BLACK));
        st.brush
            .clone()
            .unwrap_or_else(|| firecraft_doc::stroke_fw::pencil_preset(&st))
    })
}

/// The textures of the active document's strokes and fills (also inside groups and masks).
fn document_textures(app: &FireCraftApp) -> Vec<firecraft_doc::Texture> {
    fn walk(els: &[firecraft_doc::Element], out: &mut Vec<firecraft_doc::Texture>) {
        for e in els {
            match &e.kind {
                ElementKind::Path(p) => {
                    let stroke = p.stroke.as_ref().and_then(|s| s.texture.as_ref());
                    let fill = p.fill.as_ref().and_then(|f| f.texture.as_ref());
                    for t in [stroke, fill].into_iter().flatten() {
                        if !out.iter().any(|o| o.name == t.name) {
                            out.push(t.unplaced());
                        }
                    }
                }
                ElementKind::Group(c) => walk(c, out),
                ElementKind::Masked { content, mask, .. } => {
                    walk(content, out);
                    walk(std::slice::from_ref(mask), out);
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    if let Some(d) = app.session.active_doc() {
        for l in &d.doc.layers {
            for c in &l.cells {
                walk(c, &mut out);
            }
        }
    }
    out
}

/// Which texture menu is asking for an image file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextureSlot {
    Stroke,
    Fill,
}

/// The texture menu (strokes and fills): Fireworks' textures (when found), FireCraft's built-in
/// ones, those in the document, and Other... (an image file). Returns the texture chosen.
pub(crate) fn texture_picker(
    app: &mut FireCraftApp,
    ui: &mut egui::Ui,
    slot: TextureSlot,
    current: &str,
    enabled: bool,
) -> Option<firecraft_doc::Texture> {
    let mut pick: Option<String> = None;
    let mut other = false;
    let label = if current.is_empty() {
        tl!("None").to_owned()
    } else {
        current.to_owned()
    };
    let button = egui::Button::new(format!("{label}     ")).min_size(vec2(130.0, 18.0));
    let (resp, _) = ui
        .add_enabled_ui(enabled, |ui| {
            egui::containers::menu::MenuButton::from_button(button)
                .config(crate::theme::menu_config())
                .ui(ui, |ui| {
                for t in document_textures(app) {
                    app.texture_library().add(t);
                }
                let lib = app.texture_library();
                if !lib.has_fireworks() {
                    ui.weak(tl!("Fireworks' textures: set its folder\nin Edit > Preferences"));
                    ui.separator();
                }
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for name in lib.names() {
                        if ui.selectable_label(name == current, &name).clicked() {
                            pick = Some(name);
                            ui.close();
                        }
                    }
                });
                ui.separator();
                if ui.button(tl!("Other...")).clicked() {
                    other = true;
                    ui.close();
                }
            })
        })
        .inner;
    let r = resp.rect;
    let arrow = Rect::from_center_size(egui::pos2(r.right() - 10.0, r.center().y), vec2(9.0, 9.0));
    crate::fpui::glyphs::chevron_down(
        ui.painter(),
        arrow,
        if crate::theme::pal().dark {
            if enabled { crate::theme::pal().glyph } else { crate::theme::pal().glyph_disabled }
        } else {
            Color32::from_gray(if enabled { 40 } else { 150 })
        },
    );
    let file = if other {
        let file = app.platform.open_image();
        if file.is_none() {
            // The browser delivers the file on a later frame.
            app.awaiting_texture = Some(slot);
        }
        file.map(Ok)
    } else if app.awaiting_texture == Some(slot) {
        let file = app.platform.take_image();
        if file.is_some() {
            app.awaiting_texture = None;
        }
        file
    } else {
        None
    };
    match file {
        Some(file) => load_texture(app, file),
        None => pick.and_then(|n| app.texture_library().get(&n)),
    }
}

/// Make a texture from an image file (Other...) and add it to the library.
fn load_texture(
    app: &mut FireCraftApp,
    file: Result<(String, Vec<u8>), String>,
) -> Option<firecraft_doc::Texture> {
    let decoded = file.and_then(|(name, bytes)| {
        firecraft_io::textures::decode_image(&bytes)
            .map(|img| (name.clone(), img))
            .map_err(|e| crate::i18n::trf("Could not read {file}: {error}", &[("file", &name), ("error", &e.to_string())]))
    });
    let (name, img) = match decoded {
        Ok(ok) => ok,
        Err(message) => {
            app.dialogs.message = Some((tl!("Texture").into(), message));
            return None;
        }
    };
    let stem = std::path::Path::new(&name)
        .file_stem()
        .map_or_else(|| name.clone(), |n| n.to_string_lossy().to_string());
    let texture = firecraft_doc::Texture::new(
        stem,
        img.width(),
        img.height(),
        firecraft_io::textures::mask_from_image(&img),
    )?;
    app.texture_library().add(texture.clone());
    Some(texture)
}

/// Start a live edit for a dragged value (one undo step for the drag).
fn begin(app: &mut FireCraftApp, target: Target, label: &str) {
    if target == Target::Selection
        && let Some(d) = app.session.active_doc_mut()
    {
        d.begin_live_edit(label);
    }
}

/// Change the selected strokes: live while the value is dragged, else one undo step.
fn edit(app: &mut FireCraftApp, label: &str, resp: &egui::Response, f: impl Fn(&mut Stroke)) {
    let dragging = resp.dragged() || resp.drag_stopped();
    if let Some(d) = app.session.active_doc_mut() {
        if resp.drag_started() {
            d.begin_live_edit(label);
        }
        d.edit_stroke(label, dragging, f);
    }
}

/// A dragged value's undo step is recorded when the mouse is released.
fn finish(app: &mut FireCraftApp, target: Target, resp: &egui::Response) {
    if target == Target::Selection
        && resp.drag_stopped()
        && let Some(d) = app.session.active_doc_mut()
    {
        d.commit_live_edit();
    }
}

fn set_color(app: &mut FireCraftApp, target: Target, c: Option<firecraft_raster::Rgba>) {
    match target {
        Target::Tool => app.session.options.stroke = c,
        Target::Selection => {
            if let Some(d) = app.session.active_doc_mut() {
                d.set_stroke_color(c);
            }
        }
    }
}

fn set_placement(app: &mut FireCraftApp, k: u8) {
    if let Some(d) = app.session.active_doc_mut() {
        d.edit_stroke(tm!("Stroke Position"), false, move |st| st.placement = k.min(2));
    }
}

/// The stroke category menu: None, each category with its presets, Stroke Options...
fn category_menu(app: &mut FireCraftApp, ui: &mut egui::Ui, target: Target, s: &Shown) {
    let mut pick: Option<Option<usize>> = None;
    let mut pick_options = false;
    let button = egui::Button::new(format!("{}     ", s.label)).min_size(vec2(130.0, 18.0));
    let (resp, _) = egui::containers::menu::MenuButton::from_button(button)
                .config(crate::theme::menu_config())
                .ui(ui, |ui| {
        if ui.selectable_label(!s.has, tl!("None")).clicked() {
            pick = Some(None);
            ui.close();
        }
        ui.separator();
        for &(cat, cat_label) in brush_presets::CATEGORY_LABELS {
            ui.menu_button(crate::i18n::tr_any(cat_label), |ui| {
                for (i, p) in BRUSH_PRESETS
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.category == cat)
                {
                    let on = s.has && s.preset == Some(i);
                    if ui.selectable_label(on, crate::i18n::tr_any(&brush_presets::label(p))).clicked() {
                        pick = Some(Some(i));
                        ui.close();
                    }
                }
            });
        }
        ui.separator();
        if ui.button(tl!("Stroke Options...")).clicked() {
            pick_options = true;
            ui.close();
        }
    });
    // The drop-down arrow (FirePixel's chevron glyph).
    let r = resp.rect;
    let arrow = Rect::from_center_size(egui::pos2(r.right() - 10.0, r.center().y), vec2(9.0, 9.0));
    let ink = if crate::theme::pal().dark { crate::theme::pal().glyph } else { Color32::from_gray(40) };
    crate::fpui::glyphs::chevron_down(ui.painter(), arrow, ink);
    if pick_options {
        crate::stroke_dialog::open(app, target == Target::Tool);
    }
    let Some(choice) = pick else { return };
    match (target, choice) {
        (Target::Tool, None) => app.session.options.stroke = None,
        (Target::Tool, Some(i)) => {
            let o = &mut app.session.options;
            if o.stroke.is_none() {
                o.stroke = Some(firecraft_raster::Rgba::BLACK);
                o.stroke_size = BRUSH_PRESETS.get(i).map_or(1, |p| p.diameter.max(1) as u32);
            }
            o.stroke_preset = i;
            o.stroke_brush = None;
            o.stroke_softness = BRUSH_PRESETS
                .get(i)
                .map_or(0, |p| (p.softness / 10).clamp(0, 100) as u8);
        }
        (Target::Selection, None) => set_color(app, target, None),
        (Target::Selection, Some(i)) => {
            let opts = app.session.options.clone();
            if let Some(d) = app.session.active_doc_mut() {
                d.set_stroke_preset(i, &opts);
            }
        }
    }
}
