//! The Pen and Subselection tools on the canvas (Fireworks MX).
//!
//! Pen: click for corner points, drag for curve points (Shift: 45-degree steps; Alt: the
//! outgoing handle only); click the first point to close the path, double-click (or Enter,
//! Escape) to finish it. Ctrl: the Subselection tool for as long as it's held. On the path:
//! click a segment to add a point, a curve point to make it a corner, a corner point to delete
//! it, or drag any point to pull out new handles; click an end point of a selected open path to
//! continue it, and while drawing the end of another open path to join it. Switching to another
//! tool and back resumes the drawing. Behaviour measured in Fireworks MX: docs/behavior/paths.md.
//!
//! Subselection: shows the points of the selected paths. Click a point to select it (Shift:
//! add/remove), drag to move the selected points, drag a handle to bend a curve (Alt: just that
//! handle; the neighbours' near handles show too), Alt+drag a selected point to pull out its
//! outgoing handle, drag a box to select the objects it reaches inside groups and their points
//! (in several paths at once). Clicking an object selects it inside groups (the innermost member
//! under the pointer), and dragging its body moves it (Alt: a copy). Delete removes the
//! selected points, arrow keys nudge them.

use crate::live_move::LiveMove;
use egui::{Color32, Pos2, Rect, Stroke, pos2, vec2};
use firecraft_doc::{BezierPoint, Path};
use firecraft_engine::paths::{self, PointRef};
use firecraft_engine::{DocState, ElementRef, Tool, ToolOptions};

use crate::{Prefs, Viewport, theme};

type Pt = (f64, f64);

/// Screen distance (points) within which a point, handle or segment is hit.
const HIT: f32 = 5.0;

/// The tools' state (one for the app; it follows the active document).
#[derive(Default)]
pub struct PathEdit {
    doc: u64,
    /// The path whose points are selected, and which (its handles are the ones a drag bends;
    /// the Pen goes on from it).
    target: Option<ElementRef>,
    points: Vec<PointRef>,
    /// Points selected in other paths too, each path's (a Subselection box reaching several, as
    /// in Fireworks MX, or Shift+clicks).
    others: Vec<(ElementRef, Vec<PointRef>)>,
    /// Pen: the open contour being drawn, extended at its end.
    pen: Option<(ElementRef, usize)>,
    drag: Option<Drag>,
    /// The document's revision when this state was last in step with it.
    revision: u64,
    /// The canvas scale (points per document pixel) last shown.
    scale: f32,
    /// The Pen's last press: when and where (double-clicks).
    last_press: Option<(f64, Pos2)>,
    /// Objects move by exactly the drag, sub-pixel, rather than whole pixels (Ctrl now).
    pub exact: bool,
}

/// What a press on an existing point does if the mouse isn't dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
enum OnClick {
    Nothing,
    MakeCorner,
    Delete,
}

enum Drag {
    /// Moving the selected points, of every path that has some: each path as it was, and its
    /// points.
    Points {
        start: Pt,
        orig: Vec<(ElementRef, Path, Vec<PointRef>)>,
        moved: bool,
    },
    /// One handle of a point (`succ`: the outgoing one); Alt leaves the other handle alone.
    Handle {
        pt: PointRef,
        succ: bool,
        orig: Box<Path>,
        moved: bool,
        /// Where the other handle is now: Alt holds it there (Fireworks MX), not where it was
        /// before the drag.
        other: Pt,
    },
    /// Pulling handles out of a point: the Pen placing or re-shaping a curve point, or Alt+drag
    /// with the Subselection tool.
    Pull {
        pt: PointRef,
        at: Pt,
        /// Start a live edit when the drag begins (none was begun by the press).
        live_edit: bool,
        moved: bool,
        /// Closing a path: only the incoming handle changes.
        closing: bool,
        /// Only the outgoing handle changes (Subselection's Alt+drag).
        succ_only: bool,
        /// The point's incoming handle: before the drag, then where the drag has put it. Alt (or
        /// `succ_only`) holds it there, where it was when Alt went down (Fireworks MX).
        pred: Pt,
        on_click: OnClick,
    },
    /// A press whose edit is already made; its History state appears on release.
    Done,
    /// Subselection on a path's body: moving the object. `on_click`: a press inside the selection
    /// keeps it for dragging, and if the mouse doesn't move the click selects this instead
    /// (what's under the pointer, none on empty canvas).
    Object {
        start: Pt,
        applied: Pt,
        on_click: Option<Option<ElementRef>>,
        /// Alt: copies move, the originals stay (Fireworks MX, as with the Pointer); what Alt
        /// says at the release decides. The objects the drag started with.
        copies: bool,
        originals: Vec<ElementRef>,
        mover: LiveMove,
    },
    /// Subselection on empty canvas: a box selecting points.
    Marquee { start: Pt },
}

impl PathEdit {
    /// No points selected, in any path.
    fn clear_points(&mut self) {
        self.points.clear();
        self.others.clear();
    }

    /// Point `pt` of path `r` alone selected.
    fn select_point(&mut self, r: ElementRef, pt: PointRef) {
        self.others.clear();
        self.target = Some(r);
        self.points = vec![pt];
    }

    /// Make `r` the path whose handles show and bend, the points selected elsewhere staying.
    fn retarget(&mut self, r: ElementRef) {
        if self.target == Some(r) {
            return;
        }
        if let Some(t) = self.target
            && !self.points.is_empty()
        {
            self.others.push((t, std::mem::take(&mut self.points)));
        }
        self.points = match self.others.iter().position(|(o, _)| *o == r) {
            Some(i) => self.others.remove(i).1,
            None => Vec::new(),
        };
        self.target = Some(r);
    }

    /// Every selected point, each path's: the target's first.
    fn all_points(&self) -> Vec<(ElementRef, Vec<PointRef>)> {
        let mut all: Vec<(ElementRef, Vec<PointRef>)> = self
            .target
            .filter(|_| !self.points.is_empty())
            .map(|t| (t, self.points.clone()))
            .into_iter()
            .collect();
        all.extend(self.others.iter().filter(|(_, p)| !p.is_empty()).cloned());
        all
    }

    /// The selected points of path `r`.
    fn points_of(&self, r: ElementRef) -> &[PointRef] {
        if self.target == Some(r) {
            return &self.points;
        }
        self.others.iter().find(|(o, _)| *o == r).map_or(&[], |(_, p)| p.as_slice())
    }

    /// Stop drawing with the Pen (another tool was chosen).
    pub fn end_pen(&mut self) {
        self.pen = None;
    }

    /// Bring the state in step with the document: a different document, an outside change
    /// (undo, another tool) or a changed selection drop what no longer applies.
    fn sync(&mut self, d: &DocState) {
        if self.doc != d.id {
            *self = Self {
                doc: d.id,
                revision: d.revision,
                ..Self::default()
            };
            return;
        }
        if self.drag.is_none() && self.revision != d.revision {
            self.pen = None;
        }
        let valid = |r: ElementRef| d.path(r).is_some() && d.selection.contains(&r);
        if self.target.is_none_or(|t| !valid(t)) {
            self.target = None;
            self.points.clear();
        }
        if let Some(p) = self.target.and_then(|t| d.path(t)) {
            self.points.retain(|q| {
                p.contours
                    .get(q.contour)
                    .is_some_and(|c| q.index < c.points.len())
            });
        }
        let target = self.target;
        self.others.retain_mut(|(r, pts)| {
            let Some(p) = d.path(*r).filter(|_| valid(*r) && Some(*r) != target) else { return false };
            pts.retain(|q| p.contours.get(q.contour).is_some_and(|c| q.index < c.points.len()));
            !pts.is_empty()
        });
        if self.pen.is_some_and(|(r, c)| {
            !valid(r) || d.path(r).and_then(|p| p.contours.get(c)).is_none_or(|c| c.closed)
        }) {
            self.pen = None;
        }
    }
}

fn point(p: &Path, r: PointRef) -> Option<&BezierPoint> {
    p.contours.get(r.contour)?.points.get(r.index)
}

fn point_mut(p: &mut Path, r: PointRef) -> Option<&mut BezierPoint> {
    p.contours.get_mut(r.contour)?.points.get_mut(r.index)
}

/// The selected paths (their points are shown).
fn shown(d: &DocState) -> Vec<ElementRef> {
    d.selection
        .iter()
        .copied()
        .filter(|r| d.path(*r).is_some())
        .collect()
}

/// Constrain `p` to 45-degree steps from `from` (Shift), keeping the larger of the horizontal
/// and vertical distances (as Fireworks MX: a drag of 40, 25 gives 40, 40).
pub(crate) fn constrain(from: Pt, p: Pt) -> Pt {
    let (dx, dy) = (p.0 - from.0, p.1 - from.1);
    let m = dx.abs().max(dy.abs());
    if m == 0.0 {
        return from;
    }
    let (sin, cos) =
        ((dy.atan2(dx) / std::f64::consts::FRAC_PI_4).round() * std::f64::consts::FRAC_PI_4).sin_cos();
    let unit = |v: f64| {
        if v > 0.5 {
            1.0
        } else if v < -0.5 {
            -1.0
        } else {
            0.0
        }
    };
    (from.0 + unit(cos) * m, from.1 + unit(sin) * m)
}

