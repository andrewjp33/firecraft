//! What Shift and Alt do with the selection tools (measured in Fireworks MX 2026-12-26; see
//! docs/behavior/selection.md). Each key has two jobs:
//!
//! * Held **when the button goes down with something selected**, it says how the new selection
//!   combines with that one: Shift adds, Alt subtracts, both intersect. That holds for the whole
//!   drag, whatever happens to the keys afterwards.
//! * Otherwise it **shapes the Marquee's box**, live: Shift makes it square, Alt draws it from the
//!   center. A key that chose the combination does this too once it has been let go and pressed
//!   again.

use egui::Modifiers;
use firecraft_engine::MarqueeShape;
use firecraft_raster::mask::Combine;

/// A selection tool's press: how it combines, and which keys are still held from choosing that.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MarqueeKeys {
    pub combine: Combine,
    /// Shift (Alt) chose the combination and hasn't been let go since, so it doesn't shape the box.
    shift_taken: bool,
    alt_taken: bool,
}

impl MarqueeKeys {
    /// The button goes down with `mods` held; `selected`: there is a pixel selection.
    pub fn pressed(mods: Modifiers, selected: bool) -> Self {
        let (shift, alt) = (selected && mods.shift, selected && mods.alt);
        let combine = match (shift, alt) {
            (true, true) => Combine::Intersect,
            (true, false) => Combine::Add,
            (false, true) => Combine::Subtract,
            (false, false) => Combine::Replace,
        };
        Self { combine, shift_taken: shift, alt_taken: alt }
    }

    /// Every frame, with the modifiers held now: a key let go is free to shape the box.
    pub fn update(&mut self, mods: Modifiers) {
        self.shift_taken &= mods.shift;
        self.alt_taken &= mods.alt;
    }

    /// How the modifiers held now shape the box.
    pub fn shape(&self, mods: Modifiers) -> MarqueeShape {
        MarqueeShape {
            square: mods.shift && !self.shift_taken,
            center: mods.alt && !self.alt_taken,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Press with the first of `keys` held, then go through the rest: the combination and the
    /// shape at the end. "S" is Shift, "A" Alt, "SA" both, "" none.
    fn drag(selected: bool, keys: &[&str]) -> (Combine, bool, bool) {
        let mods = |k: &str| Modifiers { shift: k.contains('S'), alt: k.contains('A'), ..Default::default() };
        let mut k = MarqueeKeys::pressed(mods(keys[0]), selected);
        for now in keys {
            k.update(mods(now));
        }
        let s = k.shape(mods(keys[keys.len() - 1]));
        (k.combine, s.square, s.center)
    }

    /// The drags measured in Fireworks MX with nothing selected: the keys only shape the box.
    #[test]
    fn with_nothing_selected_the_keys_shape_the_box() {
        for (keys, square, center) in [
            (&["S"][..], true, false),
            (&["S", ""], false, false),
            (&["", "S"], true, false),
            (&["S", "", "S"], true, false),
            (&["A"], false, true),
            (&["", "A"], false, true),
            (&["A", ""], false, false),
            (&["SA"], true, true),
            (&["", "SA"], true, true),
        ] {
            assert_eq!(drag(false, keys), (Combine::Replace, square, center), "{keys:?}");
        }
    }

    /// The drags measured in Fireworks MX with a selection there: the keys held at the press
    /// combine, and shape the box only once pressed again.
    #[test]
    fn with_a_selection_the_keys_combine_first() {
        for (keys, combine, square, center) in [
            (&["S"][..], Combine::Add, false, false),
            (&["S", ""], Combine::Add, false, false),
            (&["S", "", "S"], Combine::Add, true, false),
            (&["", "S"], Combine::Replace, true, false),
            (&["A"], Combine::Subtract, false, false),
            (&["A", ""], Combine::Subtract, false, false),
            (&["A", "", "A"], Combine::Subtract, false, true),
            (&["", "A"], Combine::Replace, false, true),
            (&["S", "", "A"], Combine::Add, false, true),
            (&["S", "SA"], Combine::Add, false, true),
            (&["S", "SA", "S"], Combine::Add, false, false),
            (&["A", "", "S"], Combine::Subtract, true, false),
            (&["A", "SA"], Combine::Subtract, true, false),
            (&["", "SA"], Combine::Replace, true, true),
            (&["SA"], Combine::Intersect, false, false),
            (&["SA", ""], Combine::Intersect, false, false),
            (&["SA", "A"], Combine::Intersect, false, false),
            (&["SA", "", "S"], Combine::Intersect, true, false),
            (&["SA", "", "A"], Combine::Intersect, false, true),
            (&["SA", "", "SA"], Combine::Intersect, true, true),
            (&["SA", "A", "SA"], Combine::Intersect, true, false),
            (&["SA", "S", "SA"], Combine::Intersect, false, true),
        ] {
            assert_eq!(drag(true, keys), (combine, square, center), "{keys:?}");
        }
    }
}
