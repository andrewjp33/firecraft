//! FireCraft's workspace, laid out like Fireworks MX:
//!
//! ```text
//! +--------------------------------------------------------------------------+
//! | File Edit View Select Modify Text Commands Filters Window Help           |
//! +------+-------------------------------------------------------+-----------+
//! |Tools | document windows (or tabs, Edit > Preferences)        | Optimize  |
//! |Select|  [Original][Preview][2-Up][4-Up]                      | Layers    |
//! |Bitmap|   canvas                                              | Frames/   |
//! |Vector|                                                       |  History  |
//! |Web   |                                                       | Assets    |
//! |Colors+-------------------------------------------------------+ Parameters|
//! |View  | Properties (context-sensitive Property inspector)     |           |
//! +------+-------------------------------------------------------+-----------+
//! ```
//!
//! All edits go through `firecraft-engine`; this crate only draws state and maps input.

// First, so `tl!` is in scope in every module below.
#[macro_use]
pub mod i18n;
mod align_panel;
pub mod browser_keys;
mod canvas;
mod closing;
mod content_brush;
mod crop_tool;
mod size_dialogs;
pub mod cursors;
mod dialogs;
mod fade_dialog;
mod motion_path;
pub mod effects_ui;
mod exporting;
mod previewing;
mod background;
mod fill_ui;
mod font_picker;
mod fpui;
mod gradient_ui;
mod icons;
mod inspector;
mod lasso_tool;
mod live_move;
mod library;
mod selection_brush;
mod marquee_keys;
mod menus;
mod nine;
mod optimize;
mod panels;
mod params_ui;
mod path_tool;
mod pixels;
mod psfx_ui;
mod recent;
mod stroke_dialog;
mod stroke_panel;
mod tables_ui;
mod text_editor;
mod shape_handles;
mod text_handles;
mod text_menu;
mod text_tool;
pub mod theme;
mod thumbs;
mod tiles;
mod tip_keys;
pub mod tool_settings;
mod tools_panel;
mod transform_tool;
mod viewport;

use firecraft_text::font::borrow::Cjk;
use std::collections::HashMap;

use egui::{Pos2, Vec2};
use firecraft_engine::Session;
pub use canvas::file_size;
/// For the desktop, whose program is the PNG optimizer too ([`Platform::png_optimizer`]).
#[cfg(not(target_arch = "wasm32"))]
pub use firecraft_io::export::{PNG_OPTIMIZER_ARGUMENT, png_optimizer_main};
/// File extensions File > Open reads (for the host's file dialog).
pub use firecraft_io::formats::OPEN_EXTENSIONS;
pub(crate) use viewport::Viewport;

/// How a save went, as far as the host knows when it returns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveStatus {
    /// Written; the path or name to remember for the document.
    Saved(String),
    Cancelled,
    Failed(String),
    /// Still running (browser file pickers are asynchronous); [`Platform::take_saved`] gives the
    /// outcome later.
    Pending,
}

/// The Fireworks folders set in Edit > Preferences.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FolderKind {
    Textures,
    Patterns,
    Fonts,
    /// Fonts the browser handed over, loaded as they're needed.
    InstalledFonts,
}

/// Fonts that stand in for one that isn't here, best first.
const STAND_INS: [&str; 4] = ["Arial", "Liberation Sans", "Helvetica", "DejaVu Sans"];

/// Whether text can use the computer's fonts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontAccess {
    /// It can (the desktop; a browser once it was allowed, or a Fonts folder was chosen).
    Ready,
    /// The browser can be asked (Chrome, Edge).
    Ask,
    /// The browser can't hand them over, but reads a folder of them (Firefox, Safari).
    Folder,
    /// Fonts are being read: the kept copy of a Fonts folder after a reload, a folder just chosen,
    /// dropped or pasted (an import: its fonts read, then kept in the browser), or the browser's
    /// list of installed fonts.
    Loading(FontLoading),
}

/// What the user should know about the Fonts folder kept in the browser ([`Platform::take_kept_fonts`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeptFonts {
    /// At the start of a visit: the kept copy lacks files (kept, of total); its import didn't finish.
    CutShort { kept: u32, total: u32 },
    /// An import couldn't keep the fonts (the browser's error): they work until the page closes.
    NotKept(String),
    /// At the start of a visit: the kept copy couldn't be read (the browser's error).
    NotRead(String),
}

/// How far [`FontAccess::Loading`] is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FontLoading {
    /// How many of how many font files are done, when that's known (`total` > 0).
    pub done: u32,
    pub total: u32,
    /// An import is keeping the files in the browser (after reading their fonts' names).
    pub keeping: bool,
    /// A chosen, dropped or pasted Fonts folder's import, which [`Platform::cancel_font_import`]
    /// stops.
    pub import: bool,
}

/// A free font for a language (see [`Cjk`]) that a browser can get from FireCraft's site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FontDownload {
    /// Not here (the desktop uses the computer's fonts).
    Unavailable,
    /// Whether an earlier visit kept it isn't known yet.
    Checking,
    Offered,
    /// Kept from an earlier visit: one of [`Platform::installed_fonts`], loaded as they are.
    Kept,
    Loading,
    Failed(String),
    Done,
}

/// What a save in progress is for.
#[derive(Clone, Copy, Debug)]
enum SaveTarget {
    /// The document with this id.
    Doc(u64),
    Export,
    /// The Optimize panel's Save Palette.
    Palette,
}

/// Where slow exports are made, for File > Export and the Preview tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlowExports {
    /// In a thread (the desktop).
    Threads,
    /// In the background, through [`Platform::start_work`] (the browser).
    Background,
    /// At once, and PNG files without the optimizer (the build for older browsers).
    WithoutOptimizer,
}

/// Who wants work done in the background. Each can have one piece of it at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WorkFor {
    Export,
    Preview,
}

