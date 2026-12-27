//! Export settings (Fireworks' Optimize panel): the format a document exports to and its options.
//!
//! Fireworks MX keeps them in the document (`EXPv`; field codes measured with the oracle, see
//! docs/behavior/export.md). WebP, JPEG XL, AVIF and ICO are FireCraft's additions.

use firecraft_fwpng::Node;
use firecraft_raster::Rgba;

/// The export file format (the Optimize panel's format menu).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ExportFormat {
    #[default]
    Gif,
    AnimatedGif,
    Jpeg,
    Png8,
    Png24,
    Png32,
    WebP,
    JpegXl,
    Avif,
    Tiff8,
    Tiff24,
    Tiff32,
    Bmp8,
    Bmp24,
    Ico,
}

impl ExportFormat {
    pub const ALL: [ExportFormat; 15] = [
        Self::Gif,
        Self::AnimatedGif,
        Self::Jpeg,
        Self::Png8,
        Self::Png24,
        Self::Png32,
        Self::WebP,
        Self::JpegXl,
        Self::Avif,
        Self::Tiff8,
        Self::Tiff24,
        Self::Tiff32,
        Self::Bmp8,
        Self::Bmp24,
        Self::Ico,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Gif => "GIF",
            Self::AnimatedGif => "Animated GIF",
            Self::Jpeg => "JPEG",
            Self::Png8 => "PNG 8",
            Self::Png24 => "PNG 24",
            Self::Png32 => "PNG 32",
            Self::WebP => "WebP",
            Self::JpegXl => "JPEG XL",
            Self::Avif => "AVIF",
            Self::Tiff8 => "TIFF 8",
            Self::Tiff24 => "TIFF 24",
            Self::Tiff32 => "TIFF 32",
            Self::Bmp8 => "BMP 8",
            Self::Bmp24 => "BMP 24",
            Self::Ico => "ICO",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Gif | Self::AnimatedGif => "gif",
            Self::Jpeg => "jpg",
            Self::Png8 | Self::Png24 | Self::Png32 => "png",
            Self::WebP => "webp",
            Self::JpegXl => "jxl",
            Self::Avif => "avif",
            Self::Tiff8 | Self::Tiff24 | Self::Tiff32 => "tif",
            Self::Bmp8 | Self::Bmp24 => "bmp",
            Self::Ico => "ico",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Gif | Self::AnimatedGif => "image/gif",
            Self::Jpeg => "image/jpeg",
            Self::Png8 | Self::Png24 | Self::Png32 => "image/png",
            Self::WebP => "image/webp",
            Self::JpegXl => "image/jxl",
            Self::Avif => "image/avif",
            Self::Tiff8 | Self::Tiff24 | Self::Tiff32 => "image/tiff",
            Self::Bmp8 | Self::Bmp24 => "image/bmp",
            Self::Ico => "image/x-icon",
        }
    }

    /// Exports through a color palette (GIF, PNG 8, TIFF 8, BMP 8).
    pub fn indexed(self) -> bool {
        self.clear_colors() || matches!(self, Self::Tiff8 | Self::Bmp8)
    }

    /// An indexed format whose palette can have transparent colors (a TIFF 8's and BMP 8's can't).
    pub fn clear_colors(self) -> bool {
        matches!(self, Self::Gif | Self::AnimatedGif | Self::Png8)
    }

    /// A PNG export (the PNG optimizer applies).
    pub fn png(self) -> bool {
        matches!(self, Self::Png8 | Self::Png24 | Self::Png32)
    }

    /// FireCraft's own formats, with Quality and Alpha Quality.
    pub fn modern(self) -> bool {
        matches!(self, Self::WebP | Self::JpegXl | Self::Avif)
    }
}