/// The handles shown for the selected points `pts`, as (point, outgoing?): theirs and their
/// neighbours' near ones (Fireworks MX).
fn visible_handles(p: &Path, pts: &[PointRef]) -> Vec<(PointRef, bool)> {
    let mut out: Vec<(PointRef, bool)> = Vec::new();
    let mut add = |pt: PointRef, succ: bool| {
        let shown = point(p, pt).is_some_and(|b| (if succ { b.succ } else { b.pred }) != (0.0, 0.0));
        if shown && !out.contains(&(pt, succ)) {
            out.push((pt, succ));
        }
    };
    for &pt in pts {
        add(pt, true);
        add(pt, false);
        let Some(c) = p.contours.get(pt.contour) else {
            continue;
        };
        let n = c.points.len();
        if n < 2 {
            continue;
        }
        let at = |index: usize| PointRef {
            contour: pt.contour,
            index,
        };
        if pt.index > 0 {
            add(at(pt.index - 1), true);
        } else if c.closed {
            add(at(n - 1), true);
        }
        if pt.index + 1 < n {
            add(at(pt.index + 1), false);
        } else if c.closed {
            add(at(0), false);
        }
    }
    out
}

/// A pull on a point just placed (the press already made the edit).
fn pull(pt: PointRef, at: Pt) -> Drag {
    pull_from(pt, at, (0.0, 0.0), false, OnClick::Nothing)
}

/// A pull on point `pt` at `at` whose incoming handle is `pred`. `live_edit`: the drag begins the
/// edit (the press made none).
fn pull_from(pt: PointRef, at: Pt, pred: Pt, live_edit: bool, on_click: OnClick) -> Drag {
    Drag::Pull {
        pt,
        at,
        live_edit,
        moved: false,
        closing: false,
        succ_only: false,
        pred,
        on_click,
    }
}

/// Delete the selected points (Delete key with points selected). Whether it did.
pub fn delete(edit: &mut PathEdit, d: &mut DocState) -> bool {
    edit.sync(d);
    let all = edit.all_points();
    if all.is_empty() {
        return false;
    }
    edit.clear_points();
    d.delete_points_in(&all);
    edit.revision = d.revision;
    true
}

/// The selected points (Subselection, Pen), each path's, if any.
pub fn selected_points(edit: &mut PathEdit, d: &DocState) -> Vec<(ElementRef, Vec<PointRef>)> {
    edit.sync(d);
    edit.all_points()
}

/// Modify > Combine Paths > Join, at the selected end points if `use_points` (a tool that shows
/// them). The points where two paths were connected stay selected, as in Fireworks.
pub fn join(edit: &mut PathEdit, d: &mut DocState, use_points: bool) {
    edit.sync(d);
    if !d.can_join_paths() {
        return;
    }
    let points = if use_points { edit.all_points() } else { Vec::new() };
    let joints = d.join_paths(&points);
    edit.clear_points();
    edit.pen = None;
    edit.target = d.selection.first().copied();
    edit.points = joints;
    edit.revision = d.revision;
}

/// Nudge the selected points (arrow keys), in every path that has some, as one step. Whether
/// it did.
pub fn nudge(edit: &mut PathEdit, d: &mut DocState, dx: f64, dy: f64) -> bool {
    edit.sync(d);
    let all = edit.all_points();
    if all.is_empty() {
        return false;
    }
    let refs: Vec<ElementRef> = all.iter().map(|(r, _)| *r).collect();
    d.paths_edit(&refs, tm!("Move Points"), |r, p| {
        for q in all.iter().filter(|(o, _)| *o == r).flat_map(|(_, pts)| pts) {
            if let Some(b) = point_mut(p, *q) {
                b.x += dx;
                b.y += dy;
            }
        }
        p.rect = None;
    });
    edit.revision = d.revision;
    true
}

#[allow(clippy::too_many_arguments)]
pub fn canvas(
    edit: &mut PathEdit,
    d: &mut DocState,
    tool: Tool,
    painter: &egui::Painter,
    resp: &egui::Response,
    vp: Viewport,
    opts: &ToolOptions,
    prefs: &Prefs,
) {
    edit.sync(d);
    edit.scale = vp.zoom;
    let ctx = resp.ctx.clone();
    let near = |a: Pt, s: Pos2| vp.to_screen(a).distance(s) <= HIT;
    let (mods, pressed, down, released, pointer) = ctx.input(|i| {
        (
            i.modifiers,
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.primary_released(),
            i.pointer.interact_pos(),
        )
    });
    let pressed = pressed && resp.hovered();
    let now = ctx.input(|i| i.time);
    // Ctrl with the Pen: the Subselection tool for as long as it's held.
    let subselecting = tool == Tool::Subselect || mods.ctrl || mods.command;

    if tool == Tool::Pen
        && edit.pen.is_some()
        && ctx.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape))
    {
        edit.pen = None;
    }

    // Where the button went down: the pointer may already be elsewhere by the time this frame
    // is drawn, and a thin stroke is easy to miss.
    let press_at = ctx.input(|i| i.pointer.press_origin()).or(pointer);
    if pressed
        && edit.drag.is_none()
        && let Some(s) = press_at
    {
        let at = vp.to_doc(s);
        if subselecting {
            subselect_press(edit, d, at, s, mods, &near);
        } else {
            pen_press(edit, d, at, s, mods, opts, &near, now);
        }
    }
    if down && let Some(s) = pointer {
        let far = |q: Pt| vp.to_screen(q).distance(s) > 2.0;
        drag_to(edit, d, vp.to_doc(s), mods, &far);
    }
    // A box with no path selected still selects nothing but shows.
    if down && let (Some(s), Some(Drag::Marquee { start })) = (pointer, &edit.drag) {
        let r = Rect::from_two_pos(vp.to_screen(*start), s);
        painter.rect_stroke(
            r,
            0.0,
            Stroke::new(1.0, theme::PATH_BLUE),
            egui::StrokeKind::Inside,
        );
    }
    if released || !down {
        let end = pointer.map(|q| vp.to_doc(q));
        let tiny = |a: Pt, b: Pt| vp.to_screen(a).distance(vp.to_screen(b)) < 3.0;
        release(edit, d, end, mods, &tiny);
    }

    // Cursor: the Subselection arrow, a small arrowhead over a point or handle and while
    // dragging one (Fireworks MX); the Pen its nib, badged with what a click there does.
    if subselecting && (resp.hovered() || resp.dragged()) {
        let on_point = match &edit.drag {
            Some(Drag::Points { .. } | Drag::Handle { .. } | Drag::Pull { .. }) => true,
            None => pointer.filter(|_| resp.hovered()).is_some_and(|s| over_point(edit, d, s, &near)),
            _ => false,
        };
        let cur = if on_point { crate::cursors::Cur::SubselectPoint } else { crate::cursors::Cur::Subselect };
        crate::cursors::set(&ctx, cur, prefs.cursor_style);
    } else if tool == Tool::Pen && (resp.hovered() || resp.dragged()) {
        let badge = match (&edit.drag, pointer.filter(|_| resp.hovered())) {
            (None, Some(s)) => pen_badge(edit, d, vp.to_doc(s), s, &near),
            _ => crate::cursors::Badge::None,
        };
        crate::cursors::set(&ctx, crate::cursors::Cur::Pen(badge), prefs.cursor_style);
    }
    edit.revision = d.revision;
    // Mouse highlight: the member a click would select (inside groups), in red.
    if prefs.mouse_highlight
        && subselecting
        && edit.drag.is_none()
        && resp.hovered()
        && let Some(h) = pointer
    {
        let at = vp.to_doc(h);
        if let Some(r) = d.hit_sub(at.0, at.1)
            && !d.selection.contains(&r)
        {
            crate::canvas::mouse_highlight(painter, d, r, vp);
        }
    }
    overlay(
        edit,
        d,
        tool,
        painter,
        pointer.filter(|_| resp.hovered()),
        vp,
        mods.shift,
        subselecting,
    );
}

