//! The names FireCraft gives what it creates (Layer 1, Frame 2, Symbol, Untitled-1.png), in the
//! interface language: the interface installs a translator at start-up ([`set_translator`]);
//! without one (tests, tools) they are English. Names read from a file are never touched.

use std::sync::OnceLock;

static TRANSLATOR: OnceLock<fn(&str) -> String> = OnceLock::new();

/// Translate names from now on with `f` (English in, the interface language out). Only the first
/// call counts.
pub fn set_translator(f: fn(&str) -> String) {
    let _ = TRANSLATOR.set(f);
}

/// `english` (a name like "Symbol") in the interface language.
pub fn local_name(english: &str) -> String {
    TRANSLATOR.get().map_or_else(|| english.to_owned(), |f| f(english))
}

/// `template` ("Layer {n}") in the interface language, with `n` filled in.
pub fn local_numbered(template: &str, n: usize) -> String {
    local_name(template).replace("{n}", &n.to_string())
}
