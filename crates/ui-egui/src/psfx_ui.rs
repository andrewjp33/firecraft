//! The settings popup of "PS Live Effects" (Fireworks CS's layer styles): the ten sub-effects
//! with their on/off boxes on the left, the chosen one's settings on the right, like Fireworks
//! CS6's dialog. Each change rewrites only the field it touches in that sub-effect's record
//! (`firecraft_raster::psfx::Record`), so values FireCraft doesn't edit survive.

use egui::vec2;
use firecraft_doc::EffectEntry;
use firecraft_raster::Rgba;
use firecraft_raster::psfx::{self, BLEND_MODES, CONTOURS, NAMES, Record};

use crate::theme;

/// The sub-effects' names in the list.
const LABELS: [&str; 10] = [
    "Drop Shadow",
    "Inner Shadow",
    "Outer Glow",
    "Inner Glow",
    "Bevel and Emboss",
    "Satin",
    "Color Overlay",
    "Gradient Overlay",
    "Pattern Overlay",
    "Stroke",
];

const STYLES: &[(&str, &str)] = &[
    ("outerBevel", "Outer Bevel"),
    ("innerBevel", "Inner Bevel"),
    ("emboss", "Emboss"),
    ("pillowEmboss", "Pillow Emboss"),
    ("strokeEmboss", "Stroke Emboss"),
];
const TECHNIQUES: &[(&str, &str)] = &[
    ("softMatte", "Smooth"),
    ("preciseMatte", "Chisel Hard"),
    ("slopeLimitMatte", "Chisel Soft"),
];
const DIRECTIONS: &[(&str, &str)] = &[("stampUp", "Up"), ("stampIn", "Down")];
const GLOW_TECHNIQUES: &[(&str, &str)] = &[("softMatte", "Softer"), ("preciseMatte", "Precise")];
const SOURCES: &[(&str, &str)] = &[("centerGlow", "Center"), ("edgeGlow", "Edge")];
const GRADIENT_STYLES: &[(&str, &str)] = &[
    ("linear", "Linear"),
    ("radial", "Radial"),
    ("angle", "Angle"),
    ("reflected", "Reflected"),
    ("diamond", "Diamond"),
];
const POSITIONS: &[(&str, &str)] = &[
    ("outsetFrame", "Outside"),
    ("insetFrame", "Inside"),
    ("centeredFrame", "Center"),
];

/// A sub-effect's record in an entry (its default, switched off, when the entry has none).
fn record(e: &EffectEntry, name: &str) -> Record {
    Record::parse(name, e.get(name).unwrap_or(psfx::default_record(name)))
}

/// The popup's contents; true when anything changed (the entry is updated).
pub fn editor(ui: &mut egui::Ui, e: &mut EffectEntry) -> bool {
    let sel_id = egui::Id::unique("psfx_page");
    let mut sel: usize = ui.data(|d| d.get_temp(sel_id)).unwrap_or_else(|| {
        // Open on the first sub-effect that is on.
        NAMES.iter().position(|n| record(e, n).enabled()).unwrap_or(0)
    });
    let mut changed = false;
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(150.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, (name, text)) in NAMES.iter().zip(LABELS).enumerate() {
                let mut r = record(e, name);
                ui.horizontal(|ui| {
                    let mut on = r.enabled();
                    if ui.checkbox(&mut on, "").on_hover_text("Turn this effect on or off").changed() {
                        r.set("enabled", if on { "1" } else { "0" });
                        changed |= store(e, &r);
                        if on {
                            sel = i;
                        }
                    }
                    let label = if sel == i {
                        theme::current_label(ui, text, egui::Sense::click())
                    } else {
                        ui.add(egui::Label::new(text).sense(egui::Sense::click()))
                    };
                    if label.clicked() {
                        sel = i;
                    }
                });
            }
        });
        // A plain gap: a separator in a row grows to the window's full height.
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.set_min_width(330.0);
            let (name, text) = NAMES.into_iter().zip(LABELS).nth(sel).unwrap_or(("dropShadow", "Drop Shadow"));
            let mut r = record(e, name);
            ui.strong(text);
            if !r.enabled() {
                ui.weak("Off: check the box to use it.");
            }
            ui.add_space(4.0);
            let mut ch = false;
            egui::Grid::new(("psfx_fields", name))
                .num_columns(2)
                .spacing(vec2(8.0, 4.0))
                .show(ui, |ui| ch = page(ui, name, &mut r));
            if ch {
                // Editing a sub-effect turns it on.
                r.set("enabled", "1");
                changed |= store(e, &r);
            }
        });
    });
    ui.data_mut(|d| d.insert_temp(sel_id, sel));
    changed
}

