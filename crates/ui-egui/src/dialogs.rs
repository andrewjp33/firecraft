//! Modal-style dialogs: New Document, Canvas Size, colour pickers, Preferences, About.

use firecraft_engine::{MarqueeResize, PixelSelection};
use firecraft_text::font::borrow::Cjk;
use egui::{Color32, DragValue};
use firecraft_engine::DocState;
use firecraft_raster::Rgba;

use crate::font_picker::Pick;
use crate::{FireCraftApp, FolderKind, Platform};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CanvasChoice {
    White,
    Transparent,
    Custom,
}

#[derive(Clone, Debug)]
pub struct Dialogs {
    /// Edit Stroke (Stroke Options...).
    pub edit_stroke: Option<crate::stroke_dialog::EditStroke>,
    /// A message box: title and text.
    pub message: Option<(String, String)>,
    /// Fonts a document needs that aren't here: (missing, replacement chosen).
    pub missing_fonts: Option<Vec<(String, String)>>,
    /// How to choose the folder with the computer's fonts (browsers that can't hand them over).
    pub fonts_folder: bool,
    /// Languages of the document whose characters no font here has (set by `installed_fonts_progress`).
    pub needed_fonts: Vec<Cjk>,
    /// Those Not Now was chosen for, for this visit.
    pub refused_fonts: Vec<Cjk>,
    pub new_doc: bool,
    /// What the New Document dialog opened with (width, height, resolution, per cm), while the
    /// browser may still be reading the clipboard's picture: its size goes in if nothing was changed.
    pub new_doc_opened: Option<(u32, u32, f64, bool)>,
    pub new_w: u32,
    pub new_h: u32,
    pub new_res: f64,
    /// The resolution is in pixels/cm (else pixels/inch).
    pub new_res_cm: bool,
    pub new_canvas: CanvasChoice,
    pub new_custom: [u8; 3],
    /// Modify > Canvas > Canvas Size and Image Size.
    pub canvas_size: Option<crate::size_dialogs::CanvasSize>,
    pub image_size: Option<crate::size_dialogs::ImageSize>,
    /// Current Page Only was turned off in Canvas Size and in Image Size (until FireCraft is
    /// closed).
    pub canvas_size_all: bool,
    pub image_size_all: bool,
    pub canvas_color: bool,
    pub prefs: bool,
    /// Preferences > UI Scale while it's being set (applied on release, Enter or leaving the
    /// box, not while dragging or typing).
    pub ui_scale_edit: Option<f64>,
    pub about: bool,
    pub feather: Option<u32>,
    /// Modify > Convert Path to Marquee: the Edge being chosen.
    pub path_marquee: Option<firecraft_raster::Edge>,
    /// Select > Expand Marquee, Contract Marquee, Border Marquee, or Smooth Marquee: the amount
    /// being chosen, previewed on the canvas.
    pub marquee_by: Option<MarqueeBy>,
    /// Select > Convert Marquee to Path: the fit being chosen, previewed on the canvas.
    pub marquee_path: Option<Box<MarqueePath>>,
    /// Commands > Creative > Fade Image, previewed on the canvas.
    pub fade: Option<Box<crate::fade_dialog::FadeDialog>>,
    /// Modify > Transform > Numeric Transform.
    pub numeric: Option<Numeric>,
    /// The mode Numeric Transform last closed with OK in (it opens in it again, as in Fireworks
    /// MX).
    pub numeric_mode: NumericMode,
    /// Modify > Symbol > Convert to Symbol, or the Library's Properties.
    pub symbol_properties: Option<SymbolProperties>,
    /// Modify > Animation > Animate Selection (or Settings, for an animation symbol).
    pub animate: Option<AnimateDialog>,
    /// "Automatically add new frames?": the frames an animation lacks.
    pub add_frames: Option<AddFrames>,
    /// Delete Mask: the masked object whose mask goes (Apply, Discard or Break Apart).
    pub delete_mask: Option<firecraft_engine::ElementRef>,
    /// File > Revert's question, for this document (id) and file name.
    pub revert: Option<(u64, String)>,
    /// Paste as Mask onto an object with a mask: what to paste, while asking Replace or Add.
    pub paste_mask: Option<firecraft_engine::Clipboard>,
    /// Share This Layer's question (the Layers panel's options menu).
    pub share_layer: Option<ShareLayer>,
    pub duplicate_layer: Option<DuplicateLayer>,
    pub share_to_pages: Option<ShareToPages>,
    /// The Web Layer or a Painting layer can't be renamed, unshared, duplicated or deleted
    /// (Fireworks MX's notice).
    pub layer_notice: Option<LayerNotice>,
}

/// Which layer the notice is about, and its Don't show again box.
#[derive(Clone, Copy, Debug)]
pub struct LayerNotice {
    painting: bool,
    dont_show: bool,
}

/// The Animate dialog (Fireworks MX's, values as it shows them).
#[derive(Clone, Copy, Debug)]
pub struct AnimateDialog {
    pub settings: firecraft_engine::AnimateSettings,
    /// Settings for this existing animation (else Animate Selection).
    pub existing: Option<firecraft_doc::Animation>,
}

/// Fireworks MX's prompt when an animation runs past the document's last frame.
#[derive(Clone, Copy, Debug)]
pub struct AddFrames {
    pub missing: usize,
    pub dont_ask: bool,
}

impl AnimateDialog {
    /// The dialog for the active document's selection: Settings for an animation symbol,
    /// Animate Selection otherwise (with Fireworks MX's defaults).
    pub fn for_doc(d: &firecraft_engine::DocState) -> Option<Self> {
        match d.selected_animation() {
            Some((_, a)) => Some(AnimateDialog {
                settings: firecraft_engine::AnimateSettings::of(&a),
                existing: Some(a),
            }),
            None if d.can_animate_selection() => Some(AnimateDialog {
                settings: firecraft_engine::AnimateSettings::default(),
                existing: None,
            }),
            None => None,
        }
    }
}

impl Dialogs {
    /// Whether one of these dialogs is open (Escape is theirs then).
    pub fn any_open(&self) -> bool {
        self.edit_stroke.is_some()
            || self.message.is_some()
            || self.missing_fonts.is_some()
            || self.new_doc
            || self.canvas_size.is_some()
            || self.image_size.is_some()
            || self.canvas_color
            || self.prefs
            || self.about
            || self.feather.is_some()
            || self.path_marquee.is_some()
            || self.marquee_path.is_some()
            || self.marquee_by.is_some()
            || self.fade.is_some()
            || self.numeric.is_some()
            || self.symbol_properties.is_some()
            || self.animate.is_some()
            || self.add_frames.is_some()
            || self.delete_mask.is_some()
            || self.revert.is_some()
            || self.paste_mask.is_some()
            || self.share_layer.is_some()
            || self.duplicate_layer.is_some()
            || self.share_to_pages.is_some()
            || self.layer_notice.is_some()
    }
}

/// Share This Layer, waiting for its answer: layer `layer` of document `doc`, named `name`;
/// `unshare` when the layer is shared now (the toggle turns it off).
#[derive(Clone, Debug, PartialEq)]
pub struct ShareLayer {
    pub doc: u64,
    pub layer: usize,
    pub name: String,
    pub unshare: bool,
}

/// Share Layer To Pages, for layer `layer` of document `doc`: the pages that are to have it.
#[derive(Clone, Debug, PartialEq)]
pub struct ShareToPages {
    pub doc: u64,
    pub layer: usize,
    pub on: Vec<bool>,
    /// No page was chosen: ask whether to keep a copy on the page shown.
    pub keep_copy: bool,
}

/// Duplicate Layer, for the current layer or sublayer of document `doc`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DuplicateLayer {
    pub doc: u64,
    pub copies: usize,
    pub place: firecraft_engine::CopyPlace,
}

impl Default for DuplicateLayer {
    /// As Fireworks MX's dialog opens.
    fn default() -> Self {
        Self { doc: 0, copies: 1, place: firecraft_engine::CopyPlace::After }
    }
}

/// Numeric Transform: scale by percentages, resize to pixel sizes, or rotate by degrees,
/// about the selection's centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Numeric {
    pub mode: NumericMode,
    /// Percent (Scale) or pixels (Resize).
    pub w: f64,
    pub h: f64,
    pub degrees: f64,
    pub constrain: bool,
    /// Scale Textures, for this transform (it opens with the preference's choice).
    pub textures: bool,
    /// The selection's size when the dialog opened.
    pub size: (f64, f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumericMode {
    Scale,
    Resize,
    Rotate,
}

impl Dialogs {
    /// Open Numeric Transform for the selection (nothing selected: nothing to do).
    /// `textures`: the Scale textures preference.
    pub fn open_numeric(&mut self, d: Option<&firecraft_engine::DocState>, textures: bool) {
        if let Some((_, _, w, h)) = d.and_then(|d| d.selection_bounds()) {
            let mode = self.numeric_mode;
            let (w0, h0) = if mode == NumericMode::Resize {
                (w.round(), h.round())
            } else {
                (100.0, 100.0)
            };
            self.numeric = Some(Numeric {
                mode,
                w: w0,
                h: h0,
                degrees: 0.0,
                constrain: true,
                textures,
                size: (w, h),
            });
        }
    }
}

/// What the Symbol Properties dialog holds.
#[derive(Clone, Debug)]
pub struct SymbolProperties {
    /// The symbol it is about, with its document's id; `None`: the selection is made one.
    of: Option<(u64, u32)>,
    name: String,
    kind: firecraft_doc::SymbolKind,
    /// 9-slice scaling guides.
    nine: bool,
}

impl SymbolProperties {
    /// For Convert to Symbol.
    pub fn convert() -> Self {
        Self { of: None, name: tl!("Symbol").into(), kind: firecraft_doc::SymbolKind::Graphic, nine: false }
    }

    /// For symbol `id` of `d`.
    pub fn of(d: &firecraft_engine::DocState, id: u32) -> Option<Self> {
        let s = d.doc.symbols.iter().find(|s| s.id == id)?;
        Some(Self { of: Some((d.id, id)), name: s.name.clone(), kind: s.kind, nine: s.nine.is_some() })
    }
}

/// Fireworks MX's Symbol Properties dialog: Modify > Symbol > Convert to Symbol, and Properties in the
/// Library.
fn symbol_properties(app: &mut FireCraftApp, ctx: &egui::Context) {
    use firecraft_doc::SymbolKind;
    let Some(mut dl) = app.dialogs.symbol_properties.clone() else { return };
    let SymbolProperties { of, name, kind, nine } = &mut dl;
    let (mut ok, mut cancel) = (false, false);
    dialog(tl!("Symbol Properties")).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(tl!("Name:"));
            let r = ui.add(egui::TextEdit::singleline(name).desired_width(180.0));
            if !r.has_focus() && !r.lost_focus() && ui.memory(|m| m.focused().is_none()) {
                r.request_focus();
            }
            ok |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        });
        ui.horizontal(|ui| {
            ui.label(tl!("Type:"));
            for k in [SymbolKind::Graphic, SymbolKind::Animation, SymbolKind::Button, SymbolKind::Bitmap] {
                let r = ui.radio_value(kind, k, crate::i18n::tr_any(k.label()));
                if k == SymbolKind::Bitmap {
                    r.on_hover_text(crate::library::bitmap_symbol_hint());
                }
            }
        });
        ui.checkbox(nine, tl!("Enable 9-slice scaling guides")).on_hover_text(
            tl!("Scaled instances keep their corners' size (Fireworks CS). Fireworks MX opens the file and scales the symbol plainly."),
        );
        ui.separator();
        ui.horizontal(|ui| {
            ok |= ui.button(tl!("OK")).clicked();
            cancel = ui.button(tl!("Cancel")).clicked();
        });
    });
    cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if ok {
        if let Some((doc, id)) = *of {
            if let Some(d) = app.session.docs.iter_mut().find(|d| d.id == doc) {
                d.set_symbol_properties(id, name, *kind, *nine);
            }
        } else if let Some(d) = app.session.active_doc_mut() {
            d.convert_to_symbol_with(name, *kind, *nine);
        }
    }
    app.dialogs.symbol_properties = (!ok && !cancel).then_some(dl);
}

