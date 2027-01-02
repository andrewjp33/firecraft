// A GUI app on Windows (no console window). Log messages go to %TEMP%\firecraft.log there, and
// to ~/Library/Logs/FireCraft.log on macOS when started from the Finder (no terminal).
#![cfg_attr(windows, windows_subsystem = "windows")]

//! FireCraft desktop app (Windows, Linux, macOS).

#[cfg(target_os = "linux")]
mod linux_dark;
mod placement;
mod report;
mod saved_window;
mod splash;
mod system_fonts;

use std::sync::{Arc, Mutex, PoisonError};

use firecraft_ui_egui::{FireCraftApp, FolderKind, Platform, SaveStatus, file_size, tl};
use firecraft_ui_egui::{PNG_OPTIMIZER_ARGUMENT, png_optimizer_main};

/// The splash process, closed once the main window has drawn.
type SplashHandle = Arc<Mutex<Option<std::process::Child>>>;

fn close_splash(s: &SplashHandle) {
    if let Some(child) = s.lock().unwrap_or_else(PoisonError::into_inner).take() {
        splash::close(child);
    }
}

struct Desktop;

/// The title of the window asking where to save an export, with its size: the window may cover FireCraft's own,
/// which says it too.
fn export_title(size: usize) -> String {
    format!("{} ({})", tl!("Export"), file_size(size))
}

impl Platform for Desktop {
    fn open_file(&mut self) -> Option<(String, Vec<u8>)> {
        let path = rfd::FileDialog::new()
            .add_filter(tl!("Images"), &firecraft_ui_egui::OPEN_EXTENSIONS)
            .add_filter(tl!("Fireworks PNG"), &["png"])
            .add_filter(tl!("All files"), &["*"])
            .pick_file()?;
        let bytes = std::fs::read(&path).ok()?;
        Some((path.display().to_string(), bytes))
    }

    fn save_file(&mut self, suggested: &str, bytes: &[u8]) -> SaveStatus {
        let name = std::path::Path::new(suggested)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(name)
            .add_filter(tl!("Fireworks PNG"), &["png"])
            .save_file()
        else {
            return SaveStatus::Cancelled;
        };
        match std::fs::write(&path, bytes) {
            Ok(()) => SaveStatus::Saved(path.display().to_string()),
            Err(e) => SaveStatus::Failed(e.to_string()),
        }
    }

    fn export_file(&mut self, suggested: &str, bytes: &[u8]) -> SaveStatus {
        let ext = suggested.rsplit_once('.').map_or("png", |(_, e)| e).to_ascii_lowercase();
        let label = match ext.as_str() {
            "gif" => tl!("GIF image"),
            "jpg" | "jpeg" => tl!("JPEG image"),
            "webp" => tl!("WebP image"),
            "jxl" => tl!("JPEG XL image"),
            "avif" => tl!("AVIF image"),
            "tif" => tl!("TIFF image"),
            "bmp" => tl!("BMP image"),
            "ico" => tl!("Icon"),
            "act" => tl!("Color table"),
            _ => tl!("PNG image"),
        };
        let mut dialog = rfd::FileDialog::new().set_file_name(suggested).add_filter(label, &[ext.as_str()]);
        if ext != "act" {
            dialog = dialog.set_title(export_title(bytes.len()));
        }
        let Some(path) = dialog.save_file() else {
            return SaveStatus::Cancelled;
        };
        match std::fs::write(&path, bytes) {
            Ok(()) => SaveStatus::Saved(path.display().to_string()),
            Err(e) => SaveStatus::Failed(e.to_string()),
        }
    }

