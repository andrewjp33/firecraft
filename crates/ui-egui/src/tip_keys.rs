//! `[` and `]`: the painting tools' tip smaller and larger, and with Shift its Edge lower and
//! higher (the user's request, after Photoshop's keys; Fireworks has none). See
//! docs/behavior/painting.md, "Size and Edge keys".

use egui::{Event, Key};
use firecraft_engine::{Tool, ToolOptions};

/// One press changes the Edge to the next multiple of this (percent).
const EDGE_STEP: u8 = 25;

/// The next size up or down: always a multiple of the step at that size, so that going up and
/// down again passes the same sizes. The steps grow with the tip: 1 up to 10, 5 up to 50, 10 up to
/// 100, 25 up to 200, 50 up to 300, then 100.
fn next_size(size: u32, up: bool, max: u32) -> u32 {
    // A size where two steps meet takes the smaller one downwards, the larger one upwards.
    let at = if up { size } else { size.saturating_sub(1) };
    let step = match at {
        0..10 => 1,
        10..50 => 5,
        50..100 => 10,
        100..200 => 25,
        200..300 => 50,
        _ => 100,
    };
    let next = if up { (size / step + 1) * step } else { at / step * step };
    next.clamp(1, max)
}

fn next_edge(edge: u8, up: bool) -> u8 {
    if up {
        ((edge / EDGE_STEP + 1) * EDGE_STEP).min(100)
    } else {
        edge.saturating_sub(1) / EDGE_STEP * EDGE_STEP
    }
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
            *edge = next_edge(*edge, up);
        } else {
            *size = next_size(*size, up, max);
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::Modifiers;

    use super::*;

    #[test]
    fn sizes_step_further_the_larger_the_tip() {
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
    fn edges_step_by_quarters() {
        let steps = |edge, up| next_edge(edge, up);
        assert_eq!([0, 2, 25, 50, 75, 99, 100].map(|e| steps(e, true)), [25, 25, 50, 75, 100, 100, 100]);
        assert_eq!([0, 2, 25, 26, 50, 99, 100].map(|e| steps(e, false)), [0, 0, 0, 25, 25, 75, 75]);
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
            want[i] = [25, 25, 75, 25][i];
            assert_eq!((sizes(&o), edges(&o)), (sizes(&before), want), "{tool:?}");
        }
        assert_eq!(sizes(&press(Tool::Brush, &[OpenBracket], Modifiers::NONE))[0], 50);
        assert_eq!(sizes(&press(Tool::Brush, &[OpenBracket], Modifiers::COMMAND)), sizes(&before));
    }
}
