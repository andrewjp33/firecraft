//! Painting on bitmaps: the Brush, Pencil, Eraser and Rubber Stamp (a live stroke; the stamp's own
//! part is in [`crate::stamp`]) and the Paint Bucket.
//!
//! Brush and Pencil strokes come from the same brush engine as path strokes
//! (`firecraft_doc::stroke_fw`). Every update renders only the area the new points can change;
//! a pixel's result depends only on the point sequence, not on the pieces it was rendered in.
//!
//! How the stroke is composed and the Eraser's dabs follow FirePixel's measurements
//! (`fp-engine/src/paint.rs` and `commands/bitmap.rs`, Apache-2.0; see ATTRIBUTION.md).

use firecraft_doc::element::PolyPoint;
#[cfg(test)]
use firecraft_doc::element::{PolyLine, StoredPolyline};
#[cfg(test)]
use firecraft_doc::{BezierPoint, Contour, Path};
use firecraft_doc::{Bitmap, Element, ElementKind, Fill, Stroke, stroke_fw};
use firecraft_doc::retouch::Way;
use firecraft_raster::blend::BlendMode;
use firecraft_raster::mask::Combine;
use firecraft_raster::wand::magic_wand;
use firecraft_raster::{Mask, Rgba, RgbaImage, WandOptions};
use firecraft_stroke::brush;

use crate::stamp::CloneInk;
use crate::{DocState, ElementRef, Tool, ToolOptions};

/// The tools that paint a stroke by dragging.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintTool {
    Brush,
    Pencil,
    Eraser,
    /// Begun with [`DocState::begin_stamp`], which knows where it copies from.
    RubberStamp,
}

impl PaintTool {
    fn label(self) -> &'static str {
        match self {
            // Fireworks MX's undo step names ("Brush Tool", "Eraser Tool" measured 2026-11-15,
            // "Rubber Stamp Tool" 2026-12-26).
            PaintTool::Brush => "Brush Tool",
            PaintTool::Pencil => "Pencil Tool",
            PaintTool::Eraser => "Eraser Tool",
            PaintTool::RubberStamp => "Rubber Stamp Tool",
        }
    }
}

/// Velocity Fireworks gives points without pointer timing (`VELf`, as FirePixel measured).
const PAINT_VELOCITY: f32 = 0.125;

/// A rectangle in stroke-buffer pixels: left, top, right, bottom (exclusive).
pub(crate) type Area = (i64, i64, i64, i64);

