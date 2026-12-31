//! The Content-Aware Brush on the canvas: the stroke, the filling that goes on beside it, and the
//! marching ants around what was brushed (the engine's `content_brush` does the rest; see
//! docs/behavior/content-aware-fill.md).
//!
//! What was brushed is filled on another thread, one job at a time, so neither the pointer nor the
//! ants wait for it: each job takes what has come since the last. Once the brush rests, the whole
//! area is filled again at once, which fits better; that is then what letting go keeps. The web
//! build has no threads: there the jobs run in between, with pauses for the pointer.

use std::rc::Rc;

use egui::Pos2;
use firecraft_engine::{ContentFilled, DocState, ToolOptions};
use firecraft_raster::trace::Outline;

use crate::Viewport;

/// Seconds without anything new brushed after which the brush is at rest.
const REST: f64 = 0.15;

/// One document's stroke in progress, as the UI needs it.
#[derive(Default)]
pub struct Brushing {
    /// The area as of this version, and when it last grew.
    version: u64,
    grew: f64,
    /// Its outline, with where it is on the canvas.
    outline: Option<(Rc<Outline>, (i64, i64))>,
    /// No new job before this time (the web build's pauses).
    #[cfg(target_arch = "wasm32")]
    not_before: f64,
}

/// Mouse input for the stroke, while the tool is chosen or a stroke goes on. Returns what it came
/// to when it ended, or why it can't begin.
pub fn input(
    b: &mut Brushing,
    d: &mut DocState,
    chosen: bool,
    resp: &egui::Response,
    options: &ToolOptions,
    vp: Viewport,
) -> Option<ContentFilled> {
    let ctx = &resp.ctx;
    let (now, pressed, down, cancel) = ctx.input(|i| {
        (i.time, i.pointer.primary_pressed(), i.pointer.primary_down(), i.key_pressed(egui::Key::Escape))
    });
    let press = ctx.input(|i| i.pointer.press_origin()).or(resp.hover_pos()).filter(|_| chosen && pressed && resp.hovered());
    if let Some(pos) = press
        && d.stroke_paused()
    {
        let (x, y) = vp.to_doc(pos);
        d.resume_stroke(x, y, options);
    } else if let Some(pos) = press
        && !d.is_painting()
    {
        let (x, y) = vp.to_doc(pos);
        *b = Brushing { grew: now, ..Default::default() };
        if let Err(why) = d.begin_content_stroke(x, y, options) {
            return Some(why);
        }
    }
    if !d.is_content_brushing() {
        // It may have been finished elsewhere, while it was paused.
        if b.outline.is_some() {
            *b = Brushing::default();
        }
        return None;
    }
    if cancel {
        *b = Brushing::default();
        d.cancel_paint();
        ctx.request_repaint();
        return None;
    }
    follow_pointer(d, resp, options, vp, |d, (x, y)| d.extend_content_stroke(x, y));
    if d.content_version() != b.version {
        b.version = d.content_version();
        b.grew = now;
        b.outline = d.content_area().map(|(mask, at)| (Rc::new(Outline::new(&mask)), at));
    }
    let working = d.take_content_work(false);
    if !down && !d.stroke_paused() {
        *b = Brushing::default();
        ctx.request_repaint();
        return Some(d.end_content_stroke());
    }
    let rests = now - b.grew > REST;
    if !working && b.may_start(now) && let Some(job) = d.content_job(rests) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (tell, out) = std::sync::mpsc::channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                // Not taken when the stroke was cancelled meanwhile.
                let _ = tell.send(job.run());
                ctx.request_repaint();
            });
            d.await_content_work(out);
        }
        #[cfg(target_arch = "wasm32")]
        {
            let start = instant::Instant::now();
            d.content_work_done(job.run());
            // As long again and half for the pointer.
            b.not_before = now + 2.5 * start.elapsed().as_secs_f64();
        }
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(30));
    None
}

/// What a stroke is told in a frame.
pub enum Step {
    Move(Pos2),
    /// P.
    Pause,
}

/// What happened to the pointer and P this frame while the button was down, in order; whether it is
/// down now, and where the pointer is.
pub fn pointer_steps(ctx: &egui::Context) -> (Vec<Step>, bool, Option<Pos2>) {
    let keys_free = !ctx.egui_wants_keyboard_input();
    ctx.input(|i| {
        let step = |e: &egui::Event| match e {
            egui::Event::PointerMoved(p) => Some(Step::Move(*p)),
            egui::Event::Key { key: egui::Key::P, pressed: true, repeat: false, modifiers: m, .. }
                if keys_free && !(m.ctrl || m.alt || m.command) =>
            {
                Some(Step::Pause)
            }
            _ => None,
        };
        // Only while the button is down: not the way to the press, nor from where it was let go.
        let button = |e: &egui::Event, down: bool| {
            matches!(e, egui::Event::PointerButton { button: egui::PointerButton::Primary, pressed, .. } if *pressed == down)
        };
        let from = i.events.iter().rposition(|e| button(e, true)).map_or(0, |n| n + 1);
        let events = i.events.iter().skip(from).take_while(|e| !button(e, false));
        let steps: Vec<Step> = events.filter_map(step).collect();
        (steps, i.pointer.primary_down(), i.pointer.latest_pos())
    })
}

/// What happened to the pointer and P this frame, in order: the stroke follows the pointer
/// (`extend`), P pauses it, and P again, with the button still down, goes on where the pointer is by
/// then. (After letting go, the next press goes on.)
pub fn follow_pointer(
    d: &mut DocState,
    resp: &egui::Response,
    options: &ToolOptions,
    vp: Viewport,
    mut extend: impl FnMut(&mut DocState, (f64, f64)),
) {
    let (steps, down, mut at) = pointer_steps(&resp.ctx);
    for step in steps {
        match step {
            Step::Move(pos) => {
                at = Some(pos);
                if !d.stroke_paused() {
                    extend(d, vp.to_doc(pos));
                }
            }
            Step::Pause if !d.stroke_paused() => d.pause_stroke(),
            Step::Pause => {
                if let Some(pos) = at.filter(|_| down) {
                    let (x, y) = vp.to_doc(pos);
                    d.resume_stroke(x, y, options);
                }
            }
        }
    }
}

impl Brushing {
    #[cfg(not(target_arch = "wasm32"))]
    #[allow(clippy::unused_self)]
    fn may_start(&self, _now: f64) -> bool {
        true
    }

    #[cfg(target_arch = "wasm32")]
    fn may_start(&self, now: f64) -> bool {
        now >= self.not_before
    }

    /// Around what was brushed, for the marching ants.
    pub fn outline(&self) -> Option<(Rc<Outline>, (i64, i64))> {
        self.outline.clone()
    }
}