/// Fireworks MX's Animate dialog: Frames, Move, Direction, Scale to, Opacity from/to, Rotate
/// with CW/CCW, and (for an existing animation) Edit, which opens the symbol.
fn animate(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(mut dl) = app.dialogs.animate else { return };
    let (mut ok, mut cancel, mut edit) = (false, false, false);
    let s = &mut dl.settings;
    dialog(tl!("Animate")).show(ctx, |ui| {
        let row = |ui: &mut egui::Ui, label: &str, v: &mut f64, max: f64, suffix: &str| {
            ui.label(label);
            ui.add(egui::DragValue::new(v).range(0.0..=max).speed(1.0).max_decimals(1).suffix(suffix));
        };
        egui::Grid::new("animate_frames").num_columns(2).show(ui, |ui| {
            ui.label(tl!("Frames:"));
            ui.add(egui::DragValue::new(&mut s.frames).range(1..=10_000).speed(0.2));
            ui.end_row();
        });
        ui.separator();
        egui::Grid::new("animate_values").num_columns(2).show(ui, |ui| {
            row(ui, tl!("Move:"), &mut s.movement, 10_000.0, "");
            ui.end_row();
            row(ui, tl!("Direction:"), &mut s.direction, 360.0, "°");
            ui.end_row();
            row(ui, tl!("Scale to:"), &mut s.scale, 10_000.0, "%");
            ui.end_row();
            ui.label(tl!("Opacity:"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut s.start_opacity).range(0.0..=100.0).suffix("%"));
                ui.label("to");
                ui.add(egui::DragValue::new(&mut s.end_opacity).range(0.0..=100.0).suffix("%"));
            });
            ui.end_row();
            ui.label(tl!("Rotate:"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut s.rotation).range(0.0..=36_000.0).suffix("°"));
                ui.radio_value(&mut s.ccw, false, tl!("CW"));
                ui.radio_value(&mut s.ccw, true, tl!("CCW"));
            });
            ui.end_row();
        });
        ui.separator();
        ui.horizontal(|ui| {
            if dl.existing.is_some() {
                edit = ui
                    .button(tl!("Edit..."))
                    .on_hover_text(tl!("Open the symbol in the Symbol Editor"))
                    .clicked();
            }
            cancel = ui.button(tl!("Cancel")).clicked();
            ok = ui.button(tl!("OK")).clicked();
        });
    });
    cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
    ok |= !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::Enter));
    app.dialogs.animate = Some(dl);
    if !(ok || cancel || edit) {
        return;
    }
    app.dialogs.animate = None;
    let index = app.session.active;
    let Some(d) = app.session.active_doc_mut() else { return };
    if edit {
        if let Some(id) = d.selected_animation().and_then(|(r, _)| d.instance_symbol(r)) {
            app.session.edit_symbol(index, id);
        }
        return;
    }
    if cancel {
        return;
    }
    let missing = match dl.existing {
        Some(was) => d.set_animation(dl.settings.apply(Some(&was))),
        None => d.animate_selection(&dl.settings).unwrap_or(0),
    };
    offer_frames(app, missing);
}

/// After an animation's frames were set: add the frames the document lacks, as the "Don't show
/// again" answer says, or ask (Fireworks MX's prompt).
pub(crate) fn offer_frames(app: &mut FireCraftApp, missing: usize) {
    if missing == 0 {
        return;
    }
    match app.prefs.add_frames {
        Some(true) => {
            if let Some(d) = app.session.active_doc_mut() {
                d.add_frames(missing);
            }
        }
        Some(false) => {}
        None => {
            app.dialogs.add_frames = Some(AddFrames {
                missing,
                dont_ask: false,
            })
        }
    }
}

/// "The animation of this symbol extends beyond the last frame of the document. Automatically
/// add new frames?" (Fireworks MX's wording), with Don't show again.
fn add_frames(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(mut p) = app.dialogs.add_frames else { return };
    let (mut ok, mut cancel) = (false, false);
    dialog("FireCraft").show(ctx, |ui| {
        ui.label(
            tl!("The animation of this symbol extends beyond the last frame of the document.\nAutomatically add new frames?"),
        );
        ui.separator();
        ui.horizontal(|ui| {
            ui.checkbox(&mut p.dont_ask, tl!("Don't show again"));
            ui.add_space(24.0);
            ok = ui.button(tl!("OK")).clicked();
            cancel = ui.button(tl!("Cancel")).clicked();
        });
    });
    ok |= ctx.input(|i| i.key_pressed(egui::Key::Enter));
    cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
    app.dialogs.add_frames = Some(p);
    if !(ok || cancel) {
        return;
    }
    app.dialogs.add_frames = None;
    if p.dont_ask {
        app.prefs.add_frames = Some(ok);
    }
    if ok && let Some(d) = app.session.active_doc_mut() {
        d.add_frames(p.missing);
    }
}

/// Numeric Transform's Scale Attributes (all three modes, as in Fireworks MX; kept between
/// sessions).
fn scale_attributes_box(ui: &mut egui::Ui, prefs: &mut crate::Prefs, textures: &mut bool) {
    ui.checkbox(&mut prefs.scale_attributes, tl!("Scale Attributes"))
        .on_hover_text(tl!("Strokes, fills, and effects scale with the objects. Off: they stay as they were."));
    ui.checkbox(textures, tl!("Scale Textures"))
        .on_hover_text(tl!("Textures scale and turn with the objects, for this transform only. Preferences > Scale textures sets what this starts with."));
}

/// Modify > Transform > Numeric Transform.
fn numeric_transform(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(mut n) = app.dialogs.numeric else { return };
    let (mut ok, mut cancel) = (false, false);
    dialog(tl!("Numeric Transform")).show(ctx, |ui| {
        crate::theme::combo("numeric_mode")
            .selected_text(match n.mode {
                NumericMode::Scale => tl!("Scale"),
                NumericMode::Resize => tl!("Resize"),
                NumericMode::Rotate => tl!("Rotate"),
            })
            .show_ui(ui, |ui| {
                let before = n.mode;
                ui.selectable_value(&mut n.mode, NumericMode::Scale, tl!("Scale"));
                ui.selectable_value(&mut n.mode, NumericMode::Resize, tl!("Resize"));
                ui.selectable_value(&mut n.mode, NumericMode::Rotate, tl!("Rotate"));
                if n.mode != before {
                    (n.w, n.h) = match n.mode {
                        NumericMode::Resize => (n.size.0.round(), n.size.1.round()),
                        _ => (100.0, 100.0),
                    };
                }
            });
        if n.mode == NumericMode::Rotate {
            ui.horizontal(|ui| {
                ui.label(tl!("Angle:"));
                ui.add(
                    DragValue::new(&mut n.degrees)
                        .range(-360.0..=360.0)
                        .speed(0.5)
                        .suffix("°"),
                );
            });
            scale_attributes_box(ui, &mut app.prefs, &mut n.textures);
        } else {
            let unit = if n.mode == NumericMode::Scale { "%" } else { " px" };
            let (w0, h0) = (n.w, n.h);
            egui::Grid::new("numeric_size").show(ui, |ui| {
                ui.label(tl!("Width:"));
                ui.add(DragValue::new(&mut n.w).range(0.1..=100_000.0).suffix(unit));
                ui.end_row();
                ui.label(tl!("Height:"));
                ui.add(DragValue::new(&mut n.h).range(0.1..=100_000.0).suffix(unit));
                ui.end_row();
            });
            scale_attributes_box(ui, &mut app.prefs, &mut n.textures);
            ui.checkbox(&mut n.constrain, tl!("Constrain Proportions"));
            // Constrained: the other side follows the one just changed.
            if n.constrain {
                let ratio = if n.mode == NumericMode::Scale {
                    1.0
                } else {
                    n.size.1 / n.size.0.max(1e-9)
                };
                if n.w != w0 {
                    n.h = (n.w * ratio * 100.0).round() / 100.0;
                } else if n.h != h0 {
                    n.w = (n.h / ratio.max(1e-9) * 100.0).round() / 100.0;
                }
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            ok = ui.button(tl!("OK")).clicked();
            cancel = ui.button(tl!("Cancel")).clicked();
        });
    });
    ok |= ctx.input(|i| i.key_pressed(egui::Key::Enter));
    cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
    app.dialogs.numeric = Some(n);
    if ok {
        app.dialogs.numeric = None;
        app.dialogs.numeric_mode = n.mode;
        let attrs = app.prefs.scale_attributes;
        if let Some(d) = app.session.active_doc_mut() {
            match n.mode {
                NumericMode::Scale => d.numeric_transform(n.w / 100.0, n.h / 100.0, 0.0, attrs, n.textures),
                NumericMode::Resize => {
                    d.numeric_transform(n.w / n.size.0.max(1e-9), n.h / n.size.1.max(1e-9), 0.0, attrs, n.textures)
                }
                NumericMode::Rotate => d.numeric_transform(1.0, 1.0, n.degrees, attrs, n.textures),
            }
        }
    } else if cancel {
        app.dialogs.numeric = None;
    }
}

