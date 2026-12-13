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
    tm!("Drop Shadow"),
    tm!("Inner Shadow"),
    tm!("Outer Glow"),
    tm!("Inner Glow"),
    tm!("Bevel and Emboss"),
    tm!("Satin"),
    tm!("Color Overlay"),
    tm!("Gradient Overlay"),
    tm!("Pattern Overlay"),
    tm!("Stroke"),
];

const STYLES: &[(&str, &str)] = &[
    ("outerBevel", tm!("Outer Bevel")),
    ("innerBevel", tm!("Inner Bevel")),
    ("emboss", tm!("Emboss")),
    ("pillowEmboss", tm!("Pillow Emboss")),
    ("strokeEmboss", tm!("Stroke Emboss")),
];
const TECHNIQUES: &[(&str, &str)] = &[
    ("softMatte", tm!("Smooth")),
    ("preciseMatte", tm!("Chisel Hard")),
    ("slopeLimitMatte", tm!("Chisel Soft")),
];
const DIRECTIONS: &[(&str, &str)] = &[("stampUp", tm!("Up")), ("stampIn", tm!("Down"))];
const GLOW_TECHNIQUES: &[(&str, &str)] = &[("softMatte", tm!("Softer")), ("preciseMatte", tm!("Precise"))];
const SOURCES: &[(&str, &str)] = &[("centerGlow", tm!("Center")), ("edgeGlow", tm!("Edge"))];
const GRADIENT_STYLES: &[(&str, &str)] = &[
    ("linear", tm!("Linear")),
    ("radial", tm!("Radial")),
    ("angle", tm!("Angle")),
    ("reflected", tm!("Reflected")),
    ("diamond", tm!("Diamond")),
];
const POSITIONS: &[(&str, &str)] = &[
    ("outsetFrame", tm!("Outside")),
    ("insetFrame", tm!("Inside")),
    ("centeredFrame", tm!("Center")),
];

/// A sub-effect's record in an entry (its default, switched off, when the entry has none).
fn record(e: &EffectEntry, name: &str) -> Record {
    Record::parse(name, e.get(name).unwrap_or(psfx::default_record(name)))
}

/// How a sub-effect's fields are drawn: all of them with their labels (the popup), or one alone
/// (the Parameters panel). Settings are named `psfx/<sub-effect>/<field>` as parameters.
struct Page {
    /// The sub-effect (`dropShadow`...).
    record: String,
    /// Only this field, without its label (the Parameters panel).
    only: Option<String>,
    /// Settings marked as parameters (their labels are bold).
    marked: Vec<String>,
    /// Labels take Shift+clicks (a Live Effect's popup, not a filter's).
    markable: bool,
    /// The setting whose label was Shift+clicked, and its label.
    clicked: Option<(String, String)>,
}

impl Page {
    fn setting(&self, field: &str) -> String {
        format!("psfx/{}/{}", self.record, field)
    }

    /// Start the row of a field (`None`: one that can't be a parameter): its label in the popup
    /// (bold when it is a parameter; Shift+click to make it one or stop). False when the field
    /// isn't drawn (the Parameters panel draws one).
    fn row(&mut self, ui: &mut egui::Ui, label: &str, field: Option<&str>) -> bool {
        match (&self.only, field) {
            (Some(only), Some(f)) => only == f,
            (Some(_), None) => false,
            (None, _) => {
                let setting = field.map(|f| self.setting(f));
                let marked = setting.as_ref().is_some_and(|s| self.marked.contains(s));
                let glow = setting.as_ref().map_or(0.0, |s| crate::params_ui::glow(ui, s));
                let resp = crate::params_ui::label(ui, label, marked, self.markable && setting.is_some(), glow);
                if let Some(s) = setting
                    && self.markable
                    && crate::params_ui::shift_clicked(ui, &resp)
                {
                    self.clicked = Some((s, label.to_owned()));
                }
                true
            }
        }
    }

    fn end(&self, ui: &mut egui::Ui) {
        if self.only.is_none() {
            ui.end_row();
        }
    }
}

/// Open the popup on the page of setting `setting` (`psfx/<sub-effect>/<field>`), whatever
/// page it showed last (the Parameters panel's Edit Effect button).
pub fn show_page(ctx: &egui::Context, setting: &str) {
    let Some(name) = setting.strip_prefix("psfx/").and_then(|s| s.split('/').next()) else {
        return;
    };
    if let Some(i) = NAMES.iter().position(|n| *n == name) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("psfx_page"), i));
    }
}

