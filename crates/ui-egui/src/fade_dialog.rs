//! Commands > Creative > Fade Image's dialog (Auto Vector Mask in Fireworks CS6): the eight fades
//! as pictures, shown on the canvas as they are chosen (CS6's Preview). The pictures are drawn
//! here from shapes: a small landscape, faded by the mask the command makes.

use egui::{Color32, Rect, Sense, vec2};
use firecraft_engine::{DocState, ElementRef, Fade};

use crate::FireCraftApp;

/// A picture's side, and the frame and gap around it, in points.
const SIDE: f32 = 56.0;
const FRAME: f32 = 3.0;
/// The space between the squares.
const GAP: f32 = 4.0;

#[derive(Clone)]
pub struct FadeDialog {
    doc: u64,
    target: ElementRef,
    /// What was selected when it opened (Cancel selects it again).
    selection: Vec<ElementRef>,
    /// The tool settings then: selecting the mask puts its fill and stroke in the Tools panel,
    /// and Cancel takes them out again.
    options: firecraft_engine::ToolOptions,
    /// The object already has a mask, which the fade replaces.
    replaces: bool,
    fade: Fade,
    preview: bool,
    started: bool,
    /// The pictures, drawn for this many pixels a side.
    pictures: Option<(usize, Vec<egui::TextureHandle>)>,
}

impl std::fmt::Debug for FadeDialog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Without the pictures (texture handles).
        f.debug_struct("FadeDialog").field("target", &self.target).field("fade", &self.fade).finish_non_exhaustive()
    }
}

impl FadeDialog {
    /// The dialog for `d`'s selected object, starting from the last choice.
    pub fn open(d: &DocState, options: firecraft_engine::ToolOptions) -> Option<Box<Self>> {
        let target = d.fade_target()?;
        Some(Box::new(Self {
            doc: d.id,
            target,
            selection: d.selection.clone(),
            replaces: d.mask_settings(target).is_some(),
            fade: options.fade,
            options,
            preview: true,
            started: false,
            pictures: None,
        }))
    }
}

fn name(fade: Fade) -> &'static str {
    match fade {
        Fade::Left => tl!("The left side fades out"),
        Fade::Right => tl!("The right side fades out"),
        Fade::Top => tl!("The top fades out"),
        Fade::Bottom => tl!("The bottom fades out"),
        Fade::Radial => tl!("Fades out from the center in a circle"),
        Fade::Ellipse => tl!("Fades out from the center in an ellipse"),
        Fade::Rectangle => tl!("Fades out from the center in a rectangle"),
        Fade::Waves => tl!("Fades out in waves"),
    }
}

/// The landscape's color at (x, y), each 0 to 1: a sun in the sky over two hills.
fn landscape(x: f32, y: f32) -> [f32; 3] {
    let near = 0.74 + 0.10 * (x * 5.0 + 0.6).sin();
    let far = 0.58 + 0.12 * (x * 4.0 + 2.6).sin();
    if y > near {
        [38.0, 110.0, 62.0]
    } else if y > far {
        [78.0, 152.0, 84.0]
    } else if (x - 0.70).hypot(y - 0.24) < 0.13 {
        [255.0, 205.0, 70.0]
    } else {
        [40.0 + 70.0 * y, 110.0 + 80.0 * y, 205.0 + 30.0 * y]
    }
}

/// `fade`'s picture, `n` pixels a side: the landscape through the mask, over a checkerboard.
fn picture(fade: Fade, n: usize) -> egui::ColorImage {
    let g = fade.gradient((0.0, 0.0, n as f64, n as f64));
    let cell = (n / 8).max(1);
    let mut pixels = Vec::with_capacity(n * n);
    for y in 0..n {
        for x in 0..n {
            let shown = f32::from(g.color_at(x as f64, y as f64).r) / 255.0;
            let under = if (x / cell + y / cell).is_multiple_of(2) { 255.0 } else { 204.0 };
            let c = landscape(x as f32 / n as f32, y as f32 / n as f32).map(|v| (v * shown + under * (1.0 - shown)) as u8);
            pixels.push(Color32::from_rgb(c[0], c[1], c[2]));
        }
    }
    egui::ColorImage::new([n, n], pixels)
}

pub fn show(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(mut dl) = app.dialogs.fade.take() else { return };
    let Some(d) = app.session.docs.iter_mut().find(|d| d.id == dl.doc) else { return };
    let mut changed = !dl.started;
    if !dl.started {
        dl.started = true;
        d.begin_live_edit(tm!("Fade Image"));
    } else if !d.in_live_edit() {
        // Another edit ended the preview (and kept it, as its own undo step).
        return;
    }
    let n = (SIDE * ctx.pixels_per_point()).round().clamp(16.0, 512.0) as usize;
    if dl.pictures.as_ref().is_none_or(|p| p.0 != n) {
        let load = |f: Fade| ctx.load_texture(format!("fade_{}", f.key()), picture(f, n), egui::TextureOptions::LINEAR);
        dl.pictures = Some((n, Fade::ALL.into_iter().map(load).collect()));
    }
    let (mut ok, mut cancel) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
    let mut open = true;
    // Movable, and beside the center at first, so it can be kept off the object; as wide as the
    // squares (egui's windows are wider by default; a min or max width leaves the title bar
    // narrower than the window).
    let width = 4.0 * (SIDE + 2.0 * FRAME) + 3.0 * GAP;
    egui::Window::new(tl!("Fade Image"))
        .default_width(width)
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center() + vec2(220.0, 0.0))
        .show(ctx, |ui| {
            let pictures = dl.pictures.iter().flat_map(|p| &p.1);
            egui::Grid::new("fades").spacing(vec2(GAP, GAP)).show(ui, |ui| {
                for (i, (fade, picture)) in Fade::ALL.into_iter().zip(pictures).enumerate() {
                    let (r, resp) = ui.allocate_exact_size(egui::Vec2::splat(SIDE + 2.0 * FRAME), Sense::click());
                    let resp = resp.on_hover_text(name(fade));
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name(fade)));
                    if resp.clicked() && dl.fade != fade {
                        dl.fade = fade;
                        changed = true;
                    }
                    ok |= resp.double_clicked();
                    if dl.fade == fade {
                        ui.painter().rect_filled(r, 3.0, crate::theme::pal().select);
                    } else if resp.hovered() || resp.has_focus() {
                        ui.painter().rect_filled(r, 3.0, crate::theme::pal().border);
                    }
                    let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    ui.painter().image(picture.id(), r.shrink(FRAME), uv, Color32::WHITE);
                    if i == 3 {
                        ui.end_row();
                    }
                }
            });
            if dl.replaces {
                ui.weak(tl!("Replaces the object's mask."));
            }
            ui.horizontal(|ui| {
                changed |= ui.checkbox(&mut dl.preview, tl!("Preview")).changed();
                ok |= ui.button(tl!("OK")).clicked();
                cancel |= ui.button(tl!("Cancel")).clicked();
            });
        });
    cancel |= !open;
    if cancel {
        d.cancel_live_edit();
        d.selection = dl.selection;
        app.session.options = dl.options;
    } else if ok {
        d.preview_fade(dl.target, Some(dl.fade), &dl.options);
        d.commit_live_edit();
        app.session.options.fade = dl.fade;
    } else {
        if changed {
            d.preview_fade(dl.target, dl.preview.then_some(dl.fade), &dl.options);
        }
        app.dialogs.fade = Some(dl);
    }
}