/// Work for the background ([`Platform::start_work`]).
pub enum Task<'a> {
    /// The PNG optimizer.
    Optimize { png: &'a [u8], level: u8 },
    /// Encode this, whose pictures follow one by one ([`firecraft_io::export::Encoding`]).
    Encode(&'a firecraft_io::export::Job),
    /// The next picture.
    Picture(&'a firecraft_raster::RgbaImage),
}

/// What the work in the background has to say ([`Platform::work_news`]).
#[derive(Clone, Debug)]
pub enum WorkNews {
    /// A new stretch of the work began, `elapsed` seconds after the whole.
    Step { step: firecraft_io::export::ExportStep, elapsed: f64 },
    /// [`Task::Optimize`]'s file.
    Optimized(Vec<u8>),
    /// What [`Task::Encode`] made.
    Encoded(Box<firecraft_io::export::Exported>),
    /// Why it couldn't run, or stopped.
    Failed(String),
}

/// Host services the shell needs (file dialogs differ between desktop and browser).
pub trait Platform {
    /// Ask the user for a file to open: (display name, bytes). `None` when cancelled, or when the
    /// file arrives later through [`Platform::take_opened`].
    fn open_file(&mut self) -> Option<(String, Vec<u8>)>;
    /// Ask where to save `bytes` and write them. `suggested` is a file name.
    fn save_file(&mut self, suggested: &str, bytes: &[u8]) -> SaveStatus;
    /// Ask where to save an export and write it. `suggested` is a file name whose extension
    /// says the type (`.gif`, `.jpg`, `.webp`...). Default: as [`Platform::save_file`].
    fn export_file(&mut self, suggested: &str, bytes: &[u8]) -> SaveStatus {
        self.save_file(suggested, bytes)
    }
    /// Ask where to save several exports and write them. Default (a browser saves one file at a
    /// time): together in `name`.zip.
    fn export_files(&mut self, name: &str, files: &[(String, Vec<u8>)]) -> SaveStatus {
        self.export_file(&format!("{name}.zip"), &firecraft_io::export::zip(files))
    }
    /// Whether the user can be asked where to save a file now. A browser allows that only for a few
    /// seconds after a click or a key press.
    fn can_ask_where_to_save(&self) -> bool {
        true
    }
    /// Where slow exports are worked on.
    fn slow_exports(&self) -> SlowExports {
        SlowExports::Threads
    }
    /// [`SlowExports::Threads`]: this program, to start once more as the PNG optimizer, which can then be stopped at
    /// any moment ([`firecraft_io::export::optimize_png_in_process`]). `None`: it runs in the thread.
    #[cfg(not(target_arch = "wasm32"))]
    fn png_optimizer(&self) -> Option<std::process::Command> {
        None
    }
    /// [`SlowExports::Background`]: begin a piece of work.
    fn start_work(&mut self, _what: WorkFor, _task: Task<'_>) {}
    /// What came from that since the last call.
    fn work_news(&mut self, _what: WorkFor) -> Vec<WorkNews> {
        Vec::new()
    }
    /// Stop it if it's running, and free its memory.
    fn stop_work(&mut self, _what: WorkFor) {}
    /// Write to a known path (Save on an already-saved document). Default: ask.
    fn write_file(&mut self, path: &str, bytes: &[u8]) -> SaveStatus {
        self.save_file(path, bytes)
    }
    /// The outcome of the save that returned [`SaveStatus::Pending`], once it has finished.
    fn take_saved(&mut self) -> Option<SaveStatus> {
        None
    }
    /// A saved path as the user should see it.
    fn display_path(&self, path: &str) -> String {
        path.to_owned()
    }
    /// Begin reading a dropped file (browsers read files asynchronously); results are returned
    /// later by [`Platform::take_opened`].
    fn read_dropped(&mut self, _file: egui::DroppedFileHandle) {}
    /// Files read since the last call, ready to open, or why one could not be read.
    fn take_opened(&mut self) -> Vec<Result<(String, Vec<u8>), String>> {
        Vec::new()
    }
    /// Ask for an image to use as a texture (PNG or GIF): (display name, bytes). `None` when
    /// cancelled, or when the file arrives later through [`Platform::take_image`].
    fn open_image(&mut self) -> Option<(String, Vec<u8>)> {
        self.open_file()
    }
    /// The image asked for by an earlier [`Platform::open_image`], once read, or why it could
    /// not be read.
    fn take_image(&mut self) -> Option<Result<(String, Vec<u8>), String>> {
        None
    }
    /// Ask for a folder. `None` when cancelled, or when the answer arrives later through
    /// [`Platform::take_folder`].
    fn pick_folder(&mut self, _kind: FolderKind) -> Option<String> {
        None
    }
    /// The answer to an earlier [`Platform::pick_folder`], once its files are read.
    fn take_folder(&mut self) -> Option<(FolderKind, Result<String, String>)> {
        None
    }
    /// The (file name, contents) of a folder only the host can read (a browser can't open a
    /// path); empty when the folder setting is an ordinary path.
    fn folder_files(&self, _kind: FolderKind) -> Vec<(String, Vec<u8>)> {
        Vec::new()
    }
    /// Changes whenever [`Platform::folder_files`] may give something new.
    fn folder_revision(&self) -> u64 {
        0
    }
    /// Whether the computer's fonts are here, or how to get them.
    fn font_access(&self) -> FontAccess {
        FontAccess::Ready
    }
    /// Whether the free font for a language can be had, and how far that is.
    fn font_download(&self, _language: Cjk) -> FontDownload {
        FontDownload::Unavailable
    }
    /// Get it. It arrives in [`Platform::folder_files`] as [`FolderKind::InstalledFonts`].
    fn download_font(&mut self, _language: Cjk) {}
    /// Ask the browser for them ([`FontAccess::Ask`]); the outcome arrives through [`Platform::take_fonts_status`].
    fn request_fonts(&mut self) {}
    /// The answer to [`Platform::request_fonts`]: how many families, or why not.
    fn take_fonts_status(&mut self) -> Option<Result<usize, String>> {
        None
    }
    /// What the user should know about the Fonts folder kept in the browser. Told once.
    fn take_kept_fonts(&mut self) -> Option<KeptFonts> {
        None
    }
    /// Cancel: stop the import of a Fonts folder under way ([`FontLoading::import`]). The fonts
    /// kept by then are offered.
    fn cancel_font_import(&mut self) {}
    /// The installed font families on offer (their data is loaded as needed).
    fn installed_fonts(&self) -> Vec<String> {
        Vec::new()
    }
    /// Fetch an installed font's data, by family or PostScript name, if it's on offer. It arrives
    /// in [`Platform::folder_files`] as [`FolderKind::InstalledFonts`].
    fn load_installed_font(&mut self, _name: &str) {}
    /// Whether pictures pasted now should come in: a document is open and no text is being
    /// typed (where a paste is text). Told every frame; the browser uses it to decide whether a
    /// paste event's picture is FireCraft's to take.
    fn set_accepts_pictures(&mut self, _accepts: bool) {}
    /// Whether [`Platform::read_clipboard`] can look at the system clipboard (the browser's
    /// Clipboard API; the desktop reads it directly).
    fn can_read_clipboard(&self) -> bool {
        false
    }
    /// Start reading a picture from the system clipboard (Edit > Paste in the browser). The
    /// answer arrives through [`Platform::take_pasted`] as [`HostPaste::Read`].
    fn read_clipboard(&mut self) {}
    /// Start reading the system clipboard's picture for File > New, only where the user has
    /// already allowed it: never a question. The answer, if there's a picture, arrives through
    /// [`Platform::take_pasted`] as [`HostPaste::NewDocument`]. (The desktop reads it directly.)
    fn peek_clipboard(&mut self) {}
    /// Put copied objects' PNG on the system clipboard as a picture, for the host to do itself
    /// (the browser's Clipboard API; the desktop uses `firecraft_sysclip`). False if it can't, and
    /// FireCraft puts a note there instead.
    fn copy_picture(&mut self, _png: &[u8]) -> bool {
        false
    }
    /// Pictures the host got from the system clipboard since the last call.
    fn take_pasted(&mut self) -> Vec<HostPaste> {
        Vec::new()
    }
    /// Whether the file at a document path can be opened again later without asking for it
    /// (File > Open Recent): a full path on the desktop, a file the browser gave a handle for.
    fn can_reopen(&self, _path: &str) -> bool {
        false
    }
    /// Read a recent file again: its bytes, or why it can't be read. `None`: the answer arrives
    /// later through [`Platform::take_opened`] (with this path).
    fn reopen(&mut self, _path: &str) -> Option<Result<Vec<u8>, String>> {
        Some(Err(tl!("this file can't be opened again from here").into()))
    }
    /// The interface is shown in this language (`ja`) from now on; also said at the start.
    fn language_changed(&mut self, _code: &str) {}
    /// The recent-file list changed (the browser keeps those files' handles for later visits).
    fn recent_changed(&mut self, _paths: &[String]) {}
    /// Ask for a palette file (the Optimize panel's Load Palette: a color table `.act`, a GIF or
    /// a PNG 8): (display name, bytes). `None` when cancelled, or when the file arrives later
    /// through [`Platform::take_palette`].
    fn open_palette(&mut self) -> Option<(String, Vec<u8>)> {
        self.open_file()
    }
    /// The palette file asked for by [`Platform::open_palette`], once read, or why it could not be.
    fn take_palette(&mut self) -> Option<Result<(String, Vec<u8>), String>> {
        None
    }
}

/// A picture (image file bytes: PNG, JPEG, GIF...) the host read from the system clipboard.
pub enum HostPaste {
    /// Pasted with the keyboard (the browser's paste event): Edit > Paste it.
    Picture(ClipboardPicture),
    /// The answer to [`Platform::read_clipboard`]: a picture, none on the clipboard, or why
    /// the clipboard could not be read.
    Read(Result<Option<ClipboardPicture>, String>),
    /// The answer to [`Platform::peek_clipboard`]: the picture File > New takes its size from.
    NewDocument(ClipboardPicture),
}

/// A picture the browser read from the system clipboard, and the HTML copied with it. A browser
/// keeps only the picture of a PNG it's given; FireCraft's copy of objects also puts their
/// Fireworks PNG in that HTML (`firecraft_io::fireworks_png_in_html`).
pub struct ClipboardPicture {
    /// The picture file's bytes (PNG, JPEG...); empty when there's only HTML.
    pub picture: Vec<u8>,
    pub html: Option<String>,
}

impl ClipboardPicture {
    /// What to paste: the Fireworks PNG in the HTML, else the picture (`None`: neither).
    pub fn into_bytes(self) -> Option<Vec<u8>> {
        self.html
            .as_deref()
            .and_then(|h| firecraft_io::fireworks_png_in_html(h.as_bytes()))
            .or_else(|| (!self.picture.is_empty()).then_some(self.picture))
    }
}

/// User preferences (Edit > Preferences).
#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    /// Open documents as tabs in one window instead of separate document windows.
    pub tabs: bool,
    pub show_tools: bool,
    pub show_properties: bool,
    pub show_dock: bool,
    /// Edit > Preferences > Undo Steps.
    pub undo_steps: usize,
    /// Colour math for new documents.
    pub color_math: firecraft_raster::ColorMath,
    /// Magic Wand / selection anti-alias style last chosen in the Property inspector.
    pub aa_style: firecraft_raster::AntiAliasStyle,
    /// File > New's last settings: width, height, resolution, canvas (None = transparent).
    pub new_doc: (u32, u32, f64, Option<firecraft_raster::Rgba>),
    /// File > New's last resolution unit: pixels/cm (else pixels/inch).
    pub new_doc_cm: bool,
    /// Tool cursors: FireCraft's own (Fireworks style) or the system's.
    pub cursor_style: cursors::CursorStyle,
    /// New documents draw perspective symbols as Fireworks MX does (else a pixel-correct warp).
    pub mx_perspective: bool,
    /// New documents save text exactly as Fireworks MX writes it (`Document::mx_text`).
    pub mx_text: bool,
    /// Show objects while moving them: dragged with the Pointer, or scaled, rotated, skewed or
    /// distorted (off: only their outline or box moves, and the canvas redraws once on release,
    /// for slower computers).
    pub live_drag: bool,
    /// Mouse highlight (Fireworks: Preferences > Editing): the object the Pointer or
    /// Subselection tool would select is outlined in red under the mouse.
    pub mouse_highlight: bool,
    /// The Optimize panel's Show Swatch Feedback: the color table's swatch of the Preview pixel
    /// under the pointer is outlined (Fireworks MX's `XPDPaletteFeedback`, on).
    pub swatch_feedback: bool,
    /// Commands > Text's case changes follow the interface language's rules (Turkish İ and ı...);
    /// off, they do what Fireworks CS6's do.
    pub text_case_language: bool,
    /// Numeric Transform's Scale Attributes: strokes, fills and Live Effects scale with the
    /// objects (Fireworks MX's default, on).
    pub scale_attributes: bool,
    /// Scale strokes and effects (Fireworks CS6's preference, on): stroke widths and Live Effects
    /// follow objects transformed with the tools, Rotate and Flip, and W and H.
    pub scale_strokes_effects: bool,
    /// Textures scale and turn with their objects (a FireCraft addition, off as in Fireworks);
    /// also what Numeric Transform's Scale Textures starts with.
    pub scale_textures: bool,
    /// Show the notice that the Web Layer can't be renamed, unshared, duplicated or deleted
    /// (off once its "Don't show again" was ticked; Fireworks MX's `DisableNotice 3132`).
    pub web_layer_notice: bool,
    /// The same for the Painting layer in a Bitmap symbol's Symbol Editor.
    pub painting_layer_notice: bool,
    /// The dock's groups shown open (their keys, `panels::GROUP_KEYS`), as the user left them;
    /// Layers and Parameters at first.
    pub dock_open: Vec<String>,
    /// The Optimize and Align group shows its Align tab (else Optimize), as the user left it.
    pub align_tab: bool,
    /// The tab the Pages, Frames, and History group shows, as the user left it.
    pub frames_tab: panels::FramesTab,
    /// Fireworks' install folder (or a folder of textures), for its textures; empty: look in
    /// the usual places.
    pub textures_dir: String,
    /// Fireworks' Patterns folder (for pattern fills, once they exist).
    pub patterns_dir: String,
    /// A folder of fonts to use besides the installed ones.
    pub fonts_dir: String,
    /// Edit > Preferences > UI Scale, in percent ([`UI_SCALE_RANGE`]): the whole interface drawn
    /// this much larger or smaller than the system's display scaling would draw it (100: as the
    /// system scales it, whatever the monitor's DPI). The `--ui-scale` launch option overrides it
    /// for one session.
    pub ui_scale: u32,
    /// The answer to "Automatically add new frames?" when an animation runs past the last frame,
    /// once "Don't show again" was ticked (Fireworks MX's prompt); `None`: ask.
    pub add_frames: Option<bool>,
    /// Image Size's Constrain Proportions, Resample Image and method, kept as Fireworks MX keeps
    /// them (its preferences `ResizeConstrain`, `ResizeResample`, `ImageSizeTransformMode`).
    pub image_size_constrain: bool,
    pub image_size_resample: bool,
    pub image_size_method: firecraft_raster::transform::Resample,
    /// Preferences > Interpolation: how bitmaps are resampled when objects are scaled, rotated,
    /// skewed or distorted (Fireworks MX: General > Interpolation, `EditTransformMode`,
    /// Bicubic by default; Image Size keeps its own).
    pub interpolation: firecraft_raster::transform::Resample,
    /// The Align panel's To Canvas and Anchors toggles and the part of each point Anchors mode
    /// lines up (Fireworks MX's panel keeps these between sessions).
    pub align_to_canvas: bool,
    pub align_anchors: bool,
    pub align_part: firecraft_engine::align_panel::PointPart,
    /// The Space buttons' gap in pixels (Fireworks CS6's spacing field); `None`: Evenly.
    pub align_spacing: Option<i32>,
    /// The last gap typed (Fireworks CS6 offers it in the field's menu and brings it back when
    /// the field is clicked while showing Evenly).
    pub align_spacing_px: i32,
    /// Preferences > Theme: Classic (Fireworks MX's look), Classic Dark, Modern, Modern Dark.
    pub theme: theme::ThemeKind,
    /// Preferences > Read dark mode from system: the light or dark version of the theme as
    /// the system's dark mode is, switching when it does.
    pub theme_follow_system: bool,
    /// Preferences > Accent color, in place of the default #3399FF (`None`).
    pub accent: Option<firecraft_raster::Rgba>,
    /// Help > Language (and Preferences): the interface language's code, or
    /// [`i18n::AUTO`] for the system's.
    pub language: String,
}

/// The UI Scale preference's range, in percent.
pub const UI_SCALE_RANGE: std::ops::RangeInclusive<u32> = 50..=200;

/// A UI scale given as text ("150", "150%", "1.5"): percent, `None` if it isn't a number in
/// [`UI_SCALE_RANGE`] (a bare number up to 4 is read as a factor: "1.5" is 150%).
pub fn parse_ui_scale(text: &str) -> Option<u32> {
    let t = text.trim().trim_end_matches('%').trim();
    let v: f64 = t.parse().ok().filter(|v: &f64| v.is_finite())?;
    let pct = if v <= 4.0 && !text.contains('%') { v * 100.0 } else { v };
    let pct = pct.round();
    (pct >= *UI_SCALE_RANGE.start() as f64 && pct <= *UI_SCALE_RANGE.end() as f64).then_some(pct as u32)
}

impl Prefs {
    /// Key under which the apps store the preferences (eframe storage).
    pub const STORAGE_KEY: &'static str = "firecraft.prefs";

    /// `key=value` lines; unknown keys are ignored so older/newer versions can share the file.
    pub fn serialize(&self) -> String {
        let math = match self.color_math {
            firecraft_raster::ColorMath::Classic => "classic",
            firecraft_raster::ColorMath::Precise => "precise",
        };
        let aa = match self.aa_style {
            firecraft_raster::AntiAliasStyle::Smooth => "smooth",
            firecraft_raster::AntiAliasStyle::Classic => "classic",
        };
        format!(
            "tabs={}\nshow_tools={}\nshow_properties={}\nshow_dock={}\nundo_steps={}\nnew_doc_color_math={math}\naa_style={aa}\nnew_doc={}x{}@{}{}:{}\ncursor_style={}\nlive_drag={}\nmouse_highlight={}\ntextures_dir={}\npatterns_dir={}\nmx_perspective={}\nmx_text={}\nfonts_dir={}\nui_scale={}\nadd_frames={}\nimage_size_constrain={}\nimage_size_resample={}\nimage_size_method={}\ninterpolation={}\nalign_to_canvas={}\nalign_anchors={}\nalign_part={}\nalign_spacing={}\nalign_spacing_px={}\ntheme={}\ntheme_follow_system={}\naccent={}\nswatch_feedback={}\ntext_case_language={}\nscale_attributes={}\nscale_strokes_effects={}\nscale_textures={}\nweb_layer_notice={}\npainting_layer_notice={}\ndock_open={}\ndock_tabs={}\nlanguage={}\n",
            self.tabs,
            self.show_tools,
            self.show_properties,
            self.show_dock,
            self.undo_steps,
            self.new_doc.0,
            self.new_doc.1,
            self.new_doc.2,
            if self.new_doc_cm { "cm" } else { "" },
            self.new_doc
                .3
                .map_or_else(|| "transparent".to_owned(), |c| c.to_hex()),
            self.cursor_style.key(),
            self.live_drag,
            self.mouse_highlight,
            self.textures_dir.replace(['\n', '\r'], ""),
            self.patterns_dir.replace(['\n', '\r'], ""),
            self.mx_perspective,
            self.mx_text,
            self.fonts_dir.replace(['\n', '\r'], ""),
            self.ui_scale,
            match self.add_frames {
                None => "ask",
                Some(true) => "yes",
                Some(false) => "no",
            },
            self.image_size_constrain,
            self.image_size_resample,
            self.image_size_method.key(),
            self.interpolation.key(),
            self.align_to_canvas,
            self.align_anchors,
            align_panel::part_key(self.align_part),
            align_panel::spacing_text(self.align_spacing),
            self.align_spacing_px,
            self.theme.key(),
            self.theme_follow_system,
            self.accent.map(|c| c.to_hex()).unwrap_or_default(),
            self.swatch_feedback,
            self.text_case_language,
            self.scale_attributes,
            self.scale_strokes_effects,
            self.scale_textures,
            self.web_layer_notice,
            self.painting_layer_notice,
            self.dock_open.join(","),
            dock_tabs_text(self.align_tab, self.frames_tab),
            self.language.replace(['\n', '\r'], ""),
        )
    }

    /// Edit > Preferences / View > Theme: `kind` chosen. While reading dark mode from the
    /// system, a theme of the other darkness than the system's turns that off (else the choice
    /// would be undone at once).
    pub fn choose_theme(&mut self, kind: theme::ThemeKind, system_dark: Option<bool>) {
        if system_dark.is_some_and(|d| d != kind.is_dark()) {
            self.theme_follow_system = false;
        }
        self.theme = kind;
    }

    pub fn parse(text: &str) -> Self {
        let mut p = Self::default();
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            let flag = v.trim() == "true";
            match k.trim() {
                "tabs" => p.tabs = flag,
                "show_tools" => p.show_tools = flag,
                "show_properties" => p.show_properties = flag,
                "show_dock" => p.show_dock = flag,
                "undo_steps" => {
                    if let Ok(n) = v.trim().parse::<usize>() {
                        p.undo_steps = n.clamp(1, firecraft_engine::MAX_UNDO_STEPS);
                    }
                }
                // (The pre-2026-11-01 key "color_math" recorded the old Fireworks MX default and is
                // ignored, so the new FireCraft default applies.)
                "new_doc_color_math" => {
                    p.color_math = if v.trim() == "precise" {
                        firecraft_raster::ColorMath::Precise
                    } else {
                        firecraft_raster::ColorMath::Classic
                    }
                }
                "new_doc" => {
                    if let Some((d, cm)) = parse_new_doc(v.trim()) {
                        p.new_doc = d;
                        p.new_doc_cm = cm;
                    }
                }
                "cursor_style" => p.cursor_style = cursors::CursorStyle::from_key(v.trim()),
                "mx_perspective" => p.mx_perspective = v.trim() == "true",
                "mx_text" => p.mx_text = v.trim() == "true",
                "live_drag" => p.live_drag = flag,
                "mouse_highlight" => p.mouse_highlight = flag,
                "swatch_feedback" => p.swatch_feedback = flag,
                "text_case_language" => p.text_case_language = flag,
                "scale_attributes" => p.scale_attributes = flag,
                "scale_strokes_effects" => p.scale_strokes_effects = flag,
                "scale_textures" => p.scale_textures = flag,
                "web_layer_notice" => p.web_layer_notice = flag,
                "painting_layer_notice" => p.painting_layer_notice = flag,
                "dock_open" => {
                    p.dock_open = v
                        .split(',')
                        .map(str::trim)
                        .filter(|k| !k.is_empty())
                        .map(str::to_owned)
                        .collect();
                }
                "dock_tabs" => {
                    let shown = |k: &str| v.split(',').any(|t| t.trim() == k);
                    p.align_tab = shown("align");
                    p.frames_tab = panels::FramesTab::ALL.into_iter().find(|t| shown(t.key())).unwrap_or_default();
                }
                // `fireworks_dir` is the older name; an install folder still finds its textures.
                "textures_dir" | "fireworks_dir" => p.textures_dir = v.trim().to_owned(),
                "patterns_dir" => p.patterns_dir = v.trim().to_owned(),
                "image_size_constrain" => p.image_size_constrain = flag,
                "image_size_resample" => p.image_size_resample = flag,
                "interpolation" => {
                    p.interpolation = firecraft_raster::transform::Resample::from_key(v.trim());
                }
                "image_size_method" => {
                    p.image_size_method = firecraft_raster::transform::Resample::from_key(v.trim());
                }
                "fonts_dir" => p.fonts_dir = v.trim().to_owned(),
                "theme" => p.theme = theme::ThemeKind::from_key(v.trim()),
                "theme_follow_system" => p.theme_follow_system = flag,
                "language" if !v.trim().is_empty() => p.language = v.trim().to_owned(),
                "accent" => {
                    p.accent = firecraft_raster::Rgba::from_hex(v.trim()).map(|c| firecraft_raster::Rgba { a: 255, ..c });
                }
                "align_to_canvas" => p.align_to_canvas = flag,
                "align_anchors" => p.align_anchors = flag,
                "align_part" => p.align_part = align_panel::part_from_key(v.trim()),
                "align_spacing" => p.align_spacing = align_panel::parse_spacing(v),
                "align_spacing_px" => p.align_spacing_px = align_panel::parse_spacing(v).unwrap_or(0),
                "ui_scale" => {
                    if let Ok(n) = v.trim().parse::<u32>() {
                        p.ui_scale = n.clamp(*UI_SCALE_RANGE.start(), *UI_SCALE_RANGE.end());
                    }
                }
                "add_frames" => {
                    p.add_frames = match v.trim() {
                        "yes" => Some(true),
                        "no" => Some(false),
                        _ => None,
                    }
                }
                "aa_style" => {
                    p.aa_style = if v.trim() == "classic" {
                        firecraft_raster::AntiAliasStyle::Classic
                    } else {
                        firecraft_raster::AntiAliasStyle::Smooth
                    }
                }
                _ => {}
            }
        }
        p
    }
}

/// The `dock_tabs` preference: the tab each dock group with tabs shows, by name.
fn dock_tabs_text(align: bool, frames: panels::FramesTab) -> String {
    let optimize = if align { "align" } else { "optimize" };
    format!("{optimize},{}", frames.key())
}

/// `WxH@RES:canvas` with canvas `transparent` or a hex colour.
/// `WxH@R:canvas`, R in pixels/inch or `Rcm` in pixels/cm.
#[allow(clippy::type_complexity)]
fn parse_new_doc(v: &str) -> Option<((u32, u32, f64, Option<firecraft_raster::Rgba>), bool)> {
    let (size, rest) = v.split_once('@')?;
    let (w, h) = size.split_once('x')?;
    let (res, canvas) = rest.split_once(':')?;
    let (res, cm) = res.strip_suffix("cm").map_or((res, false), |r| (r, true));
    let (w, h, res): (u32, u32, f64) = (w.parse().ok()?, h.parse().ok()?, res.parse().ok()?);
    if !(1..=32_000).contains(&w) || !(1..=32_000).contains(&h) || !(1.0..=100_000.0).contains(&res) {
        return None;
    }
    let canvas = if canvas == "transparent" {
        None
    } else {
        Some(firecraft_raster::Rgba::from_hex(canvas)?)
    };
    Some(((w, h, res, canvas), cm))
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            tabs: false,
            show_tools: true,
            show_properties: true,
            show_dock: true,
            undo_steps: firecraft_engine::DEFAULT_UNDO_STEPS,
            // FireCraft's improved formulas by default (Fireworks-exact is an option).
            color_math: firecraft_raster::ColorMath::Precise,
            aa_style: firecraft_raster::AntiAliasStyle::Smooth,
            new_doc: (660, 440, 72.0, Some(firecraft_raster::Rgba::WHITE)),
            new_doc_cm: false,
            cursor_style: cursors::CursorStyle::Fireworks,
            mx_perspective: false,
            mx_text: false,
            live_drag: true,
            mouse_highlight: true,
            swatch_feedback: true,
            text_case_language: true,
            scale_attributes: true,
            scale_strokes_effects: true,
            scale_textures: false,
            web_layer_notice: true,
            painting_layer_notice: true,
            dock_open: vec!["layers".to_owned(), "parameters".to_owned()],
            align_tab: false,
            frames_tab: panels::FramesTab::default(),
            textures_dir: String::new(),
            patterns_dir: String::new(),
            fonts_dir: String::new(),
            ui_scale: 100,
            add_frames: None,
            image_size_constrain: true,
            image_size_resample: true,
            image_size_method: firecraft_raster::transform::Resample::Bicubic,
            interpolation: firecraft_raster::transform::Resample::Bicubic,
            align_to_canvas: false,
            align_anchors: false,
            align_part: firecraft_engine::align_panel::PointPart::Anchor,
            align_spacing: None,
            align_spacing_px: 0,
            theme: theme::ThemeKind::Modern,
            theme_follow_system: true,
            accent: None,
            language: i18n::AUTO.to_owned(),
        }
    }
}