impl Default for Dialogs {
    fn default() -> Self {
        Self {
            edit_stroke: None,
            message: None,
            missing_fonts: None,
            fonts_folder: false,
            needed_fonts: Vec::new(),
            refused_fonts: Vec::new(),
            new_doc: false,
            new_doc_opened: None,
            new_w: 660,
            new_h: 440,
            new_res: 72.0,
            new_res_cm: false,
            new_canvas: CanvasChoice::White,
            new_custom: [255, 255, 255],
            canvas_size: None,
            image_size: None,
            canvas_size_all: false,
            image_size_all: false,
            canvas_color: false,
            prefs: false,
            ui_scale_edit: None,
            about: false,
            feather: None,
            path_marquee: None,
            marquee_path: None,
            marquee_by: None,
            fade: None,
            numeric: None,
            numeric_mode: NumericMode::Scale,
            symbol_properties: None,
            animate: None,
            add_frames: None,
            delete_mask: None,
            revert: None,
            paste_mask: None,
            share_layer: None,
            duplicate_layer: None,
            share_to_pages: None,
            layer_notice: None,
        }
    }
}

impl Dialogs {
    /// File > New's fields from remembered settings.
    pub fn set_new_doc(&mut self, (w, h, res, canvas): (u32, u32, f64, Option<Rgba>)) {
        self.new_w = w;
        self.new_h = h;
        self.new_res = res;
        self.new_canvas = match canvas {
            None => CanvasChoice::Transparent,
            Some(c) if c == Rgba::WHITE => CanvasChoice::White,
            Some(c) => {
                self.new_custom = [c.r, c.g, c.b];
                CanvasChoice::Custom
            }
        };
    }

    pub fn open_canvas_size(&mut self, d: Option<&DocState>) {
        self.canvas_size = d.map(crate::size_dialogs::CanvasSize::new);
    }

    pub fn open_image_size(&mut self, d: Option<&DocState>) {
        self.image_size = d.map(crate::size_dialogs::ImageSize::new);
    }
}

/// Delete Mask: Fireworks CS asks "Apply mask before removing?" (Apply, Discard, Cancel);
/// FireCraft adds Break Apart, which keeps the mask and the content as separate objects.
/// File > Revert's question (Fireworks MX's words; OK and Cancel).
fn revert(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some((id, name)) = app.dialogs.revert.clone() else { return };
    let mut ok = ctx.input(|i| i.key_pressed(egui::Key::Enter));
    let mut cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    dialog(tl!("Revert")).show(ctx, |ui| {
        ui.label(crate::i18n::trf("Revert to the last saved version of \"{name}\"?", &[("name", &name)]));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ok |= ui.button(tl!("OK")).clicked();
            cancel |= ui.button(tl!("Cancel")).clicked();
        });
    });
    if ok {
        app.dialogs.revert = None;
        app.revert(id);
    } else if cancel {
        app.dialogs.revert = None;
    }
}

/// Share This Layer's questions, in Fireworks MX's words: sharing deletes the other frames'
/// objects (OK, Cancel); unsharing copies the objects to the current frame or to all of them
/// (Current, All; Fireworks MX has no Cancel there, FireCraft's Escape cancels).
fn share_layer(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(q) = app.dialogs.share_layer.clone() else { return };
    let mut answer = None;
    let mut cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    dialog(tl!("Share This Layer")).show(ctx, |ui| {
        if q.unshare {
            ui.label(crate::i18n::trf(
                "Copy shared data from \"{layer}\" to the current frame or to all frames?",
                &[("layer", &q.name)],
            ));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button(tl!("Current")).clicked() {
                    answer = Some(false);
                }
                if ui.button(tl!("All")).clicked() {
                    answer = Some(true);
                }
            });
        } else {
            ui.label(crate::i18n::trf(
                "Sharing layer \"{layer}\" will delete any objects on that layer in frames other than the current frame. OK to proceed?",
                &[("layer", &q.name)],
            ));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button(tl!("OK")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    answer = Some(true);
                }
                cancel |= ui.button(tl!("Cancel")).clicked();
            });
        }
    });
    if let Some(all) = answer {
        app.dialogs.share_layer = None;
        if let Some(d) = app.session.docs.iter_mut().find(|d| d.id == q.doc) {
            if q.unshare {
                d.unshare_layer(q.layer, all);
            } else {
                d.share_layer(q.layer);
            }
        }
    } else if cancel {
        app.dialogs.share_layer = None;
    }
}

/// Share Layer To Pages: a checkbox for each page (Fireworks CS6 has two lists). With none chosen it
/// asks, as Fireworks CS6, whether the page shown keeps a copy.
fn share_to_pages(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(mut p) = app.dialogs.share_to_pages.take() else { return };
    let Some(d) = app.session.docs.iter_mut().find(|d| d.id == p.doc) else { return };
    let pages = d.page_list();
    let (mut ok, mut cancel) = (false, false);
    let title = if p.keep_copy { "FireCraft" } else { tl!("Share Layer To Pages") };
    dialog(title).show(ctx, |ui| {
        if p.keep_copy {
            ui.label(tl!("No page would have this layer. Keep a copy of it on the current page, not shared?"));
        } else {
            ui.label(tl!("Pages that have this layer:"));
            egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                for ((name, master), on) in pages.iter().zip(&mut p.on) {
                    // (The master page's objects show on every page anyway.)
                    ui.add_enabled(!master, egui::Checkbox::new(on, name));
                }
            });
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ok = ui.button(tl!("OK")).clicked();
            cancel = ui.button(tl!("Cancel")).clicked();
        });
    });
    ok |= ctx.input(|i| i.key_pressed(egui::Key::Enter));
    cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if ok && !p.keep_copy && !p.on.contains(&true) {
        p.keep_copy = true;
    } else if ok {
        // Pages made later still get it if they did, as in Fireworks CS6.
        let new_too = d.layer_on_new_pages(p.layer) && !p.keep_copy;
        return d.share_layer_to_pages(p.layer, p.on, new_too);
    } else if cancel && p.keep_copy {
        p.keep_copy = false;
    } else if cancel {
        return;
    }
    app.dialogs.share_to_pages = Some(p);
}

/// Duplicate Layer: how many copies and where, with Fireworks MX's choices.
fn duplicate_layer(app: &mut FireCraftApp, ctx: &egui::Context) {
    use firecraft_engine::CopyPlace;
    let Some(mut p) = app.dialogs.duplicate_layer else { return };
    let (mut ok, mut cancel) = (false, false);
    dialog(tl!("Duplicate Layer")).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(tl!("Number:"));
            ui.add(egui::DragValue::new(&mut p.copies).range(1..=99));
        });
        ui.add_space(4.0);
        ui.label(tl!("Insert new layer:"));
        for (place, name) in [
            (CopyPlace::Top, tl!("At the top")),
            (CopyPlace::Before, tl!("Before current layer")),
            (CopyPlace::After, tl!("After current layer")),
            (CopyPlace::Bottom, tl!("At the bottom")),
        ] {
            ui.radio_value(&mut p.place, place, name);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ok = ui.button(tl!("OK")).clicked();
            cancel = ui.button(tl!("Cancel")).clicked();
        });
    });
    ok |= ctx.input(|i| i.key_pressed(egui::Key::Enter));
    cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
    app.dialogs.duplicate_layer = (!ok && !cancel).then_some(p);
    if ok && let Some(d) = app.session.docs.iter_mut().find(|d| d.id == p.doc) {
        d.duplicate_layer(p.copies, p.place);
    }
}

/// Renaming, unsharing, duplicating or deleting the Web Layer (or the Painting layer of a Bitmap
/// symbol, `painting`): Fireworks MX's notice, unless its Don't show again was ticked (then nothing
/// happens, as in Fireworks MX).
pub(crate) fn offer_layer_notice(app: &mut FireCraftApp, painting: bool) {
    if if painting { app.prefs.painting_layer_notice } else { app.prefs.web_layer_notice } {
        app.dialogs.layer_notice = Some(LayerNotice { painting, dont_show: false });
    }
}

/// "The Web Layer contains hotspot and slice objects. It cannot be renamed, unshared, duplicated
/// or deleted." (Fireworks MX's words), with Don't show again and OK. The Painting layer's is alike.
fn layer_notice(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(LayerNotice { painting, mut dont_show }) = app.dialogs.layer_notice else { return };
    let mut ok = ctx.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape));
    dialog("FireCraft").show(ctx, |ui| {
        ui.label(if painting {
            tl!("The Painting layer contains what was painted and erased on the canvas. It cannot be renamed, unshared, or duplicated. It can only be deleted if the symbol is not a Bitmap symbol.")
        } else {
            tl!("The Web Layer contains hotspot and slice objects. It cannot be renamed, unshared, duplicated, or deleted.")
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.checkbox(&mut dont_show, tl!("Don't show again"));
            ui.add_space(24.0);
            ok |= ui.button(tl!("OK")).clicked();
        });
    });
    app.dialogs.layer_notice = Some(LayerNotice { painting, dont_show });
    if ok {
        app.dialogs.layer_notice = None;
        if dont_show {
            *(if painting { &mut app.prefs.painting_layer_notice } else { &mut app.prefs.web_layer_notice }) = false;
        }
    }
}

fn delete_mask(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(owner) = app.dialogs.delete_mask else { return };
    let mut how = None;
    let mut cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    dialog(tl!("Delete Mask")).show(ctx, |ui| {
        ui.label(tl!("Apply mask before removing?"));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            use firecraft_engine::MaskRemoval as M;
            if ui.button(tl!("Apply")).on_hover_text(tl!("Keep what shows now, as a bitmap")).clicked() {
                how = Some(M::Apply);
            }
            if ui.button(tl!("Discard")).on_hover_text(tl!("Remove the mask; the objects show whole")).clicked() {
                how = Some(M::Discard);
            }
            if ui
                .button(tl!("Break Apart"))
                .on_hover_text(tl!("Keep the mask and the objects as separate objects (several objects as a group), as Modify > Ungroup does"))
                .clicked()
            {
                how = Some(M::BreakApart);
            }
            cancel |= ui.button(tl!("Cancel")).clicked();
        });
    });
    if let Some(how) = how {
        app.dialogs.delete_mask = None;
        if let Some(d) = app.session.active_doc_mut() {
            d.delete_mask(owner, how);
        }
    } else if cancel {
        app.dialogs.delete_mask = None;
    }
}

