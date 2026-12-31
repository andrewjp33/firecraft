//! Scale, Skew and Distort tools (Fireworks MX's transform tools, sharing the Scale slot).
//!
//! A box with eight handles surrounds the selection. Drag inside it to move, outside it to
//! rotate (Shift: 15 degree steps), or a handle:
//! - Scale: corners and edges resize (Shift keeps proportions, Alt scales about the centre);
//! - Skew: edges slide along themselves, corners pinch symmetrically (perspective);
//! - Distort: corners and edges move freely.
//!
//! Moves and Scale handles go by whole pixels (Fireworks MX); hold Ctrl for sub-pixel ones.
//!
//! Each release applies one transform (box -> quadrilateral, perspective where needed) to the
//! objects as they were when the edit began, so repeated adjustments resample bitmaps once.

// Fixed-size arrays (corners, width/height pairs, color tables) indexed by bounded values,
// which clippy::indexing_slicing can't see.
#![allow(clippy::indexing_slicing)]

use egui::{Color32, Pos2, Rect, Stroke, StrokeKind, vec2};
use firecraft_doc::Element;
use firecraft_engine::{DocState, ElementRef, Tool};
use firecraft_raster::transform::Affine;
use instant::Instant;

use crate::cursors::Cur;
use crate::{FireCraftApp, Prefs, Viewport, theme};

type Pt = (f64, f64);

/// The way a box without height or width runs: a perfectly straight line's, which no transform
/// takes to a box with both. As in Fireworks CS6 (2026-12-20) it turns, Scale changes its length
/// only, and Skew and Distort move its ends.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Line {
    Across,
    Down,
}

impl Line {
    fn of(rect: (f64, f64, f64, f64)) -> Option<Self> {
        // (A file's straight line can be 7e-15 wide.)
        let flat = |v: f64| v.abs() < 1e-6;
        match (flat(rect.2), flat(rect.3)) {
            (false, true) => Some(Self::Across),
            (true, false) => Some(Self::Down),
            _ => None,
        }
    }

    /// Its ends: the left and right one, or the top and bottom one, as box `q` has them.
    fn ends(self, q: &[Pt; 4]) -> (Pt, Pt) {
        match self {
            Self::Across => (mid(q[0], q[3]), mid(q[1], q[2])),
            Self::Down => (mid(q[0], q[1]), mid(q[3], q[2])),
        }
    }

    /// The box `width` wide around a line from `a` to `b`.
    fn around(self, (a, b): (Pt, Pt), width: f64) -> [Pt; 4] {
        let d = sub(b, a);
        let k = width / 2.0 / dot(d, d).sqrt().max(1e-9);
        match self {
            Self::Across => {
                let n = scale((-d.1, d.0), k);
                [sub(a, n), sub(b, n), add(b, n), add(a, n)]
            }
            Self::Down => {
                let n = scale((d.1, -d.0), k);
                [sub(a, n), add(a, n), add(b, n), sub(b, n)]
            }
        }
    }

    /// The end handle `h` holds: the first or the second, none in the middle.
    fn end(self, h: Handle) -> Option<bool> {
        match (self, h) {
            (Self::Across, Handle::Corner(0 | 3) | Handle::Edge(3)) => Some(false),
            (Self::Across, Handle::Corner(1 | 2) | Handle::Edge(1)) => Some(true),
            (Self::Down, Handle::Corner(0 | 1) | Handle::Edge(0)) => Some(false),
            (Self::Down, Handle::Corner(2 | 3) | Handle::Edge(2)) => Some(true),
            _ => None,
        }
    }

    /// The box after dragging handle `h` by `delta`.
    fn pull(self, tool: Tool, h: Handle, q: &[Pt; 4], delta: Pt, alt: bool) -> [Pt; 4] {
        let Some(second) = self.end(h) else { return *q };
        let (mut a, mut b) = self.ends(q);
        let d = sub(b, a);
        let along = scale(d, dot(delta, d) / dot(d, d).max(1e-9));
        let by = match tool {
            Tool::Scale => along,
            Tool::Skew => sub(delta, along),
            _ => delta,
        };
        let (held, other) = if second { (&mut b, &mut a) } else { (&mut a, &mut b) };
        *held = add(*held, by);
        if alt && tool == Tool::Scale {
            *other = sub(*other, by);
        }
        self.around((a, b), 0.0)
    }
}

/// The selection being transformed.
#[derive(Clone, Debug)]
pub struct TransformEdit {
    doc: u64,
    refs: Vec<ElementRef>,
    /// Document revision after our last change (another change starts a new edit).
    revision: u64,
    originals: Vec<(ElementRef, Element)>,
    /// The originals' bounds.
    rect: (f64, f64, f64, f64),
    /// They are a straight line's.
    line: Option<Line>,
    /// Where the box was on the canvas when the edit began, for an object that is already turned
    /// there (a text, whose box turns with it): transforms are from this to the box now.
    from: Option<[Pt; 4]>,
    /// Where the box's corners are now: top-left, top-right, bottom-right, bottom-left.
    quad: [Pt; 4],
    /// Pivot (rotation centre) in box coordinates, (0.5, 0.5) = the middle; it keeps its place
    /// in the box as the box moves and changes shape.
    pivot_uv: Pt,
    drag: Option<Drag>,
    /// Live preview of the drag in progress.
    preview: Option<Preview>,
    /// The box is a symbol instance's own outline (drawn dotted, as Fireworks does).
    instance: bool,
    /// A finished drag gave it a sub-pixel size (Ctrl on a handle); `dragged_exact`: the one going
    /// on does.
    exact: bool,
    dragged_exact: bool,
    /// The instance is at a sub-pixel place, whose look a resize keeps.
    sub_pixel: bool,
}

/// How a transform is previewed while dragging.
#[derive(Clone, Debug)]
enum Preview {
    /// The real transform each frame (objects that render quickly): exactly the result.
    Exact,
    /// The objects' look when the drag began, warped each frame (slow effects): fast, but
    /// effects are stretched with the object until the drag ends.
    Warp(Vec<Baked>),
}

/// Objects that render (with their effects) within this are previewed exactly.
const EXACT_PREVIEW_MS: f64 = 30.0;

/// An object's look baked for a picture preview (`DocState::bake`): the object, its pixels and
/// where they go.
pub(crate) type Baked = (ElementRef, Element, firecraft_raster::RgbaImage, i64, i64);

#[derive(Clone, Copy, Debug)]
struct Drag {
    handle: Handle,
    line: Option<Line>,
    start_quad: [Pt; 4],
    /// A symbol drawn on whole pixels: the box it is drawn in (`DocState::to_drawn_box`).
    drawn: Option<[Pt; 4]>,
    /// The pivot when the drag began (document coordinates).
    pivot: Pt,
    start: Pt,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Handle {
    Corner(usize),
    /// 0 top, 1 right, 2 bottom, 3 left.
    Edge(usize),
    Move,
    Rotate,
    Pivot,
}

fn corners(r: (f64, f64, f64, f64)) -> [Pt; 4] {
    let (x, y, w, h) = r;
    [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
}

/// The current edit for the selection, started fresh when the selection or document changed.
fn sync<'a>(edit: &'a mut Option<TransformEdit>, d: &DocState) -> Option<&'a mut TransformEdit> {
    let rect = d.selection_bounds()?;
    let stale = edit
        .as_ref()
        .is_none_or(|e| e.doc != d.id || e.refs != d.selection || e.revision != d.revision);
    if stale {
        // A single symbol instance: the box is its own outline (rotated, skewed, or distorted as
        // the instance is; the same whichever transform tool), and edits rebuild its matrix from
        // its symbol's content rectangle, so perspective is kept and nothing accumulates.
        // (Not when a linked mask moves with it: then everything transforms on the canvas.)
        let single = match d.selection.as_slice() {
            [r] if d.motion_refs() == d.selection => d.instance_quad(*r).and_then(|(q, content)| {
                let mut sub_pixel = false;
                let mut e = d.element(*r)?.clone();
                if let firecraft_doc::ElementKind::Instance { matrix, bounds, placing, .. } = &mut e.kind {
                    sub_pixel = placing.sub_pixel(matrix);
                    // (Ctrl's sub-pixel moves count from where it is.)
                    *placing = placing.from_here(matrix);
                    *matrix = Affine::IDENTITY;
                    *bounds = Some(content);
                }
                Some((q, content, vec![(*r, e)], sub_pixel))
            }),
            _ => None,
        };
        // (A symbol that is a straight line: as it is on the canvas.)
        let single = single.filter(|(_, (_, _, w, h), ..)| w.abs() >= 1e-6 && h.abs() >= 1e-6);
        let is_instance = d.selection.iter().any(|r| d.instance_quad(*r).is_some());
        // A single text: the box turns and slants with it too (Fireworks MX), also once the file
        // has been saved and opened again. The text itself stays as it is, so its effects and
        // stroke scale only by what this edit does.
        let text = match d.selection.as_slice() {
            [r] if d.motion_refs() == d.selection => d.text_quad(*r),
            _ => None,
        };
        let from = text.map(|(q, _)| q);
        let sub_pixel = single.as_ref().is_some_and(|s| s.3);
        let (quad, rect, originals) = match (single, text) {
            (Some((q, content, originals, _)), _) => (q, content, originals),
            (None, Some((q, content))) => (q, content, d.selected_elements()),
            (None, None) => (corners(rect), rect, d.selected_elements()),
        };
        *edit = Some(TransformEdit {
            doc: d.id,
            refs: d.selection.clone(),
            revision: d.revision,
            originals,
            rect,
            line: Line::of(rect).filter(|_| from.is_none()),
            from,
            quad,
            pivot_uv: (0.5, 0.5),
            drag: None,
            preview: None,
            instance: is_instance,
            exact: false,
            dragged_exact: false,
            sub_pixel,
        });
    }
    edit.as_mut()
}