/// FIRECRAFT_PROFILE=1: print the parts of an update that took long (5 ms or more);
/// FIRECRAFT_PROFILE=all: every part, every update.
struct Prof {
    on: bool,
    /// Print laps from this many milliseconds.
    from: f64,
    t: instant::Instant,
}

impl Prof {
    fn start() -> Self {
        let var = std::env::var_os("FIRECRAFT_PROFILE");
        Prof {
            on: var.is_some(),
            from: if var.is_some_and(|v| v == "all") { 0.0 } else { 5.0 },
            t: instant::Instant::now(),
        }
    }

    fn lap(&mut self, what: &str) {
        if self.on {
            let ms = self.t.elapsed().as_secs_f64() * 1000.0;
            if ms >= self.from {
                eprintln!("update: {what} {ms:.1} ms");
            }
            self.t = instant::Instant::now();
        }
    }
}

/// Modern: the line egui shows while the dock's edge is hovered or dragged, drawn again over
/// the document area. egui paints it just outside the dock, where the document area (drawn
/// later, edge to edge in Modern) covered all but its ends.
fn dock_resize_line(ui: &egui::Ui, dock: egui::Rect) {
    if !theme::pal().modern {
        return;
    }
    // egui's id for a panel's resize handle: the panel's id, salted with "__resize".
    let id = ui.scope_id().with("dock").with("__resize");
    let Some(r) = ui.ctx().read_response(id) else {
        return;
    };
    let w = &ui.style().visuals.widgets;
    let stroke = if r.dragged() {
        w.active.fg_stroke
    } else if r.hovered() {
        w.hovered.fg_stroke
    } else {
        return;
    };
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Middle, id));
    painter.vline(dock.left() - 0.5 * stroke.width, dock.y_range(), stroke);
}