/// Paste as Mask onto an object that has a mask: Fireworks MX's question and its Replace, Add
/// and Cancel.
fn paste_mask(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(clip) = app.dialogs.paste_mask.as_ref() else { return };
    let mut how = None;
    let mut cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    dialog(tl!("Paste as Mask")).show(ctx, |ui| {
        ui.label(tl!("A mask already exists. Do you want to replace the mask or add to the existing mask?"));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            use firecraft_engine::MaskPaste as P;
            if ui.button(tl!("Replace")).on_hover_text(tl!("The pasted objects become the mask")).clicked() {
                how = Some(P::Replace);
            }
            if ui.button(tl!("Add")).on_hover_text(tl!("Group the pasted objects with the mask")).clicked() {
                how = Some(P::Add);
            }
            cancel |= ui.button(tl!("Cancel")).clicked();
        });
    });
    if let Some(how) = how {
        let clip = clip.clone();
        app.dialogs.paste_mask = None;
        if let Some(d) = app.session.active_doc_mut() {
            d.paste_as_mask(&clip, how);
        }
    } else if cancel {
        app.dialogs.paste_mask = None;
    }
}

/// Where FireCraft's source is (Help > About FireCraft).
const REPOSITORY: &str = "https://github.com/andrewjp33/firecraft";

pub(crate) fn dialog(title: &str) -> egui::Window<'_> {
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
}

/// A colour box with Fireworks CS's colour pop-up (FirePixel's re-creation).
fn rgba_edit(ui: &mut egui::Ui, c: &mut Rgba) -> bool {
    use crate::fpui::color_picker::{self as cp, ColorChoice, Footer};
    let mut changed = false;
    if let Some(ColorChoice::Color(n)) = cp::color_box(
        ui,
        (ui.scope_id(), "rgba_edit"),
        egui::vec2(28.0, 16.0),
        Some(*c),
        Footer::Plain,
    ) {
        *c = cp::to_rgba(n);
        changed = true;
    }
    ui.label(c.to_hex());
    changed
}

/// Fireworks MX's Missing Fonts choice: keep the look until the text is edited, or replace now.
fn missing_fonts(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(mut rows) = app.dialogs.missing_fonts.take() else {
        return;
    };
    // Fonts that have since arrived (from the browser, or a folder) no longer count.
    let fonts = firecraft_text::FontDb::shared();
    rows.retain(|(font, _)| !fonts.resolve(font, false, false).is_some_and(|f| !f.substituted));
    if rows.is_empty() {
        return;
    }
    let fonts = app.font_list();
    let access = app.platform.font_access();
    let mut ask = false;
    let (mut close, mut replace) = (false, false);
    egui::Window::new(tl!("Missing Fonts"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.label(tl!("This document uses fonts that aren't on this computer."));
            ui.add_space(4.0);
            egui::Grid::new("missing_fonts").show(ui, |ui| {
                for (i, (font, to)) in rows.iter_mut().enumerate() {
                    ui.label(font.as_str());
                    match crate::font_picker::font_combo(
                        ui,
                        ("missing_font", i),
                        200.0,
                        300.0,
                        to.as_str(),
                        &fonts,
                        access,
                    ) {
                        Some(Pick::Font(name)) => *to = name,
                        Some(Pick::GetFonts) => ask = true,
                        None => {}
                    }
                    ui.end_row();
                }
            });
            ui.add_space(4.0);
            ui.weak(tl!("Maintain Appearance keeps the text as saved. Text you edit uses a replacement font."));
            ui.horizontal(|ui| {
                close = ui.button(tl!("Maintain Appearance")).clicked();
                replace = ui.button(tl!("Replace Fonts")).clicked();
                ask |= crate::font_picker::get_fonts_button(ui, access);
            });
        });
    if ask {
        app.get_fonts();
    }
    if replace {
        // Fonts on offer are loaded when they're needed: now.
        rows.iter().for_each(|(_, to)| app.platform.load_installed_font(to));
        if let Some(d) = app.session.active_doc_mut() {
            d.replace_fonts(&rows);
        }
    }
    if !(close || replace) {
        app.dialogs.missing_fonts = Some(rows);
    }
}

/// Text with `**bold**` parts, wrapping. The interface has no bold font: those are drawn twice,
/// slightly apart, as the panels' titles are.
fn rich(ui: &mut egui::Ui, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let color = ui.visuals().strong_text_color();
        for (i, part) in text.split("**").enumerate().filter(|(_, p)| !p.is_empty()) {
            if i % 2 == 0 {
                ui.label(part);
                continue;
            }
            let (at, galley, _) = egui::Label::new(egui::RichText::new(part).color(color)).layout_in_ui(ui);
            ui.painter().galley(at, galley.clone(), color);
            ui.painter().galley(at + egui::vec2(0.5, 0.0), galley, color);
        }
    });
}

/// Where the system keeps its fonts (`{path}` in the steps), the steps to hand them over, and
/// whether they go through the browser's folder window.
fn own_fonts_steps(os: egui::os::OperatingSystem) -> (&'static str, [&'static str; 3], bool) {
    use egui::os::OperatingSystem as Os;
    let choose = tm!("Click **Choose Folder...** below.");
    let confirm = tm!("Choose the **Fonts** folder. If the browser asks about uploading, allow it: nothing is sent.");
    match os {
        // Windows shows its Fonts folder as a view of its own, which no browser's folder or file
        // window opens; File Explorer drags and copies the folder itself (Windows 11, 2026-12-19).
        Os::Windows => (
            "C:\\Windows",
            [
                tm!("Open File Explorer (Windows key + E)."),
                tm!("Click the address bar at the top, paste **{path}**, and press Enter."),
                tm!("Find the **Fonts** folder and drag it onto this page. Or copy it, come back here, and press Ctrl+V."),
            ],
            false,
        ),
        Os::Mac | Os::IOS => (
            "/System/Library/Fonts",
            [
                choose,
                tm!("In the window that opens, press Cmd+Shift+G, paste **{path}**, and press Return."),
                confirm,
            ],
            true,
        ),
        _ => (
            "/usr/share/fonts",
            [
                choose,
                // (Enter there closes GTK's folder window without a folder: tried in Chromium, 2026-12-19)
                tm!("In the window that opens, press Ctrl+L, paste **{path}**, and click the button at the bottom right. Don't press Enter: it cancels."),
                tm!("If the browser asks about uploading, allow it: nothing is sent."),
            ],
            true,
        ),
    }
}

/// Use Installed Fonts... in a browser that can't hand the computer's fonts over (Firefox, Safari):
/// how to give it their folder instead. Stays while the chosen folder is read (seconds for a Mac's
/// fonts, which looked like nothing had happened) and closes once the fonts are there.
fn fonts_folder(app: &mut FireCraftApp, ctx: &egui::Context) {
    if !app.dialogs.fonts_folder {
        return;
    }
    if app.platform.font_access() == crate::FontAccess::Ready {
        app.dialogs.fonts_folder = false;
        return;
    }
    let access = app.platform.font_access();
    if let crate::FontAccess::Loading(loading) = access
        && loading.import
    {
        font_import(app, ctx, loading);
        return;
    }
    let (path, steps, window) = own_fonts_steps(ctx.os());
    let loading = matches!(access, crate::FontAccess::Loading(_));
    let (mut choose, mut close) = (false, false);
    dialog(tl!("Use Your Own Fonts")).show(ctx, |ui| {
        ui.set_max_width(440.0);
        rich(ui, tl!("**This browser** doesn't let websites use your installed fonts, so you need to hand them over once:"));
        ui.add_space(6.0);
        for (i, step) in steps.into_iter().enumerate() {
            ui.horizontal_top(|ui| {
                // (as `rich` lays out the step, so both are on one line)
                ui.vertical(|ui| rich(ui, &format!("{}.", i + 1)));
                ui.vertical(|ui| {
                    rich(ui, &crate::i18n::trf(step, &[("path", path)]));
                    if step.contains("{path}") && ui.button(crate::i18n::trf("Copy {path}", &[("path", path)])).clicked() {
                        ui.ctx().copy_text(path.to_owned());
                    }
                });
            });
            ui.add_space(4.0);
        }
        ui.add_space(4.0);
        ui.weak(tl!("Your fonts are only read, never changed or uploaded. FireCraft keeps a copy in this browser."));
        ui.weak(tl!("Chrome, Edge, and FireCraft for the desktop don't need these steps."));
        ui.add_space(4.0);
        if let crate::FontAccess::Loading(loading) = access {
            crate::font_picker::fonts_loading(ui, loading);
        }
        ui.horizontal(|ui| {
            choose = window && ui.add_enabled(!loading, egui::Button::new(tl!("Choose Folder..."))).clicked();
            close = ui.button(tl!("Cancel")).clicked();
        });
    });
    // While files are dragged over the page.
    if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
        drop_here(ctx);
    }
    if choose && let Some(dir) = app.platform.pick_folder(FolderKind::Fonts) {
        app.prefs.fonts_dir = dir;
    }
    if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.dialogs.fonts_folder = false;
    }
}

/// The import of a chosen, dropped or pasted Fonts folder: its fonts read, then kept in the browser,
/// with how far it is and Cancel (the user, 2026-12-22: waiting once with progress, rather than the
/// copy going on unseen and a reload meanwhile losing fonts). Cancel offers the fonts kept by then.
/// No spinner: it redraws the page every frame, and Safari passes the import worker's file reads and
/// storage requests through the page, so they wait for each frame (the user, Safari 17.6,
/// 2026-12-22). The page redraws when the count changes (the worker tells it at most every 100 ms).
fn font_import(app: &mut FireCraftApp, ctx: &egui::Context, loading: crate::FontLoading) {
    let mut cancel = false;
    dialog(tl!("Use Your Own Fonts")).show(ctx, |ui| {
        ui.set_max_width(440.0);
        ui.label(crate::font_picker::fonts_loading_text(loading));
        if loading.total > 0 {
            let part = loading.done as f32 / loading.total as f32;
            crate::theme::progress_bar(ui, egui::ProgressBar::new(part).desired_width(420.0));
        }
        ui.add_space(4.0);
        ui.weak(tl!("This happens once: FireCraft keeps your fonts in this browser for later visits."));
        ui.add_space(4.0);
        cancel = ui.button(tl!("Cancel")).clicked();
    });
    if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.platform.cancel_font_import();
        app.dialogs.fonts_folder = false;
    }
}