    fn export_files(&mut self, _name: &str, files: &[(String, Vec<u8>)]) -> SaveStatus {
        let size = files.iter().map(|(_, bytes)| bytes.len()).sum();
        let Some(dir) = rfd::FileDialog::new().set_title(export_title(size)).pick_folder() else {
            return SaveStatus::Cancelled;
        };
        let there = files.iter().filter(|(name, _)| dir.join(name).exists()).count();
        if there > 0 {
            let answer = rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Warning)
                .set_title("FireCraft")
                .set_description(tl!("The folder has files with the same names. Replace them?"))
                .set_buttons(rfd::MessageButtons::OkCancel)
                .show();
            if answer != rfd::MessageDialogResult::Ok {
                return SaveStatus::Cancelled;
            }
        }
        for (name, bytes) in files {
            if let Err(e) = std::fs::write(dir.join(name), bytes) {
                return SaveStatus::Failed(format!("{name}: {e}"));
            }
        }
        SaveStatus::Saved(dir.display().to_string())
    }

    fn png_optimizer(&self) -> Option<std::process::Command> {
        // (On Linux also when the program's file was replaced meanwhile.)
        let program = if cfg!(target_os = "linux") { "/proc/self/exe".into() } else { std::env::current_exe().ok()? };
        Some(std::process::Command::new(program))
    }

    fn open_image(&mut self) -> Option<(String, Vec<u8>)> {
        let path = rfd::FileDialog::new()
            .add_filter(tl!("Images"), &["png", "gif"])
            .add_filter(tl!("All files"), &["*"])
            .pick_file()?;
        let bytes = std::fs::read(&path).ok()?;
        Some((path.display().to_string(), bytes))
    }

    fn open_palette(&mut self) -> Option<(String, Vec<u8>)> {
        let path = rfd::FileDialog::new()
            .add_filter(tl!("Palettes"), &["act", "gif", "png"])
            .add_filter(tl!("All files"), &["*"])
            .pick_file()?;
        let bytes = std::fs::read(&path).ok()?;
        Some((path.display().to_string(), bytes))
    }

    fn pick_folder(&mut self, _kind: FolderKind) -> Option<String> {
        rfd::FileDialog::new()
            .pick_folder()
            .map(|p| p.display().to_string())
    }

    fn write_file(&mut self, path: &str, bytes: &[u8]) -> SaveStatus {
        // Write to a sibling temp file and rename, so a failed save never truncates the document.
        let tmp = format!("{path}.firecraft-tmp");
        match std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path)) {
            Ok(()) => SaveStatus::Saved(path.to_owned()),
            Err(e) => SaveStatus::Failed(e.to_string()),
        }
    }
    fn can_reopen(&self, path: &str) -> bool {
        std::path::Path::new(path).is_absolute()
    }

    fn reopen(&mut self, path: &str) -> Option<Result<Vec<u8>, String>> {
        Some(std::fs::read(path).map_err(|e| e.to_string()))
    }
}

struct App {
    inner: FireCraftApp,
    splash: SplashHandle,
    frames: u32,
    /// Windows: the window had the focus in the last frame.
    #[cfg(windows)]
    focused: bool,
    /// What draws the window, for the environment report; taken once that is written.
    report: Option<String>,
}

#[cfg(windows)]
impl App {
    /// Color the title bar again when the window gets the focus, the first time included. egui does it only when
    /// the theme changes, but winit sets the system's light or dark mode whenever any setting of Windows
    /// changes (`WM_SETTINGCHANGE`), without a word.
    fn renew_title_bar(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        if focused && !self.focused {
            let dark = firecraft_ui_egui::theme::pal().dark;
            let theme = if dark { egui::SystemTheme::Dark } else { egui::SystemTheme::Light };
            ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(theme));
        }
        self.focused = focused;
    }
}

