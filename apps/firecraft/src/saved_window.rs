//! Which screen the main window will open on, for the splash to show on the same one.
//!
//! eframe saves the main window's place in `app.ron` and restores it at the next start. The splash
//! is up before that window exists, so it reads the saved place itself and picks the screen by the
//! rules the window follows: eframe's on Windows, those and `placement`'s on a Mac.

use std::collections::HashMap;

use egui::{Pos2, Rect, Vec2};
use serde::Deserialize;

/// The name eframe saves under: the one `main` gives `eframe::run_native`.
pub const APP_ID: &str = "FireCraft";

/// eframe's `WindowSettings`, as far as needed here.
#[derive(Deserialize)]
struct Settings {
    normal_geometry: Geometry,
}

#[derive(Deserialize)]
struct Geometry {
    outer_position_pixels: Option<Pos2>,
    scale_factor: f32,
    inner_size_points: Vec2,
}

/// egui's `Memory`, as far as needed here.
#[derive(Deserialize)]
struct Memory {
    options: Options,
}

#[derive(Deserialize)]
struct Options {
    zoom_factor: f32,
}

/// A screen: where it is in the system's pixels, and its display scaling.
#[derive(Clone, Copy)]
pub struct Screen {
    pub rect: Rect,
    pub scale: f32,
}

/// Where the main window was when it was last saved.
#[derive(Debug, PartialEq)]
pub struct SavedWindow {
    /// The top left corner, in the system's pixels.
    position: Pos2,
    /// The display scaling there.
    scale: f32,
    /// The size in points of the system, the interface's own scale included.
    size: Vec2,
}

impl SavedWindow {
    /// None before the first run has saved anything, and where windows don't know their position
    /// (Wayland).
    pub fn load() -> Option<Self> {
        let file = eframe::storage_dir(APP_ID)?.join("app.ron");
        Self::parse(&std::fs::read_to_string(file).ok()?)
    }

    fn parse(app_ron: &str) -> Option<Self> {
        let values: HashMap<String, String> = ron::from_str(app_ron).ok()?;
        let window: Settings = ron::from_str(values.get("window")?).ok()?;
        // eframe saves the size without the interface's scale (Preferences > UI Scale).
        let zoom = values
            .get("egui")
            .and_then(|memory| ron::from_str::<Memory>(memory).ok())
            .map_or(1.0, |memory| memory.options.zoom_factor);
        let Geometry { outer_position_pixels, scale_factor, inner_size_points } = window.normal_geometry;
        let saved = Self {
            position: outer_position_pixels?,
            scale: scale_factor,
            size: inner_size_points * zoom,
        };
        (saved.position.is_finite() && saved.size.is_finite() && saved.scale.is_finite() && saved.scale > 0.0)
            .then_some(saved)
    }

    /// The index of the screen that shows most of the window. None if it is on none of them.
    ///
    /// `in_points`: screens are laid out in points (on a Mac), not in pixels. There a window whose
    /// top left corner is on no screen counts as being on none, as eframe then forgets its place.
    pub fn screen(&self, screens: &[Screen], in_points: bool) -> Option<usize> {
        let position = if in_points { self.position / self.scale } else { self.position };
        let rect = |s: &Screen| if in_points { s.rect / s.scale } else { s.rect };
        if in_points && !screens.iter().any(|s| rect(s).contains(position)) {
            return None;
        }
        let mut best = None;
        let mut most = 0.0;
        for (i, s) in screens.iter().enumerate() {
            let size = if in_points { self.size } else { self.size * s.scale };
            let part = rect(s).intersect(Rect::from_min_size(position, size));
            // Rects that don't meet "intersect" in a rect of negative size.
            if part.is_positive() && part.area() > most {
                most = part.area();
                best = Some(i);
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::{SavedWindow, Screen};
    use egui::{Rect, pos2, vec2};

    fn screen(x: f32, y: f32, w: f32, h: f32, scale: f32) -> Screen {
        Screen { rect: Rect::from_min_size(pos2(x, y), vec2(w, h)), scale }
    }

    fn saved(x: f32, y: f32, scale: f32) -> SavedWindow {
        SavedWindow { position: pos2(x, y), scale, size: vec2(1280.0, 860.0) }
    }

    /// As eframe writes the file (shortened).
    #[test]
    fn reads_what_eframe_saves() {
        let file = r#"{
            "egui": "(options:(theme_preference:Light,zoom_factor:1.5,tessellation_options:(feathering:true)),data:{},areas:{})",
            "window": "(normal_geometry:(outer_position_pixels:Some((x:2232.0,y:124.0)),scale_factor:2.0,inner_size_points:(x:1000.0,y:800.0)),fullscreen:false,maximized:true)",
            "firecraft": "anything",
        }"#;
        let want = SavedWindow { position: pos2(2232.0, 124.0), scale: 2.0, size: vec2(1500.0, 1200.0) };
        assert_eq!(SavedWindow::parse(file), Some(want));
        // Wayland: no position.
        assert_eq!(SavedWindow::parse(&file.replace("Some((x:2232.0,y:124.0))", "None")), None);
        assert_eq!(SavedWindow::parse(&file.replace("scale_factor:2.0", "scale_factor:0.0")), None);
        assert_eq!(SavedWindow::parse("{}"), None);
        assert_eq!(SavedWindow::parse("damaged"), None);
    }

    #[test]
    fn the_screen_showing_most_of_the_window() {
        let two = [screen(0.0, 0.0, 1920.0, 1080.0, 1.0), screen(1920.0, 0.0, 1920.0, 1080.0, 1.0)];
        assert_eq!(saved(100.0, 100.0, 1.0).screen(&two, false), Some(0));
        assert_eq!(saved(2000.0, 100.0, 1.0).screen(&two, false), Some(1));
        // Across both: 660 and 620 pixels of its width, then 620 and 660.
        assert_eq!(saved(1260.0, 100.0, 1.0).screen(&two, false), Some(0));
        assert_eq!(saved(1300.0, 100.0, 1.0).screen(&two, false), Some(1));
        // The second monitor was unplugged.
        assert_eq!(saved(2000.0, 100.0, 1.0).screen(&two[..1], false), None);
        assert_eq!(saved(0.0, 0.0, 1.0).screen(&[], false), None);
    }

    /// A Mac's own screen at 2x, 1792 x 1120 points, and a 1x monitor to its right. In pixels the
    /// two overlap, so only points tell them apart.
    #[test]
    fn mac_screens_are_in_points() {
        let two = [screen(0.0, 0.0, 3584.0, 2240.0, 2.0), screen(1792.0, 0.0, 1920.0, 1080.0, 1.0)];
        assert_eq!(saved(400.0, 200.0, 2.0).screen(&two, true), Some(0));
        assert_eq!(saved(2000.0, 100.0, 1.0).screen(&two, true), Some(1));
        // The top left corner is off the screens, though part of the window is not.
        assert_eq!(saved(-10.0, 100.0, 1.0).screen(&two, true), None);
    }
}