/// What a large marquee's traced outline is for: the document revision, the mask's position and
/// size, and a dialog's preview of it.
type AntsKey = (u64, i64, i64, u32, u32, u32);

/// Per-document view state kept by the UI.
#[derive(Clone, Default)]
struct View {
    pan: Vec2,
    /// The scale (points per document pixel) `pan` was set at: when the zoom is changed elsewhere
    /// (menus, the zoom list), the canvas rescales `pan` to keep the middle of the view in place.
    pan_scale: Option<f32>,
    texture: Option<(u64, tiles::TiledTexture)>,
    /// A large marquee's outline for its marching ants, and the document revision and mask
    /// position it was traced for.
    ants: Option<(AntsKey, std::rc::Rc<firecraft_raster::trace::Outline>)>,
    /// The Content-Aware Brush stroke in progress.
    brushing: std::rc::Rc<std::cell::RefCell<content_brush::Brushing>>,
    /// Each object's rendered pixels, so moving or editing one object doesn't re-render the
    /// others.
    cache: std::rc::Rc<std::cell::RefCell<firecraft_doc::RenderCache>>,
    /// Pointer drag in progress: start in canvas coordinates.
    drag_start: Option<Pos2>,
    /// A live move in progress (Pointer drag with live dragging on): the whole-pixel offset
    /// applied to the selection so far.
    live_move: Option<(f64, f64)>,
    /// The live move duplicates (Alt held, Fireworks MX), and the objects it started with.
    live_dup: bool,
    drag_originals: Vec<firecraft_engine::ElementRef>,
    /// The objects the live move takes along.
    mover: live_move::LiveMove,
    /// The drag in progress uses the secondary (right) button.
    drag_secondary: bool,
    /// The drag in progress moves the marquee (a marquee tool or the Magic Wand pressed inside
    /// the pixel selection).
    marquee_drag: bool,
    /// What Shift and Alt do in the selection tool's press in progress.
    marquee_keys: marquee_keys::MarqueeKeys,
    /// The Pointer drag in progress is a selection band (pressed on empty canvas).
    band: bool,
    /// The Lasso drag or Polygon Lasso in progress.
    lasso: Option<lasso_tool::Drawing>,
    /// The Selection Brush stroke in progress.
    selection_brush: Option<selection_brush::Brushing>,
    /// The Preview tab is chosen.
    preview: bool,
    /// And its picture shows: until then the document does, and the Original tab stays filled.
    preview_shown: bool,
    /// The Preview tab's picture: the document exported with its Optimize settings.
    optimized: Option<canvas::Optimized>,
    /// It's out of date, and slow to make: one is to be made in the background.
    wants_preview: bool,
    /// Windows mode: the document window's rectangle when shown normally (FireCraft keeps it;
    /// egui draws the window exactly there), and its state.
    win_rect: Option<egui::Rect>,
    win: canvas::WinState,
    /// Not moved, resized, maximised or arranged by the user yet: the window keeps its default
    /// fit as the workspace changes size (e.g. when the main window maximises at startup).
    auto_fit: bool,
    /// The zoom FireCraft set to fit a newly opened document (while it equals the document's
    /// zoom, the fit follows the window; the user zooming ends it).
    auto_zoom: Option<f32>,
    /// Animation playback (status bar play button).
    playing: bool,
    last_tick: f64,
}

pub struct FireCraftApp {
    pub session: Session,
    pub prefs: Prefs,
    platform: Box<dyn Platform>,
    views: HashMap<u64, View>,
    dialogs: dialogs::Dialogs,
    status: Option<(String, bool)>,
    /// The save still in progress in the host, if any.
    pending_save: Option<SaveTarget>,
    /// An export being worked on in the background or waiting for its Save button (the browser).
    exporting: Option<exporting::Exporting>,
    previewing: previewing::Previewing,
    /// The paste waiting for the host to read the system clipboard (the browser), if any.
    pending_paste: Option<menus::PasteKind>,
    /// File > Revert waiting for the host to read the file again (the browser): the document and
    /// its file.
    pending_revert: Option<(u64, String)>,
    /// The texture menu whose Other... was last used; a file arriving later goes to it.
    awaiting_texture: Option<stroke_panel::TextureSlot>,
    pi_open: bool,
    /// The language the platform was last told of.
    told_language: Option<&'static str>,
    /// The theme and highlight colour applied to egui's style (`None` before the first frame).
    styled: Option<(theme::ThemeKind, Option<egui::Color32>)>,
    nine: Option<nine::NineEdit>,
    crop: Option<crop_tool::CropEdit>,
    transform: Option<transform_tool::TransformEdit>,
    path_edit: path_tool::PathEdit,
    gradient_popup: Option<gradient_ui::Popup>,
    fill_window: Option<fill_ui::Window>,
    /// The fill box (its color box's id) whose gradient or Fill Options pop-up is open: Fill:
    /// Solid picked there opens its color picker.
    fill_box: Option<egui::Id>,
    /// The tool of the last update: choosing the Gradient tool makes the tools' fill a gradient.
    last_tool: firecraft_engine::Tool,
    text_tool: text_tool::TextTool,
    text_editor: Option<text_editor::TextEditor>,
    fonts: std::sync::Arc<Vec<String>>,
    /// The font list as shown (names in the interface language), with the language and the
    /// font names it was made from: made again when either changes.
    font_list: Option<(String, std::sync::Arc<Vec<String>>, font_picker::FontList)>,
    fonts_for: Option<(String, u64)>,
    fonts_loaded_for: Option<(u64, u64)>,
    /// The same for the fonts characters are borrowed from, with the document's revision.
    lenders_loaded_for: Option<(u64, u64, u64)>,
    /// Documents whose fonts have been checked when first shown.
    fonts_checked: std::collections::HashSet<u64>,
    stroke_window: Option<fill_ui::StrokeWindow>,
    /// The tool at the last update: switching to the Pointer ends bitmap editing.
    prev_tool: firecraft_engine::Tool,
    /// The temporary tool Ctrl, Alt or Shift gives this frame (`canvas::update_held_tool`): the canvas uses it
    /// and the Tools panel shows it, as Fireworks MX does.
    held_tool: Option<firecraft_engine::Tool>,
    /// The last tool used of each Tools panel slot with a flyout (`tools_panel::remember`).
    slot_tools: Vec<firecraft_engine::Tool>,
    /// Decided when the button went down and kept until it comes up: the temporary tool the
    /// keys gave then, or `Some(None)` for none (Ctrl pressed later, during a drag, is the tool's own
    /// modifier). `None` between presses.
    press_tool: Option<Option<firecraft_engine::Tool>>,
    /// The painting tool's size being dragged with Alt and the right button.
    size_drag: Option<tip_keys::SizeDrag>,
    /// The fill and stroke of the selected object the tools last took on.
    adopted: Option<(Option<firecraft_doc::Fill>, Option<firecraft_doc::Stroke>)>,
    /// Where a pattern file chosen with Other... goes, once the browser delivers it.
    awaiting_pattern: Option<gradient_ui::Target>,
    patterns: firecraft_io::textures::PatternLibrary,
    patterns_for: Option<(String, u64)>,
    fill_drag: Option<gradient_ui::FillDrag>,
    /// A point of an animation's motion path being dragged.
    path_drag: Option<motion_path::PathDrag>,
    /// A text block's resize handle being dragged.
    text_resize: Option<text_handles::TextResize>,
    /// The Auto Shape control point being dragged.
    shape_drag: Option<shape_handles::ShapeDrag>,
    effects_ui: effects_ui::EffectsUi,
    params_ui: params_ui::ParamsUi,
    /// Edit > Copy/Cut: the objects, and the note put on the system clipboard (pasting the
    /// note back pastes them).
    clipboard: Option<(firecraft_engine::Clipboard, String)>,
    /// The picture of that copy as the system clipboard got it. The browser keeps only the
    /// picture of a PNG it's given, so a paste of the same picture is the copied objects.
    clipboard_picture: Option<firecraft_raster::RgbaImage>,
    /// The app handles Ctrl+X/C/V itself (native: egui's clipboard shortcuts are off, so
    /// copied objects can go to the system clipboard in Fireworks' format).
    clipboard_keys: bool,
    /// The document area (windows mode), for Window > Cascade/Tile.
    workspace: egui::Rect,
    /// Quitting is settled: nothing is left to ask about.
    quit_confirmed: bool,
    /// A document (or, quitting, one after another) being asked about before it closes.
    closing: Option<closing::Closing>,
    /// Textures offered for strokes, and the Fireworks folder setting they were read for.
    textures: firecraft_io::textures::TextureLibrary,
    textures_for: Option<(String, u64)>,
    /// The UI scale given at launch (`--ui-scale`), overriding the preference for this session
    /// until a new UI Scale is chosen in Preferences.
    ui_scale_override: Option<u32>,
    /// Textures and the pattern of the stored tool settings, still to be looked up.
    pending_tool_assets: tool_settings::Pending,
    /// File > Open Recent.
    recent: recent::RecentFiles,
    /// The Optimize panel's color table.
    optimize_table: optimize::TableState,
}

impl FireCraftApp {
    pub fn new(platform: Box<dyn Platform>) -> Self {
        // What FireCraft names (Layer 1, Frame 2, Symbol) in the interface language.
        firecraft_doc::names::set_translator(|s| crate::i18n::tr_any(s).to_owned());
        // The interface's font is offered for text too, wherever FireCraft runs.
        firecraft_text::FontDb::register_bundled(theme::UI_FONT);
        Self {
            session: Session::default(),
            prefs: Prefs::default(),
            platform,
            views: HashMap::new(),
            dialogs: dialogs::Dialogs::default(),
            status: None,
            pending_save: None,
            exporting: None,
            previewing: previewing::Previewing::default(),
            pending_paste: None,
            pending_revert: None,
            awaiting_texture: None,
            pi_open: true,
            styled: None,
            told_language: None,
            nine: None,
            crop: None,
            transform: None,
            path_edit: path_tool::PathEdit::default(),
            gradient_popup: None,
            fill_window: None,
            fill_box: None,
            last_tool: firecraft_engine::Tool::Pointer,
            text_tool: Default::default(),
            text_editor: None,
            fonts: Default::default(),
            font_list: None,
            fonts_for: None,
            fonts_loaded_for: None,
            lenders_loaded_for: None,
            fonts_checked: Default::default(),
            stroke_window: None,
            prev_tool: firecraft_engine::Tool::Pointer,
            held_tool: None,
            slot_tools: Vec::new(),
            press_tool: None,
            size_drag: None,
            adopted: None,
            awaiting_pattern: None,
            patterns: Default::default(),
            patterns_for: None,
            fill_drag: None,
            path_drag: None,
            text_resize: None,
            shape_drag: None,
            effects_ui: effects_ui::EffectsUi::default(),
            params_ui: params_ui::ParamsUi::default(),
            clipboard: None,
            clipboard_picture: None,
            clipboard_keys: false,
            workspace: egui::Rect::NOTHING,
            quit_confirmed: false,
            closing: None,
            textures: Default::default(),
            textures_for: None,
            ui_scale_override: None,
            pending_tool_assets: Default::default(),
            recent: Default::default(),
            optimize_table: Default::default(),
        }
    }

