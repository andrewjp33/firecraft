//! Gradient fills in the interface: the ramp swatch, Fireworks' Edit Gradient pop-up and the fill
//! handles on the canvas (docs/behavior/gradients.md).

use egui::{Color32, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};
use firecraft_engine::{
    DocState, GRADIENT_FILLS, GRADIENT_PRESETS, PATTERN, WEB_DITHER, opaque_ramp, preset_colors, preset_name,
};
use firecraft_raster::Rgba;
use firecraft_raster::gradient::{Gradient, GradientKind};

use crate::{FireCraftApp, Viewport};
use crate::cursors::{Cur, CursorStyle};
use crate::fill_ui::{FillPick, fill_options};
use crate::fpui::color_picker::{self as cp, ColorChoice, Footer};

/// What the pop-up edits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// The selected objects' gradient.
    Selection,
    /// The gradient new objects get.
    ToolFill,
    /// The Gradient tool's.
    GradientTool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Stop {
    /// In the opacity row above the ramp (else the colour row below it).
    opacity: bool,
    index: usize,
}

/// The gradient pop-up, while open.
pub struct Popup {
    target: Target,
    at: Pos2,
    selected: Option<Stop>,
    dragging: Option<Stop>,
    /// The colour stop whose colour picker is open.
    picker: Option<usize>,
    /// The selection's live edit holds a change.
    changed: bool,
}

/// Size of the pop-up's contents (FirePixel's layout, with Fireworks MX's Preset row).
const POPUP_SIZE: egui::Vec2 = vec2(200.0, 156.0);

/// How far past the stops' area a stop must be dragged to be removed.
const STOP_TEAR_OFF: f32 = 24.0;

/// The ramp, over a checkerboard where it's transparent. A single mesh, so it stays smooth at
/// fractional display scales (rectangles a point wide leave seams there).
pub(crate) fn paint_ramp(painter: &egui::Painter, r: Rect, g: &Gradient) {
    let square = 5.0;
    let (cols, rows) = (
        (r.width() / square).ceil() as i32,
        (r.height() / square).ceil() as i32,
    );
    painter.rect_filled(r, 0.0, Color32::WHITE);
    for y in 0..rows {
        for x in 0..cols {
            if (x + y) % 2 == 1 {
                let c = Rect::from_min_size(
                    r.min + vec2(x as f32 * square, y as f32 * square),
                    vec2(square, square),
                )
                .intersect(r);
                painter.rect_filled(c, 0.0, Color32::from_gray(204));
            }
        }
    }
    let n = r.width().ceil().max(1.0) as u32;
    let mut mesh = egui::Mesh::default();
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let c = g.color_on_ramp(t);
        let col = Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a);
        let x = r.left() + t * r.width();
        mesh.colored_vertex(pos2(x, r.top()), col);
        mesh.colored_vertex(pos2(x, r.bottom()), col);
        if i > 0 {
            let at = 2 * i;
            mesh.add_triangle(at - 2, at - 1, at);
            mesh.add_triangle(at - 1, at, at + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.rect_stroke(
        r,
        0.0,
        Stroke::new(1.0, Color32::from_gray(110)),
        egui::StrokeKind::Inside,
    );
}

/// A gradient's colour box.
pub fn swatch(ui: &mut egui::Ui, size: egui::Vec2, g: &Gradient) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    paint_ramp(ui.painter(), r, g);
    resp
}

/// Open the pop-up above `resp`. The selection's edit becomes one History state when it closes.
pub fn open(app: &mut FireCraftApp, target: Target, resp: &egui::Response) {
    open_at(app, target, resp.rect.left_top() - vec2(0.0, 2.0));
}

/// Open the pop-up with its bottom left corner at `at`.
pub fn open_at(app: &mut FireCraftApp, target: Target, at: Pos2) {
    if target == Target::Selection
        && let Some(d) = app.session.active_doc_mut()
    {
        d.begin_live_edit(tm!("Edit Gradient"));
    }
    app.gradient_popup = Some(Popup {
        target,
        at,
        selected: None,
        dragging: None,
        picker: None,
        changed: false,
    });
}

fn current(app: &FireCraftApp, target: Target) -> Option<Gradient> {
    match target {
        Target::Selection => app
            .session
            .active_doc()?
            .selected_gradient()
            .map(|(_, g)| g.clone()),
        Target::ToolFill => app.session.options.fill_gradient.clone(),
        Target::GradientTool => Some(app.session.options.tool_gradient()),
    }
}

/// End the selection's live edit: a History state only if something changed.
fn finish(app: &mut FireCraftApp, state: &Popup) {
    if state.target == Target::Selection
        && let Some(d) = app.session.active_doc_mut()
    {
        if state.changed {
            d.commit_live_edit();
        } else {
            d.discard_live_edit();
        }
    }
}

/// What the pop-up's controls asked for beyond editing the ramp.
#[derive(Default)]
struct Picked {
    fill: Option<FillPick>,
    angle: Option<f64>,
}