/// How an indexed export picks its colors (Fireworks MX's palette menu).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PaletteKind {
    #[default]
    Adaptive,
    /// Adaptive, with colors close to a Web 216 color snapped to it.
    WebAdaptive,
    Web216,
    Exact,
    Windows,
    Macintosh,
    Grayscale,
    BlackWhite,
    Uniform,
    /// The color table itself ([`ExportSettings::table`]): edited in the Optimize panel, or
    /// loaded from a palette file (Fireworks MX's Custom).
    Custom,
}

impl PaletteKind {
    /// The palettes made by rule (Custom is the color table itself).
    pub const ALL: [PaletteKind; 9] = [
        Self::Adaptive,
        Self::WebAdaptive,
        Self::Web216,
        Self::Exact,
        Self::Windows,
        Self::Macintosh,
        Self::Grayscale,
        Self::BlackWhite,
        Self::Uniform,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Adaptive => "Adaptive",
            Self::WebAdaptive => "WebSnap Adaptive",
            Self::Web216 => "Web 216",
            Self::Exact => "Exact",
            Self::Windows => "Windows",
            Self::Macintosh => "Macintosh",
            Self::Grayscale => "Grayscale",
            Self::BlackWhite => "Black & White",
            Self::Uniform => "Uniform",
            Self::Custom => "Custom",
        }
    }
}

/// The color table's Sort by (Fireworks MX's `sorting`): it orders the table, and with Popularity
/// an Exact palette's file too (measured: an Adaptive file keeps its order). Kept for the session,
/// not saved: Fireworks MX writes it neither in the document nor in its preferences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PaletteSort {
    #[default]
    None,
    Luminance,
    Popularity,
}

impl PaletteSort {
    pub const ALL: [PaletteSort; 3] = [Self::None, Self::Luminance, Self::Popularity];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Luminance => "Luminance",
            Self::Popularity => "Popularity",
        }
    }
}

/// One color of the Optimize panel's color table: Fireworks MX's `PALv > FCLi`, with its flags
/// `CLLb` (locked), `CLTb` (transparent) and `CLMb` + `BCLi` (edited, and the color it was).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PaletteEntry {
    /// The color exported.
    pub color: Rgba,
    /// The color this entry had before it was edited: the pixels nearest to it export as
    /// [`color`](Self::color). The document itself doesn't change.
    pub original: Option<Rgba>,
    /// Kept when the palette is rebuilt, reduced or switched to another palette.
    pub locked: bool,
    /// Exported transparent.
    pub transparent: bool,
}

impl PaletteEntry {
    pub fn new(color: Rgba) -> Self {
        Self {
            color,
            original: None,
            locked: false,
            transparent: false,
        }
    }

    /// The color pixels are matched against: the original color of an edited entry.
    pub fn source(&self) -> Rgba {
        self.original.unwrap_or(self.color)
    }
}

/// Transparency of an indexed export.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Transparency {
    #[default]
    None,
    /// The canvas color (or a chosen color) becomes the transparent index.
    Index,
    /// Transparent where the image is: one transparent index for GIF (pixels under half
    /// opacity), a palette with alpha for PNG 8.
    Alpha,
}

impl Transparency {
    pub const ALL: [Transparency; 3] = [Self::None, Self::Index, Self::Alpha];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "No Transparency",
            Self::Index => "Index Transparency",
            Self::Alpha => "Alpha Transparency",
        }
    }
}