    /// Everything kept between sessions, as (storage key, text): the preferences, the tools'
    /// last settings and the effects' last settings (Fireworks MX keeps all three).
    pub fn stored_settings(&self) -> Vec<(&'static str, String)> {
        let tools = tool_settings::serialize_tools(&self.session.options);
        vec![
            (Prefs::STORAGE_KEY, self.prefs.serialize()),
            (tool_settings::TOOLS_KEY, tools),
            (tool_settings::EFFECTS_KEY, self.effects_ui.memory.serialize()),
            (recent::STORAGE_KEY, self.recent.serialize()),
        ]
    }

    /// Take up what [`FireCraftApp::stored_settings`] gave in an earlier session; `get` reads a
    /// storage key.
    pub fn restore_settings(&mut self, get: impl Fn(&str) -> Option<String>) {
        if let Some(text) = get(Prefs::STORAGE_KEY) {
            self.set_prefs(Prefs::parse(&text));
        }
        if let Some(text) = get(tool_settings::TOOLS_KEY) {
            self.pending_tool_assets = tool_settings::parse_tools(&text, &mut self.session.options);
        }
        if let Some(text) = get(tool_settings::EFFECTS_KEY) {
            self.effects_ui.memory = tool_settings::EffectMemory::parse(&text);
        }
        if let Some(text) = get(recent::STORAGE_KEY) {
            self.recent = recent::RecentFiles::parse(&text);
            self.platform.recent_changed(self.recent.paths());
        }
    }

    /// The stored tool settings' textures and pattern, once their libraries can be read.
    fn restore_tool_assets(&mut self) {
        let pending = std::mem::take(&mut self.pending_tool_assets);
        if let Some(name) = pending.pattern {
            let label = firecraft_io::textures::pattern_label(&name).to_owned();
            if let Some((stem, image)) = self.pattern_library().get(&label) {
                self.session.options.fill_pattern =
                    Some(firecraft_engine::new_pattern(&stem, image, (0.0, 0.0, 1.0, 1.0)));
            }
        }
        if pending.stroke_texture.is_none() && pending.fill_texture.is_none() {
            return;
        }
        let lib = self.texture_library();
        let stroke = pending.stroke_texture.and_then(|n| lib.get(&n));
        let fill = pending.fill_texture.and_then(|n| lib.get(&n));
        let o = &mut self.session.options;
        if stroke.is_some() {
            o.stroke_texture = stroke;
        }
        if fill.is_some() {
            o.fill_texture = fill;
        }
    }

    /// The tools take on the selected object's fill and stroke and keep them after it is
    /// deselected, for the Tools panel and new objects (Fireworks MX).
    fn adopt_selected_attributes(&mut self) {
        let Some(d) = self.session.active_doc() else {
            return;
        };
        let Some(owned) = d.selected_attributes() else {
            self.adopted = None;
            return;
        };
        if self.adopted.as_ref() == Some(&owned) {
            return;
        }
        self.session.options.adopt_fill(owned.0.as_ref());
        self.session.options.adopt_stroke(owned.1.as_ref());
        self.adopted = Some(owned);
    }

    /// Pick up the Fonts folder when it changes. FireCraft's own font (Ubuntu) is always there
    /// too, after the others.
    fn refresh_fonts(&mut self) {
        use firecraft_text::{Font, FontDb};
        let source = (self.prefs.fonts_dir.clone(), self.platform.folder_revision());
        if self.fonts_for.as_ref() == Some(&source) {
            return;
        }
        self.fonts_for = Some(source);
        let dir = self.prefs.fonts_dir.trim().to_owned();
        let mut files = self.platform.folder_files(FolderKind::Fonts);
        files.extend(self.platform.folder_files(FolderKind::InstalledFonts));
        let web = cfg!(target_arch = "wasm32");
        if dir.is_empty() && files.is_empty() && !web {
            return;
        }
        let mut db = FontDb::system();
        if !dir.is_empty() {
            db.add_dir(std::path::Path::new(&dir));
        }
        for (_, bytes) in files {
            for font in Font::all_from_data(bytes) {
                db.add_font(font);
            }
        }
        // The app's own (Ubuntu), last: an installed copy wins.
        db.add_bundled();
        FontDb::set_shared(db);
        self.fonts = Default::default();
        // Text that was edited before its font arrived.
        for d in &mut self.session.docs {
            d.redraw_edited_text();
        }
    }

    /// Installed fonts (in the browser): report the permission's outcome, and fetch the fonts
    /// the active document needs once they're on offer.
    fn installed_fonts_progress(&mut self) {
        match self.platform.take_fonts_status() {
            Some(Err(message)) => self.dialogs.message = Some((tl!("Installed Fonts").into(), message)),
            Some(Ok(_)) => self.fonts = Default::default(),
            None => {}
        }
        // A folder dropped or pasted is imported with the dialog's progress and Cancel showing.
        if let FontAccess::Loading(loading) = self.platform.font_access()
            && loading.import
        {
            self.dialogs.fonts_folder = true;
        }
        if let Some(news) = self.platform.take_kept_fonts() {
            let text = match news {
                KeptFonts::CutShort { kept, total } => crate::i18n::trf(
                    "Only {kept} of the {total} font files in your Fonts folder were kept in this browser: their import didn't finish. To keep them all, choose the folder again in Edit > Preferences (Fonts folder).",
                    &[("kept", &kept.to_string()), ("total", &total.to_string())],
                ),
                KeptFonts::NotKept(error) => crate::i18n::trf(
                    "This browser didn't let FireCraft keep your fonts for later visits ({error}). They can be used until the page is closed.",
                    &[("error", &error)],
                ),
                KeptFonts::NotRead(error) => crate::i18n::trf(
                    "FireCraft couldn't read the fonts kept in this browser ({error}). Choose the Fonts folder again in Edit > Preferences (Fonts folder).",
                    &[("error", &error)],
                ),
            };
            self.dialogs.message = Some((tl!("Installed Fonts").into(), text));
        }
        let Some(d) = self.session.active_doc() else {
            return;
        };
        let key = (d.id, self.platform.folder_revision());
        if self.fonts_loaded_for != Some(key) {
            self.fonts_loaded_for = Some(key);
            let missing = firecraft_engine::text::missing_fonts(d);
            let offered = self.platform.installed_fonts();
            // A font that isn't on offer needs its stand-in (Linux has no Arial).
            if missing.iter().any(|m| !offered.contains(m))
                && let Some(font) = STAND_INS.iter().find(|s| offered.iter().any(|o| o == *s))
            {
                self.platform.load_installed_font(font);
            }
            for font in missing {
                self.platform.load_installed_font(&font);
            }
        }
        // A font to borrow the characters from that the text's own font lacks (Japanese typed
        // in Arial): the best one on offer, the next when a loaded one turns out not to have them.
        let key = (key.0, key.1, d.revision);
        if self.lenders_loaded_for == Some(key) {
            return;
        }
        self.lenders_loaded_for = Some(key);
        let offered = self.platform.installed_fonts();
        let download = self.platform.font_download(Cjk::Japanese) != FontDownload::Unavailable;
        self.dialogs.needed_fonts.clear();
        if offered.is_empty() && !download {
            return; // (the desktop: every font is there already)
        }
        let loaded = firecraft_text::FontDb::shared();
        // Characters nothing here can draw: offer fonts for them.
        if download {
            self.dialogs.needed_fonts = firecraft_engine::text::needed_cjk(d, &offered);
        }
        for lenders in firecraft_engine::text::wanted_lenders(d) {
            let next = lenders
                .into_iter()
                .find(|f| offered.iter().any(|o| o == f) && loaded.find_family(f, false, false).is_none());
            if let Some(font) = next {
                self.platform.load_installed_font(font);
            }
        }
    }

    /// Use Installed Fonts...: ask the browser, or show how to choose the fonts' folder.
    pub(crate) fn get_fonts(&mut self) {
        match self.platform.font_access() {
            FontAccess::Ready | FontAccess::Loading(_) => {}
            FontAccess::Ask => self.platform.request_fonts(),
            FontAccess::Folder => self.dialogs.fonts_folder = true,
        }
    }

    /// When a document first shows, offer a choice about any fonts it needs that aren't here.
    fn check_missing_fonts(&mut self) {
        let Some(d) = self.session.active_doc() else {
            return;
        };
        if !self.fonts_checked.insert(d.id) {
            return;
        }
        let missing = firecraft_engine::text::missing_fonts(d);
        if !missing.is_empty() {
            let names = self.font_names();
            let fallback = STAND_INS
                .iter()
                .find_map(|n| names.iter().find(|f| f.as_str() == *n))
                .cloned()
                // (the one missing fonts are drawn with)
                .or_else(|| firecraft_text::FontDb::shared().fallback().map(|f| f.family().to_owned()))
                .unwrap_or_default();
            self.dialogs.missing_fonts = Some(missing.into_iter().map(|f| (f, fallback.clone())).collect());
        }
    }

    /// The installed font families on offer (not macOS's hidden ones), read once.
    pub(crate) fn font_names(&mut self) -> std::sync::Arc<Vec<String>> {
        if self.fonts.is_empty() {
            let mut names = firecraft_text::FontDb::shared().families();
            names.extend(self.platform.installed_fonts());
            self.fonts = std::sync::Arc::new(font_picker::offered(names));
        }
        self.fonts.clone()
    }

    /// The installed fonts as the font drop-downs and the Text menu list them: by their names in
    /// the interface language (游ゴシック for Yu Gothic) where fonts have those.
    pub(crate) fn font_list(&mut self) -> font_picker::FontList {
        let fonts = self.font_names();
        let code = i18n::code(i18n::current());
        if let Some((made_for, from, list)) = &self.font_list
            && made_for == code
            && std::sync::Arc::ptr_eq(from, &fonts)
        {
            return list.clone();
        }
        // Windows primary language IDs, as the fonts' name tables carry them.
        let primary = match code {
            "de" => 0x07,
            "es" => 0x0a,
            "fr" => 0x0c,
            "it" => 0x10,
            "ja" => 0x11,
            "pt-br" => 0x16,
            "ru" => 0x19,
            "tr" => 0x1f,
            _ => 0,
        };
        let shown = if primary == 0 {
            HashMap::new()
        } else {
            firecraft_text::FontDb::shared().localized_families(primary)
        };
        let list = font_picker::FontList::new(fonts.clone(), shown);
        self.font_list = Some((code.to_owned(), fonts, list.clone()));
        list
    }

    /// The pattern list, read again when the Patterns folder setting changes.
    pub(crate) fn pattern_library(&mut self) -> &firecraft_io::textures::PatternLibrary {
        self.patterns_mut()
    }

    pub(crate) fn patterns_mut(&mut self) -> &mut firecraft_io::textures::PatternLibrary {
        let source = (self.prefs.patterns_dir.clone(), self.platform.folder_revision());
        if self.patterns_for.as_ref() != Some(&source) {
            let dir = self.prefs.patterns_dir.trim();
            let configured = (!dir.is_empty()).then(|| std::path::Path::new(dir));
            let files = self.platform.folder_files(FolderKind::Patterns);
            let mut lib = firecraft_io::textures::PatternLibrary::scan(configured, files);
            lib.keep_added(std::mem::take(&mut self.patterns));
            self.patterns = lib;
            self.patterns_for = Some(source);
        }
        &mut self.patterns
    }