/// Draw the pop-up if open; closes on Enter or a click outside it.
pub fn popup(app: &mut FireCraftApp, ctx: &egui::Context) {
    let Some(mut state) = app.gradient_popup.take() else {
        return;
    };
    let Some(mut g) = current(app, state.target) else {
        finish(app, &state);
        return;
    };
    let before = g.clone();
    let angle = (state.target == Target::Selection)
        .then(|| app.session.active_doc().and_then(DocState::fill_angle))
        .flatten();
    let mut picked = Picked::default();
    let shown = egui::Area::new(egui::Id::unique("edit_gradient"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(state.at)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| editor(ui, &mut g, &mut state, angle, &mut picked))
        });
    if g != before {
        let (colors, opacity) = (g.colors.clone(), g.opacity.clone());
        match state.target {
            Target::Selection => {
                if let Some(d) = app.session.active_doc_mut() {
                    d.edit_gradient(tm!("Edit Gradient"), true, |x| {
                        x.colors.clone_from(&colors);
                        x.opacity.clone_from(&opacity);
                    });
                }
                state.changed = true;
            }
            Target::ToolFill => app.session.options.fill_gradient = Some(g),
            // The Gradient tool's is the tools' fill gradient.
            Target::GradientTool => {
                let o = &mut app.session.options;
                o.fill_for_gradient_tool();
                o.fill_gradient = Some(g);
            }
        }
    }
    if let Some(a) = picked.angle
        && let Some(d) = app.session.active_doc_mut()
    {
        d.set_fill_angle(a, true);
        state.changed = true;
    }
    if let Some(pick) = picked.fill {
        match pick {
            FillPick::Category(c) if GradientKind::from_category(c).is_some() => {
                if state.target == Target::GradientTool {
                    let o = &mut app.session.options;
                    o.gradient_category = c.to_owned();
                    o.set_fill_category(c);
                } else {
                    finish(app, &state);
                    crate::fill_ui::choose(app, state.target, pick);
                    if state.target == Target::Selection
                        && let Some(d) = app.session.active_doc_mut()
                    {
                        d.begin_live_edit(tm!("Edit Gradient"));
                    }
                    state.changed = false;
                }
            }
            // Not a gradient any more: the pop-up of the new kind of fill, if it has one.
            _ => {
                finish(app, &state);
                crate::fill_ui::choose(app, state.target, pick);
                if matches!(pick, FillPick::Category(PATTERN | WEB_DITHER)) {
                    crate::fill_ui::open_window(app, state.target, state.at);
                } else if matches!(pick, FillPick::Category("fc_Solid")) {
                    crate::fill_ui::open_solid(app, ctx);
                }
                return;
            }
        }
    }
    let area = shown.response.rect;
    let (pressed, at, enter) = ctx.input(|i| {
        (
            i.pointer.any_pressed(),
            i.pointer.interact_pos(),
            i.key_pressed(egui::Key::Enter),
        )
    });
    // The colour picker and the lists are pop-ups of their own, outside this one's area.
    let outside = pressed
        && at.is_some_and(|p| !area.contains(p))
        && !cp::any_open(ctx)
        && !egui::Popup::is_any_open(ctx);
    if enter || outside {
        finish(app, &state);
    } else {
        app.gradient_popup = Some(state);
    }
}

/// Put a stop at `pos`, keeping the list sorted: its new index.
fn reposition<T: Copy>(list: &mut Vec<(f32, T)>, i: usize, pos: f32) -> usize {
    if i >= list.len() {
        return i;
    }
    let value = list.remove(i).1;
    let at = list.partition_point(|s| s.0 <= pos);
    list.insert(at, (pos, value));
    at
}

/// Controls placed at a fixed spot of the pop-up.
fn place(ui: &mut egui::Ui, r: Rect, add: impl FnOnce(&mut egui::Ui)) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(r), add);
}

