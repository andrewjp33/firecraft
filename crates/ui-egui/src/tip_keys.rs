//! `[` and `]`: the painting tools' tip smaller and larger, and with Shift its Edge lower and
//! higher (the user's request, after Photoshop's keys; Fireworks has none). See
//! docs/behavior/painting.md, "Size and Edge keys". Dragging with Alt and the right button changes
//! the size too, pixel by pixel.

use std::ops::RangeInclusive;

use egui::{Event, Key, PointerButton, Pos2};
use firecraft_engine::{Tool, ToolOptions};

/// The next size (or Edge, in percent) up or down: always a multiple of the step there, so that
/// going up and down again passes the same values. The steps grow: 1 up to 10, 5 up to 50, 10 up to
/// 100, 25 up to 200, 50 up to 300, then 100.
fn next(value: u32, up: bool, range: RangeInclusive<u32>) -> u32 {
    // Where two steps meet, the smaller one counts downwards, the larger one upwards.
    let at = if up { value } else { value.saturating_sub(1) };
    let step = match at {
        0..10 => 1,
        10..50 => 5,
        50..100 => 10,
        100..200 => 25,
        200..300 => 50,
        _ => 100,
    };
    let next = if up { (value / step + 1) * step } else { at / step * step };
    next.clamp(*range.start(), *range.end())
}

/// `Some(true)` for `]`, `Some(false)` for `[`. With Shift they arrive as braces. On keyboards that
/// have the brackets elsewhere (behind AltGr on a German one), the two keys right of P work
/// instead, unless they type one of the letters that choose tools.
fn bracket(key: Key, physical: Option<Key>) -> Option<bool> {
    let of = |k: Key| match k {
        Key::OpenBracket | Key::OpenCurlyBracket => Some(false),
        Key::CloseBracket | Key::CloseCurlyBracket => Some(true),
        _ => None,
    };
    let letter = key.name().len() == 1 && key.name().bytes().all(|b| b.is_ascii_alphabetic());
    of(key).or_else(|| physical.filter(|_| !letter).and_then(of))
}

/// Takes the bracket keys' presses (a held key's repeats too) out of `events`: for each,
/// whether it was `]` and whether Shift was held.
fn take_presses(events: &mut Vec<Event>) -> Vec<(bool, bool)> {
    let mut presses = Vec::new();
    events.retain(|e| {
        let Event::Key { key, physical_key, pressed: true, modifiers: m, .. } = e else { return true };
        if m.ctrl || m.alt || m.command || m.mac_cmd {
            return true;
        }
        let Some(up) = bracket(*key, *physical_key) else { return true };
        presses.push((up, m.shift));
        false
    });
    presses
}

/// The size, its maximum and the Edge of `tool`'s tip, for the tools that have one.
fn tip(tool: Tool, o: &mut ToolOptions) -> Option<(&mut u32, u32, &mut u8)> {
    let p = &mut o.paint;
    // The maximums are those of the Property inspector's boxes.
    Some(match tool {
        Tool::Brush => (&mut o.stroke_size, 1000, &mut o.stroke_softness),
        Tool::Eraser => (&mut p.eraser_size, 999, &mut p.eraser_edge),
        Tool::RubberStamp => (&mut p.stamp_size, 999, &mut p.stamp_edge),
        Tool::ContentBrush => (&mut p.aware_size, 999, &mut p.aware_edge),
        _ => return None,
    })
}

/// Changes `tool`'s tip by the bracket keys pressed since the last frame.
pub fn shortcuts(tool: Tool, options: &mut ToolOptions, ctx: &egui::Context) {
    let Some((size, max, edge)) = tip(tool, options) else { return };
    for (up, shift) in ctx.input_mut(|i| take_presses(&mut i.events)) {
        if shift {
            *edge = next(u32::from(*edge), up, 0..=100) as u8;
        } else {
            *size = next(*size, up, 1..=max);
        }
    }
}

/// The tip's size being dragged with Alt and the right button.
pub struct SizeDrag {
    /// The document it began on, and with which tool.
    pub doc: u64,
    tool: Tool,
    /// Where it began: the tip shows there meanwhile.
    pub from: Pos2,
    last: f32,
    /// Not rounded.
    size: f64,
}