/// The mouse moved to `cur` during a drag. `far`: whether the pointer has left a point.
fn drag_to(edit: &mut PathEdit, d: &mut DocState, cur: Pt, mods: egui::Modifiers, far: &dyn Fn(Pt) -> bool) {
    // The path being edited (a placeholder when there is none: path changes then do nothing).
    let r = edit
        .target
        .or(edit.pen.map(|p| p.0))
        .unwrap_or(ElementRef::new(usize::MAX, 0));
    let alt = mods.alt;
    match &mut edit.drag {
        Some(Drag::Points { start, orig, moved }) => {
            let (mut dx, mut dy) = (cur.0 - start.0, cur.1 - start.1);
            if mods.shift {
                // Shift: one of eight directions, as moving objects (measured in Fireworks MX
                // 2026-12-11: a point dragged (50, 40) moved (50, 50), (100, 38) moved (100, 0)).
                (dx, dy) = crate::canvas::constrain_move(dx, dy);
            }
            if dx != 0.0 || dy != 0.0 || *moved {
                *moved = true;
                for (pr, o, pts) in orig.iter() {
                    let mut p = o.clone();
                    for q in pts {
                        if let Some(b) = point_mut(&mut p, *q) {
                            b.x += dx;
                            b.y += dy;
                        }
                    }
                    p.rect = None;
                    d.path_live(*pr, |x| *x = p);
                }
            }
        }
        Some(Drag::Handle {
            pt,
            succ,
            orig,
            moved,
            other: held,
        }) => {
            if let Some(b) = point(orig, *pt) {
                *moved = true;
                let mut v = (cur.0 - b.x, cur.1 - b.y);
                // Shift: 45-degree steps keeping the larger distance, as the Pen's handles
                // (Fireworks MX: 80, 25 gave 80, 0; 70, 50 gave 70, 70; -20, 30 gave -30, 30).
                if mods.shift {
                    v = constrain((0.0, 0.0), v);
                }
                let other = if *succ { b.pred } else { b.succ };
                // A smooth point keeps its handles in line (each keeps its length). Alt leaves
                // the other handle where it is at that moment, also part way through the drag
                // (Fireworks MX), making a corner. A corner stays one: only the dragged handle
                // moves (Fireworks MX; the Pen pulls a point's handles back in line).
                let len = other.0.hypot(other.1);
                let vlen = v.0.hypot(v.1);
                let mirrored = if alt || !paths::handles_in_line(b) {
                    *held
                } else if len == 0.0 || vlen == 0.0 {
                    other
                } else {
                    (-v.0 / vlen * len, -v.1 / vlen * len)
                };
                *held = mirrored;
                let (pt, succ) = (*pt, *succ);
                let mut p = orig.clone();
                if let Some(q) = point_mut(&mut p, pt) {
                    if succ {
                        (q.succ, q.pred) = (v, mirrored);
                    } else {
                        (q.pred, q.succ) = (v, mirrored);
                    }
                }
                p.rect = None;
                d.path_live(r, |x| *x = *p);
            }
        }
        Some(Drag::Pull {
            pt,
            at,
            live_edit,
            moved,
            closing,
            succ_only,
            pred,
            ..
        }) => {
            if *moved || far(*at) {
                if !*moved && *live_edit {
                    d.begin_live_edit(tm!("Convert Point"));
                }
                *moved = true;
                let mut v = (cur.0 - at.0, cur.1 - at.1);
                if mods.shift {
                    v = constrain((0.0, 0.0), v);
                }
                let (pt, closing) = (*pt, *closing);
                if !closing && !(*succ_only || alt) {
                    *pred = (-v.0, -v.1);
                }
                let pred = *pred;
                d.path_live(r, |p| {
                    if let Some(q) = point_mut(p, pt) {
                        if closing {
                            q.pred = (-v.0, -v.1);
                        } else {
                            q.succ = v;
                            q.pred = pred;
                        }
                    }
                    p.rect = None;
                });
            }
        }
        Some(Drag::Object {
            start,
            applied,
            copies,
            originals,
            mover,
            ..
        }) => {
            // Alt pressed or let go: the drag so far is redone the other way.
            if mods.alt != *copies {
                *copies = mods.alt;
                d.switch_drag(mods.alt, originals, 0.0, 0.0);
                follow_copies(&mut edit.target, &mut edit.points, d);
                *mover = LiveMove::of(d);
                mover.follow(d, (0.0, 0.0), *applied);
            }
            let (dx, dy) = (cur.0 - start.0, cur.1 - start.1);
            // Shift: one of eight directions, as with the Pointer.
            let (dx, dy) = if mods.shift { crate::canvas::constrain_move(dx, dy) } else { (dx, dy) };
            let target = if edit.exact { (dx, dy) } else { (dx.round(), dy.round()) };
            if target != *applied {
                mover.follow(d, *applied, target);
                *applied = target;
            }
        }
        Some(Drag::Done | Drag::Marquee { .. }) | None => {}
    }
}

/// The mouse button was released. `tiny`: whether two points are about the same place.
fn release(
    edit: &mut PathEdit,
    d: &mut DocState,
    end: Option<Pt>,
    mods: egui::Modifiers,
    tiny: &dyn Fn(Pt, Pt) -> bool,
) {
    let Some(drag) = edit.drag.take() else { return };
    match drag {
        Drag::Points { moved: false, .. } | Drag::Handle { moved: false, .. } => d.discard_live_edit(),
        Drag::Object {
            applied: (0.0, 0.0),
            on_click,
            start,
            ..
        } => {
            d.cancel_live_edit();
            // A click on what's selected keeps it (as chosen in the Layers panel, inside masks
            // too); one on a selected group's member selects the member.
            let keep = |h: Option<ElementRef>| h.is_some_and(|h| !mods.shift && d.click_keeps_selection(start.0, start.1, h));
            if let Some(hit) = on_click
                && !keep(hit)
            {
                click_select(edit, d, hit, mods.shift);
            }
        }
        Drag::Object { applied, mover, .. } => mover.settle(d, applied),
        Drag::Pull {
            moved: false,
            on_click,
            pt,
            ..
        } => {
            if let Some(r) = edit.target {
                match on_click {
                    OnClick::Nothing => {}
                    OnClick::MakeCorner => d.make_corner(r, pt),
                    OnClick::Delete => {
                        d.delete_points(r, &[pt]);
                        edit.clear_points();
                    }
                }
            }
        }
        Drag::Marquee { start } => {
            let end = end.unwrap_or(start);
            let (x0, x1) = (start.0.min(end.0), start.0.max(end.0));
            let (y0, y1) = (start.1.min(end.1), start.1.max(end.1));
            if tiny(start, end) {
                // A click on empty canvas deselects (Shift keeps the selection).
                if !mods.shift {
                    edit.clear_points();
                    edit.target = None;
                    d.deselect();
                }
            } else {
                marquee_select(edit, d, (x0, y0, x1, y1), mods.shift);
            }
        }
        _ => {}
    }
    // Whatever the drag was, its History state appears now (a discarded one is already gone).
    d.commit_live_edit();
}

#[allow(clippy::too_many_arguments)]
fn pen_press(
    edit: &mut PathEdit,
    d: &mut DocState,
    at: Pt,
    s: Pos2,
    mods: egui::Modifiers,
    opts: &ToolOptions,
    near: &dyn Fn(Pt, Pos2) -> bool,
    now: f64,
) {
    let double = edit
        .last_press
        .is_some_and(|(t, q)| now - t < 0.5 && q.distance(s) <= HIT);
    edit.last_press = Some((now, s));
    let drawing = edit
        .pen
        .filter(|(r, c)| d.path(*r).is_some_and(|p| p.contours.get(*c).is_some()));

    if let Some((r, ci)) = drawing
        && let Some(c) = d.path(r).and_then(|p| p.contours.get(ci)).cloned()
    {
        // Double-clicking the last point finishes the path.
        if double && c.points.last().is_some_and(|l| near((l.x, l.y), s)) {
            edit.pen = None;
            return;
        }
        // The first point closes it; a drag shapes the incoming curve.
        if let Some(f) = c.points.first().copied()
            && c.points.len() >= 2
            && near((f.x, f.y), s)
        {
            d.pen_close(r, ci);
            let pt = PointRef {
                contour: ci,
                index: 0,
            };
            edit.pen = None;
            edit.select_point(r, pt);
            let mut drag = pull_from(pt, (f.x, f.y), f.pred, false, OnClick::Nothing);
            if let Drag::Pull { closing, .. } = &mut drag {
                *closing = true;
            }
            edit.drag = Some(drag);
            return;
        }
    }

    // On the path being drawn, or the selected one.
    let selected = match d.selection[..] {
        [r] if d.path(r).is_some() => Some(r),
        _ => None,
    };
    if let Some(r) = drawing.map(|p| p.0).or(selected)
        && let Some(p) = d.path(r).cloned()
    {
        let hit = p.contours.iter().enumerate().find_map(|(ci, c)| {
            c.points
                .iter()
                .position(|b| near((b.x, b.y), s))
                .map(|index| PointRef { contour: ci, index })
        });
        if let Some(pt) = hit
            && let (Some(c), Some(b)) = (p.contours.get(pt.contour), point(&p, pt).copied())
        {
            let last = pt.index + 1 == c.points.len();
            let end = !c.closed && (pt.index == 0 || last);
            if drawing.is_none() && end && c.points.len() >= 2 {
                // Continue drawing from this end (the first point: reverse the contour).
                if pt.index == 0 {
                    d.path_edit(r, tm!("Continue Path"), |p| {
                        if let Some(c) = p.contours.get_mut(pt.contour) {
                            paths::reverse(c);
                        }
                        p.rect = None;
                    });
                }
                edit.pen = Some((r, pt.contour));
                edit.clear_points();
                edit.target = Some(r);
                return;
            }
            // A drag pulls new handles out of the point; a click converts or deletes it.
            let on_click = if drawing == Some((r, pt.contour)) && last {
                OnClick::Nothing
            } else if paths::is_curve(&b) {
                OnClick::MakeCorner
            } else {
                OnClick::Delete
            };
            edit.select_point(r, pt);
            edit.drag = Some(pull_from(pt, (b.x, b.y), b.pred, true, on_click));
            return;
        }
        // While drawing, the end of another open path joins it.
        if let Some((r, ci)) = drawing
            && let Some((other, other_ci, at_start)) = d.open_end_at(|x, y| near((x, y), s), r)
        {
            if let Some((merged, contour)) = d.pen_merge(r, ci, other, other_ci, at_start) {
                edit.pen = Some((merged, contour));
                let index = d
                    .path(merged)
                    .and_then(|p| p.contours.get(contour))
                    .map_or(0, |c| c.points.len().saturating_sub(1));
                edit.select_point(merged, PointRef { contour, index });
            }
            return;
        }
        // A segment gets a new point.
        let tol = (HIT as f64) / edit.scale.max(1e-3) as f64;
        if let Some((ci, seg, t, _)) = paths::nearest_segment(&p, at.0, at.1, tol) {
            if let Some(pt) = d.insert_point(r, ci, seg, t) {
                edit.select_point(r, pt);
                edit.drag = Some(Drag::Done);
            }
            return;
        }
    }

    // Still drawing: the next point. (Shift: at 45-degree steps from the last one.)
    if let Some((r, ci)) = drawing {
        let last = d
            .path(r)
            .and_then(|p| p.contours.get(ci))
            .and_then(|c| c.points.last().copied());
        let p = match last {
            Some(l) if mods.shift => constrain((l.x, l.y), at),
            _ => at,
        };
        if let Some(pt) = d.pen_append(r, ci, p.0, p.1) {
            edit.select_point(r, pt);
            edit.drag = Some(pull(pt, p));
        }
        return;
    }
    // Otherwise a new path.
    if let Some(r) = d.pen_start(at.0, at.1, opts) {
        let pt = PointRef { contour: 0, index: 0 };
        edit.pen = Some((r, 0));
        edit.select_point(r, pt);
        edit.drag = Some(pull(pt, at));
    }
}