/// A document's export settings.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportSettings {
    pub format: ExportFormat,
    pub palette: PaletteKind,
    /// Maximum colors of an indexed export (2..256).
    pub colors: u16,
    /// WebSnap Adaptive: how close (per channel) a color must be to snap to Web 216.
    pub websnap_tolerance: u8,
    /// Diffusion dither, percent (0 = none).
    pub dither: u8,
    pub transparency: Transparency,
    /// PNG 8 with Alpha Transparency and an adaptive palette (Adaptive, WebSnap, Exact), when
    /// the colors and alphas don't all fit the color count: keep alpha unrounded (smoother soft
    /// edges, colors a little coarser) instead of rounding it to 16 levels as Fireworks MX does.
    /// When everything fits, alpha is always kept exactly.
    pub smooth_alpha: bool,
    /// Color under semi-transparent pixels where the format can't keep them. `None`: the
    /// canvas color, or white when the canvas is transparent.
    pub matte: Option<Rgba>,
    pub interlaced: bool,
    /// PNG exports: lossless optimization after encoding, like OptiPNG's -o levels: 0 off,
    /// 1 (fast) to 7 (slowest, smallest).
    /// Or [`PNG_LEVEL_6_5`].
    pub png_optimize: u8,
    /// Animated GIF: times to play, 0 = forever.
    pub loops: u16,
    /// Animated GIF: each frame only covers what changed since the previous one (Fireworks MX's
    /// Export Wizard > Animation > Auto Crop).
    pub auto_crop: bool,
    /// Animated GIF: pixels a frame doesn't change are left transparent (Auto Difference).
    pub auto_difference: bool,
    /// Animated GIF: each frame gets its own color table, made for the pixels it draws
    /// ("Maximize colors per frame", a FireCraft addition): with Auto Crop / Auto Difference an
    /// animation can show far more than 256 colors in all. Applies to the adaptive palettes
    /// (Adaptive, WebSnap Adaptive, Exact), Grayscale (the best grays for each frame), Uniform (a
    /// grid over each frame's own color range) and Web 216 / Windows / Macintosh below 216 / 256
    /// colors (each frame's best-fitting entries of the palette); see
    /// [`ExportSettings::frame_palettes_apply`].
    pub frame_palettes: bool,
    /// JPEG quality 0..100.
    pub jpeg_quality: u8,
    /// JPEG smoothing 0..8 (blurs before compressing).
    pub jpeg_smoothing: u8,
    pub progressive: bool,
    /// JPEG: full-resolution color (no 4:2:0 subsampling), as Fireworks MX writes JPEGs.
    pub jpeg_full_color: bool,
    /// WebP / JPEG XL quality 0..100.
    pub quality: u8,
    /// WebP / JPEG XL quality of the alpha channel 0..100.
    pub alpha_quality: u8,
    /// WebP / JPEG XL: lossless.
    pub lossless: bool,
    /// ICO: the sizes in the file, a bit for each of [`ICO_SIZES`] and the highest for the
    /// picture's own (see [`ico_full`](Self::ico_full)).
    pub ico_sizes: u8,
    /// Fireworks MX's Remove Unused Colors (`PLOb`, on by default): palette entries no pixel
    /// uses are left out of the file, locked colors excepted.
    pub remove_unused: bool,
    /// The color table's own entries: with [`PaletteKind::Custom`] the palette itself; with the
    /// other palettes the colors with something set (locked, transparent, edited), applied to
    /// whatever palette is built where it has their color, and locked ones added to it (Fireworks
    /// MX: an edit keeps the palette Adaptive, and "If you switch to another palette after colors
    /// have been locked, locked colors are added to the new palette").
    pub table: Vec<PaletteEntry>,
    /// Sort by (not saved in the document).
    pub sort: PaletteSort,
    /// The record read from the file (`EXPv`), kept for the fields FireCraft doesn't model.
    pub raw: Option<Node>,
}

impl Default for ExportSettings {
    /// A new document: GIF, Adaptive, 256 colors, no dither, no transparency. (Fireworks MX
    /// starts with WebSnap Adaptive and 128 colors, read with the oracle from
    /// `dom.exportOptions`; FireCraft prefers the plain adaptive palette at full size.)
    fn default() -> Self {
        Self {
            format: ExportFormat::Gif,
            palette: PaletteKind::Adaptive,
            colors: 256,
            websnap_tolerance: 14,
            dither: 0,
            transparency: Transparency::None,
            smooth_alpha: false,
            matte: None,
            interlaced: false,
            png_optimize: 2,
            loops: 0,
            auto_crop: true,
            auto_difference: true,
            frame_palettes: false,
            jpeg_quality: 80,
            jpeg_smoothing: 0,
            progressive: false,
            jpeg_full_color: true,
            quality: 80,
            alpha_quality: 100,
            lossless: false,
            // 16, 32, 48 and 256: what Windows and browsers look for.
            // The full size only: programs scale it themselves, and the others make the file larger.
            ico_sizes: 0x80,
            remove_unused: true,
            table: Vec::new(),
            sort: PaletteSort::None,
            raw: None,
        }
    }
}