pub(crate) fn union(a: Option<Area>, b: Area) -> Area {
    a.map_or(b, |a| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
}

/// The Eraser's settings for one stroke.
#[derive(Clone, Debug)]
struct Erase {
    dab: Dab,
    /// 0..=1.
    opacity: f64,
}

/// The Eraser's tip, and the Rubber Stamp's: Fireworks' brush tip with the Edge as its
/// softness, with the bell curve when
/// round (single dabs of sizes 7 to 60 at Edge 2 to 100, measured in Fireworks MX, match exactly).
/// Computed once per stroke.
#[derive(Clone, Debug)]
pub(crate) struct Dab {
    /// Cells per side.
    cells: i64,
    half: f64,
    round: bool,
    /// Cover of each cell, row by row.
    cover: std::sync::Arc<Vec<f64>>,
    /// Each row's covered cells as runs, so erasing clears a fully covered run at once rather
    /// than cell by cell (a hard 400 px dab is 160 000 cells, one dab per pixel moved).
    rows: std::sync::Arc<Vec<Vec<CoverRun>>>,
}

/// Cells `from..to` of a dab row: all fully covered (`full`), or partly.
#[derive(Clone, Copy, Debug)]
struct CoverRun {
    from: i64,
    to: i64,
    full: bool,
}

impl Dab {
    pub(crate) fn new(size: f64, round: bool, edge: f64) -> Dab {
        let dp = size.max(1.0).round();
        // A round tip has one more row and column, on its far side.
        let cells = dp as i64 + i64::from(round);
        let rr = (dp * 8.0) as i64;
        let s = brush::softness_byte(dp, (edge.clamp(0.0, 100.0) * 10.0) as u32) as i64;
        let bell = brush::bell_table();
        let at = |i: i64| (2 * i + 1 - dp as i64) * 8;
        let cover: Vec<f64> = (0..cells)
            .flat_map(|y| (0..cells).map(move |x| (x, y)))
            .map(|(x, y)| brush::tip_value(at(x), at(y), rr, s, round, round, &bell) as f64 / 255.0)
            .collect();
        let rows = cover
            .chunks(cells.max(1) as usize)
            .map(|row| {
                let mut runs: Vec<CoverRun> = Vec::new();
                for (x, &c) in row.iter().enumerate() {
                    if c <= 0.0 {
                        continue;
                    }
                    let (x, full) = (x as i64, c >= 1.0);
                    match runs.last_mut() {
                        Some(r) if r.to == x && r.full == full => r.to = x + 1,
                        _ => runs.push(CoverRun { from: x, to: x + 1, full }),
                    }
                }
                runs
            })
            .collect();
        Dab {
            cells,
            half: dp / 2.0,
            round,
            cover: std::sync::Arc::new(cover),
            rows: std::sync::Arc::new(rows),
        }
    }

    /// Erase the dab at mouse pixel `p` from `keep`, a `w` x `h` plane of what's left of each
    /// pixel: each covered cell keeps `1 - cover` of it (fully covered runs are cleared at once;
    /// the same as cell by cell).
    fn erase(&self, p: (f64, f64), keep: &mut [f32], w: i64, h: i64) {
        self.runs(p, keep, w, h, |cells, covers| match covers {
            None => cells.fill(0.0),
            Some(covers) => {
                for (k, &c) in cells.iter_mut().zip(covers) {
                    *k *= 1.0 - c as f32;
                }
            }
        });
    }

    /// Add the dab at mouse pixel `p` to `cover`, a `w` x `h` plane of how much of each pixel is
    /// covered: what is still bare is covered in turn, rounded to a byte dab by dab (Fireworks
    /// MX's Rubber Stamp).
    pub(crate) fn add(&self, p: (f64, f64), cover: &mut [u8], w: i64, h: i64) {
        self.runs(p, cover, w, h, |cells, covers| match covers {
            None => cells.fill(255),
            Some(covers) => {
                for (v, &c) in cells.iter_mut().zip(covers) {
                    let c = (c * 255.0).round() as u32;
                    *v += (((255 - u32::from(*v)) * c * 2 + 255) / 510) as u8;
                }
            }
        });
    }

    /// Cells per side.
    pub(crate) fn width(&self) -> i32 {
        self.cells as i32
    }

    /// Call `f` for each run of cells the dab at mouse pixel `p` covers of the `w` x `h` plane:
    /// the plane's pixels, and their covers unless they are all fully covered.
    fn runs<T>(&self, p: (f64, f64), plane: &mut [T], w: i64, h: i64, mut f: impl FnMut(&mut [T], Option<&[f64]>)) {
        let (sx, sy) = self.origin(p);
        for (dy, runs) in self.rows.iter().enumerate() {
            let y = sy + dy as i64;
            if y < 0 || y >= h {
                continue;
            }
            let Some(row) = plane.get_mut((y * w) as usize..((y + 1) * w) as usize) else {
                continue;
            };
            let covers = self.cover.get(dy * self.cells as usize..).unwrap_or_default();
            for run in runs {
                let (a, b) = ((sx + run.from).max(0), (sx + run.to).min(w));
                if a >= b {
                    continue;
                }
                let Some(cells) = row.get_mut(a as usize..b as usize) else {
                    continue;
                };
                let covers = covers.get((a - sx) as usize..).unwrap_or_default();
                f(cells, (!run.full).then_some(covers));
            }
        }
    }

    /// The top-left cell of the dab at mouse pixel `p`. Odd sizes centre on that pixel; even
    /// ones on its left/top edge when round, on its right/bottom edge when square (measured).
    fn origin(&self, p: (f64, f64)) -> (i64, i64) {
        let start = |v: f64| {
            if self.round {
                (v - self.half).ceil() as i64
            } else {
                (v - self.half).floor() as i64 + 1
            }
        };
        (start(p.0), start(p.1))
    }

    /// Raise `cover` to the dab's at mouse pixel `p`: going over a pixel again adds nothing.
    pub(crate) fn raise(&self, p: (f64, f64), cover: &mut [u8], w: i64, h: i64) {
        self.runs(p, cover, w, h, |cells, covers| match covers {
            None => cells.fill(255),
            Some(covers) => {
                for (v, &c) in cells.iter_mut().zip(covers) {
                    *v = (*v).max((c * 255.0).round() as u8);
                }
            }
        });
    }

    pub(crate) fn bounds(&self, p: (f64, f64)) -> Area {
        let (sx, sy) = self.origin(p);
        (sx, sy, sx + self.cells, sy + self.cells)
    }

    /// Call `f(x, y, cover)` for each cell the dab at `p` covers.
    #[cfg(test)]
    fn each(&self, p: (f64, f64), mut f: impl FnMut(i64, i64, f64)) {
        let (sx, sy) = self.origin(p);
        for (i, &c) in self.cover.iter().enumerate() {
            if c > 0.0 {
                let i = i as i64;
                f(sx + i % self.cells, sy + i / self.cells, c);
            }
        }
    }
}

/// The end of a Shift-constrained line from `a` towards `b`: horizontal, vertical or diagonal.
pub(crate) fn constrained(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let m = dx.abs().max(dy.abs());
    if m == 0.0 {
        return a;
    }
    let k = (dy.atan2(dx) / std::f64::consts::FRAC_PI_4).round();
    let (s, c) = (k * std::f64::consts::FRAC_PI_4).sin_cos();
    let unit = |v: f64| {
        if v > 0.5 {
            1.0
        } else if v < -0.5 {
            -1.0
        } else {
            0.0
        }
    };
    (a.0 + unit(c) * m, a.1 + unit(s) * m)
}

/// Whether a stroke with `tool` can go on with the settings `b` as it began with `a`: only its
/// tip's size and edge differ, if anything.
fn same_but_tip(tool: PaintTool, a: &ToolOptions, b: &ToolOptions) -> bool {
    let (p, q) = (&a.paint, &b.paint);
    let mix = p.opacity == q.opacity && p.blend == q.blend;
    let ink = mix && p.preserve_transparency == q.preserve_transparency && a.stroke == b.stroke;
    match tool {
        PaintTool::Brush => {
            let stroke = |o: &ToolOptions| {
                ToolOptions { stroke_size: 1, stroke_softness: 0, ..o.clone() }.new_stroke(Rgba::BLACK)
            };
            ink && stroke(a) == stroke(b)
        }
        PaintTool::Pencil => {
            ink && p.pencil_anti_alias == q.pencil_anti_alias
                && p.pencil_auto_erase == q.pencil_auto_erase
                && (a.fill == b.fill || !p.pencil_auto_erase)
        }
        PaintTool::Eraser => p.eraser_opacity == q.eraser_opacity,
        PaintTool::RubberStamp => mix && p.stamp_entire_document == q.stamp_entire_document,
    }
}

fn eraser_dab(paint: &crate::PaintOptions) -> Dab {
    Dab::new(paint.eraser_size.max(1) as f64, paint.eraser_round, paint.eraser_edge as f64)
}

/// What a stroke that goes on with other settings after a pause takes over from the part before.
pub(crate) struct Earlier {
    target: ElementRef,
    /// Whether that part changed anything.
    changed: bool,
    /// On a Bitmap symbol: [`SymbolStroke::at_rest_now`](crate::symbol_paint::SymbolStroke::at_rest_now).
    shown: Option<RgbaImage>,
    /// Rubber Stamp: what it copies from, and where in it the canvas point (0, 0) is.
    source: Option<(RgbaImage, (i64, i64))>,
}

/// The ink there was when the current segment began.
#[derive(Clone, Debug)]
struct Mark {
    ink: Option<stroke_fw::LiveDraw>,
    keep: Vec<f32>,
}

/// A stroke in progress.
#[derive(Clone, Debug)]
pub struct LivePaint {
    tool: PaintTool,
    /// The settings its last part began with.
    options: ToolOptions,
    /// Rubber Stamp: the way from a painted pixel to the one it copies there.
    copy_from: Option<(i64, i64)>,
    /// Paused (P): it goes on with the next press.
    paused: bool,
    /// A part before this one, with other settings, changed something (`base` has it).
    changed: bool,
    pub(crate) target: ElementRef,
    /// Canvas position of the buffer's top-left pixel.
    origin: (i64, i64),
    /// The buffer before the stroke.
    base: RgbaImage,
    /// The size of what the stroke is drawn on: the buffer, or on some Bitmap symbols a sheet, which
    /// `origin`, `points`, `painted`, `keep` and so on are then in.
    board: (u32, u32),
    /// How far apart the Eraser's dabs are.
    dab_step: f64,
    /// The pixel selection, in buffer coordinates: painting stays inside it.
    clip: Option<Mask>,
    keep_alpha: bool,
    opacity: u8,
    blend: BlendMode,
    stroke: Option<Stroke>,
    erase: Option<Erase>,
    seed: u32,
    /// The segment being drawn (a pause begins a new one), canvas coordinates.
    points: Vec<(f64, f64)>,
    /// How many points the segments before had, and what they drew (`None`: this is the first).
    first: usize,
    mark: Option<Box<Mark>>,
    #[cfg(test)]
    segments: Vec<Vec<(f64, f64)>>,
    painted: Option<Area>,
    /// An area to redraw at the next update (what a restarted stroke covered).
    pending: Option<Area>,
    /// The stroke's ink so far (Brush, Pencil).
    ink: Option<stroke_fw::LiveDraw>,
    /// Rubber Stamp: the pixels copied so far.
    clone: Option<CloneInk>,
    /// Eraser: what's left of each buffer pixel so far, and the dab spacing carried over.
    keep: Vec<f32>,
    carry: f64,
    /// How many `points` have been drawn.
    fed: usize,
    /// Start again from the segment's first point at the next update.
    restart: bool,
    /// On a Bitmap symbol: its pixels, and the way there from the canvas.
    pub(crate) symbol: Option<Box<crate::symbol_paint::SymbolStroke>>,
}

impl LivePaint {
    #[cfg(test)]
    fn buffer_area(&self) -> Area {
        (0, 0, self.base.width() as i64, self.base.height() as i64)
    }

    /// Draw the points not yet drawn; the buffer area that changed.
    fn advance(&mut self) -> Option<Area> {
        let mut area = self.pending.take();
        // A lone click drew a dab that a drag's first dab replaces.
        if self.ink.is_some() && self.fed == 1 && self.points.len() > 1 && !self.restart {
            self.restart = true;
            area = self.painted.map(|p| union(area, p)).or(area);
        }
        if self.restart {
            self.restart = false;
            self.fed = 0;
            self.carry = 0.0;
            if let Some(mark) = &self.mark {
                self.ink.clone_from(&mark.ink);
                self.keep.clone_from(&mark.keep);
            } else {
                self.keep.iter_mut().for_each(|k| *k = 1.0);
                if let Some(ink) = &mut self.ink {
                    ink.reset();
                }
            }
        }
        if self.fed >= self.points.len() {
            return area;
        }
        let new = if self.ink.is_some() {
            self.feed_stroke()
        } else if self.clone.is_some() {
            self.feed_stamp()
        } else {
            self.feed_eraser()
        };
        self.fed = self.points.len();
        match (area, new) {
            (Some(a), Some(n)) => Some(union(Some(a), n)),
            (a, n) => a.or(n),
        }
    }

    /// Go on at a canvas point, not joined to what is drawn so far, with the tip `options` has.
    fn start_segment(&mut self, at: (f64, f64), options: &ToolOptions) {
        let pressed = self.symbol.as_mut().map_or(at, |s| s.press(at));
        if let (Some(ink), Some(c)) = (&mut self.ink, self.options.stroke) {
            // (The Pencil's tip has no settings.)
            if self.tool == PaintTool::Brush {
                let mut stroke = options.new_stroke(c);
                if let Some(s) = &self.symbol {
                    stroke.diameter = s.tip(stroke.diameter);
                }
                ink.start_segment(&stroke);
            } else if let Some(stroke) = &self.stroke {
                ink.start_segment(stroke);
            }
        }
        let tip = self.symbol.as_ref().map_or_else(|| options.paint.clone(), |s| s.tips(&options.paint));
        if let Some(e) = &mut self.erase {
            e.dab = eraser_dab(&tip);
        }
        if let Some(clone) = &mut self.clone {
            clone.start_segment(&tip);
        } else {
            self.mark = Some(Box::new(Mark { ink: self.ink.clone(), keep: self.keep.clone() }));
        }
        self.options = options.clone();
        self.first += self.points.len();
        #[cfg(test)]
        self.segments.push(self.points.clone());
        self.points = vec![pressed];
        self.fed = 0;
        self.carry = 0.0;
        self.restart = false;
        self.paused = false;
    }

    fn feed_stroke(&mut self) -> Option<Area> {
        let (ox, oy) = (self.origin.0 as f64, self.origin.1 as f64);
        let from = self.fed.saturating_sub(1);
        let (seed, first) = (self.seed, self.first);
        let mut pts: Vec<PolyPoint> = self
            .points
            .iter()
            .enumerate()
            .skip(from)
            .map(|(i, p)| PolyPoint {
                // Through the middle of the pixels under the mouse (measured in Fireworks MX).
                x: p.0.floor() + 0.5 - ox,
                y: p.1.floor() + 0.5 - oy,
                pressure: 1.0,
                velocity: PAINT_VELOCITY,
                seed: point_seed(seed, first + i),
            })
            .collect();
        // A lone click is a zero-length line.
        if let [only] = pts[..] {
            pts.push(PolyPoint {
                seed: point_seed(seed, first + 1),
                ..only
            });
        }
        self.ink.as_mut()?.feed(&pts)
    }

    fn feed_stamp(&mut self) -> Option<Area> {
        let clone = self.clone.as_mut()?;
        let (ox, oy) = self.origin;
        let mut pixels = self
            .points
            .iter()
            .skip(self.fed.saturating_sub(1))
            .map(|p| (p.0.floor() as i64 - ox, p.1.floor() as i64 - oy));
        let mut last = pixels.next()?;
        let mut area = if self.fed == 0 { clone.dab(last) } else { None };
        for p in pixels {
            if let Some(new) = clone.line(last, p) {
                area = Some(union(area, new));
            }
            last = p;
        }
        area
    }

    fn feed_eraser(&mut self) -> Option<Area> {
        let e = self.erase.clone()?;
        let (ox, oy) = (self.origin.0 as f64, self.origin.1 as f64);
        let centres: Vec<(f64, f64)> = self
            .points
            .iter()
            .skip(self.fed.saturating_sub(1))
            .map(|p| (p.0.floor() - ox, p.1.floor() - oy))
            .collect();
        let mut stamps = Vec::new();
        if self.fed == 0 {
            stamps.extend(centres.first().copied());
        }
        // One dab per (canvas) pixel along the stroke.
        for (&(ax, ay), &(bx, by)) in centres.iter().zip(centres.iter().skip(1)) {
            let len = (bx - ax).hypot(by - ay);
            if len <= 0.0 {
                continue;
            }
            let mut t = self.dab_step - self.carry;
            while t <= len {
                let f = t / len;
                stamps.push((ax + (bx - ax) * f, ay + (by - ay) * f));
                t += self.dab_step;
            }
            self.carry = (self.carry + len) % self.dab_step;
        }
        let (w, h) = (i64::from(self.board.0), i64::from(self.board.1));
        let mut area = None;
        for s in stamps {
            let (l, t, r, b) = e.dab.bounds(s);
            let clipped = (l.max(0), t.max(0), r.min(w), b.min(h));
            if clipped.2 > clipped.0 && clipped.3 > clipped.1 {
                area = Some(union(area, clipped));
            }
            e.dab.erase(s, &mut self.keep, w, h);
        }
        area
    }

    /// `stroke` as a path whose stored outline is exactly the stroke's points, a contour for each
    /// segment. A lone click is a zero-length line, and a stroke runs through the middle of the
    /// pixels under the mouse (measured in Fireworks MX: a level line stays one full row).
    #[cfg(test)]
    fn path(&self, stroke: &Stroke) -> Path {
        let (mut contours, mut lines, mut first) = (Vec::new(), Vec::new(), 0);
        for points in self.segments.iter().chain([&self.points]) {
            let mut pts: Vec<_> = points.iter().map(|p| (p.0.floor() + 0.5, p.1.floor() + 0.5)).collect();
            if pts.len() == 1 {
                pts.push(pts[0]);
            }
            contours.push(Contour {
                points: pts.iter().map(|p| BezierPoint::corner(p.0, p.1)).collect(),
                closed: false,
            });
            let point = |(i, p): (usize, &(f64, f64))| PolyPoint {
                x: p.0,
                y: p.1,
                pressure: 1.0,
                velocity: PAINT_VELOCITY,
                seed: point_seed(self.seed, first + i),
            };
            lines.push(PolyLine { points: pts.iter().enumerate().map(point).collect(), closed: false });
            first += points.len();
        }
        Path {
            pcl: Some(StoredPolyline {
                source: contours.clone(),
                lines,
            }),
            contours,
            fill: None,
            stroke: Some(stroke.clone()),
            rect: None,
            // Anchored to the canvas: the texture must not shift as the stroke grows.
            texture_origin: Some((0.0, 0.0)),
        }
    }

    /// The buffer area `area` with the whole stroke applied. `under`: on a Bitmap symbol, the
    /// picture a blend mode goes by, the stroke going onto the paint alone.
    fn render(&self, area: Area, math: firecraft_raster::ColorMath, under: Option<&RgbaImage>) -> RgbaImage {
        let (l, t, r, b) = area;
        let (w, h) = ((r - l) as u32, (b - t) as u32);
        let mut out = RgbaImage::new(w, h, Rgba::TRANSPARENT);
        out.copy_from(&self.base, -l, -t);
        if let Some(e) = &self.erase {
            self.erase_into(&mut out, area, e);
            return out;
        }
        let Some(mut layer) = self.layer(area) else { return out };
        let before = self.keep_alpha.then(|| out.clone());
        if let Some(clip) = &self.clip {
            for (i, px) in layer.pixels_mut().iter_mut().enumerate() {
                if px.a != 0 {
                    let m = clip.get(l + (i as i64 % w as i64), t + (i as i64 / w as i64)) as u32;
                    px.a = ((px.a as u32 * m + 127) / 255) as u8;
                }
            }
        }
        let (opacity, blend) = match under {
            Some(under) => (layer.blend_against(under, (l, t), self.opacity, self.blend, math), BlendMode::Normal),
            None => (self.opacity, self.blend),
        };
        out.draw_blend_at(&layer, (l, t), (l, t), opacity, blend, math);
        if let Some(before) = before {
            for (px, old) in out.pixels_mut().iter_mut().zip(before.pixels()) {
                *px = kept_alpha(*px, *old);
            }
        }
        out
    }

    /// What was drawn so far, in the buffer's `area`.
    fn layer(&self, area: Area) -> Option<RgbaImage> {
        let on = self.symbol.as_ref().and_then(|on| Some((on, on.sheet.as_ref()?)));
        let Some((on, sheet)) = on else {
            return match (&self.ink, &self.clone) {
                (Some(ink), _) => Some(ink.layer(area)),
                (None, Some(clone)) => Some(clone.layer(area)),
                (None, None) => None,
            };
        };
        let inside = on.in_symbol(area);
        if let Some(clone) = &self.clone {
            return clone.layer_on(sheet, inside);
        }
        let under = sheet.under(inside);
        Some(sheet.layer(&self.ink.as_ref()?.layer(under), (under.0, under.1), inside))
    }

    /// How much of the buffer's pixel (x, y) the eraser takes away, 0 to 1. Opacity applies to the
    /// whole stroke: overlapping dabs don't add up past it.
    fn erased(&self, x: i64, y: i64, opacity: f64) -> f64 {
        let at = y * i64::from(self.base.width()) + x;
        self.taken((x, y), self.keep.get(at as usize).copied().unwrap_or(1.0), opacity)
    }

    /// [`erased`](Self::erased) where the dabs left `left`.
    fn taken(&self, (x, y): (i64, i64), left: f32, opacity: f64) -> f64 {
        let inside = self.clip.as_ref().map_or(1.0, |m| f64::from(m.get(x, y)) / 255.0);
        (1.0 - f64::from(left)) * opacity * inside
    }

    fn erase_into(&self, out: &mut RgbaImage, area: Area, e: &Erase) {
        let (l, t, r, _) = area;
        let aw = r - l;
        for (i, px) in out.pixels_mut().iter_mut().enumerate() {
            let cover = self.erased(l + i as i64 % aw, t + i as i64 / aw, e.opacity);
            if cover > 0.0 {
                px.a = (px.a as f64 * (1.0 - cover)).round() as u8;
            }
        }
    }
}

fn point_seed(seed: u32, i: usize) -> u32 {
    let mut x = seed ^ (i as u32).wrapping_mul(0x9e37_79b9);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x.max(1)
}

/// Preserve Transparency: `new`'s colour with `old`'s opacity; a fully transparent pixel stays
/// exactly as it was.
fn kept_alpha(new: Rgba, old: Rgba) -> Rgba {
    if old.a == 0 { old } else { Rgba { a: old.a, ..new } }
}

/// The Pencil's stroke: one pixel wide.
fn pencil(color: Rgba, anti_alias: bool) -> Stroke {
    let name = if anti_alias { "bn_1-Pixel Anti-Aliased" } else { "bn_1-Pixel" };
    let preset = firecraft_doc::brush_presets::find("bc_Pencil", name)
        .unwrap_or_else(firecraft_doc::brush_presets::default_index);
    Stroke::from_preset(color, preset, 1.0)
}

pub(crate) fn percent(p: u8) -> u8 {
    ((p.min(100) as u32 * 255 + 50) / 100) as u8
}

impl DocState {
    pub fn is_painting(&self) -> bool {
        self.live_paint.is_some() || self.content_stroke.is_some()
    }

    /// The bitmap a stroke pressed at (`x`, `y`) paints into: the one with the pixel selection,
    /// the selected one, the one under the press; `None`: a new bitmap.
    pub(crate) fn paint_target(&self, x: f64, y: f64) -> Option<ElementRef> {
        match &self.pixels {
            // A marquee drawn with no bitmap being edited: a new bitmap.
            Some(p) => match p.target {
                Some(t) => Some(t).filter(|t| self.has_pixels(*t)),
                None => self.painting_target().filter(|_| self.works_on_painting()),
            },
            None => self.pixel_target(x, y),
        }
    }

    /// Start a stroke at the canvas point. `false` if there is nothing to paint on or with.
    pub fn begin_paint(&mut self, tool: PaintTool, x: f64, y: f64, opts: &ToolOptions) -> bool {
        self.begin_stroke(tool, x, y, opts, None, None)
    }

    /// [`begin_paint`](Self::begin_paint); `copy_from`: the Rubber Stamp's way from a painted
    /// pixel to the one it copies there. `earlier`: the stroke goes on after this part, in the same
    /// undo step.
    pub(crate) fn begin_stroke(
        &mut self,
        tool: PaintTool,
        x: f64,
        y: f64,
        opts: &ToolOptions,
        copy_from: Option<(i64, i64)>,
        earlier: Option<Earlier>,
    ) -> bool {
        if self.is_painting() || (tool == PaintTool::RubberStamp) != copy_from.is_some() {
            return false;
        }
        let on_symbol = match &earlier {
            Some(e) => Some(e.target).filter(|r| self.paints_on_symbol(*r)),
            None => self.symbol_paint_target(x, y),
        };
        if let Some(r) = on_symbol {
            return self.begin_symbol_stroke(r, tool, (x, y), opts, copy_from, earlier);
        }
        let paint = &opts.paint;
        let target = match &earlier {
            Some(e) => Some(e.target),
            None => self.paint_target(x, y),
        };
        if matches!(tool, PaintTool::Eraser | PaintTool::RubberStamp) && target.is_none() {
            return false;
        }
        // On the Erased Area only how opaque the paint is counts.
        let on_erased = target.is_some_and(|r| self.is_erased_area(r));
        let color = match tool {
            PaintTool::Eraser | PaintTool::RubberStamp => Rgba::TRANSPARENT,
            _ if on_erased => {
                let Some(c) = opts.stroke else { return false };
                Rgba { a: c.a, ..firecraft_doc::retouch::ERASED_COLOR }
            }
            PaintTool::Pencil if paint.pencil_auto_erase => {
                let Some(stroke) = opts.stroke else { return false };
                let under = target.and_then(|r| match self.element(r).map(|e| &e.kind) {
                    Some(ElementKind::Bitmap(b)) => {
                        b.image.get(x.floor() as i64 - b.x, y.floor() as i64 - b.y)
                    }
                    _ => None,
                });
                match (under, opts.fill) {
                    (Some(u), Some(fill)) if u == stroke => fill,
                    _ => stroke,
                }
            }
            _ => {
                let Some(c) = opts.stroke else { return false };
                c
            }
        };
        let stroke = match tool {
            PaintTool::Eraser | PaintTool::RubberStamp => None,
            PaintTool::Pencil => Some(pencil(color, paint.pencil_anti_alias)),
            PaintTool::Brush => Some(opts.new_stroke(color)),
        };
        let erase = (tool == PaintTool::Eraser).then(|| Erase {
            dab: eraser_dab(paint),
            opacity: paint.eraser_opacity.min(100) as f64 / 100.0,
        });

        // Use Entire Document copies from the picture as it looks, canvas color included.
        let goes_on = earlier.is_some();
        let (changed, source) = earlier.map_or((false, None), |e| (e.changed, e.source));
        let picture = (copy_from.is_some() && paint.stamp_entire_document && source.is_none())
            .then(|| self.doc.render_shown(self.frame()));

        // (A stroke that goes on has its live edit already.)
        if !goes_on {
            self.begin_live_edit(tool.label());
        }
        let (cw, ch) = (self.doc.width as i64, self.doc.height as i64);
        let keep_alpha = paint.preserve_transparency && matches!(tool, PaintTool::Brush | PaintTool::Pencil);
        let (target, new_bitmap, origin, base) = match target {
            Some(r) => {
                let Some(ElementKind::Bitmap(b)) = self.element(r).map(|e| &e.kind) else {
                    self.discard_live_edit();
                    return false;
                };
                let (bx, by, bw, bh) = (b.x, b.y, b.image.width() as i64, b.image.height() as i64);
                // Erasing or keeping transparency can't make the bitmap bigger; any other stroke
                // can, inside a pixel selection too (Fireworks MX edits a bitmap as if it covered
                // the canvas).
                if keep_alpha || tool == PaintTool::Eraser {
                    (r, false, (bx, by), b.image.clone())
                } else {
                    let (l, t) = (bx.min(0), by.min(0));
                    let (rr, bb) = ((bx + bw).max(cw), (by + bh).max(ch));
                    let mut buf = RgbaImage::new((rr - l) as u32, (bb - t) as u32, Rgba::TRANSPARENT);
                    buf.copy_from(&b.image, bx - l, by - t);
                    (r, false, (l, t), buf)
                }
            }
            None => {
                let buf = RgbaImage::new(cw.max(1) as u32, ch.max(1) as u32, Rgba::TRANSPARENT);
                let (layer, el) = self.place_for_pixels(ElementKind::Bitmap(Bitmap { x: 0, y: 0, image: buf.clone() }));
                let Some(r) = self.push_new(layer, vec![el]).pop() else {
                    self.discard_live_edit();
                    return false;
                };
                self.selection = vec![r];
                // A marquee drawn on empty canvas: the new bitmap is the one it applies to now.
                if let Some(p) = self.pixels.as_mut() {
                    p.target = Some(r);
                }
                (r, true, (0, 0), buf)
            }
        };
        if !new_bitmap {
            self.selection = vec![target];
            self.set_paint_buffer(target, origin, &base);
        }
        // The pixel selection, in buffer pixels: the stroke stays inside it.
        let clip = self
            .pixels
            .as_ref()
            .map(|p| p.local(origin.0, origin.1, base.width(), base.height()));
        let seed = point_seed(
            (self.revision as u32) ^ ((x * 16.0) as u32).rotate_left(11) ^ (y * 16.0) as u32,
            0,
        );
        let (bw, bh) = (base.width(), base.height());
        let ink = stroke
            .as_ref()
            .map(|s| stroke_fw::LiveDraw::new(s, bw, bh, (-(origin.0 as f64), -(origin.1 as f64))));
        let clone = copy_from.map(|(dx, dy)| {
            let (source, from) = match (source, picture) {
                (Some((s, at)), _) => (s, (at.0 + origin.0, at.1 + origin.1)),
                (None, Some(p)) => (p, (dx + origin.0, dy + origin.1)),
                (None, None) => (base.clone(), (dx, dy)),
            };
            CloneInk::new(paint, source, from, (bw, bh))
        });
        let keep = if erase.is_some() {
            vec![1.0; bw as usize * bh as usize]
        } else {
            Vec::new()
        };
        let shown = self.on_painting_layer(target);
        if let Some(e) = self.element_mut(target) {
            e.live = true;
            e.visible |= shown;
        }
        self.live_paint = Some(LivePaint {
            tool,
            options: opts.clone(),
            copy_from,
            paused: false,
            changed,
            target,
            origin,
            base,
            board: (bw, bh),
            dab_step: 1.0,
            clip,
            keep_alpha,
            opacity: match tool {
                PaintTool::Eraser => 255,
                // Cut, not rounded: 127 at 50% (measured).
                PaintTool::RubberStamp => (u32::from(paint.opacity.min(100)) * 255 / 100) as u8,
                PaintTool::Brush | PaintTool::Pencil => percent(paint.opacity),
            },
            blend: if on_erased && paint.blend != BlendMode::Erase { BlendMode::Normal } else { paint.blend },
            stroke,
            erase,
            seed,
            points: vec![(x, y)],
            first: 0,
            mark: None,
            #[cfg(test)]
            segments: Vec::new(),
            painted: None,
            pending: None,
            ink,
            clone,
            keep,
            carry: 0.0,
            fed: 0,
            restart: false,
            symbol: None,
        });
        self.flush_paint();
        true
    }

    /// [`begin_stroke`](Self::begin_stroke) on the Bitmap symbol that `target` is an instance of.
    fn begin_symbol_stroke(
        &mut self,
        target: ElementRef,
        tool: PaintTool,
        at: (f64, f64),
        opts: &ToolOptions,
        copy_from: Option<(i64, i64)>,
        earlier: Option<Earlier>,
    ) -> bool {
        let paint = &opts.paint;
        let keep_alpha = paint.preserve_transparency && matches!(tool, PaintTool::Brush | PaintTool::Pencil);
        let way = match tool {
            PaintTool::Eraser => Way::Erase,
            _ if paint.blend == BlendMode::Erase => Way::Replace,
            _ if keep_alpha => Way::Keep,
            _ => Way::Over,
        };
        // (Otherwise the symbol's pixels see to it.)
        let keep_alpha = keep_alpha && way == Way::Replace;
        let Some(mut on) = self.symbol_stroke(target, way) else { return false };
        on.resting = earlier.as_ref().and_then(|e| e.shown.clone());
        // The Pencil draws in the symbol's own pixels, a line one of them wide (the user's choice).
        match tool {
            PaintTool::Pencil => {}
            PaintTool::Brush => on.take_sheet(f64::from(opts.stroke_size)),
            PaintTool::Eraser => on.take_sheet(f64::from(paint.eraser_size)),
            PaintTool::RubberStamp => on.take_sheet(f64::from(paint.stamp_size)),
        }
        let point = on.press(at);
        let (origin, (bw, bh)) = on.board();
        let color = match tool {
            PaintTool::Eraser | PaintTool::RubberStamp => Rgba::TRANSPARENT,
            _ => {
                let Some(stroke) = opts.stroke else { return false };
                let under = on.point(at);
                let (px, py) = (under.0.floor() as i64 - on.work.origin.0, under.1.floor() as i64 - on.work.origin.1);
                match opts.fill {
                    Some(fill)
                        if tool == PaintTool::Pencil
                            && paint.pencil_auto_erase
                            && on.work.before().get(px, py) == Some(stroke) =>
                    {
                        fill
                    }
                    _ => stroke,
                }
            }
        };
        // The other tips are as big as on the canvas.
        let stroke = match tool {
            PaintTool::Eraser | PaintTool::RubberStamp => None,
            PaintTool::Pencil => Some(pencil(color, paint.pencil_anti_alias)),
            PaintTool::Brush => {
                let s = opts.new_stroke(color);
                Some(Stroke { diameter: on.tip(s.diameter), ..s })
            }
        };
        let tips = on.tips(paint);
        let erase = (tool == PaintTool::Eraser).then(|| Erase {
            dab: eraser_dab(&tips),
            opacity: f64::from(paint.eraser_opacity.min(100)) / 100.0,
        });
        let goes_on = earlier.is_some();
        let (changed, source) = earlier.map_or((false, None), |e| (e.changed, e.source));
        let clone = copy_from.map(|way| {
            if on.sheet.is_some() {
                let whole = paint.stamp_entire_document;
                let (source, at) = source.unwrap_or_else(|| {
                    if whole { (self.doc.render_shown(self.frame()), (0, 0)) } else { (on.work.before().clone(), on.work.origin) }
                });
                return CloneInk::new(&tips, source, at, (bw, bh)).through(on.copied(way, whole));
            }
            let (dx, dy) = on.vector(way);
            let (source, from) = match source {
                Some((s, at)) => (s, (at.0 + origin.0, at.1 + origin.1)),
                // Use Entire Document copies from the picture as it looks, at the symbol's size.
                None if paint.stamp_entire_document => {
                    let window = (origin.0 + dx, origin.1 + dy, origin.0 + dx + i64::from(bw), origin.1 + dy + i64::from(bh));
                    match on.symbol_part(self.doc.render_shown(self.frame()), window) {
                        Some(b) => (b.image, (origin.0 + dx - b.x, origin.1 + dy - b.y)),
                        None => (RgbaImage::new(1, 1, Rgba::TRANSPARENT), (0, 0)),
                    }
                }
                None => (on.work.before().clone(), (dx, dy)),
            };
            CloneInk::new(&tips, source, from, (bw, bh))
        });
        if !goes_on {
            self.begin_live_edit(tool.label());
        }
        self.selection = vec![target];
        let clip = self.pixels.as_ref().map(|p| on.selection(&p.mask, (p.x, p.y)));
        let seed = point_seed(
            (self.revision as u32) ^ ((point.0 * 16.0) as u32).rotate_left(11) ^ (point.1 * 16.0) as u32,
            0,
        );
        let ink = stroke
            .as_ref()
            .map(|s| stroke_fw::LiveDraw::new(s, bw, bh, (-(origin.0 as f64), -(origin.1 as f64))));
        self.live_paint = Some(LivePaint {
            tool,
            options: opts.clone(),
            copy_from,
            paused: false,
            changed,
            target,
            origin,
            base: on.work.base().clone(),
            board: (bw, bh),
            dab_step: on.sheet.as_ref().map_or(1.0, |s| s.scale),
            clip,
            keep_alpha,
            opacity: match tool {
                PaintTool::Eraser => 255,
                PaintTool::RubberStamp => (u32::from(paint.opacity.min(100)) * 255 / 100) as u8,
                PaintTool::Brush | PaintTool::Pencil => percent(paint.opacity),
            },
            blend: paint.blend,
            stroke,
            seed,
            points: vec![point],
            first: 0,
            mark: None,
            #[cfg(test)]
            segments: Vec::new(),
            painted: None,
            pending: None,
            ink,
            clone,
            keep: if erase.is_some() { vec![1.0; bw as usize * bh as usize] } else { Vec::new() },
            erase,
            carry: 0.0,
            fed: 0,
            restart: false,
            symbol: Some(Box::new(on)),
        });
        self.show_symbol_stroke(None);
        self.flush_paint();
        true
    }

    pub(crate) fn set_paint_buffer(&mut self, target: ElementRef, origin: (i64, i64), image: &RgbaImage) {
        if let Some(Element {
            kind: ElementKind::Bitmap(b),
            ..
        }) = self.element_mut(target)
        {
            b.x = origin.0;
            b.y = origin.1;
            b.image = image.clone();
        }
    }

    /// Extend the stroke to the canvas point; `constrain` (Shift) makes it one straight
    /// horizontal, vertical or diagonal line from the press. (Not the Rubber Stamp, which
    /// ignores Shift in Fireworks MX.)
    pub fn extend_paint(&mut self, x: f64, y: f64, constrain: bool) {
        let Some(live) = self.live_paint.as_mut() else {
            return;
        };
        let canvas = (x, y);
        if constrain && live.clone.is_none() {
            let Some(&start) = live.points.first() else { return };
            // (Level and upright on the canvas, however the symbol is turned.)
            let line = match &mut live.symbol {
                Some(s) => s.straight_to(constrained(s.pressed, canvas)),
                None => vec![constrained(start, canvas)],
            };
            live.points = [start].into_iter().chain(line).collect();
            // The old stroke goes too.
            live.pending = live.painted.map(|p| union(live.pending, p)).or(live.pending);
            live.restart = true;
            return;
        }
        for p in live.symbol.as_mut().map_or_else(|| vec![canvas], |s| s.go_on(canvas)) {
            if live.points.last() != Some(&p) {
                live.points.push(p);
            }
        }
    }

    /// Bring the bitmap up to date with the points given so far (once per screen update: a
    /// fast mouse delivers several points per frame).
    pub fn flush_paint(&mut self) {
        if let Some(area) = self.live_paint.as_mut().and_then(LivePaint::advance) {
            self.repaint(area);
        }
    }

    fn repaint(&mut self, area: Area) {
        let math = self.doc.color_math;
        let Some(live) = self.live_paint.as_mut() else {
            return;
        };
        let (l, t) = (area.0, area.1);
        if let Some(on) = &live.symbol {
            live.painted = Some(union(live.painted, area));
            let Some(area) = on.changed_by(area) else { return };
            let part = live.erase.is_none().then(|| {
                let blended = !matches!(live.blend, BlendMode::Normal | BlendMode::Erase);
                live.render(area, math, blended.then(|| on.work.before()))
            });
            let left = on.sheet.as_ref().filter(|_| part.is_none()).map(|s| s.values(&live.keep, 1.0, on.in_symbol(area)));
            let Some(mut on) = live.symbol.take() else { return };
            match (part, &live.erase, left) {
                (Some(part), ..) => on.work.paint(area, &part),
                (None, Some(e), Some(left)) => on.work.erase(area, |x, y| {
                    let at = (y - area.1) * (area.2 - area.0) + x - area.0;
                    live.taken((x, y), left.get(at as usize).copied().unwrap_or(1.0), e.opacity)
                }),
                (None, Some(e), None) => on.work.erase(area, |x, y| live.erased(x, y, e.opacity)),
                (None, None, _) => {}
            }
            live.symbol = Some(on);
            self.show_symbol_stroke(Some(area));
            return;
        }
        let part = live.render(area, math, None);
        live.painted = Some(union(live.painted, area));
        let target = live.target;
        let mut at = None;
        if let Some(Element {
            kind: ElementKind::Bitmap(b),
            ..
        }) = self.element_mut(target)
        {
            b.image.copy_from(&part, l, t);
            at = Some((b.x, b.y));
        }
        self.touch_part(at.map(|(bx, by)| (area.0 + bx, area.1 + by, area.2 + bx, area.3 + by)));
    }

    /// Only this part of the canvas changed (the bitmap painted on may be as big as the canvas).
    pub(crate) fn touch_part(&mut self, area: Option<Area>) {
        let before = self.revision;
        self.touch();
        self.paint_damage = area.map(|area| match self.paint_damage {
            Some((from, to, a)) if to == before => (from, self.revision, union(Some(a), area)),
            _ => (before, self.revision, area),
        });
    }

    /// Finish the stroke: one undo step; the bitmap shrinks to what it holds.
    pub fn end_paint(&mut self) {
        self.flush_paint();
        let Some(live) = self.live_paint.take() else {
            return;
        };
        if let Some(e) = self.element_mut(live.target) {
            e.live = false;
        }
        if let Some(on) = &live.symbol {
            self.end_symbol_stroke(live.target, on, live.changed);
            return;
        }
        let Some(Element {
            kind: ElementKind::Bitmap(b),
            ..
        }) = self.element(live.target)
        else {
            self.cancel_live_edit();
            return;
        };
        if !live.changed && b.image == live.base {
            // Nothing changed (say, Preserve Transparency over nothing): no undo step, no
            // empty bitmap left behind.
            self.cancel_live_edit();
            return;
        }
        // The bitmap shrinks to its pixels, margins it had before included: Fireworks MX does this
        // when bitmap editing ends after a Brush or Eraser stroke (measured 2026-11-15: a stroke
        // inside a 200x150 bitmap whose pixels cover 10,10 170x120 left it 10,10 170x120).
        // FireCraft has no bitmap mode to leave, so it happens at the end of each stroke.
        self.shrink_bitmap(live.target);
        self.touch();
        self.commit_live_edit();
    }

    /// The tool of the stroke being drawn or paused.
    pub fn stroke_tool(&self) -> Option<Tool> {
        if self.content_stroke.is_some() {
            return Some(Tool::ContentBrush);
        }
        self.live_paint.as_ref().map(|live| match live.tool {
            PaintTool::Brush => Tool::Brush,
            PaintTool::Pencil => Tool::Pencil,
            PaintTool::Eraser => Tool::Eraser,
            PaintTool::RubberStamp => Tool::RubberStamp,
        })
    }

    /// Whether the stroke is paused: the button can be let go, and the next press goes on with it.
    pub fn stroke_paused(&self) -> bool {
        self.live_paint.as_ref().is_some_and(|l| l.paused) || self.content_stroke.as_ref().is_some_and(|s| s.paused)
    }

    /// Whether the document shows another frame than the one the stroke is on.
    pub fn stroke_off_frame(&self) -> bool {
        self.is_painting() && self.live_edit.as_ref().is_some_and(|e| e.before.current_frame != self.doc.current_frame)
    }

    /// Pause the stroke being drawn, until [`resume_stroke`](Self::resume_stroke). Any other
    /// change to the document finishes it first.
    pub fn pause_stroke(&mut self) {
        self.flush_paint();
        if let Some(live) = &mut self.live_paint {
            live.paused = true;
        }
        if let Some(s) = &mut self.content_stroke {
            s.paused = true;
        }
    }

    /// Go on with the paused stroke at a canvas point, not joined to where it was paused, with the
    /// settings `opts`. It stays one stroke: where the parts cross, nothing is painted twice, also
    /// with another size or edge. With another color, opacity and so on the new part goes over
    /// the ones before.
    pub fn resume_stroke(&mut self, x: f64, y: f64, opts: &ToolOptions) {
        if !self.stroke_paused() {
            return;
        }
        if self.content_stroke.is_some() {
            self.resume_content_stroke(x, y, opts);
            return;
        }
        if let Some(live) = self.live_paint.as_mut().filter(|l| same_but_tip(l.tool, &l.options, opts)) {
            live.start_segment((x, y), opts);
            self.flush_paint();
            return;
        }
        let Some(mut live) = self.live_paint.take() else { return };
        let painted = match self.element(live.target).map(|e| &e.kind) {
            _ if live.symbol.is_some() => {
                live.symbol.as_ref().is_some_and(|on| self.store_symbol_stroke(on))
            }
            Some(ElementKind::Bitmap(b)) => b.image != live.base,
            _ => false,
        };
        let same_source = live.options.paint.stamp_entire_document == opts.paint.stamp_entire_document;
        let earlier = Earlier {
            target: live.target,
            changed: live.changed || painted,
            shown: live.symbol.as_ref().and_then(|on| on.at_rest_now()),
            source: live.clone.as_ref().filter(|_| same_source).map(|c| {
                let (source, from) = c.source();
                // (On a sheet it's where the source itself begins.)
                let on_sheet = live.symbol.as_ref().is_some_and(|on| on.sheet.is_some());
                let origin = if on_sheet { (0, 0) } else { live.origin };
                (source.clone(), (from.0 - origin.0, from.1 - origin.1))
            }),
        };
        if !self.begin_stroke(live.tool, x, y, opts, live.copy_from, Some(earlier)) {
            // Nothing to paint with (no stroke color): it stays paused.
            live.paused = true;
            self.live_paint = Some(live);
        }
    }

    /// Finish the stroke being drawn or paused, if there is one, as letting go of the button does.
    /// Returns what a Content-Aware Brush stroke came to.
    pub fn finish_stroke(&mut self) -> Option<crate::ContentFilled> {
        if !self.is_painting() {
            return None;
        }
        // It belongs to the frame it began on, wherever the document is by now.
        let frame = self.doc.current_frame;
        if let Some(edit) = &self.live_edit {
            self.doc.current_frame = edit.before.current_frame;
        }
        let filled = self.content_stroke.is_some().then(|| self.end_content_stroke());
        self.end_paint();
        self.doc.current_frame = frame.min(self.doc.frames.len().saturating_sub(1));
        filled
    }

    /// Abandon the stroke (Esc): the document returns to how it was.
    pub fn cancel_paint(&mut self) {
        if self.live_paint.take().is_some() | self.content_stroke.take().is_some() {
            self.cancel_live_edit();
        }
    }

    /// Paint Bucket click at a canvas point: fills the similar pixels connected to it (or the
    /// whole pixel selection with Fill Selection), or the path under the pointer, with the
    /// tools' fill: its color, gradient, pattern or Web Dither, and texture (Fireworks MX). A
    /// gradient or pattern is placed on what it fills, as on a new object: the path, or the
    /// filled pixels' box.
    pub fn paint_bucket(&mut self, x: f64, y: f64, opts: &ToolOptions) {
        self.bucket("Fill", x, y, None, opts);
    }

    /// Paint Bucket dragged from `a` to `b`: with a gradient fill, the gradient runs from `a`
    /// to `b`, as the Gradient tool's (Fireworks MX); otherwise a click at `a`.
    pub fn paint_bucket_drag(&mut self, a: (f64, f64), b: (f64, f64), opts: &ToolOptions) {
        self.bucket("Fill", a.0, a.1, Some((a, b)), opts);
    }

    /// The Paint Bucket's fill (`label`: the undo step's name), or the Gradient tool's.
    fn bucket(&mut self, label: &str, x: f64, y: f64, line: Option<((f64, f64), (f64, f64))>, opts: &ToolOptions) {
        if opts.fill.is_none() {
            return;
        }
        // The fill for what it fills, its gradient along the drag if dragged.
        let new_fill = |bounds| {
            let mut f = opts.new_fill(bounds)?;
            if let (Some(g), Some((a, b))) = (f.gradient.as_mut(), line)
                && a != b
            {
                crate::fills::place_gradient(g, a, b);
            }
            Some(f)
        };
        let hit = self.hit_test(x, y);
        let object_hit = hit.filter(|r| self.takes_fill(*r));
        // A drag places the fill on the selected path or text wherever it starts (Fireworks MX);
        // a click fills the path or text under it.
        let selected = line
            .filter(|(a, b)| a != b)
            .and_then(|_| self.paint_refs().into_iter().find(|r| self.takes_fill(*r)));
        if self.pixels.is_none()
            && let Some(r) = selected.or(object_hit)
        {
            if selected.is_none() {
                self.selection = vec![r];
            }
            let bounds = self.element(r).and_then(Element::bounds).unwrap_or((x, y, 1.0, 1.0));
            let fill = new_fill(bounds);
            // Fireworks MX's undo step name for the Paint Bucket ("Fill").
            self.edit(label, |s| {
                if s.editable_text_at(r).is_some() {
                    if let Some(f) = fill {
                        s.change_text(r, |t| fill_text(t, f));
                    }
                } else if let Some(ElementKind::Path(p)) = s.element_mut(r).map(|e| &mut e.kind) {
                    p.fill = fill;
                }
                s.repaint_shapes();
            });
            return;
        }
        if let Some(r) = self.paint_target(x, y).filter(|r| self.paints_on_symbol(*r)) {
            self.fill_symbol(label, r, (x, y), opts, &new_fill);
            return;
        }
        let Some((area, mask)) = self.bucket_mask(x, y, opts) else {
            return;
        };
        let Some(fill) = mask.bounds().and_then(|(mx, my, mw, mh)| {
            let (bx, by) = (area.bitmap.x + i64::from(mx), area.bitmap.y + i64::from(my));
            new_fill((bx as f64, by as f64, f64::from(mw), f64::from(mh))).map(|f| (f, bx, by, mw, mh))
        }) else {
            return;
        };
        let (fill, bx, by, mw, mh) = fill;
        // The fill drawn over the filled pixels' box once, its texture applied (from the box's
        // corner), then laid down through the mask.
        let mut shaded = RgbaImage::new(mw, mh, Rgba::TRANSPARENT);
        for y in 0..i64::from(mh) {
            for x in 0..i64::from(mw) {
                shaded.set(x, y, firecraft_doc::element::fill_color_at(&fill, (bx + x) as f64, (by + y) as f64));
            }
        }
        firecraft_doc::element::apply_fill_texture(&mut shaded, &fill, (bx as f64, by as f64), (bx, by));
        let shade = |x: f64, y: f64| shaded.get(x as i64 - bx, y as i64 - by).unwrap_or(fill.color);
        self.fill_area(label, area, &mask, opts, &shade);
    }

}

/// Fill `f` on text, as the Paint Bucket puts it: a gradient, pattern, dither or texture becomes the
/// text's fill; a plain colour is its characters' colour (text keeps colours per character).
fn fill_text(t: &mut firecraft_doc::Text, f: Fill) {
    let plain = f.gradient.is_none() && f.pattern.is_none() && f.dither.is_none() && f.texture_amount == 0;
    if plain {
        let (c, n) = (f.color, crate::text::char_count(t));
        crate::text::format(t, 0..n, &|run| run.color = c);
        t.runs.iter_mut().for_each(|run| run.color = c);
        t.fill = None;
    } else {
        t.fill = Some(f);
    }
}

impl DocState {
    /// Gradient tool on a bitmap, dragged from `a` to `b`: fills as the Paint Bucket does, with
    /// the tool's gradient.
    /// The Paint Bucket's tolerance, edge and Fill Selection, and the fill's texture too.
    pub fn gradient_bitmap(&mut self, a: (f64, f64), b: (f64, f64), opts: &ToolOptions) {
        self.bucket("Gradient", a.0, a.1, Some((a, b)), &opts.with_tool_gradient());
    }

    /// Gradient tool click: on pixels (a bitmap there, or a pixel selection), fills as the
    /// Paint Bucket does, with the gradient across the filled box (Fireworks MX); on a path, the
    /// path. With a selected gradient-filled object and no pixels under the pointer, it moves
    /// the gradient's round handle there instead.
    pub fn gradient_click(&mut self, x: f64, y: f64, opts: &ToolOptions) {
        let on_pixels = self.pixels.is_some()
            || self.hit_test(x, y).is_some_and(|r| self.has_pixels(r));
        if !on_pixels && let Some((sx, sy)) = self.selected_gradient().map(|(_, g)| g.start) {
            self.edit_gradient("Move Fill Handle", false, |g| g.translate(x - sx, y - sy));
            return;
        }
        self.bucket("Gradient", x, y, None, &opts.with_tool_gradient());
    }

    /// What a fill pressed at this point works on, and the pixels of it the fill can reach
    /// (`true`: all of them; otherwise only its opaque area).
    pub(crate) fn fill_target(&self, x: f64, y: f64) -> Option<(FillArea, bool)> {
        let (cw, ch) = (i64::from(self.doc.width.max(1)), i64::from(self.doc.height.max(1)));
        let canvas = || Bitmap { x: 0, y: 0, image: RgbaImage::new(cw as u32, ch as u32, Rgba::TRANSPARENT) };
        let Some(sel) = &self.pixels else {
            let Some(target) = self.pixel_target(x, y) else {
                // Nothing painted yet on the Painting layer: a new bitmap.
                return self.works_on_painting().then(|| (FillArea { target: None, bitmap: canvas() }, true));
            };
            let Some(ElementKind::Bitmap(b)) = self.element(target).map(|e| &e.kind) else {
                return None;
            };
            // An empty bitmap (Insert > Empty Bitmap) is all there until it is left.
            let fresh = self.is_empty_bitmap(target);
            if fresh && self.is_erased_area(target) {
                return Some((FillArea { target: Some(target), bitmap: canvas() }, true));
            }
            return Some((FillArea { target: Some(target), bitmap: b.clone() }, fresh));
        };
        // A pixel selection: Fireworks MX works on the bitmap being edited as if it covered the
        // canvas, so the selection can reach past its pixels. FireCraft grows it to cover the
        // selection, and trims it back after the fill.
        let mask_rect = (
            sel.x,
            sel.y,
            sel.x + sel.mask.width() as i64,
            sel.y + sel.mask.height() as i64,
        );
        let painting = || self.painting_target().filter(|_| self.works_on_painting());
        let Some(target) = sel.target.or_else(painting) else {
            // A marquee drawn on empty canvas: a new bitmap.
            let (l, t, r, b) = mask_rect;
            let bitmap = Bitmap {
                x: l,
                y: t,
                image: RgbaImage::new((r - l).max(1) as u32, (b - t).max(1) as u32, Rgba::TRANSPARENT),
            };
            return Some((FillArea { target: None, bitmap }, true));
        };
        let Some(ElementKind::Bitmap(b)) = self.element(target).map(|e| &e.kind) else {
            return None;
        };
        let old = (b.x, b.y, b.x + b.image.width() as i64, b.y + b.image.height() as i64);
        // Grown to cover the selection; the fill's shrink afterwards takes it back to its pixels.
        let (l, t, r, bb) = (
            old.0.min(mask_rect.0),
            old.1.min(mask_rect.1),
            old.2.max(mask_rect.2),
            old.3.max(mask_rect.3),
        );
        let mut image = RgbaImage::new((r - l) as u32, (bb - t) as u32, Rgba::TRANSPARENT);
        image.copy_from(&b.image, b.x - l, b.y - t);
        let bitmap = Bitmap { x: l, y: t, image };
        Some((FillArea { target: Some(target), bitmap }, true))
    }

    /// The bitmap a fill pressed at this point applies to, and which of its pixels.
    fn bucket_mask(&self, x: f64, y: f64, opts: &ToolOptions) -> Option<(FillArea, Mask)> {
        let (area, whole) = self.fill_target(x, y)?;
        let b = &area.bitmap;
        let selected = self.pixels.as_ref().map(|p| p.on(b));
        let at = (x.floor() as i64 - b.x, y.floor() as i64 - b.y);
        let mask = bucket_region(&b.image, at, selected, whole, &opts.paint)?;
        Some((area, mask))
    }

    /// Fill `mask` of `area` with `shade`: one undo step.
    fn fill_area(
        &mut self,
        label: &str,
        area: FillArea,
        mask: &Mask,
        opts: &ToolOptions,
        shade: &dyn Fn(f64, f64) -> Rgba,
    ) {
        let math = self.doc.color_math;
        let paint = &opts.paint;
        let opacity = percent(paint.opacity);
        let (blend, keep_alpha) = (paint.blend, paint.preserve_transparency);
        let FillArea { target, mut bitmap } = area;
        let (ox, oy) = (bitmap.x as f64, bitmap.y as f64);
        fill_masked(&mut bitmap.image, mask, (ox, oy), shade, opacity, blend, keep_alpha, math);
        if target.is_none() && opaque_bounds(&bitmap.image).is_none() {
            // Nothing to show (Preserve Transparency on a new bitmap, say): no empty object.
            return;
        }
        self.put_filled(label, FillArea { target, bitmap }, None);
    }

    /// Put a filled bitmap in its place: one undo step. A new one goes on top of `layer`, or of the
    /// current one, and becomes the bitmap being edited.
    pub(crate) fn put_filled(&mut self, label: &str, area: FillArea, layer: Option<usize>) {
        let FillArea { target, bitmap } = area;
        let shown = target.is_some_and(|t| self.on_painting_layer(t));
        self.edit(label, |s| {
            let r = match target {
                Some(t) => {
                    if let Some(Element {
                        kind: ElementKind::Bitmap(b),
                        visible,
                        ..
                    }) = s.element_mut(t)
                    {
                        *b = bitmap;
                        *visible |= shown;
                    }
                    t
                }
                None => {
                    let new = ElementKind::Bitmap(bitmap);
                    let (layer, new) = match layer {
                        Some(l) => (l, Element::new(new)),
                        None => s.place_for_pixels(new),
                    };
                    let Some(r) = s.push_new(layer, vec![new]).pop() else {
                        return;
                    };
                    s.selection = vec![r];
                    if let Some(p) = s.pixels.as_mut() {
                        p.target = Some(r);
                    }
                    r
                }
            };
            // Shrunk to its pixels, as Fireworks MX does when bitmap editing ends.
            s.shrink_bitmap(r);
        });
    }
}

/// What a fill works on (see [`DocState::fill_target`]).
pub(crate) struct FillArea {
    /// `None`: a new bitmap.
    pub(crate) target: Option<ElementRef>,
    /// Its pixels as the fill sees them (an edited bitmap grown to cover the selection).
    pub(crate) bitmap: Bitmap,
}

/// The pixels of `image` a fill pressed at its pixel (`px`, `py`) covers: `selected` whole with Fill
/// Selection, else the similar pixels connected to that one (inside the selection). `whole`: it can
/// reach all of the image, not only its opaque area.
pub(crate) fn bucket_region(
    image: &RgbaImage,
    (px, py): (i64, i64),
    selected: Option<Mask>,
    whole: bool,
    paint: &crate::PaintOptions,
) -> Option<Mask> {
    // Fireworks trims a bitmap to its opaque area, so what lies beyond it isn't part of it.
    let extent = if whole {
        Some((0, 0, image.width() as i64, image.height() as i64))
    } else {
        opaque_bounds(image)
    };
    let mask = match selected {
        Some(sel) if paint.bucket_fill_selection => sel,
        _ => {
            let inside = extent.is_some_and(|(l, t, r, bb)| px >= l && py >= t && px < r && py < bb);
            if !inside {
                return None;
            }
            let mut m = magic_wand(
                image,
                px,
                py,
                WandOptions {
                    tolerance: paint.bucket_tolerance,
                    edge: paint.bucket_edge,
                    aa_style: firecraft_raster::AntiAliasStyle::Classic,
                    close_gaps: 0,
                    contiguous: true,
                },
            );
            if let Some(sel) = selected {
                m.combine(&sel, Combine::Intersect);
            }
            if let Some((l, t, r, bb)) = extent {
                let w = image.width() as i64;
                for (i, v) in m.data_mut().iter_mut().enumerate() {
                    let (x, y) = (i as i64 % w, i as i64 / w);
                    if x < l || y < t || x >= r || y >= bb {
                        *v = 0;
                    }
                }
            }
            m
        }
    };
    (!mask.is_empty()).then_some(mask)
}

/// Paint `shade(canvas x, canvas y)` through `mask` (bitmap-sized).
#[allow(clippy::too_many_arguments)]
pub(crate) fn fill_masked(
    image: &mut RgbaImage,
    mask: &Mask,
    (ox, oy): (f64, f64),
    shade: &dyn Fn(f64, f64) -> Rgba,
    opacity: u8,
    blend: BlendMode,
    keep_alpha: bool,
    math: firecraft_raster::ColorMath,
) {
    let w = image.width() as usize;
    for (i, (px, &m)) in image.pixels_mut().iter_mut().zip(mask.data()).enumerate() {
        if m == 0 {
            continue;
        }
        let (x, y) = (i % w.max(1), i / w.max(1));
        let color = shade(ox + x as f64, oy + y as f64);
        let src = Rgba::new(
            color.r,
            color.g,
            color.b,
            ((color.a as u32 * m as u32 + 127) / 255) as u8,
        );
        let old = *px;
        *px = if blend == BlendMode::Normal {
            old.over(src, opacity)
        } else {
            blend.composite_at(old, src, opacity, math, (x as i64, y as i64))
        };
        if keep_alpha {
            *px = kept_alpha(*px, old);
        }
    }
}

/// The rectangle holding every non-transparent pixel.
pub(crate) fn opaque_bounds(image: &RgbaImage) -> Option<Area> {
    let w = image.width() as i64;
    let mut a = None;
    for (i, p) in image.pixels().iter().enumerate() {
        if p.a != 0 {
            let (x, y) = (i as i64 % w, i as i64 / w);
            a = Some(a.map_or((x, y, x + 1, y + 1), |(l, t, r, b): Area| {
                (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1))
            }));
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_doc::Document;

    const RED: Rgba = Rgba::new(255, 0, 0, 255);

    fn doc() -> DocState {
        DocState::new(Document::new(100, 80, 72.0, Some(Rgba::WHITE)))
    }

    fn options() -> ToolOptions {
        ToolOptions {
            stroke: Some(RED),
            fill: Some(Rgba::new(0, 0, 255, 255)),
            ..ToolOptions::default()
        }
    }

    fn add_bitmap(d: &mut DocState, x: i64, y: i64, w: u32, h: u32, c: Rgba) -> ElementRef {
        d.add_element(
            Element::new(ElementKind::Bitmap(Bitmap {
                x,
                y,
                image: RgbaImage::new(w, h, c),
            })),
            "Add",
        );
        d.selection[0]
    }

    fn bitmap(d: &DocState, r: ElementRef) -> Bitmap {
        match d.element(r).map(|e| &e.kind) {
            Some(ElementKind::Bitmap(b)) => b.clone(),
            other => panic!("not a bitmap: {other:?}"),
        }
    }

    fn line(d: &mut DocState, tool: PaintTool, a: (f64, f64), b: (f64, f64), o: &ToolOptions) -> bool {
        let began = d.begin_paint(tool, a.0, a.1, o);
        d.extend_paint(b.0, b.1, false);
        d.end_paint();
        began
    }

    #[test]
    fn brush_without_a_bitmap_makes_a_trimmed_one_and_undoes_in_one_step() {
        let mut d = doc();
        assert!(line(
            &mut d,
            PaintTool::Pencil,
            (10.0, 20.0),
            (30.0, 20.0),
            &options()
        ));
        let r = d.selection[0];
        let b = bitmap(&d, r);
        assert_eq!((b.x, b.y, b.image.height()), (10, 20, 1), "only the row it drew");
        assert!(b.image.width() <= 21);
        assert!(b.image.pixels().iter().any(|p| p.a != 0));
        d.undo();
        assert!(d.element(r).is_none());
    }

    #[test]
    fn painting_into_an_empty_bitmap_trims_it_to_the_stroke() {
        // Fireworks MX keeps it canvas-sized until bitmap editing ends, then trims it to the
        // pixels painted (an Empty Bitmap with a stroke: 17,10 63x43 on a 120 x 80 canvas);
        // FireCraft trims at the end of each stroke, as for a bitmap the stroke made itself.
        let mut d = doc();
        d.insert_empty_bitmap();
        let r = d.selection[0];
        let steps = d.history.labels().count();
        line(&mut d, PaintTool::Pencil, (10.0, 20.0), (30.0, 20.0), &options());
        assert_eq!(d.selection, vec![r], "the stroke went into the empty bitmap");
        assert_eq!(d.doc.layers[0].elements(0).len(), 1);
        let b = bitmap(&d, r);
        assert_eq!((b.x, b.y, b.image.height()), (10, 20, 1));
        assert!(!d.is_empty_bitmap(r));
        assert_eq!(d.history.labels().count(), steps + 1);
        d.selection.clear();
        d.drop_empty_bitmaps();
        assert_eq!(d.doc.layers[0].elements(0).len(), 1, "a painted bitmap stays");
        // Undoing the stroke brings back the empty bitmap, which goes when deselected.
        d.undo();
        d.selection.clear();
        d.drop_empty_bitmaps();
        assert!(d.doc.layers[0].elements(0).is_empty());
    }

    #[test]
    fn a_marquee_in_an_empty_bitmap_fills() {
        let mut d = doc();
        d.insert_empty_bitmap();
        let r = d.selection[0];
        let o = options();
        d.marquee((10.0, 10.0, 30.0, 25.0), false, &o, Combine::Replace);
        d.paint_bucket(15.0, 15.0, &o);
        let b = bitmap(&d, r);
        assert_eq!((b.x, b.y, b.image.width(), b.image.height()), (10, 10, 20, 15));
        assert!(b.image.pixels().iter().all(|p| *p == Rgba::new(0, 0, 255, 255)));
        // The pixel selection stays on the canvas where it was and covers the trimmed bitmap.
        let sel = d.pixels.as_ref().expect("still selected");
        let local = sel.on(&b);
        assert!(local.data().iter().all(|v| *v == 255));
    }

    #[test]
    fn a_stroke_on_the_selected_bitmap_extends_it_past_its_edge() {
        let mut d = doc();
        let r = add_bitmap(&mut d, 20, 20, 10, 10, Rgba::new(0, 255, 0, 255));
        let before = d.history.labels().count();
        line(&mut d, PaintTool::Pencil, (25.0, 25.0), (45.0, 25.0), &options());
        assert_eq!(d.history.labels().count(), before + 1);
        let b = bitmap(&d, r);
        assert_eq!((b.x, b.y, b.image.height()), (20, 20, 10), "keeps the old area");
        assert!(b.image.width() > 20, "grew to the right: {}", b.image.width());
        // Still its old content in the corner.
        assert_eq!(b.image.get(0, 0), Some(Rgba::new(0, 255, 0, 255)));
    }

    /// A wandering path that doubles back over itself.
    fn scribble() -> Vec<(f64, f64)> {
        (0..60)
            .map(|i| {
                let t = i as f64 * 0.37;
                (
                    120.0 + t.sin() * 70.0 * (t * 0.31).cos(),
                    90.0 + (t * 1.7).cos() * 50.0,
                )
            })
            .collect()
    }

    #[test]
    fn live_strokes_equal_drawing_the_whole_stroke() {
        // Added a few points at a time against one full render, for every preset.
        let pts = scribble();
        for (i, p) in firecraft_doc::brush_presets::BRUSH_PRESETS.iter().enumerate() {
            let o = ToolOptions {
                stroke_size: 30,
                stroke_preset: i,
                ..options()
            };
            let mut a = DocState::new(Document::new(240, 180, 72.0, Some(Rgba::WHITE)));
            a.begin_paint(PaintTool::Brush, pts[0].0, pts[0].1, &o);
            for (n, q) in pts.iter().enumerate().skip(1) {
                a.extend_paint(q.0, q.1, false);
                if n % 3 == 0 {
                    a.flush_paint();
                }
                // Paused twice on the way: going on with a click, then with a drag.
                if n == pts.len() / 3 || n == pts.len() / 3 + 1 {
                    a.pause_stroke();
                    a.resume_stroke(q.0 + 20.0, q.1 + 9.0, &o);
                }
            }
            a.flush_paint();
            let live = a.live_paint.as_ref().expect("painting");
            let area = live.buffer_area();
            let shown = live.ink.as_ref().expect("ink").layer(area);
            let stroke = live.stroke.as_ref().expect("stroke");
            let mut whole = RgbaImage::new(240, 180, Rgba::TRANSPARENT);
            stroke_fw::draw(&mut whole, &live.path(stroke), stroke, None, (0.0, 0.0));
            let differ = shown
                .pixels()
                .iter()
                .zip(whole.pixels())
                .filter(|(a, b)| a.a != b.a || (a.a != 0 && a != b))
                .count();
            assert_eq!(differ, 0, "{} / {}", p.category, p.name);
            a.end_paint();
        }
    }

    /// A 100 x 60 black bitmap on a canvas of that size, and a hard 11 px brush at 50% in red.
    fn half_red() -> (DocState, ToolOptions) {
        let mut d = DocState::new(Document::new(100, 60, 72.0, Some(Rgba::WHITE)));
        add_bitmap(&mut d, 0, 0, 100, 60, Rgba::BLACK);
        let mut o = ToolOptions { stroke_size: 11, stroke_softness: 0, ..options() };
        o.paint.opacity = 50;
        (d, o)
    }

    fn steps(d: &DocState) -> usize {
        d.history.labels().count()
    }

    fn red_at(d: &DocState, x: i64, y: i64) -> u8 {
        d.doc.render(d.frame()).get(x, y).map_or(0, |p| p.r)
    }

    /// Across at y 30, paused; the pointer wanders off; then down at x 50.
    fn paused_cross(d: &mut DocState, tool: PaintTool, o: &ToolOptions, then: &ToolOptions) {
        d.begin_paint(tool, 10.5, 30.5, o);
        d.extend_paint(90.5, 30.5, false);
        d.pause_stroke();
        assert!(d.stroke_paused() && d.is_painting());
        d.resume_stroke(50.5, 8.5, then);
        assert!(!d.stroke_paused());
        d.extend_paint(50.5, 52.5, false);
        d.flush_paint();
    }

    #[test]
    fn a_paused_stroke_goes_on_as_the_same_one() {
        let (mut d, o) = half_red();
        let before = steps(&d);
        paused_cross(&mut d, PaintTool::Brush, &o, &o);
        let shown = d.doc.render(0);
        d.end_paint();
        assert!(d.doc.render(0) == shown);
        assert_eq!(steps(&d), before + 1);
        let once = red_at(&d, 20, 30);
        assert!((120..=135).contains(&once), "{once}");
        assert_eq!((red_at(&d, 50, 12), red_at(&d, 50, 30)), (once, once), "no darker where the parts cross");
        assert_eq!(red_at(&d, 75, 15), 0, "nothing on the way from where it was paused");
        d.undo();
        assert_eq!(red_at(&d, 20, 30), 0);
        // Two strokes do add up.
        line(&mut d, PaintTool::Brush, (10.5, 30.5), (90.5, 30.5), &o);
        line(&mut d, PaintTool::Brush, (50.5, 8.5), (50.5, 52.5), &o);
        assert!(red_at(&d, 50, 30) > once + 40);
    }

    #[test]
    fn settings_changed_while_paused_count_from_there_on() {
        // Another size: still the same ink.
        let (mut d, o) = half_red();
        let mut then = o.clone();
        then.stroke_size = 21;
        paused_cross(&mut d, PaintTool::Brush, &o, &then);
        d.end_paint();
        let once = red_at(&d, 20, 30);
        assert_eq!((red_at(&d, 41, 12), red_at(&d, 50, 30), red_at(&d, 20, 38)), (once, once, 0));
        // Another color goes over the first part. One undo step all the same.
        let (mut d, o) = half_red();
        let before = steps(&d);
        let mut then = o.clone();
        then.stroke = Some(Rgba::new(0, 255, 0, 255));
        paused_cross(&mut d, PaintTool::Brush, &o, &then);
        // Shift still starts from where this part began, and leaves the first one.
        d.extend_paint(53.0, 50.5, true);
        d.end_paint();
        let at = |x, y| d.doc.render(0).get(x, y).map_or((0, 0), |p| (p.r, p.g));
        assert_eq!((at(20, 30), at(50, 12)), ((once, 0), (0, once)));
        assert!(at(50, 30).0 > 0 && at(50, 30).0 < once && at(50, 30).1 == once);
        assert_eq!(steps(&d), before + 1);
        // No color to go on with: it waits, and nothing is lost.
        let (mut d, o) = half_red();
        d.begin_paint(PaintTool::Brush, 10.5, 30.5, &o);
        d.extend_paint(90.5, 30.5, false);
        d.pause_stroke();
        d.resume_stroke(50.5, 8.5, &ToolOptions { stroke: None, ..o.clone() });
        assert!(d.stroke_paused());
        d.finish_stroke();
        assert_eq!((red_at(&d, 20, 30), red_at(&d, 50, 12)), (once, 0));
    }

    #[test]
    fn a_shift_line_after_a_pause_keeps_what_was_drawn() {
        for tool in [PaintTool::Brush, PaintTool::Pencil, PaintTool::Eraser] {
            let (mut d, o) = half_red();
            paused_cross(&mut d, tool, &o, &o);
            d.extend_paint(80.5, 9.5, true);
            d.end_paint();
            let was = Some(Rgba::BLACK);
            let now = d.doc.render(0);
            assert_ne!(now.get(20, 30), was, "{tool:?}: the first part");
            assert_ne!(now.get(75, 8), was, "{tool:?}: the straight line");
            assert_eq!(now.get(50, 50), was, "{tool:?}: what it replaces");
        }
    }

    #[test]
    fn an_eraser_or_stamp_goes_over_a_crossing_once_after_a_pause() {
        let (mut d, mut o) = half_red();
        (o.paint.eraser_size, o.paint.eraser_edge, o.paint.eraser_opacity) = (11, 0, 50);
        let mut then = o.clone();
        then.paint.eraser_size = 21;
        paused_cross(&mut d, PaintTool::Eraser, &o, &then);
        d.end_paint();
        let once = red_at(&d, 20, 30);
        assert!(once > 100);
        assert_eq!((red_at(&d, 42, 12), red_at(&d, 50, 30), red_at(&d, 20, 38)), (once, once, 0));

        // The Rubber Stamp copies what was there before the stroke, at the same distance.
        for opacity in [50, 80] {
            let mut d = DocState::new(Document::new(100, 60, 72.0, None));
            let r = add_bitmap(&mut d, 0, 0, 100, 60, Rgba::BLACK);
            d.edit("Colors", |s| {
                if let Some(ElementKind::Bitmap(b)) = s.element_mut(r).map(|e| &mut e.kind) {
                    (0..60).for_each(|y| (0..100).for_each(|x| b.image.set(x, y, Rgba::new(x as u8, y as u8, 200, 255))));
                }
            });
            let before = bitmap(&d, r);
            let mut o = options();
            (o.paint.stamp_size, o.paint.stamp_edge, o.paint.opacity) = (9, 0, 100);
            let mut source = crate::StampSource::default();
            d.pick_stamp_source(&mut source, 20.5, 20.5);
            assert!(d.begin_stamp(&mut source, 30.5, 30.5, &o));
            d.extend_paint(60.5, 30.5, false);
            d.pause_stroke();
            // Its source is now where the first part painted. With another opacity it begins anew
            // over that, but still copies the picture from before.
            let mut then = o.clone();
            then.paint.opacity = if opacity == 50 { 100 } else { opacity };
            d.resume_stroke(60.5, 40.5, &then);
            d.extend_paint(80.5, 40.5, false);
            d.end_paint();
            let share = if opacity == 50 { 100 } else { 80 };
            let (was, from) = (before.image.get(65, 40).unwrap(), before.image.get(55, 30).unwrap());
            let now = d.doc.render(0).get(65, 40).unwrap();
            let want = |a: u8, b: u8| i32::from(a) + (i32::from(b) - i32::from(a)) * share / 100;
            assert!((i32::from(now.r) - want(was.r, from.r)).abs() <= 1, "{now:?}");
            assert!((i32::from(now.g) - want(was.g, from.g)).abs() <= 1, "{now:?}");
        }
    }

    #[test]
    fn what_ends_a_paused_stroke() {
        let start = || {
            let (mut d, o) = half_red();
            d.begin_paint(PaintTool::Brush, 10.5, 30.5, &o);
            d.extend_paint(90.5, 30.5, false);
            d
        };
        // While the button is down Undo and Redo do nothing.
        let mut d = start();
        let before = steps(&d);
        d.undo();
        d.redo();
        assert!(d.is_painting() && steps(&d) == before);
        // Paused: Undo gives it up, Redo finishes it.
        d.pause_stroke();
        d.undo();
        assert!(!d.is_painting() && steps(&d) == before && red_at(&d, 20, 30) == 0);
        let mut d = start();
        d.pause_stroke();
        d.redo();
        assert!(!d.is_painting() && steps(&d) == before + 1 && red_at(&d, 20, 30) > 0);
        // Another command finishes it, and is a step of its own.
        let mut d = start();
        d.pause_stroke();
        d.duplicate(false);
        assert!(!d.is_painting());
        assert_eq!(d.history.labels().skip(before).count(), 2);
        assert_eq!(d.history.labels().nth(before), Some("Brush Tool"));
        d.undo();
        assert!(red_at(&d, 20, 30) > 0);
        d.undo();
        assert_eq!(red_at(&d, 20, 30), 0);
        // Finished from another frame it stays on its own.
        let mut d = start();
        let frame = d.doc.frames[0].clone();
        d.doc.frames.push(frame);
        for l in &mut d.doc.layers {
            let own = l.elements(0).to_vec();
            if let Some(list) = l.elements_mut(1) {
                *list = own;
            }
        }
        d.pause_stroke();
        d.doc.current_frame = 1;
        assert!(d.stroke_off_frame());
        d.finish_stroke();
        assert_eq!(d.doc.current_frame, 1);
        assert!(!d.is_painting() && steps(&d) == before + 1);
    }

    /// A stroke on a big canvas redraws only what it touched each update (it paints into a
    /// canvas-sized bitmap: without the hint every update redrew and uploaded 1920 x 1080), and
    /// that partial redraw is the same picture as a whole one.
    #[test]
    fn a_stroke_redraws_only_what_it_touches() {
        let o = ToolOptions {
            stroke_size: 10,
            ..options()
        };
        let mut d = DocState::new(Document::new(1920, 1080, 72.0, Some(Rgba::WHITE)));
        let mut cache = firecraft_doc::RenderCache::default();
        let mut shown = d.doc.render_cached(0, &mut cache);
        let mut drawn = d.revision;
        d.begin_paint(PaintTool::Brush, 300.0, 300.0, &o);
        for i in 1..=20 {
            d.extend_paint(300.0 + 8.0 * f64::from(i), 300.0 + 3.0 * f64::from(i), false);
            d.flush_paint();
            if let Some((from, to, area)) = d.paint_damage.take()
                && from == drawn
                && to == d.revision
            {
                cache.changed_within = Some(area);
            }
            shown = d.doc.render_cached(0, &mut cache);
            drawn = d.revision;
            if i > 1 {
                match cache.dirty {
                    firecraft_doc::Dirty::Rect { w, h, .. } => assert!(w < 40 && h < 40, "update {i}: {w} x {h}"),
                    other => panic!("update {i}: {other:?}"),
                }
            }
        }
        assert_eq!(shown, d.doc.render(0), "partial redraws add up to the picture");
    }

    /// Erasing a dab run by run leaves exactly what erasing it cell by cell does: hard and soft,
    /// round and square, odd and even sizes, hanging off every edge.
    #[test]
    fn dab_erase_matches_cell_by_cell() {
        let (w, h) = (90i64, 70i64);
        for (size, round, edge) in [(400.0, false, 0.0), (37.0, true, 0.0), (40.0, true, 50.0), (13.0, false, 100.0), (1.0, true, 0.0)] {
            let dab = Dab::new(size, round, edge);
            for p in [(45.0, 35.0), (2.0, 3.0), (88.0, 69.0), (-10.0, 30.0), (45.0, 75.0)] {
                let mut fast = vec![0.75f32; (w * h) as usize];
                let mut slow = fast.clone();
                dab.erase(p, &mut fast, w, h);
                dab.erase(p, &mut fast, w, h);
                for _ in 0..2 {
                    dab.each(p, |x, y, c| {
                        if x >= 0 && y >= 0 && x < w && y < h {
                            slow[(y * w + x) as usize] *= 1.0 - c as f32;
                        }
                    });
                }
                assert_eq!(fast, slow, "{size} {round} {edge} at {p:?}");
            }
        }
    }

    /// The Eraser on a canvas-sized bitmap redraws only what it touched too.
    #[test]
    fn erasing_redraws_only_what_it_touches() {
        let mut o = options();
        o.paint.eraser_size = 21;
        let mut d = DocState::new(Document::new(1920, 1080, 72.0, Some(Rgba::WHITE)));
        add_bitmap(&mut d, 0, 0, 1920, 1080, RED);
        let mut cache = firecraft_doc::RenderCache::default();
        let mut shown = d.doc.render_cached(0, &mut cache);
        let mut drawn = d.revision;
        d.begin_paint(PaintTool::Eraser, 300.0, 300.0, &o);
        for i in 1..=20 {
            d.extend_paint(300.0 + 8.0 * f64::from(i), 300.0 + 3.0 * f64::from(i), false);
            d.flush_paint();
            if let Some((from, to, area)) = d.paint_damage.take()
                && from == drawn
                && to == d.revision
            {
                cache.changed_within = Some(area);
            }
            shown = d.doc.render_cached(0, &mut cache);
            drawn = d.revision;
            // The first update redraws everything once: the bitmap starts being drawn live.
            match cache.dirty {
                _ if i == 1 => {}
                firecraft_doc::Dirty::Rect { w, h, .. } => assert!(w < 60 && h < 60, "update {i}: {w} x {h}"),
                other => panic!("update {i}: {other:?}"),
            }
        }
        assert_eq!(shown, d.doc.render(0), "partial redraws add up to the picture");
    }

    #[test]
    fn a_click_then_drag_equals_a_drag() {
        let o = ToolOptions {
            stroke_size: 20,
            ..options()
        };
        let image = |flush_first: bool| {
            let mut d = doc();
            d.begin_paint(PaintTool::Brush, 20.0, 20.0, &o);
            if flush_first {
                d.flush_paint();
            }
            d.extend_paint(60.0, 40.0, false);
            d.end_paint();
            bitmap(&d, d.selection[0]).image
        };
        assert_eq!(image(true), image(false));
    }

    #[test]
    fn live_eraser_does_not_depend_on_how_it_is_updated() {
        let pts = scribble();
        let run = |every: usize| {
            let mut o = options();
            o.paint.eraser_size = 21;
            o.paint.eraser_edge = 40;
            let mut d = DocState::new(Document::new(240, 180, 72.0, Some(Rgba::WHITE)));
            let r = add_bitmap(&mut d, 0, 0, 240, 180, RED);
            d.begin_paint(PaintTool::Eraser, pts[0].0, pts[0].1, &o);
            for (n, q) in pts.iter().enumerate().skip(1) {
                d.extend_paint(q.0, q.1, false);
                if n % every == 0 {
                    d.flush_paint();
                }
            }
            d.end_paint();
            bitmap(&d, r).image
        };
        assert_eq!(run(1), run(1000));
    }

    #[test]
    fn nothing_painted_leaves_nothing_behind() {
        let mut d = doc();
        let mut o = options();
        o.paint.preserve_transparency = true;
        let r = add_bitmap(&mut d, 20, 20, 10, 10, Rgba::TRANSPARENT);
        let steps = d.history.labels().count();
        line(&mut d, PaintTool::Pencil, (22.0, 22.0), (27.0, 22.0), &o);
        assert_eq!(d.history.labels().count(), steps);
        assert_eq!(bitmap(&d, r).image.width(), 10);
        // A stroke entirely off the canvas makes no bitmap.
        let count = d.doc.layers[0].elements(0).len();
        d.deselect();
        line(
            &mut d,
            PaintTool::Pencil,
            (-50.0, -50.0),
            (-40.0, -50.0),
            &options(),
        );
        assert_eq!(d.doc.layers[0].elements(0).len(), count);
    }

    #[test]
    fn painting_stays_inside_a_pixel_selection() {
        let mut d = doc();
        let r = add_bitmap(&mut d, 0, 0, 40, 40, Rgba::new(0, 255, 0, 255));
        let o = options();
        d.marquee((10.0, 10.0, 20.0, 20.0), false, &o, Combine::Replace);
        line(&mut d, PaintTool::Pencil, (0.0, 15.0), (39.0, 15.0), &o);
        let b = bitmap(&d, r);
        assert_eq!(b.image.get(5, 15), Some(Rgba::new(0, 255, 0, 255)), "outside");
        assert_ne!(b.image.get(15, 15), Some(Rgba::new(0, 255, 0, 255)), "inside");
    }

    #[test]
    fn eraser_needs_a_bitmap_and_removes_pixels() {
        let mut d = doc();
        let mut o = options();
        o.paint.eraser_size = 5;
        o.paint.eraser_round = false;
        assert!(!d.begin_paint(PaintTool::Eraser, 10.0, 10.0, &o));
        let r = add_bitmap(&mut d, 0, 0, 40, 40, RED);
        line(&mut d, PaintTool::Eraser, (5.0, 20.0), (35.0, 20.0), &o);
        let b = bitmap(&d, r);
        assert_eq!(b.image.get(20, 20).map(|p| p.a), Some(0));
        assert_eq!(b.image.get(20, 5).map(|p| p.a), Some(255));
        assert_eq!(b.image.width(), 40, "the eraser never resizes");
        // Half-strength erasing removes half, however much the dabs overlap.
        let r = add_bitmap(&mut d, 0, 0, 40, 40, RED);
        o.paint.eraser_opacity = 50;
        line(&mut d, PaintTool::Eraser, (5.0, 20.0), (35.0, 20.0), &o);
        assert_eq!(bitmap(&d, r).image.get(20, 20).map(|p| p.a), Some(128));
    }

    #[test]
    fn hard_square_eraser_covers_exactly_its_size() {
        // FirePixel's measurement: size 13, square, at y 150 clears rows 144..=156.
        let dab = Dab::new(13.0, false, 0.0);
        let mut rows = std::collections::BTreeSet::new();
        dab.each((60.0, 150.0), |_, y, _| {
            rows.insert(y);
        });
        assert_eq!(rows.first(), Some(&144));
        assert_eq!(rows.last(), Some(&156));
    }

    /// What a single click at x = 53 leaves of an opaque bitmap, along the row through the dab.
    fn dab_row(round: bool, size: u32, edge: u8, from: i64, to: i64) -> Vec<u8> {
        let mut d = doc();
        let mut o = options();
        o.paint.eraser_size = size;
        o.paint.eraser_round = round;
        o.paint.eraser_edge = edge;
        let r = add_bitmap(&mut d, 0, 0, 100, 80, RED);
        d.begin_paint(PaintTool::Eraser, 53.0, 40.0, &o);
        d.end_paint();
        let b = bitmap(&d, r);
        (from..to)
            .map(|x| b.image.get(x, 40).map_or(0, |p| p.a))
            .collect()
    }

    /// What a stroke along row 40 leaves in the rows from `from`.
    fn stroke_rows(round: bool, edge: u8, from: i64, to: i64) -> Vec<u8> {
        let mut d = doc();
        let mut o = options();
        o.paint.eraser_round = round;
        o.paint.eraser_edge = edge;
        let r = add_bitmap(&mut d, 0, 0, 100, 80, RED);
        line(&mut d, PaintTool::Eraser, (20.0, 40.0), (80.0, 40.0), &o);
        let b = bitmap(&d, r);
        (from..to)
            .map(|y| b.image.get(50, y).map_or(0, |p| p.a))
            .collect()
    }

    fn assert_close(got: &[u8], want: &[u8], tolerance: i32) {
        assert_eq!(got.len(), want.len());
        for (g, w) in got.iter().zip(want) {
            assert!(
                (*g as i32 - *w as i32).abs() <= tolerance,
                "{got:02X?} vs {want:02X?}"
            );
        }
    }

    #[test]
    fn square_eraser_dab_matches_fireworks_mx() {
        // Alpha left along the centre row, measured in Fireworks MX, from x = 46.
        let row = |size, edge, n: usize, want: &[u8]| {
            assert_close(&dab_row(false, size, edge, 46, 46 + n as i64), want, 1);
        };
        row(13, 10, 3, &[0xFF, 0x45, 0]);
        row(13, 25, 3, &[0xFF, 0xB0, 0x13]);
        row(13, 50, 5, &[0xFF, 0xD7, 0x89, 0x3A, 0]);
        row(13, 75, 7, &[0xFF, 0xE4, 0xB0, 0x7C, 0x47, 0x13, 0]);
        row(13, 100, 8, &[0xFF, 0xEB, 0xC4, 0x9C, 0x75, 0x4E, 0x27, 0]);
        row(13, 0, 3, &[0xFF, 0, 0]);
        // Size 30, centred between columns 53 and 54.
        assert_close(&dab_row(false, 30, 50, 38, 42), &[0xFF, 0xEE, 0xCC, 0xAA], 1);
        assert_close(&dab_row(false, 30, 100, 52, 56), &[0x19, 0x08, 0x08, 0x19], 1);
    }

    #[test]
    fn round_eraser_dab_matches_fireworks_mx() {
        // The far side has one more cell (x = 60 for size 13).
        let row = |edge, want: &[u8]| {
            assert_close(&dab_row(true, 13, edge, 46, 54), want, 1);
            assert_close(&dab_row(true, 13, edge, 60, 61), &[tail(edge)], 1);
        };
        fn tail(edge: u8) -> u8 {
            match edge {
                2 => 0xF6,
                10 => 0xF7,
                25 => 0xF8,
                50 => 0xF9,
                _ => 0xFA,
            }
        }
        row(2, &[0xFF, 0xA9, 0, 0, 0, 0, 0, 0]);
        row(10, &[0xFF, 0xBE, 0, 0, 0, 0, 0, 0]);
        row(25, &[0xFF, 0xD5, 0x43, 0, 0, 0, 0, 0]);
        row(50, &[0xFF, 0xE5, 0xA9, 0x16, 0, 0, 0, 0]);
        row(75, &[0xFF, 0xED, 0xCC, 0x8A, 0x1E, 0, 0, 0]);
        row(100, &[0xFF, 0xF1, 0xDD, 0xB8, 0x82, 0x46, 0x12, 0]);
        // Even sizes centre between columns 52 and 53.
        assert_close(
            &dab_row(true, 30, 100, 50, 56),
            &[0x1A, 0x09, 0, 0, 0x09, 0x1A],
            1,
        );
        assert_close(&dab_row(true, 7, 50, 49, 53), &[0xFF, 0xC9, 0x35, 0], 1);
        assert_close(&dab_row(true, 60, 100, 47, 52), &[0x22, 0x16, 0x0E, 0x05, 0], 1);
    }

    #[test]
    fn eraser_strokes_match_fireworks_mx() {
        // Rows above and below a stroke along row 40 (size 13), measured in Fireworks MX.
        assert_close(&stroke_rows(false, 100, 33, 37), &[0xFF, 0x58, 0x0C, 0x02], 3);
        assert_close(&stroke_rows(false, 50, 33, 36), &[0xFF, 0x1D, 0x01], 3);
        assert_close(&stroke_rows(false, 0, 33, 36), &[0xFF, 0, 0], 0);
        assert_close(&stroke_rows(true, 2, 33, 36), &[0xFF, 0x31, 0], 3);
        assert_close(&stroke_rows(true, 2, 46, 49), &[0x31, 0xDF, 0xFF], 3);
        assert_close(&stroke_rows(true, 50, 33, 36), &[0xFF, 0x96, 0x20], 3);
        assert_close(&stroke_rows(true, 50, 45, 48), &[0x20, 0x96, 0xE7], 3);
        assert_close(
            &stroke_rows(true, 100, 34, 39),
            &[0xB8, 0x6D, 0x25, 0x07, 0x01],
            3,
        );
    }

    #[test]
    fn pencil_auto_erase_draws_the_fill_colour_on_the_stroke_colour() {
        let mut d = doc();
        let mut o = options();
        o.paint.pencil_auto_erase = true;
        o.paint.pencil_anti_alias = false;
        let r = add_bitmap(&mut d, 0, 0, 20, 20, RED);
        line(&mut d, PaintTool::Pencil, (5.0, 5.0), (10.0, 5.0), &o);
        assert_eq!(bitmap(&d, r).image.get(7, 5), o.fill);
    }

    #[test]
    fn shift_constrains_to_a_straight_line() {
        assert_eq!(constrained((10.0, 10.0), (30.0, 12.0)), (30.0, 10.0));
        assert_eq!(constrained((10.0, 10.0), (12.0, 30.0)), (10.0, 30.0));
        assert_eq!(constrained((10.0, 10.0), (29.0, 31.0)), (31.0, 31.0));
        let mut d = doc();
        let o = options();
        d.begin_paint(PaintTool::Pencil, 10.0, 10.0, &o);
        d.extend_paint(20.0, 40.0, false);
        d.extend_paint(30.0, 11.0, true);
        d.end_paint();
        let b = bitmap(&d, d.selection[0]);
        assert_eq!(b.image.height(), 1, "the wandering part is gone");
    }

    #[test]
    fn bucket_fills_with_the_tools_gradient() {
        let mut d = doc();
        let mut o = options();
        o.set_fill_category("fc_Linear");
        let r = add_bitmap(&mut d, 0, 0, 40, 10, Rgba::new(10, 10, 10, 255));
        d.paint_bucket(3.5, 3.5, &o);
        let b = bitmap(&d, r);
        let g = o.fill_gradient.clone().unwrap();
        // Across the filled box, left to right: the gradient's first stop to its last.
        assert_eq!(b.image.get(0, 5), Some(g.colors[0].1));
        let end = g.colors[1].1;
        let last = b.image.get(39, 5).unwrap();
        assert!(last.r.abs_diff(end.r) < 10 && last.g.abs_diff(end.g) < 10, "{last:?} {end:?}");
        d.add_shape((50.0, 50.0, 70.0, 70.0), false, &options());
        let path = d.selection[0];
        d.deselect();
        d.paint_bucket(60.0, 60.0, &o);
        match d.element(path).map(|e| &e.kind) {
            Some(ElementKind::Path(p)) => assert!(p.fill.as_ref().is_some_and(|f| f.gradient.is_some())),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn bucket_drags_place_the_gradient() {
        let mut d = doc();
        let mut o = options();
        o.set_fill_category("fc_Linear");
        let r = add_bitmap(&mut d, 0, 0, 40, 40, Rgba::new(10, 10, 10, 255));
        // Top to bottom: a row is one color, a column changes.
        d.paint_bucket_drag((20.0, 10.0), (20.0, 30.0), &o);
        let b = bitmap(&d, r);
        assert_eq!(b.image.get(0, 20), b.image.get(39, 20));
        assert_ne!(b.image.get(20, 12), b.image.get(20, 28));
        d.add_shape((50.0, 50.0, 70.0, 70.0), false, &options());
        let path = d.selection[0];
        d.deselect();
        d.paint_bucket_drag((52.0, 55.0), (68.0, 55.0), &o);
        match d.element(path).map(|e| &e.kind) {
            Some(ElementKind::Path(p)) => {
                let g = p.fill.as_ref().and_then(|f| f.gradient.as_ref()).unwrap();
                assert_eq!((g.start, g.end), ((52.0, 55.0), (68.0, 55.0)));
            }
            other => panic!("{other:?}"),
        }
    }

    /// Selected text takes the Gradient tool's and the Paint Bucket's drag wherever it starts,
    /// off the text too (Fireworks MX); the Paint Bucket's click on text colours it.
    #[test]
    fn selected_text_takes_a_dragged_gradient_from_anywhere() {
        let mut d = doc();
        let o = options();
        let t = crate::text::new_text((20.0, 20.0, 21.0, 50.0), true, &o);
        let r = d.start_new_text(t);
        d.change_text(r, |t| crate::text::insert(t, 0, "Text", None));
        d.finish_text(r, true, true);
        d.selection = vec![r];
        let gradient_of = |d: &DocState| {
            d.text_at(r)
                .and_then(|t| t.fill.as_ref())
                .and_then(|f| f.gradient.as_ref())
                .map(|g| (g.start, g.end))
        };
        // The Gradient tool, dragged on empty canvas.
        assert!(d.gradient_drag((150.0, 150.0), (150.0, 190.0), &o));
        assert_eq!(gradient_of(&d), Some(((150.0, 150.0), (150.0, 190.0))));
        assert_eq!(d.selection, vec![r]);
        // The Paint Bucket with a gradient fill, dragged on empty canvas.
        let mut linear = options();
        linear.set_fill_category("fc_Linear");
        d.paint_bucket_drag((120.0, 10.0), (180.0, 10.0), &linear);
        assert_eq!(gradient_of(&d), Some(((120.0, 10.0), (180.0, 10.0))));
        // A Paint Bucket click on the text with a plain colour: its characters take it.
        let mut red = options();
        red.fill = Some(Rgba::new(200, 0, 0, 255));
        let (x, y, w, h) = d.element(r).and_then(Element::bounds).unwrap();
        d.deselect();
        d.paint_bucket(x + w / 2.0, y + h / 2.0, &red);
        let t = d.text_at(r).unwrap();
        assert!(t.fill.is_none());
        assert!(t.runs.iter().all(|run| run.color == Rgba::new(200, 0, 0, 255)));
    }

    /// The Gradient tool draws the tools' fill gradient, not a gradient of its own.
    #[test]
    fn gradient_tool_uses_the_fill_gradient() {
        let mut d = doc();
        let mut o = options();
        o.set_fill_category("fc_Radial");
        assert_eq!(o.tool_gradient().kind, firecraft_raster::gradient::GradientKind::Radial);
        let r = add_bitmap(&mut d, 0, 0, 40, 40, Rgba::new(10, 10, 10, 255));
        d.gradient_bitmap((20.0, 20.0), (35.0, 20.0), &o);
        let b = bitmap(&d, r);
        // Radial: the same color left and right of the center, and above it.
        assert_eq!(b.image.get(10, 20), b.image.get(30, 20));
        assert_eq!(b.image.get(20, 10), b.image.get(20, 30));
        let mut solid = options();
        solid.fill_for_gradient_tool();
        assert!(solid.fill_gradient.is_some(), "choosing the tool makes the fill a gradient");
    }

    /// A color picked with Alt held is the Paint Bucket's; the Gradient tool keeps its gradient.
    #[test]
    fn a_picked_color_leaves_the_gradient_tool_its_gradient() {
        let mut d = doc();
        let mut o = options();
        o.set_fill_category("fc_Radial");
        let gradient = o.tool_gradient();
        let green = Rgba::new(30, 180, 80, 255);
        o.pick_fill(green);
        assert_eq!(o.tool_gradient(), gradient);
        let with = o.with_tool_gradient();
        assert_eq!((with.fill_category.as_str(), with.fill_gradient), ("fc_Radial", Some(gradient)));
        let r = add_bitmap(&mut d, 0, 0, 40, 40, Rgba::new(10, 10, 10, 255));
        d.paint_bucket(20.5, 20.5, &o);
        assert_eq!(bitmap(&d, r).image.get(3, 3), Some(green));
        assert_eq!(bitmap(&d, r).image.get(20, 20), Some(green));
    }

    /// A Gradient tool click fills as the bucket does (the similar pixels, or the pixel
    /// selection), with the gradient across what it fills and the fill's texture.
    #[test]
    fn gradient_clicks_fill_like_the_bucket() {
        let mut d = doc();
        let mut o = options();
        o.set_fill_category("fc_Linear");
        let r = add_bitmap(&mut d, 0, 0, 40, 10, Rgba::new(10, 10, 10, 255));
        d.marquee((10.0, 0.0, 30.0, 10.0), false, &o, Combine::Replace);
        o.paint.bucket_fill_selection = true;
        d.gradient_click(15.5, 5.5, &o);
        let b = bitmap(&d, r);
        let g = o.fill_gradient.clone().unwrap();
        assert_eq!(b.image.get(10, 5), Some(g.colors[0].1), "the gradient starts at the selection's left");
        assert_eq!(b.image.get(5, 5), Some(Rgba::new(10, 10, 10, 255)), "outside the selection");
        assert_ne!(b.image.get(10, 5), b.image.get(29, 5));
    }

    #[test]
    fn bucket_fills_connected_similar_pixels_only() {
        let mut d = doc();
        let o = options();
        let r = add_bitmap(&mut d, 0, 0, 30, 10, Rgba::new(10, 10, 10, 255));
        // A wall at x = 15.
        d.edit("wall", |s| {
            if let Some(Element {
                kind: ElementKind::Bitmap(b),
                ..
            }) = s.element_mut(r)
            {
                for y in 0..10 {
                    b.image.set(15, y, Rgba::new(250, 250, 250, 255));
                }
            }
        });
        d.paint_bucket(3.5, 3.5, &o);
        let b = bitmap(&d, r);
        assert_eq!(b.image.get(5, 5), o.fill);
        assert_eq!(b.image.get(20, 5), Some(Rgba::new(10, 10, 10, 255)));
    }

    #[test]
    fn bucket_fills_a_whole_selection_and_paths() {
        let mut d = doc();
        let mut o = options();
        o.paint.bucket_fill_selection = true;
        let r = add_bitmap(&mut d, 0, 0, 30, 30, Rgba::new(10, 10, 10, 255));
        d.marquee((5.0, 5.0, 10.0, 10.0), false, &o, Combine::Replace);
        d.paint_bucket(7.5, 7.5, &o);
        let b = bitmap(&d, r);
        assert_eq!(b.image.get(7, 7), o.fill);
        assert_eq!(b.image.get(15, 15), Some(Rgba::new(10, 10, 10, 255)));
        d.deselect();
        d.add_shape((40.0, 40.0, 60.0, 60.0), false, &options());
        let path = d.selection[0];
        d.deselect();
        d.paint_bucket(50.0, 50.0, &o);
        match d.element(path).map(|e| &e.kind) {
            Some(ElementKind::Path(p)) => {
                assert_eq!(p.fill.as_ref().map(|f| f.color), o.fill);
            }
            other => panic!("{other:?}"),
        }
    }
}