/// What takes the originals to where the box is at `quad`.
fn transform_to(edit: &TransformEdit, quad: [Pt; 4]) -> Option<Affine> {
    if let Some(line) = edit.line {
        // A pixel wide before and after: only its length and direction change.
        let (x, y, w, h) = edit.rect;
        let rect = if line == Line::Across { (x, y - 0.5, w, 1.0) } else { (x - 0.5, y, 1.0, h) };
        return Affine::rect_to_quad(rect, line.around(line.ends(&quad), 1.0));
    }
    let to = Affine::rect_to_quad(edit.rect, quad)?;
    let Some(from) = edit.from else { return Some(to) };
    // Only moved: exactly that, so the text is moved rather than transformed.
    let d = sub(quad[0], from[0]);
    let same = |a: f64, b: f64| (a - b).abs() < 1e-6;
    if quad.iter().zip(&from).all(|(q, f)| same(q.0 - f.0, d.0) && same(q.1 - f.1, d.1)) {
        return Some(Affine::translate(d.0, d.1));
    }
    let m = to.then(&Affine::rect_to_quad(edit.rect, from)?.invert()?);
    let k = if m.i.abs() < 1e-12 { 1.0 } else { m.i };
    let clean = |v: f64| if (v / k).abs() < 1e-12 { 0.0 } else { v / k };
    Some(Affine {
        a: m.a / k,
        b: m.b / k,
        c: m.c / k,
        d: m.d / k,
        e: m.e / k,
        f: m.f / k,
        g: clean(m.g),
        h: clean(m.h),
        i: 1.0,
    })
}

