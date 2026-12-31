//! The Marquee Brush on the canvas (the engine's `marquee_brush` makes the selection; see
//! docs/behavior/selection.md, "Marquee Brush"): the stroke, and the selection as it would become,
//! which the marching ants show while it's drawn.

use egui::{Event, PointerButton, Pos2};
use firecraft_engine::{DocState, MarqueeStroke, PixelSelection, ToolOptions};

use crate::Viewport;

/// A stroke being drawn on one document.
#[derive(Clone)]
pub struct Brushing {
    stroke: MarqueeStroke,
    /// The selection it makes, as of this version of the stroke and of the document.
    shown: Option<PixelSelection>,
    of: (u32, u64),
}

impl Brushing {
    fn new(stroke: MarqueeStroke, d: &DocState) -> Self {
        Self { shown: d.marquee_stroke_shown(&stroke), of: (stroke.version(), d.revision), stroke }
    }

    fn update(&mut self, d: &DocState) {
        let now = (self.stroke.version(), d.revision);
        if self.of != now {
            self.of = now;
            self.shown = d.marquee_stroke_shown(&self.stroke);
        }
    }

    /// The selection it makes, and a number that changes with it.
    pub fn shown(&self) -> (Option<&PixelSelection>, u32) {
        // (Apart from the marquee dialogs' numbers, which are small.)
        (self.shown.as_ref(), self.of.0 | 1 << 31)
    }

    pub fn subtracts(&self) -> bool {
        self.stroke.subtracts()
    }
}

/// Mouse input for the stroke. `chosen`: a press begins one; `keep`: the tool is still the same one,
/// else the stroke ends here. Escape drops it (`FireCraftApp::escape`).
pub fn input(
    brushing: &mut Option<Brushing>,
    d: &mut DocState,
    (chosen, keep): (bool, bool),
    resp: &egui::Response,
    options: &ToolOptions,
    vp: Viewport,
) {
    if brushing.is_none() && !chosen {
        return;
    }
    let button = |e: &Event, down: bool| match e {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers } if *pressed == down => {
            Some((*pos, modifiers.alt))
        }
        _ => None,
    };
    // All of a quick stroke can be in one frame: the press counts where and how it was made, and the
    // way from there to where the button was let go.
    let (press, moves, down, shift) = resp.ctx.input(|i| {
        let press = i.events.iter().enumerate().rev().find_map(|(n, e)| Some((n, button(e, true)?)));
        let since = i.events.iter().skip(press.map_or(0, |(n, _)| n + 1));
        let moves: Vec<Pos2> = since
            .take_while(|e| button(e, false).is_none())
            .filter_map(|e| if let Event::PointerMoved(p) = e { Some(*p) } else { None })
            .collect();
        (press.map(|(_, p)| p), moves, i.pointer.primary_down(), i.modifiers.shift)
    });
    if let Some((pos, alt)) = press
        && brushing.is_none()
        && resp.hovered()
    {
        let (x, y) = vp.to_doc(pos);
        *brushing = Some(Brushing::new(d.begin_marquee_stroke(x, y, options, alt), d));
    }
    let Some(b) = brushing else { return };
    for pos in moves {
        let (x, y) = vp.to_doc(pos);
        b.stroke.extend(x, y, shift);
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
    use egui::{Modifiers, Rect, pos2};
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
            let input = egui::RawInput { screen_rect: Some(area), events, ..Default::default() };
            let o = ToolOptions { marquee_brush_size: 20, ..Default::default() };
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