impl eframe::App for App {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        for (key, text) in self.inner.stored_settings() {
            storage.set_string(key, text);
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        FireCraftApp::text_clipboard_keys(ctx, raw_input);
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.inner.logic(ctx);
        // The system's dark mode only needs watching while the window can be seen.
        #[cfg(target_os = "linux")]
        linux_dark::set_visible(ctx.input(|i| {
            let v = i.viewport();
            v.minimized != Some(true) && v.occluded != Some(true)
        }));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.inner.ui(ui);
        #[cfg(windows)]
        self.renew_title_bar(ui.ctx());
        // Close the splash once a frame has actually reached the screen (the second frame).
        if self.frames < 2 {
            self.frames += 1;
            if self.frames == 2 {
                close_splash(&self.splash);
                if let Some(graphics) = self.report.take() {
                    report::start(ui.ctx(), &graphics);
                }
            } else {
                ui.ctx().request_repaint();
            }
        }
    }
}

/// Window and renderer settings.
///
/// Renderer choice: wgpu on Vulkan/DX12/Metal first. wgpu's OpenGL path is left out by default
/// because some virtual GPUs (e.g. VirtualBox's SVGA3D driver) advertise OpenGL but fail to create
/// a context, leaving a black window. If no such adapter exists, `main` retries with the plain
/// OpenGL (glow) renderer. Override with `WGPU_BACKEND=vulkan|gl|...` or `FIRECRAFT_RENDERER=glow`.
fn native_options(renderer: eframe::Renderer) -> eframe::NativeOptions {
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("FireCraft")
            .with_inner_size([1280.0, 860.0]),
        renderer,
        // FireCraft handles Ctrl+X/C/V: objects go to the system clipboard in Fireworks MX's
        // format (text fields still get their keys, see `raw_input_hook`).
        clipboard_shortcuts: false,
        // Added in `system_fonts`, shared with document text.
        system_font_fallback: false,
        #[cfg(target_os = "macos")]
        event_loop_builder: Some(Box::new(|builder| {
            use winit::platform::macos::EventLoopBuilderExtMacOS as _;
            // Quit in the app's menu (Cmd+Q) and in the Dock would otherwise end the app at once,
            // unsaved documents included: with this they close the window, which asks.
            builder.with_close_requested_on_terminate(true);
        })),
        ..Default::default()
    };
    if renderer == eframe::Renderer::Wgpu && std::env::var_os("WGPU_BACKEND").is_none()
        && let eframe::egui_wgpu::WgpuSetup::CreateNew(create) = &mut options.wgpu_options.wgpu_setup
    {
        create.instance_descriptor.backends = eframe::wgpu::Backends::PRIMARY;
    }
    options
}

fn run(renderer: eframe::Renderer, launch: Launch, splash: SplashHandle) -> eframe::Result {
    eframe::run_native(
        saved_window::APP_ID,
        native_options(renderer),
        Box::new(move |cc| {
            if let Some(window) = cc.winit_window() {
                placement::keep_on_screen(window);
            }
            #[cfg(target_os = "linux")]
            linux_dark::start(&cc.egui_ctx);
            firecraft_ui_egui::theme::install_fonts(&cc.egui_ctx);
            system_fonts::install(&cc.egui_ctx);
            let mut app = FireCraftApp::new(Box::new(Desktop));
            app.set_clipboard_keys(true);
            if let Some(storage) = cc.storage {
                app.restore_settings(|key| storage.get_string(key));
            }
            // Windows: the title bar gets the theme's colors while the window is still hidden. egui does it only
            // after showing it, and once the bar stayed white, with its text (the user, 2027-01-02).
            #[cfg(windows)]
            if let Some(window) = cc.winit_window() {
                let dark = app.starts_dark(window.theme().map(|t| t == winit::window::Theme::Dark));
                window.set_theme(Some(if dark { winit::window::Theme::Dark } else { winit::window::Theme::Light }));
            }
            if let Some(v) = launch.ui_scale {
                app.set_ui_scale_override(v);
            }
            for f in launch.files {
                // A full path, so the file can go in File > Open Recent.
                let f = std::path::absolute(&f).map_or(f, |p| p.display().to_string());
                match std::fs::read(&f) {
                    Ok(bytes) => app.open_bytes(f, &bytes),
                    Err(e) => log::warn!("{f}: {e}"),
                }
            }
            Ok(Box::new(App {
                inner: app,
                splash,
                frames: 0,
                #[cfg(windows)]
                focused: false,
                report: report::wanted().then(|| report::graphics(cc)),
            }))
        }),
    )
}