/// What a Pen click at `at` (screen `s`) would do, as the cursor's badge, following
/// [`pen_press`] (Fireworks MX shows the same): a new path (cross); while drawing, nothing
/// (none), closing it on its first point (ring), joining another path's end (join); on the path
/// drawn or selected, adding a point on a segment (plus), deleting a corner point (minus),
/// converting a curve point or carrying on from an end (caret; also on the last point drawn).
fn pen_badge(edit: &PathEdit, d: &DocState, at: Pt, s: Pos2, near: &dyn Fn(Pt, Pos2) -> bool) -> crate::cursors::Badge {
    use crate::cursors::Badge;
    let drawing = edit
        .pen
        .filter(|(r, c)| d.path(*r).is_some_and(|p| p.contours.get(*c).is_some()));
    if let Some((r, ci)) = drawing
        && let Some(c) = d.path(r).and_then(|p| p.contours.get(ci))
        && c.points.len() >= 2
        && c.points.first().is_some_and(|f| near((f.x, f.y), s))
    {
        return Badge::Ring;
    }
    let selected = match d.selection[..] {
        [r] if d.path(r).is_some() => Some(r),
        _ => None,
    };
    if let Some(r) = drawing.map(|p| p.0).or(selected)
        && let Some(p) = d.path(r)
    {
        let hit = p.contours.iter().enumerate().find_map(|(ci, c)| {
            c.points
                .iter()
                .position(|b| near((b.x, b.y), s))
                .map(|index| PointRef { contour: ci, index })
        });
        if let Some(pt) = hit
            && let (Some(c), Some(b)) = (p.contours.get(pt.contour), point(p, pt))
        {
            let last = pt.index + 1 == c.points.len();
            let end = !c.closed && (pt.index == 0 || last);
            return if drawing.is_none() && end && c.points.len() >= 2
                || drawing == Some((r, pt.contour)) && last
                || paths::is_curve(b)
            {
                Badge::Caret
            } else {
                Badge::Minus
            };
        }
        if let Some((r, _)) = drawing
            && d.open_end_at(|x, y| near((x, y), s), r).is_some()
        {
            return Badge::Join;
        }
        let tol = (HIT as f64) / edit.scale.max(1e-3) as f64;
        if paths::nearest_segment(p, at.0, at.1, tol).is_some() {
            return Badge::Plus;
        }
    }
    if drawing.is_some() { Badge::None } else { Badge::Cross }
}

/// Whether a Subselection press at `s` would take a point or handle (as [`subselect_press`]
/// looks for them): a handle of a selected point, or a point of a path that shows its points.
fn over_point(edit: &PathEdit, d: &DocState, s: Pos2, near: &dyn Fn(Pt, Pos2) -> bool) -> bool {
    let handle = edit.all_points().iter().any(|(r, pts)| {
        d.path(*r).is_some_and(|p| {
            visible_handles(p, pts).into_iter().any(|(pt, succ)| {
                point(p, pt).is_some_and(|b| {
                    let h = if succ { b.succ } else { b.pred };
                    near((b.x + h.0, b.y + h.1), s)
                })
            })
        })
    });
    handle
        || shown(d).into_iter().filter_map(|r| d.path(r)).any(|p| {
            p.contours.iter().any(|c| c.points.iter().any(|b| near((b.x, b.y), s)))
        })
}

fn subselect_press(
    edit: &mut PathEdit,
    d: &mut DocState,
    at: Pt,
    s: Pos2,
    mods: egui::Modifiers,
    near: &dyn Fn(Pt, Pos2) -> bool,
) {
    // A handle of a selected point (in any path with points selected: its path becomes the
    // target, whose handle the drag bends).
    for (r, pts) in edit.all_points() {
        let Some(p) = d.path(r).cloned() else { continue };
        for (pt, succ) in visible_handles(&p, &pts) {
            let Some(b) = point(&p, pt) else { continue };
            let (h, other) = if succ { (b.succ, b.pred) } else { (b.pred, b.succ) };
            if near((b.x + h.0, b.y + h.1), s) {
                edit.retarget(r);
                d.begin_live_edit(tm!("Move Handle"));
                edit.drag = Some(Drag::Handle {
                    pt,
                    succ,
                    orig: Box::new(p),
                    moved: false,
                    other,
                });
                return;
            }
        }
    }
    // A point of a shown path.
    for r in shown(d) {
        let Some(p) = d.path(r).cloned() else { continue };
        let hit = p.contours.iter().enumerate().find_map(|(ci, c)| {
            c.points
                .iter()
                .position(|b| near((b.x, b.y), s))
                .map(|i| PointRef {
                    contour: ci,
                    index: i,
                })
        });
        let Some(pt) = hit else { continue };
        let was_selected = edit.points_of(r).contains(&pt);
        if mods.alt
            && was_selected
            && let Some(b) = point(&p, pt)
        {
            // Alt+drag on a selected point: pull out its outgoing handle.
            edit.select_point(r, pt);
            let mut drag = pull_from(pt, (b.x, b.y), b.pred, true, OnClick::Nothing);
            if let Drag::Pull { succ_only, .. } = &mut drag {
                *succ_only = true;
            }
            edit.drag = Some(drag);
            return;
        }
        // Shift adds the point or takes it away, the points selected in other paths staying; a
        // press on a selected point drags all of them, in every path.
        if mods.shift {
            edit.retarget(r);
            if let Some(k) = edit.points.iter().position(|q| *q == pt) {
                edit.points.remove(k);
                return;
            }
            edit.points.push(pt);
        } else if was_selected {
            edit.retarget(r);
        } else {
            edit.select_point(r, pt);
        }
        let orig = edit
            .all_points()
            .into_iter()
            .filter_map(|(r, pts)| Some((r, d.path(r)?.clone(), pts)))
            .collect();
        d.begin_live_edit(tm!("Move Points"));
        edit.drag = Some(Drag::Points {
            start: at,
            orig,
            moved: false,
        });
        return;
    }
    // An object, inside groups down to the innermost member (Fireworks: the Subselection tool
    // selects group members): select it (a path shows its points) and drag to move it. Pressing
    // inside the selection drags the selection, even under another object; a click there
    // without a drag selects what's on top (Fireworks MX).
    let hit = d.hit_sub(at.0, at.1);
    if d.selection_hit(at.0, at.1) {
        begin_object_drag(edit, d, at, Some(hit), mods.alt);
        return;
    }
    if let Some(hit) = hit {
        click_select(edit, d, Some(hit), mods.shift);
        begin_object_drag(edit, d, at, None, mods.alt);
        return;
    }
    edit.drag = Some(Drag::Marquee { start: at });
}

/// Start dragging the selected objects from `at`; with `copies` (Alt), copies of them, each just
/// above its original (Fireworks MX, the Subselection tool as the Pointer).
fn begin_object_drag(edit: &mut PathEdit, d: &mut DocState, at: Pt, on_click: Option<Option<ElementRef>>, copies: bool) {
    let originals = d.selection.clone();
    d.begin_drag(copies);
    follow_copies(&mut edit.target, &mut edit.points, d);
    edit.drag = Some(Drag::Object {
        start: at,
        applied: (0.0, 0.0),
        on_click,
        copies,
        originals,
        mover: LiveMove::of(d),
    });
}

/// After the selection became copies of itself (or the originals again): a lone path selected
/// shows its points.
fn follow_copies(target: &mut Option<ElementRef>, points: &mut Vec<PointRef>, d: &DocState) {
    if target.is_some_and(|t| !d.selection.contains(&t)) {
        points.clear();
        *target = match d.selection.as_slice() {
            [one] if d.path(*one).is_some() => Some(*one),
            _ => None,
        };
    }
}

/// A Subselection box (Fireworks MX, measured 2026-12-21): it selects the objects it reaches,
/// inside groups down to the innermost ([`DocState::objects_in_rect`]), and in every path the
/// points inside it; Shift adds the objects and turns those points on or off.
fn marquee_select(edit: &mut PathEdit, d: &mut DocState, (x0, y0, x1, y1): (f64, f64, f64, f64), shift: bool) {
    let reached = d.objects_in_rect((x0, y0, x1, y1));
    let points_in = |r: ElementRef| -> Vec<PointRef> {
        d.path(r).map_or_else(Vec::new, |p| {
            p.contours
                .iter()
                .enumerate()
                .flat_map(|(ci, c)| {
                    c.points.iter().enumerate().filter_map(move |(i, b)| {
                        (b.x >= x0 && b.x <= x1 && b.y >= y0 && b.y <= y1).then_some(PointRef { contour: ci, index: i })
                    })
                })
                .collect()
        })
    };
    // Each path's points in the box, the topmost path's last (it becomes the target).
    let found: Vec<(ElementRef, Vec<PointRef>)> = reached
        .iter()
        .map(|&r| (r, points_in(r)))
        .filter(|(_, pts)| !pts.is_empty())
        .collect();
    if shift {
        for r in &reached {
            if !d.selection.contains(r) {
                d.selection.push(*r);
            }
        }
    } else {
        d.selection = reached;
        edit.clear_points();
        edit.target = None;
    }
    d.pixels = None;
    for (r, pts) in found {
        edit.retarget(r);
        for q in pts {
            match edit.points.iter().position(|p| *p == q) {
                Some(i) if shift => {
                    edit.points.remove(i);
                }
                Some(_) => {}
                None => edit.points.push(q),
            }
        }
    }
}

