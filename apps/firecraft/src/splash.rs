//! Startup splash, drawn entirely in software (no GPU), shown while the GPU renderer starts.
//!
//! GPU start-up can take several seconds (e.g. in virtual machines), so `main` re-launches the
//! executable as `firecraft --splash` before creating the real window. The splash process exits
//! when its stdin closes (the main window has drawn), when the main process dies, or after a
//! timeout. It stays up at least [`MIN_SHOW`] (above the main window) so a fast start on a real
//! GPU doesn't flash it. Disable with `FIRECRAFT_NO_SPLASH=1`.

// Pixel and geometry math: indices come from image sizes and loop bounds, which
// clippy::indexing_slicing can't see, so it would flag nearly every line.
#![allow(clippy::indexing_slicing)]

use std::io::Read;
use std::num::NonZeroU32;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::time::Duration;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::monitor::MonitorHandle;
use winit::window::{Window, WindowAttributes, WindowId, WindowLevel};

use crate::saved_window::{SavedWindow, Screen};

/// The splash's size at 100% display scaling.
const W: u32 = 460;
const H: u32 = 280;
/// The splash never outlives this, even if nothing tells it to close.
const TIMEOUT: Duration = Duration::from_secs(45);
/// Shortest time the splash is shown, so it doesn't flicker on fast machines.
const MIN_SHOW: Duration = Duration::from_secs(2);
/// Longest the app waits for the splash to paint before starting anyway.
const READY_TIMEOUT: Duration = Duration::from_millis(1500);

/// Start the splash process (best effort: any failure just means no splash).
pub fn spawn() -> Option<Child> {
    if std::env::var_os("FIRECRAFT_NO_SPLASH").is_some() {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    // Debug builds show the splash's errors in the terminal; release builds keep it quiet.
    let stderr = if cfg!(debug_assertions) {
        Stdio::inherit()
    } else {
        Stdio::null()
    };
    let mut child = Command::new(exe)
        .arg("--splash")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(stderr)
        .spawn()
        .ok()?;
    // Wait until the splash has been painted before the caller starts the GPU: initialising some
    // GPU drivers (notably in VMs) stalls the display server for seconds, and a splash that hasn't
    // painted yet would stay invisible until it's over.
    if let Some(mut out) = child.stdout.take() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut b = [0u8; 1];
            let _ = tx.send(out.read(&mut b).is_ok_and(|n| n > 0));
        });
        if rx.recv_timeout(READY_TIMEOUT).unwrap_or(false) {
            // Give the compositor a moment to put the frame on screen.
            std::thread::sleep(Duration::from_millis(150));
        }
    }
    Some(child)
}

/// Ask the splash to close. It exits by itself once it has been up for [`MIN_SHOW`]; a background
/// thread reaps it so the caller never blocks.
pub fn close(mut child: Child) {
    drop(child.stdin.take());
    std::thread::spawn(move || {
        // Guard against a splash that ignores its closed stdin.
        for _ in 0..50 {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = child.kill();
        let _ = child.wait();
    });
}

/// Entry point of `firecraft --splash`.
pub fn run() {
    let started = std::time::Instant::now();
    // Exit when the parent closes our stdin (or dies), but not before MIN_SHOW; or at the timeout.
    std::thread::spawn(move || {
        let mut buf = [0u8; 64];
        let mut stdin = std::io::stdin();
        while matches!(stdin.read(&mut buf), Ok(n) if n > 0) {}
        if std::env::var_os("FIRECRAFT_SPLASH_TRACE").is_some() {
            eprintln!("[splash] stdin closed after {:?}", started.elapsed());
        }
        std::thread::sleep(MIN_SHOW.saturating_sub(started.elapsed()));
        std::process::exit(0);
    });
    std::thread::spawn(|| {
        std::thread::sleep(TIMEOUT);
        std::process::exit(0);
    });
    let Ok(event_loop) = event_loop() else { return };
    let mut app = Splash {
        window: None,
        surface: None,
        picture: Canvas::default(),
        announced: false,
    };
    let _ = event_loop.run_app(&mut app);
}

/// On macOS the splash is an "accessory" process: the app's own process already has the Dock
/// icon and menu bar, and a second icon would bounce in the Dock while it starts.
#[cfg(target_os = "macos")]
fn event_loop() -> Result<EventLoop<()>, winit::error::EventLoopError> {
    use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS as _};
    EventLoop::builder()
        .with_activation_policy(ActivationPolicy::Accessory)
        .build()
}

#[cfg(not(target_os = "macos"))]
fn event_loop() -> Result<EventLoop<()>, winit::error::EventLoopError> {
    EventLoop::new()
}