fn mid(a: Pt, b: Pt) -> Pt {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

fn add(a: Pt, b: Pt) -> Pt {
    (a.0 + b.0, a.1 + b.1)
}

fn sub(a: Pt, b: Pt) -> Pt {
    (a.0 - b.0, a.1 - b.1)
}

fn dot(a: Pt, b: Pt) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

fn scale(a: Pt, k: f64) -> Pt {
    (a.0 * k, a.1 * k)
}

fn centre(q: &[Pt; 4]) -> Pt {
    (
        q.iter().map(|p| p.0).sum::<f64>() / 4.0,
        q.iter().map(|p| p.1).sum::<f64>() / 4.0,
    )
}

/// Point-in-quad (convex or not) by crossing count.
fn inside(q: &[Pt; 4], p: Pt) -> bool {
    let mut c = false;
    for i in 0..4 {
        let (a, b) = (q[i], q[(i + 1) % 4]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) * (b.0 - a.0) / (b.1 - a.1) {
            c = !c;
        }
    }
    c
}

/// Edge `e`'s corner indices.
fn edge(e: usize) -> (usize, usize) {
    (e % 4, (e + 1) % 4)
}

/// The new box for a drag.
fn dragged(tool: Tool, drag: &Drag, p: Pt, shift: bool, alt: bool) -> [Pt; 4] {
    let q = drag.start_quad;
    let delta = sub(p, drag.start);
    if let (Some(line), Handle::Corner(_) | Handle::Edge(_)) = (drag.line, drag.handle) {
        return line.pull(tool, drag.handle, &q, delta, alt);
    }
    match drag.handle {
        // Shift: one of eight directions, as with the Pointer (a FireCraft extension: Fireworks
        // MX's transform tools move freely with Shift, measured 2026-12-11).
        Handle::Move if shift => {
            let d = crate::canvas::constrain_move(delta.0, delta.1);
            q.map(|c| add(c, d))
        }
        Handle::Move => q.map(|c| add(c, delta)),
        Handle::Pivot => q,
        Handle::Rotate => {
            let c = drag.pivot;
            let a0 = (drag.start.1 - c.1).atan2(drag.start.0 - c.0);
            let mut da = (p.1 - c.1).atan2(p.0 - c.0) - a0;
            if shift {
                let step = 15f64.to_radians();
                da = (da / step).round() * step;
            }
            let (s, co) = da.sin_cos();
            q.map(|v| {
                let r = sub(v, c);
                add(c, (r.0 * co - r.1 * s, r.0 * s + r.1 * co))
            })
        }
        Handle::Corner(k) | Handle::Edge(k) if tool == Tool::Scale => {
            scale_box(&q, drag.handle, k, p, shift, alt)
        }
        Handle::Corner(k) if tool == Tool::Skew => {
            // Pinch: the corner moves along one side, its partner on that side moves opposite.
            let (u, v) = (sub(q[1], q[0]), sub(q[3], q[0]));
            let (lu, lv) = (dot(u, u).sqrt().max(1e-9), dot(v, v).sqrt().max(1e-9));
            let (du, dv) = (dot(delta, u) / lu, dot(delta, v) / lv);
            let mut out = q;
            if du.abs() >= dv.abs() {
                let partner = [1, 0, 3, 2][k];
                out[k] = add(q[k], scale(u, du / lu));
                out[partner] = add(q[partner], scale(u, -du / lu));
            } else {
                let partner = [3, 2, 1, 0][k];
                out[k] = add(q[k], scale(v, dv / lv));
                out[partner] = add(q[partner], scale(v, -dv / lv));
            }
            out
        }
        Handle::Edge(e) if tool == Tool::Skew => {
            // Slide the edge along itself.
            let (a, b) = edge(e);
            let dir = sub(q[b], q[a]);
            let l = dot(dir, dir).max(1e-9);
            let shift_along = scale(dir, dot(delta, dir) / l);
            let mut out = q;
            out[a] = add(q[a], shift_along);
            out[b] = add(q[b], shift_along);
            out
        }
        Handle::Corner(k) => {
            let mut out = q;
            out[k] = add(q[k], delta);
            out
        }
        Handle::Edge(e) => {
            let (a, b) = edge(e);
            let mut out = q;
            out[a] = add(q[a], delta);
            out[b] = add(q[b], delta);
            out
        }
    }
}

/// Land a drag on whole pixels, as Fireworks MX does: a move goes by whole pixels, and a Scale
/// handle moves the sides it drags by whole pixels, so an upright rectangle on the grid stays
/// crisp instead of gaining soft edges from a sub-pixel size, and one at a sub-pixel place
/// (an earlier Ctrl transform) keeps the same look: its width or height changes by whole
/// pixels. A turned or slanted box can't keep to the grid and is left as dragged.
fn snap_to_pixels(tool: Tool, handle: Handle, start: &[Pt; 4], q: [Pt; 4]) -> [Pt; 4] {
    const EPS: f64 = 1e-9;
    match handle {
        Handle::Move => {
            let d = sub(q[0], start[0]);
            let d = (d.0.round(), d.1.round());
            start.map(|c| add(c, d))
        }
        Handle::Corner(_) | Handle::Edge(_) if tool == Tool::Scale => {
            let upright = (q[0].1 - q[1].1).abs() < EPS
                && (q[3].1 - q[2].1).abs() < EPS
                && (q[0].0 - q[3].0).abs() < EPS
                && (q[1].0 - q[2].0).abs() < EPS;
            if !upright {
                return q;
            }
            let snap = |v: f64, was: f64| was + (v - was).round();
            let mut out = q;
            for (c, s) in out.iter_mut().zip(start) {
                *c = (snap(c.0, s.0), snap(c.1, s.1));
            }
            out
        }
        _ => q,
    }
}

/// Scale in the box's own frame (it stays a parallelogram while scaling and rotating).
fn scale_box(q: &[Pt; 4], handle: Handle, k: usize, p: Pt, shift: bool, alt: bool) -> [Pt; 4] {
    // Work in the box's own coordinates (0..1 across it) through its perspective mapping, so a
    // distorted box scales within its perspective instead of snapping to a parallelogram.
    let Some(h) = Affine::rect_to_quad((0.0, 0.0, 1.0, 1.0), *q) else {
        return *q;
    };
    let Some(inv) = h.invert() else { return *q };
    let (s, t) = inv.apply(p.0, p.1);
    let unit = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let at = |a: f64, b: f64| h.apply(a, b);
    if let Handle::Corner(_) = handle {
        let c = unit[k];
        // The fixed point: the opposite corner, or the centre with Alt.
        let (fx, fy) = if alt { (0.5, 0.5) } else { (1.0 - c.0, 1.0 - c.1) };
        let (mut nx, mut ny) = (s, t);
        if shift {
            // Keep proportions: the larger relative change wins.
            let (kx, ky) = ((nx - fx) / (c.0 - fx), (ny - fy) / (c.1 - fy));
            let f = if kx.abs() > ky.abs() { kx } else { ky };
            nx = fx + (c.0 - fx) * f;
            ny = fy + (c.1 - fy) * f;
        }
        // The corner opposite the dragged one (mirrored about the centre with Alt).
        let (ox, oy) = if alt { (1.0 - nx, 1.0 - ny) } else { (fx, fy) };
        // Each corner takes the dragged corner's x/y where it shares that side, else the
        // opposite corner's (dragging past the far side mirrors naturally).
        return unit.map(|j| at(if j.0 == c.0 { nx } else { ox }, if j.1 == c.1 { ny } else { oy }));
    }
    let (mut x0, mut y0, mut x1, mut y1) = (0.0, 0.0, 1.0, 1.0);
    if let Handle::Edge(e) = handle {
        match e {
            0 => y0 = t,
            1 => x1 = s,
            2 => y1 = t,
            _ => x0 = s,
        }
        if alt {
            match e {
                0 => y1 = 1.0 - y0,
                1 => x0 = 1.0 - x1,
                2 => y0 = 1.0 - y1,
                _ => x1 = 1.0 - x0,
            }
        }
    }
    [at(x0, y0), at(x1, y0), at(x1, y1), at(x0, y1)]
}

/// Box coordinates (0..1) <-> document coordinates through the box's current shape (a straight
/// line's: as wide as it is long, the line in the middle).
fn box_map(edit: &TransformEdit) -> Option<Affine> {
    let q = edit.line.map_or(edit.quad, |l| {
        let (a, b) = l.ends(&edit.quad);
        let d = sub(b, a);
        l.around((a, b), dot(d, d).sqrt())
    });
    Affine::rect_to_quad((0.0, 0.0, 1.0, 1.0), q)
}

fn pivot_of(edit: &TransformEdit) -> Pt {
    box_map(edit).map_or_else(
        || centre(&edit.quad),
        |m| m.apply(edit.pivot_uv.0, edit.pivot_uv.1),
    )
}

/// What a press at screen point `q` would grab.
fn pick(
    edit: &TransformEdit,
    q: Pos2,
    vp: Viewport,
    shift: bool,
) -> Handle {
    let is_inside = inside(&edit.quad, vp.to_doc(q));
    // Handles grab within 6 px inside the box but only on their square outside it, where
    // dragging rotates (as in Fireworks).
    let near = |pt: Pt| {
        let dist = vp.to_screen(pt).distance(q);
        dist <= if is_inside { 6.0 } else { 4.0 }
    };
    let pivot = near(pivot_of(edit));
    // Shift: the handle under the pivot rather than the pivot.
    if pivot && !shift {
        return Handle::Pivot;
    }
    if let Some(k) = (0..4).find(|&k| near(edit.quad[k])) {
        return Handle::Corner(k);
    }
    if let Some(e) = (0..4).find(|&e| near(mid(edit.quad[edge(e).0], edit.quad[edge(e).1]))) {
        return Handle::Edge(e);
    }
    if pivot {
        return Handle::Pivot;
    }
    if is_inside { Handle::Move } else { Handle::Rotate }
}

/// Snap points for the pivot in box coordinates: corners, edge midpoints and the centre.
const SNAPS: [Pt; 9] = [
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

/// The pivot at document point `p` in box coordinates, snapped to the nearest snap point
/// within 8 screen pixels unless `free` (Ctrl).
fn pivot_at(edit: &TransformEdit, p: Pt, vp: Viewport, free: bool) -> Option<Pt> {
    let m = box_map(edit)?;
    let uv = m.invert()?.apply(p.0, p.1);
    if free {
        return Some(uv);
    }
    let here = vp.to_screen(p);
    let best = SNAPS
        .iter()
        // A straight line has its ends and its middle.
        .filter(|s| match edit.line {
            Some(Line::Across) => s.1 == 0.5,
            Some(Line::Down) => s.0 == 0.5,
            None => true,
        })
        .map(|&s| (s, vp.to_screen(m.apply(s.0, s.1)).distance(here)))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    Some(match best {
        Some((snap, dist)) if dist <= 8.0 => snap,
        _ => uv,
    })
}

/// The resize cursor closest to screen direction `dir` (y down).
fn resize_cursor(dir: egui::Vec2) -> Cur {
    let a = dir.y.atan2(dir.x).to_degrees().rem_euclid(180.0);
    match ((a + 22.5) / 45.0) as i32 % 4 {
        0 => Cur::ResizeH,
        1 => Cur::ResizeNwSe,
        2 => Cur::ResizeV,
        _ => Cur::ResizeNeSw,
    }
}

/// Cursor for a handle, showing what dragging it does.
fn cursor_for(tool: Tool, h: Handle, edit: &TransformEdit, vp: Viewport) -> Cur {
    let q = &edit.quad;
    let c = vp.to_screen(centre(q));
    match h {
        Handle::Move => Cur::Move,
        Handle::Rotate => Cur::Rotate,
        Handle::Pivot => Cur::Crosshair,
        Handle::Corner(_) | Handle::Edge(_) if tool == Tool::Distort => Cur::Crosshair,
        Handle::Corner(_) | Handle::Edge(_) if tool == Tool::Skew && edit.line.is_some() => {
            // A line's end goes to its sides.
            let d = vp.to_screen(q[2]) - vp.to_screen(q[0]);
            resize_cursor(vec2(-d.y, d.x))
        }
        Handle::Edge(e) if tool == Tool::Skew => {
            // Sliding along the edge.
            let (a, b) = edge(e);
            resize_cursor(vp.to_screen(q[b]) - vp.to_screen(q[a]))
        }
        Handle::Corner(_) if tool == Tool::Skew => resize_cursor(vp.to_screen(q[1]) - vp.to_screen(q[0])),
        Handle::Corner(k) => resize_cursor(vp.to_screen(q[k]) - c),
        Handle::Edge(e) => resize_cursor(vp.to_screen(mid(q[edge(e).0], q[edge(e).1])) - c),
    }
}

/// A rotate cursor: a three-quarter circle with an arrowhead, drawn at the pointer.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn paint_rotate_cursor(p: &egui::Painter, at: Pos2) {
    let r = 7.0;
    let pts: Vec<Pos2> = (0..=18)
        .map(|i| {
            let a = (-200.0 + i as f32 * 14.0).to_radians();
            at + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    let end = *pts.last().unwrap_or(&at);
    for (w, col) in [(3.5, Color32::WHITE), (1.5, Color32::BLACK)] {
        p.add(egui::Shape::line(pts.clone(), Stroke::new(w, col)));
        p.add(egui::Shape::convex_polygon(
            vec![
                end + vec2(-4.0, -1.0),
                end + vec2(3.0, -3.0),
                end + vec2(1.0, 4.0),
            ],
            col,
            Stroke::new(w - 1.5, col),
        ));
    }
}

pub fn canvas(
    transform: &mut Option<TransformEdit>,
    d: &mut DocState,
    tool: Tool,
    p: &egui::Painter,
    resp: &egui::Response,
    vp: Viewport,
    prefs: &Prefs,
) {
    let mods = resp.ctx.input(|i| i.modifiers);

    // Clicking selects objects, as with the Pointer.
    if resp.clicked()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let (x, y) = vp.to_doc(pos);
        let keep = transform.as_ref().is_some_and(|e| inside(&e.quad, (x, y)));
        if !keep {
            match d.hit_test(x, y) {
                Some(hit) => d.selection = vec![hit],
                None => d.deselect(),
            }
            d.pixels = None;
        }
    }
    let Some(edit) = sync(transform, d) else { return };

    if resp.drag_started()
        && let Some(q) = resp
            .ctx
            .input(|i| i.pointer.press_origin())
            .or(resp.interact_pointer_pos())
    {
        let handle = pick(edit, q, vp, mods.shift);
        let drawn = drawn_quad(edit, d);
        edit.drag = Some(Drag {
            handle,
            line: edit.line,
            start_quad: edit.quad,
            drawn,
            pivot: pivot_of(edit),
            start: vp.to_doc(q),
        });
        // Live preview: the objects as they look now, warped as the box changes.
        if prefs.live_drag && handle != Handle::Pivot {
            begin_preview(edit, d);
        }
    }
    if let (Some(drag), Some(q)) = (edit.drag, resp.interact_pointer_pos())
        && drag_to(edit, d, tool, drag, vp.to_doc(q), mods, vp)
    {
        resp.ctx.request_repaint();
    }
    // Cursor: what a drag here does (or is doing).
    if let Some(hover) = resp.hover_pos().or(resp.interact_pointer_pos()) {
        let h = edit.drag.map_or_else(
            || pick(edit, hover, vp, mods.shift),
            |d| d.handle,
        );
        let cur = cursor_for(tool, h, edit, vp);
        if crate::cursors::set(&resp.ctx, cur, prefs.cursor_style) {
            paint_rotate_cursor(p, hover);
        }
    }
    if resp.drag_stopped()
        && let Some(drag) = edit.drag.take()
    {
        finish_drag(edit, d, tool, drag);
    }

    paint_overlay(p, edit, d, vp);
}

/// Starts a drag's live preview: the objects as they look now, drawn exactly while that is
/// quick enough, else warped as a picture of themselves.
fn begin_preview(edit: &mut TransformEdit, d: &mut DocState) {
    edit.preview = Some(match picture_preview(d, &edit.originals, "transform") {
        None => Preview::Exact,
        Some(baked) => Preview::Warp(baked),
    });
    d.begin_live_edit(tm!("Transform"));
}

/// Whether a live drag of `originals` (a transform, a Ctrl move with the Pointer) should show
/// pictures of them rather than the objects redrawn each frame: their pictures if rendering
/// them is too slow (`None`: quick enough to draw exactly).
pub(crate) fn picture_preview(
    d: &DocState,
    originals: &[(ElementRef, Element)],
    what: &str,
) -> Option<Vec<Baked>> {
    // Rendering the objects once, moved a fraction of a pixel, tells how heavy a frame is.
    // Not as they are: their look now is often kept by caches (a symbol instance's took 20 ms
    // where every new place took 250, foo3.png, 2026-12-06), so timing it chose exact frames
    // too slow to follow the pointer. One timing can be thrown by a hiccup (first use, the
    // system scheduler), which sent plain rectangles down the picture preview: a time not far
    // over the limit is measured again, at another fraction (the first one's look may now be
    // kept), and the faster one counts. Truly slow objects aren't rendered twice.
    let time = |dx: f64, dy: f64| {
        let moved: Vec<(ElementRef, Element)> = originals
            .iter()
            .map(|(r, e)| {
                let mut e = e.clone();
                e.move_exact(dx, dy, d.interpolation);
                if what == "transform" {
                    d.turn_a_little(&mut e);
                }
                (*r, e)
            })
            .collect();
        let t = Instant::now();
        d.bake(&moved);
        t.elapsed().as_secs_f64() * 1000.0
    };
    // A fraction not used before: a copy (Alt) looks like its original, and would find the
    // original's timed look kept.
    static PROBES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let fraction = || {
        let k = f64::from(PROBES.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        // Golden-ratio steps never repeat and stay well away from whole pixels.
        let f = (0.37 + k * 0.618_033_988_75).fract();
        0.1 + 0.8 * f
    };
    // The canvas notes how long objects take: one known to be slow needs no trial, which made
    // the drag start late (a leaf with ten effects: 1.3 s).
    let known = d.known_draw_ms(originals);
    let mut ms = if known > 4.0 * EXACT_PREVIEW_MS { known } else { time(fraction(), fraction()) };
    if ms > EXACT_PREVIEW_MS && ms <= 4.0 * EXACT_PREVIEW_MS {
        ms = ms.min(time(fraction(), fraction()));
    }
    let quick = ms <= EXACT_PREVIEW_MS;
    // FIRECRAFT_PROFILE=1: which preview a drag uses, and why.
    if std::env::var_os("FIRECRAFT_PROFILE").is_some() {
        let kind = if quick { "exact" } else { "picture" };
        eprintln!("{what} preview: {kind} ({ms:.1} ms to render {} objects)", originals.len());
    }
    // The pictures: the objects as they look now.
    // (One too big for a picture: none, or it would stand still.)
    (!quick).then(|| d.pictures(originals)).filter(|p| p.len() == originals.len())
}

/// The box a lone symbol is drawn in, where that isn't its own (hidden fractions in its matrix).
fn drawn_quad(edit: &TransformEdit, d: &DocState) -> Option<[Pt; 4]> {
    let [r] = d.selection.as_slice() else { return None };
    if d.motion_refs() != d.selection {
        return None;
    }
    let m = d.to_drawn_box(d.element(*r)?)?;
    Some(edit.quad.map(|p| m.apply(p.0, p.1)))
}

/// Follows a drag to `at` (document coordinates). `true`: the preview changed (repaint).
fn drag_to(
    edit: &mut TransformEdit,
    d: &mut DocState,
    tool: Tool,
    drag: Drag,
    at: Pt,
    mods: egui::Modifiers,
    vp: Viewport,
) -> bool {
    if drag.handle == Handle::Pivot {
        // Move the pivot (snapping to the box's corners, edge midpoints and centre; Ctrl:
        // free); it's stored in box coordinates.
        if let Some(uv) = pivot_at(edit, at, vp, mods.ctrl || mods.command) {
            edit.pivot_uv = uv;
        }
        return false;
    }
    // Whole pixels unless Ctrl is held (as for the pivot: Ctrl = precise).
    let precise = mods.ctrl || mods.command;
    // Precisely resized, a symbol's bitmaps show the sub-pixel size, as a bitmap itself does.
    let resizing = tool == Tool::Scale && matches!(drag.handle, Handle::Corner(_) | Handle::Edge(_));
    let exact = edit.exact || resizing && (precise || edit.sub_pixel);
    // (From the box it is drawn in: only the sides dragged leave the whole pixels.)
    let start_quad = drag.drawn.filter(|_| resizing && exact && at != drag.start).unwrap_or(drag.start_quad);
    let drag = Drag { start_quad, ..drag };
    let mut quad = dragged(tool, &drag, at, mods.shift, mods.alt);
    if !precise {
        quad = snap_to_pixels(tool, drag.handle, &drag.start_quad, quad);
    }
    let mut changed = false;
    if (quad != edit.quad || exact != edit.dragged_exact)
        && let (Some(preview), Some(m)) = (&edit.preview, transform_to(edit, quad))
    {
        match preview {
            Preview::Exact => d.transform_from_live(&edit.originals, &m, exact),
            Preview::Warp(baked) => d.preview_transform(baked, &m),
        }
        // Our own change: keep this edit going.
        edit.revision = d.revision;
        changed = true;
    }
    edit.quad = quad;
    edit.dragged_exact = exact;
    changed
}

/// Ends a drag: applies its transform as one undo step, named for what the drag did.
fn finish_drag(edit: &mut TransformEdit, d: &mut DocState, tool: Tool, drag: Drag) {
    let label = match (drag.handle, tool) {
        (Handle::Move, _) => tm!("Move"),
        (Handle::Rotate, _) => tm!("Rotate"),
        (_, Tool::Skew) => tm!("Skew"),
        (_, Tool::Distort) => tm!("Distort"),
        _ => tm!("Scale"),
    };
    // The preview goes; the real transform (one undo step) replaces it.
    if edit.preview.take().is_some() {
        d.cancel_live_edit();
        edit.revision = d.revision;
    }
    if edit.quad != drag.start_quad
        && let Some(m) = transform_to(edit, edit.quad)
    {
        let originals = edit.originals.clone();
        d.transform_from_exact(&originals, &m, label, edit.dragged_exact);
        edit.exact = edit.dragged_exact;
        edit.revision = d.revision;
    }
}

/// The rectangle around instance `r` as the box shows it now. During a drag the document holds
/// the instance as it was taken for the preview (for a single instance, at the identity: its
/// picture is drawn in its place), so it comes from the drag's transform: the symbol's content
/// through the instance's own placement, then the box's.
fn instance_rect_now(edit: &TransformEdit, d: &DocState, r: ElementRef) -> Option<(f64, f64, f64, f64)> {
    if edit.drag.is_none() {
        return d.instance_rect(r);
    }
    let m = transform_to(edit, edit.quad)?;
    let (_, orig) = edit.originals.iter().find(|(o, _)| *o == r)?;
    let firecraft_doc::ElementKind::Instance { symbol, matrix, .. } = &orig.kind else {
        return None;
    };
    let (x, y, w, h) = d.doc.symbols.iter().find(|s| s.id == *symbol)?.content_bounds()?;
    let pts = corners((x, y, w, h)).map(|(px, py)| {
        let (qx, qy) = matrix.apply(px, py);
        m.apply(qx, qy)
    });
    let x0 = pts.iter().map(|p| p.0).fold(f64::MAX, f64::min);
    let y0 = pts.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    let x1 = pts.iter().map(|p| p.0).fold(f64::MIN, f64::max);
    let y1 = pts.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    Some((x0, y0, x1 - x0, y1 - y0))
}

/// The box, its handles and centre (and a symbol instance's dotted rectangle).
fn paint_overlay(p: &egui::Painter, edit: &TransformEdit, d: &DocState, vp: Viewport) {
    let pts: Vec<Pos2> = edit.quad.iter().map(|&c| vp.to_screen(c)).collect();
    p.add(egui::Shape::closed_line(
        pts.clone(),
        Stroke::new(1.0, theme::HANDLE_BLUE),
    ));
    // A symbol instance also shows the rectangle around it, dotted (Fireworks: the solid box is
    // the instance's shape, the dotted one its rectangular bounds).
    if edit.instance {
        for r in &edit.refs {
            if let Some((x, y, w, h)) = instance_rect_now(edit, d, *r) {
                let q = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
                let mut ring: Vec<Pos2> = q.iter().map(|&c| vp.to_screen(c)).collect();
                ring.extend(ring.first().copied());
                p.extend(egui::Shape::dashed_line(
                    &ring,
                    Stroke::new(1.0, theme::HANDLE_BLUE),
                    3.0,
                    3.0,
                ));
            }
        }
    }
    let handle = |c: Pos2| {
        let r = Rect::from_center_size(c, vec2(7.0, 7.0));
        p.rect_filled(r, 0.0, Color32::WHITE);
        p.rect_stroke(r, 0.0, Stroke::new(1.0, theme::HANDLE_BLUE), StrokeKind::Inside);
    };
    for (k, &pt) in pts.iter().enumerate() {
        handle(pt);
        handle(vp.to_screen(mid(edit.quad[edge(k).0], edit.quad[edge(k).1])));
    }
    // The pivot (drag it to rotate about another point).
    let c = vp.to_screen(pivot_of(edit));
    p.circle_filled(c, 3.5, Color32::WHITE);
    p.circle_stroke(c, 3.5, Stroke::new(1.0, theme::HANDLE_BLUE));
}

/// While a handle or the inside of the box is dragged: the box's bounds (x, y, w, h), what the
/// Property inspector's W, H, X and Y show, as in Fireworks MX (exact even when slow objects are
/// previewed as a warped picture of themselves).
pub fn dragged_bounds(edit: &Option<TransformEdit>, d: &DocState) -> Option<(f64, f64, f64, f64)> {
    let e = edit.as_ref().filter(|e| e.doc == d.id && e.refs == d.selection)?;
    if e.drag.is_none_or(|g| g.handle == Handle::Pivot) {
        return None;
    }
    let xs = e.quad.map(|c| c.0);
    let ys = e.quad.map(|c| c.1);
    let (x0, x1) = (xs.iter().copied().fold(f64::MAX, f64::min), xs.iter().copied().fold(f64::MIN, f64::max));
    let (y0, y1) = (ys.iter().copied().fold(f64::MAX, f64::min), ys.iter().copied().fold(f64::MIN, f64::max));
    Some((x0, y0, x1 - x0, y1 - y0))
}

/// [`dragged_bounds`] as the Property inspector shows them for a lone symbol: the whole pixels it
/// is drawn on (`DocState::drawn_box`); `None` for anything drawn by its own box.
pub fn dragged_shown(edit: &Option<TransformEdit>, d: &DocState) -> Option<(f64, f64, f64, f64)> {
    let e = edit.as_ref()?;
    let [(_, orig)] = e.originals.as_slice() else { return None };
    if !matches!(orig.kind, firecraft_doc::ElementKind::Instance { .. }) || e.dragged_exact {
        return None;
    }
    let mut now = orig.clone();
    now.transform(&transform_to(e, e.quad)?);
    d.drawn_box(&now).map(firecraft_engine::covered_pixels)
}

/// The Scale, Skew and Distort tools' keys, for their Tools panel tooltip (with objects selected
/// their Property inspector shows the objects, as in Fireworks MX, so there's no room there).
pub fn keys(tool: Tool) -> Option<&'static str> {
    Some(match tool {
        Tool::Scale => {
            tl!("Handles resize by whole pixels: Shift keeps proportions, Alt scales from the center, \
             Ctrl gives sub-pixel sizes.\nInside the box: move (Ctrl: sub-pixel). Outside: rotate \
             (Shift: 15 degree steps). Pivot: drag to move (Ctrl: no snapping).")
        }
        Tool::Skew => {
            tl!("Side handle: slant. Corner handle: taper (perspective).\nInside the box: move \
             (Ctrl: sub-pixel). Outside: rotate (Shift: 15 degree steps).")
        }
        Tool::Distort => {
            tl!("Drag any corner or side handle freely.\nInside the box: move (Ctrl: sub-pixel). \
             Outside: rotate (Shift: 15 degree steps).")
        }
        _ => return None,
    })
}

pub fn inspector(app: &mut FireCraftApp, ui: &mut egui::Ui, tool: Tool) {
    ui.vertical(|ui| {
        ui.set_width(150.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::hover());
            crate::icons::paint(
                ui.painter(),
                Rect::from_center_size(r.center(), vec2(20.0, 20.0)),
                tool,
                true,
            );
            ui.label(egui::RichText::new(crate::i18n::tr_any(tool.label())).size(11.0));
        });
    });
    ui.separator();
    ui.vertical(|ui| {
        ui.label(match tool {
            Tool::Skew => tl!("Drag a side handle to slant; a corner handle to taper (perspective)."),
            Tool::Distort => tl!("Drag any corner or side handle freely."),
            _ => tl!("Drag a handle to resize (Shift: keep proportions, Alt: from the center, Ctrl: sub-pixel sizes)."),
        });
        ui.weak(tl!("Drag inside the box to move by whole pixels (Ctrl: sub-pixel), outside it to rotate (Shift: 15 degree steps) about the pivot. Drag the pivot to move it: it snaps to the box's corners, sides, and center (Ctrl: no snapping; Shift: grab the handle under the pivot)."));
        let has = app.session.active_doc().is_some_and(|d| !d.selection.is_empty());
        if !has {
            ui.weak(tl!("Select one or more objects first."));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drag(handle: Handle, q: [Pt; 4], start: Pt) -> Drag {
        Drag {
            handle,
            line: None,
            start_quad: q,
            drawn: None,
            pivot: centre(&q),
            start,
        }
    }

    /// Ctrl on a Scale handle gives a symbol the size it gives a bitmap, pixel for pixel, live and at
    /// the release; without Ctrl it stays on whole pixels, as Fireworks draws it.
    #[test]
    fn ctrl_resizes_a_symbol_like_a_bitmap() {
        use firecraft_doc::{Document, ElementKind, Placing, SymbolKind};
        use firecraft_raster::{Rgba, RgbaImage};
        let ctrl = egui::Modifiers { ctrl: true, ..Default::default() };
        let none = egui::Modifiers::default();
        let doc = |symbol: bool| {
            let mut img = RgbaImage::new(80, 60, Rgba::TRANSPARENT);
            for y in 10..50 {
                for x in 10..70 {
                    img.set(x, y, Rgba::new((x * 3) as u8, (y * 4) as u8, if (x / 5) % 2 == 0 { 250 } else { 20 }, 255));
                }
            }
            let mut d = DocState::new(Document::from_image(img, None));
            d.selection = vec![ElementRef::new(0, 0)];
            if symbol {
                d.convert_to_symbol("S", SymbolKind::Graphic).expect("a symbol");
            }
            d
        };
        // Drags `handle` through `stops`, Ctrl or not at each; the canvas while dragging and after.
        let pull = |d: &mut DocState, edit: &mut Option<TransformEdit>, handle: Handle, stops: &[(Pt, egui::Modifiers)]| {
            let e = sync(edit, d).expect("a box");
            let start = match handle {
                Handle::Edge(1) => mid(e.quad[1], e.quad[2]),
                _ => centre(&e.quad),
            };
            let held = drag(handle, e.quad, start);
            e.preview = Some(Preview::Exact);
            d.begin_live_edit("Transform");
            for (by, mods) in stops {
                drag_to(e, d, Tool::Scale, held, add(start, *by), *mods, Viewport::IDENTITY);
            }
            let live = d.doc.render(0);
            finish_drag(e, d, Tool::Scale, held);
            (live, d.doc.render(0))
        };
        let placing = |d: &DocState| match &d.element(d.selection[0]).expect("an object").kind {
            ElementKind::Instance { placing, .. } => *placing,
            _ => panic!("an instance"),
        };
        let (mut bitmap, mut symbol) = (doc(false), doc(true));
        assert_eq!(bitmap.doc.render(0), symbol.doc.render(0));
        let (mut e1, mut e2) = (None, None);
        let by = (-20.4, 0.0);
        let want = pull(&mut bitmap, &mut e1, Handle::Edge(1), &[(by, ctrl)]);
        let got = pull(&mut symbol, &mut e2, Handle::Edge(1), &[(by, ctrl)]);
        assert!(got == want && got.0 == got.1, "the same as a bitmap, while dragging and after");
        // Moved then in the same edit, it keeps its size and look.
        let (_, moved) = pull(&mut symbol, &mut e2, Handle::Move, &[((3.0, 0.0), none)]);
        assert_eq!(placing(&symbol), Placing::Exact);
        assert!((0..60).all(|y| (3..80).all(|x| moved.get(x, y) == got.1.get(x - 3, y))));
        // Ctrl let go before the end: whole pixels.
        let mut symbol = doc(true);
        let (_, released) = pull(&mut symbol, &mut None, Handle::Edge(1), &[(by, ctrl), (by, none)]);
        assert_ne!(placing(&symbol), Placing::Exact);
        assert_ne!(released, got.1);
        // Ctrl on the whole box: a sub-pixel move, not another size.
        let mut symbol = doc(true);
        pull(&mut symbol, &mut None, Handle::Move, &[((0.25, 0.0), ctrl)]);
        assert!(matches!(placing(&symbol), Placing::Moved(_)));
        let r = symbol.selection[0];
        let ElementKind::Instance { matrix, placing: p, .. } = &symbol.element(r).expect("an object").kind else { panic!() };
        assert_eq!(p.off_grid(matrix), (0.25, 0.0));
        // Resized without Ctrl from there, the sub-pixel place keeps its look.
        pull(&mut symbol, &mut None, Handle::Edge(1), &[((-10.0, 0.0), none)]);
        assert_eq!(placing(&symbol), Placing::Exact);
    }

    /// The user's mech (mechscene2_loop2.png, 2026-12-24): turned 45 degrees and back, it looks as
    /// it did, crisp, and shows at 88, 49 all along, where it is drawn (Fireworks MX).
    #[test]
    fn a_symbol_turned_and_turned_back_is_as_it_was() {
        use firecraft_doc::{Document, ElementKind, SymbolKind};
        use firecraft_raster::{Rgba, RgbaImage};
        let mut img = RgbaImage::new(103, 134, Rgba::TRANSPARENT);
        for y in 0..134_i64 {
            for x in (y / 4)..103 {
                img.set(x, y, Rgba::new((x * 2) as u8, y as u8, 40, 255));
            }
        }
        let mut d = DocState::new(Document::new(300, 260, 72.0, None));
        let bitmap = firecraft_doc::Bitmap { x: 100, y: 60, image: img };
        d.add_element(firecraft_doc::Element::new(ElementKind::Bitmap(bitmap)), "Bitmap");
        d.convert_to_symbol("S", SymbolKind::Graphic).expect("a symbol");
        let start = d.selected_elements();
        d.transform_from(&start, &Affine { a: 0.9, d: 0.9, e: 88.15 - 90.0, f: 48.7 - 54.0, ..Affine::IDENTITY }, "Scale");
        let before = d.doc.render(0);
        let drawn = Some((88.0, 49.0, 93.0, 121.0));
        assert_eq!(d.selection_shown_box(), drawn);
        let mut edit = None;
        for turn in [-1.0, 1.0] {
            // (Another edit each time, as after clicking elsewhere.)
            edit = None;
            let e = sync(&mut edit, &d).expect("a box");
            let c = centre(&e.quad);
            let held = drag(Handle::Rotate, e.quad, (c.0 + 100.0, c.1));
            e.preview = Some(Preview::Exact);
            d.begin_live_edit("Transform");
            let shift = egui::Modifiers { shift: true, ..Default::default() };
            drag_to(e, &mut d, Tool::Scale, held, (c.0 + 70.0, c.1 + turn * 71.0), shift, Viewport::IDENTITY);
            finish_drag(e, &mut d, Tool::Scale, held);
            assert_eq!(d.doc.render(0) == before, turn > 0.0);
            if turn < 0.0 {
                assert_eq!(d.selection_shown_box(), Some((59.0, 34.0, 151.0, 151.0)));
            }
        }
        assert_eq!(d.selection_shown_box(), drawn);
        // The fields say the same while it is dragged.
        if let Some(e) = &mut edit {
            e.drag = Some(drag(Handle::Move, e.quad, (0.0, 0.0)));
        }
        assert_eq!(dragged_shown(&edit, &d), drawn);
    }

    /// Ctrl on a handle of a symbol with hidden fractions (80 pixels at 90.5%: 72.4, drawn 73): the
    /// drag starts from the box it is drawn in, so the other sides stay on whole pixels.
    #[test]
    fn ctrl_resizes_from_the_box_a_symbol_is_drawn_in() {
        use firecraft_doc::{Document, SymbolKind};
        use firecraft_raster::{Rgba, RgbaImage};
        let mut d = DocState::new(Document::from_image(RgbaImage::new(80, 60, Rgba::new(9, 99, 200, 255)), None));
        d.selection = vec![ElementRef::new(0, 0)];
        d.convert_to_symbol("S", SymbolKind::Graphic).expect("a symbol");
        let start = d.selected_elements();
        d.transform_from(&start, &Affine { a: 0.905, d: 0.905, e: 2.2, f: 1.3, ..Affine::IDENTITY }, "Scale");
        let mut edit = None;
        let e = sync(&mut edit, &d).expect("a box");
        let at = mid(e.quad[1], e.quad[2]);
        let held = Drag { drawn: drawn_quad(e, &d), ..drag(Handle::Edge(1), e.quad, at) };
        e.preview = Some(Preview::Exact);
        d.begin_live_edit("Transform");
        let to = (60.5, at.1);
        drag_to(e, &mut d, Tool::Scale, held, to, egui::Modifiers { ctrl: true, ..Default::default() }, Viewport::IDENTITY);
        finish_drag(e, &mut d, Tool::Scale, held);
        let (x, y, w, h) = d.instance_rect(d.selection[0]).expect("a box");
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(near(x, 2.0) && near(y, 1.0) && near(x + w, 60.5) && near(h, 55.0), "{:?}", (x, y, w, h));
    }

    /// A document with a straight line 4 pixels thick, after one drag of its box.
    fn line_after(from: Pt, to: Pt, pulls: &[(Tool, Handle, Pt, Pt, bool)]) -> (Vec<Pt>, f64) {
        let mut d = DocState::new(firecraft_doc::Document::new(300, 300, 72.0, None));
        let o = firecraft_engine::ToolOptions {
            stroke: Some(firecraft_raster::Rgba::new(0, 0, 0, 255)),
            stroke_size: 4,
            ..Default::default()
        };
        d.add_line(from, to, &o);
        d.selection = vec![ElementRef::new(0, 0)];
        let mut slot = None;
        for &(tool, handle, start, p, alt) in pulls {
            let edit = sync(&mut slot, &d).expect("an edit");
            let drag = Drag { handle, line: edit.line, start_quad: edit.quad, drawn: None, pivot: pivot_of(edit), start };
            let q = dragged(tool, &drag, p, false, alt);
            edit.quad = snap_to_pixels(tool, handle, &drag.start_quad, q);
            finish_drag(edit, &mut d, tool, drag);
        }
        assert_eq!(d.history.labels().count(), 1 + pulls.len(), "each drag is a step");
        let Some(firecraft_doc::ElementKind::Path(path)) = d.element(ElementRef::new(0, 0)).map(|e| &e.kind) else {
            panic!("a path");
        };
        let round = |v: f64| (v * 1e3).round() / 1e3;
        let pts = path.contours[0].points.iter().map(|p| (round(p.x), round(p.y))).collect();
        (pts, path.stroke.as_ref().map_or(0.0, |s| round(s.diameter)))
    }

    /// Fireworks CS6, 2026-12-20: a line from 100,100 to 200,100 with each tool. Its box has no
    /// height, and the tools did nothing to it.
    #[test]
    fn straight_lines_transform() {
        let (a, b) = ((100.0, 100.0), (200.0, 100.0));
        // A quarter turn about the middle, from beside the line.
        let turn = (Tool::Scale, Handle::Rotate, (250.0, 100.0), (150.0, 200.0), false);
        assert_eq!(line_after(a, b, &[turn]), (vec![(150.0, 50.0), (150.0, 150.0)], 4.0));
        // Scale: the length only; the stroke by the square root of it (Fireworks: 4 to 5).
        let end = |tool, to| (tool, Handle::Corner(1), b, to, false);
        assert_eq!(line_after(a, b, &[end(Tool::Scale, (250.0, 130.0))]), (vec![a, (250.0, 100.0)], 4.899));
        let alt = (Tool::Scale, Handle::Edge(1), b, (220.0, 100.0), true);
        assert_eq!(line_after(a, b, &[alt]).0, [(80.0, 100.0), (220.0, 100.0)]);
        let left = (Tool::Scale, Handle::Corner(3), a, (50.0, 90.0), false);
        assert_eq!(line_after(a, b, &[left]).0, [(50.0, 100.0), b]);
        // Skew moves the end to the side, Distort anywhere.
        let (pts, width) = line_after(a, b, &[end(Tool::Skew, (200.0, 130.0))]);
        assert!(pts == [a, (200.0, 130.0)] && (width - 4.0).abs() < 0.1, "{pts:?} {width}");
        assert_eq!(line_after(a, b, &[end(Tool::Distort, (220.0, 130.0))]).0, [a, (220.0, 130.0)]);
        // Turned, then longer along itself, as one edit.
        let longer = (Tool::Scale, Handle::Corner(1), (150.0, 150.0), (170.0, 190.0), false);
        assert_eq!(line_after(a, b, &[turn, longer]).0, [(150.0, 50.0), (150.0, 190.0)]);
        // Upright ones.
        let (a, b) = ((100.0, 100.0), (100.0, 200.0));
        let turn = (Tool::Scale, Handle::Rotate, (100.0, 250.0), (0.0, 150.0), false);
        assert_eq!(line_after(a, b, &[turn]), (vec![(150.0, 150.0), (50.0, 150.0)], 4.0));
        let down = (Tool::Scale, Handle::Corner(2), b, (130.0, 240.0), false);
        assert_eq!(line_after(a, b, &[down]), (vec![a, (100.0, 240.0)], 4.733));
        // As a file had them (newLayerSketch_fc.png).
        assert_eq!(Line::of((26.0, 16.3, 7.1e-15, 10.5)), Some(Line::Down));
        assert_eq!(Line::of((20.8, 21.6, 10.1, 3.6e-15)), Some(Line::Across));
        assert_eq!((Line::of((0.0, 0.0, 5.0, 1.0)), Line::of((0.0, 0.0, 0.0, 0.0))), (None, None));
    }

    /// A straight line turns about the pivot where it was put: its end here.
    #[test]
    fn a_straight_lines_pivot_moves() {
        let mut d = DocState::new(firecraft_doc::Document::new(300, 300, 72.0, None));
        d.add_line((100.0, 100.0), (200.0, 100.0), &Default::default());
        d.selection = vec![ElementRef::new(0, 0)];
        let mut slot = None;
        let edit = sync(&mut slot, &d).expect("an edit");
        assert_eq!(pivot_of(edit), (150.0, 100.0));
        edit.pivot_uv = (0.0, 0.5);
        assert_eq!(pivot_of(edit), (100.0, 100.0));
    }

    #[test]
    fn drags_land_on_whole_pixels_without_ctrl() {
        // A box at a sub-pixel place (an earlier Ctrl transform): 10.3, 5 to 50.3, 25.
        let q = corners((10.3, 5.0, 40.0, 20.0));
        // The right edge (50.3) dragged to 70.6 moves 20 pixels to 70.3: the width changes by
        // whole pixels and the look of both edges stays; the left side stays at 10.3.
        let near = |a: [Pt; 4], b: [Pt; 4]| a.iter().zip(&b).all(|(p, q)| (p.0 - q.0).abs() < 1e-9 && (p.1 - q.1).abs() < 1e-9);
        let s = dragged(Tool::Scale, &drag(Handle::Edge(1), q, (50.3, 15.0)), (70.6, 15.0), false, false);
        let snapped = snap_to_pixels(Tool::Scale, Handle::Edge(1), &q, s);
        assert!(near(snapped, [(10.3, 5.0), (70.3, 5.0), (70.3, 25.0), (10.3, 25.0)]), "{snapped:?}");
        // A corner moves both its sides by whole pixels.
        let s = dragged(Tool::Scale, &drag(Handle::Corner(2), q, (50.3, 25.0)), (60.2, 33.7), false, false);
        let snapped = snap_to_pixels(Tool::Scale, Handle::Corner(2), &q, s);
        assert!(near(snapped, [(10.3, 5.0), (60.3, 5.0), (60.3, 34.0), (10.3, 34.0)]), "{snapped:?}");
        // A move goes by whole pixels, keeping the sub-pixel offset.
        let m = dragged(Tool::Scale, &drag(Handle::Move, q, (20.0, 10.0)), (22.6, 9.2), false, false);
        let snapped = snap_to_pixels(Tool::Scale, Handle::Move, &q, m);
        assert!((snapped[0].0 - 13.3).abs() < 1e-9 && snapped[0].1 == 4.0);
        // A turned box isn't snapped.
        let turned = [(10.0, 5.0), (40.0, 9.5), (36.0, 30.0), (6.0, 25.5)];
        let s = dragged(Tool::Scale, &drag(Handle::Edge(1), turned, (38.0, 19.7)), (45.3, 20.1), false, false);
        assert_eq!(snap_to_pixels(Tool::Scale, Handle::Edge(1), &turned, s), s);
    }

    /// A turned text keeps its turned box, and scales along it: Fireworks MX, 2026-12-17, dragged
    /// the right side of text at 30 degrees and changed only the first row of its matrix, in
    /// proportion (0.866025, 0.5 to 1.061885, 0.61308).
    #[test]
    fn a_turned_text_scales_along_its_own_box() {
        use firecraft_engine::text::{insert, new_text};
        let turned = Affine {
            a: 0.866025,
            b: 0.5,
            c: -0.5,
            d: 0.866025,
            e: 255.384758,
            f: -253.108891,
            ..Affine::IDENTITY
        };
        let mut d = DocState::new(firecraft_doc::Document::new(900, 560, 72.0, None));
        let r = d.start_new_text(new_text((500.0, 330.0, 700.0, 370.0), false, &firecraft_engine::ToolOptions::default()));
        d.change_text(r, |t| {
            insert(t, 0, "Rotated text here now", None);
            t.runs.iter_mut().for_each(|run| run.size = 20.0);
            t.matrix = turned;
        });
        d.commit_live_edit();
        let matrix = |d: &DocState| d.text_at(r).expect("a text").matrix;
        let mut edit = None;
        let e = sync(&mut edit, &d).expect("a box");
        let (u, v) = (sub(e.quad[1], e.quad[0]), sub(e.quad[3], e.quad[0]));
        assert!((u.1 / u.0 - 0.5 / 0.866025).abs() < 1e-6 && dot(u, v).abs() < 0.01, "turned: {:?}", e.quad);
        let size = |q: [Pt; 4]| (dot(sub(q[1], q[0]), sub(q[1], q[0])).sqrt(), dot(sub(q[3], q[0]), sub(q[3], q[0])).sqrt());
        assert!(size(e.quad).0 < 208.0, "as long as its lines, not its block");
        // Its right side, 40 px out along its own direction.
        let start = mid(e.quad[1], e.quad[2]);
        let g = drag(Handle::Edge(1), e.quad, start);
        let wider = 1.0 + 40.0 / size(e.quad).0;
        e.quad = dragged(Tool::Scale, &g, add(start, scale(u, 40.0 / size(e.quad).0)), false, false);
        finish_drag(e, &mut d, Tool::Scale, g);
        let m = matrix(&d);
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        assert!(near(m.a, 0.866025 * wider) && near(m.b, 0.5 * wider) && near(m.c, -0.5) && near(m.d, 0.866025), "{m:?}");
        assert!(m.is_affine());
        // Started afresh (another selection, a saved file) the box is where the drag left it.
        let left = edit.as_ref().expect("the edit").quad;
        edit = None;
        let e = sync(&mut edit, &d).expect("a box");
        assert!(e.quad.iter().zip(&left).all(|(a, b)| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01));
        // A move leaves the text's shape alone.
        let g = drag(Handle::Move, e.quad, start);
        e.quad = e.quad.map(|c| add(c, (12.0, -7.0)));
        let block = d.text_at(r).expect("a text").rect;
        finish_drag(e, &mut d, Tool::Scale, g);
        let (n, b) = (matrix(&d), d.text_at(r).expect("a text").rect);
        assert!(near(n.a, m.a) && near(n.b, m.b) && near(n.c, m.c) && near(n.d, m.d));
        let (p, q) = (m.apply(block.0, block.1), n.apply(b.0, b.1));
        assert!(near(q.0 - p.0, 12.0) && near(q.1 - p.1, -7.0));
    }

    /// Shift keeps a move inside the box to eight directions (FireCraft; as the Pointer).
    #[test]
    fn shift_move_keeps_to_eight_directions() {
        let q = corners((0.0, 0.0, 100.0, 50.0));
        let m = dragged(Tool::Scale, &drag(Handle::Move, q, (50.0, 25.0)), (100.0, 65.0), true, false);
        assert_eq!(m[0], (50.0, 50.0));
        let m = dragged(Tool::Skew, &drag(Handle::Move, q, (50.0, 25.0)), (110.0, 45.0), true, false);
        assert_eq!(m[0], (60.0, 0.0));
        let m = dragged(Tool::Scale, &drag(Handle::Move, q, (50.0, 25.0)), (110.0, 45.0), false, false);
        assert_eq!(m[0], (60.0, 20.0));
    }

    #[test]
    fn scale_skew_distort_shapes() {
        let q = corners((0.0, 0.0, 100.0, 50.0));
        // Scale: bottom-right corner to (200, 100) doubles the box.
        let s = dragged(
            Tool::Scale,
            &drag(Handle::Corner(2), q, (100.0, 50.0)),
            (200.0, 100.0),
            false,
            false,
        );
        assert_eq!(s, [(0.0, 0.0), (200.0, 0.0), (200.0, 100.0), (0.0, 100.0)]);
        // Skew: top edge dragged right by 20 slides only the top.
        let k = dragged(
            Tool::Skew,
            &drag(Handle::Edge(0), q, (50.0, 0.0)),
            (70.0, 3.0),
            false,
            false,
        );
        assert_eq!(k, [(20.0, 0.0), (120.0, 0.0), (100.0, 50.0), (0.0, 50.0)]);
        // Skew: top-right corner dragged right by 10 widens the top symmetrically.
        let t = dragged(
            Tool::Skew,
            &drag(Handle::Corner(1), q, (100.0, 0.0)),
            (110.0, 0.0),
            false,
            false,
        );
        assert_eq!(t, [(-10.0, 0.0), (110.0, 0.0), (100.0, 50.0), (0.0, 50.0)]);
        // Distort: one corner moves alone.
        let d = dragged(
            Tool::Distort,
            &drag(Handle::Corner(3), q, (0.0, 50.0)),
            (15.0, 70.0),
            false,
            false,
        );
        assert_eq!(d, [(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (15.0, 70.0)]);
        // Move.
        let m = dragged(
            Tool::Scale,
            &drag(Handle::Move, q, (10.0, 10.0)),
            (15.0, 12.0),
            false,
            false,
        );
        assert_eq!(m[0], (5.0, 2.0));
        // Rotate 90 degrees about a pivot at the top-left corner.
        let mut r = drag(Handle::Rotate, q, (10.0, 0.0));
        r.pivot = (0.0, 0.0);
        let rot = dragged(Tool::Scale, &r, (0.0, 10.0), false, false);
        assert!(
            (rot[1].0).abs() < 1e-9 && (rot[1].1 - 100.0).abs() < 1e-9,
            "{rot:?}"
        );
        assert!(rot[0].0.abs() < 1e-9 && rot[0].1.abs() < 1e-9);
    }

    #[test]
    fn pivot_snaps_unless_free() {
        let rect = (0.0, 0.0, 100.0, 50.0);
        let edit = TransformEdit {
            doc: 0,
            refs: Vec::new(),
            revision: 0,
            originals: Vec::new(),
            rect,
            line: None,
            from: None,
            quad: corners(rect),
            pivot_uv: (0.5, 0.5),
            drag: None,
            preview: None,
            instance: false,
            exact: false,
            dragged_exact: false,
            sub_pixel: false,
        };
        let vp = Viewport::IDENTITY;
        // 3 px from the top-right corner: snaps there.
        assert_eq!(pivot_at(&edit, (97.0, 2.0), vp, false), Some((1.0, 0.0)));
        // Ctrl: stays where it was dropped.
        let free = pivot_at(&edit, (97.0, 2.0), vp, true).unwrap();
        assert!((free.0 - 0.97).abs() < 1e-9 && (free.1 - 0.04).abs() < 1e-9);
        // Far from every snap point: free.
        let mid = pivot_at(&edit, (30.0, 20.0), vp, false).unwrap();
        assert!((mid.0 - 0.3).abs() < 1e-9);
    }
}

#[cfg(test)]
mod perspective_tests {
    use super::*;

    #[test]
    fn scaling_a_distorted_box_keeps_its_perspective() {
        // A perspective (non-parallelogram) box.
        let q: [Pt; 4] = [(10.0, 10.0), (110.0, 20.0), (100.0, 90.0), (0.0, 120.0)];
        // Grabbing a corner where it is changes nothing (the parallelogram math snapped it).
        let same = scale_box(&q, Handle::Corner(2), 2, q[2], false, false);
        for (a, b) in same.iter().zip(&q) {
            assert!((a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6, "{same:?}");
        }
        // Dragging it keeps the opposite corner and moves its neighbours along their sides.
        let moved = scale_box(&q, Handle::Corner(2), 2, (120.0, 110.0), false, false);
        assert!((moved[0].0 - q[0].0).abs() < 1e-6 && (moved[0].1 - q[0].1).abs() < 1e-6);
        let h = Affine::rect_to_quad((0.0, 0.0, 1.0, 1.0), q).expect("map");
        let inv = h.invert().expect("inverse");
        // Top-right stays on the top side (t = 0), bottom-left on the left side (s = 0).
        assert!(inv.apply(moved[1].0, moved[1].1).1.abs() < 1e-6);
        assert!(inv.apply(moved[3].0, moved[3].1).0.abs() < 1e-6);
    }
}