/// Select `hit` (Shift: add it; a selected one is removed by a click); `None` deselects.
fn click_select(edit: &mut PathEdit, d: &mut DocState, hit: Option<ElementRef>, shift: bool) {
    let Some(hit) = hit else {
        if !shift {
            edit.clear_points();
            edit.target = None;
            d.deselect();
        }
        return;
    };
    if !d.selection.contains(&hit) {
        d.selection = if shift {
            [d.selection.clone(), vec![hit]].concat()
        } else {
            vec![hit]
        };
        d.pixels = None;
    } else if !shift && d.selection.len() > 1 {
        d.selection = vec![hit];
    }
    if edit.target != Some(hit) {
        // Shift keeps the points selected in other paths.
        if shift && d.path(hit).is_some() {
            edit.retarget(hit);
        } else {
            edit.clear_points();
            edit.target = d.path(hit).is_some().then_some(hit);
        }
    }
}

/// The selected paths' outlines and points; handles of the selected points; the Pen's next
/// segment. `subselecting`: the Subselection tool is at work (the tool, or Ctrl with the Pen).
#[allow(clippy::too_many_arguments)]
fn overlay(
    edit: &PathEdit,
    d: &DocState,
    tool: Tool,
    painter: &egui::Painter,
    hover: Option<Pos2>,
    vp: Viewport,
    shift: bool,
    subselecting: bool,
) {
    let blue = theme::PATH_BLUE;
    let line = Stroke::new(1.0, blue);
    // Selected objects that aren't paths (a bitmap or text member, a group): their bounds; none
    // while pixels are selected (only the marquee shows, as with the Pointer) or for an empty
    // bitmap (Insert > Empty Bitmap shows no box).
    let boxed: &[ElementRef] = if d.in_bitmap_mode() { &[] } else { &d.selection };
    for r in boxed.iter().filter(|r| !d.is_empty_bitmap(**r)) {
        // A text block that can be resized: its box and six handles, as with the Pointer
        // (Fireworks MX, inside groups too).
        if subselecting && d.resizable_text_at(*r).is_some() {
            crate::text_handles::draw(painter, d, *r, vp, false);
            continue;
        }
        if d.path(*r).is_none()
            && let Some((x, y, w, h)) = d.element(*r).and_then(|e| e.bounds())
        {
            let rect = Rect::from_two_pos(vp.to_screen((x, y)), vp.to_screen((x + w, y + h)));
            painter.rect_stroke(rect, 0.0, line, egui::StrokeKind::Outside);
        }
    }
    for r in shown(d) {
        let Some(p) = d.path(r) else { continue };
        for c in &p.contours {
            let pts: Vec<Pos2> = c.flatten(0.0, 0.0).into_iter().map(|q| vp.to_screen(q)).collect();
            painter.extend(crate::canvas::outline_shapes(pts, c.closed, line));
        }
        let mine = edit.points_of(r);
        let selected = |pt: PointRef| mine.contains(&pt);
        // Handles of the selected points and their neighbours' near ones.
        if !mine.is_empty() {
            for (pt, succ) in visible_handles(p, mine) {
                let Some(b) = point(p, pt) else { continue };
                let h = if succ { b.succ } else { b.pred };
                let e = vp.to_screen((b.x + h.0, b.y + h.1));
                painter.line_segment([vp.to_screen((b.x, b.y)), e], line);
                painter.circle_filled(e, 2.5, blue);
            }
        }
        // Points: hollow squares, hollow circles for curve points, filled squares when selected
        // (as in Fireworks MX).
        for (ci, c) in p.contours.iter().enumerate() {
            for (i, b) in c.points.iter().enumerate() {
                let a = vp.to_screen((b.x, b.y));
                let sq = Rect::from_center_size(a, vec2(5.0, 5.0));
                if selected(PointRef {
                    contour: ci,
                    index: i,
                }) {
                    painter.rect_filled(sq, 0.0, blue);
                } else if paths::is_curve(b) {
                    painter.circle_filled(a, 2.5, Color32::WHITE);
                    painter.circle_stroke(a, 2.5, line);
                } else {
                    painter.rect_filled(sq, 0.0, Color32::WHITE);
                    painter.rect_stroke(sq, 0.0, line, egui::StrokeKind::Inside);
                }
            }
        }
    }
    // The Pen's next segment, from the last point to the pointer.
    if tool == Tool::Pen
        && edit.drag.is_none()
        && let (Some((r, ci)), Some(h)) = (edit.pen, hover)
        && let Some(l) = d
            .path(r)
            .and_then(|p| p.contours.get(ci))
            .and_then(|c| c.points.last())
    {
        let to = if shift {
            let (hx, hy) = (
                (h.x - vp.to_screen((0.0, 0.0)).x) as f64,
                (h.y - vp.to_screen((0.0, 0.0)).y) as f64,
            );
            let z = (vp.to_screen((1.0, 0.0)).x - vp.to_screen((0.0, 0.0)).x) as f64;
            vp.to_screen(constrain((l.x, l.y), (hx / z, hy / z)))
        } else {
            h
        };
        // The curve the next click would make, with the last point's outgoing handle.
        let (a, c1) = (vp.to_screen((l.x, l.y)), vp.to_screen((l.x + l.succ.0, l.y + l.succ.1)));
        let preview = (0..=24)
            .map(|i| {
                let t = i as f32 / 24.0;
                let u = 1.0 - t;
                let mix = |p0: f32, p1: f32, p3: f32| {
                    u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p3 + t * t * t * p3
                };
                pos2(mix(a.x, c1.x, to.x), mix(a.y, c1.y, to.y))
            })
            .collect();
        painter.add(egui::Shape::line(
            preview,
            Stroke::new(1.0, blue.gamma_multiply(0.6)),
        ));
    }
}

#[cfg(test)]
mod tests {
    //! Replays of gestures performed in Fireworks MX, with the point positions and handles it
    //! reported through its scripting API (docs/behavior/paths.md).
    use super::*;
    use firecraft_doc::Document;

    struct Sim {
        edit: PathEdit,
        d: DocState,
        opts: ToolOptions,
        now: f64,
    }

    const NONE: egui::Modifiers = egui::Modifiers::NONE;
    const SHIFT: egui::Modifiers = egui::Modifiers::SHIFT;
    const ALT: egui::Modifiers = egui::Modifiers::ALT;

    impl Sim {
        fn new() -> Self {
            Self {
                edit: PathEdit::default(),
                d: DocState::new(Document::new(400, 300, 72.0, None)),
                opts: ToolOptions::default(),
                now: 0.0,
            }
        }

        fn press(&mut self, tool: Tool, at: Pt, mods: egui::Modifiers) {
            self.edit.sync(&self.d);
            self.edit.scale = 1.0;
            let s = pos2(at.0 as f32, at.1 as f32);
            let near = |q: Pt, s: Pos2| pos2(q.0 as f32, q.1 as f32).distance(s) <= HIT;
            if tool == Tool::Pen && !mods.ctrl {
                pen_press(
                    &mut self.edit,
                    &mut self.d,
                    at,
                    s,
                    mods,
                    &self.opts,
                    &near,
                    self.now,
                );
            } else {
                subselect_press(&mut self.edit, &mut self.d, at, s, mods, &near);
            }
        }

        fn up(&mut self, at: Pt, mods: egui::Modifiers) {
            let tiny = |a: Pt, b: Pt| (a.0 - b.0).hypot(a.1 - b.1) < 3.0;
            release(&mut self.edit, &mut self.d, Some(at), mods, &tiny);
            self.edit.revision = self.d.revision;
            // Clicks far apart in time unless a test says otherwise.
            self.now += 10.0;
        }

        fn click(&mut self, tool: Tool, at: Pt, mods: egui::Modifiers) {
            self.press(tool, at, mods);
            self.up(at, mods);
        }

        fn drag(&mut self, tool: Tool, a: Pt, b: Pt, mods: egui::Modifiers) {
            self.press(tool, a, mods);
            let far = |q: Pt| (q.0 - b.0).hypot(q.1 - b.1) > 2.0;
            drag_to(&mut self.edit, &mut self.d, b, mods, &far);
            self.up(b, mods);
        }

        fn pen(&mut self, at: Pt) {
            self.click(Tool::Pen, at, NONE);
        }

        /// The Pen cursor's badge with the pointer at `at`.
        fn badge(&mut self, at: Pt) -> crate::cursors::Badge {
            self.edit.sync(&self.d);
            let near = |q: Pt, s: Pos2| pos2(q.0 as f32, q.1 as f32).distance(s) <= HIT;
            pen_badge(&self.edit, &self.d, at, pos2(at.0 as f32, at.1 as f32), &near)
        }

        fn double(&mut self, at: Pt) {
            self.click(Tool::Pen, at, NONE);
            self.now -= 10.0;
            self.click(Tool::Pen, at, NONE);
        }

        /// Each point as (x, y, pred, succ) of the top object.
        fn nodes(&self) -> Vec<(f64, f64, Pt, Pt)> {
            self.nodes_of(self.top())
        }

        fn top(&self) -> ElementRef {
            let n = self.d.doc.layers[self.d.doc.current_layer].elements(0).len();
            ElementRef::new(self.d.doc.current_layer, n - 1)
        }

        fn nodes_of(&self, r: ElementRef) -> Vec<(f64, f64, Pt, Pt)> {
            self.d.path(r).expect("a path").contours[0]
                .points
                .iter()
                .map(|b| (b.x, b.y, b.pred, b.succ))
                .collect()
        }

        fn closed(&self) -> bool {
            self.d.path(self.top()).expect("a path").contours[0].closed
        }
    }

    const ZERO: Pt = (0.0, 0.0);

    fn corner(x: f64, y: f64) -> (f64, f64, Pt, Pt) {
        (x, y, ZERO, ZERO)
    }