/// The sizes an ICO export offers, in pixels (square).
pub const ICO_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

/// The PNG optimizer's level between 6 and 7 ([`ExportSettings::png_optimize`]): the browser
/// version's strongest, until it can do 7 in the background. (FireCraft versions that don't know it
/// take it for 7.)
pub const PNG_LEVEL_6_5: u8 = 8;

/// The Optimize panel's saved settings (Fireworks MX's presets, and FireCraft's for its own
/// formats).
pub const PRESETS: [&str; 11] = [
    "GIF Web 216",
    "GIF WebSnap 256",
    "GIF WebSnap 128",
    "GIF Adaptive 256",
    "JPEG - Better Quality",
    "JPEG - Smaller File",
    "Animated GIF WebSnap 128",
    "PNG 32",
    "WebP",
    "JPEG XL",
    "AVIF",
];

impl ExportSettings {
    /// The bit of [`ico_sizes`](Self::ico_sizes) for this size (0: not a size offered).
    fn ico_bit(size: u32) -> u8 {
        ICO_SIZES.iter().position(|&n| n == size).map_or(0, |i| 1 << i)
    }

    /// Whether an ICO export holds this size.
    pub fn has_ico_size(&self, size: u32) -> bool {
        self.ico_sizes & Self::ico_bit(size) != 0
    }

    /// Whether an ICO export holds the picture at its full size, whatever that is.
    pub fn ico_full(&self) -> bool {
        self.ico_sizes & 0x80 != 0
    }

    pub fn set_ico_full(&mut self, on: bool) {
        self.ico_sizes = if on { self.ico_sizes | 0x80 } else { self.ico_sizes & 0x7F };
    }

    pub fn set_ico_size(&mut self, size: u32, on: bool) {
        let bit = Self::ico_bit(size);
        self.ico_sizes = if on { self.ico_sizes | bit } else { self.ico_sizes & !bit };
    }

    /// The most colors an indexed export may have: the Colors setting, 2 for Black & White, and
    /// the table's size for a custom palette.
    pub fn color_limit(&self) -> usize {
        match self.palette {
            PaletteKind::BlackWhite => 2,
            PaletteKind::Custom => self.table.len().clamp(1, 256),
            _ => usize::from(self.colors.clamp(2, 256)),
        }
    }

    /// Whether this table entry has anything set (with a palette other than Custom, only these
    /// are kept).
    pub fn flagged(e: &PaletteEntry) -> bool {
        e.locked || e.transparent || e.original.is_some()
    }

    /// The locked colors of the table, which every palette keeps.
    pub fn locked(&self) -> impl Iterator<Item = &PaletteEntry> {
        self.table.iter().filter(|e| e.locked)
    }

    /// Whether frames get their own color tables: [`frame_palettes`](Self::frame_palettes) on,
    /// an animated GIF, and a palette that is made for the pixels (fixed palettes such as Web 216
    /// would be the same in every frame).
    pub fn frame_palettes_apply(&self) -> bool {
        self.frame_palettes
            && self.format == ExportFormat::AnimatedGif
            && matches!(
                self.palette,
                PaletteKind::Adaptive
                    | PaletteKind::WebAdaptive
                    | PaletteKind::Exact
                    | PaletteKind::Grayscale
                    | PaletteKind::Uniform
                    | PaletteKind::Web216
                    | PaletteKind::Windows
                    | PaletteKind::Macintosh
            )
    }