/// Write a record back (and the record count Fireworks CS6 keeps); true when it changed.
fn store(e: &mut EffectEntry, r: &Record) -> bool {
    let text = r.text();
    if e.get(&r.effect) == Some(text.as_str()) {
        return false;
    }
    if e.get("Dict").is_none() {
        e.set("Dict", "10");
    }
    e.set(&r.effect, text);
    true
}

/// The fields of one sub-effect; true when one changed.
fn page(ui: &mut egui::Ui, name: &str, r: &mut Record) -> bool {
    let mut c = false;
    match name {
        "dropShadow" | "innerShadow" => {
            c |= blend(ui, r, "mode");
            c |= color(ui, r, "Color", "color");
            c |= number(ui, r, "Opacity", "opacity", 0.0, 100.0, "%");
            c |= angle(ui, r);
            c |= number(ui, r, "Distance", "distance", 0.0, 1000.0, " px");
            let spread = if name == "dropShadow" { "Spread" } else { "Choke" };
            c |= number(ui, r, spread, "chokeMatte", 0.0, 100.0, "%");
            c |= number(ui, r, "Size", "blur", 0.0, 250.0, " px");
            c |= contour(ui, r, "Contour", "transferSpec");
            c |= flag(ui, r, "Anti-aliased", "antiAlias");
            c |= number(ui, r, "Noise", "noise", 0.0, 100.0, "%");
            if name == "dropShadow" {
                c |= flag(ui, r, "Layer knocks out drop shadow", "layerConceals");
            }
        }
        "outerGlow" | "innerGlow" => {
            c |= blend(ui, r, "mode");
            c |= glow(ui, r, "Opacity", 0, 0.0, 100.0, "%");
            c |= glow(ui, r, "Noise", 3, 0.0, 100.0, "%");
            c |= color(ui, r, "Color", "color");
            c |= choice(ui, r, "Technique", "glowTechnique", GLOW_TECHNIQUES);
            if name == "innerGlow" {
                c |= choice(ui, r, "Source", "innerGlowSource", SOURCES);
            }
            let spread = if name == "outerGlow" { "Spread" } else { "Choke" };
            c |= glow(ui, r, spread, 1, 0.0, 100.0, "%");
            c |= glow(ui, r, "Size", 2, 0.0, 250.0, " px");
            c |= contour(ui, r, "Contour", "transferSpec");
            c |= flag(ui, r, "Anti-aliased", "antiAlias");
            c |= glow(ui, r, "Range", 5, 1.0, 100.0, "%");
            c |= glow(ui, r, "Jitter", 4, 0.0, 100.0, "%");
        }
        "bevelEmboss" => {
            c |= choice(ui, r, "Style", "bevelStyle", STYLES);
            c |= choice(ui, r, "Technique", "bevelTechnique", TECHNIQUES);
            c |= number(ui, r, "Depth", "strengthRatio", 1.0, 1000.0, "%");
            c |= choice(ui, r, "Direction", "bevelDirection", DIRECTIONS);
            c |= number(ui, r, "Size", "blur", 0.0, 250.0, " px");
            c |= number(ui, r, "Soften", "softness", 0.0, 16.0, " px");
            c |= angle(ui, r);
            c |= number(ui, r, "Altitude", "localLightingAltitude", 0.0, 90.0, "°");
            c |= contour(ui, r, "Gloss contour", "transparencyShape");
            c |= flag(ui, r, "Anti-aliased", "antialiasGloss");
            c |= blend(ui, r, "highlightMode");
            c |= color(ui, r, "Highlight color", "highlightColor");
            c |= number(ui, r, "Highlight opacity", "highlightOpacity", 0.0, 100.0, "%");
            c |= blend_labelled(ui, r, "Shadow mode", "shadowMode");
            c |= color(ui, r, "Shadow color", "shadowColor");
            c |= number(ui, r, "Shadow opacity", "shadowOpacity", 0.0, 100.0, "%");
        }
        "satin" => {
            c |= blend(ui, r, "mode");
            c |= color(ui, r, "Color", "color");
            c |= number(ui, r, "Opacity", "opacity", 0.0, 100.0, "%");
            c |= number(ui, r, "Angle", "localLightingAngle", -180.0, 180.0, "°");
            c |= number(ui, r, "Distance", "distance", 1.0, 250.0, " px");
            c |= number(ui, r, "Size", "blur", 0.0, 250.0, " px");
            c |= contour(ui, r, "Contour", "mappingShape");
            c |= flag(ui, r, "Anti-aliased", "antiAlias");
            c |= flag(ui, r, "Invert", "invert");
        }
        "solidFill" => {
            c |= blend(ui, r, "mode");
            c |= color(ui, r, "Color", "color");
            c |= number(ui, r, "Opacity", "opacity", 0.0, 100.0, "%");
        }
        "gradientFill" => {
            c |= blend(ui, r, "mode");
            c |= number(ui, r, "Opacity", "opacity", 0.0, 100.0, "%");
            c |= gradient(ui, r);
            c |= flag(ui, r, "Reverse", "reverse");
            c |= choice(ui, r, "Style", "type", GRADIENT_STYLES);
            c |= flag(ui, r, "Align with layer", "align");
            c |= number(ui, r, "Angle", "angle", -180.0, 180.0, "°");
            c |= number(ui, r, "Scale", "scale", 10.0, 150.0, "%");
            c |= number(ui, r, "Offset X", "horizontal", -100.0, 100.0, "%");
            c |= number(ui, r, "Offset Y", "vertical", -100.0, 100.0, "%");
        }
        "patternFill" => {
            c |= blend(ui, r, "mode");
            c |= number(ui, r, "Opacity", "opacity", 0.0, 100.0, "%");
            ui.label("Pattern");
            ui.label(r.str("patternName", "")).on_hover_text(
                "The pattern is drawn with a FireCraft stand-in: the original patterns can't be shipped",
            );
            ui.end_row();
            c |= number(ui, r, "Scale", "scale", 1.0, 1000.0, "%");
            c |= flag(ui, r, "Link with layer", "align");
            c |= number(ui, r, "Offset X", "horizontal", -1000.0, 1000.0, " px");
            c |= number(ui, r, "Offset Y", "vertical", -1000.0, 1000.0, " px");
        }
        "stroke" => {
            c |= number(ui, r, "Size", "size", 1.0, 250.0, " px");
            c |= choice(ui, r, "Position", "style", POSITIONS);
            c |= blend(ui, r, "mode");
            c |= number(ui, r, "Opacity", "opacity", 0.0, 100.0, "%");
            if r.str("paintType", "solidColor") == "solidColor" {
                c |= color(ui, r, "Color", "color");
            } else {
                ui.label("Fill");
                ui.weak("Gradient or pattern (kept; drawn as a color)");
                ui.end_row();
            }
        }
        _ => {}
    }
    c
}

