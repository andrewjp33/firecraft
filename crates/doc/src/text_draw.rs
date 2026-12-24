//! Text drawn afresh for a scaled or turned symbol instance. The text engine sits above this crate, so
//! it lends its drawing at start-up ([`set_text_drawer`]); without one (tools that only read files)
//! an instance shows its text's stored picture, resampled.

use std::sync::OnceLock;

use crate::element::{Bitmap, Text};

static DRAWER: OnceLock<fn(&Text) -> Option<Bitmap>> = OnceLock::new();

/// Draw texts in symbol instances from now on with `f`: a text through its matrix, or `None` when it
/// can't be drawn here (a font is missing). Only the first call counts.
pub fn set_text_drawer(f: fn(&Text) -> Option<Bitmap>) {
    let _ = DRAWER.set(f);
}

/// `t` drawn through its matrix, if it can be.
pub(crate) fn draw(t: &Text) -> Option<Bitmap> {
    DRAWER.get().and_then(|f| f(t))
}