/// The splash's size in screen pixels at display scaling `scale`, so it looks the same size on
/// every display.
fn size_at(scale: f64) -> PhysicalSize<u32> {
    let k = if scale.is_finite() { scale.clamp(1.0, 4.0) } else { 1.0 };
    PhysicalSize::new((f64::from(W) * k).round() as u32, (f64::from(H) * k).round() as u32)
}

/// Where the splash's top left corner goes, in points, to center it on a Mac's screen (given in
/// pixels at that screen's `scale`).
///
/// winit turns a new window's pixels into points with the scaling of the screen in use, which can
/// be another one: with a 1x monitor in use beside a 2x main screen, a splash placed in pixels came
/// out twice as large, with its middle on the main screen's bottom right corner.
fn centered_points(position: PhysicalPosition<i32>, size: PhysicalSize<u32>, scale: f64) -> LogicalPosition<f64> {
    let (p, s) = (position.to_logical::<f64>(scale), size.to_logical::<f64>(scale));
    LogicalPosition::new(p.x + (s.width - f64::from(W)) / 2.0, p.y + (s.height - f64::from(H)) / 2.0)
}

/// Where the splash's top left corner goes, in pixels, to center a splash of `splash` pixels.
fn centered_pixels(
    position: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    splash: PhysicalSize<u32>,
) -> PhysicalPosition<i32> {
    PhysicalPosition::new(
        position.x + (size.width as i32 - splash.width as i32) / 2,
        position.y + (size.height as i32 - splash.height as i32) / 2,
    )
}

/// The monitor the main window will open on. None to leave the splash's place to the system,
/// which then places the main window too, by the same rules.
fn main_window_monitor(el: &ActiveEventLoop) -> Option<MonitorHandle> {
    // Wayland names no primary monitor, and places every window itself.
    let primary = el.primary_monitor()?;
    let monitors: Vec<MonitorHandle> = el.available_monitors().collect();
    let screens: Vec<Screen> = monitors
        .iter()
        .map(|m| {
            let (p, s) = (m.position(), m.size());
            Screen {
                rect: egui::Rect::from_min_size(
                    egui::pos2(p.x as f32, p.y as f32),
                    egui::vec2(s.width as f32, s.height as f32),
                ),
                scale: m.scale_factor() as f32,
            }
        })
        .collect();
    let saved = SavedWindow::load();
    let monitor = saved
        .as_ref()
        .and_then(|w| w.screen(&screens, cfg!(target_os = "macos")))
        .and_then(|i| monitors.get(i).cloned());
    // Windows: eframe uses the primary monitor if the saved one is gone. At the first run Windows
    // can open the main window on the monitor FireCraft was started from, but it doesn't tell the
    // splash's process which one that is.
    let to_primary = cfg!(windows) || (saved.is_some() && !cfg!(target_os = "macos"));
    monitor.or_else(|| to_primary.then_some(primary))
}

/// Without a position of its own, an X11 window marked as a splash screen is centered by the
/// window manager, on the monitor where it opens new windows.
#[cfg(target_os = "linux")]
fn system_placed(attrs: WindowAttributes) -> WindowAttributes {
    use winit::platform::x11::{WindowAttributesExtX11 as _, WindowType};
    attrs.with_x11_window_type(vec![WindowType::Splash])
}

/// On a Mac winit centers a window without a position, the main window included.
#[cfg(not(target_os = "linux"))]
fn system_placed(attrs: WindowAttributes) -> WindowAttributes {
    attrs
}

type Surface = softbuffer::Surface<Rc<Window>, Rc<Window>>;

struct Splash {
    window: Option<Rc<Window>>,
    surface: Option<Surface>,
    /// The image, drawn at the window's size.
    picture: Canvas,
    /// Sent the "painted" byte to the app.
    announced: bool,
}

