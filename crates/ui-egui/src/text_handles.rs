//! A text block's six resize handles, as Fireworks MX has them (docs/behavior/text.md#resizing-a-text-block):
//! its corners and the middle of its left and right sides (top and bottom for vertical text), on
//! a box 4 px outside the block. The
//! Pointer and the Text tool drag them; while text is edited, the top-right one shows whether
//! the block grows with its text (a hollow circle) or keeps its width (a hollow square), and a
//! double-click on it switches.

use egui::{Color32, Pos2, Rect, Shape, Stroke, vec2};
use firecraft_doc::Text;
use firecraft_engine::text::{TextHandle, resized, text_handle_box, text_handles};
use firecraft_engine::{DocState, ElementRef};

use crate::{Viewport, theme};

/// How near (screen points) the pointer must be to a handle to take it.
const GRIP: f32 = 5.0;

/// A handle being dragged.
pub struct TextResize {
    doc: u64,
    r: ElementRef,
    handle: TextHandle,
    press: (f64, f64),
    /// The text when the drag began (each step is applied to it afresh).
    orig: Text,
    moved: bool,
    /// The drag is its own undo step ("Resize Text"), not part of a text edit in progress.
    own_step: bool,
}

/// The text whose handles show: the text being edited (`editing`), else the one selected text
/// object, when its block can be resized.
pub fn target(d: &DocState, editing: Option<ElementRef>) -> Option<ElementRef> {
    if d.in_bitmap_mode() {
        return None;
    }
    let r = editing.or(match d.selection.as_slice() {
        [r] => Some(*r),
        _ => None,
    })?;
    d.resizable_text_at(r).map(|_| r)
}

/// The handle of `t` within reach of canvas point `at` (`tol` canvas pixels).
fn handle_at(t: &Text, at: (f64, f64), tol: f64) -> Option<TextHandle> {
    let bx = text_handle_box(t);
    text_handles(t).into_iter().find(|h| {
        let (x, y) = h.on(bx);
        (x - at.0).abs() <= tol && (y - at.1).abs() <= tol
    })
}

/// Whether the pointer at screen point `pos` is over a handle of the text [`target`] picks, or
/// one is being dragged: Fireworks MX shows its white arrow then (with the Pointer and the Text
/// tool).
pub fn hovering(drag: &Option<TextResize>, d: &DocState, editing: Option<ElementRef>, pos: Option<Pos2>, vp: Viewport) -> bool {
    if drag.as_ref().is_some_and(|a| a.doc == d.id) {
        return true;
    }
    let tol = (GRIP / vp.zoom.max(1e-3)) as f64;
    match (target(d, editing).and_then(|r| d.text_at(r)), pos) {
        (Some(t), Some(p)) => handle_at(t, vp.to_doc(p), tol).is_some(),
        _ => false,
    }
}

/// Drag the handles of the text [`target`] picks. Returns whether the pointer is busy with them
/// (the canvas leaves the press alone then).
pub fn handles(
    drag: &mut Option<TextResize>,
    d: &mut DocState,
    editing: Option<ElementRef>,
    resp: &egui::Response,
    vp: Viewport,
) -> bool {
    let ctx = resp.ctx.clone();
    if drag.as_ref().is_some_and(|active| active.doc != d.id) {
        *drag = None;
    }
    let Some(r) = target(d, editing) else {
        if drag.take().is_some_and(|a| a.own_step) {
            d.discard_live_edit();
        }
        return false;
    };
    let tol = (GRIP / vp.zoom.max(1e-3)) as f64;
    let (pressed, double, down, origin_at, now) = ctx.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.button_double_clicked(egui::PointerButton::Primary),
            i.pointer.primary_down(),
            i.pointer.press_origin(),
            i.pointer.interact_pos(),
        )
    });
    let at = origin_at.or(now).map(|s| vp.to_doc(s));
    let over = at.and_then(|a| d.text_at(r).and_then(|t| handle_at(t, a, tol)));
    // While editing, a double-click on the top-right handle switches between growing with the
    // text and keeping the width (Fireworks MX), as part of the edit.
    if double && resp.hovered() && editing == Some(r) && over == Some(TextHandle::TopRight) {
        *drag = None;
        d.toggle_text_auto_width(r);
        return true;
    }
    if pressed
        && resp.hovered()
        && drag.is_none()
        && let (Some(handle), Some(press)) = (over, at)
        && let Some(orig) = d.text_at(r).cloned()
    {
        let own_step = editing != Some(r);
        if own_step {
            d.begin_live_edit(tm!("Resize Text"));
        }
        *drag = Some(TextResize {
            doc: d.id,
            r,
            handle,
            press,
            orig,
            moved: false,
            own_step,
        });
    }
    let Some(active) = drag.as_mut() else {
        return false;
    };
    if down && let Some(s) = now {
        let cur = vp.to_doc(s);
        let (dx, dy) = (cur.0 - active.press.0, cur.1 - active.press.1);
        if dx != 0.0 || dy != 0.0 || active.moved {
            active.moved = true;
            let next = resized(&active.orig, active.handle, dx, dy);
            d.change_text(active.r, |t| *t = next);
            ctx.request_repaint();
        }
    }
    if !down {
        if active.own_step {
            if active.moved {
                d.commit_live_edit();
            } else {
                d.discard_live_edit();
            }
        }
        *drag = None;
    }
    true
}

/// The box and the six handles of text `r` (`editing`: the top-right one shows the width mode).
pub fn draw(p: &egui::Painter, d: &DocState, r: ElementRef, vp: Viewport, editing: bool) {
    let Some(t) = d.resizable_text_at(r) else { return };
    let bx = text_handle_box(t);
    let blue = theme::HANDLE_BLUE;
    let screen = |c: (f64, f64)| -> Pos2 { vp.to_screen(c) };
    let rect = Rect::from_min_max(screen((bx.0, bx.1)), screen((bx.2, bx.3)));
    p.rect_stroke(rect, 0.0, Stroke::new(1.0, blue), egui::StrokeKind::Middle);
    for h in text_handles(t) {
        let c = screen(h.on(bx));
        let square = Rect::from_center_size(c, vec2(5.0, 5.0));
        if editing && h == TextHandle::TopRight {
            // Fireworks MX: a hollow circle when the block grows with its text, a hollow square
            // when it keeps its width.
            p.rect_filled(square.expand(1.0), 0.0, Color32::WHITE);
            if t.auto_width {
                p.add(Shape::circle_stroke(c, 2.5, Stroke::new(1.0, blue)));
            } else {
                p.rect_stroke(square, 0.0, Stroke::new(1.0, blue), egui::StrokeKind::Inside);
            }
        } else {
            p.rect_filled(square, 0.0, blue);
        }
    }
}