    /// The first path of the MX session: two corners and a curve point.
    fn drawn() -> Sim {
        let mut s = Sim::new();
        s.pen((50.0, 50.0));
        s.pen((150.0, 50.0));
        s.drag(Tool::Pen, (150.0, 150.0), (190.0, 150.0), NONE);
        s
    }

    #[test]
    fn the_pen_cursor_says_what_a_click_does() {
        use crate::cursors::Badge;
        // Nothing drawn: a click starts a new path.
        assert_eq!(Sim::new().badge((10.0, 10.0)), Badge::Cross);
        // Drawing (corners at 50,50 and 150,50, a curve point at 150,150 last).
        let mut s = drawn();
        assert_eq!(s.badge((300.0, 250.0)), Badge::None, "the next point");
        assert_eq!(s.badge((50.0, 50.0)), Badge::Ring, "the first point closes");
        assert_eq!(s.badge((100.0, 50.0)), Badge::Plus, "a segment gets a point");
        assert_eq!(s.badge((150.0, 50.0)), Badge::Minus, "a corner goes");
        assert_eq!(s.badge((150.0, 150.0)), Badge::Caret, "the last point");
        s.pen((250.0, 150.0));
        assert_eq!(s.badge((150.0, 150.0)), Badge::Caret, "a curve point becomes a corner");
        // Finished and selected: its ends carry on; elsewhere a new path.
        s.double((250.0, 150.0));
        assert_eq!(s.badge((50.0, 50.0)), Badge::Caret, "carry on from an end");
        assert_eq!(s.badge((150.0, 50.0)), Badge::Minus);
        assert_eq!(s.badge((300.0, 250.0)), Badge::Cross);
        // Drawing another path: the first one's end joins, its segments are just more points.
        s.pen((300.0, 250.0));
        assert_eq!(s.badge((50.0, 50.0)), Badge::Join);
        assert_eq!(s.badge((100.0, 50.0)), Badge::None);
    }

    /// The Fireworks MX session of 2026-12-21: in a group, squares at 20..80 and 240..300 with a
    /// circle 120..200 between them (top 20); on their own, a square at 20..80, 150..210 and an
    /// unfilled circle 310..390, 20..100. Nothing selected; the group's reference.
    fn shapes() -> (Sim, ElementRef) {
        let mut s = Sim::new();
        let opts = ToolOptions::default();
        s.d.add_shape((20.0, 20.0, 80.0, 80.0), false, &opts);
        s.d.add_shape((120.0, 20.0, 200.0, 100.0), true, &opts);
        s.d.add_shape((240.0, 20.0, 300.0, 80.0), false, &opts);
        s.d.select_all();
        s.d.group();
        let group = s.top();
        s.d.add_shape((20.0, 150.0, 80.0, 210.0), false, &opts);
        let mut unfilled = opts.clone();
        unfilled.fill = None;
        s.d.add_shape((310.0, 20.0, 390.0, 100.0), true, &unfilled);
        s.d.deselect();
        (s, group)
    }

    /// The selected objects, and the selected points as (x, y), of every path.
    fn picked(s: &mut Sim) -> (Vec<ElementRef>, Vec<Pt>) {
        let mut sel = s.d.selection.clone();
        sel.sort();
        let mut pts: Vec<Pt> = selected_points(&mut s.edit, &s.d)
            .into_iter()
            .flat_map(|(r, pts)| {
                let p = s.d.path(r).expect("a path").clone();
                pts.into_iter().filter_map(move |q| point(&p, q).map(|b| (b.x, b.y)))
            })
            .collect();
        pts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        (sel, pts)
    }

    #[test]
    fn a_subselection_box_picks_what_it_reaches_inside_groups() {
        // As Fireworks MX did, each box dragged from empty canvas after deselecting.
        let (mut s, group) = shapes();
        let [a, circle, c] = [0, 1, 2].map(|i| group.child(i).expect("a member"));
        let (d, unfilled) = (ElementRef::new(group.layer, group.index + 1), ElementRef::new(group.layer, group.index + 2));
        let mut boxed = |a: Pt, b: Pt, mods| {
            if mods == NONE {
                s.d.deselect();
            }
            s.drag(Tool::Subselect, a, b, mods);
            picked(&mut s)
        };
        // A member whole: it alone, all its points.
        let square = vec![(20.0, 20.0), (20.0, 80.0), (80.0, 20.0), (80.0, 80.0)];
        assert_eq!(boxed((10.0, 10.0), (90.0, 90.0), NONE), (vec![a], square.clone()));
        // Its corner: the one point inside.
        assert_eq!(boxed((10.0, 10.0), (50.0, 50.0), NONE), (vec![a], vec![(20.0, 20.0)]));
        // Across the circle through its side points.
        let (sel, pts) = boxed((100.0, 50.0), (220.0, 70.0), NONE);
        assert_eq!((sel, pts.len()), (vec![circle], 2));
        // Across its body, none of its points: selected without points.
        assert_eq!(boxed((125.0, 5.0), (150.0, 45.0), NONE), (vec![circle], vec![]));
        // Its box's corner, outside the circle: nothing.
        assert_eq!(boxed((110.0, 10.0), (127.0, 27.0), NONE), (vec![], vec![]));
        // Wholly inside the unfilled circle: nothing; across its outline: it.
        assert_eq!(boxed((335.0, 45.0), (365.0, 75.0), NONE), (vec![], vec![]));
        assert_eq!(boxed((395.0, 45.0), (365.0, 25.0), NONE).0, vec![unfilled]);
        // Members and an object on its own together, the points inside in each.
        let (sel, pts) = boxed((10.0, 10.0), (90.0, 220.0), NONE);
        assert_eq!((sel, pts.len()), (vec![a, d], 8));
        // Shift adds the objects and their points; again over the first, its points go and it
        // stays; a box without Shift starts afresh.
        boxed((10.0, 10.0), (90.0, 90.0), NONE);
        let (sel, pts) = boxed((230.0, 10.0), (305.0, 90.0), SHIFT);
        assert_eq!((sel, pts.len()), (vec![a, c], 8));
        let green = vec![(240.0, 20.0), (240.0, 80.0), (300.0, 20.0), (300.0, 80.0)];
        assert_eq!(boxed((10.0, 10.0), (90.0, 90.0), SHIFT), (vec![a, c], green.clone()));
        assert_eq!(boxed((230.0, 10.0), (305.0, 90.0), NONE), (vec![c], green));
    }

    #[test]
    fn points_selected_in_several_paths_move_nudge_and_go_together() {
        let (mut s, group) = shapes();
        let [a, _, c] = [0, 1, 2].map(|i| group.child(i).expect("a member"));
        // The top corners of both squares (and the circle's top point, between them).
        s.drag(Tool::Subselect, (10.0, 10.0), (310.0, 30.0), NONE);
        assert_eq!(picked(&mut s).1.len(), 5);
        let top = |s: &Sim, r: ElementRef| {
            let mut ys: Vec<f64> = s.nodes_of(r).iter().map(|n| n.1).collect();
            ys.sort_by(f64::total_cmp);
            ys
        };
        // Dragging one of them moves them all, in every path, as one step.
        s.drag(Tool::Subselect, (20.0, 20.0), (20.0, 10.0), NONE);
        assert_eq!(top(&s, a), vec![10.0, 10.0, 80.0, 80.0]);
        assert_eq!(top(&s, c), vec![10.0, 10.0, 80.0, 80.0]);
        s.d.undo();
        assert_eq!(top(&s, c), vec![20.0, 20.0, 80.0, 80.0]);
        // The arrow keys nudge them all, as one step.
        s.d.redo();
        assert!(nudge(&mut s.edit, &mut s.d, 0.0, -1.0));
        assert_eq!(top(&s, a), vec![9.0, 9.0, 80.0, 80.0]);
        assert_eq!(top(&s, c), vec![9.0, 9.0, 80.0, 80.0]);
        s.d.undo();
        assert_eq!(top(&s, a), vec![10.0, 10.0, 80.0, 80.0]);
        // Delete takes them out of each path.
        assert!(delete(&mut s.edit, &mut s.d));
        assert_eq!((s.nodes_of(a).len(), s.nodes_of(c).len()), (2, 2));
        // Shift+click on a point of another path adds it, keeping the others'.
        let (mut s, group) = shapes();
        let [a, _, c] = [0, 1, 2].map(|i| group.child(i).expect("a member"));
        s.drag(Tool::Subselect, (10.0, 10.0), (50.0, 50.0), NONE);
        s.d.selection.push(c);
        s.click(Tool::Subselect, (300.0, 80.0), SHIFT);
        let (_, pts) = picked(&mut s);
        assert_eq!(pts, vec![(20.0, 20.0), (300.0, 80.0)]);
        assert!(s.d.selection.contains(&a));
    }

    #[test]
    fn alt_dragging_with_the_subselection_tool_copies() {
        // As with the Pointer (Fireworks MX): the copy just above the original moves, the
        // original stays; inside a group, in the group.
        let (mut s, group) = shapes();
        let a = group.child(0).expect("a member");
        s.click(Tool::Subselect, (50.0, 50.0), NONE);
        assert_eq!(s.d.selection, vec![a]);
        s.drag(Tool::Subselect, (50.0, 50.0), (60.0, 55.0), ALT);
        let members = |s: &Sim| match &s.d.element(group).expect("the group").kind {
            firecraft_doc::ElementKind::Group(m) => m.len(),
            _ => 0,
        };
        assert_eq!(members(&s), 4);
        let copy = group.child(1).expect("the copy");
        assert_eq!(s.d.selection, vec![copy]);
        let at = |s: &Sim, r: ElementRef| s.d.element(r).and_then(|e| e.bounds()).map(|b| (b.0.round(), b.1.round()));
        assert_eq!((at(&s, a), at(&s, copy)), (Some((20.0, 20.0)), Some((30.0, 25.0))));
        // One step: undone, the copy goes.
        s.d.undo();
        assert_eq!(members(&s), 3);
        // Without Alt it moves.
        s.drag(Tool::Subselect, (50.0, 50.0), (60.0, 55.0), NONE);
        assert_eq!((members(&s), at(&s, a)), (3, Some((30.0, 25.0))));
    }