impl ApplicationHandler for Splash {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let monitor = main_window_monitor(el);
        let mut attrs = Window::default_attributes()
            .with_title("FireCraft is starting")
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            // In points: a Mac needs them (see `centered_points`), and Wayland names no primary
            // monitor and scales the window itself.
            .with_inner_size(LogicalSize::new(W, H));
        // Size and position in pixels, except on a Mac.
        let mut pixels = None;
        if let Some(m) = monitor.as_ref().filter(|_| cfg!(target_os = "macos")) {
            attrs = attrs.with_position(centered_points(m.position(), m.size(), m.scale_factor()));
        } else if let Some(m) = monitor {
            let size = size_at(m.scale_factor());
            let position = centered_pixels(m.position(), m.size(), size);
            attrs = attrs.with_inner_size(size).with_position(position);
            pixels = Some((size, position));
        } else {
            attrs = system_placed(attrs);
        }
        let Ok(window) = el.create_window(attrs) else {
            return el.exit();
        };
        // winit creates the window where Windows likes and then moves it. Arriving on a monitor
        // with other display scaling resizes it, though its size was already right for that one.
        if let Some((size, position)) = pixels.filter(|_| cfg!(windows))
            && window.inner_size() != size
        {
            let _ = window.request_inner_size(size);
            window.set_outer_position(position);
        }
        let window = Rc::new(window);
        let Ok(context) = softbuffer::Context::new(window.clone()) else {
            return el.exit();
        };
        let Ok(surface) = softbuffer::Surface::new(&context, window.clone()) else {
            return el.exit();
        };
        window.request_redraw();
        self.window = Some(window);
        self.surface = Some(surface);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            // The window took its display's scaling, or moved to another display.
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                let (Some(window), Some(surface)) = (&self.window, &mut self.surface) else {
                    return;
                };
                let size = window.inner_size();
                let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
                    return;
                };
                if surface.resize(w, h).is_err() {
                    return;
                }
                let Ok(mut buffer) = surface.buffer_mut() else {
                    return;
                };
                if (self.picture.w, self.picture.h) != (size.width, size.height) {
                    self.picture = render(size.width, size.height);
                }
                for (px, &src) in buffer.iter_mut().zip(&self.picture.px) {
                    *px = src;
                }
                if buffer.present().is_ok() && !self.announced {
                    // Tell the app we're on screen (it waits for this before starting the GPU).
                    self.announced = true;
                    let mut out = std::io::stdout();
                    let _ = std::io::Write::write_all(&mut out, b"r");
                    let _ = std::io::Write::flush(&mut out);
                }
            }
            _ => {}
        }
    }
}

fn rgb(r: f32, g: f32, b: f32) -> u32 {
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (c(r) << 16) | (c(g) << 8) | c(b)
}

fn unpack(p: u32) -> [f32; 3] {
    [
        ((p >> 16) & 255) as f32 / 255.0,
        ((p >> 8) & 255) as f32 / 255.0,
        (p & 255) as f32 / 255.0,
    ]
}

/// The splash image being drawn: 0RGB pixels, `w` x `h`.
#[derive(Default)]
struct Canvas {
    px: Vec<u32>,
    w: u32,
    h: u32,
}

/// Blend colour `c` onto `buf` at (x, y) with coverage `a`.
fn plot(buf: &mut Canvas, x: i32, y: i32, c: [f32; 3], a: f32) {
    if x < 0 || y < 0 || x >= buf.w as i32 || y >= buf.h as i32 || a <= 0.0 {
        return;
    }
    let Some(p) = buf.px.get_mut((y as u32 * buf.w + x as u32) as usize) else {
        return;
    };
    let d = unpack(*p);
    let a = a.min(1.0);
    *p = rgb(
        d[0] + (c[0] - d[0]) * a,
        d[1] + (c[1] - d[1]) * a,
        d[2] + (c[2] - d[2]) * a,
    );
}

fn text(buf: &mut Canvas, font: &FontRef, s: &str, size: f32, x: f32, baseline: f32, c: [f32; 3]) {
    let scaled = font.as_scaled(PxScale::from(size));
    let mut pen = x;
    let mut prev = None;
    for ch in s.chars() {
        let id = scaled.glyph_id(ch);
        if let Some(p) = prev {
            pen += scaled.kern(p, id);
        }
        let glyph = id.with_scale_and_position(PxScale::from(size), ab_glyph::point(pen, baseline));
        pen += scaled.h_advance(id);
        prev = Some(id);
        if let Some(outline) = font.outline_glyph(glyph) {
            let b = outline.px_bounds();
            outline.draw(|gx, gy, cov| {
                plot(
                    buf,
                    b.min.x as i32 + gx as i32,
                    b.min.y as i32 + gy as i32,
                    c,
                    cov,
                )
            });
        }
    }
}

