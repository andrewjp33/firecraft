//! The Selection Brush on the canvas (the engine's `selection_brush` makes the selection; see
//! docs/behavior/selection.md, "Selection Brush"): the stroke, and the selection as it would become,
//! which the marching ants show while it's drawn.

use egui::{Event, PointerButton};
use firecraft_engine::{DocState, MarqueeStroke, PixelSelection, ToolOptions};

use crate::Viewport;
use crate::content_brush::Step;

/// A stroke being drawn on one document.
#[derive(Clone)]
pub struct Brushing {
    stroke: MarqueeStroke,
    /// The selection it makes, as of this version of the stroke and of the document.
    shown: Option<PixelSelection>,
    of: (u32, u64),
    /// Paused (P): the document's selection has it, and the next press goes on with it.
    paused: bool,
}

impl Brushing {
    fn new(stroke: MarqueeStroke, d: &DocState) -> Self {
        Self { shown: d.marquee_stroke_shown(&stroke), of: (stroke.version(), d.revision), stroke, paused: false }
    }

    fn update(&mut self, d: &DocState) {
        let now = (self.stroke.version(), d.revision);
        if self.of != now {
            self.of = now;
            self.shown = d.marquee_stroke_shown(&self.stroke);
        }
    }

    fn resume(&mut self, (x, y): (f64, f64), d: &DocState, options: &ToolOptions) {
        d.resume_marquee_stroke(&mut self.stroke, x, y, options);
        self.paused = false;
    }

    /// The selection it makes, and a number that changes with it.
    pub fn shown(&self) -> (Option<&PixelSelection>, u32) {
        // (Apart from the marquee dialogs' numbers, which are small.)
        (self.shown.as_ref(), self.of.0 | 1 << 31)
    }

    pub fn subtracts(&self) -> bool {
        self.stroke.subtracts()
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Give it up, with the parts before a pause.
    pub fn cancel(self, d: &mut DocState) {
        d.cancel_marquee_stroke(&self.stroke);
    }
}

/// Mouse input for the stroke, and P, which pauses it as the painting tools' (`follow_pointer`).
/// `chosen`: a press begins one, or goes on with the paused one; `keep`: the tool is still the same
/// one, else the stroke ends here. Escape drops it (`FireCraftApp::escape`), or finishes a paused one
/// (`FireCraftApp::finish_paused_strokes`).
pub fn input(
    brushing: &mut Option<Brushing>,
    d: &mut DocState,
    (chosen, keep): (bool, bool),
    resp: &egui::Response,
    options: &ToolOptions,
    vp: Viewport,
) {
    // Something else was done since the pause: that was the end of it.
    if brushing.as_ref().is_some_and(|b| b.paused && !(keep && d.marquee_stroke_goes_on(&b.stroke))) {
        *brushing = None;
    }
    if brushing.is_none() && !chosen {
        return;
    }
    // All of a quick stroke can be in one frame: the press counts where and how it was made, and the
    // way from there to where the button was let go.
    let (press, shift) = resp.ctx.input(|i| {
        let press = i.events.iter().rev().find_map(|e| match e {
            Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers } => Some((*pos, modifiers.alt)),
            _ => None,
        });
        (press, i.modifiers.shift)
    });
    let (steps, down, mut at) = crate::content_brush::pointer_steps(&resp.ctx);
    if let Some((pos, alt)) = press
        && chosen
        && resp.hovered()
    {
        let (x, y) = vp.to_doc(pos);
        match brushing {
            // Alt with a stroke that adds: that one is finished, and another takes away.
            Some(b) if b.paused && (b.subtracts() || !alt) => b.resume((x, y), d, options),
            Some(b) if !b.paused => {}
            _ => *brushing = Some(Brushing::new(d.begin_marquee_stroke(x, y, options, alt), d)),
        }
    }
    let Some(b) = brushing else { return };
    for step in steps {
        match step {
            Step::Move(pos) => {
                at = Some(pos);
                if !b.paused {
                    let (x, y) = vp.to_doc(pos);
                    b.stroke.extend(x, y, shift);
                }
            }
            Step::Pause if !b.paused => {
                d.pause_marquee_stroke(&mut b.stroke);
                b.paused = true;
                resp.ctx.request_repaint();
            }
            Step::Pause => {
                if let Some(pos) = at.filter(|_| down) {
                    b.resume(vp.to_doc(pos), d, options);
                }
            }
        }
    }
    if b.paused {
        return;
    }
    if !down || !keep {
        d.end_marquee_stroke(&b.stroke);
        *brushing = None;
    } else {
        b.update(d);
    }
    resp.ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use egui::{Modifiers, Pos2, Rect, pos2};
    use firecraft_doc::Document;
    use firecraft_raster::{Rgba, RgbaImage};

    use super::*;

    struct Canvas {
        ctx: egui::Context,
        d: DocState,
        brushing: Option<Brushing>,
        keep: bool,
    }

    impl Canvas {
        fn new() -> Self {
            let image = RgbaImage::new(200, 150, Rgba::new(204, 51, 51, 255));
            let d = DocState::new(Document::from_image(image, None));
            let mut c = Self { ctx: egui::Context::default(), d, brushing: None, keep: true };
            // egui knows what is under the pointer from the frame before.
            c.frame(&[Event::PointerMoved(pos2(50.0, 40.0))], Modifiers::NONE);
            c.frame(&[], Modifiers::NONE);
            c
        }