    #[test]
    fn subselection_draws_a_box_from_inside_a_selected_groups_box() {
        // The group selected (as Convert to Paths leaves it): a drag from between its members
        // draws a box rather than moving the group (Fireworks MX).
        let (mut s, group) = shapes();
        s.d.selection = vec![group];
        s.drag(Tool::Subselect, (100.0, 50.0), (220.0, 70.0), NONE);
        let at = |s: &Sim| s.d.element(group).and_then(|e| e.bounds()).map(|b| (b.0.round(), b.1.round()));
        assert_eq!(s.d.selection, vec![group.child(1).expect("the circle")]);
        assert_eq!(at(&s), Some((20.0, 20.0)));
        // From its members' pixels it still moves.
        s.d.selection = vec![group];
        s.drag(Tool::Subselect, (50.0, 50.0), (60.0, 55.0), NONE);
        assert_eq!(at(&s), Some((30.0, 25.0)));
    }

    #[test]
    fn the_subselection_cursor_knows_points_and_handles() {
        // Drawn: corners at 50,50 and 150,50, the curve point 150,150 selected, its handles at
        // 110,150 and 190,150.
        let mut s = drawn();
        s.edit.sync(&s.d);
        let near = |q: Pt, p: Pos2| pos2(q.0 as f32, q.1 as f32).distance(p) <= HIT;
        let over = |s: &Sim, x: f32, y: f32| over_point(&s.edit, &s.d, pos2(x, y), &near);
        assert!(over(&s, 50.0, 50.0), "a point");
        assert!(over(&s, 152.0, 149.0), "near the curve point");
        assert!(over(&s, 190.0, 150.0), "a handle of the selected point");
        assert!(!over(&s, 100.0, 50.0), "a segment");
        assert!(!over(&s, 300.0, 250.0), "empty canvas");
    }

    #[test]
    fn clicks_place_corners_and_drags_place_curve_points() {
        assert_eq!(
            drawn().nodes(),
            [
                corner(50.0, 50.0),
                corner(150.0, 50.0),
                (150.0, 150.0, (-40.0, 0.0), (40.0, 0.0))
            ]
        );
    }

    #[test]
    fn drawing_resumes_after_other_tools() {
        let mut s = drawn();
        // Choosing a selection tool and coming back changes nothing.
        s.pen((50.0, 200.0));
        assert_eq!(s.nodes().len(), 4);
        assert_eq!(s.d.doc.layers[s.d.doc.current_layer].elements(0).len(), 1);
    }

    #[test]
    fn a_single_click_on_the_last_point_does_not_finish_the_path() {
        let mut s = drawn();
        s.pen((150.0, 150.0));
        s.pen((50.0, 200.0));
        assert_eq!(s.nodes().len(), 4);
    }

    #[test]
    fn dragging_a_point_pulls_handles_and_clicks_convert_then_delete() {
        let mut s = drawn();
        s.drag(Tool::Pen, (150.0, 50.0), (190.0, 50.0), NONE);
        assert_eq!(s.nodes()[1], (150.0, 50.0, (-40.0, 0.0), (40.0, 0.0)));
        // A curve point can be dragged again.
        s.drag(Tool::Pen, (150.0, 50.0), (150.0, 80.0), NONE);
        assert_eq!(s.nodes()[1], (150.0, 50.0, (0.0, -30.0), (0.0, 30.0)));
        s.pen((150.0, 50.0));
        assert_eq!(s.nodes()[1], corner(150.0, 50.0));
        s.pen((150.0, 50.0));
        assert_eq!(s.nodes().len(), 2);
        assert_eq!(s.nodes()[1].0, 150.0);
        assert_eq!(s.nodes()[1].1, 150.0);
    }

    #[test]
    fn shift_and_alt_while_placing_points() {
        let mut s = drawn();
        s.pen((300.0, 100.0));
        s.drag(Tool::Pen, (300.0, 200.0), (340.0, 225.0), SHIFT);
        let last = s.nodes()[4];
        assert_eq!((last.0, last.1), (300.0, 200.0));
        assert_eq!((last.2, last.3), ((-40.0, -40.0), (40.0, 40.0)));
        s.drag(Tool::Pen, (250.0, 250.0), (300.0, 260.0), ALT);
        assert_eq!(s.nodes()[5], (250.0, 250.0, ZERO, (50.0, 10.0)));
        // Shift places a point at 45-degree steps from the last one.
        let mut s = Sim::new();
        s.pen((200.0, 240.0));
        s.click(Tool::Pen, (260.0, 255.0), SHIFT);
        assert_eq!(s.nodes()[1], corner(260.0, 240.0));
    }

    #[test]
    fn alt_part_way_through_placing_a_point_keeps_the_incoming_handle_where_it_is() {
        // Fireworks MX: Alt leaves the incoming handle where the drag had put it when Alt went
        // down (not where it was before the drag); letting go of Alt mirrors again.
        let mut s = drawn();
        s.press(Tool::Pen, (300.0, 200.0), NONE);
        let far = |_: Pt| true;
        drag_to(&mut s.edit, &mut s.d, (340.0, 200.0), NONE, &far);
        assert_eq!(s.nodes()[3].2, (-40.0, 0.0));
        drag_to(&mut s.edit, &mut s.d, (340.0, 240.0), ALT, &far);
        assert_eq!((s.nodes()[3].2, s.nodes()[3].3), ((-40.0, 0.0), (40.0, 40.0)));
        drag_to(&mut s.edit, &mut s.d, (320.0, 260.0), NONE, &far);
        assert_eq!((s.nodes()[3].2, s.nodes()[3].3), ((-20.0, -60.0), (20.0, 60.0)));
        drag_to(&mut s.edit, &mut s.d, (360.0, 260.0), ALT, &far);
        s.up((360.0, 260.0), ALT);
        assert_eq!((s.nodes()[3].2, s.nodes()[3].3), ((-20.0, -60.0), (60.0, 60.0)));
    }

    #[test]
    fn closing_with_a_drag_sets_only_the_incoming_handle() {
        let mut s = drawn();
        s.drag(Tool::Pen, (50.0, 50.0), (80.0, 50.0), NONE);
        assert!(s.closed());
        assert_eq!(s.nodes()[0], (50.0, 50.0, (-30.0, 0.0), ZERO));
        // The next click starts another path.
        s.pen((30.0, 280.0));
        assert_eq!(s.nodes().len(), 1);
    }

    #[test]
    fn ctrl_with_the_pen_moves_points() {
        let mut s = Sim::new();
        s.pen((30.0, 280.0));
        s.pen((120.0, 280.0));
        let ctrl = egui::Modifiers::CTRL;
        s.drag(Tool::Pen, (120.0, 280.0), (130.0, 270.0), ctrl);
        assert_eq!(s.nodes()[1], corner(130.0, 270.0));
        // Still drawing.
        s.pen((200.0, 200.0));
        assert_eq!(s.nodes().len(), 3);
    }

    #[test]
    fn double_click_finishes_and_a_new_click_starts_afresh() {
        let mut s = Sim::new();
        s.pen((30.0, 280.0));
        s.double((130.0, 270.0));
        assert_eq!(s.nodes(), [corner(30.0, 280.0), corner(130.0, 270.0)]);
        s.pen((200.0, 280.0));
        assert_eq!(s.nodes(), [corner(200.0, 280.0)]);
    }

    #[test]
    fn clicking_another_paths_end_joins_it_and_keeps_drawing() {
        let mut s = Sim::new();
        s.pen((30.0, 280.0));
        s.double((130.0, 270.0));
        s.pen((200.0, 280.0));
        s.double((280.0, 280.0));
        s.pen((280.0, 280.0)); // the selected path's end: continue it
        s.pen((130.0, 270.0));
        assert_eq!(s.d.doc.layers[s.d.doc.current_layer].elements(0).len(), 1);
        assert_eq!(
            s.nodes(),
            [
                corner(200.0, 280.0),
                corner(280.0, 280.0),
                corner(130.0, 270.0),
                corner(30.0, 280.0)
            ]
        );
        s.pen((200.0, 240.0));
        assert_eq!(s.nodes().len(), 5);
    }

    #[test]
    fn clicking_a_segment_adds_a_point_even_while_drawing() {
        let mut s = Sim::new();
        s.pen((200.0, 280.0));
        s.pen((280.0, 280.0));
        s.pen((280.0, 200.0));
        s.pen((240.0, 280.0));
        assert_eq!(
            s.nodes(),
            [
                corner(200.0, 280.0),
                corner(240.0, 280.0),
                corner(280.0, 280.0),
                corner(280.0, 200.0)
            ]
        );
    }

    /// The clean curve the handle tests were recorded on.
    fn curve() -> Sim {
        let mut s = Sim::new();
        s.pen((50.0, 100.0));
        s.drag(Tool::Pen, (150.0, 100.0), (150.0, 140.0), NONE);
        s.drag(Tool::Pen, (250.0, 100.0), (290.0, 100.0), NONE);
        s.double((320.0, 200.0));
        s
    }