/// Over the whole page: the fonts folder can be dropped.
fn drop_here(ctx: &egui::Context) {
    let accent = Color32::from_rgb(0, 120, 215);
    let area = ctx.content_rect().shrink(8.0);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("drop_fonts_here")));
    painter.rect_filled(area, 12.0, accent.gamma_multiply(0.2));
    painter.rect_stroke(area, 12.0, egui::Stroke::new(3.0, accent), egui::StrokeKind::Inside);
    let text = painter.layout_no_wrap(
        tl!("Drop the Fonts folder here").to_owned(),
        egui::FontId::proportional(24.0),
        Color32::WHITE,
    );
    let at = egui::pos2(area.center().x - text.size().x / 2.0, area.top() + 28.0);
    let back = egui::Rect::from_min_size(at, text.size()).expand2(egui::vec2(18.0, 10.0));
    painter.rect_filled(back, 10.0, accent);
    painter.galley(at, text, Color32::WHITE);
}

/// A language's name, and its font's download in MB.
fn cjk_font(language: Cjk) -> (&'static str, u32) {
    match language {
        Cjk::Japanese => (tl!("Japanese"), 6),
        Cjk::Korean => (tl!("Korean"), 5),
        Cjk::Chinese => (tl!("Chinese"), 11),
    }
}

/// Japanese, Korean or Chinese in a document that no font here has, in a browser without the
/// computer's fonts: offer free ones from FireCraft's site.
fn download_fonts(app: &mut FireCraftApp, ctx: &egui::Context) {
    use crate::FontDownload as Dl;
    // After the other dialogs about fonts, which are in the same place.
    if app.dialogs.needed_fonts.is_empty() || app.dialogs.fonts_folder || app.dialogs.missing_fonts.is_some() {
        return;
    }
    let refused = &app.dialogs.refused_fonts;
    let fonts: Vec<(Cjk, Dl)> = app
        .dialogs
        .needed_fonts
        .iter()
        .filter(|l| !refused.contains(l))
        .map(|&l| (l, app.platform.font_download(l)))
        .filter(|(_, state)| matches!(state, Dl::Offered | Dl::Loading | Dl::Failed(_)))
        .collect();
    if fonts.is_empty() {
        return;
    }
    let loading = fonts.iter().any(|(_, state)| *state == Dl::Loading);
    let access = app.platform.font_access();
    let (mut download, mut own, mut refuse) = (false, false, false);
    dialog(tl!("Fonts for This Document")).show(ctx, |ui| {
        ui.set_max_width(360.0);
        ui.label(tl!("This document is missing required fonts for some characters. Suggested font pack:"));
        ui.add_space(4.0);
        let mut size = 0;
        for (language, state) in &fonts {
            let (name, mb) = cjk_font(*language);
            size += mb;
            ui.horizontal(|ui| {
                ui.label(crate::i18n::trf(
                    "{language}: {font} ({size} MB)",
                    &[("language", name), ("font", language.family()), ("size", &mb.to_string())],
                ));
                if *state == Dl::Loading {
                    ui.spinner();
                }
            });
            if let Dl::Failed(error) = state {
                ui.weak(crate::i18n::trf(
                    "{font} could not be downloaded: {error}",
                    &[("font", language.family()), ("error", error)],
                ));
            }
        }
        ui.add_space(6.0);
        if loading {
            ui.weak(tl!("Downloading..."));
            return;
        }
        ui.horizontal(|ui| {
            download = ui
                .button(crate::i18n::trf("Download ({size} MB)", &[("size", &size.to_string())]))
                .on_hover_text(tl!("Free fonts (SIL Open Font License). This browser keeps them for later visits."))
                .clicked();
            own = crate::font_picker::get_fonts_button(ui, access);
            refuse = ui.button(tl!("Not Now")).clicked();
        });
    });
    refuse |= !loading && ctx.input(|i| i.key_pressed(egui::Key::Escape));
    for (language, _) in fonts {
        if download {
            app.platform.download_font(language);
        }
        if refuse {
            app.dialogs.refused_fonts.push(language);
        }
    }
    if own {
        app.get_fonts();
    }
}

pub fn show(app: &mut FireCraftApp, ctx: &egui::Context) {
    missing_fonts(app, ctx);
    fonts_folder(app, ctx);
    download_fonts(app, ctx);
    crate::stroke_dialog::show(app, ctx);
    if let Some((title, text)) = app.dialogs.message.clone() {
        let mut close = false;
        dialog(&title).show(ctx, |ui| {
            ui.label(text);
            close = ui.button(tl!("OK")).clicked();
        });
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Enter)) {
            app.dialogs.message = None;
        }
    }
    let dl = &mut app.dialogs;
    if dl.new_doc {
        let mut create = false;
        let mut cancel = false;
        dialog(tl!("New Document")).show(ctx, |ui| {
            ui.strong(tl!("Canvas Size"));
            egui::Grid::new("newdoc").show(ui, |ui| {
                ui.label(tl!("Width:"));
                ui.add(DragValue::new(&mut dl.new_w).range(1..=32000).suffix(format!(" {}", tl!("Pixels"))));
                ui.end_row();
                ui.label(tl!("Height:"));
                ui.add(DragValue::new(&mut dl.new_h).range(1..=32000).suffix(format!(" {}", tl!("Pixels"))));
                ui.end_row();
                ui.label(tl!("Resolution:"));
                ui.horizontal(|ui| {
                    // 1 to 100000, as Fireworks MX accepts; whole numbers without decimals, others
                    // with at least two (MX shows 37.80).
                    ui.add(
                        DragValue::new(&mut dl.new_res)
                            .range(1.0..=100_000.0)
                            .custom_formatter(|v, _| {
                                if v.fract() == 0.0 {
                                    format!("{v}")
                                } else {
                                    let s = format!("{v:.6}");
                                    let s = s.trim_end_matches('0');
                                    let decimals = s.split_once('.').map_or(0, |(_, d)| d.len());
                                    if decimals < 2 { format!("{v:.2}") } else { s.to_owned() }
                                }
                            }),
                    );
                    // Changing the unit converts the number as Fireworks MX does.
                    let was_cm = dl.new_res_cm;
                    crate::theme::combo("new_doc_res_unit")
                        .selected_text(if dl.new_res_cm { tl!("Pixels/cm") } else { tl!("Pixels/Inch") })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut dl.new_res_cm, false, tl!("Pixels/Inch"));
                            ui.selectable_value(&mut dl.new_res_cm, true, tl!("Pixels/cm"));
                        });
                    if dl.new_res_cm != was_cm {
                        dl.new_res = firecraft_io::convert_resolution_unit(dl.new_res, dl.new_res_cm);
                    }
                });
                ui.end_row();
            });
            ui.separator();
            ui.strong(tl!("Canvas Color"));
            ui.radio_value(&mut dl.new_canvas, CanvasChoice::White, tl!("White"));
            ui.radio_value(&mut dl.new_canvas, CanvasChoice::Transparent, tl!("Transparent"));
            ui.horizontal(|ui| {
                ui.radio_value(&mut dl.new_canvas, CanvasChoice::Custom, tl!("Custom"));
                use crate::fpui::color_picker::{self as cp, ColorChoice, Footer};
                let [r, g, b] = dl.new_custom;
                if let Some(ColorChoice::Color(n)) = cp::color_box(
                    ui,
                    "new_doc_custom",
                    egui::vec2(28.0, 16.0),
                    Some(Rgba::new(r, g, b, 255)),
                    Footer::Plain,
                ) {
                    let n = cp::to_rgba(n);
                    dl.new_custom = [n.r, n.g, n.b];
                    dl.new_canvas = CanvasChoice::Custom;
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                create = ui.button(tl!("OK")).clicked();
                cancel = ui.button(tl!("Cancel")).clicked();
            });
        });
        // Enter is OK and Escape Cancel, as in Fireworks (Enter in a number box takes its typed
        // value first); not while the custom color's pop-up is open, which takes them itself.
        if !crate::fpui::color_picker::any_open(ctx) && !ctx.any_popup_open() {
            create |= ctx.input(|i| i.key_pressed(egui::Key::Enter));
            cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
        }
        if create {
            let canvas = match dl.new_canvas {
                CanvasChoice::White => Some(Rgba::WHITE),
                CanvasChoice::Transparent => None,
                CanvasChoice::Custom => Some(Rgba::new(
                    dl.new_custom[0],
                    dl.new_custom[1],
                    dl.new_custom[2],
                    255,
                )),
            };
            let (w, h, r, cm) = (dl.new_w, dl.new_h, dl.new_res, dl.new_res_cm);
            dl.new_doc = false;
            // Remembered for next time (and across sessions), as in Fireworks.
            app.prefs.new_doc = (w, h, r, canvas);
            app.prefs.new_doc_cm = cm;
            app.session.new_document(w, h, r, canvas);
            if let Some(d) = app.session.active_doc_mut() {
                d.doc.resolution_cm = cm;
                d.doc.color_math = app.prefs.color_math;
                d.doc.mx_perspective = app.prefs.mx_perspective;
                d.doc.mx_text = app.prefs.mx_text;
            }
            return;
        }
        if cancel {
            dl.new_doc = false;
        }
    }
    crate::size_dialogs::canvas_size(app, ctx);
    crate::size_dialogs::image_size(app, ctx);
    let dl = &mut app.dialogs;
    if dl.canvas_color {
        let mut close = false;
        if let Some(d) = app.session.active_doc_mut() {
            let mut canvas = d.doc.canvas;
            dialog(tl!("Canvas Color")).show(ctx, |ui| {
                let mut transparent = canvas.is_none();
                ui.checkbox(&mut transparent, tl!("Transparent"));
                if transparent {
                    canvas = None;
                } else {
                    let mut c = canvas.unwrap_or(Rgba::WHITE);
                    rgba_edit(ui, &mut c);
                    canvas = Some(Rgba { a: 255, ..c });
                }
                close = ui.button(tl!("OK")).clicked();
            });
            if canvas != d.doc.canvas {
                d.set_canvas(canvas);
            }
        } else {
            close = true;
        }
        if close {
            app.dialogs.canvas_color = false;
        }
    }
    let dl = &mut app.dialogs;
    if let Some(mut r) = dl.feather {
        let mut ok = false;
        let mut cancel = false;
        dialog(tl!("Feather Selection")).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(tl!("Radius:"));
                ui.add(DragValue::new(&mut r).range(0..=250).suffix(format!(" {}", tl!("Pixels"))));
            });
            ui.horizontal(|ui| {
                ok = ui.button(tl!("OK")).clicked();
                cancel = ui.button(tl!("Cancel")).clicked();
            });
        });
        dl.feather = Some(r);
        if ok {
            dl.feather = None;
            if let Some(d) = app.session.active_doc_mut() {
                d.feather_pixels(r);
            }
        } else if cancel {
            dl.feather = None;
        }
    }
    path_to_marquee(app, ctx);
    marquee_to_path(app, ctx);
    marquee_by(app, ctx);
    crate::fade_dialog::show(app, ctx);
    if app.dialogs.prefs {
        preferences(app, ctx);
    }
    numeric_transform(app, ctx);
    delete_mask(app, ctx);
    share_layer(app, ctx);
    duplicate_layer(app, ctx);
    share_to_pages(app, ctx);
    layer_notice(app, ctx);
    revert(app, ctx);
    paste_mask(app, ctx);
    symbol_properties(app, ctx);
    animate(app, ctx);
    add_frames(app, ctx);
    if app.dialogs.about {
        let mut close = false;
        dialog(tl!("About FireCraft")).show(ctx, |ui| {
            ui.heading(egui::RichText::new("FireCraft").color(Color32::from_rgb(220, 90, 20)));
            ui.label(crate::i18n::trf("Version {version}", &[("version", env!("CARGO_PKG_VERSION"))]));
            ui.label(tl!("An open-source web graphics editor in the spirit of Macromedia Fireworks MX."));
            ui.label(tl!("Part of the Craft family of apps. MIT OR Apache-2.0."));
            // A new tab on the web, or it would take FireCraft's place; the browser on the desktop.
            ui.add(egui::Hyperlink::from_label_and_url("github.com/andrewjp33/firecraft", REPOSITORY).open_in_new_tab(true));
            ui.weak(tl!("Fireworks is a trademark of Adobe. FireCraft is an independent, clean-room project."));
            close = ui.button(tl!("OK")).clicked();
        });
        if close {
            app.dialogs.about = false;
        }
    }
}