impl SizeDrag {
    /// The pointer went to `x` with the canvas at `zoom` (1: 100%): as many pixels of size as it
    /// went over canvas pixels, zoomed out no more than screen pixels. Past the ends it turns back at
    /// once.
    fn follow(&mut self, x: f32, zoom: f32, max: u32) -> u32 {
        self.size += f64::from((x - self.last) / zoom.max(1.0));
        self.size = self.size.clamp(1.0, f64::from(max));
        self.last = x;
        self.size.round() as u32
    }
}

/// Dragging the size on the canvas `resp` of the document `index`: right makes the tip larger, left
/// smaller. It begins as the right button goes down with Alt held (Ctrl too: many Linux window
/// managers keep Alt+drag for themselves), and Alt can then be let go. Whether the right button is
/// taken by it this frame.
pub fn drag_size(app: &mut crate::FireCraftApp, index: usize, resp: &egui::Response) -> bool {
    let tool = app.session.tool;
    let Some(d) = app.session.docs.get(index) else { return false };
    let options = &mut app.session.options;
    let has_tip = tool != Tool::Brush || options.stroke.is_some();
    let Some((size, max, _)) = tip(tool, options).filter(|_| has_tip) else { return false };
    let (press, x, down) = resp.ctx.input(|i| {
        let press = i.events.iter().find_map(|e| match e {
            Event::PointerButton { pos, button: PointerButton::Secondary, pressed: true, modifiers } if modifiers.alt => {
                Some(*pos)
            }
            _ => None,
        });
        let free = !i.pointer.primary_down();
        (press.filter(|_| free), i.pointer.latest_pos().map(|p| p.x), i.pointer.secondary_down())
    });
    if let Some(from) = press
        && resp.hovered()
        && (!d.is_painting() || d.stroke_paused())
    {
        app.size_drag = Some(SizeDrag { doc: d.id, tool, from, last: from.x, size: f64::from(*size) });
        // Not the Eyedropper, or what else Alt gives.
        app.held_tool = None;
    }
    let Some(drag) = app.size_drag.as_mut().filter(|s| s.doc == d.id && s.tool == tool) else { return false };
    if let Some(x) = x {
        *size = drag.follow(x, d.zoom, max);
    }
    if !down {
        app.size_drag = None;
    }
    true
}

#[cfg(test)]
mod tests {
    use egui::Modifiers;

    use super::*;

    #[test]
    fn sizes_step_further_the_larger_the_tip() {
        let next_size = |size, up, max| next(size, up, 1..=max);
        let sizes = [
            1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 15, 20, 25, 30, 35, 40, 45, 50, 60, 70, 80, 90, 100, 125, 150, 175, 200, 250,
            300, 400, 500, 600, 700, 800, 900, 999,
        ];
        for w in sizes.windows(2) {
            assert_eq!(next_size(w[0], true, 999), w[1], "up from {}", w[0]);
            assert_eq!(next_size(w[1], false, 999), w[0], "down from {}", w[1]);
        }
        assert_eq!((next_size(1, false, 999), next_size(999, true, 999)), (1, 999));
        assert_eq!((next_size(900, true, 1000), next_size(1000, true, 1000)), (1000, 1000));
        // Sizes in between go to the next round one.
        assert_eq!((next_size(13, true, 999), next_size(13, false, 999)), (15, 10));
        assert_eq!((next_size(104, true, 999), next_size(104, false, 999)), (125, 100));
    }