    #[test]
    fn handles_keep_smooth_points_in_line() {
        let mut s = curve();
        s.click(Tool::Subselect, (150.0, 100.0), NONE);
        s.drag(Tool::Subselect, (150.0, 140.0), (190.0, 140.0), NONE);
        let b = s.nodes()[1];
        assert_eq!(b.3, (40.0, 40.0));
        assert!(
            (b.2.0 + 28.284).abs() < 0.01 && (b.2.1 + 28.284).abs() < 0.01,
            "{b:?}"
        );
        // Alt: this handle only.
        s.drag(Tool::Subselect, (190.0, 140.0), (190.0, 170.0), ALT);
        let c = s.nodes()[1];
        assert_eq!(c.3, (40.0, 70.0));
        assert_eq!(c.2, b.2);
    }

    #[test]
    fn alt_part_way_through_a_handle_drag_keeps_the_other_handle_where_it_is() {
        // Fireworks MX: the other handle stays where it was when Alt went down, not where it
        // was before the drag.
        let mut s = curve();
        s.click(Tool::Subselect, (150.0, 100.0), NONE);
        s.press(Tool::Subselect, (150.0, 140.0), NONE);
        let far = |_: Pt| true;
        drag_to(&mut s.edit, &mut s.d, (190.0, 140.0), NONE, &far);
        let before = s.nodes()[1].2;
        assert!((before.0 + 28.284).abs() < 0.01 && (before.1 + 28.284).abs() < 0.01, "{before:?}");
        drag_to(&mut s.edit, &mut s.d, (190.0, 170.0), ALT, &far);
        drag_to(&mut s.edit, &mut s.d, (170.0, 180.0), ALT, &far);
        s.up((170.0, 180.0), ALT);
        let b = s.nodes()[1];
        assert_eq!(b.3, (20.0, 80.0));
        assert_eq!(b.2, before, "held where it was when Alt went down");
        // It's a corner now: dragging either handle, without Alt, moves just that one.
        s.drag(Tool::Subselect, (170.0, 180.0), (200.0, 180.0), NONE);
        let c = s.nodes()[1];
        assert_eq!((c.3, c.2), ((50.0, 80.0), before));
        let pred = (150.0 + before.0, 100.0 + before.1);
        s.drag(Tool::Subselect, pred, (110.0, 90.0), NONE);
        let d = s.nodes()[1];
        assert_eq!((d.2, d.3), ((-40.0, -10.0), (50.0, 80.0)));
    }

    #[test]
    fn shift_snaps_a_dragged_handle_to_45_degree_steps() {
        // Measured in Fireworks MX: a smooth point's outgoing handle dragged with Shift goes in
        // 45-degree steps keeping the larger distance; the other handle stays opposite, its
        // length kept.
        let mut s = curve();
        s.click(Tool::Subselect, (150.0, 100.0), NONE);
        s.drag(Tool::Subselect, (150.0, 140.0), (230.0, 125.0), SHIFT);
        let b = s.nodes()[1];
        assert_eq!((b.3, b.2), ((80.0, 0.0), (-40.0, 0.0)));
        s.drag(Tool::Subselect, (230.0, 100.0), (220.0, 150.0), SHIFT);
        let b = s.nodes()[1];
        assert_eq!(b.3, (70.0, 70.0));
        assert!((b.2.0 + 28.284).abs() < 0.01 && (b.2.1 + 28.284).abs() < 0.01, "{b:?}");
        s.drag(Tool::Subselect, (220.0, 170.0), (130.0, 130.0), SHIFT);
        assert_eq!(s.nodes()[1].3, (-30.0, 30.0));
    }

    #[test]
    fn a_neighbours_near_handle_can_be_dragged() {
        let mut s = curve();
        s.click(Tool::Subselect, (150.0, 100.0), NONE);
        // The next point's incoming handle, at 210, 100.
        s.drag(Tool::Subselect, (210.0, 100.0), (210.0, 60.0), NONE);
        let b = s.nodes()[2];
        assert_eq!(b.2, (-40.0, -40.0));
        assert!(
            (b.3.0 - 28.284).abs() < 0.01 && (b.3.1 - 28.284).abs() < 0.01,
            "{b:?}"
        );
    }

    #[test]
    fn alt_on_a_selected_corner_pulls_its_outgoing_handle() {
        let mut s = curve();
        s.click(Tool::Subselect, (320.0, 200.0), NONE);
        s.drag(Tool::Subselect, (320.0, 200.0), (350.0, 230.0), ALT);
        assert_eq!(s.nodes()[3], (320.0, 200.0, ZERO, (30.0, 30.0)));
    }

    #[test]
    fn alt_on_an_unselected_point_just_moves_it() {
        let mut s = curve();
        s.click(Tool::Subselect, (320.0, 200.0), NONE);
        s.edit.points.clear();
        s.drag(Tool::Subselect, (320.0, 200.0), (350.0, 230.0), ALT);
        assert_eq!(s.nodes()[3], corner(350.0, 230.0));
    }

    /// tworect.png: blue over red, as recorded in Fireworks MX.
    fn two_rects() -> (Sim, ElementRef, ElementRef) {
        let mut s = Sim::new();
        s.d.add_shape((48.0, 135.0, 302.0, 344.0), false, &s.opts.clone());
        let red = s.d.selection[0];
        s.d.add_shape((221.0, 161.0, 639.0, 413.0), false, &s.opts.clone());
        let blue = s.d.selection[0];
        s.d.deselect();
        (s, red, blue)
    }

    const OVERLAP: Pt = (260.0, 250.0);
    const RED_ONLY: Pt = (100.0, 200.0);

    fn left(s: &Sim, r: ElementRef) -> f64 {
        s.nodes_of(r).iter().map(|n| n.0).fold(f64::MAX, f64::min)
    }

    #[test]
    fn clicking_the_overlap_always_selects_what_is_on_top() {
        let (mut s, _, blue) = two_rects();
        for _ in 0..3 {
            s.click(Tool::Subselect, OVERLAP, NONE);
            assert_eq!(s.d.selection, [blue]);
        }
    }

    #[test]
    fn dragging_the_overlap_moves_the_selected_object_even_under_another() {
        let (mut s, red, blue) = two_rects();
        s.click(Tool::Subselect, RED_ONLY, NONE);
        assert_eq!(s.d.selection, [red]);
        s.drag(Tool::Subselect, OVERLAP, (275.0, 260.0), NONE);
        assert_eq!(s.d.selection, [red]);
        assert_eq!((left(&s, red), left(&s, blue)), (63.0, 221.0));
    }

    #[test]
    fn a_click_on_the_overlap_without_a_drag_selects_the_top_object() {
        let (mut s, red, blue) = two_rects();
        s.click(Tool::Subselect, RED_ONLY, NONE);
        s.click(Tool::Subselect, OVERLAP, NONE);
        assert_eq!(s.d.selection, [blue]);
        assert_eq!((left(&s, red), left(&s, blue)), (48.0, 221.0));
        assert_eq!(s.d.history.labels().count(), 2, "the click records nothing");
    }

    #[test]
    fn dragging_with_nothing_selected_moves_what_is_on_top() {
        let (mut s, red, blue) = two_rects();
        s.drag(Tool::Subselect, OVERLAP, (275.0, 260.0), NONE);
        assert_eq!((left(&s, red), left(&s, blue)), (48.0, 236.0));
    }

    #[test]
    fn a_point_appears_in_history_on_release() {
        let mut s = Sim::new();
        s.pen((30.0, 30.0));
        let steps = s.d.history.labels().count();
        s.press(Tool::Pen, (100.0, 30.0), NONE);
        assert_eq!(s.d.history.labels().count(), steps, "nothing recorded on press");
        s.up((100.0, 30.0), NONE);
        assert_eq!(s.d.history.labels().count(), steps + 1);
    }

    /// Ctrl with the Subselection tool moves an object by a fraction, as with the Pointer: once
    /// from where it began, however many steps; without Ctrl by whole pixels.
    #[test]
    fn ctrl_moves_an_object_sub_pixel() {
        use firecraft_raster::{Rgba, RgbaImage};
        let sim = || {
            let mut img = RgbaImage::new(60, 40, Rgba::TRANSPARENT);
            (10..30).for_each(|y| (10..40).for_each(|x| img.set(x, y, Rgba::new(200, 30, 0, 255))));
            let mut s = Sim::new();
            s.d = DocState::new(Document::from_image(img, None));
            s
        };
        let mut want = sim();
        want.d.selection = vec![ElementRef::new(0, 0)];
        want.d.move_selection_exact(5.5, 2.25, "Move");
        let far = |_: Pt| true;
        let go = |exact: bool, alt: egui::Modifiers| {
            let mut s = sim();
            s.press(Tool::Subselect, (20.0, 20.0), NONE);
            s.edit.exact = exact;
            for to in [(22.3, 20.7), (27.0, 21.0), (25.5, 22.25)] {
                drag_to(&mut s.edit, &mut s.d, to, alt, &far);
            }
            s.up((25.5, 22.25), alt);
            s
        };
        let s = go(true, NONE);
        assert!(s.d.doc.render(0) == want.d.doc.render(0));
        assert_eq!(s.d.history.next_undo(), Some("Move"));
        // Without Ctrl: whole pixels, crisp edges.
        let mut whole = sim();
        whole.d.selection = vec![ElementRef::new(0, 0)];
        whole.d.move_selection_exact(6.0, 2.0, "Move");
        assert!(go(false, NONE).d.doc.render(0) == whole.d.doc.render(0));
        // With Alt too, a copy goes there and the original stays.
        let s = go(true, ALT);
        assert_eq!(s.d.doc.layers[0].elements(0).len(), 2);
        assert_eq!(s.d.doc.layers[0].elements(0)[1].kind, want.d.doc.layers[0].elements(0)[0].kind);
    }
}