/// Fireworks MX / High precision picker (Preferences and the document Property inspector).
pub fn color_math_combo(ui: &mut egui::Ui, id: &str, value: &mut firecraft_raster::ColorMath) -> bool {
    // High precision: Fireworks' formulas in double precision; Classic: Fireworks MX's exact results.
    let label = |m: firecraft_raster::ColorMath| match m {
        firecraft_raster::ColorMath::Precise => tl!("color math", "High precision"),
        firecraft_raster::ColorMath::Classic => tl!("color math", "Classic"),
    };
    let mut changed = false;
    crate::theme::combo(id)
        .selected_text(label(*value))
        .show_ui(ui, |ui| {
            for m in firecraft_raster::ColorMath::ALL {
                changed |= ui.selectable_value(value, m, label(m)).changed();
            }
        });
    changed
}

/// How perspective symbols are drawn: `true` as Fireworks MX does. Whether it changed.
pub fn perspective_combo(ui: &mut egui::Ui, id: &str, value: &mut bool) -> bool {
    let label = |mx: bool| if mx { tl!("perspective", "Classic") } else { tl!("Pixel correct") };
    let mut changed = false;
    crate::theme::combo(id)
        .selected_text(label(*value))
        .show_ui(ui, |ui| {
            for mx in [false, true] {
                changed |= ui.selectable_value(value, mx, label(mx)).changed();
            }
        });
    changed
}

/// How a document's text is saved: as Fireworks CS writes it, or exactly as Fireworks MX does.
pub fn text_combo(ui: &mut egui::Ui, id: &str, value: &mut bool) -> bool {
    // Modern: as Fireworks CS4 and later write text; Legacy: exactly as Fireworks MX does.
    let label = |mx: bool| if mx { tl!("text mode", "Legacy") } else { tl!("text mode", "Modern") };
    let mut changed = false;
    crate::theme::combo(id)
        .selected_text(label(*value))
        .show_ui(ui, |ui| {
            for mx in [false, true] {
                changed |= ui.selectable_value(value, mx, label(mx)).changed();
            }
        });
    changed
}

/// What the Color math setting's choices do (Preferences and the Property inspector).
pub(crate) fn color_math_help() -> &'static str {
    tl!("High precision: Fireworks' formulas (blend modes, Hue/Saturation) computed more precisely, for smoother colors. Classic: exactly the colors Fireworks MX computes. Fireworks itself always draws with its own math.")
}

/// What the Perspective symbols setting's choices do (Preferences and the Property inspector).
pub(crate) fn perspective_help() -> &'static str {
    tl!("Pixel correct: the whole symbol is warped in true perspective, and a 9-slice symbol stretches with everything in it. Classic: as Fireworks draws them. Paths and gradient handles are moved instead, and text in a 9-slice symbol keeps its size.")
}

/// What the Text setting's choices do (Preferences and the Property inspector).
pub(crate) fn text_setting_help() -> &'static str {
    tl!("Modern: for Fireworks CS4 and later, and FireCraft. Fonts keep their exact style. Legacy: for files still opened in older Fireworks versions such as MX; Fireworks CS4 and later ask to update such text. Files from older versions open as Legacy, all others as Modern.")
}

/// A folder setting: its path and a Browse button.
fn folder_row(
    ui: &mut egui::Ui,
    platform: &mut dyn Platform,
    kind: FolderKind,
    label: &str,
    dir: &mut String,
    hint: &str,
) {
    ui.horizontal(|ui| {
        ui.label(label);
        // A browser can only read a folder chosen with Browse, so its name isn't editable there.
        let field = egui::TextEdit::singleline(dir).desired_width(260.0);
        ui.add_enabled(!cfg!(target_arch = "wasm32"), field)
            .on_hover_text(hint);
        if ui.button(tl!("Browse...")).clicked()
            && let Some(picked) = platform.pick_folder(kind)
        {
            *dir = picked;
        }
    });
}