    /// The texture list, read again when the Fireworks folder setting changes; new strokes get
    /// its default texture (Fireworks' "Grain" when found).
    pub(crate) fn texture_library(&mut self) -> &mut firecraft_io::textures::TextureLibrary {
        let source = (self.prefs.textures_dir.clone(), self.platform.folder_revision());
        if self.textures_for.as_ref() != Some(&source) {
            let dir = self.prefs.textures_dir.trim();
            let dirs =
                firecraft_io::textures::fireworks_dirs((!dir.is_empty()).then(|| std::path::Path::new(dir)));
            let files = self.platform.folder_files(FolderKind::Textures);
            let mut lib = firecraft_io::textures::TextureLibrary::scan(&dirs, files);
            for t in std::mem::take(&mut self.textures).loaded() {
                lib.add(t);
            }
            self.textures = lib;
            self.textures_for = Some(source);
            let default = self.textures.default_texture();
            let o = &mut self.session.options;
            let builtin = |t: &Option<firecraft_doc::Texture>| {
                t.as_ref()
                    .is_none_or(|t| firecraft_io::textures::BUILTIN.contains(&t.name.as_str()))
            };
            if builtin(&o.stroke_texture) {
                o.stroke_texture.clone_from(&default);
            }
            if builtin(&o.fill_texture) {
                o.fill_texture = default;
            }
        }
        &mut self.textures
    }

    /// Open a file given its bytes (command line, drag and drop).
    pub fn open_bytes(&mut self, name: String, bytes: &[u8]) {
        match self.session.open_bytes(bytes, name.clone()) {
            Ok(()) => {
                self.status = None;
                self.note_recent(&name);
            }
            Err(e) => {
                self.error(crate::i18n::trf(
                    "Could not open {file}: {error}",
                    &[("file", &self.platform.display_path(&name)), ("error", &e.to_string())],
                ));
                // Fireworks MX (MFC) drops a recent file that fails to open.
                self.forget_recent(&name);
            }
        }
    }

    /// A file was opened or saved: to the top of File > Open Recent (if it can be reopened).
    fn note_recent(&mut self, path: &str) {
        if self.platform.can_reopen(path) {
            self.recent.add(path);
            self.platform.recent_changed(self.recent.paths());
        }
    }

    fn forget_recent(&mut self, path: &str) {
        if self.recent.paths().iter().any(|p| p == path) {
            self.recent.remove(path);
            self.platform.recent_changed(self.recent.paths());
        }
    }

    /// File > Open Recent > a file. One already open is brought forward instead of opened twice.
    pub fn open_recent(&mut self, path: &str) {
        if let Some(i) = self
            .session
            .docs
            .iter()
            .position(|d| d.doc.path.as_deref() == Some(path) && d.symbol_link.is_none())
        {
            self.session.active = i;
            self.note_recent(path);
            return;
        }
        match self.platform.reopen(path) {
            Some(Ok(bytes)) => self.open_bytes(path.to_owned(), &bytes),
            Some(Err(e)) => {
                self.error(crate::i18n::trf("Could not open {file}: {error}", &[("file", &self.platform.display_path(path)), ("error", &e.to_string())]));
                self.forget_recent(path);
            }
            None => {}
        }
    }

    /// The active document's file, if File > Revert can read it again: the document has changes
    /// and came from (or was saved to) a file this host can reopen. Fireworks MX grays Revert for
    /// unchanged and untitled documents (measured 2026-11-27); the Symbol Editor has no file.
    pub fn revert_path(&self) -> Option<String> {
        let d = self.session.active_doc()?;
        let path = d.doc.path.as_deref()?;
        (d.dirty && d.symbol_link.is_none() && self.platform.can_reopen(path)).then(|| path.to_owned())
    }

    /// File > Revert, confirmed: read document `id`'s file again and put it in its place.
    pub fn revert(&mut self, id: u64) {
        let Some(path) = self.session.docs.iter().find(|d| d.id == id).and_then(|d| d.doc.path.clone()) else {
            return;
        };
        match self.platform.reopen(&path) {
            Some(Ok(bytes)) => self.apply_revert(id, &path, &bytes),
            Some(Err(e)) => self.error(crate::i18n::trf("Could not revert to {file}: {error}", &[("file", &self.platform.display_path(&path)), ("error", &e.to_string())])),
            None => self.pending_revert = Some((id, path)),
        }
    }

    /// End the edits in progress in document `i`, whose content is about to be another.
    pub(crate) fn end_editing(&mut self, i: usize) {
        if let Some(d) = self.session.docs.get_mut(i) {
            self.text_tool.finish(d);
        }
        self.text_editor = None;
        self.crop = None;
        self.nine = None;
        self.transform = None;
        self.path_edit.end_pen();
    }

    fn apply_revert(&mut self, id: u64, path: &str, bytes: &[u8]) {
        let doc = match firecraft_io::open(bytes, Some(path.to_owned())) {
            Ok(doc) => doc,
            Err(e) => return self.error(crate::i18n::trf("Could not revert to {file}: {error}", &[("file", &self.platform.display_path(path)), ("error", &e.to_string())])),
        };
        let Some(i) = self.session.docs.iter().position(|d| d.id == id) else { return };
        self.end_editing(i);
        self.session.revert(i, doc);
        // Its fonts are checked again, as when it was opened.
        self.fonts_checked.remove(&id);
        self.status = None;
    }

    /// File > Open Recent > Clear Recent Files.
    pub fn clear_recent(&mut self) {
        self.recent.clear();
        self.platform.recent_changed(self.recent.paths());
    }

    /// Apply how a save went, or remember it if the host is still working on it.
    fn save_status(&mut self, target: SaveTarget, status: SaveStatus) {
        match (status, target) {
            (SaveStatus::Pending, _) => self.pending_save = Some(target),
            (SaveStatus::Cancelled, _) => {}
            (SaveStatus::Failed(e), SaveTarget::Doc(_)) => self.error(crate::i18n::trf("Save failed: {error}", &[("error", &e.to_string())])),
            (SaveStatus::Failed(e), SaveTarget::Export) => self.error(crate::i18n::trf("Export failed: {error}", &[("error", &e.to_string())])),
            (SaveStatus::Failed(e), SaveTarget::Palette) => self.error(crate::i18n::trf("Could not save the palette: {error}", &[("error", &e.to_string())])),
            (SaveStatus::Saved(path), SaveTarget::Palette) => {
                self.info(crate::i18n::trf("Saved the palette as {file}", &[("file", &self.platform.display_path(&path))]));
            }
            (SaveStatus::Saved(path), SaveTarget::Doc(id)) => {
                self.note_recent(&path);
                if let Some(d) = self.session.docs.iter_mut().find(|d| d.id == id) {
                    d.doc.path = Some(path);
                    d.dirty = false;
                }
            }
            (SaveStatus::Saved(path), SaveTarget::Export) => {
                self.exporting = None;
                self.info(crate::i18n::trf("Exported {file}", &[("file", &self.platform.display_path(&path))]));
            }
        }
    }

    fn error(&mut self, msg: String) {
        log::warn!("{msg}");
        self.status = Some((msg, true));
    }