/// The Parameters panel's widget for setting `setting` (`psfx/<sub-effect>/<field>`) of `e`;
/// true when it changed (the entry is updated).
pub fn param_widget(ui: &mut egui::Ui, e: &mut EffectEntry, setting: &str) -> bool {
    let Some((name, field)) = setting.strip_prefix("psfx/").and_then(|s| s.split_once('/')) else {
        return false;
    };
    let mut r = record(e, name);
    if field == "enabled" {
        let mut on = r.enabled();
        if ui.checkbox(&mut on, "").changed() {
            r.set("enabled", if on { "1" } else { "0" });
            return store(e, &r);
        }
        return false;
    }
    let mut p = Page {
        record: name.to_owned(),
        only: Some(field.to_owned()),
        marked: Vec::new(),
        markable: false,
        clicked: None,
    };
    if page(ui, &mut p, name, &mut r) {
        // Editing a sub-effect turns it on, as in the popup.
        r.set("enabled", "1");
        return store(e, &r);
    }
    false
}

/// The popup's contents; true when anything changed (the entry is updated). A Shift+click on
/// a setting's label (a sub-effect's name: its on/off box) puts (setting, label) in `clicked`.
/// Without `clicked` (a filter's popup), labels are plain.
pub fn editor(ui: &mut egui::Ui, e: &mut EffectEntry, clicked: Option<&mut Option<(String, String)>>) -> bool {
    let markable = clicked.is_some();
    let marked: Vec<String> = if markable { e.marks().into_iter().map(|(s, _)| s).collect() } else { Vec::new() };
    let mut was_clicked: Option<(String, String)> = None;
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
                let text = tl!(text);
                let mut r = record(e, name);
                ui.horizontal(|ui| {
                    let mut on = r.enabled();
                    if ui.checkbox(&mut on, "").on_hover_text(tl!("Turn this effect on or off")).changed() {
                        r.set("enabled", if on { "1" } else { "0" });
                        changed |= store(e, &r);
                        if on {
                            sel = i;
                        }
                    }
                    let setting = format!("psfx/{name}/enabled");
                    let bold = marked.contains(&setting);
                    let glow = crate::params_ui::glow(ui, &setting);
                    let label = if sel == i {
                        let l = theme::current_label(ui, text, egui::Sense::click());
                        crate::params_ui::heavier_over(ui, l.rect, text, theme::pal().highlight_text, glow);
                        if bold {
                            crate::params_ui::overstrike(ui, l.rect, text, theme::pal().highlight_text);
                        }
                        if markable {
                            l.on_hover_text(if bold { tl!(crate::params_ui::HINT_MARKED) } else { tl!(crate::params_ui::HINT) })
                        } else {
                            l
                        }
                    } else {
                        crate::params_ui::label(ui, text, bold, markable, glow)
                    };
                    if markable && crate::params_ui::shift_clicked(ui, &label) {
                        was_clicked = Some((setting, text.to_owned()));
                    } else if label.clicked() {
                        sel = i;
                    }
                });
            }
        });
        // A plain gap: a separator in a row grows to the window's full height.
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.set_min_width(330.0);
            let (name, text) = NAMES.into_iter().zip(LABELS).nth(sel).unwrap_or(("dropShadow", tm!("Drop Shadow")));
            let mut r = record(e, name);
            ui.strong(tl!(text));
            if !r.enabled() {
                ui.weak(tl!("Off: check the box to use it."));
            }
            ui.add_space(4.0);
            let mut ch = false;
            egui::Grid::new(("psfx_fields", name))
                .num_columns(2)
                .spacing(vec2(8.0, 4.0))
                .show(ui, |ui| {
                    let mut p = Page {
                        record: name.to_owned(),
                        only: None,
                        marked: marked.clone(),
                        markable,
                        clicked: None,
                    };
                    ch = page(ui, &mut p, name, &mut r);
                    if p.clicked.is_some() {
                        was_clicked = p.clicked;
                    }
                });
            if ch {
                // Editing a sub-effect turns it on.
                r.set("enabled", "1");
                changed |= store(e, &r);
            }
        });
    });
    ui.data_mut(|d| d.insert_temp(sel_id, sel));
    if let (Some(c), Some(w)) = (clicked, was_clicked) {
        *c = Some(w);
    }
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
fn page(ui: &mut egui::Ui, p: &mut Page, name: &str, r: &mut Record) -> bool {
    let mut c = false;
    match name {
        "dropShadow" | "innerShadow" => {
            c |= blend(ui, p, r, "mode");
            c |= color(ui, p, r, tl!("Color"), "color");
            c |= number(ui, p, r, tl!("Opacity"), "opacity", 0.0, 100.0, "%");
            c |= angle(ui, p, r);
            c |= number(ui, p, r, tl!("Distance"), "distance", 0.0, 1000.0, " px");
            let spread = if name == "dropShadow" { tl!("Spread") } else { tl!("Choke") };
            c |= number(ui, p, r, spread, "chokeMatte", 0.0, 100.0, "%");
            c |= number(ui, p, r, tl!("Size"), "blur", 0.0, 250.0, " px");
            c |= contour(ui, p, r, tl!("Contour"), "transferSpec");
            c |= flag(ui, p, r, tl!("Anti-aliased"), "antiAlias");
            c |= number(ui, p, r, tl!("Noise"), "noise", 0.0, 100.0, "%");
            if name == "dropShadow" {
                c |= flag(ui, p, r, tl!("Layer knocks out drop shadow"), "layerConceals");
            }
        }
        "outerGlow" | "innerGlow" => {
            c |= blend(ui, p, r, "mode");
            c |= glow(ui, p, r, tl!("Opacity"), 0, 0.0, 100.0, "%");
            c |= glow(ui, p, r, tl!("Noise"), 3, 0.0, 100.0, "%");
            c |= color(ui, p, r, tl!("Color"), "color");
            c |= choice(ui, p, r, tl!("Technique"), "glowTechnique", GLOW_TECHNIQUES);
            if name == "innerGlow" {
                c |= choice(ui, p, r, tl!("Source"), "innerGlowSource", SOURCES);
            }
            let spread = if name == "outerGlow" { tl!("Spread") } else { tl!("Choke") };
            c |= glow(ui, p, r, spread, 1, 0.0, 100.0, "%");
            c |= glow(ui, p, r, tl!("Size"), 2, 0.0, 250.0, " px");
            c |= contour(ui, p, r, tl!("Contour"), "transferSpec");
            c |= flag(ui, p, r, tl!("Anti-aliased"), "antiAlias");
            c |= glow(ui, p, r, tl!("Range"), 5, 1.0, 100.0, "%");
            c |= glow(ui, p, r, tl!("Jitter"), 4, 0.0, 100.0, "%");
        }
        "bevelEmboss" => {
            c |= choice(ui, p, r, tl!("Style"), "bevelStyle", STYLES);
            c |= choice(ui, p, r, tl!("Technique"), "bevelTechnique", TECHNIQUES);
            c |= number(ui, p, r, tl!("Depth"), "strengthRatio", 1.0, 1000.0, "%");
            c |= choice(ui, p, r, tl!("Direction"), "bevelDirection", DIRECTIONS);
            c |= number(ui, p, r, tl!("Size"), "blur", 0.0, 250.0, " px");
            c |= number(ui, p, r, tl!("Soften"), "softness", 0.0, 16.0, " px");
            c |= angle(ui, p, r);
            c |= number(ui, p, r, tl!("Altitude"), "localLightingAltitude", 0.0, 90.0, "°");
            c |= contour(ui, p, r, tl!("Gloss contour"), "transparencyShape");
            c |= flag(ui, p, r, tl!("Anti-aliased"), "antialiasGloss");
            c |= blend(ui, p, r, "highlightMode");
            c |= color(ui, p, r, tl!("Highlight color"), "highlightColor");
            c |= number(ui, p, r, tl!("Highlight opacity"), "highlightOpacity", 0.0, 100.0, "%");
            c |= blend_labelled(ui, p, r, tl!("Shadow mode"), "shadowMode");
            c |= color(ui, p, r, tl!("Shadow color"), "shadowColor");
            c |= number(ui, p, r, tl!("Shadow opacity"), "shadowOpacity", 0.0, 100.0, "%");
        }
        "satin" => {
            c |= blend(ui, p, r, "mode");
            c |= color(ui, p, r, tl!("Color"), "color");
            c |= number(ui, p, r, tl!("Opacity"), "opacity", 0.0, 100.0, "%");
            c |= number(ui, p, r, tl!("Angle"), "localLightingAngle", -180.0, 180.0, "°");
            c |= number(ui, p, r, tl!("Distance"), "distance", 1.0, 250.0, " px");
            c |= number(ui, p, r, tl!("Size"), "blur", 0.0, 250.0, " px");
            c |= contour(ui, p, r, tl!("Contour"), "mappingShape");
            c |= flag(ui, p, r, tl!("Anti-aliased"), "antiAlias");
            c |= flag(ui, p, r, tl!("Invert"), "invert");
        }
        "solidFill" => {
            c |= blend(ui, p, r, "mode");
            c |= color(ui, p, r, tl!("Color"), "color");
            c |= number(ui, p, r, tl!("Opacity"), "opacity", 0.0, 100.0, "%");
        }
        "gradientFill" => {
            c |= blend(ui, p, r, "mode");
            c |= number(ui, p, r, tl!("Opacity"), "opacity", 0.0, 100.0, "%");
            c |= gradient(ui, p, r);
            c |= flag(ui, p, r, tl!("Reverse"), "reverse");
            c |= choice(ui, p, r, tl!("Style"), "type", GRADIENT_STYLES);
            c |= flag(ui, p, r, tl!("Align with layer"), "align");
            c |= number(ui, p, r, tl!("Angle"), "angle", -180.0, 180.0, "°");
            c |= number(ui, p, r, tl!("Scale"), "scale", 10.0, 150.0, "%");
            c |= number(ui, p, r, tl!("Offset X"), "horizontal", -100.0, 100.0, "%");
            c |= number(ui, p, r, tl!("Offset Y"), "vertical", -100.0, 100.0, "%");
        }
        "patternFill" => {
            c |= blend(ui, p, r, "mode");
            c |= number(ui, p, r, tl!("Opacity"), "opacity", 0.0, 100.0, "%");
            if p.row(ui, tl!("Pattern"), None) {
                ui.label(r.str("patternName", "")).on_hover_text(
                    tl!("The pattern is drawn with a FireCraft stand-in: the original patterns can't be shipped"),
                );
                p.end(ui);
            }
            c |= number(ui, p, r, tl!("Scale"), "scale", 1.0, 1000.0, "%");
            c |= flag(ui, p, r, tl!("Link with layer"), "align");
            c |= number(ui, p, r, tl!("Offset X"), "horizontal", -1000.0, 1000.0, " px");
            c |= number(ui, p, r, tl!("Offset Y"), "vertical", -1000.0, 1000.0, " px");
        }
        "stroke" => {
            c |= number(ui, p, r, tl!("Size"), "size", 1.0, 250.0, " px");
            c |= choice(ui, p, r, tl!("Position"), "style", POSITIONS);
            c |= blend(ui, p, r, "mode");
            c |= number(ui, p, r, tl!("Opacity"), "opacity", 0.0, 100.0, "%");
            if r.str("paintType", "solidColor") == "solidColor" {
                c |= color(ui, p, r, tl!("Color"), "color");
            } else if p.row(ui, tl!("Fill"), None) {
                ui.weak(tl!("Gradient or pattern (kept; drawn as a color)"));
                p.end(ui);
            }
        }
        _ => {}
    }
    c
}