    /// A preset by name (see [`PRESETS`]), from the default settings.
    pub fn preset(name: &str) -> Option<Self> {
        let d = Self::default();
        let gif = |palette, colors| Self {
            format: ExportFormat::Gif,
            palette,
            colors,
            ..Self::default()
        };
        Some(match name {
            "GIF Web 216" => gif(PaletteKind::Web216, 256),
            "GIF WebSnap 256" => gif(PaletteKind::WebAdaptive, 256),
            "GIF WebSnap 128" => gif(PaletteKind::WebAdaptive, 128),
            "GIF Adaptive 256" => gif(PaletteKind::Adaptive, 256),
            "JPEG - Better Quality" => Self {
                format: ExportFormat::Jpeg,
                jpeg_quality: 80,
                ..d
            },
            "JPEG - Smaller File" => Self {
                format: ExportFormat::Jpeg,
                jpeg_quality: 60,
                jpeg_smoothing: 2,
                ..d
            },
            "Animated GIF WebSnap 128" => Self {
                format: ExportFormat::AnimatedGif,
                palette: PaletteKind::WebAdaptive,
                colors: 128,
                ..d
            },
            "PNG 32" => Self {
                format: ExportFormat::Png32,
                ..d
            },
            "WebP" => Self {
                format: ExportFormat::WebP,
                quality: 80,
                alpha_quality: 100,
                ..d
            },
            "JPEG XL" => Self {
                format: ExportFormat::JpegXl,
                quality: 85,
                alpha_quality: 100,
                ..d
            },
            "AVIF" => Self {
                format: ExportFormat::Avif,
                quality: 80,
                alpha_quality: 100,
                ..d
            },
            _ => return None,
        })
    }

    /// The preset these settings equal, if any (ignoring options the format doesn't use).
    pub fn preset_name(&self) -> Option<&'static str> {
        PRESETS
            .iter()
            .copied()
            .find(|n| Self::preset(n).is_some_and(|p| p.same_effect(self)))
    }

    /// Whether `other` exports the same way (only the options its format uses count).
    pub fn same_effect(&self, other: &Self) -> bool {
        if self.format != other.format {
            return false;
        }
        match self.format {
            ExportFormat::Gif | ExportFormat::AnimatedGif | ExportFormat::Png8 => {
                self.palette == other.palette
                    && self.colors == other.colors
                    && self.table == other.table
                    && self.remove_unused == other.remove_unused
                    && self.dither == other.dither
                    && self.transparency == other.transparency
                    && self.interlaced == other.interlaced
                    && (self.format != ExportFormat::Png8
                        || (self.png_optimize == other.png_optimize && self.smooth_alpha == other.smooth_alpha))
                    && (self.format != ExportFormat::AnimatedGif
                        || (self.loops == other.loops
                            && self.auto_crop == other.auto_crop
                            && self.auto_difference == other.auto_difference))
            }
            ExportFormat::Tiff8 | ExportFormat::Bmp8 => {
                self.palette == other.palette
                    && self.colors == other.colors
                    && self.table == other.table
                    && self.remove_unused == other.remove_unused
                    && self.dither == other.dither
            }
            ExportFormat::Tiff24 | ExportFormat::Tiff32 | ExportFormat::Bmp24 => true,
            ExportFormat::Ico => self.ico_sizes == other.ico_sizes,
            ExportFormat::Jpeg => {
                self.jpeg_quality == other.jpeg_quality
                    && self.jpeg_smoothing == other.jpeg_smoothing
                    && self.progressive == other.progressive
            }
            ExportFormat::Png24 | ExportFormat::Png32 => self.png_optimize == other.png_optimize,
            ExportFormat::WebP | ExportFormat::JpegXl => {
                self.quality == other.quality
                    && self.alpha_quality == other.alpha_quality
                    && self.lossless == other.lossless
            }
            ExportFormat::Avif => self.quality == other.quality && self.alpha_quality == other.alpha_quality,
        }
    }
}
