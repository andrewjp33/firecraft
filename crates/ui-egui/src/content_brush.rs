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
use firecraft_engine::{ContentFilled, ContentWork, DocState, ToolOptions};
use firecraft_raster::trace::Outline;

use crate::Viewport;

/// Seconds without anything new brushed after which the brush is at rest.
const REST: f64 = 0.15;

/// One document's stroke in progress, as the UI needs it.
#[derive(Default)]
pub struct Brushing {
    /// The job out on another thread.
    out: Option<std::sync::mpsc::Receiver<ContentWork>>,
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
    if chosen
        && pressed
        && resp.hovered()
        && !d.is_painting()
        && let Some(pos) = ctx.input(|i| i.pointer.press_origin()).or(resp.hover_pos())
    {
        let (x, y) = vp.to_doc(pos);
        *b = Brushing { grew: now, ..Default::default() };
        if let Err(why) = d.begin_content_stroke(x, y, options) {
            return Some(why);
        }
    }
    if !d.is_content_brushing() {
        return None;
    }
    if cancel {
        // A job still out has nobody to tell.
        *b = Brushing::default();
        d.cancel_paint();
        ctx.request_repaint();
        return None;
    }
    let moved: Vec<Pos2> = ctx.input(|i| {
        let at = |e: &egui::Event| if let egui::Event::PointerMoved(p) = e { Some(*p) } else { None };
        i.events.iter().filter_map(at).collect()
    });
    for pos in moved {
        let (x, y) = vp.to_doc(pos);
        d.extend_content_stroke(x, y);
    }
    if d.content_version() != b.version {
        b.version = d.content_version();
        b.grew = now;
        b.outline = d.content_area().map(|(mask, at)| (Rc::new(Outline::new(&mask)), at));
    }
    if let Some(out) = &b.out {
        // Let go: what is still out comes first, then the engine fills what is left to.
        let work = if down { out.try_recv().map_err(|e| e == std::sync::mpsc::TryRecvError::Disconnected) } else { out.recv().map_err(|_| true) };
        match work {
            Ok(work) => {
                b.out = None;
                d.content_work_done(work);
            }
            Err(true) => b.out = None,
            Err(false) => {}
        }
    }
    if !down {
        *b = Brushing::default();
        ctx.request_repaint();
        return Some(d.end_content_stroke());
    }
    let rests = now - b.grew > REST;
    if b.out.is_none() && b.may_start(now) && let Some(job) = d.content_job(rests) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (tell, out) = std::sync::mpsc::channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                // Not taken when the stroke was cancelled meanwhile.
                let _ = tell.send(job.run());
                ctx.request_repaint();
            });
            b.out = Some(out);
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
