//! An Auto Shape's control points on the canvas (docs/behavior/auto-shapes.md): yellow diamonds
//! the Pointer and the Subselection tool drag, reshaping the shape live; one undo step each.

use egui::{Color32, Pos2, Shape, Stroke, vec2};
use firecraft_doc::auto_shape::{Handle, value};
use firecraft_engine::{DocState, ElementRef, Tool};

use crate::Viewport;

/// How near (screen points) the pointer must be to a control point to take it.
const GRIP: f32 = 6.0;
/// Half a diamond's width, in screen points.
const HALF: f32 = 4.5;

/// A control point being dragged.
pub struct ShapeDrag {
    doc: u64,
    r: ElementRef,
    index: usize,
    /// From the press to the control point: it follows the pointer without jumping to it.
    grab: (f64, f64),
    press: (f64, f64),
    moved: bool,
}

pub fn takes(tool: Tool) -> bool {
    matches!(tool, Tool::Pointer | Tool::SelectBehind | Tool::Subselect)
}

/// The control point within reach of screen point `pos`: the nearest one, the topmost shape's.
fn at(d: &DocState, pos: Pos2, vp: Viewport) -> Option<(ElementRef, Handle)> {
    d.editable_shapes().into_iter().rev().find_map(|r| {
        let far = |h: &Handle| vp.to_screen((h.x, h.y)).distance(pos);
        let near = d.shape_handles(r).into_iter().filter(|h| far(h) <= GRIP);
        near.min_by(|a, b| far(a).total_cmp(&far(b))).map(|h| (r, h))
    })
}

/// Whether the pointer is over a control point, or dragging one (the white arrow shows).
pub fn hovering(drag: &Option<ShapeDrag>, d: &DocState, pos: Option<Pos2>, vp: Viewport) -> bool {
    drag.as_ref().is_some_and(|a| a.doc == d.id) || pos.is_some_and(|p| at(d, p, vp).is_some())
}

/// What control point `index` of the star `r` changes.
fn tip(d: &DocState, r: ElementRef, index: usize) -> String {
    match index {
        0 => tl!("Outer radius").to_owned(),
        1 => tl!("Inner radius").to_owned(),
        2 => tl!("Outer roundness").to_owned(),
        3 => tl!("Inner roundness").to_owned(),
        _ => {
            let n = d.element(r).and_then(|e| value(e, "nodes")).unwrap_or_default();
            crate::i18n::trf("Points: {n}", &[("n", &n.to_string())])
        }
    }
}

/// Drag the control points of the selected shapes. Returns whether the pointer is busy with one
/// (the canvas leaves the press alone then).
pub fn handles(drag: &mut Option<ShapeDrag>, d: &mut DocState, resp: &egui::Response, vp: Viewport) -> bool {
    let ctx = resp.ctx.clone();
    let shown = d.editable_shapes();
    if drag.as_ref().is_some_and(|a| a.doc != d.id || !shown.contains(&a.r) || !d.in_live_edit()) {
        // Another document, or the shape is gone: the drag is over.
        *drag = None;
    }
    if shown.is_empty() {
        return false;
    }
    let (pressed, down, origin, now) = ctx.input(|i| {
        (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.press_origin(), i.pointer.interact_pos())
    });
    if drag.is_none() {
        let over = origin.filter(|_| pressed).or(resp.hover_pos()).and_then(|p| Some((p, at(d, p, vp)?)));
        let Some((pos, (r, h))) = over.filter(|_| resp.hovered()) else { return false };
        if !pressed {
            resp.clone().on_hover_text_at_pointer(tip(d, r, h.index));
            return false;
        }
        let press = vp.to_doc(pos);
        d.begin_live_edit(tm!("Edit Auto Shape"));
        *drag = Some(ShapeDrag {
            doc: d.id,
            r,
            index: h.index,
            grab: (h.x - press.0, h.y - press.1),
            press,
            moved: false,
        });
    }
    let Some(active) = drag.as_mut() else { return false };
    if down && let Some(p) = now {
        let p = vp.to_doc(p);
        if active.moved || p != active.press {
            active.moved = true;
            d.drag_shape_handle(active.r, active.index, (p.0 + active.grab.0, p.1 + active.grab.1));
            ctx.request_repaint();
        }
        // What it is now (the number of points), beside the pointer.
        let text = tip(d, active.r, active.index);
        egui::Tooltip::for_enabled(resp).at_pointer().show(|ui| ui.label(text));
    }
    if !down {
        if active.moved {
            d.commit_live_edit();
        } else {
            d.discard_live_edit();
        }
        *drag = None;
    }
    true
}

/// The control points of the selected shapes.
pub fn draw(p: &egui::Painter, d: &DocState, vp: Viewport) {
    for h in d.editable_shapes().into_iter().flat_map(|r| d.shape_handles(r)) {
        let c = vp.to_screen((h.x, h.y));
        let diamond = [vec2(0.0, -HALF), vec2(HALF, 0.0), vec2(0.0, HALF), vec2(-HALF, 0.0)].map(|v| c + v);
        p.add(Shape::convex_polygon(diamond.to_vec(), Color32::from_rgb(255, 224, 0), Stroke::new(1.0, Color32::BLACK)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_doc::Document;
    use firecraft_engine::ToolOptions;

    /// Press a little off the star's top control point, drag and let go: the point moves by the
    /// drag (no jump), in one undo step; a press without a drag leaves none.
    #[test]
    fn drags_are_one_step() {
        for by in [vec2(0.0, -30.0), vec2(0.0, 0.0)] {
            let mut d = DocState::new(Document::new(400, 400, 72.0, None));
            d.add_star((100.0, 100.0), (300.0, 300.0), false, &ToolOptions::default());
            let r = d.selection[0];
            let from = egui::pos2(202.0, 101.0);
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let ctx = egui::Context::default();
            let mut drag = None;
            let mut busy = Vec::new();
            let frames = [
                vec![egui::Event::PointerMoved(from)],
                vec![],
                vec![button(from, true)],
                vec![egui::Event::PointerMoved(from + by)],
                vec![button(from + by, false)],
            ];
            for events in frames {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(900.0, 560.0))),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    let resp = ui.interact(ui.max_rect(), egui::Id::unique("canvas"), egui::Sense::click_and_drag());
                    busy.push(handles(&mut drag, &mut d, &resp, Viewport::IDENTITY));
                });
                out.textures_delta.clear();
            }
            assert!(drag.is_none() && !d.in_live_edit());
            assert_eq!(busy, [false, false, true, true, true]);
            let radius = d.element(r).and_then(|e| value(e, "radius0"));
            if by.y == 0.0 {
                assert_eq!((radius, d.history.next_undo()), (Some(100.0), Some("Star")));
            } else {
                assert_eq!((radius, d.history.next_undo()), (Some(130.0), Some("Edit Auto Shape")));
            }
        }
    }
}