/// A number field with a slider, stored with six decimals like Fireworks CS6.
#[allow(clippy::too_many_arguments)]
fn number(ui: &mut egui::Ui, p: &mut Page, r: &mut Record, label: &str, field: &str, min: f64, max: f64, suffix: &str) -> bool {
    if !p.row(ui, label, Some(field)) {
        return false;
    }
    let mut v = r.num(field, min.max(0.0)).clamp(min, max);
    let changed = theme::slider(ui, egui::Slider::new(&mut v, min..=max).max_decimals(0).suffix(suffix)).changed();
    p.end(ui);
    if changed {
        r.set(field, &format!("{:.6}", v.round()));
    }
    changed
}

/// The light angle and the "Use global light" box (CS6's global light is 120 degrees).
fn angle(ui: &mut egui::Ui, p: &mut Page, r: &mut Record) -> bool {
    let mut c = number(ui, p, r, tl!("Angle"), "localLightingAngle", -180.0, 180.0, "°");
    if c {
        r.set("useGlobalAngle", "0");
    }
    c |= flag(ui, p, r, tl!("Use global light (120°)"), "useGlobalAngle");
    c
}

/// One of a glow's `:`-separated numbers (opacity, choke, size, noise, jitter, range).
#[allow(clippy::too_many_arguments)]
fn glow(ui: &mut egui::Ui, p: &mut Page, r: &mut Record, label: &str, i: usize, min: f64, max: f64, suffix: &str) -> bool {
    if !p.row(ui, label, Some(&format!("glow:{i}"))) {
        return false;
    }
    let mut g = r.glow();
    let Some(slot) = g.get_mut(i) else {
        p.end(ui);
        return false;
    };
    let mut v = slot.clamp(min, max);
    let changed = theme::slider(ui, egui::Slider::new(&mut v, min..=max).max_decimals(0).suffix(suffix)).changed();
    p.end(ui);
    if changed {
        *slot = v.round();
        r.set_glow(g);
    }
    changed
}

