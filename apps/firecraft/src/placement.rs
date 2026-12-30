//! Keeps the main window on one screen when it opens on a Mac.
//!
//! eframe restores the window where it was last closed. On Windows it moves it fully onto a screen
//! first; on a Mac it only checks that the window's top left corner is on some screen. A window
//! left near the right edge (dragged towards a second monitor, which may since have been
//! unplugged) then opens mostly out of sight: macOS shows a window on one screen only, unless
//! "Displays have separate Spaces" is off.

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::window::Window;

/// Move the window fully onto the screen that shows most of it. Call before it is first shown.
pub fn keep_on_screen(window: &Window) {
    // Maximized (also: about to go fullscreen) windows fill their screen already.
    if !cfg!(target_os = "macos") || window.is_maximized() || window.fullscreen().is_some() {
        return;
    }
    let Ok(position) = window.outer_position() else { return };
    // Mac screens are laid out in points. winit gives pixels, each at its own screen's scaling, so
    // pixels of different screens can't be compared.
    let scale = window.scale_factor();
    let position = position.to_logical::<f32>(scale);
    let outer = window.outer_size().to_logical::<f32>(scale);
    let inner = window.inner_size().to_logical::<f32>(scale);
    let screens: Vec<Rect> = window
        .available_monitors()
        .map(|m| {
            let p = m.position().to_logical::<f32>(m.scale_factor());
            let s = m.size().to_logical::<f32>(m.scale_factor());
            Rect::from_min_size(pos2(p.x, p.y), vec2(s.width, s.height))
        })
        .collect();
    let now = Rect::from_min_size(pos2(position.x, position.y), vec2(outer.width, outer.height));
    let Some(to) = on_one_screen(now, &screens) else { return };
    if to.size() != now.size() {
        // The size asked for is the contents', without the title bar.
        let _ = window.request_inner_size(LogicalSize::new(
            to.width() - (outer.width - inner.width),
            to.height() - (outer.height - inner.height),
        ));
    }
    window.set_outer_position(LogicalPosition::new(to.min.x, to.min.y));
}

/// Where to put `window` so it is fully on the screen that shows most of it (the first one if none
/// does), made smaller only if it is larger than that screen. None if it is fine where it is.
fn on_one_screen(window: Rect, screens: &[Rect]) -> Option<Rect> {
    let shown = |screen: &Rect| {
        let part = screen.intersect(window);
        // Rects that don't meet "intersect" in a rect of negative size.
        if part.is_positive() { part.area() } else { 0.0 }
    };
    let mut best = *screens.first()?;
    for s in screens {
        if shown(s) > shown(&best) {
            best = *s;
        }
    }
    let size: Vec2 = window.size().min(best.size());
    let min: Pos2 = window.min.clamp(best.min, best.max - size);
    let to = Rect::from_min_size(min, size);
    (to != window).then_some(to)
}

#[cfg(test)]
mod tests {
    use super::on_one_screen;
    use egui::{Rect, pos2, vec2};

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(x, y), vec2(w, h))
    }

    /// In points: a 16-inch MacBook Pro's own screen, and a 1920x1080 monitor to its right.
    fn screens() -> [Rect; 2] {
        [rect(0.0, 0.0, 1792.0, 1120.0), rect(1792.0, 0.0, 1920.0, 1080.0)]
    }

    #[test]
    fn a_window_that_fits_stays() {
        assert_eq!(on_one_screen(rect(200.0, 100.0, 1280.0, 888.0), &screens()), None);
        assert_eq!(on_one_screen(rect(2000.0, 100.0, 1280.0, 888.0), &screens()), None);
        assert_eq!(on_one_screen(rect(5.0, 5.0, 9.0, 9.0), &[]), None);
    }

    #[test]
    fn a_window_across_two_screens_goes_to_the_one_showing_most() {
        let left = on_one_screen(rect(800.0, 100.0, 1280.0, 888.0), &screens());
        assert_eq!(left, Some(rect(512.0, 100.0, 1280.0, 888.0)));
        let right = on_one_screen(rect(1500.0, 100.0, 1280.0, 888.0), &screens());
        assert_eq!(right, Some(rect(1792.0, 100.0, 1280.0, 888.0)));
    }

    #[test]
    fn the_second_monitor_was_unplugged() {
        let [own, _] = screens();
        let to = on_one_screen(rect(1500.0, 400.0, 1280.0, 888.0), &[own]);
        assert_eq!(to, Some(rect(512.0, 232.0, 1280.0, 888.0)));
        // Larger than the screen that is left.
        let to = on_one_screen(rect(1500.0, 0.0, 1900.0, 1000.0), &[own]);
        assert_eq!(to, Some(rect(0.0, 0.0, 1792.0, 1000.0)));
        // Not on any screen, off both ways.
        let to = on_one_screen(rect(3000.0, 2000.0, 1280.0, 888.0), &[own]);
        assert_eq!(to, Some(rect(512.0, 232.0, 1280.0, 888.0)));
    }
}