        fn frame(&mut self, events: &[Event], modifiers: Modifiers) {
            let area = Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 150.0));
            let mut events = events.to_vec();
            events.insert(0, Event::ModifiersChanged(modifiers));
            // Keys are let go again, or egui takes the next press for a repeat.
            if events.contains(&key_p(true)) {
                events.push(key_p(false));
            }
            let input = egui::RawInput { screen_rect: Some(area), events, ..Default::default() };
            let o = ToolOptions { selection_brush_size: 20, ..Default::default() };
            let (brushing, d, keep) = (&mut self.brushing, &mut self.d, self.keep);
            let mut out = self.ctx.run_ui(input, |ui| {
                let resp = ui.interact(area, egui::Id::unique("canvas"), egui::Sense::click_and_drag());
                super::input(brushing, d, (keep, keep), &resp, &o, Viewport::IDENTITY);
            });
            out.textures_delta.clear();
        }

        fn at(&self, x: i64, y: i64) -> u8 {
            self.d.pixels.as_ref().map_or(0, |p| p.mask.get(x - p.x, y - p.y))
        }
    }

    fn button(x: f32, y: f32, pressed: bool, modifiers: Modifiers) -> Event {
        Event::PointerButton { pos: pos2(x, y), button: PointerButton::Primary, pressed, modifiers }
    }

    fn to(x: f32, y: f32) -> Event {
        Event::PointerMoved(pos2(x, y))
    }

    #[test]
    fn strokes_of_many_frames_and_of_one() {
        let (mut c, none, alt) = (Canvas::new(), Modifiers::NONE, Modifiers::ALT);
        c.frame(&[button(50.0, 40.0, true, none)], none);
        c.frame(&[to(80.0, 40.0)], none);
        assert!(c.d.pixels.is_none(), "not before it's let go");
        let shown = c.brushing.as_ref().and_then(|b| b.shown().0.cloned()).expect("shown meanwhile");
        c.frame(&[button(80.0, 40.0, false, none)], none);
        assert!(c.brushing.is_none() && c.d.pixels.as_ref() == Some(&shown));
        // All in one frame, on from the pointer's way there: only what lies between press and release.
        let quick = [to(50.0, 90.0), button(50.0, 90.0, true, none), to(120.0, 90.0), button(120.0, 90.0, false, none), to(120.0, 140.0)];
        c.frame(&quick, none);
        assert_eq!([c.at(60, 40), c.at(100, 90), c.at(120, 130), c.at(50, 65)], [255, 255, 0, 0]);
        // Alt counts at the press.
        c.frame(&[to(60.0, 40.0)], none);
        c.frame(&[button(60.0, 40.0, true, alt)], alt);
        c.frame(&[to(60.0, 90.0)], none);
        c.frame(&[button(60.0, 90.0, false, none)], none);
        assert_eq!([c.at(60, 40), c.at(60, 90), c.at(100, 90)], [0, 0, 255]);
    }

    fn key_p(pressed: bool) -> Event {
        let key = egui::Key::P;
        Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }
    }

    #[test]
    fn p_pauses_and_the_next_press_goes_on() {
        let (mut c, none, alt) = (Canvas::new(), Modifiers::NONE, Modifiers::ALT);
        let paused = |c: &Canvas| c.brushing.as_ref().map(Brushing::paused);
        c.frame(&[button(50.0, 40.0, true, none), to(80.0, 40.0), key_p(true), to(80.0, 90.0)], none);
        assert_eq!((paused(&c), c.at(70, 40), c.at(80, 80)), (Some(true), 255, 0));
        let step = c.d.history.serial();
        // Let go, the pointer wanders off; the next press goes on, also after P with nothing down.
        c.frame(&[button(80.0, 90.0, false, none), to(150.0, 120.0), key_p(true)], none);
        assert_eq!(paused(&c), Some(true));
        c.frame(&[button(150.0, 120.0, true, none), to(150.0, 100.0)], none);
        assert_eq!(paused(&c), Some(false));
        // Paused again, and on again with the button still down.
        c.frame(&[key_p(true)], none);
        c.frame(&[to(30.0, 120.0)], none);
        c.frame(&[key_p(true)], none);
        c.frame(&[to(30.0, 100.0)], none);
        c.frame(&[button(30.0, 100.0, false, none)], none);
        assert!(c.brushing.is_none() && c.d.history.serial() == step, "one step");
        assert_eq!([c.at(70, 40), c.at(150, 110), c.at(30, 110), c.at(90, 110)], [255, 255, 255, 0]);
        // Alt with a paused stroke that adds begins one that takes away.
        c.frame(&[to(100.0, 40.0)], none);
        c.frame(&[button(100.0, 40.0, true, none), key_p(true), button(100.0, 40.0, false, none)], none);
        c.frame(&[to(70.0, 40.0)], none);
        c.frame(&[button(70.0, 40.0, true, alt), button(70.0, 40.0, false, alt)], alt);
        assert_eq!([c.at(70, 40), c.at(100, 40), c.at(150, 110)], [0, 255, 255]);
        // Undo while paused, or another tool: nothing goes on.
        for undo in [true, false] {
            c.frame(&[to(110.0, 75.0)], none);
            c.frame(&[button(110.0, 75.0, true, none), key_p(true), button(110.0, 75.0, false, none)], none);
            assert_eq!((paused(&c), c.at(110, 75)), (Some(true), 255));
            if undo { c.d.undo() } else { c.keep = false }
            c.frame(&[], none);
            assert_eq!((paused(&c), c.at(110, 75)), (None, if undo { 0 } else { 255 }));
        }
    }

    #[test]
    fn another_tool_ends_the_stroke() {
        let (mut c, none) = (Canvas::new(), Modifiers::NONE);
        c.frame(&[button(50.0, 40.0, true, none)], none);
        c.keep = false;
        c.frame(&[], none);
        assert!(c.brushing.is_none() && c.at(50, 40) == 255);
        c.frame(&[to(90.0, 40.0)], none);
        assert_eq!(c.at(90, 40), 0);
    }
}
