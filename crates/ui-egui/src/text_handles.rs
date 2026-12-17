//! A text block's six resize handles, as Fireworks MX has them (docs/behavior/text.md#resizing-a-text-block):
//! its corners and the middle of its left and right sides (top and bottom for vertical text), on
//! a box 4 px outside the block, scaled, rotated or skewed with the text. The
//! Pointer, the Subselection tool and the Text tool drag them, each selected text its own; while text is edited, the top-right one shows whether
//! the block grows with its text (a hollow circle) or keeps its width (a hollow square), and a
//! double-click on it switches.

use egui::{Color32, Pos2, Rect, Shape, Stroke, vec2};
use firecraft_doc::Text;
use firecraft_engine::text::{TextHandle, from_block, resized, text_handle_box, text_handles, to_block};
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

/// The texts whose handles show: the text being edited (`editing`), else every selected text
/// object, where the block can be resized.
pub fn targets(d: &DocState, editing: Option<ElementRef>) -> Vec<ElementRef> {
    if d.in_bitmap_mode() {
        return Vec::new();
    }
    let shown = editing.map_or_else(|| d.selection.clone(), |r| vec![r]);
    shown.into_iter().filter(|r| d.resizable_text_at(*r).is_some()).collect()
}

/// The handle of `t` within reach of canvas point `at` (`tol` canvas pixels).
fn handle_at(t: &Text, at: (f64, f64), tol: f64) -> Option<TextHandle> {
    let bx = text_handle_box(t);
    text_handles(t).into_iter().find(|h| {
        let (x, y) = h.on(bx);
        let (x, y) = from_block(t, x, y);
        (x - at.0).abs() <= tol && (y - at.1).abs() <= tol
    })
}

/// The text among [`targets`] with a handle within reach of canvas point `at`, and that handle.
fn target_at(d: &DocState, editing: Option<ElementRef>, at: (f64, f64), tol: f64) -> Option<(ElementRef, TextHandle)> {
    targets(d, editing)
        .into_iter()
        .find_map(|r| Some((r, handle_at(d.text_at(r)?, at, tol)?)))
}

/// Whether the pointer at screen point `pos` is over a handle of the texts [`targets`] picks, or
/// one is being dragged: Fireworks MX shows its white arrow then (with the Pointer, Subselection
/// and Text tools).
pub fn hovering(drag: &Option<TextResize>, d: &DocState, editing: Option<ElementRef>, pos: Option<Pos2>, vp: Viewport) -> bool {
    if drag.as_ref().is_some_and(|a| a.doc == d.id) {
        return true;
    }
    let tol = (GRIP / vp.zoom.max(1e-3)) as f64;
    pos.is_some_and(|p| target_at(d, editing, vp.to_doc(p), tol).is_some())
}

