//! The browser version: which key presses the browser must not act on as well.
//!
//! Without this, Ctrl+1 (zoom to 100%) also goes to the browser's first tab, Ctrl+D (Deselect)
//! adds a bookmark, Ctrl+U (Preferences) shows the page's source and so on. egui itself only
//! keeps a few keys from the browser (Ctrl+O, P, S and comma, Tab, Backspace and the arrows).
//!
//! All of the browser's shortcuts are kept from it, also those FireCraft doesn't use: pressing
//! Ctrl+2 for Ctrl+1 mustn't leave the tab (the user's wish, 2026-12-31). Some no page can keep:
//! Chrome, for example, takes Ctrl+N, T and W, and Ctrl+Page Up and Page Down, for itself, except
//! in an installed app's window.
//!
//! Left to the browser on purpose:
//! - Ctrl+C and X, and Ctrl+V also with Shift or Alt: copying and pasting come as the browser's
//!   own events, which it doesn't send for a key press that was kept from it. Ctrl+Insert too.
//! - Reloading: F5 and Ctrl+R (Ctrl+Shift+R is Export). F5 is also Text > Style > Plain, as is
//!   Ctrl+Alt+Shift+P.
//! - F11 (full screen) and F12 (developer tools).
//! - Alt+F4, and other keys with Alt but not Ctrl: those type characters on a Mac. (While no text
//!   is typed, eframe keeps all keys that type something from the browser.)

use egui::Key;

/// Whether the browser must leave this key press alone.
pub fn keep_from_browser(event: &egui::Event) -> bool {
    let egui::Event::Key { key, pressed: true, modifiers: m, .. } = event else { return false };
    // Ctrl, or Command on a Mac.
    if m.command || m.ctrl {
        let plain = !m.shift && !m.alt;
        return match key {
            Key::V | Key::Insert | Key::F5 | Key::F11 | Key::F12 => false,
            Key::C | Key::X | Key::R => !plain,
            // Input methods use it, browsers don't.
            Key::Space => false,
            // Ctrl itself and the like: no shortcut yet (or AltGr, which types).
            Key::ControlLeft | Key::ControlRight | Key::ShiftLeft | Key::ShiftRight | Key::AltLeft => false,
            Key::AltRight | Key::SuperLeft | Key::SuperRight | Key::CapsLock | Key::NumLock | Key::ScrollLock => false,
            _ => true,
        };
    }
    match key {
        Key::F4 => !m.alt,
        Key::F1 | Key::F2 | Key::F3 | Key::F6 | Key::F7 | Key::F8 | Key::F9 | Key::F10 => true,
        // The browser's home page.
        Key::Home => m.alt,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;

    const CTRL: Modifiers = Modifiers::COMMAND;
    const CTRL_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);
    const CTRL_ALT: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);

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

    /// Every shortcut the menus show for a command that's built is kept, but for the clipboard's.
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
                let clipboard = key == Key::V || matches!(key, Key::C | Key::X) && m == CTRL;
                if !clipboard && !kept(m, key) {
                    missing.push(label);
                }
            }
        }
        assert!(seen > 60, "only {seen} shortcuts found");
        assert!(missing.is_empty(), "{missing:?}");
    }

    /// Also those FireCraft has no use for: other tabs, the address bar, history, help...
    #[test]
    fn unused_browser_shortcuts_are_kept_too() {
        for key in [Key::Num2, Key::Num8, Key::F, Key::H, Key::K, Key::L, Key::Q, Key::OpenBracket] {
            assert!(kept(CTRL, key) && kept(CTRL_SHIFT, key), "Ctrl {key:?}");
        }
        assert!(kept(CTRL_SHIFT, Key::C) && kept(CTRL_SHIFT, Key::Delete));
        for key in [Key::F1, Key::F3, Key::F6, Key::F7, Key::F10] {
            assert!(kept(Modifiers::NONE, key), "{key:?}");
        }
        assert!(kept(Modifiers::ALT, Key::Home));
    }

    #[test]
    fn the_browser_gets_the_clipboard_reloading_and_typing() {
        // Copy and paste come as the browser's events.
        for (m, key) in [(CTRL, Key::C), (CTRL, Key::X), (CTRL, Key::V), (CTRL_SHIFT, Key::V), (CTRL_ALT, Key::V)] {
            assert!(!kept(m, key), "{m:?} {key:?}");
        }
        assert!(!kept(CTRL, Key::R) && !kept(CTRL, Key::F5) && !kept(Modifiers::ALT, Key::F4));
        for key in [Key::F5, Key::F11, Key::F12] {
            assert!(!kept(Modifiers::NONE, key), "{key:?}");
        }
        // Typing (with Alt on a Mac).
        for key in [Key::A, Key::Num1, Key::Minus, Key::Space, Key::Home] {
            assert!(!kept(Modifiers::NONE, key) && !kept(Modifiers::SHIFT, key), "{key:?}");
        }
        assert!(!kept(Modifiers::ALT, Key::E));
        assert!(!kept(CTRL, Key::ControlLeft) && !kept(CTRL_ALT, Key::AltRight));
    }
}