    #[test]
    fn edges_step_as_sizes_do_from_0_to_100() {
        let edges = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 15, 20, 25, 30, 35, 40, 45, 50, 60, 70, 80, 90, 100];
        for w in edges.windows(2) {
            assert_eq!(next(w[0], true, 0..=100), w[1], "up from {}", w[0]);
            assert_eq!(next(w[1], false, 0..=100), w[0], "down from {}", w[1]);
        }
        assert_eq!((next(0, false, 0..=100), next(100, true, 0..=100)), (0, 100));
    }

    #[test]
    fn a_drag_changes_the_size_pixel_by_pixel() {
        let mut drag = SizeDrag { doc: 1, tool: Tool::Brush, from: Pos2::new(50.0, 0.0), last: 50.0, size: 13.0 };
        assert_eq!(drag.follow(51.0, 1.0, 999), 14);
        assert_eq!(drag.follow(40.0, 0.25, 999), 3, "zoomed out as at 100%");
        // At 400% it takes four screen pixels, however they come.
        assert_eq!([41.0, 42.0, 43.0, 44.0].map(|x| drag.follow(x, 4.0, 999)), [3, 4, 4, 4]);
        // It stops at the ends, and turns back at once.
        assert_eq!(drag.follow(-300.0, 1.0, 999), 1);
        assert_eq!(drag.follow(-298.0, 1.0, 999), 3);
        assert_eq!((drag.follow(5000.0, 1.0, 999), drag.follow(4990.0, 1.0, 999)), (999, 989));
    }

    #[test]
    fn brackets_are_found_on_other_keyboards() {
        assert_eq!(bracket(Key::OpenBracket, Some(Key::OpenBracket)), Some(false));
        assert_eq!(bracket(Key::CloseCurlyBracket, Some(Key::CloseBracket)), Some(true));
        // German: "+" is right of "Ü", where ] is on a US keyboard.
        assert_eq!(bracket(Key::Plus, Some(Key::CloseBracket)), Some(true));
        // Dvorak: the brackets are where - and = are.
        assert_eq!(bracket(Key::OpenBracket, Some(Key::Minus)), Some(false));
        // A letter there still chooses its tool.
        assert_eq!(bracket(Key::B, Some(Key::OpenBracket)), None);
        assert_eq!(bracket(Key::P, Some(Key::P)), None);
    }

    /// Presses the keys (with `modifiers`) in one frame and returns the options after it.
    fn press(tool: Tool, keys: &[Key], modifiers: Modifiers) -> ToolOptions {
        let ctx = egui::Context::default();
        let mut o = ToolOptions::default();
        o.stroke_size = 60;
        let event = |&key: &Key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        let input = egui::RawInput { events: keys.iter().map(event).collect(), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| shortcuts(tool, &mut o, ui.ctx()));
        out.textures_delta.clear();
        o
    }

    #[test]
    fn each_tool_changes_its_own_tip() {
        use Key::{CloseBracket, CloseCurlyBracket, OpenBracket};
        let sizes = |o: &ToolOptions| [o.stroke_size, o.paint.eraser_size, o.paint.stamp_size, o.paint.aware_size];
        let edges = |o: &ToolOptions| [o.stroke_softness, o.paint.eraser_edge, o.paint.stamp_edge, o.paint.aware_edge];
        let before = press(Tool::Pencil, &[CloseBracket], Modifiers::NONE);
        assert_eq!((sizes(&before), edges(&before)), ([60, 13, 16, 30], [0, 2, 50, 10]));
        let tools = [Tool::Brush, Tool::Eraser, Tool::RubberStamp, Tool::ContentBrush];
        for (i, tool) in tools.into_iter().enumerate() {
            // Two presses in one frame both count.
            let o = press(tool, &[CloseBracket, CloseBracket], Modifiers::NONE);
            let mut want = sizes(&before);
            want[i] = [80, 20, 25, 40][i];
            assert_eq!((sizes(&o), edges(&o)), (want, edges(&before)), "{tool:?}");
            let o = press(tool, &[CloseCurlyBracket], Modifiers::SHIFT);
            let mut want = edges(&before);
            want[i] = [1, 3, 60, 15][i];
            assert_eq!((sizes(&o), edges(&o)), (sizes(&before), want), "{tool:?}");
        }
        assert_eq!(sizes(&press(Tool::Brush, &[OpenBracket], Modifiers::NONE))[0], 50);
        assert_eq!(sizes(&press(Tool::Brush, &[OpenBracket], Modifiers::COMMAND)), sizes(&before));
    }
}