/// A number field with a slider, stored with six decimals like Fireworks CS6.
fn number(ui: &mut egui::Ui, r: &mut Record, label: &str, field: &str, min: f64, max: f64, suffix: &str) -> bool {
    ui.label(label);
    let mut v = r.num(field, min.max(0.0)).clamp(min, max);
    let changed = theme::slider(ui, egui::Slider::new(&mut v, min..=max).max_decimals(0).suffix(suffix)).changed();
    ui.end_row();
    if changed {
        r.set(field, &format!("{:.6}", v.round()));
    }
    changed
}

/// The light angle and the "Use global light" box (CS6's global light is 120 degrees).
fn angle(ui: &mut egui::Ui, r: &mut Record) -> bool {
    let mut c = number(ui, r, "Angle", "localLightingAngle", -180.0, 180.0, "°");
    if c {
        r.set("useGlobalAngle", "0");
    }
    c |= flag(ui, r, "Use global light (120°)", "useGlobalAngle");
    c
}

/// One of a glow's `:`-separated numbers (opacity, choke, size, noise, jitter, range).
fn glow(ui: &mut egui::Ui, r: &mut Record, label: &str, i: usize, min: f64, max: f64, suffix: &str) -> bool {
    ui.label(label);
    let mut g = r.glow();
    let Some(slot) = g.get_mut(i) else {
        ui.end_row();
        return false;
    };
    let mut v = slot.clamp(min, max);
    let changed = theme::slider(ui, egui::Slider::new(&mut v, min..=max).max_decimals(0).suffix(suffix)).changed();
    ui.end_row();
    if changed {
        *slot = v.round();
        r.set_glow(g);
    }
    changed
}

fn flag(ui: &mut egui::Ui, r: &mut Record, label: &str, field: &str) -> bool {
    ui.label(label);
    let mut v = r.flag(field);
    let changed = ui.checkbox(&mut v, "").changed();
    ui.end_row();
    if changed {
        r.set(field, if v { "1" } else { "0" });
    }
    changed
}