/// The splash image at `w` x `h` pixels, everything in it enlarged from `W` x `H` to fit.
fn render(w: u32, h: u32) -> Canvas {
    let mut buf = Canvas { px: vec![0; w as usize * h as usize], w, h };
    let k = (w as f32 / W as f32).min(h as f32 / H as f32);
    // Night-sky gradient.
    for y in 0..h {
        for x in 0..w {
            let t = y as f32 / h as f32;
            let v = x as f32 / w as f32 * 0.04;
            buf.px[(y * w + x) as usize] = rgb(0.05 + 0.10 * t + v, 0.05 + 0.04 * t, 0.16 + 0.10 * t);
        }
    }
    // Firework bursts: rays of fading sparks.
    let bursts: [(f32, f32, f32, [f32; 3]); 3] = [
        (345.0, 95.0, 70.0, [1.0, 0.62, 0.15]),
        (405.0, 175.0, 38.0, [1.0, 0.85, 0.35]),
        (290.0, 185.0, 30.0, [0.95, 0.35, 0.45]),
    ];
    // A spark is a soft dot: its middle pixel, and the four beside it fainter (at 100%).
    let reach = (1.2 * k).ceil() as i32;
    for (cx, cy, r, c) in bursts {
        for ray in 0..28 {
            let a = ray as f32 / 28.0 * std::f32::consts::TAU;
            for step in 0..(r as i32) {
                let d = step as f32;
                let fade = 1.0 - d / r;
                if step % 3 == 0 {
                    let (x, y) = (cx + a.cos() * d, cy + a.sin() * d + d * d / (r * 6.0));
                    for oy in -reach..=reach {
                        for ox in -reach..=reach {
                            let away = (ox as f32).hypot(oy as f32) / k;
                            if away <= 1.2 {
                                let a = fade * (1.0 - 0.6 * away);
                                plot(&mut buf, (x * k) as i32 + ox, (y * k) as i32 + oy, c, a);
                            }
                        }
                    }
                }
            }
        }
    }
    // The interface's font (Ubuntu Regular), so egui's Ubuntu Light needn't be bundled too.
    if let Ok(font) = FontRef::try_from_slice(firecraft_ui_egui::theme::UI_FONT) {
        text(&mut buf, &font, "FireCraft", 52.0 * k, 28.0 * k, 150.0 * k, [1.0, 1.0, 1.0]);
        text(
            &mut buf,
            &font,
            &format!("Version {}", env!("CARGO_PKG_VERSION")),
            15.0 * k,
            32.0 * k,
            178.0 * k,
            [0.8, 0.8, 0.9],
        );
        text(
            &mut buf,
            &font,
            "Starting up...",
            13.0 * k,
            32.0 * k,
            236.0 * k,
            [1.0, 0.75, 0.4],
        );
        text(
            &mut buf,
            &font,
            "Open source web graphics editor  |  MIT OR Apache-2.0",
            11.0 * k,
            32.0 * k,
            262.0 * k,
            [0.6, 0.6, 0.72],
        );
    }
    // Thin frame.
    let (w, h, line) = (w as i32, h as i32, (k.round() as i32).max(1));
    for y in 0..h {
        for x in 0..w {
            if x < line || y < line || x >= w - line || y >= h - line {
                plot(&mut buf, x, y, [0.4, 0.4, 0.5], 1.0);
            }
        }
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::{H, W, centered_pixels, centered_points, render, size_at};
    use winit::dpi::{LogicalPosition, PhysicalPosition, PhysicalSize};

    /// The same place in points whatever the main screen's scaling, on a 16-inch MacBook Pro's own
    /// screen and on a monitor that isn't at the origin.
    #[test]
    fn centered_on_a_mac() {
        let own = centered_points(PhysicalPosition::new(0, 0), PhysicalSize::new(3584, 2240), 2.0);
        assert_eq!(own, LogicalPosition::new(666.0, 420.0));
        let unscaled = centered_points(PhysicalPosition::new(0, 0), PhysicalSize::new(1792, 1120), 1.0);
        assert_eq!(unscaled, own);
        let right = centered_points(PhysicalPosition::new(1792, 0), PhysicalSize::new(1920, 1080), 1.0);
        assert_eq!(right, LogicalPosition::new(2522.0, 400.0));
    }

    #[test]
    fn centered_in_pixels() {
        let (position, size) = (PhysicalPosition::new(-2560, 100), PhysicalSize::new(2560, 1440));
        assert_eq!(centered_pixels(position, size, size_at(1.0)), PhysicalPosition::new(-1510, 680));
        assert_eq!(centered_pixels(position, size, size_at(2.0)), PhysicalPosition::new(-1740, 540));
    }

    #[test]
    fn renders_without_panicking() {
        for scale in [1.0, 1.25, 2.0, 3.0] {
            let size = size_at(scale);
            let pic = render(size.width, size.height);
            assert_eq!(pic.px.len(), (size.width * size.height) as usize);
            assert!(pic.px.contains(&0xFF_FF_FF), "title text drawn at {scale}");
        }
        // Any size a window system might pick instead.
        render(1, 1);
    }

    #[test]
    fn follows_display_scaling() {
        assert_eq!((size_at(1.0).width, size_at(1.0).height), (W, H));
        assert_eq!((size_at(2.0).width, size_at(2.0).height), (2 * W, 2 * H));
        assert_eq!(size_at(1.25).width, 575);
        assert_eq!(size_at(f64::NAN).width, W);
    }
}