/// The pop-up's contents (FirePixel's gradient pop-up: kind, ramp with opacity stops above and
/// colour stops below, Reverse and angle; Fireworks MX's Preset list).
fn editor(ui: &mut egui::Ui, g: &mut Gradient, state: &mut Popup, angle: Option<f64>, picked: &mut Picked) {
    if g.opacity.is_empty() {
        g.opacity = opaque_ramp();
    }
    let (all, _) = ui.allocate_exact_size(POPUP_SIZE, Sense::hover());
    let o = all.min;
    let id = ui.scope_id().with("gradient_editor");
    let kind = GRADIENT_FILLS
        .iter()
        .find(|(c, _)| GradientKind::from_category(c) == Some(g.kind))
        .map_or(tm!("Linear"), |(_, l)| l);
    place(ui, Rect::from_min_size(o, vec2(POPUP_SIZE.x, 20.0)), |ui| {
        ui.horizontal(|ui| {
            ui.label(tl!("Fill:"));
            let only_gradients = state.target == Target::GradientTool;
            picked.fill = fill_options(ui, "gradient_kind", kind, only_gradients);
        });
    });

    let bar = Rect::from_min_max(o + vec2(16.0, 40.0), o + vec2(192.0, 74.0));
    let area = Rect::from_min_max(
        pos2(bar.left() - 8.0, o.y + 26.0),
        pos2(bar.right() + 8.0, o.y + 90.0),
    );
    let resp = ui.interact(area, id.with("bar"), Sense::click_and_drag());
    paint_ramp(ui.painter(), bar, g);
    let stop_rect = |opacity: bool, p: f32| {
        let x = bar.left() + p.clamp(0.0, 1.0) * bar.width();
        let y = if opacity {
            bar.top() - 7.0
        } else {
            bar.bottom() + 7.0
        };
        Rect::from_center_size(pos2(x, y), vec2(9.0, 11.0))
    };
    let pointer = resp.interact_pointer_pos();
    let torn = |opacity: bool, at: Option<Pos2>| {
        at.is_some_and(|p| {
            if opacity {
                p.y < area.top() - STOP_TEAR_OFF
            } else {
                p.y > area.bottom() + STOP_TEAR_OFF
            }
        })
    };

    // The stops.
    let focus = Color32::from_rgb(0x33, 0x99, 0xff);
    let paint_stop = |stop: Stop, p: f32, fill: Color32, count: usize| {
        if state.dragging == Some(stop) && torn(stop.opacity, pointer) && count > 2 {
            return;
        }
        let r = stop_rect(stop.opacity, p);
        ui.painter().rect_filled(r, 1.0, fill);
        let selected = state.selected == Some(stop);
        ui.painter().rect_stroke(
            r,
            1.0,
            if selected {
                Stroke::new(2.0, focus)
            } else {
                Stroke::new(1.0, Color32::from_gray(60))
            },
            egui::StrokeKind::Inside,
        );
    };
    let count = g.opacity.len();
    for (index, (p, a)) in g.opacity.iter().enumerate() {
        paint_stop(
            Stop { opacity: true, index },
            *p,
            Color32::from_gray(255 - a),
            count,
        );
    }
    let count = g.colors.len();
    for (index, (p, c)) in g.colors.iter().enumerate() {
        let fill = Color32::from_rgb(c.r, c.g, c.b);
        paint_stop(
            Stop {
                opacity: false,
                index,
            },
            *p,
            fill,
            count,
        );
    }

    // Presses: judged where the press happened, as the pointer has moved on by the drag's start.
    let mut open_picker_at = None;
    let origin = if resp.drag_started() {
        ui.ctx().input(|i| i.pointer.press_origin()).or(pointer)
    } else {
        pointer
    };
    if (resp.drag_started() || resp.clicked())
        && let Some(pp) = origin
    {
        let hit_opacity = g
            .opacity
            .iter()
            .position(|(p, _)| stop_rect(true, *p).expand(2.0).contains(pp))
            .map(|index| Stop { opacity: true, index });
        let hit_color = g
            .colors
            .iter()
            .position(|(p, _)| stop_rect(false, *p).expand(2.0).contains(pp))
            .map(|index| Stop {
                opacity: false,
                index,
            });
        match hit_opacity.or(hit_color) {
            Some(stop) => {
                state.selected = Some(stop);
                if resp.drag_started() {
                    state.dragging = Some(stop);
                } else if !stop.opacity {
                    // A click on a colour stop opens its colour picker.
                    state.picker = Some(stop.index);
                    open_picker_at = Some(pp.x);
                }
            }
            None if resp.clicked() => {
                let pos = ((pp.x - bar.left()) / bar.width()).clamp(0.0, 1.0);
                if pp.y < bar.top() {
                    let a = g.color_on_ramp(pos).a;
                    let at = g.opacity.partition_point(|s| s.0 <= pos);
                    g.opacity.insert(at, (pos, a));
                    state.selected = Some(Stop {
                        opacity: true,
                        index: at,
                    });
                } else {
                    let c = Rgba {
                        a: 255,
                        ..colour_only(g).color_on_ramp(pos)
                    };
                    let at = g.colors.partition_point(|s| s.0 <= pos);
                    g.colors.insert(at, (pos, c));
                    state.selected = Some(Stop {
                        opacity: false,
                        index: at,
                    });
                }
            }
            None => {}
        }
    }
    if let (Some(stop), Some(pp)) = (state.dragging, pointer)
        && resp.dragged()
    {
        let pos = ((pp.x - bar.left()) / bar.width()).clamp(0.0, 1.0);
        let index = if stop.opacity {
            reposition(&mut g.opacity, stop.index, pos)
        } else {
            reposition(&mut g.colors, stop.index, pos)
        };
        let moved = Stop { index, ..stop };
        state.dragging = Some(moved);
        state.selected = Some(moved);
    }
    if resp.drag_stopped()
        && let Some(stop) = state.dragging.take()
    {
        // Dragged out of the pop-up: removed (two stops always stay).
        if torn(stop.opacity, ui.ctx().input(|i| i.pointer.latest_pos())) {
            if stop.opacity && g.opacity.len() > 2 && stop.index < g.opacity.len() {
                g.opacity.remove(stop.index);
                state.selected = None;
            } else if !stop.opacity && g.colors.len() > 2 && stop.index < g.colors.len() {
                g.colors.remove(stop.index);
                state.selected = None;
            }
        }
    }

    // The colour wheel beside the colour stops: the system picker for the selected stop.
    let wheel = Rect::from_min_size(o + vec2(0.0, 75.0), vec2(11.0, 11.0));
    let wheel_resp = ui.interact(wheel, id.with("wheel"), Sense::click());
    cp::paint_wheel(ui.painter(), wheel.center(), 4.5);
    if wheel_resp.clicked() && !g.colors.is_empty() {
        let index = match state.selected {
            Some(Stop {
                opacity: false,
                index,
            }) if index < g.colors.len() => index,
            _ => 0,
        };
        state.selected = Some(Stop {
            opacity: false,
            index,
        });
        state.picker = Some(index);
        open_picker_at = g.colors.get(index).map(|s| stop_rect(false, s.0).center().x);
        cp::request_wheel(ui.ctx(), id.with(("stop-color", index)));
    }
    if let Some(index) = state.picker {
        let anchor = g.colors.get(index).map_or(bar, |s| stop_rect(false, s.0));
        let swatch = id.with(("stop-color", index));
        let color = g.colors.get(index).map(|s| cp::to_argb(s.1));
        match cp::show(
            ui,
            swatch,
            anchor,
            open_picker_at,
            &|_| None,
            color,
            Footer::Plain,
        ) {
            Some(ColorChoice::Color(c)) => {
                if let Some(s) = g.colors.get_mut(index) {
                    s.1 = Rgba {
                        a: 255,
                        ..cp::to_rgba(c)
                    };
                }
                state.picker = None;
            }
            Some(_) => state.picker = None,
            None if open_picker_at.is_none() && !egui::Popup::is_id_open(ui.ctx(), cp::popup_id(swatch)) => {
                state.picker = None;
            }
            None => {}
        }
    }

    // The last stop chosen, if an opacity one: its opacity (the row's space is kept otherwise).
    if let Some(Stop { opacity: true, index }) = state.selected
        && index < g.opacity.len()
    {
        place(
            ui,
            Rect::from_min_size(o + vec2(16.0, 90.0), vec2(176.0, 18.0)),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(tl!("Opacity:"));
                    let mut pct = g
                        .opacity
                        .get(index)
                        .map_or(100.0, |s| (f32::from(s.1) / 255.0 * 100.0).round());
                    let field = egui::DragValue::new(&mut pct)
                        .range(0.0..=100.0)
                        .max_decimals(0)
                        .suffix("%");
                    if ui.add(field).changed()
                        && let Some(s) = g.opacity.get_mut(index)
                    {
                        s.1 = (pct / 100.0 * 255.0).round() as u8;
                    }
                });
            },
        );
    }

    lower_controls(ui, g, state, o, angle, picked);
}