/// Edit > Preferences.
fn preferences(app: &mut FireCraftApp, ctx: &egui::Context) {
    let mut close = false;
    let found = app.textures.has_fireworks();
    let in_use = app.ui_scale();
    let overridden = app.ui_scale_overridden().then_some(in_use);
    let saved = app.prefs.ui_scale;
    let mut scale_commit: Option<u32> = None;
    let mut get_fonts = false;
    let scale_edit = &mut app.dialogs.ui_scale_edit;
    let prefs = &mut app.prefs;
    let platform = &mut app.platform;
    let system_dark = crate::theme::system_dark(ctx);
    dialog(tl!("Preferences")).show(ctx, |ui| {
        ui.strong(tl!("Workspace"));
        ui.checkbox(&mut prefs.tabs, tl!("Open documents in tabs (instead of separate document windows)"));
        ui.horizontal(|ui| {
            ui.label(tl!("Tool cursors:"));
            crate::theme::combo("prefs_cursor_style")
                .selected_text(crate::i18n::tr_any(prefs.cursor_style.label()))
                .show_ui(ui, |ui| {
                    for t in crate::cursors::CursorStyle::ALL {
                        ui.selectable_value(&mut prefs.cursor_style, t, crate::i18n::tr_any(t.label()));
                    }
                });
        })
        .response
        .on_hover_text(tl!("Fireworks: FireCraft's own cursors, the same on every system (black Pointer, white Subselection, rotate, resize...). System: the system's cursors where one exists."));
        ui.horizontal(|ui| {
            ui.label(tl!("Language:"));
            let shown = crate::i18n::languages()
                .into_iter()
                .find(|(l, _)| *l == crate::i18n::current())
                .map_or("English", |(_, n)| n);
            crate::theme::combo("prefs_language")
                .selected_text(shown)
                .show_ui(ui, |ui| crate::menus::language_items(&mut prefs.language, ui));
        });
        ui.horizontal(|ui| {
            ui.label(tl!("Theme:"));
            let shown = prefs.theme.resolve(prefs.theme_follow_system, system_dark);
            crate::theme::combo("prefs_theme")
                .selected_text(crate::i18n::tr_any(shown.label()))
                .show_ui(ui, |ui| {
                    for t in crate::theme::ThemeKind::ALL {
                        if ui.selectable_label(shown == t, crate::i18n::tr_any(t.label())).clicked() {
                            prefs.choose_theme(t, system_dark);
                        }
                    }
                });
            ui.add_enabled(
                system_dark.is_some(),
                egui::Checkbox::new(&mut prefs.theme_follow_system, tl!("Read dark mode from system")),
            )
            .on_hover_text(crate::menus::FOLLOW_SYSTEM_TIP)
            .on_disabled_hover_text(crate::menus::FOLLOW_SYSTEM_UNKNOWN);
        })
        .response
        .on_hover_text(tl!("Classic: Fireworks MX's look. Classic Dark: the same in dark greys. Modern: rounded cards, soft gradients, and a dark tool sidebar. Modern Dark: the same in dark greys."));
        ui.horizontal(|ui| {
            use crate::fpui::color_picker::{self as cp, ColorChoice, Footer};
            ui.label(tl!("Accent color:"));
            // The default while none is chosen.
            let shown = prefs.accent.unwrap_or_else(|| {
                let c = crate::theme::ACCENT;
                firecraft_raster::Rgba::new(c.r(), c.g(), c.b(), 255)
            });
            if let Some(ColorChoice::Color(c)) =
                cp::color_box(ui, "prefs_accent", egui::vec2(22.0, 14.0), Some(shown), Footer::Plain)
            {
                prefs.accent = Some(firecraft_raster::Rgba { a: 255, ..cp::to_rgba(c) });
            }
            if ui
                .add_enabled(prefs.accent.is_some(), egui::Button::new(tl!("Default")))
                .on_hover_text(tl!("Fireworks' blue, #3399FF"))
                .clicked()
            {
                prefs.accent = None;
            }
        })
        .response
        .on_hover_text(tl!("The color of selected modes and toggles (and in the Classic themes of the current list row and menu item). Text on it turns black on light colors so it stays readable."));
        scale_commit = ui_scale_row(ui, scale_edit, in_use, saved, overridden);
        ui.separator();
        ui.strong(tl!("Editing"));
        ui.checkbox(&mut prefs.mouse_highlight, tl!("Mouse highlight"))
            .on_hover_text(tl!("Outline in red the object the Pointer (or Subselection tool) would select under the mouse."));
        ui.checkbox(&mut prefs.live_drag, tl!("Show objects while moving them"))
            .on_hover_text(tl!("On: objects follow the pointer when dragged, scaled, rotated, skewed, or distorted. Off: only their outline or box moves and the canvas redraws when you let go (lighter on slower computers)."));
        ui.checkbox(&mut prefs.scale_strokes_effects, tl!("Scale strokes and effects"))
            .on_hover_text(tl!("When objects are scaled, rotated, skewed, distorted, or resized, their strokes and effects follow. Numeric Transform has its own choice, and Image Size always scales them."));
        ui.checkbox(&mut prefs.scale_textures, tl!("Scale textures"))
            .on_hover_text(tl!("Textures of strokes and fills scale and turn with their objects, Image Size included. Off: they keep their size and only move, as in Fireworks."));
        ui.horizontal(|ui| {
            ui.label(tl!("Undo Steps:"));
            ui.add(DragValue::new(&mut prefs.undo_steps).range(1..=firecraft_engine::MAX_UNDO_STEPS));
        });
        ui.horizontal(|ui| {
            ui.label(tl!("Interpolation:"));
            crate::theme::combo("prefs_interpolation")
                .selected_text(crate::i18n::tr_any(prefs.interpolation.label()))
                .show_ui(ui, |ui| {
                    for m in firecraft_raster::transform::Resample::ALL {
                        ui.selectable_value(&mut prefs.interpolation, m, crate::i18n::tr_any(m.label()));
                    }
                });
        })
        .response
        .on_hover_text(tl!("Set the default pixel transformation algorithm: how bitmaps are resampled when objects are scaled, rotated, skewed, or distorted. Image Size has its own choice."));
        ui.separator();
        ui.strong(tl!("Fireworks compatibility"));
        ui.label(tl!("New documents:")).on_hover_text(tl!("Files from Fireworks open with Classic color math and perspective symbols, so they look as saved. Each setting can be changed per document in the Property inspector."));
        ui.horizontal(|ui| {
            ui.label(tl!("Color math:"));
            color_math_combo(ui, "prefs_color_math", &mut prefs.color_math);
        })
        .response
        .on_hover_text(color_math_help());
        ui.horizontal(|ui| {
            ui.label(tl!("Perspective symbols:"));
            perspective_combo(ui, "prefs_perspective", &mut prefs.mx_perspective);
        })
        .response
        .on_hover_text(perspective_help());
        ui.horizontal(|ui| {
            ui.label(tl!("Text:"));
            text_combo(ui, "prefs_text", &mut prefs.mx_text);
        })
        .response
        .on_hover_text(text_setting_help());
        ui.separator();
        ui.strong(tl!("Folders"));
        folder_row(
            ui,
            platform.as_mut(),
            FolderKind::Textures,
            tl!("Textures folder:"),
            &mut prefs.textures_dir,
            tl!("The Configuration/Textures folder of an installed Fireworks (MX to CS6). Empty: FireCraft looks in the usual install folders."),
        );
        ui.weak(if found {
            tl!("Fireworks' textures found.")
        } else {
            tl!("Fireworks' textures not found: FireCraft's built-in textures and those in documents are offered.")
        });
        folder_row(
            ui,
            platform.as_mut(),
            FolderKind::Patterns,
            tl!("Patterns folder:"),
            &mut prefs.patterns_dir,
            tl!("The Configuration/Patterns folder of an installed Fireworks (MX to CS6)."),
        );
        folder_row(
            ui,
            platform.as_mut(),
            FolderKind::Fonts,
            tl!("Fonts folder:"),
            &mut prefs.fonts_dir,
            tl!("A folder of .ttf or .otf fonts to use besides the installed ones, such as fonts from backups."),
        );
        get_fonts = crate::font_picker::get_fonts_button(ui, platform.font_access());
        let offered = platform.installed_fonts().len();
        // (not for the downloaded Japanese font alone)
        if offered > 1 {
            ui.weak(crate::i18n::trn(offered as u64, "{n} installed font family available.", "{n} installed font families available."));
        }
        ui.separator();
        close = ui.button(tl!("OK")).clicked();
    });
    if let Some(v) = scale_commit {
        app.set_ui_scale(v);
    }
    if get_fonts {
        app.get_fonts();
    }
    if close {
        app.dialogs.prefs = false;
        app.dialogs.ui_scale_edit = None;
    }
}

/// Preferences > UI Scale: a slider and a percentage box. Both edit a pending value, which
/// applies (and is returned) only when the slider is let go, or the box gets Enter or loses
/// focus: the interface doesn't resize under the mouse mid-drag or while a number is typed.
fn ui_scale_row(
    ui: &mut egui::Ui,
    edit: &mut Option<f64>,
    in_use: u32,
    saved: u32,
    overridden: Option<u32>,
) -> Option<u32> {
    let (lo, hi) = (*crate::UI_SCALE_RANGE.start() as f64, *crate::UI_SCALE_RANGE.end() as f64);
    let mut commit = false;
    let mut reset = false;
    ui.horizontal(|ui| {
        ui.label(tl!("UI Scale:"));
        let v = edit.get_or_insert(in_use as f64);
        ui.spacing_mut().slider_width = 180.0;
        let slider = crate::theme::slider(ui, egui::Slider::new(v, lo..=hi).step_by(1.0).show_value(false))
            .on_hover_text(tl!("How large the whole interface is drawn. 100%: as the system's display scaling draws it."));
        let boxed = ui.add(
            DragValue::new(v)
                .range(lo..=hi)
                .speed(0.5)
                .max_decimals(0)
                .suffix("%")
                .update_while_editing(false),
        );
        commit |= slider.drag_stopped()
            || slider.clicked()
            // Arrow keys on the focused slider.
            || (slider.changed() && !slider.dragged() && !slider.is_pointer_button_down_on());
        commit |= boxed.lost_focus()
            || boxed.drag_stopped()
            || (boxed.changed() && !boxed.dragged() && !boxed.has_focus());
        reset = ui
            .add_enabled(in_use != 100 || saved != 100, egui::Button::new(tl!("Reset")))
            .on_hover_text(tl!("Back to 100%: the system's display scaling"))
            .clicked();
    });
    if let Some(o) = overridden {
        ui.weak(crate::i18n::trf(
            "This session uses {scale}% from the --ui-scale launch option (saved setting: {saved}%). Choosing a scale here applies and saves it.",
            &[("scale", &o.to_string()), ("saved", &saved.to_string())],
        ));
    }
    if reset {
        *edit = Some(100.0);
        return Some(100);
    }
    let v = edit.unwrap_or(in_use as f64).round().clamp(lo, hi) as u32;
    (commit && (v != in_use || overridden.is_some() && v != saved)).then_some(v)
}

/// Modify > Convert Path to Marquee... (Fireworks CS6): the Edge of the new marquee, kept for
/// next time.
fn path_to_marquee(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(mut edge) = app.dialogs.path_marquee else { return };
    let mut ok = false;
    let mut cancel = false;
    dialog(tl!("Convert Path to Marquee")).show(ctx, |ui| {
        ui.horizontal(|ui| crate::inspector::edge_combo(ui, "path_marquee_edge", &mut edge));
        ui.horizontal(|ui| {
            ok = ui.button(tl!("OK")).clicked();
            cancel = ui.button(tl!("Cancel")).clicked();
        });
    });
    ok |= ctx.input(|i| i.key_pressed(egui::Key::Enter));
    cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
    app.dialogs.path_marquee = Some(edge);
    if ok {
        app.dialogs.path_marquee = None;
        app.session.options.path_marquee_edge = edge;
        if let Some(d) = app.session.active_doc_mut() {
            d.convert_path_to_marquee(edge);
        }
    } else if cancel {
        app.dialogs.path_marquee = None;
    }
}

/// Select > Convert Marquee to Path's dialog (FireCraft's; Fireworks CS6 converts at once): the
/// marquee's outline, traced once when it opens, and the fit being chosen, redone when an
/// option changes and drawn on the canvas as the path it would make.
#[derive(Clone, Debug)]
pub struct MarqueePath {
    /// The document it is for.
    pub doc: u64,
    outline: firecraft_raster::trace::Outline,
    at: (i64, i64),
    pub opts: firecraft_raster::trace::TraceOptions,
    /// The contours for `opts` (the preview).
    pub fitted: Option<(firecraft_raster::trace::TraceOptions, std::sync::Arc<Vec<firecraft_doc::Contour>>)>,
}

impl MarqueePath {
    /// The dialog for `d`'s marquee, starting from `opts`; `None` without a marquee.
    pub fn open(d: &DocState, opts: firecraft_raster::trace::TraceOptions) -> Option<Box<Self>> {
        let (outline, at) = d.marquee_outline()?;
        Some(Box::new(Self {
            doc: d.id,
            outline,
            at,
            opts,
            fitted: None,
        }))
    }

    /// The preview's contours, fitted again if the options changed.
    fn contours(&mut self) -> std::sync::Arc<Vec<firecraft_doc::Contour>> {
        match &self.fitted {
            Some((o, c)) if *o == self.opts => c.clone(),
            _ => {
                let c = std::sync::Arc::new(firecraft_engine::marquee_contours(&self.outline, self.at, &self.opts));
                self.fitted = Some((self.opts, c.clone()));
                c
            }
        }
    }
}

/// Select > Expand Marquee, Contract Marquee, Border Marquee, or Smooth Marquee.
#[derive(Clone, Debug)]
pub struct MarqueeBy {
    /// The document it is for.
    pub doc: u64,
    pub how: MarqueeResize,
    by: u32,
    /// The marquee it would become (`None`: nothing left), and the amount that is for.
    pub shown: Option<(u32, Option<std::sync::Arc<PixelSelection>>)>,
}

impl MarqueeBy {
    pub fn open(app: &mut FireCraftApp, how: MarqueeResize) {
        let by = *Self::last(&mut app.session.options, how);
        if let Some(d) = app.session.active_doc() {
            app.dialogs.marquee_by = Some(MarqueeBy { doc: d.id, how, by, shown: None });
        }
    }