/// True when the only Vulkan/DX12/Metal adapters are software rasterizers (e.g. VirtualBox,
/// whose 3D driver offers hardware OpenGL through GLX but no hardware Vulkan).
fn primary_adapters_are_software() -> bool {
    use eframe::wgpu;
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::PRIMARY;
    let instance = wgpu::Instance::new(desc);
    let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::PRIMARY));
    adapters
        .iter()
        .all(|a| a.get_info().device_type == wgpu::DeviceType::Cpu)
}

/// What FireCraft was started with: files to open, and a UI scale overriding the preference.
#[derive(Clone)]
struct Launch {
    files: Vec<String>,
    ui_scale: Option<u32>,
}

/// The command line: files, and `--ui-scale N` / `--ui-scale=N` (percent, 50-200; "150%" and
/// "1.5" work too), which overrides Preferences > UI Scale for this session, so a scale too
/// large or small to use can be set back in Preferences.
fn launch_args(args: impl Iterator<Item = String>) -> (Vec<String>, Option<u32>) {
    let mut files = Vec::new();
    let mut scale = None;
    let mut args = args.peekable();
    while let Some(a) = args.next() {
        let value = if a == "--ui-scale" {
            args.next()
        } else if let Some(v) = a.strip_prefix("--ui-scale=") {
            Some(v.to_owned())
        } else {
            files.push(a);
            continue;
        };
        match value.as_deref().and_then(firecraft_ui_egui::parse_ui_scale) {
            Some(v) => scale = Some(v),
            None => log::warn!(
                "--ui-scale needs a percentage from 50 to 200 (e.g. --ui-scale 100), not {:?}",
                value.unwrap_or_default()
            ),
        }
    }
    (files, scale)
}