    pub(crate) fn info(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), false));
    }

    /// What must happen even while the window is hidden or minimized (eframe then calls only
    /// `App::logic`, not `App::ui`). Call from `eframe::App::logic`.
    ///
    /// Closing the window (Exit, Ctrl+Q, the title bar's close button, the taskbar's Close while
    /// minimized, or macOS's Quit in the app's menu or the Dock) with unsaved work asks first, and
    /// brings the window up to ask: checked here because a close requested while minimized never
    /// reaches `ui`, and the app used to close without asking then.
    pub fn logic(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.request_quit() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if ctx.input(|i| i.viewport().minimized == Some(true)) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
        }
        // An export of several pages goes on with the next one.
        if ctx.input(|i| i.viewport().visible() == Some(false)) {
            exporting::update(self, ctx);
        }
    }

    /// Whether the window opens with a dark theme. `system_dark`: whether the system is in dark mode, if known.
    /// Call after [`Self::restore_settings`].
    pub fn starts_dark(&self, system_dark: Option<bool>) -> bool {
        self.prefs.theme.resolve(self.prefs.theme_follow_system, system_dark).is_dark()
    }

    /// Draw one frame. Call from `eframe::App::ui`.
    /// Apply loaded preferences (also the tool options they remember).
    /// The native app turned egui's clipboard shortcuts off and passes Ctrl+X/C/V through as
    /// keys: they copy and paste objects (with Fireworks MX, through the system clipboard).
    pub fn set_clipboard_keys(&mut self, on: bool) {
        self.clipboard_keys = on;
    }

    /// Native apps: make Ctrl+X/C/V cut, copy and paste text again while a text field has
    /// focus (egui's own clipboard shortcuts are off). Call from `eframe::App::raw_input_hook`.
    pub fn text_clipboard_keys(ctx: &egui::Context, input: &mut egui::RawInput) {
        if !ctx.egui_wants_keyboard_input() {
            return;
        }
        for e in &mut input.events {
            if let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = e
                && modifiers.command
                && !modifiers.alt
            {
                let replacement = match key {
                    egui::Key::C => Some(egui::Event::Copy),
                    egui::Key::X => Some(egui::Event::Cut),
                    egui::Key::V => firecraft_sysclip::get_text().map(egui::Event::Paste),
                    _ => None,
                };
                if let Some(r) = replacement {
                    *e = r;
                }
            }
        }
    }

    /// Override the UI Scale preference for this session (the `--ui-scale` launch option, a way
    /// back from a scale too large or small to use). The preference itself stays as saved.
    pub fn set_ui_scale_override(&mut self, percent: u32) {
        self.ui_scale_override =
            Some(percent.clamp(*UI_SCALE_RANGE.start(), *UI_SCALE_RANGE.end()));
    }

    /// The UI scale in use, in percent: the launch override if any, else the preference.
    pub fn ui_scale(&self) -> u32 {
        self.ui_scale_override.unwrap_or(self.prefs.ui_scale)
    }

    /// Whether the launch option overrides the preference.
    pub fn ui_scale_overridden(&self) -> bool {
        self.ui_scale_override.is_some()
    }

    /// Set the UI Scale preference (Preferences); it applies at once, ending a launch override.
    pub fn set_ui_scale(&mut self, percent: u32) {
        self.prefs.ui_scale = percent.clamp(*UI_SCALE_RANGE.start(), *UI_SCALE_RANGE.end());
        self.ui_scale_override = None;
    }

    pub fn set_prefs(&mut self, prefs: Prefs) {
        self.session.options.aa_style = prefs.aa_style;
        self.dialogs.set_new_doc(prefs.new_doc);
        self.dialogs.new_res_cm = prefs.new_doc_cm;
        self.prefs = prefs;
    }

    /// Whether Escape belongs to the document now: no dialog, pop-up, text field or text being
    /// edited, no stroke or live edit in progress, and not the Pen tool (Escape ends its path).
    fn escape_is_free(&self, ctx: &egui::Context) -> bool {
        !self.dialogs.any_open()
            && self.closing.is_none()
            && self.text_editor.is_none()
            && self.text_tool.editing.is_none()
            && self.text_tool.other_size.is_none()
            && self.gradient_popup.is_none()
            && self.fill_window.is_none()
            && self.stroke_window.is_none()
            && self.effects_ui.editing.is_none()
            && self.effects_ui.filter.is_none()
            && !crate::fpui::color_picker::any_open(ctx)
            && !ctx.any_popup_open()
            // A text field keeps Escape; a button with keyboard focus (Tab) doesn't.
            && !ctx.text_edit_focused()
            && self.session.tool != firecraft_engine::Tool::Pen
            && self
                .session
                .active_doc()
                .is_some_and(|d| !d.is_painting() && !d.in_live_edit())
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        self.apply_ui_scale(ui.ctx());
        let mut prof = Prof::start();
        // Tool options the preferences remember.
        self.prefs.aa_style = self.session.options.aa_style;
        self.texture_library();
        if self.pending_tool_assets != tool_settings::Pending::default() {
            self.restore_tool_assets();
        }
        prof.lap("texture_library");
        self.adopt_selected_attributes();
        // The Gradient tool works with the tools' fill gradient (Fireworks MX), so the Tools
        // panel's fill box shows what it will draw.
        if self.session.tool != self.last_tool {
            if self.session.tool == firecraft_engine::Tool::Gradient {
                self.session.options.fill_for_gradient_tool();
            }
            self.last_tool = self.session.tool;
        }
        prof.lap("adopt_selected_attributes");
        canvas::update_held_tool(self, ui.ctx());
        tools_panel::remember(&mut self.slot_tools, self.session.tool);
        self.refresh_fonts();
        self.installed_fonts_progress();
        text_tool::tidy(self, ui.ctx());
        self.check_missing_fonts();
        prof.lap("fonts/text");
        let ctx = ui.ctx().clone();
        // Symbol Editors write their changes back to their symbols (instances update live).
        self.session.sync_symbols();
        prof.lap("sync_symbols");
        // An empty bitmap deselected before anything was put in it goes away (Fireworks MX).
        if let Some(d) = self.session.active_doc_mut() {
            d.drop_empty_bitmaps();
        }
        prof.lap("drop_empty_bitmaps");
        self.exit_bitmap_mode_for_tool();
        // Whether Escape is free for ending bitmap editing this update, decided before anything
        // else that takes Escape gets a look at it.
        let escape_free = self.escape_is_free(&ctx);
        self.end_edits_for_tool();
        self.take_symbol_requests(&ctx);
        self.follow_theme(&ctx);
        self.take_platform_results(&ctx);

        self.close_prompt(&ctx);

        for d in &mut self.session.docs {
            if d.history.limit != self.prefs.undo_steps {
                d.history.set_limit(self.prefs.undo_steps);
            }
        }
        prof.lap("misc");
        menus::shortcuts(self, &ctx);
        self.finish_paused_strokes(&ctx);
        prof.lap("shortcuts");
        previewing::update(self, &ctx);
        self.show_panels(ui, &mut prof);
        dialogs::show(self, &ctx);
        exporting::update(self, &ctx);
        exporting::show(self, &ctx);
        prof.lap("dialogs");
        text_menu::dialogs(self, &ctx);
        gradient_ui::popup(self, &ctx);
        fill_ui::window(self, &ctx);
        fill_ui::stroke_window(self, &ctx);
        effects_ui::editor(self, &ctx);
        effects_ui::filter_dialog(self, &ctx);
        params_ui::end_gesture(self, &ctx);
        self.escape(escape_free, &ctx);
        self.status_toast(&ctx);
        self.send_copied_text(&ctx);
    }

    /// Text copied this frame (a text field, text being edited) onto the system clipboard:
    /// the native app has egui's own clipboard turned off (FireCraft's handles objects and
    /// pictures), so egui's copy would otherwise go nowhere. The browser's goes through egui.
    /// The clipboard then holds text, not FireCraft's copied objects, so Paste doesn't bring
    /// those back.
    fn send_copied_text(&mut self, ctx: &egui::Context) {
        if !self.clipboard_keys || !firecraft_sysclip::available() {
            return;
        }
        let copied: Vec<String> = ctx.output_mut(|o| {
            let mut texts = Vec::new();
            o.commands.retain(|c| match c {
                egui::OutputCommand::CopyText(t) => {
                    texts.push(t.clone());
                    false
                }
                _ => true,
            });
            texts
        });
        if let Some(text) = copied.last()
            && firecraft_sysclip::set_text(text)
        {
            self.clipboard = None;
            self.clipboard_picture = None;
        }
    }

    /// UI Scale: egui's zoom on top of the system's display scaling (1.0 = as the system
    /// scales). Its own Ctrl+Plus/Minus zoom is off, so only the preference sets it.
    fn apply_ui_scale(&self, ctx: &egui::Context) {
        let zoom = self.ui_scale() as f32 / 100.0;
        if ctx.options(|o| o.zoom_with_keyboard) {
            ctx.options_mut(|o| o.zoom_with_keyboard = false);
        }
        if (ctx.zoom_factor() - zoom).abs() > 1e-4 {
            ctx.set_zoom_factor(zoom);
        }
    }

    /// Choosing the Pointer tool ends bitmap editing, keeping the bitmap selected; choosing a
    /// vector or web tool ends it too, leaving nothing selected (Fireworks MX: "Exit Bitmap
    /// Mode" either way, measured 2026-12-06). The selection, bitmap and view tools keep it.
    /// (The Knife can't be chosen in bitmap mode in Fireworks MX: it needs a selected path.)
    fn exit_bitmap_mode_for_tool(&mut self) {
        use firecraft_engine::Tool;
        if self.session.tool != self.prev_tool {
            self.prev_tool = self.session.tool;
            let tool = self.session.tool;
            let Some(d) = self.session.active_doc_mut() else { return };
            match tool {
                Tool::Pointer => {
                    d.exit_bitmap_mode();
                }
                Tool::Line
                | Tool::Pen
                | Tool::Rectangle
                | Tool::Ellipse
                | Tool::Shape(_)
                | Tool::Text
                | Tool::Freeform
                | Tool::Hotspot
                | Tool::Slice => {
                    d.exit_bitmap_mode_deselecting();
                }
                _ => {}
            }
        }
    }

    /// What the current tool ends: the Pen's path for most tools, the crop box for all but the
    /// Crop, Hand and Zoom tools. Objects also take the Interpolation preference here.
    fn end_edits_for_tool(&mut self) {
        // Selection and vector tools leave the Pen's path open, to resume on returning; any
        // other tool finishes it (Fireworks MX).
        if !matches!(
            self.session.tool,
            firecraft_engine::Tool::Pen
                | firecraft_engine::Tool::Pointer
                | firecraft_engine::Tool::SelectBehind
                | firecraft_engine::Tool::Subselect
                | firecraft_engine::Tool::Scale
                | firecraft_engine::Tool::Skew
                | firecraft_engine::Tool::Distort
                | firecraft_engine::Tool::Line
                | firecraft_engine::Tool::Rectangle
                | firecraft_engine::Tool::Ellipse
                | firecraft_engine::Tool::Shape(_)
                | firecraft_engine::Tool::Freeform
                | firecraft_engine::Tool::Knife
        ) {
            self.path_edit.end_pen();
        }
        // Objects are transformed, and symbol instances drawn, with the Interpolation preference.
        for d in &mut self.session.docs {
            d.set_interpolation(self.prefs.interpolation);
            d.scale_strokes_effects = self.prefs.scale_strokes_effects;
            d.scale_textures = self.prefs.scale_textures;
        }
        // Choosing another tool drops the crop box without cropping; the Hand and Zoom tools
        // keep it (Fireworks MX).
        if !matches!(
            self.session.tool,
            firecraft_engine::Tool::Crop | firecraft_engine::Tool::Hand | firecraft_engine::Tool::Zoom
        ) {
            self.crop = None;
        }
    }

    /// The Library's and the Symbol Editor's requests: open a symbol's editor, close one.
    fn take_symbol_requests(&mut self, ctx: &egui::Context) {
        if let Some((doc, id)) =
            ctx.data_mut(|m| m.remove_temp::<(usize, u32)>(egui::Id::unique("edit_symbol")))
        {
            self.session.edit_symbol(doc, id);
        }
        if let Some(editor) = ctx.data_mut(|m| m.remove_temp::<u64>(egui::Id::unique("symbol_done"))) {
            self.session.finish_symbol_edit(editor);
        }
    }

    /// The theme and accent from the preferences, applied when they change.
    fn follow_theme(&mut self, ctx: &egui::Context) {
        // The interface language, before anything is drawn.
        let language = i18n::from_setting(&self.prefs.language);
        i18n::set(language);
        let code = i18n::code(language);
        if self.told_language != Some(code) {
            self.told_language = Some(code);
            self.platform.language_changed(code);
        }
        // "Read dark mode from system" follows the system's setting as it changes (by hand or
        // on a schedule), on every platform that reports it.
        let style = (
            self.prefs.theme.resolve(self.prefs.theme_follow_system, theme::system_dark(ctx)),
            self.prefs.accent.map(|c| egui::Color32::from_rgb(c.r, c.g, c.b)),
        );
        if self.styled != Some(style) {
            theme::apply(ctx, style.0, style.1);
            self.styled = Some(style);
        }
        theme::paint_backdrop(ctx);
    }

    /// Files dropped or opened, pastes, folders picked and saves finished, from the platform.
    fn take_platform_results(&mut self, ctx: &egui::Context) {
        // Dropped files open as documents (read synchronously on desktop, by the platform on the web).
        let dropped: Vec<egui::DroppedFileHandle> = ctx.input(|i| i.raw.dropped_files.clone());
        for f in dropped {
            #[cfg(not(target_arch = "wasm32"))]
            match f.bytes() {
                Ok(bytes) => self.open_bytes(f.path().display().to_string(), &bytes),
                Err(e) => self.error(crate::i18n::trf("Could not read {file}: {error}", &[("file", &f.path().display().to_string()), ("error", &e.to_string())])),
            }
            #[cfg(target_arch = "wasm32")]
            self.platform.read_dropped(f);
        }
        for opened in self.platform.take_opened() {
            // The file File > Revert asked for comes back like any opened file.
            let revert = match (&opened, &self.pending_revert) {
                (Ok((name, _)), Some((_, path))) if name == path => self.pending_revert.take(),
                (Err(_), Some(_)) => self.pending_revert.take(),
                _ => None,
            };
            match (opened, revert) {
                (Ok((_, bytes)), Some((id, path))) => self.apply_revert(id, &path, &bytes),
                (Ok((name, bytes)), None) => self.open_bytes(name, &bytes),
                (Err(e), _) => self.error(e),
            }
        }
        // Pictures the browser read from the clipboard; none come while typing text.
        let accepts = self.session.active_doc().is_some() && !ctx.egui_wants_keyboard_input();
        self.platform.set_accepts_pictures(accepts);
        menus::host_pastes(self);
        if let Some((kind, folder)) = self.platform.take_folder() {
            match (folder, kind) {
                (Ok(dir), FolderKind::Textures) => self.prefs.textures_dir = dir,
                (Ok(dir), FolderKind::Patterns) => self.prefs.patterns_dir = dir,
                (Ok(dir), FolderKind::Fonts) => self.prefs.fonts_dir = dir,
                (Ok(_), FolderKind::InstalledFonts) => {}
                (Err(e), _) => self.error(e),
            }
        }
        if let Some(status) = self.platform.take_saved()
            && let Some(target) = self.pending_save.take()
        {
            self.save_status(target, status);
        }
    }

    /// The menu bar, Tools panel, dock, Property inspector and the documents.
    fn show_panels(&mut self, ui: &mut egui::Ui, prof: &mut Prof) {
        egui::Panel::top("menu_bar")
            .frame(theme::menu_frame())
            .show_separator_line(!theme::pal().modern)
            .show(ui, |ui| menus::menu_bar(self, ui));
        prof.lap("menu_bar");
        if self.prefs.show_tools {
            // Modern: a dark sidebar card in a 6 px gap.
            let w = if theme::pal().modern { 66.0 + 12.0 } else { 66.0 };
            egui::Panel::left("tools")
                .exact_size(w)
                .show_separator_line(!theme::pal().modern)
                .resizable(false)
                .frame(theme::panel_frame())
                .show(ui, |ui| {
                    let p = theme::pal();
                    theme::card(ui, p.tools_top, p.tools_bottom, 0, |ui| {
                        ui.set_min_height(ui.available_height());
                        tools_panel::show(self, ui);
                    });
                });
        }
        prof.lap("tools");
        let mut dock_rect = None;
        if self.prefs.show_dock {
            // A minimum width keeps a width saved from an earlier session (or a drag) from
            // squeezing the panels' text and controls.
            let dock = egui::Panel::right("dock")
                .default_size(250.0)
                .show_separator_line(!theme::pal().modern)
                .size_range(230.0..=520.0)
                .frame(theme::dock_frame())
                .show(ui, |ui| panels::dock(self, ui));
            dock_rect = Some(dock.response.rect);
        }
        prof.lap("dock");
        if self.prefs.show_properties {
            let modern = theme::pal().modern;
            let h = if self.pi_open { 128.0 } else { 22.0 } + if modern { 22.0 } else { 0.0 };
            egui::Panel::bottom("properties")
                .exact_size(h)
                .show_separator_line(!modern)
                .resizable(false)
                .frame(theme::properties_frame())
                .show(ui, |ui| {
                    let p = theme::pal();
                    theme::card(ui, p.panel, p.panel_bottom, 4, |ui| {
                        ui.set_min_size(ui.available_size());
                        inspector::show(self, ui);
                    });
                });
        }
        prof.lap("inspector");
        egui::CentralPanel::default()
            .frame(theme::workspace_frame())
            .show(ui, |ui| canvas::workspace(self, ui));
        if let Some(rect) = dock_rect {
            dock_resize_line(ui, rect);
        }
        prof.lap("canvas");
    }

    /// The Selection Brush stroke being drawn, or paused.
    pub(crate) fn marquee_stroke(&self) -> Option<&selection_brush::Brushing> {
        self.views.values().find_map(|v| v.selection_brush.as_ref())
    }

    /// Escape that nothing else wanted stops playback, drops a Polygon Lasso or Selection Brush stroke being drawn, or else
    /// ends bitmap editing (as in Fireworks MX). With the Lasso tools, ending bitmap editing also
    /// chooses the Pointer tool (Fireworks MX did so with a Polygon Lasso being drawn). A
    /// Polygon Lasso being drawn takes an Escape of its own, selection or not (the user's
    /// choice, 2026-12-05; Fireworks MX does all of it with one).
    fn escape(&mut self, escape_free: bool, ctx: &egui::Context) {
        if !escape_free || !ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            return;
        }
        let id = self.session.active_doc().map(|d| d.id);
        let view = id.and_then(|id| self.views.get_mut(&id));
        match view {
            Some(view) if view.playing => {
                view.playing = false;
                return;
            }
            Some(view) if view.lasso.is_some() || view.selection_brush.is_some() => {
                view.lasso = None;
                if let Some((b, d)) = view.selection_brush.take().zip(self.session.active_doc_mut()) {
                    b.cancel(d);
                }
                return;
            }
            _ => {}
        }
        if let Some(d) = self.session.active_doc_mut() {
            d.exit_bitmap_mode();
        }
        if matches!(self.session.tool, firecraft_engine::Tool::Lasso | firecraft_engine::Tool::PolygonLasso) {
            self.session.tool = firecraft_engine::Tool::Pointer;
        }
    }

    /// A paused stroke is finished by Enter or Escape, and by going on to something else: another
    /// tool, document, or frame. (Commands that change the document finish it themselves.) So is a
    /// stroke still being drawn when a key chooses another tool.
    fn finish_paused_strokes(&mut self, ctx: &egui::Context) {
        let (active, tool) = (self.session.active_doc().map(|d| d.id), self.session.tool);
        let done_key = || {
            !ctx.egui_wants_keyboard_input()
                && ctx.input_mut(|i| {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) || i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                })
        };
        // (The Selection Brush's is in the document already.)
        for (id, view) in &mut self.views {
            if view.selection_brush.as_ref().is_some_and(selection_brush::Brushing::paused)
                && (tool != firecraft_engine::Tool::SelectionBrush || Some(*id) != active || done_key())
            {
                view.selection_brush = None;
            }
        }
        for d in &mut self.session.docs {
            if !d.is_painting() {
                continue;
            }
            let done = d.stroke_tool() != Some(tool)
                || d.stroke_paused()
                    && (Some(d.id) != active
                        || d.stroke_off_frame()
                        || done_key());
            if done {
                d.finish_stroke();
            }
        }
    }

    /// The status message, until OK is clicked.
    fn status_toast(&mut self, ctx: &egui::Context) {
        if let Some((msg, is_err)) = self.status.clone() {
            let color = if is_err {
                theme::pal().error
            } else {
                theme::pal().text
            };
            egui::Area::new(egui::Id::unique("status_toast"))
                .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -150.0])
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.colored_label(color, msg);
                            if ui.small_button(tl!("OK")).clicked() {
                                self.status = None;
                            }
                        });
                    });
                });
        } else if self.session.active_doc().is_some_and(firecraft_engine::DocState::stroke_paused)
            || self.marquee_stroke().is_some_and(selection_brush::Brushing::paused)
        {
            // Not in the way of the next press.
            egui::Area::new(egui::Id::unique("stroke_paused"))
                .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -150.0])
                .interactable(false)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.label(tl!("Stroke paused. Click on the canvas to continue it, or press Enter to finish."));
                    });
                });
        }
    }
}