/// The Preset list, Reverse and the angle.
fn lower_controls(
    ui: &mut egui::Ui,
    g: &mut Gradient,
    state: &mut Popup,
    o: Pos2,
    angle: Option<f64>,
    picked: &mut Picked,
) {
    // Fireworks MX's presets: the name shows while the stops still are that preset.
    place(
        ui,
        Rect::from_min_size(o + vec2(0.0, 110.0), vec2(POPUP_SIZE.x, 20.0)),
        |ui| {
            ui.horizontal(|ui| {
                ui.label(tl!("Preset:"));
                let shown = preset_name(g);
                crate::theme::combo("gradient_preset")
                    .width(150.0)
                    .height(400.0)
                    .selected_text(shown.map_or("", crate::i18n::tr_any))
                    .show_ui(ui, |ui| {
                        for (name, stops) in GRADIENT_PRESETS {
                            if ui.selectable_label(shown == Some(name), crate::i18n::tr_any(name)).clicked() {
                                g.colors = preset_colors(stops);
                                g.opacity = opaque_ramp();
                                state.selected = None;
                            }
                        }
                    });
            });
        },
    );

    // Reverse and the angle.
    let row = o.y + POPUP_SIZE.y - 20.0;
    let reverse = Rect::from_min_size(pos2(o.x, row), vec2(64.0, 20.0));
    if ui.put(reverse, egui::Button::new(tl!("Reverse"))).clicked() {
        reverse_stops(&mut g.colors);
        reverse_stops(&mut g.opacity);
        state.selected = None;
    }
    place(
        ui,
        Rect::from_min_size(pos2(o.x + 120.0, row), vec2(80.0, 20.0)),
        |ui| {
            ui.add_enabled_ui(angle.is_some(), |ui| {
                ui.horizontal(|ui| {
                    ui.label(tl!("Angle:"));
                    let mut value = angle.unwrap_or(0.0).round();
                    let field = egui::DragValue::new(&mut value)
                        .range(0.0..=360.0)
                        .max_decimals(0)
                        .suffix("\u{b0}");
                    if ui.add(field).changed() {
                        picked.angle = Some(value.rem_euclid(360.0));
                    }
                });
            });
        },
    );
}

/// Mirror a ramp's stops.
fn reverse_stops<T: Copy>(stops: &mut [(f32, T)]) {
    stops.reverse();
    for s in stops {
        s.0 = 1.0 - s.0;
    }
}

/// `g` without its opacity ramp.
fn colour_only(g: &Gradient) -> Gradient {
    Gradient {
        opacity: Vec::new(),
        ..g.clone()
    }
}

// ---- Handles on the canvas -------------------------------------------------------------------

type Pt = (f64, f64);

/// Screen distance within which a handle is hit.
const HIT: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Grip {
    /// The round handle: the whole fill moves.
    Move,
    End,
    Side,
    /// A connecting line (`true`: the one to the side handle): rotates about the round handle.
    Rotate(bool),
}

/// A fill handle being dragged.
pub struct FillDrag {
    doc: u64,
    grip: Grip,
    press: Pt,
    orig: Trio,
    /// The handles as last shown.
    last: Trio,
    /// Shift's hold on a square handle's direction, taken when Shift went down.
    lock: Option<Lock>,
    moved: bool,
}