fn main() -> eframe::Result {
    if std::env::args().nth(1).as_deref() == Some("--splash") {
        splash::run();
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some(PNG_OPTIMIZER_ARGUMENT) {
        let level = std::env::args().nth(2).and_then(|l| l.parse().ok()).unwrap_or(0);
        // (FireCraft hears of an error as the end of the answers.)
        let done = png_optimizer_main(level).is_ok();
        std::process::exit(i32::from(!done));
    }
    env_logger_init();
    let splash: SplashHandle = Arc::new(Mutex::new(splash::spawn()));
    let (files, ui_scale) = launch_args(std::env::args().skip(1));
    let result = run_with_fallback(Launch { files, ui_scale }, &splash);
    close_splash(&splash);
    result
}

fn run_with_fallback(launch: Launch, splash: &SplashHandle) -> eframe::Result {
    let forced = std::env::var("FIRECRAFT_RENDERER")
        .ok()
        .map(|v| v.to_ascii_lowercase());
    let (first, second) = match forced.as_deref() {
        Some("glow" | "gl" | "opengl") => return run(eframe::Renderer::Glow, launch, splash.clone()),
        Some("wgpu") => return run(eframe::Renderer::Wgpu, launch, splash.clone()),
        _ if std::env::var_os("WGPU_BACKEND").is_some() => (eframe::Renderer::Wgpu, eframe::Renderer::Glow),
        // No hardware Vulkan/DX12/Metal: OpenGL (glow) can still use the GPU; software wgpu is the fallback.
        _ if primary_adapters_are_software() => (eframe::Renderer::Glow, eframe::Renderer::Wgpu),
        _ => (eframe::Renderer::Wgpu, eframe::Renderer::Glow),
    };
    match run(first, launch.clone(), splash.clone()) {
        Ok(()) => Ok(()),
        Err(e) => {
            log::warn!("{first:?} renderer unavailable ({e}); retrying with {second:?}");
            run(second, launch, splash.clone())
        }
    }
}

fn env_logger_init() {
    // Minimal logger without extra dependencies: FireCraft's own warnings, and errors from any
    // crate (graphics drivers' informational warnings, e.g. the Vulkan loader's registry probes on
    // Windows, are dropped). Set FIRECRAFT_LOG=all to see every warning.
    struct L {
        all: bool,
        file: Option<std::sync::Mutex<std::fs::File>>,
    }
    impl log::Log for L {
        fn enabled(&self, m: &log::Metadata) -> bool {
            m.level() <= log::Level::Error
                || (m.level() <= log::Level::Warn && (self.all || m.target().starts_with("firecraft")))
        }
        fn log(&self, r: &log::Record) {
            if !self.enabled(r.metadata()) {
                return;
            }
            let line = format!("[{}] {}\n", r.level(), r.args());
            match &self.file {
                Some(f) => {
                    use std::io::Write;
                    let _ = f
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .write_all(line.as_bytes());
                }
                None => eprint!("{line}"),
            }
        }
        fn flush(&self) {}
    }
    // The last session's log survives one restart, so a crash report isn't lost by reopening.
    let file = log_file()
        .and_then(|p| {
            let _ = std::fs::rename(&p, p.with_file_name(previous_log_name(&p)));
            std::fs::File::create(p).ok()
        })
        .map(std::sync::Mutex::new);
    let to_file = file.is_some();
    let all = std::env::var("FIRECRAFT_LOG").is_ok_and(|v| v == "all");
    let logger = Box::leak(Box::new(L { all, file }));
    let _ = log::set_logger(logger).map(|()| log::set_max_level(log::LevelFilter::Warn));
    // A panic's message goes to stderr, which a Windows GUI app (or a Mac app opened from the
    // Finder) doesn't have: put it and the backtrace in the log too.
    if to_file {
        let default = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // The message first: finding the functions' names takes memory and stack, and can fail too.
            log::error!("FireCraft {} crashed: {info}", env!("CARGO_PKG_VERSION"));
            log::error!("{}", std::backtrace::Backtrace::force_capture());
            default(info);
        }));
    }
}

/// firecraft.log -> firecraft-previous.log
fn previous_log_name(p: &std::path::Path) -> String {
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("firecraft");
    let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("log");
    format!("{stem}-previous.{ext}")
}

/// Where log messages go when nobody would see them on stderr: a Windows GUI app has no
/// console, and a Mac app started from the Finder or the Dock has no terminal (Console.app shows
/// ~/Library/Logs). None: stderr.
fn log_file() -> Option<std::path::PathBuf> {
    use std::io::IsTerminal as _;
    if cfg!(windows) {
        return Some(std::env::temp_dir().join("firecraft.log"));
    }
    if cfg!(target_os = "macos") && !std::io::stderr().is_terminal() {
        let dir = std::path::PathBuf::from(std::env::var_os("HOME")?).join("Library").join("Logs");
        std::fs::create_dir_all(&dir).ok()?;
        return Some(dir.join("FireCraft.log"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::launch_args;

    fn args(a: &[&str]) -> (Vec<String>, Option<u32>) {
        launch_args(a.iter().map(|s| s.to_string()))
    }

    #[test]
    fn ui_scale_option() {
        assert_eq!(args(&["a.png", "--ui-scale", "150"]), (vec!["a.png".to_owned()], Some(150)));
        assert_eq!(args(&["--ui-scale=100%", "b.png"]), (vec!["b.png".to_owned()], Some(100)));
        assert_eq!(args(&["--ui-scale=1.25"]).1, Some(125));
        assert_eq!(args(&["--ui-scale", "900"]).1, None);
        assert_eq!(args(&["--ui-scale"]), (vec![], None));
    }
}
