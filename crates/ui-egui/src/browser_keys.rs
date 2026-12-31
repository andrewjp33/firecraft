//! The browser version: which key presses the browser must not act on as well.
//!
//! Without this, Ctrl+1 (zoom to 100%) also goes to the browser's first tab, Ctrl+D (Deselect)
//! adds a bookmark, Ctrl+U (Preferences) shows the page's source and so on. egui itself only
//! keeps a few keys from the browser (Ctrl+O, P, S and comma, Tab, Backspace and the arrows).
//!
//! Some keys no page can keep from the browser: Chrome, for example, takes Ctrl+N, T and W, and
//! Ctrl+Page Up and Page Down, for itself, except in an installed app's window. They are listed
//! all the same, for where it does work.
//!
//! Left to the browser on purpose:
//! - Ctrl+C, X and V, also with Shift or Alt: copying and pasting come as the browser's own
//!   events, which it doesn't send for a key press that was kept from it.
//! - F5, though it's also Text > Style > Plain (Ctrl+Alt+Shift+P does the same): people expect it
//!   to reload the page, as Ctrl+R does.
//! - Ctrl+Q: Exit does nothing in a browser.
//! - The keys of commands that aren't built yet (grayed in the menus).

use egui::{Key, Modifiers};

const CTRL: Modifiers = Modifiers::COMMAND;
const CTRL_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);
const CTRL_ALT: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);
const CTRL_ALT_SHIFT: Modifiers = CTRL_ALT.plus(Modifiers::SHIFT);

/// The shortcuts, by the fewest modifiers: as in egui, one also matches with Shift or Alt held
/// too, so Ctrl+G stands for Ctrl+Shift+G as well.
const KEPT: [(Modifiers, &[Key]); 5] = [
    (
        CTRL,
        &[
            Key::A,
            Key::D,
            Key::E,
            Key::G,
            Key::J,
            Key::N,
            Key::O,
            Key::S,
            Key::T,
            Key::U,
            Key::W,
            Key::Y,
            Key::Z,
            Key::Num0,
            Key::Num1,
            Key::Equals,
            Key::Plus,
            Key::Minus,
            Key::PageUp,
            Key::PageDown,
            Key::ArrowUp,
            Key::ArrowDown,
            Key::ArrowLeft,
            Key::ArrowRight,
        ],
    ),
    (CTRL_SHIFT, &[Key::I, Key::P, Key::R, Key::Num7, Key::Num9]),
    (
        CTRL_ALT,
        &[Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num9],
    ),
    (CTRL_ALT_SHIFT, &[Key::B, Key::C, Key::L, Key::X]),
    (Modifiers::NONE, &[Key::F4, Key::F6, Key::F7, Key::F8]),
];

/// Whether FireCraft has a shortcut for this key press, so the browser must leave it alone.
pub fn keep_from_browser(event: &egui::Event) -> bool {
    let egui::Event::Key { key, pressed: true, modifiers, .. } = event else { return false };
    KEPT.iter().any(|(pattern, keys)| modifiers.matches_logically(*pattern) && keys.contains(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(modifiers: Modifiers, key: Key) -> bool {
        // As eframe reports a browser's keys: Ctrl is also the command key.
        let modifiers = if modifiers.command { modifiers | Modifiers::CTRL } else { modifiers };
        keep_from_browser(&egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers })
    }

    /// "Ctrl+Shift+Up" as modifiers and key.
    fn parse(label: &str) -> Option<(Modifiers, Key)> {
        let (mut modifiers, mut rest) = (Modifiers::NONE, label);
        loop {
            let (m, after) = if let Some(r) = rest.strip_prefix("Ctrl+") {
                (Modifiers::COMMAND, r)
            } else if let Some(r) = rest.strip_prefix("Shift+") {
                (Modifiers::SHIFT, r)
            } else if let Some(r) = rest.strip_prefix("Alt+") {
                (Modifiers::ALT, r)
            } else {
                return Key::from_name(rest).map(|k| (modifiers, k));
            };
            modifiers = modifiers | m;
            rest = after;
        }
    }

    /// Every shortcut the menus show for a command that's built is in the list (a new command's
    /// has to be added), but for those left to the browser.
    #[test]
    fn the_menus_shortcuts_are_kept_from_the_browser() {
        let sources = [include_str!("menus.rs"), include_str!("text_menu.rs"), include_str!("effects_ui.rs")];
        let mut seen = 0;
        let mut missing = Vec::new();
        for line in sources.iter().flat_map(|s| s.lines()) {
            let code = line.trim_start();
            if code.starts_with("//") || code.starts_with("todo(") {
                continue;
            }
            // The quoted texts of the line.
            for label in code.split('"').skip(1).step_by(2) {
                let function_key = label.starts_with('F') && label.len() == 2;
                if !(function_key || label.starts_with("Ctrl+") || label.starts_with("Alt+") || label.starts_with("Shift+")) {
                    continue;
                }
                let Some((m, key)) = parse(label) else { continue };
                seen += 1;
                let clipboard = matches!(key, Key::C | Key::V) || key == Key::X && m == CTRL;
                if !clipboard && key != Key::Q && !kept(m, key) {
                    missing.push(label);
                }
            }
        }
        assert!(seen > 60, "only {seen} shortcuts found");
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn the_browser_keeps_its_own_keys_and_typing() {
        // Copy and paste come as the browser's events.
        for m in [CTRL, CTRL_SHIFT, CTRL_ALT] {
            for key in [Key::C, Key::X, Key::V] {
                assert!(!kept(m, key), "{m:?} {key:?}");
            }
        }
        assert!(!kept(CTRL_ALT_SHIFT, Key::V));
        // Reloading, the address bar, other tabs, full screen and the developer tools.
        for key in [Key::R, Key::L, Key::Num2, Key::Num8, Key::Tab] {
            assert!(!kept(CTRL, key), "Ctrl {key:?}");
        }
        for key in [Key::F5, Key::F11, Key::F12] {
            assert!(!kept(Modifiers::NONE, key), "{key:?}");
        }
        // Typing.
        for key in [Key::A, Key::Num1, Key::Minus, Key::Space] {
            assert!(!kept(Modifiers::NONE, key) && !kept(Modifiers::SHIFT, key), "{key:?}");
        }
    }
}