/// The round, end and side handles.
type Trio = (Pt, Pt, Pt);

/// Shift on a square handle: the direction it keeps from the round handle (a unit vector at a
/// multiple of 45 degrees), its length along it and where the other square handle was when
/// Shift went down.
#[derive(Clone, Copy, Debug)]
struct Lock {
    dir: Pt,
    len: f64,
    other: Pt,
}

/// The Gradient tool's drag from `a` to `b` with Shift (Fireworks MX, measured): horizontal
/// or vertical unless the smaller part is at least tan 21 degrees of the larger (100 by 38
/// stays straight, 100 by 39 doesn't), then 45 degrees with both parts as long as the larger.
pub(crate) fn constrained(a: Pt, b: Pt) -> Pt {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (ax, ay) = (dx.abs(), dy.abs());
    let (major, minor) = (ax.max(ay), ax.min(ay));
    if minor < major * 21f64.to_radians().tan() {
        if ax >= ay {
            (b.0, a.1)
        } else {
            (a.0, b.1)
        }
    } else {
        (a.0 + major.copysign(dx), a.1 + major.copysign(dy))
    }
}

/// The unit vector at the multiple of 45 degrees nearest `v`'s direction.
fn nearest_45(v: Pt) -> Pt {
    use std::f64::consts::{FRAC_1_SQRT_2 as R, FRAC_PI_4};
    const DIRS: [Pt; 8] = [
        (1.0, 0.0),
        (R, R),
        (0.0, 1.0),
        (-R, R),
        (-1.0, 0.0),
        (-R, -R),
        (0.0, -1.0),
        (R, -R),
    ];
    let k = (v.1.atan2(v.0) / FRAC_PI_4).round().rem_euclid(8.0) as usize;
    DIRS.get(k % 8).copied().unwrap_or((1.0, 0.0))
}

/// The round handle's snap points in the shape's box (x, y, w, h): corners, side middles and
/// the center, as the transform tools' pivot.
const ANCHORS: [Pt; 9] = [
    (0.0, 0.0),
    (0.5, 0.0),
    (1.0, 0.0),
    (1.0, 0.5),
    (1.0, 1.0),
    (0.5, 1.0),
    (0.0, 1.0),
    (0.0, 0.5),
    (0.5, 0.5),
];