fn flag(ui: &mut egui::Ui, p: &mut Page, r: &mut Record, label: &str, field: &str) -> bool {
    if !p.row(ui, label, Some(field)) {
        return false;
    }
    let mut v = r.flag(field);
    let changed = ui.checkbox(&mut v, "").changed();
    p.end(ui);
    if changed {
        r.set(field, if v { "1" } else { "0" });
    }
    changed
}

fn choice(ui: &mut egui::Ui, p: &mut Page, r: &mut Record, label: &str, field: &str, options: &[(&str, &str)]) -> bool {
    if !p.row(ui, label, Some(field)) {
        return false;
    }
    let cur = r.get(field).unwrap_or_default();
    let shown = options.iter().find(|(v, _)| *v == cur).map_or(cur.as_str(), |(_, l)| crate::i18n::tr_any(l)).to_owned();
    let mut out = None;
    theme::combo(("psfx_choice", field)).selected_text(shown).show_ui(ui, |ui| {
        for (v, l) in options {
            if ui.selectable_label(cur == *v, crate::i18n::tr_any(l)).clicked() {
                out = Some(*v);
            }
        }
    });
    p.end(ui);
    match out {
        Some(v) if v != cur => {
            r.set(field, v);
            true
        }
        _ => false,
    }
}

fn blend(ui: &mut egui::Ui, p: &mut Page, r: &mut Record, field: &str) -> bool {
    let label = if field == "highlightMode" { tl!("Highlight mode") } else { tl!("Blend mode") };
    blend_labelled(ui, p, r, label, field)
}