/// Drag the handles of the texts [`targets`] picks; with several selected, the one whose handle
/// is pressed becomes the selection (Fireworks MX). Returns whether the pointer is busy with them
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
    // The text being dragged is gone or no longer selected.
    let shown = targets(d, editing);
    if drag.as_ref().is_some_and(|a| !shown.contains(&a.r)) && drag.take().is_some_and(|a| a.own_step) {
        d.discard_live_edit();
    }
    if shown.is_empty() {
        return false;
    }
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
    let over = at.and_then(|a| target_at(d, editing, a, tol));
    // While editing, a double-click on the top-right handle switches between growing with the
    // text and keeping the width (Fireworks MX), as part of the edit.
    if double
        && resp.hovered()
        && let Some((r, TextHandle::TopRight)) = over
        && editing == Some(r)
    {
        *drag = None;
        d.toggle_text_auto_width(r);
        return true;
    }
    if pressed
        && resp.hovered()
        && drag.is_none()
        && let (Some((r, handle)), Some(press)) = (over, at)
        && let Some(orig) = d.text_at(r).cloned()
    {
        let own_step = editing != Some(r);
        if own_step {
            if d.selection.len() > 1 {
                d.selection = vec![r];
            }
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
        // Along the text's own directions and at its scale (Fireworks MX).
        let (from, to) = (
            to_block(&active.orig, active.press.0, active.press.1),
            to_block(&active.orig, cur.0, cur.1),
        );
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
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
    draw_in(p, d, r, vp, editing, theme::HANDLE_BLUE);
}

/// [`draw`] in another color (the mouse highlight's red).
pub fn draw_in(p: &egui::Painter, d: &DocState, r: ElementRef, vp: Viewport, editing: bool, color: Color32) {
    let Some(t) = d.resizable_text_at(r) else { return };
    let bx = text_handle_box(t);
    let screen = |(x, y): (f64, f64)| vp.to_screen(from_block(t, x, y));
    let corners = [(bx.0, bx.1), (bx.2, bx.1), (bx.2, bx.3), (bx.0, bx.3)].map(screen);
    let line = Stroke::new(1.0, color);
    if t.matrix.b == 0.0 && t.matrix.c == 0.0 && t.matrix.is_affine() {
        p.rect_stroke(Rect::from_two_pos(corners[0], corners[2]), 0.0, line, egui::StrokeKind::Middle);
    } else {
        p.add(Shape::closed_line(corners.to_vec(), line));
    }
    for h in text_handles(t) {
        let c = screen(h.on(bx));
        let square = Rect::from_center_size(c, vec2(5.0, 5.0));
        if editing && h == TextHandle::TopRight {
            // Fireworks MX: a hollow circle when the block grows with its text, a hollow square
            // when it keeps its width.
            p.rect_filled(square.expand(1.0), 0.0, Color32::WHITE);
            if t.auto_width {
                p.add(Shape::circle_stroke(c, 2.5, line));
            } else {
                p.rect_stroke(square, 0.0, line, egui::StrokeKind::Inside);
            }
        } else {
            p.rect_filled(square, 0.0, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_doc::Document;
    use firecraft_engine::text::{insert, new_text};
    use firecraft_engine::ToolOptions;

    /// Two texts, "Grow with me" at 40,40 and another at 40,150.
    fn two_texts() -> (DocState, ElementRef, ElementRef) {
        let mut d = DocState::new(Document::new(400, 300, 72.0, None));
        let mut add = |y: f64, s: &str| {
            let r = d.start_new_text(new_text((40.0, y, 41.0, y + 24.0), true, &ToolOptions::default()));
            d.change_text(r, |t| insert(t, 0, s, None));
            d.commit_live_edit();
            r
        };
        let (a, b) = (add(40.0, "Grow with me"), add(150.0, "Another"));
        (d, a, b)
    }

    /// Press at `from`, move by `by` and let go, a frame each, through [`handles`].
    fn drag(d: &mut DocState, from: (f64, f64), by: (f32, f32)) -> Vec<bool> {
        let ctx = egui::Context::default();
        let from = egui::pos2(from.0 as f32, from.1 as f32);
        let to = from + vec2(by.0, by.1);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut active = None;
        let frames = [
            vec![egui::Event::PointerMoved(from)],
            vec![],
            vec![button(from, true)],
            vec![egui::Event::PointerMoved(to)],
            vec![button(to, false)],
        ];
        frames
            .into_iter()
            .map(|events| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 560.0))),
                    events,
                    ..Default::default()
                };
                let mut busy = false;
                let mut out = ctx.run_ui(input, |ui| {
                    let resp = ui.interact(ui.max_rect(), egui::Id::unique("canvas"), egui::Sense::click_and_drag());
                    busy = handles(&mut active, d, None, &resp, Viewport::IDENTITY);
                });
                out.textures_delta.clear();
                busy
            })
            .collect()
    }

    /// Fireworks MX, 2026-12-16 (docs/behavior/text.md#resizing-a-text-block): with several
    /// texts selected each has handles; dragging one resizes that text and selects only it.
    #[test]
    fn dragging_a_handle_with_several_texts_selected() {
        let (mut d, a, b) = two_texts();
        d.selection = vec![a, b];
        assert_eq!(targets(&d, None), [a, b]);
        let rect = |d: &DocState, r| d.text_at(r).expect("a text").rect;
        let (ra, rb) = (rect(&d, a), rect(&d, b));
        let right = TextHandle::Right.on(text_handle_box(d.text_at(b).expect("a text")));
        assert_eq!(drag(&mut d, right, (40.0, 0.0)), [false, false, true, true, true]);
        assert_eq!(d.selection, [b]);
        assert_eq!(rect(&d, a), ra);
        assert!((rect(&d, b).2 - rb.2 - 40.0).abs() < 0.01);
    }

    /// Transformed texts have handles too, on their scaled, rotated or skewed box, and a drag
    /// counts along the text's own directions (Fireworks MX, 2026-12-17: these drags and results).
    #[test]
    fn dragging_the_handles_of_transformed_text() {
        use TextHandle::{BottomRight, Left, Right, TopLeft, TopRight};
        use firecraft_raster::transform::Affine;
        let m = |a, b, c, d, e, f| Affine { a, b, c, d, e, f, ..Affine::IDENTITY };
        let scaled = ((60.0, 40.0, 210.0, 80.0), m(2.0, 0.0, 0.0, 2.0, -135.0, -60.0));
        let turned = ((500.0, 60.0, 700.0, 100.0), m(0.866025, 0.5, -0.5, 0.866025, 120.384758, -289.282032));
        let skewed = ((60.0, 330.0, 240.0, 370.0), m(1.0, 0.0, 0.4, 1.0, -130.0, 0.0));
        let wide = ((500.0, 330.0, 680.0, 370.0), m(1.6, 0.0, 0.0, 1.0, -354.0, 0.0));
        // Screen pixels, at Fireworks MX's 92% view.
        let px = 900.0 / 832.0;
        // The text, the handle, how far it was dragged, and the width and the block's move since.
        let cases = [
            (scaled, Right, (46.0, 0.0), 174.88, (0.0, 0.0)),
            (turned, Right, (40.0, 0.0), 237.47, (0.0, 0.0)),
            (skewed, Right, (40.0, 20.0), 214.62, (0.0, 0.0)),
            (wide, Left, (-30.0, 0.0), 200.28, (-32.45, 0.0)),
            (scaled, TopRight, (36.0, -20.0), 169.47, (0.0, -21.63)),
            (turned, TopRight, (0.0, -40.0), 178.37, (18.74, -32.45)),
            (skewed, TopLeft, (-20.0, -20.0), 192.98, (-21.63, -21.63)),
            (wide, BottomRight, (40.0, 40.0), 207.04, (0.0, 0.0)),
        ];
        for ((rect, matrix), handle, (x, y), width, moved) in cases {
            let mut d = DocState::new(Document::new(900, 560, 72.0, None));
            let r = d.start_new_text(new_text(rect, false, &ToolOptions::default()));
            d.change_text(r, |t| {
                insert(t, 0, "Transformed text here now", None);
                t.matrix = matrix;
            });
            d.commit_live_edit();
            assert_eq!(targets(&d, None), [r]);
            let t = d.text_at(r).expect("a text");
            let (hx, hy) = handle.on(text_handle_box(t));
            let from = from_block(t, hx, hy);
            let top_left = |d: &DocState| {
                let t = d.text_at(r).expect("a text");
                from_block(t, t.rect.0, t.rect.1)
            };
            let before = top_left(&d);
            drag(&mut d, from, ((x * px) as f32, (y * px) as f32));
            let after = top_left(&d);
            let t = d.text_at(r).expect("a text");
            let what = format!("{handle:?} by {x}, {y}: {:?} {after:?} from {before:?}", t.rect);
            assert!((t.rect.2 - t.rect.0 - width).abs() < 0.02, "{what}");
            assert!((after.0 - before.0 - moved.0).abs() < 0.02 && (after.1 - before.1 - moved.1).abs() < 0.02, "{what}");
            assert_eq!(t.matrix, matrix);
        }
    }

    /// Text inside a group resizes by its handles too (the Subselection tool selects it).
    #[test]
    fn dragging_a_group_members_handle() {
        let (mut d, a, b) = two_texts();
        d.selection = vec![a, b];
        d.group();
        assert!(targets(&d, None).is_empty(), "a group has no text handles");
        d.subselect();
        let r = *d.selection.first().expect("a member");
        d.selection = vec![r];
        let before = d.text_at(r).expect("a text").rect;
        let right = TextHandle::Right.on(text_handle_box(d.text_at(r).expect("a text")));
        drag(&mut d, right, (40.0, 0.0));
        assert!((d.text_at(r).expect("a text").rect.2 - before.2 - 40.0).abs() < 0.01);
    }
}