/// `p` on the nearest of the box's snap points within `reach`, else where it is.
fn anchored(p: Pt, bounds: Option<(f64, f64, f64, f64)>, reach: f64) -> Pt {
    let Some((x, y, w, h)) = bounds else {
        return p;
    };
    ANCHORS
        .iter()
        .map(|&(u, v)| (x + u * w, y + v * h))
        .map(|a| (a, (a.0 - p.0).hypot(a.1 - p.1)))
        .filter(|&(_, dist)| dist <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(p, |(a, _)| a)
}

impl FillDrag {
    fn new(doc: u64, grip: Grip, press: Pt, orig: Trio) -> Self {
        Self {
            doc,
            grip,
            press,
            orig,
            last: orig,
            lock: None,
            moved: false,
        }
    }

    /// The handles with the pointer at `cur` (FireCraft's own where it says so; Fireworks MX
    /// constrains the drag with Shift instead):
    /// - the round handle snaps to the corners, side middles and center of `bounds` (the shape)
    ///   within `reach`, as the transform tools' pivot; `precise` (Ctrl) goes anywhere;
    /// - a square handle goes where it's dragged; with Shift it keeps the multiple of 45 degrees
    ///   nearest its direction when Shift went down and only changes length, the other square
    ///   handle keeping its direction and growing in proportion; released, it's free again
    ///   until Shift picks the nearest direction anew;
    /// - a line turns the fill about the round handle; Shift: in 45 degree steps from
    ///   horizontal.
    fn update(
        &mut self,
        cur: Pt,
        shift: bool,
        precise: bool,
        bounds: Option<(f64, f64, f64, f64)>,
        reach: f64,
    ) -> Trio {
        let (start, end, side) = self.orig;
        let moved = |p: Pt| (p.0 + cur.0 - self.press.0, p.1 + cur.1 - self.press.1);
        let out = match self.grip {
            Grip::Move => {
                let to = if precise { moved(start) } else { anchored(moved(start), bounds, reach) };
                let by = |p: Pt| (p.0 + to.0 - start.0, p.1 + to.1 - start.1);
                (to, by(end), by(side))
            }
            Grip::End | Grip::Side => {
                let on_side = self.grip == Grip::Side;
                let free = moved(if on_side { side } else { end });
                let (was, other) = if on_side {
                    (self.last.2, self.last.1)
                } else {
                    (self.last.1, self.last.2)
                };
                let (handle, other) = if shift {
                    self.locked(start, was, free, other)
                } else {
                    self.lock = None;
                    (free, other)
                };
                if on_side { (start, other, handle) } else { (start, handle, other) }
            }
            Grip::Rotate(on_side) => {
                let (ox, oy) = start;
                let (press, line) = (self.press, if on_side { side } else { end });
                let mut angle = (cur.1 - oy).atan2(cur.0 - ox) - (press.1 - oy).atan2(press.0 - ox);
                if shift && line != start {
                    let was = (line.1 - oy).atan2(line.0 - ox);
                    let step = std::f64::consts::FRAC_PI_4;
                    angle = ((was + angle) / step).round() * step - was;
                }
                let (sin, cos) = angle.sin_cos();
                let turn = |p: Pt| {
                    let (x, y) = (p.0 - ox, p.1 - oy);
                    (ox + x * cos - y * sin, oy + x * sin + y * cos)
                };
                (start, turn(end), turn(side))
            }
        };
        self.last = out;
        out
    }

    /// A square handle (shown at `was`) dragged to `free` with Shift, and the other square
    /// handle (shown at `other`), about the round handle at `start`.
    fn locked(&mut self, start: Pt, was: Pt, free: Pt, other: Pt) -> (Pt, Pt) {
        let rel = |p: Pt| (p.0 - start.0, p.1 - start.1);
        if was == start && self.lock.is_none() {
            return (free, other);
        }
        let along = |p: Pt, dir: Pt| p.0 * dir.0 + p.1 * dir.1;
        let lock = *self.lock.get_or_insert_with(|| {
            let dir = nearest_45(rel(was));
            Lock {
                dir,
                // Within 22.5 degrees of `dir`, so never 0.
                len: along(rel(was), dir),
                other,
            }
        });
        let len = along(rel(free), lock.dir);
        let handle = (start.0 + lock.dir.0 * len, start.1 + lock.dir.1 * len);
        // The other keeps its line and grows as much (past the round handle, it flips).
        let (k, o) = (len / lock.len, rel(lock.other));
        (handle, (start.0 + o.0 * k, start.1 + o.1 * k))
    }
}

fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let d = b - a;
    let t = if d.length_sq() > 0.0 {
        ((p - a).dot(d) / d.length_sq()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (a + d * t).distance(p)
}

/// The selected gradient's or pattern's handles: shows them and takes presses on them. `true` while they have
/// the mouse (the tool underneath then does nothing).
/// Which part of a fill's handles (at `start`, `end` and `side` on screen) is under `s`.
fn grip_under(s: Pos2, [start, end, side]: [Pos2; 3], uses_side: bool) -> Option<Grip> {
    if s.distance(start) <= HIT {
        Some(Grip::Move)
    } else if s.distance(end) <= HIT {
        Some(Grip::End)
    } else if uses_side && s.distance(side) <= HIT {
        Some(Grip::Side)
    } else if distance_to_segment(s, start, end) <= 3.0 {
        Some(Grip::Rotate(false))
    } else if uses_side && distance_to_segment(s, start, side) <= 3.0 {
        Some(Grip::Rotate(true))
    } else {
        None
    }
}

/// Whether the screen point `s` is over the selected object's fill handles.
pub fn over_handle(d: &DocState, s: Pos2, vp: Viewport) -> bool {
    d.selection.len() == 1
        && d.selected_fill_handles().is_some_and(|h| {
            grip_under(
                s,
                [vp.to_screen(h.start), vp.to_screen(h.end), vp.to_screen(h.side)],
                h.uses_side,
            )
            .is_some()
        })
}

pub fn handles(
    drag: &mut Option<FillDrag>,
    d: &mut DocState,
    painter: &egui::Painter,
    resp: &egui::Response,
    vp: Viewport,
    cursors: CursorStyle,
) -> bool {
    let ctx = resp.ctx.clone();
    // A drag from another document (the active one changed under it) can't continue here.
    if drag.as_ref().is_some_and(|active| active.doc != d.id) {
        *drag = None;
    }
    let single = d.selection.len() == 1;
    let Some(h) = d.selected_fill_handles().filter(|_| single) else {
        if drag.take().is_some() {
            d.discard_live_edit();
        }
        return false;
    };
    let (start, end, side) = (vp.to_screen(h.start), vp.to_screen(h.end), vp.to_screen(h.side));
    let uses_side = h.uses_side;

    let grip_at = |s: Pos2| grip_under(s, [start, end, side], uses_side);

    let (pressed, down, origin_at, now, shift, precise) = ctx.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.press_origin(),
            i.pointer.interact_pos(),
            i.modifiers.shift,
            i.modifiers.ctrl || i.modifiers.command,
        )
    });
    if pressed
        && resp.hovered()
        && drag.is_none()
        && let Some(s) = origin_at.or(now)
    {
        let grip = grip_at(s);
        if let Some(grip) = grip {
            d.begin_live_edit(tm!("Move Fill Handle"));
            *drag = Some(FillDrag::new(d.id, grip, vp.to_doc(s), (h.start, h.end, h.side)));
        }
    }
    let mut busy = false;
    if let Some(active) = drag.as_mut() {
        busy = true;
        if down && let Some(s) = now {
            let cur = vp.to_doc(s);
            if cur != active.press || active.moved {
                active.moved = true;
                // The shape's box, for the round handle's snap points (8 screen points away).
                let bounds = (!precise && active.grip == Grip::Move)
                    .then(|| d.selection_bounds())
                    .flatten();
                let new = active.update(cur, shift, precise, bounds, 8.0 / f64::from(vp.zoom));
                d.set_fill_handles(true, new.0, new.1, new.2);
                ctx.request_repaint();
            }
        }
        if !down {
            if active.moved {
                d.commit_live_edit();
            } else {
                d.discard_live_edit();
            }
            *drag = None;
        }
    }
    // Fireworks MX: a white arrow over a handle, its rotate cursor over a line.
    let grip = drag
        .as_ref()
        .map(|active| active.grip)
        .or_else(|| resp.hover_pos().and_then(grip_at));
    if let Some(grip) = grip {
        let cur = if matches!(grip, Grip::Rotate(_)) {
            Cur::Rotate
        } else {
            Cur::Subselect
        };
        if crate::cursors::set(&ctx, cur, cursors)
            && let Some(at) = now
        {
            crate::transform_tool::paint_rotate_cursor(painter, at);
        }
    }
    // Black lines with a white edge; a white diamond at the start and black squares (Fireworks).
    let line = |a: Pos2, b: Pos2| {
        painter.line_segment([a, b], Stroke::new(3.0, Color32::from_white_alpha(140)));
        painter.line_segment([a, b], Stroke::new(1.0, Color32::BLACK));
    };
    let square = |p: Pos2| {
        let r = Rect::from_center_size(p, vec2(6.0, 6.0));
        painter.rect_filled(r, 0.0, Color32::BLACK);
        painter.rect_stroke(
            r,
            0.0,
            Stroke::new(1.0, Color32::WHITE),
            egui::StrokeKind::Outside,
        );
    };
    line(start, end);
    if uses_side {
        line(start, side);
        square(side);
    }
    square(end);
    let k = 5.0;
    let diamond = vec![
        start + vec2(0.0, -k),
        start + vec2(k, 0.0),
        start + vec2(0.0, k),
        start + vec2(-k, 0.0),
    ];
    painter.add(Shape::convex_polygon(
        diamond,
        Color32::WHITE,
        Stroke::new(1.0, Color32::BLACK),
    ));
    busy
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_engine::new_gradient;
    use firecraft_raster::gradient::GradientKind;

    /// The Ellipse fill the drags were recorded on in Fireworks MX.
    fn trio(g: &Gradient) -> Trio {
        (g.start, g.end, g.side)
    }

    fn ellipse() -> Gradient {
        let mut g = new_gradient(
            GradientKind::Elliptical,
            vec![(0.0, Rgba::BLACK), (1.0, Rgba::WHITE)],
            opaque_ramp(),
            (120.0, 100.0, 160.0, 80.0),
        );
        g.side = (215.0, 85.0);
        g
    }

    #[test]
    fn the_round_handle_moves_the_whole_fill() {
        let g = new_gradient(
            GradientKind::Radial,
            vec![],
            opaque_ramp(),
            (60.0, 80.0, 240.0, 120.0),
        );
        let m = dragged(trio(&g), Grip::Move, (180.0, 140.0), (200.0, 150.0), false);
        assert_eq!((m.0, m.1, m.2), ((200.0, 150.0), (320.0, 150.0), (200.0, 90.0)));
    }

    #[test]
    fn a_square_handle_moves_only_itself() {
        let g = ellipse();
        let m = dragged(trio(&g), Grip::End, (280.0, 140.0), (300.0, 150.0), false);
        assert_eq!((m.0, m.1, m.2), (g.start, (300.0, 150.0), g.side));
        let m = dragged(trio(&g), Grip::Side, g.side, (230.0, 70.0), false);
        assert_eq!((m.0, m.1, m.2), (g.start, g.end, (230.0, 70.0)));
    }

    #[test]
    fn dragging_a_line_rotates_about_the_round_handle() {
        // Recorded in Fireworks MX: 240,140 to 240,175 gave 260.38,192.48 and 247.40,108.33.
        let g = ellipse();
        let m = dragged(trio(&g), Grip::Rotate(false), (240.0, 140.0), (240.0, 175.0), false);
        assert!(
            (m.1.0 - 260.38).abs() < 0.5 && (m.1.1 - 192.48).abs() < 0.5,
            "{:?}",
            m.1
        );
        assert!(
            (m.2.0 - 247.40).abs() < 0.5 && (m.2.1 - 108.33).abs() < 0.5,
            "{:?}",
            m.2
        );
        assert_eq!(m.0, g.start);
    }

    /// One drag from `press` to `cur`, without a shape to snap to.
    fn dragged(t: Trio, grip: Grip, press: Pt, cur: Pt, shift: bool) -> Trio {
        FillDrag::new(0, grip, press, t).update(cur, shift, false, None, 8.0)
    }

    fn near(a: Pt, b: Pt) -> bool {
        (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
    }

    /// A Ripples fill: round handle at 200,150, end 100 to the right, side 50 up.
    fn ripples() -> Trio {
        ((200.0, 150.0), (300.0, 150.0), (200.0, 100.0))
    }

    #[test]
    fn shift_keeps_a_square_handle_on_the_nearest_45_degree_line() {
        // 340,170 is 11 degrees below the line: the handle stays on it and only lengthens; the
        // side handle grows as much.
        let m = dragged(ripples(), Grip::End, (300.0, 150.0), (340.0, 170.0), true);
        assert_eq!(m, ((200.0, 150.0), (340.0, 150.0), (200.0, 80.0)));
        // Shift on a handle at 30 degrees: it goes to 45; the side handle keeps its -60 degrees.
        let at = |r: f64, deg: f64| {
            let (sin, cos) = deg.to_radians().sin_cos();
            (r * cos, r * sin)
        };
        let tilted = ((0.0, 0.0), at(100.0, 30.0), at(50.0, -60.0));
        let mut drag = FillDrag::new(0, Grip::End, tilted.1, tilted);
        let m = drag.update((150.0, 140.0), true, false, None, 8.0);
        assert!(near(m.1, (145.0, 145.0)), "{:?}", m.1);
        // Its length along 45 went from 100 cos 15 to 145 sqrt 2.
        let k = 145.0 * 2f64.sqrt() / (100.0 * 15f64.to_radians().cos());
        assert!(near(m.2, at(50.0 * k, -60.0)), "{:?}", m.2);
    }

    #[test]
    fn shift_on_one_square_handle_keeps_the_others_line() {
        // Both lines on 45 degree directions: dragging one with Shift leaves the other aligned.
        let r = std::f64::consts::FRAC_1_SQRT_2;
        let trio = ((0.0, 0.0), (100.0 * r, 100.0 * r), (60.0 * r, -60.0 * r));
        let mut drag = FillDrag::new(0, Grip::Side, trio.2, trio);
        let m = drag.update((50.0, -20.0), true, false, None, 8.0);
        assert!(near(m.2, (35.0, -35.0)) && near(m.1, (35.0 / 0.6, 35.0 / 0.6)), "{m:?}");
        // Dragged past the round handle, the other flips onto the far side of its line.
        let m = drag.update((-30.0, 30.0), true, false, None, 8.0);
        assert!(near(m.2, (-30.0, 30.0)) && near(m.1, (-50.0, -50.0)), "{m:?}");
    }

    #[test]
    fn releasing_shift_frees_the_handle_and_shift_again_picks_a_new_direction() {
        let mut drag = FillDrag::new(0, Grip::End, (300.0, 150.0), ripples());
        assert_eq!(drag.update((330.0, 170.0), true, false, None, 8.0).1, (330.0, 150.0));
        // Free: under the pointer; the side handle stays where Shift left it.
        let free = drag.update((260.0, 230.0), false, false, None, 8.0);
        assert_eq!(free, ((200.0, 150.0), (260.0, 230.0), (200.0, 85.0)));
        // Shift again at 53 degrees: 45 now, the length along it.
        let m = drag.update((260.0, 230.0), true, false, None, 8.0);
        assert!(near(m.1, (270.0, 220.0)), "{:?}", m.1);
        // It keeps 45 even when the pointer wanders past 67.5 degrees.
        let m = drag.update((210.0, 260.0), true, false, None, 8.0);
        assert!(near(m.1, (260.0, 210.0)), "{:?}", m.1);
    }

    #[test]
    fn the_round_handle_snaps_to_the_shapes_anchor_points_unless_ctrl() {
        let shape = Some((50.0, 50.0, 300.0, 200.0));
        let mut drag = FillDrag::new(0, Grip::Move, (200.0, 150.0), ripples());
        // Near the top right corner (within 8): on it, the fill moving with it.
        let m = drag.update((345.0, 55.0), false, false, shape, 8.0);
        assert_eq!(m, ((350.0, 50.0), (450.0, 50.0), (350.0, 0.0)));
        // Near the right side's middle, Shift or not.
        assert_eq!(drag.update((346.0, 152.0), true, false, shape, 8.0).0, (350.0, 150.0));
        // Away from them, or with Ctrl, where it's dragged.
        assert_eq!(drag.update((300.0, 120.0), false, false, shape, 8.0).0, (300.0, 120.0));
        assert_eq!(drag.update((345.0, 55.0), false, true, shape, 8.0).0, (345.0, 55.0));
    }

    #[test]
    fn shift_turns_a_line_in_45_degree_steps_from_horizontal() {
        let at = |r: f64, deg: f64| {
            let (sin, cos) = deg.to_radians().sin_cos();
            (r * cos, r * sin)
        };
        // Tilted 10 degrees, then dragged by 27 (to 37): the end lands at 45.
        let trio = ((0.0, 0.0), at(100.0, 10.0), at(50.0, -80.0));
        let m = dragged(trio, Grip::Rotate(false), trio.1, at(100.0, 37.0), true);
        assert!(near(m.1, at(100.0, 45.0)), "{:?}", m.1);
        // By 10 (to 20): back to horizontal.
        let m = dragged(trio, Grip::Rotate(false), trio.1, at(100.0, 20.0), true);
        assert!(near(m.1, (100.0, 0.0)), "{:?}", m.1);
        // The side line snaps by its own angle, -80 to -90, and turns the end to 0 too.
        let m = dragged(trio, Grip::Rotate(true), trio.2, at(50.0, -70.0), true);
        assert!(near(m.2, (0.0, -50.0)) && near(m.1, (100.0, 0.0)), "{m:?}");
    }

    #[test]
    fn the_third_handle_shows_only_where_it_matters() {
        let make = |kind| new_gradient(kind, vec![], opaque_ramp(), (0.0, 0.0, 10.0, 10.0)).uses_side();
        assert!(make(GradientKind::Elliptical) && make(GradientKind::Rectangular));
        assert!(!make(GradientKind::Radial) && !make(GradientKind::Linear));
    }
}