fn blend_labelled(ui: &mut egui::Ui, p: &mut Page, r: &mut Record, label: &str, field: &str) -> bool {
    choice(ui, p, r, label, field, BLEND_MODES)
}

/// A colour box (Fireworks CS's colour pop-up), stored as `RGBColor;r;g;b`.
fn color(ui: &mut egui::Ui, p: &mut Page, r: &mut Record, label: &str, field: &str) -> bool {
    use crate::fpui::color_picker::{self as cp, ColorChoice, Footer};
    if !p.row(ui, label, Some(field)) {
        return false;
    }
    let c = r.color(field, [0.0; 3]).map(|v| v.round() as u8);
    let choice = cp::color_box(
        ui,
        (ui.scope_id(), "psfx_color", field),
        vec2(28.0, 16.0),
        Some(Rgba::new(c[0], c[1], c[2], 255)),
        Footer::Plain,
    );
    p.end(ui);
    if let Some(ColorChoice::Color(n)) = choice {
        let n = cp::to_rgba(n);
        r.set(field, &psfx::format_color([n.r, n.g, n.b]));
        return true;
    }
    false
}

/// A contour: the named curves, or "Custom" for one from a file (kept unless another is picked).
fn contour(ui: &mut egui::Ui, p: &mut Page, r: &mut Record, label: &str, field: &str) -> bool {
    if !p.row(ui, label, Some(field)) {
        return false;
    }
    let cur = r.get(field).unwrap_or_default();
    let pts = psfx::contour_points(&cur);
    let named = CONTOURS.iter().find(|(_, t)| psfx::contour_points(t) == pts).map(|(n, _)| *n);
    let mut out = None;
    theme::combo(("psfx_contour", field)).selected_text(named.map_or(tl!("Custom"), crate::i18n::tr_any)).show_ui(ui, |ui| {
        for (n, t) in CONTOURS {
            if ui.selectable_label(named == Some(*n), crate::i18n::tr_any(n)).clicked() {
                out = Some(*t);
            }
        }
    });
    p.end(ui);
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
fn gradient(ui: &mut egui::Ui, p: &mut Page, r: &mut Record) -> bool {
    use crate::fpui::color_picker::{self as cp, ColorChoice, Footer};
    if !p.row(ui, tl!("Gradient"), None) {
        return false;
    }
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
            ui.weak(crate::i18n::trn(colors.len().max(2) as u64, "{n} stop", "{n} stops"))
                .on_hover_text(tl!("Changing a color here makes it a two-color, opaque gradient"));
        }
    });
    p.end(ui);
    match new {
        Some(t) => {
            r.set("gradient", &t);
            true
        }
        None => false,
    }
}