    /// The command's own last amount, in the tool settings.
    fn last(o: &mut firecraft_engine::ToolOptions, how: MarqueeResize) -> &mut u32 {
        match how {
            MarqueeResize::Expand => &mut o.expand_by,
            MarqueeResize::Contract => &mut o.contract_by,
            MarqueeResize::Border => &mut o.border_by,
            MarqueeResize::Smooth => &mut o.smooth_by,
        }
    }
}

/// A dialog's only number: dragged to change it, as every number box, and typing goes into it
/// without a click first, over what it says. (A box that has the keyboard can't be dragged.)
fn amount_box(ui: &mut egui::Ui, value: &mut u32, range: std::ops::RangeInclusive<u32>) -> egui::Response {
    use egui::text::{CCursor, CCursorRange};
    use egui::text_edit::TextEditState;
    // The id the box is about to get.
    let id = ui.next_auto_id();
    let select = |ui: &egui::Ui, chars: CCursorRange| {
        let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
        state.cursor.set_char_range(Some(chars));
        state.store(ui.ctx(), id);
    };
    let (mut typed, mut erase) = (0, false);
    if ui.memory(|m| m.focused().is_none()) {
        // Up and Down step it without giving it the keyboard: egui would move that on to the next
        // widget in the arrow's direction.
        let (up, down) = ui.input_mut(|i| {
            for e in &i.events {
                match e {
                    egui::Event::Text(t) if t.starts_with(|c: char| c.is_ascii_digit()) => typed += t.chars().count(),
                    egui::Event::Key { key: egui::Key::Backspace, pressed: true, .. } => erase = true,
                    _ => {}
                }
            }
            let mut count = |key| i.count_and_consume_key(egui::Modifiers::NONE, key) as u32;
            (count(egui::Key::ArrowUp), count(egui::Key::ArrowDown))
        });
        if up != down {
            *value = value.saturating_add(up).saturating_sub(down).clamp(*range.start(), *range.end());
        }
    }
    if typed > 0 || erase {
        select(ui, CCursorRange::select_all_str(&value.to_string()));
        ui.memory_mut(|m| m.request_focus(id));
    }
    // As fast as Opacity. Whole numbers go at a quarter of that by default, and then Up and Down
    // add too little to count.
    let box_ = ui.add(DragValue::new(value).range(range).speed(1.0));
    if typed > 0 {
        // Getting the keyboard selected it all again: go on after what was typed.
        select(ui, CCursorRange::one(CCursor::new(typed)));
    }
    box_
}

fn marquee_by(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(dl) = app.dialogs.marquee_by.as_mut() else { return };
    let (mut ok, mut cancel) = (false, false);
    let (title, amount) = match dl.how {
        MarqueeResize::Expand => (tl!("Expand Marquee"), tl!("Expand By:")),
        MarqueeResize::Contract => (tl!("Contract Marquee"), tl!("Contract By:")),
        MarqueeResize::Border => (tl!("Border Marquee"), tl!("Width:")),
        MarqueeResize::Smooth => (tl!("Smooth Marquee"), tl!("Radius:")),
    };
    // Movable, off the preview.
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center() + egui::vec2(220.0, 0.0))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(amount);
                amount_box(ui, &mut dl.by, crate::tool_settings::MARQUEE_BY);
                ui.label(tl!("pixels"));
            });
            ui.horizontal(|ui| {
                ok = ui.button(tl!("OK")).clicked();
                cancel = ui.button(tl!("Cancel")).clicked();
            });
        });
    ok |= ctx.input(|i| i.key_pressed(egui::Key::Enter));
    cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let (id, how, by) = (dl.doc, dl.how, dl.by);
    if dl.shown.as_ref().is_none_or(|(n, _)| *n != by) {
        let d = app.session.docs.iter().find(|d| d.id == id);
        dl.shown = d.map(|d| (by, d.marquee_resized(how, by).map(std::sync::Arc::new)));
        ctx.request_repaint();
    }
    if ok || cancel {
        app.dialogs.marquee_by = None;
    }
    if ok && !cancel {
        *MarqueeBy::last(&mut app.session.options, how) = by;
        if let Some(d) = app.session.docs.iter_mut().find(|d| d.id == id) {
            d.resize_marquee(how, by);
        }
    }
}

fn marquee_to_path(app: &mut FireCraftApp, ctx: &egui::Context) {
    use egui::Slider;
    let Some(dl) = app.dialogs.marquee_path.as_mut() else { return };
    let contours = dl.contours();
    let points: usize = contours.iter().map(|c| c.points.len()).sum();
    let (mut ok, mut cancel) = (false, false);
    // Movable (unlike the other dialogs), so it can be moved off the preview.
    egui::Window::new(tl!("Convert Marquee to Path"))
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center() + egui::vec2(220.0, 0.0))
        .show(ctx, |ui| {
            let o = &mut dl.opts;
            egui::Grid::new("marquee_path_grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label(tl!("Tolerance:"));
                crate::theme::slider(
                    ui,
                    Slider::new(&mut o.tolerance, 0.05..=50.0).logarithmic(true).max_decimals(2).suffix(" px"),
                )
                .on_hover_text(tl!("How far the path may stray from the marquee's edge: less follows it more closely, with more points"));
                ui.end_row();
                ui.label(tl!("Corner angle:"));
                crate::theme::slider(ui, Slider::new(&mut o.corner_angle, 1.0..=180.0).max_decimals(0).suffix("°"))
                    .on_hover_text(tl!("Turns sharper than this become corners (180°: none)"));
                ui.end_row();
                ui.label(tl!("Smoothing:"));
                crate::theme::slider(ui, Slider::new(&mut o.smoothing, 0..=100).logarithmic(true))
                    .on_hover_text(tl!("Rounds off pixel steps before the curves are fitted"));
                ui.end_row();
                ui.label(tl!("Ignore specks under:"));
                let speed = (o.min_area * 0.02).max(0.1);
                ui.add(DragValue::new(&mut o.min_area).range(0.0..=100_000.0).speed(speed).max_decimals(1).suffix(" px²"))
                    .on_hover_text(tl!("Islands and holes smaller than this are left out"));
                ui.end_row();
            });
            let n = contours.len();
            ui.label(crate::i18n::trf(
                "{points} in {contours}",
                &[
                    ("points", &crate::i18n::trn(points as u64, "{n} point", "{n} points")),
                    ("contours", &crate::i18n::trn(n as u64, "{n} contour", "{n} contours")),
                ],
            ));
            ui.horizontal(|ui| {
                ok = ui.button(tl!("OK")).clicked();
                cancel = ui.button(tl!("Cancel")).clicked();
                if ui.button(tl!("Defaults")).clicked() {
                    *o = firecraft_raster::trace::TraceOptions::default();
                }
            });
        });
    ok |= ctx.input(|i| i.key_pressed(egui::Key::Enter));
    cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if ok {
        let Some(mut dl) = app.dialogs.marquee_path.take() else { return };
        let contours = dl.contours();
        app.session.options.trace = dl.opts;
        let options = app.session.options.clone();
        if let Some(d) = app.session.docs.iter_mut().find(|d| d.id == dl.doc) {
            d.add_marquee_path(contours.as_ref().clone(), &options);
        }
    } else if cancel {
        app.dialogs.marquee_path = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, Pos2, Rect, vec2};

    /// The marquee dialogs' number box, through `frames` of events: the number after each, and
    /// where the box is.
    fn amounts(value: &mut u32, frames: Vec<Vec<Event>>) -> (Vec<u32>, Rect) {
        let ctx = egui::Context::default();
        let mut place = Rect::NOTHING;
        let mut seen = Vec::new();
        for (i, events) in frames.into_iter().enumerate() {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 200.0))),
                time: Some(i as f64 * 0.1),
                events,
                ..Default::default()
            };
            // With a widget above and below, which the arrow keys could go to.
            let mut out = ctx.run_ui(input, |ui| {
                let _ = ui.button("above");
                place = amount_box(ui, value, 1..=250).rect;
                let _ = ui.button("below");
            });
            out.textures_delta.clear();
            seen.push(*value);
        }
        (seen, place)
    }

    fn typed(text: &str) -> Vec<Event> {
        vec![Event::Text(text.to_owned())]
    }

    fn key(key: Key) -> Vec<Event> {
        vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]
    }

    #[test]
    fn a_marquee_amount_is_typed_without_a_click() {
        let (seen, _) = amounts(&mut 10, vec![vec![], typed("2"), typed("4"), vec![]]);
        assert_eq!(seen, [10, 2, 24, 24]);
        let (seen, _) = amounts(&mut 10, vec![vec![], typed("12"), typed("5"), key(Key::Backspace), vec![]]);
        assert_eq!(seen, [10, 12, 125, 12, 12]);
        // Letters are nothing to it.
        let (seen, _) = amounts(&mut 10, vec![vec![], typed("v"), vec![]]);
        assert_eq!(seen, [10, 10, 10]);
        let (seen, _) = amounts(&mut 10, vec![vec![], key(Key::ArrowUp), vec![], key(Key::ArrowDown), key(Key::ArrowDown)]);
        assert_eq!(seen, [10, 11, 11, 10, 9]);
        // Also once something is typed (egui keeps arrow keys in a box from its second frame on).
        let up = || key(Key::ArrowUp);
        let (seen, _) = amounts(&mut 10, vec![vec![], typed("7"), vec![], up(), up(), key(Key::ArrowDown)]);
        assert_eq!(seen, [10, 7, 7, 8, 9, 8]);
        let (seen, _) = amounts(&mut 1, vec![vec![], key(Key::ArrowDown), vec![]]);
        assert_eq!(seen, [1, 1, 1]);
    }

    #[test]
    fn a_marquee_amount_is_dragged() {
        let (_, place) = amounts(&mut 10, vec![vec![], vec![]]);
        let at = place.center();
        let button = |pos: Pos2, pressed: bool| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let to = |dx: f32| vec![Event::PointerMoved(at + vec2(dx, 0.0))];
        let frames = vec![vec![], to(0.0), vec![button(at, true)], to(20.0), to(40.0), to(-300.0), vec![button(at - vec2(300.0, 0.0), false)]];
        let (seen, _) = amounts(&mut 10, frames);
        assert!(seen[3] > 10 && seen[4] > seen[3], "{seen:?}");
        assert_eq!((seen[5], seen[6]), (1, 1), "no less than 1");
    }
}