#[cfg(test)]
mod prefs_tests {
    use super::*;

    struct NoPlatform;
    impl Platform for NoPlatform {
        fn open_file(&mut self) -> Option<(String, Vec<u8>)> {
            None
        }
        fn save_file(&mut self, _: &str, _: &[u8]) -> SaveStatus {
            SaveStatus::Cancelled
        }
    }

    /// File > New in a browser that may read the clipboard: the picture's size goes into the
    /// dialog once it's read, unless the user has changed a value or closed it by then.
    #[test]
    fn new_document_takes_the_size_of_a_picture_read_later() {
        struct Browser(Vec<HostPaste>);
        impl Platform for Browser {
            fn open_file(&mut self) -> Option<(String, Vec<u8>)> {
                None
            }
            fn save_file(&mut self, _: &str, _: &[u8]) -> SaveStatus {
                SaveStatus::Cancelled
            }
            fn take_pasted(&mut self) -> Vec<HostPaste> {
                std::mem::take(&mut self.0)
            }
        }
        let image = firecraft_raster::RgbaImage::new(123, 45, firecraft_raster::Rgba::WHITE);
        let doc = firecraft_doc::Document::from_image(image, None);
        let png = firecraft_io::save_fireworks_png(&doc).expect("a PNG");
        let opened = || {
            let picture = ClipboardPicture { picture: png.clone(), html: None };
            let mut app = FireCraftApp::new(Box::new(Browser(vec![HostPaste::NewDocument(picture)])));
            // (Not the test machine's clipboard.)
            app.dialogs.new_doc = true;
            (app.dialogs.new_w, app.dialogs.new_h) = (660, 440);
            let dl = &app.dialogs;
            app.dialogs.new_doc_opened = Some((dl.new_w, dl.new_h, dl.new_res, dl.new_res_cm));
            app
        };
        let mut app = opened();
        menus::host_pastes(&mut app);
        assert_eq!((app.dialogs.new_w, app.dialogs.new_h, app.dialogs.new_res), (123, 45, 72.0));
        // Typed in already: left alone.
        let mut app = opened();
        app.dialogs.new_h = 500;
        menus::host_pastes(&mut app);
        assert_eq!((app.dialogs.new_w, app.dialogs.new_h), (660, 500));
        // Closed: nothing changes, and nothing is pasted.
        let mut app = opened();
        app.dialogs.new_doc = false;
        menus::host_pastes(&mut app);
        assert_eq!((app.dialogs.new_w, app.session.docs.len()), (660, 0));
    }

    #[test]
    fn ui_scale_pref_and_override() {
        assert_eq!(Prefs::default().ui_scale, 100);
        let p = Prefs {
            ui_scale: 150,
            ..Prefs::default()
        };
        assert_eq!(Prefs::parse(&p.serialize()).ui_scale, 150);
        // Out of range values are clamped, junk ignored.
        assert_eq!(Prefs::parse("ui_scale=900").ui_scale, 200);
        assert_eq!(Prefs::parse("ui_scale=abc").ui_scale, 100);
        assert_eq!(parse_ui_scale("125"), Some(125));
        assert_eq!(parse_ui_scale("125%"), Some(125));
        assert_eq!(parse_ui_scale("1.5"), Some(150));
        assert_eq!(parse_ui_scale("2"), Some(200));
        assert_eq!(parse_ui_scale("30"), None);
        assert_eq!(parse_ui_scale("nope"), None);
        let mut app = FireCraftApp::new(Box::new(NoPlatform));
        app.set_prefs(p);
        app.set_ui_scale_override(100);
        assert_eq!((app.ui_scale(), app.prefs.ui_scale), (100, 150));
        // Choosing a scale in Preferences ends the override and is saved.
        app.set_ui_scale(120);
        assert_eq!((app.ui_scale(), app.ui_scale_overridden(), app.prefs.ui_scale), (120, false, 120));
    }

    #[test]
    fn prefs_round_trip() {
        let p = Prefs {
            tabs: true,
            undo_steps: 250,
            color_math: firecraft_raster::ColorMath::Precise,
            live_drag: false,
            mouse_highlight: false,
            swatch_feedback: false,
            web_layer_notice: false,
            painting_layer_notice: false,
            dock_open: vec!["assets".to_owned()],
            align_tab: true,
            frames_tab: panels::FramesTab::Pages,
            theme: theme::ThemeKind::ModernDark,
            theme_follow_system: false,
            accent: Some(firecraft_raster::Rgba::new(0x50, 0x40, 0xD0, 255)),
            ..Prefs::default()
        };
        assert_eq!(Prefs::parse(&p.serialize()), p);
        assert_eq!(Prefs::parse(&Prefs::default().serialize()), Prefs::default());
        // Each two-tab dock group keeps its own tab.
        let tabs = Prefs::parse("dock_tabs=optimize,history");
        assert_eq!((tabs.align_tab, tabs.frames_tab), (false, panels::FramesTab::History));
        assert!(Prefs::default().serialize().contains("\ndock_tabs=optimize,frames\n"));
        // Without a choice: Modern, light or dark as the system is.
        let old = Prefs::parse("tabs=true");
        assert_eq!((old.theme, old.theme_follow_system), (theme::ThemeKind::Modern, true));
        let mut p = Prefs::default();
        // Picking a theme of the system's darkness keeps following it; the other darkness is
        // a choice of its own.
        p.choose_theme(theme::ThemeKind::Classic, Some(false));
        assert_eq!((p.theme, p.theme_follow_system), (theme::ThemeKind::Classic, true));
        p.choose_theme(theme::ThemeKind::Dark, Some(false));
        assert_eq!((p.theme, p.theme_follow_system), (theme::ThemeKind::Dark, false));
        // Files from before the setting existed keep live dragging on.
        assert!(Prefs::parse("tabs=true").live_drag);
        assert_eq!(Prefs::parse("junk\nundo_steps=abc\nfuture=1"), Prefs::default());
    }

    #[test]
    fn folder_prefs() {
        let p = Prefs {
            textures_dir: "/fw/Textures".into(),
            patterns_dir: "/fw/Patterns".into(),
            fonts_dir: String::new(),
            ..Prefs::default()
        };
        assert_eq!(Prefs::parse(&p.serialize()), p);
        // The older single setting carries over as the textures folder.
        assert_eq!(Prefs::parse("fireworks_dir=/fw").textures_dir, "/fw");
    }
}