fn choice(ui: &mut egui::Ui, r: &mut Record, label: &str, field: &str, options: &[(&str, &str)]) -> bool {
    ui.label(label);
    let cur = r.get(field).unwrap_or_default();
    let shown = options.iter().find(|(v, _)| *v == cur).map_or(cur.as_str(), |(_, l)| l).to_owned();
    let mut out = None;
    theme::combo(("psfx_choice", field)).selected_text(shown).show_ui(ui, |ui| {
        for (v, l) in options {
            if ui.selectable_label(cur == *v, *l).clicked() {
                out = Some(*v);
            }
        }
    });
    ui.end_row();
    match out {
        Some(v) if v != cur => {
            r.set(field, v);
            true
        }
        _ => false,
    }
}

fn blend(ui: &mut egui::Ui, r: &mut Record, field: &str) -> bool {
    let label = if field == "highlightMode" { "Highlight mode" } else { "Blend mode" };
    blend_labelled(ui, r, label, field)
}

fn blend_labelled(ui: &mut egui::Ui, r: &mut Record, label: &str, field: &str) -> bool {
    choice(ui, r, label, field, BLEND_MODES)
}

/// A colour box (Fireworks CS's colour pop-up), stored as `RGBColor;r;g;b`.
fn color(ui: &mut egui::Ui, r: &mut Record, label: &str, field: &str) -> bool {
    use crate::fpui::color_picker::{self as cp, ColorChoice, Footer};
    ui.label(label);
    let c = r.color(field, [0.0; 3]).map(|v| v.round() as u8);
    let choice = cp::color_box(
        ui,
        (ui.scope_id(), "psfx_color", field),
        vec2(28.0, 16.0),
        Some(Rgba::new(c[0], c[1], c[2], 255)),
        Footer::Plain,
    );
    ui.end_row();
    if let Some(ColorChoice::Color(n)) = choice {
        let n = cp::to_rgba(n);
        r.set(field, &psfx::format_color([n.r, n.g, n.b]));
        return true;
    }
    false
}

/// A contour: the named curves, or "Custom" for one from a file (kept unless another is picked).
fn contour(ui: &mut egui::Ui, r: &mut Record, label: &str, field: &str) -> bool {
    ui.label(label);
    let cur = r.get(field).unwrap_or_default();
    let pts = psfx::contour_points(&cur);
    let named = CONTOURS.iter().find(|(_, t)| psfx::contour_points(t) == pts).map(|(n, _)| *n);
    let mut out = None;
    theme::combo(("psfx_contour", field)).selected_text(named.unwrap_or("Custom")).show_ui(ui, |ui| {
        for (n, t) in CONTOURS {
            if ui.selectable_label(named == Some(*n), *n).clicked() {
                out = Some(*t);
            }
        }
    });
    ui.end_row();
    match out {
        Some(t) if t != cur => {
            r.set(field, t);
            true
        }
        _ => false,
    }
}

/// The gradient's first and last colours (a gradient with more stops becomes two-colour when one
/// is changed).
fn gradient(ui: &mut egui::Ui, r: &mut Record) -> bool {
    use crate::fpui::color_picker::{self as cp, ColorChoice, Footer};
    ui.label("Gradient");
    let text = r.str("gradient", "");
    let (colors, alphas) = psfx::gradient_stops(&text);
    let byte = |c: [f64; 3]| c.map(|v| v.round().clamp(0.0, 255.0) as u8);
    let first = colors.first().map_or([0; 3], |s| byte(s.1));
    let last = colors.last().map_or([255; 3], |s| byte(s.1));
    let mut new = None;
    ui.horizontal(|ui| {
        for (k, c) in [first, last].into_iter().enumerate() {
            if let Some(ColorChoice::Color(n)) = cp::color_box(
                ui,
                (ui.scope_id(), "psfx_gradient", k),
                vec2(28.0, 16.0),
                Some(Rgba::new(c[0], c[1], c[2], 255)),
                Footer::Plain,
            ) {
                let n = cp::to_rgba(n);
                let (mut a, mut b) = (first, last);
                if k == 0 {
                    a = [n.r, n.g, n.b];
                } else {
                    b = [n.r, n.g, n.b];
                }
                new = Some(psfx::two_color_gradient(a, b));
            }
        }
        if colors.len() > 2 || alphas.iter().any(|a| a.1 < 255.0) {
            ui.weak(format!("{} stops", colors.len().max(2)))
                .on_hover_text("Changing a color here makes it a two-color, opaque gradient");
        }
    });
    ui.end_row();
    match new {
        Some(t) => {
            r.set("gradient", &t);
            true
        }
        None => false,
    }
}
