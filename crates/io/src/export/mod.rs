//! File > Export: the document flattened and encoded with its export settings (the Optimize
//! panel): GIF, animated GIF, JPEG, PNG 8/24/32, WebP, JPEG XL, TIFF 8/24/32, BMP 8/24 and ICO.

pub(crate) mod bmp;
pub(crate) mod expv;
mod ico;
pub mod palette_file;
mod progress;
mod tiff;

use std::borrow::Cow;

use firecraft_doc::export::PNG_LEVEL_6_5;
use firecraft_doc::{Document, ExportFormat, ExportSettings, PaletteKind, Transparency};
use firecraft_raster::quantize::{self, Entry};
use firecraft_raster::{Rgba, RgbaImage};

use crate::{Error, Result};

pub use progress::{AvifProgress, ExportStep, PNG_LOG_TARGET, PngProgress};

/// An encoded export.
#[derive(Clone, Debug)]
pub struct Exported {
    pub bytes: Vec<u8>,
    /// How the file looks (the current frame), decoded back.
    pub preview: RgbaImage,
    /// Colors in the palette of an indexed export.
    pub palette: Vec<Entry>,
    /// The palette's transparent entry (GIF; a PNG 8's entries may have alpha of their own).
    pub transparent: Option<usize>,
    /// How many pixels use each palette entry (in every frame of an animation).
    pub usage: Vec<u32>,
    /// An animated GIF's every frame, so a preview of another frame needs no new export.
    pub animation: Option<std::sync::Arc<AnimatedPreview>>,
}

/// Every frame of an animated GIF export as the animation shows it.
pub struct AnimatedPreview {
    frames: PreviewFrames,
    size: (u32, u32),
    /// The document frame each exported frame comes from.
    exported: Vec<usize>,
    /// With a color table per frame ("Maximize colors per frame"): each frame's table.
    tables: Vec<FrameTable>,
}

/// One frame's color table: its palette, transparent entry and pixels per entry.
#[derive(Clone, Debug, Default)]
pub struct FrameTable {
    pub palette: Vec<Entry>,
    pub transparent: Option<usize>,
    pub usage: Vec<u32>,
}

enum PreviewFrames {
    /// One palette for all frames: each frame's indices.
    Indexed { indices: Vec<Vec<u8>>, palette: Vec<Entry> },
    /// A color table per frame: the pictures.
    Pictures(Vec<RgbaImage>),
}

impl std::fmt::Debug for AnimatedPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let n = match &self.frames {
            PreviewFrames::Indexed { indices, .. } => indices.len(),
            PreviewFrames::Pictures(p) => p.len(),
        };
        write!(f, "AnimatedPreview({n} frames, {:?})", self.size)
    }
}

impl AnimatedPreview {
    /// The exported frame that shows document frame `frame`.
    fn shown(&self, frame: usize) -> usize {
        self.exported.iter().filter(|&&i| i <= frame).count().saturating_sub(1)
    }

    /// The color table of the exported frame that shows document frame `frame`, when each frame
    /// has its own (`None`: one table for the whole animation).
    pub fn table(&self, frame: usize) -> Option<&FrameTable> {
        let show = self.shown(frame);
        self.tables.get(show).or(self.tables.first())
    }

    /// How the export shows document frame `frame` (a frame not set to export: the exported
    /// frame before it).
    pub fn frame(&self, frame: usize) -> RgbaImage {
        let show = self.shown(frame);
        match &self.frames {
            PreviewFrames::Indexed { indices, palette } => {
                let idx = indices.get(show).or(indices.first()).map_or(&[][..], |f| f);
                render_indexed(idx, palette, self.size.0, self.size.1)
            }
            PreviewFrames::Pictures(p) => p
                .get(show)
                .or(p.first())
                .cloned()
                .unwrap_or_else(|| RgbaImage::new(self.size.0, self.size.1, Rgba::TRANSPARENT)),
        }
    }
}

/// How pixels a format can't keep transparent are made opaque.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matte {
    /// The Matte color: semi-transparent edges are blended onto it. `None` (Fireworks MX's
    /// default): they keep their own color, drawn opaque (measured: 769_edit2.png exported by
    /// Fireworks MX as GIF, PNG 8, PNG 24 and JPEG, every edge pixel in its own color).
    pub blend: Option<Rgba>,
    /// What fully transparent pixels become: the canvas color, or white on a transparent canvas.
    pub background: Rgba,
}

impl Matte {
    /// A pixel made opaque.
    fn opaque(self, p: Rgba) -> Rgba {
        match (p.a, self.blend) {
            (255, _) => p,
            (_, Some(m)) => Rgba { a: 255, ..m }.over(p, 255),
            (0, None) => Rgba { a: 255, ..self.background },
            (_, None) => Rgba { a: 255, ..p },
        }
    }

    /// The color Index Transparency keys out.
    fn key(self) -> Rgba {
        Rgba {
            a: 255,
            ..self.blend.unwrap_or(self.background)
        }
    }
}

/// The document's [`Matte`] for these settings.
pub fn matte(doc: &Document, s: &ExportSettings) -> Matte {
    Matte {
        blend: s.matte,
        background: doc
            .canvas
            .filter(|c| c.a == 255)
            .unwrap_or(Rgba::new(255, 255, 255, 255)),
    }
}

/// The file File > Export writes: [`export`]'s bytes, then for PNG formats the lossless PNG
/// optimizer at the settings' level. (The Preview shows [`export`] alone, which is fast.)
pub fn export_file(doc: &Document, s: &ExportSettings) -> Result<Vec<u8>> {
    ExportFile::new(String::new(), doc, s)?.content.finish()
}

/// A file to export.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportFile {
    pub name: String,
    pub content: Content,
}

/// What's in an [`ExportFile`], or is still to be made of it: what takes so long that the browser version
/// does it in the background.
#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    /// The file.
    Done(Vec<u8>),
    /// A PNG file for the optimizer, at this level.
    Png { bytes: Vec<u8>, level: u8 },
    /// A picture to encode as AVIF.
    Avif { picture: RgbaImage, quality: u8, alpha_quality: u8 },
}

impl ExportFile {
    pub fn new(name: String, doc: &Document, s: &ExportSettings) -> Result<Self> {
        let content = if s.format == ExportFormat::Avif {
            Content::Avif { picture: drawn(doc)?, quality: s.quality, alpha_quality: s.alpha_quality }
        } else {
            let bytes = export(doc, s)?.bytes;
            match png_level(s.png_optimize) {
                level if level > 0 && s.format.png() => Content::Png { bytes, level },
                _ => Content::Done(bytes),
            }
        };
        Ok(Self { name, content })
    }

    /// The file, if it's done.
    pub fn bytes(&self) -> Option<&[u8]> {
        match &self.content {
            Content::Done(bytes) => Some(bytes),
            _ => None,
        }
    }
}

impl Content {
    /// The file, made now.
    pub fn finish(self) -> Result<Vec<u8>> {
        match self {
            Self::Done(bytes) => Ok(bytes),
            Self::Png { bytes, level } => Ok(optimize_png(bytes, level)),
            Self::Avif { picture, quality, alpha_quality } => encode_avif(&picture, quality, alpha_quality),
        }
    }

    /// The file without the PNG optimizer.
    pub fn finish_plain(self) -> Result<Vec<u8>> {
        match self {
            Self::Png { bytes, .. } => Ok(bytes),
            other => other.finish(),
        }
    }
}

/// An AVIF file, with the qualities from 0 to 100.
pub fn encode_avif(picture: &RgbaImage, quality: u8, alpha_quality: u8) -> Result<Vec<u8>> {
    crate::avif::write(picture, quality, alpha_quality)
}

/// The PNG optimizer levels to choose from. The browser version has [`PNG_LEVEL_6_5`] instead of 7:
/// it has one thread, and 7 would take minutes.
pub const PNG_LEVELS: [u8; 8] =
    if cfg!(target_arch = "wasm32") { [0, 1, 2, 3, 4, 5, 6, PNG_LEVEL_6_5] } else { [0, 1, 2, 3, 4, 5, 6, 7] };

/// The level this build uses for a document's: the browser version takes 7 as [`PNG_LEVEL_6_5`]
/// (the document keeps its 7).
pub fn png_level(level: u8) -> u8 {
    let level = level.min(PNG_LEVEL_6_5);
    if level == 7 && !PNG_LEVELS.contains(&7) { PNG_LEVEL_6_5 } else { level }
}

/// Losslessly recompress a PNG (oxipng, an OptiPNG-style optimizer): level 1-6 are its presets
/// 0-5 (filters, bit depth, color type and palette reductions, deflate effort), 7 its strongest
/// preset with Zopfli deflate (much slower), and [`PNG_LEVEL_6_5`] the same with Zopfli only for
/// one filter. 0 or an error keeps the file as it is.
pub fn optimize_png(bytes: Vec<u8>, level: u8) -> Vec<u8> {
    let level = png_level(level);
    if level == 0 {
        return bytes;
    }
    #[cfg(target_arch = "wasm32")]
    firecraft_wasm_libc::link();
    let mut opts = oxipng::Options::from_preset(level.min(7) - 1);
    if level >= 7 {
        opts.deflater = oxipng::Deflater::Zopfli(oxipng::ZopfliOptions::default());
        // 7 is for the smallest file, whatever time it takes: Zopfli for every filter. 6.5 runs it
        // only for the one a quick compression finds best: up to 8 times faster, but 5 of 41
        // pictures were larger, up to 0.32% (2026-12-26).
        opts.fast_evaluation = level == PNG_LEVEL_6_5;
    }
    match oxipng::optimize_from_memory(&bytes, &opts) {
        Ok(smaller) if smaller.len() < bytes.len() => smaller,
        _ => bytes,
    }
}

fn current_frame(doc: &Document) -> usize {
    doc.current_frame.min(doc.frames.len().saturating_sub(1))
}

/// The document's current frame as a picture.
fn drawn(doc: &Document) -> Result<RgbaImage> {
    let img = doc.render(current_frame(doc));
    if img.width() == 0 || img.height() == 0 {
        return Err(Error::Unsupported("the document is empty".into()));
    }
    Ok(img)
}

/// Export the document's current frame (every exported frame for an animated GIF).
pub fn export(doc: &Document, s: &ExportSettings) -> Result<Exported> {
    let frame = current_frame(doc);
    let img = drawn(doc)?;
    let m = matte(doc, s);
    let res = (doc.resolution, doc.resolution_cm);
    match s.format {
        ExportFormat::Gif => gif(&[(img, 0)], s, m, 0),
        ExportFormat::AnimatedGif => {
            let exported: Vec<(usize, u32)> = doc
                .frames
                .iter()
                .enumerate()
                .filter(|(_, f)| f.export)
                .map(|(i, f)| (i, f.delay))
                .collect();
            let pictures = render_frames(doc, exported.iter().map(|&(i, _)| i), frame, &img);
            let frames: Vec<(RgbaImage, u32)> =
                pictures.into_iter().zip(&exported).map(|(p, &(_, delay))| (p, delay)).collect();
            if frames.is_empty() {
                return Err(Error::Unsupported("no frame is set to export".into()));
            }
            // The preview shows the current frame as the animation shows it (or, when it isn't
            // exported, the exported frame before it).
            let show = exported.iter().filter(|&&(i, _)| i <= frame).count().saturating_sub(1);
            let mut e = gif(&frames, s, m, show)?;
            if let Some(a) = e.animation.as_mut().and_then(std::sync::Arc::get_mut) {
                a.exported = exported.iter().map(|&(i, _)| i).collect();
            }
            Ok(e)
        }
        ExportFormat::Png8 => png8(&img, s, m, res),
        ExportFormat::Png24 => {
            let flat = flatten(&img, m);
            let bytes = png_rgb(&flat, res, false)?;
            Ok(Exported {
                animation: None,
                bytes,
                preview: flat,
                palette: Vec::new(),
                transparent: None,
                usage: Vec::new(),
            })
        }
        ExportFormat::Png32 => Ok(Exported {
            animation: None,
            bytes: png_rgb(&img, res, true)?,
            preview: img,
            palette: Vec::new(),
            transparent: None,
            usage: Vec::new(),
        }),
        ExportFormat::Jpeg => jpeg(&img, s, m, res),
        ExportFormat::WebP => webp(&img, s),
        ExportFormat::Avif => avif(&img, s),
        ExportFormat::JpegXl => jxl(&img, s),
        ExportFormat::Tiff8 => tiff::tiff8(&img, s, m, res),
        ExportFormat::Tiff24 => tiff::tiff24(&img, m, res),
        ExportFormat::Tiff32 => tiff::tiff32(img, res),
        ExportFormat::Bmp8 => bmp::bmp8(&img, s, m, res),
        ExportFormat::Bmp24 => bmp::bmp24(&img, m, res),
        ExportFormat::Ico => ico::ico(&img, s),
    }
}

/// An export without a palette.
fn still(bytes: Vec<u8>, preview: RgbaImage) -> Exported {
    Exported {
        bytes,
        preview,
        palette: Vec::new(),
        transparent: None,
        usage: Vec::new(),
        animation: None,
    }
}

/// An export of `img` through the palette of `ix`.
fn indexed_still(bytes: Vec<u8>, ix: Indexed, img: &RgbaImage) -> Exported {
    let data = ix.frames.first().map_or(&[][..], |f| f);
    Exported {
        preview: render_indexed(data, &ix.palette, img.width(), img.height()),
        usage: usage(&ix.frames, ix.palette.len()),
        palette: ix.palette,
        ..still(bytes, RgbaImage::new(0, 0, Rgba::TRANSPARENT))
    }
}

/// The image through its palette for a format without transparency, whatever the settings (kept
/// from another format) say of it: everything is flattened onto the matte.
fn opaque_index(img: &RgbaImage, s: &ExportSettings, matte: Matte) -> Indexed {
    let mut s = s.clone();
    s.transparency = Transparency::None;
    for e in &mut s.table {
        e.transparent = false;
    }
    index(&[img], &s, matte, false, false, None)
}

/// The document's frames `which` as pictures (`current`, already drawn, is reused), drawn on
/// several threads where the platform has them: an animation of effects-heavy frames
/// (tubes.png, 103 frames: 3.5 s on one thread) is mostly drawing.
fn render_frames(doc: &Document, which: impl Iterator<Item = usize>, current: usize, img: &RgbaImage) -> Vec<RgbaImage> {
    let which: Vec<usize> = which.collect();
    let draw = |i: usize| if i == current { img.clone() } else { doc.render(i) };
    #[cfg(not(target_arch = "wasm32"))]
    {
        let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get).min(8);
        if threads > 1 && which.len() > 1 {
            // Interleaved, so each thread gets early and late frames alike.
            let mut out: Vec<Option<RgbaImage>> = vec![None; which.len()];
            std::thread::scope(|scope| {
                let jobs: Vec<_> = (0..threads)
                    .map(|t| {
                        let which = &which;
                        let draw = &draw;
                        scope.spawn(move || {
                            which
                                .iter()
                                .enumerate()
                                .skip(t)
                                .step_by(threads)
                                .map(|(k, &i)| (k, draw(i)))
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                for job in jobs {
                    if let Ok(done) = job.join() {
                        for (k, picture) in done {
                            if let Some(slot) = out.get_mut(k) {
                                *slot = Some(picture);
                            }
                        }
                    }
                }
            });
            return out
                .into_iter()
                .zip(&which)
                .map(|(p, &i)| p.unwrap_or_else(|| draw(i)))
                .collect();
        }
    }
    which.into_iter().map(draw).collect()
}

/// The image made fully opaque with `matte`.
fn flatten(img: &RgbaImage, matte: Matte) -> RgbaImage {
    let px: Vec<Rgba> = img.pixels().iter().map(|&p| matte.opaque(p)).collect();
    RgbaImage::from_pixels(img.width(), img.height(), px).unwrap_or_else(|| img.clone())
}

/// Below this alpha a pixel is transparent in a GIF, or a PNG 8 with a fixed palette, under
/// Alpha Transparency (Fireworks MX: alpha 12 vanishes, 19 is drawn opaque).
const ALPHA_CUT: u8 = 16;

/// How an indexed export treats transparency.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Clear {
    /// Everything flattened onto the matte.
    None,
    /// Everything flattened onto the matte, whose palette entry becomes transparent (Fireworks
    /// MX's Index Transparency: white pixels of a white matte vanish too).
    Key,
    /// Pixels under [`ALPHA_CUT`] transparent, the rest flattened onto the matte.
    Cut,
    /// A palette with alpha (PNG 8, adaptive palettes); `exact`: alpha as it is, otherwise in
    /// Fireworks MX's 16 levels.
    Palette { exact: bool },
    /// PNG 8 with a fixed palette: its colors, each with the alphas the image needs, when they
    /// fit (see `fixed_with_alpha`); otherwise [`Clear::Cut`].
    FixedAlpha,
}

fn clear_mode(s: &ExportSettings, png8: bool) -> Clear {
    let alpha_palette = matches!(
        s.palette,
        PaletteKind::Adaptive | PaletteKind::WebAdaptive | PaletteKind::Exact
    );
    // A custom palette with transparent entries: they are the transparent colors (see
    // `apply_table`), not the matte's.
    let own_clear = s.table.iter().any(|e| e.transparent);
    match s.transparency {
        Transparency::None => Clear::None,
        Transparency::Index if own_clear => Clear::None,
        Transparency::Index => Clear::Key,
        // Alpha as it is while every color+alpha fits; otherwise rounded (see `index`).
        Transparency::Alpha if png8 && alpha_palette => Clear::Palette { exact: true },
        Transparency::Alpha if png8 => Clear::FixedAlpha,
        Transparency::Alpha => Clear::Cut,
    }
}

/// Pixels ready for a palette.
fn prepare(img: &RgbaImage, matte: Matte, mode: Clear) -> Vec<Entry> {
    img.pixels()
        .iter()
        .map(|&p| match mode {
            Clear::Palette { exact } => {
                // Fireworks MX rounds alpha to multiples of 17 (6 vanishes, 12 and 19 give 17).
                let a = if exact {
                    p.a
                } else {
                    ((u16::from(p.a) + 8) / 17 * 17).min(255) as u8
                };
                if a == 0 { [0, 0, 0, 0] } else { [p.r, p.g, p.b, a] }
            }
            Clear::Cut if p.a < ALPHA_CUT => [0, 0, 0, 0],
            _ => {
                let c = matte.opaque(p);
                [c.r, c.g, c.b, 255]
            }
        })
        .collect()
}

fn entry(c: Rgba) -> Entry {
    [c.r, c.g, c.b, c.a]
}

/// The palette of an indexed export for these (prepared) pixels, at most `n` colors: a custom
/// palette's colors (as they were before any edit: pixels are matched against those), or the
/// palette's own colors after the table's locked ones.
///
/// Ordered as Fireworks MX writes them (measured on its exports, probes/palette_order_mx; Rec. 601
/// luma): Adaptive with every color fitting darkest first (an animated GIF's lightest first: Fireworks
/// MX reverses its Adaptive order there), Exact lightest first; a PNG 8's alpha
/// palette from Adaptive (reduced too) by opacity, clear first, each level lightest first, and from
/// Exact the opaque colors lightest first with the clear ones after. A reduced Adaptive palette
/// without alpha keeps the median cut's order (Fireworks MX's own has an order of its own), fixed
/// palettes their own, a custom palette the table's.
fn palette_for(pixels: &[Entry], s: &ExportSettings, n: usize, alpha: bool) -> Vec<Entry> {
    let mut palette = unsorted_palette(pixels, s, n, alpha);
    let adaptive = matches!(s.palette, PaletteKind::Adaptive | PaletteKind::WebAdaptive);
    if !adaptive && s.palette != PaletteKind::Exact {
        return palette;
    }
    let fits = || {
        let used: Vec<Entry> = pixels.iter().copied().filter(|p| alpha || p[3] != 0).collect();
        quantize::histogram(&used).len() <= n
    };
    let light = |c: &Entry| 299 * u32::from(c[0]) + 587 * u32::from(c[1]) + 114 * u32::from(c[2]);
    let exact = s.palette == PaletteKind::Exact && fits();
    // Sort by Popularity reorders an Exact palette's file, most used first (Fireworks MX; an
    // Adaptive file keeps its order, and Luminance is Exact's order already).
    if exact && s.sort == firecraft_doc::PaletteSort::Popularity {
        let used: Vec<Entry> = pixels.iter().copied().filter(|p| alpha || p[3] != 0).collect();
        let hist = quantize::histogram(&used);
        let count = |c: &Entry| hist.get(&u32::from_be_bytes(*c)).copied().unwrap_or(0);
        palette.sort_by_key(|c| (std::cmp::Reverse(count(c)), std::cmp::Reverse(light(c))));
        return palette;
    }
    match (alpha, exact) {
        (true, false) => palette.sort_by_key(|c| (c[3], std::cmp::Reverse(light(c)))),
        (true, true) => palette.sort_by_key(|c| (std::cmp::Reverse(c[3]), std::cmp::Reverse(light(c)))),
        (false, true) => palette.sort_by_key(|c| std::cmp::Reverse(light(c))),
        (false, false) if adaptive && fits() => {
            if s.format == ExportFormat::AnimatedGif {
                palette.sort_by_key(|c| std::cmp::Reverse(light(c)));
            } else {
                palette.sort_by_key(light);
            }
        }
        (false, false) => {}
    }
    palette
}

fn unsorted_palette(pixels: &[Entry], s: &ExportSettings, n: usize, alpha: bool) -> Vec<Entry> {
    if s.palette == PaletteKind::Custom {
        return s.table.iter().take(n).map(|e| entry(e.source())).collect();
    }
    let locked: Vec<Entry> = s.locked().map(|e| entry(e.source())).collect();
    if locked.is_empty() {
        return made_palette(pixels, s, n, alpha);
    }
    let mut palette: Vec<Entry> = Vec::with_capacity(n);
    for c in locked {
        if palette.len() < n && !palette.contains(&c) {
            palette.push(c);
        }
    }
    let rest = made_palette(pixels, s, n.saturating_sub(palette.len()).max(1), alpha);
    for c in rest {
        if palette.len() < n && !palette.contains(&c) {
            palette.push(c);
        }
    }
    palette
}

/// The palette `s.palette` makes for these pixels, at most `n` colors.
fn made_palette(pixels: &[Entry], s: &ExportSettings, n: usize, alpha: bool) -> Vec<Entry> {
    let opaque: Vec<Entry> = pixels.iter().copied().filter(|p| alpha || p[3] != 0).collect();
    let hist = quantize::histogram(&opaque);
    match s.palette {
        PaletteKind::Custom => s.table.iter().take(n).map(|e| entry(e.source())).collect(),
        PaletteKind::Adaptive | PaletteKind::Exact => quantize::adaptive(&hist, n, alpha),
        PaletteKind::WebAdaptive => {
            let mut p = quantize::adaptive(&hist, n, alpha);
            quantize::web_snap(&mut p, s.websnap_tolerance);
            p.dedup();
            p
        }
        // Per frame: the entries that fit each frame best (FireCraft); otherwise the most used,
        // as Fireworks MX trims a fixed palette.
        PaletteKind::Web216 | PaletteKind::Windows | PaletteKind::Macintosh
            if s.frame_palettes_apply() =>
        {
            let fixed = match s.palette {
                PaletteKind::Web216 => quantize::web216(),
                PaletteKind::Windows => quantize::windows(),
                _ => quantize::macintosh(),
            };
            quantize::best_subset(&fixed, &hist, n)
        }
        PaletteKind::Web216 => quantize::most_used(&quantize::web216(), &hist, n),
        // Each frame's own grid, over its colors' range.
        PaletteKind::Uniform if s.frame_palettes_apply() => quantize::uniform_fitted(&hist, n),
        PaletteKind::Uniform => quantize::uniform(n),
        PaletteKind::Windows => quantize::most_used(&quantize::windows(), &hist, n),
        PaletteKind::Macintosh => quantize::most_used(&quantize::macintosh(), &hist, n),
        // Each frame's best grays (its pixels are greys already: see `luma`).
        PaletteKind::Grayscale if s.frame_palettes_apply() => quantize::grays_best_fit(&hist, n),
        PaletteKind::Grayscale => quantize::grayscale(n),
        PaletteKind::BlackWhite => quantize::grayscale(2),
    }
}

/// Palette indices for several frames sharing one palette.
struct Indexed {
    palette: Vec<Entry>,
    frames: Vec<Vec<u8>>,
    /// The transparent entry (Index or Alpha Transparency, or Auto Difference).
    transparent: Option<u8>,
}

impl Indexed {
    /// The palette as the file shows it: the transparent entry with alpha 0.
    fn shown(&self) -> Vec<Entry> {
        let mut p = self.palette.clone();
        if let Some(c) = self.transparent.and_then(|t| p.get_mut(usize::from(t))) {
            c[3] = 0;
        }
        p
    }
}

/// `reserve`: keep a transparent entry even if no pixel needs one (an animation's Auto Difference).
/// `only`: for one image, the pixels the palette is made for (the others are mapped too, and
/// may be replaced by the caller).
fn index(
    images: &[&RgbaImage],
    s: &ExportSettings,
    matte: Matte,
    png8: bool,
    reserve: bool,
    only: Option<&[bool]>,
) -> Indexed {
    let mut ix = index_colors(images, s, matte, png8, reserve, only);
    apply_table(&mut ix, s);
    if s.remove_unused {
        drop_unused(&mut ix, s);
    }
    ix
}

/// Remove Unused Colors (Fireworks MX, on by default): the palette loses the entries no pixel
/// uses, keeping their order, but not locked colors (measured: a locked color nothing uses stays,
/// an unused edited one goes) or the transparent entry (Auto Difference uses it after mapping).
fn drop_unused(ix: &mut Indexed, s: &ExportSettings) {
    let counts = usage(&ix.frames, ix.palette.len());
    let locked = |c: &Entry| {
        s.table
            .iter()
            .filter(|e| e.locked)
            .any(|e| [e.source(), e.color].iter().any(|l| [l.r, l.g, l.b] == c[..3]))
    };
    let keep: Vec<bool> = ix
        .palette
        .iter()
        .enumerate()
        .map(|(i, c)| counts.get(i).is_some_and(|&n| n > 0) || Some(i) == ix.transparent.map(usize::from) || locked(c))
        .collect();
    if keep.iter().all(|&k| k) {
        return;
    }
    let mut to = vec![0u8; ix.palette.len()];
    let mut palette = Vec::with_capacity(ix.palette.len());
    for (i, c) in ix.palette.iter().enumerate() {
        if keep.get(i).copied().unwrap_or(true) {
            if let Some(slot) = to.get_mut(i) {
                *slot = palette.len().min(255) as u8;
            }
            palette.push(*c);
        }
    }
    if palette.is_empty() {
        return;
    }
    for frame in &mut ix.frames {
        for v in frame.iter_mut() {
            *v = to.get(usize::from(*v)).copied().unwrap_or(0);
        }
    }
    ix.transparent = ix.transparent.and_then(|t| to.get(usize::from(t)).copied());
    ix.palette = palette;
}

/// The color table's edits, with any palette (Fireworks MX keeps an edited Adaptive palette
/// Adaptive and applies the edit to the rebuilt palette): an entry of an edited color exports
/// its new color (the pixels matched the original), and the pixels of transparent entries all take
/// one transparent entry (a GIF has just one; the other transparent entries stay in the palette,
/// unused, unless Remove Unused Colors drops them).
fn apply_table(ix: &mut Indexed, s: &ExportSettings) {
    if s.table.is_empty() {
        return;
    }
    let mut clear: Vec<u8> = Vec::new();
    for (i, c) in ix.palette.iter_mut().enumerate() {
        if Some(i) == ix.transparent.map(usize::from) {
            continue;
        }
        // Matched by color: with alpha (PNG 8) one entry may appear with several alphas.
        let Some(e) = s.table.iter().find(|e| entry(e.source())[..3] == c[..3]) else {
            continue;
        };
        if e.original.is_some() {
            *c = [e.color.r, e.color.g, e.color.b, c[3]];
        }
        if e.transparent {
            clear.push(i.min(255) as u8);
        }
    }
    let Some(&first) = clear.first() else { return };
    let t = ix.transparent.unwrap_or(first);
    for frame in &mut ix.frames {
        for v in frame.iter_mut() {
            if clear.contains(v) {
                *v = t;
            }
        }
    }
    ix.transparent = Some(t);
}

/// How many pixels use each of `n` palette entries.
fn usage(frames: &[Vec<u8>], n: usize) -> Vec<u32> {
    let mut counts = vec![0u32; n];
    for &v in frames.iter().flatten() {
        if let Some(c) = counts.get_mut(usize::from(v)) {
            *c += 1;
        }
    }
    counts
}

fn index_colors(
    images: &[&RgbaImage],
    s: &ExportSettings,
    matte: Matte,
    png8: bool,
    reserve: bool,
    only: Option<&[bool]>,
) -> Indexed {
    let mut mode = clear_mode(s, png8);
    let alpha_palette = matches!(mode, Clear::Palette { .. });
    let grey = matches!(s.palette, PaletteKind::Grayscale | PaletteKind::BlackWhite);
    let prep = |mode, matte| -> Vec<Vec<Entry>> {
        images
            .iter()
            .map(|img| prepare(img, matte, mode))
            .map(|px| if grey { px.into_iter().map(luma).collect() } else { px })
            .collect()
    };
    let mut prepared = prep(mode, matte);
    let limit_colors = s.color_limit();
    // Alpha stays exact when every color+alpha combination fits the color count (each gets its
    // own entry: nothing is lost). Otherwise the palette is a median cut, and alpha rounded to
    // Fireworks MX's 16 levels spends fewer entries on alpha (on a soft-shadowed image: as good at
    // 256 colors, better at 64 and 16), unless Smoother Alpha keeps it. Fireworks MX itself always
    // rounds with Adaptive, and keeps only clear and opaque pixels with Exact.
    let fits = |px: &[Vec<Entry>]| {
        quantize::histogram(&px.iter().flatten().copied().collect::<Vec<_>>()).len() <= limit_colors
    };
    if mode == (Clear::Palette { exact: true }) && !s.smooth_alpha && !fits(&prepared) {
        mode = Clear::Palette { exact: false };
        prepared = prep(mode, matte);
    }
    // A fixed palette keeps alpha (exact, else rounded) when its colors with their alphas fit;
    // otherwise Fireworks MX's cut at alpha 16.
    if mode == Clear::FixedAlpha {
        for exact in [true, false] {
            let px = prep(Clear::Palette { exact }, matte);
            if let Some(ix) = fixed_with_alpha(&px, images, s, limit_colors) {
                return ix;
            }
        }
        // Fireworks MX blends these edges onto the matte, white when there's none (measured on
        // a soft-edged image exported as PNG 8 Grayscale with alpha).
        mode = Clear::Cut;
        let onto = Matte {
            blend: Some(matte.key()),
            ..matte
        };
        prepared = prep(mode, onto);
    }
    let counts = |i: usize| only.is_none_or(|m| m.get(i).copied().unwrap_or(false));
    // Pixels left out (`only`) are skipped when mapping too, so a dither doesn't carry their
    // error into the pixels that count: they're marked clear, as cut pixels are.
    if only.is_some() {
        for px in &mut prepared {
            for (i, p) in px.iter_mut().enumerate() {
                if !counts(i) {
                    *p = [0, 0, 0, 0];
                }
            }
        }
    }
    let cut = mode == Clear::Cut || only.is_some();
    let all: Vec<Entry> = prepared
        .iter()
        .flat_map(|px| px.iter().enumerate().filter(|&(i, _)| counts(i)).map(|(_, &p)| p))
        .collect();
    let has_cut = cut && all.iter().any(|p| p[3] == 0);
    let limit = limit_colors;
    if alpha_palette {
        // Transparency is in the palette itself.
        let mut palette = palette_for(&all, s, limit, true);
        if palette.is_empty() {
            palette.push([0, 0, 0, 0]);
        }
        let frames = map_frames(&prepared, images, &palette, s.dither, true, &|_| false, 0);
        return Indexed {
            palette,
            frames,
            transparent: None,
        };
    }
    let key = mode == Clear::Key;
    let extra = usize::from(has_cut || key || reserve);
    // The transparent entry takes a palette slot; Exact gets it on top of its colors (up to 256),
    // so its colors stay exact.
    let room = if matches!(s.palette, PaletteKind::Exact | PaletteKind::Custom) {
        limit.min(256 - extra)
    } else {
        limit.saturating_sub(extra)
    };
    let mut palette = palette_for(&all, s, room.max(1), false);
    if palette.is_empty() {
        palette.push([0, 0, 0, 255]);
    }
    if key {
        // The matte's entry is the transparent one; pixels nearest it vanish.
        let k = matte.key();
        let m = [k.r, k.g, k.b, 255];
        let at = palette.iter().position(|&c| c == m).unwrap_or_else(|| {
            palette.push(m);
            palette.len() - 1
        });
        let t = at.min(255) as u8;
        let skip = |p: Entry| only.is_some() && p[3] == 0;
        let frames = map_frames(&prepared, images, &palette, s.dither, false, &skip, t);
        return Indexed {
            palette,
            frames,
            transparent: Some(t),
        };
    }
    let transparent = (has_cut || reserve).then(|| {
        palette.push([0, 0, 0, 0]);
        (palette.len() - 1).min(255) as u8
    });
    let colors = palette
        .get(..palette.len() - usize::from(transparent.is_some()))
        .unwrap_or(&[]);
    let frames = map_frames(
        &prepared,
        images,
        colors,
        s.dither,
        false,
        &|p: Entry| cut && p[3] == 0,
        transparent.unwrap_or(0),
    );
    Indexed {
        palette,
        frames,
        transparent,
    }
}

/// A fixed palette (Web 216, Windows, Grayscale...) with alpha: each pixel takes its nearest
/// palette color and keeps its alpha, as long as the (color, alpha) pairs fit `limit` entries.
fn fixed_with_alpha(px: &[Vec<Entry>], images: &[&RgbaImage], s: &ExportSettings, limit: usize) -> Option<Indexed> {
    let opaque: Vec<Entry> = px
        .iter()
        .flatten()
        .filter(|p| p[3] > 0)
        .map(|p| [p[0], p[1], p[2], 255])
        .collect();
    let base = palette_for(&opaque, s, limit, false);
    if base.is_empty() {
        return None;
    }
    let mut nearest: std::collections::HashMap<[u8; 3], [u8; 3]> = std::collections::HashMap::new();
    let mut snap = |p: Entry| -> Entry {
        if p[3] == 0 {
            return [0, 0, 0, 0];
        }
        let c = *nearest.entry([p[0], p[1], p[2]]).or_insert_with(|| {
            let i = quantize::nearest(&base, [p[0], p[1], p[2], 255], false);
            base.get(i).map_or([0, 0, 0], |b| [b[0], b[1], b[2]])
        });
        [c[0], c[1], c[2], p[3]]
    };
    let snapped: Vec<Vec<Entry>> = px.iter().map(|f| f.iter().map(|&p| snap(p)).collect()).collect();
    let hist = quantize::histogram(&snapped.iter().flatten().copied().collect::<Vec<_>>());
    if hist.len() > limit {
        return None;
    }
    let mut palette: Vec<Entry> = hist.keys().map(|&k| k.to_be_bytes()).collect();
    palette.sort_unstable();
    // Dithering works on the image's own colors, against these entries.
    let source = if s.dither > 0 { px } else { &snapped };
    let frames = map_frames(source, images, &palette, s.dither, true, &|_| false, 0);
    Some(Indexed {
        palette,
        frames,
        transparent: None,
    })
}

fn map_frames(
    prepared: &[Vec<Entry>],
    images: &[&RgbaImage],
    palette: &[Entry],
    dither: u8,
    alpha: bool,
    skip: &(dyn Fn(Entry) -> bool + Sync),
    skip_index: u8,
) -> Vec<Vec<u8>> {
    let one = |k: usize| {
        let (Some(px), Some(img)) = (prepared.get(k), images.get(k)) else {
            return Vec::new();
        };
        quantize::map(px, img.width() as usize, palette, dither, alpha, skip, skip_index)
    };
    // An animation's frames map independently: on several threads where the platform has them.
    #[cfg(not(target_arch = "wasm32"))]
    {
        let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get).min(8);
        if threads > 1 && prepared.len() > 1 {
            let mut out: Vec<Vec<u8>> = vec![Vec::new(); prepared.len()];
            std::thread::scope(|scope| {
                let jobs: Vec<_> = (0..threads)
                    .map(|t| {
                        let one = &one;
                        let n = prepared.len();
                        scope.spawn(move || (t..n).step_by(threads).map(|k| (k, one(k))).collect::<Vec<_>>())
                    })
                    .collect();
                for job in jobs {
                    if let Ok(done) = job.join() {
                        for (k, idx) in done {
                            if let Some(slot) = out.get_mut(k) {
                                *slot = idx;
                            }
                        }
                    }
                }
            });
            return out;
        }
    }
    (0..prepared.len()).map(one).collect()
}

/// A pixel as grey: Fireworks MX's grayscale palette maps colors by Rec. 709 luma, truncated
/// (97.3% of an RGB cube exactly as Fireworks MX exports it, the rest within one level).
fn luma(c: Entry) -> Entry {
    let v = (0.2126 * f64::from(c[0]) + 0.7152 * f64::from(c[1]) + 0.0722 * f64::from(c[2])).floor() as u8;
    [v, v, v, c[3]]
}

fn render_indexed(idx: &[u8], palette: &[Entry], w: u32, h: u32) -> RgbaImage {
    let px: Vec<Rgba> = idx
        .iter()
        .map(|&i| {
            let c = palette.get(i as usize).copied().unwrap_or([0, 0, 0, 0]);
            Rgba::new(c[0], c[1], c[2], c[3])
        })
        .collect();
    RgbaImage::from_pixels(w, h, px).unwrap_or_else(|| RgbaImage::new(w, h, Rgba::TRANSPARENT))
}

// --- GIF ---------------------------------------------------------------------------------------

/// `show`: the frame the preview shows.
fn gif(frames: &[(RgbaImage, u32)], s: &ExportSettings, matte: Matte, show: usize) -> Result<Exported> {
    let err = |e: gif::EncodingError| Error::Png(format!("GIF: {e}"));
    let Some(first) = frames.first() else {
        return Err(Error::Unsupported("no frame to export".into()));
    };
    let (w, h) = (first.0.width(), first.0.height());
    let (gw, gh) = (u16::try_from(w), u16::try_from(h));
    let (Ok(gw), Ok(gh)) = (gw, gh) else {
        return Err(Error::Unsupported("GIF images are at most 65535 pixels wide and high".into()));
    };
    let images: Vec<&RgbaImage> = frames.iter().map(|f| &f.0).collect();
    let animated = frames.len() > 1;
    if animated && s.frame_palettes_apply() {
        return gif_frame_palettes(frames, s, matte, show, (gw, gh));
    }
    // Auto Difference marks unchanged pixels with the transparent entry: keep one for it.
    let reserve = animated && s.auto_difference;
    let ix = index(&images, s, matte, false, reserve, None);
    let mut rgb: Vec<u8> = ix.palette.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
    // GIF color tables hold a power of two of entries.
    let size = ix.palette.len().next_power_of_two().max(2);
    rgb.resize(size * 3, 0);
    let t = ix.transparent;
    let visible = |v: u8| Some(v) != t;
    // A GIF frame can paint pixels or leave them, never make a shown pixel transparent again:
    // only its disposal can, by clearing its own rectangle after it was shown. So where the next
    // frame turns a visible pixel transparent, this frame covers everything visible and clears
    // it afterwards ("background"); every other frame stays ("keep") for the next to build on,
    // which is where Auto Crop and Auto Difference save space.
    let clears_next: Vec<bool> = (0..ix.frames.len())
        .map(|j| {
            match (ix.frames.get(j), ix.frames.get(j + 1)) {
                (Some(a), Some(b)) => t.is_some() && a.iter().zip(b).any(|(&x, &y)| visible(x) && !visible(y)),
                _ => false,
            }
        })
        .collect();
    let len = (w * h) as usize;
    // What the viewer shows before each frame (transparent at first).
    let mut canvas: Vec<u8> = vec![t.unwrap_or(0); len];
    let mut out = Vec::new();
    {
        let mut enc = gif::Encoder::new(&mut out, gw, gh, &rgb).map_err(err)?;
        if animated {
            let repeat = if s.loops == 0 {
                gif::Repeat::Infinite
            } else {
                gif::Repeat::Finite(s.loops)
            };
            enc.set_repeat(repeat).map_err(err)?;
        }
        for (j, data) in ix.frames.iter().enumerate() {
            let clear_after = clears_next.get(j).copied().unwrap_or(false);
            // The first frame of a GIF without transparency covers the whole image.
            let full = !animated || !s.auto_crop || (j == 0 && t.is_none());
            let (left, top, fw, fh) = if full {
                (0, 0, w, h)
            } else {
                let changed = bounding(w, h, |i| canvas.get(i) != data.get(i));
                let rect = if clear_after {
                    union(changed, bounding(w, h, |i| data.get(i).is_some_and(|&v| visible(v))))
                } else {
                    changed
                };
                rect.unwrap_or((0, 0, 1, 1))
            };
            let difference = if j > 0 && s.auto_difference { t } else { None };
            let mut buf = Vec::with_capacity((fw * fh) as usize);
            for y in top..top + fh {
                for x in left..left + fw {
                    let at = (y * w + x) as usize;
                    let v = data.get(at).copied().unwrap_or(0);
                    buf.push(match difference {
                        Some(tr) if canvas.get(at) == Some(&v) => tr,
                        _ => v,
                    });
                }
            }
            let frame = gif::Frame {
                left: left as u16,
                top: top as u16,
                width: fw as u16,
                height: fh as u16,
                buffer: Cow::Owned(buf),
                transparent: t,
                delay: frames.get(j).map_or(0, |f| f.1.min(65535) as u16),
                dispose: if clear_after {
                    gif::DisposalMethod::Background
                } else {
                    gif::DisposalMethod::Keep
                },
                interlaced: s.interlaced,
                ..gif::Frame::default()
            };
            enc.write_frame(&frame).map_err(err)?;
            if clear_after {
                canvas.iter_mut().for_each(|c| *c = t.unwrap_or(0));
            } else {
                canvas.clone_from(data);
            }
        }
    }
    let usage = usage(&ix.frames, ix.palette.len());
    let shown = ix.shown();
    let preview = render_indexed(
        ix.frames.get(show).or(ix.frames.first()).map_or(&[][..], |f| f),
        &shown,
        w,
        h,
    );
    let animation = animated.then(|| AnimatedPreview {
        frames: PreviewFrames::Indexed {
            indices: ix.frames,
            palette: shown,
        },
        size: (w, h),
        exported: Vec::new(),
        tables: Vec::new(),
    })
    .map(std::sync::Arc::new);
    Ok(Exported {
        animation,
        bytes: out,
        preview,
        transparent: ix.transparent.map(usize::from),
        usage,
        palette: ix.palette,
    })
}

/// An animated GIF with a color table per frame ("Maximize colors per frame"), each made for the
/// pixels that frame draws: with Auto Crop the area that changed, with Auto Difference only the
/// pixels that changed (the rest stay transparent and keep the previous frame's). Whether a pixel
/// changed is decided on the colors themselves (frames' palette indices mean different colors).
fn gif_frame_palettes(
    frames: &[(RgbaImage, u32)],
    s: &ExportSettings,
    matte: Matte,
    show: usize,
    (gw, gh): (u16, u16),
) -> Result<Exported> {
    let err = |e: gif::EncodingError| Error::Png(format!("GIF: {e}"));
    let (w, h) = (u32::from(gw), u32::from(gh));
    let len = (w * h) as usize;
    let mode = clear_mode(s, false);
    let grey = matches!(s.palette, PaletteKind::Grayscale);
    let key = matte.key();
    // Each frame as palette-ready colors, `None` where it is transparent.
    let target: Vec<Vec<Option<Entry>>> = frames
        .iter()
        .map(|(img, _)| {
            prepare(img, matte, mode)
                .into_iter()
                .map(|p| {
                    let p = if grey { luma(p) } else { p };
                    let keyed = mode == Clear::Key && [p[0], p[1], p[2]] == [key.r, key.g, key.b];
                    (p[3] != 0 && !keyed).then_some(p)
                })
                .collect()
        })
        .collect();
    // As with one palette: where the next frame turns a shown pixel transparent, this frame is
    // cleared afterwards (and so covers everything it shows).
    let clears_next: Vec<bool> = (0..target.len())
        .map(|j| match (target.get(j), target.get(j + 1)) {
            (Some(a), Some(b)) => a.iter().zip(b).any(|(x, y)| x.is_some() && y.is_none()),
            _ => false,
        })
        .collect();
    // What the viewer shows: the colors as meant, and as drawn.
    let mut screen: Vec<Option<Entry>> = vec![None; len];
    let mut drawn: Vec<Rgba> = vec![Rgba::TRANSPARENT; len];
    let mut pictures = Vec::with_capacity(frames.len());
    let mut palettes: Vec<Vec<Entry>> = Vec::with_capacity(frames.len());
    // Each frame's table (for the Optimize panel's color table).
    let mut tables: Vec<FrameTable> = Vec::with_capacity(frames.len());
    let mut out = Vec::new();
    {
        let mut enc = gif::Encoder::new(&mut out, gw, gh, &[]).map_err(err)?;
        let repeat = if s.loops == 0 {
            gif::Repeat::Infinite
        } else {
            gif::Repeat::Finite(s.loops)
        };
        enc.set_repeat(repeat).map_err(err)?;
        for (j, ((img, delay), want)) in frames.iter().zip(&target).enumerate() {
            let clear_after = clears_next.get(j).copied().unwrap_or(false);
            let changed: Vec<bool> = screen.iter().zip(want).map(|(a, b)| a != b).collect();
            // The first frame covers the whole image: with no global color table, decoders fill
            // what it leaves uncovered with an opaque background (ImageMagick, PIL).
            let full = !s.auto_crop || j == 0;
            let (left, top, fw, fh) = if full {
                (0, 0, w, h)
            } else {
                let rect = bounding(w, h, |i| changed.get(i).copied().unwrap_or(false));
                let rect = if clear_after {
                    union(rect, bounding(w, h, |i| want.get(i).is_some_and(Option::is_some)))
                } else {
                    rect
                };
                rect.unwrap_or((0, 0, 1, 1))
            };
            // The frame's pixels: those it writes (all, or only the changed ones with Auto
            // Difference), and of those the ones that need a color.
            let at = |x: u32, y: u32| (y * w + x) as usize;
            let mut crop = RgbaImage::new(fw, fh, Rgba::TRANSPARENT);
            let mut writes = Vec::with_capacity((fw * fh) as usize);
            let mut colored = Vec::with_capacity((fw * fh) as usize);
            for y in top..top + fh {
                for x in left..left + fw {
                    let i = at(x, y);
                    let write = !(s.auto_difference && j > 0) || changed.get(i).copied().unwrap_or(true);
                    let visible = want.get(i).is_some_and(Option::is_some);
                    writes.push(write);
                    colored.push(write && visible);
                    crop.set(i64::from(x - left), i64::from(y - top), img.get(i64::from(x), i64::from(y)).unwrap_or(Rgba::TRANSPARENT));
                }
            }
            let reserve = colored.iter().any(|c| !c);
            let ix = index(&[&crop], s, matte, false, reserve, Some(&colored));
            let t = ix.transparent;
            let mut buf = ix.frames.into_iter().next().unwrap_or_default();
            for (k, v) in buf.iter_mut().enumerate() {
                if !writes.get(k).copied().unwrap_or(false)
                    && let Some(t) = t
                {
                    *v = t;
                }
            }
            let mut rgb: Vec<u8> = ix.palette.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
            rgb.resize(ix.palette.len().next_power_of_two().max(2) * 3, 0);
            let frame = gif::Frame {
                left: left as u16,
                top: top as u16,
                width: fw as u16,
                height: fh as u16,
                buffer: Cow::Borrowed(&buf),
                palette: Some(rgb),
                transparent: t,
                delay: (*delay).min(65535) as u16,
                dispose: if clear_after {
                    gif::DisposalMethod::Background
                } else {
                    gif::DisposalMethod::Keep
                },
                interlaced: s.interlaced,
                ..gif::Frame::default()
            };
            enc.write_frame(&frame).map_err(err)?;
            // What the viewer now shows.
            let mut k = 0;
            for y in top..top + fh {
                for x in left..left + fw {
                    let i = at(x, y);
                    if writes.get(k).copied().unwrap_or(false)
                        && let (Some(sc), Some(dr)) = (screen.get_mut(i), drawn.get_mut(i))
                    {
                        let v = buf.get(k).copied().unwrap_or(0);
                        if Some(v) == t {
                            (*sc, *dr) = (None, Rgba::TRANSPARENT);
                        } else {
                            let c = ix.palette.get(usize::from(v)).copied().unwrap_or([0, 0, 0, 255]);
                            (*sc, *dr) = (want.get(i).copied().flatten(), Rgba::new(c[0], c[1], c[2], 255));
                        }
                    }
                    k += 1;
                }
            }
            pictures.push(RgbaImage::from_pixels(w, h, drawn.clone()).unwrap_or_else(|| RgbaImage::new(w, h, Rgba::TRANSPARENT)));
            tables.push(FrameTable {
                palette: ix.palette.clone(),
                transparent: t.map(usize::from),
                usage: usage(std::slice::from_ref(&buf), ix.palette.len()),
            });
            palettes.push(ix.palette);
            if clear_after {
                screen.iter_mut().for_each(|c| *c = None);
                drawn.iter_mut().for_each(|c| *c = Rgba::TRANSPARENT);
            }
        }
    }
    let preview = pictures
        .get(show)
        .or(pictures.first())
        .cloned()
        .unwrap_or_else(|| RgbaImage::new(w, h, Rgba::TRANSPARENT));
    Ok(Exported {
        bytes: out,
        preview,
        palette: palettes.into_iter().nth(show).unwrap_or_default(),
        transparent: tables.get(show).and_then(|t| t.transparent),
        usage: tables.get(show).map(|t| t.usage.clone()).unwrap_or_default(),
        animation: Some(std::sync::Arc::new(AnimatedPreview {
            frames: PreviewFrames::Pictures(pictures),
            size: (w, h),
            exported: Vec::new(),
            tables,
        })),
    })
}

type Rect = (u32, u32, u32, u32);

/// The smallest rectangle holding both.
fn union(a: Option<Rect>, b: Option<Rect>) -> Option<Rect> {
    match (a, b) {
        (Some((ax, ay, aw, ah)), Some((bx, by, bw, bh))) => {
            let (x0, y0) = (ax.min(bx), ay.min(by));
            let (x1, y1) = ((ax + aw).max(bx + bw), (ay + ah).max(by + bh));
            Some((x0, y0, x1 - x0, y1 - y0))
        }
        (a, None) => a,
        (None, b) => b,
    }
}

/// The smallest rectangle (left, top, width, height) holding every pixel `hit` picks.
fn bounding(w: u32, h: u32, hit: impl Fn(usize) -> bool) -> Option<Rect> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if hit((y * w + x) as usize) {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    if x0 <= x1 {
        Some((x0, y0, x1 - x0 + 1, y1 - y0 + 1))
    } else {
        None
    }
}

// --- PNG ---------------------------------------------------------------------------------------

fn png_header(enc: &mut png::Encoder<'_, &mut Vec<u8>>, res: crate::Resolution) {
    // Exports are written once and downloaded many times: the smallest file is worth the time.
    enc.set_compression(png::Compression::High);
    let ppm = crate::png_ppm(res);
    enc.set_pixel_dims(Some(png::PixelDimensions {
        xppu: ppm,
        yppu: ppm,
        unit: png::Unit::Meter,
    }));
}

fn png_rgb(img: &RgbaImage, res: crate::Resolution, alpha: bool) -> Result<Vec<u8>> {
    let err = |e: png::EncodingError| Error::Png(e.to_string());
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.width(), img.height());
        enc.set_color(if alpha { png::ColorType::Rgba } else { png::ColorType::Rgb });
        enc.set_depth(png::BitDepth::Eight);
        png_header(&mut enc, res);
        let mut w = enc.write_header().map_err(err)?;
        let data: Vec<u8> = if alpha {
            img.to_rgba_bytes()
        } else {
            img.pixels().iter().flat_map(|p| [p.r, p.g, p.b]).collect()
        };
        w.write_image_data(&data).map_err(err)?;
    }
    Ok(out)
}

fn png8(img: &RgbaImage, s: &ExportSettings, matte: Matte, res: crate::Resolution) -> Result<Exported> {
    let err = |e: png::EncodingError| Error::Png(e.to_string());
    let ix = index(&[img], s, matte, true, false, None);
    let (w, h) = (img.width(), img.height());
    let n = ix.palette.len();
    // The smallest bit depth that holds the palette.
    let (depth, bits) = match n {
        0..=2 => (png::BitDepth::One, 1),
        3..=4 => (png::BitDepth::Two, 2),
        5..=16 => (png::BitDepth::Four, 4),
        _ => (png::BitDepth::Eight, 8),
    };
    let data = ix.frames.first().map_or(&[][..], |f| f);
    let packed: Vec<u8> = if bits == 8 {
        data.to_vec()
    } else {
        let per = 8 / bits;
        data.chunks(w.max(1) as usize)
            .flat_map(|row| {
                row.chunks(per).map(|c| {
                    c.iter()
                        .enumerate()
                        .fold(0u8, |acc, (k, &v)| acc | (v << (8 - bits * (k + 1))))
                })
            })
            .collect()
    };
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Indexed);
        enc.set_depth(depth);
        // Palette images compress best unfiltered (as libpng and Fireworks write them).
        png_header(&mut enc, res);
        enc.set_filter(png::Filter::NoFilter);
        enc.set_palette(ix.palette.iter().flat_map(|c| [c[0], c[1], c[2]]).collect::<Vec<u8>>());
        let trns: Vec<u8> = ix.shown().iter().map(|c| c[3]).collect();
        if trns.iter().any(|&a| a < 255) {
            // Only up to the last entry that isn't opaque.
            let last = trns.iter().rposition(|&a| a < 255).map_or(0, |i| i + 1);
            enc.set_trns(trns.get(..last).unwrap_or(&[]).to_vec());
        }
        let mut wr = enc.write_header().map_err(err)?;
        wr.write_image_data(&packed).map_err(err)?;
    }
    let preview = render_indexed(data, &ix.shown(), w, h);
    Ok(Exported {
        animation: None,
        bytes: out,
        preview,
        transparent: ix.transparent.map(usize::from),
        usage: usage(&ix.frames, ix.palette.len()),
        palette: ix.palette,
    })
}

// --- JPEG --------------------------------------------------------------------------------------

fn jpeg(img: &RgbaImage, s: &ExportSettings, matte: Matte, res: crate::Resolution) -> Result<Exported> {
    let mut flat = flatten(img, matte);
    if s.jpeg_smoothing > 0 {
        // Smoothing blurs before compressing (an approximation of Fireworks MX's levels 1-8).
        firecraft_raster::effects::Effect::GaussianBlur {
            radius: f32::from(s.jpeg_smoothing.min(8)) * 0.5,
        }
        .apply(&mut flat);
        flat = flatten(&flat, matte);
    }
    let rgb: Vec<u8> = flat.pixels().iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    let (w, h) = (
        u16::try_from(flat.width()).map_err(|_| Error::Unsupported("JPEG images are at most 65535 pixels wide".into()))?,
        u16::try_from(flat.height()).map_err(|_| Error::Unsupported("JPEG images are at most 65535 pixels high".into()))?,
    );
    let mut out = Vec::new();
    let mut enc = jpeg_encoder::Encoder::new(&mut out, ijg_quality(s.jpeg_quality).clamp(1, 100));
    enc.set_progressive(s.progressive);
    enc.set_sampling_factor(if s.jpeg_full_color {
        jpeg_encoder::SamplingFactor::R_4_4_4
    } else {
        jpeg_encoder::SamplingFactor::R_4_2_0
    });
    let dpi = crate::jfif_dpi(res);
    enc.set_density(jpeg_encoder::PixelDensity {
        density: (dpi, dpi),
        unit: jpeg_encoder::PixelDensityUnit::Inches,
    });
    enc.encode(&rgb, w, h, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| Error::Png(format!("JPEG: {e}")))?;
    let preview = decode_still(&out, image::ImageFormat::Jpeg).unwrap_or(flat);
    Ok(Exported {
        animation: None,
        bytes: out,
        preview,
        palette: Vec::new(),
        transparent: None,
        usage: Vec::new(),
    })
}

fn decode_still(bytes: &[u8], format: image::ImageFormat) -> Option<RgbaImage> {
    let img = image::load_from_memory_with_format(bytes, format).ok()?.into_rgba8();
    RgbaImage::from_rgba_bytes(img.width(), img.height(), img.as_raw())
}

// --- WebP --------------------------------------------------------------------------------------

fn webp(img: &RgbaImage, s: &ExportSettings) -> Result<Exported> {
    #[cfg(target_arch = "wasm32")]
    firecraft_wasm_libc::link();
    let rgba = img.to_rgba_bytes();
    let mut config = webp::WebPConfig::new().map_err(|()| Error::Png("WebP: no encoder".into()))?;
    config.lossless = i32::from(s.lossless);
    config.quality = f32::from(s.quality.min(100));
    config.alpha_quality = i32::from(s.alpha_quality.min(100));
    // Lossy alpha below 100 (Alpha Quality); lossless alpha at 100.
    config.alpha_compression = i32::from(!s.lossless);
    config.method = 4;
    let mem = webp::Encoder::from_rgba(&rgba, img.width(), img.height())
        .encode_advanced(&config)
        .map_err(|e| Error::Png(format!("WebP: {e:?}")))?;
    let bytes = mem.to_vec();
    let preview = decode_still(&bytes, image::ImageFormat::WebP).unwrap_or_else(|| img.clone());
    Ok(Exported {
        animation: None,
        bytes,
        preview,
        palette: Vec::new(),
        transparent: None,
        usage: Vec::new(),
    })
}

// --- JPEG XL -----------------------------------------------------------------------------------

fn jxl(img: &RgbaImage, s: &ExportSettings) -> Result<Exported> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let opaque = img.pixels().iter().all(|p| p.a == 255);
    let mut config = jixel::EncodeConfig::default().with_lossless(s.lossless);
    if !s.lossless {
        config = config
            .with_quality(f32::from(s.quality.min(100)))
            .with_alpha_distance(jixel::distance_from_quality(f32::from(s.alpha_quality.min(100))));
    }
    let err = |e: jixel::EncodeError| Error::Png(format!("JPEG XL: {e:?}"));
    let bytes = if opaque {
        let rgb: Vec<u8> = img.pixels().iter().flat_map(|p| [p.r, p.g, p.b]).collect();
        jixel::encode_image(&rgb, w, h, &config).map_err(err)?
    } else {
        jixel::encode_image_with_alpha(&img.to_rgba_bytes(), w, h, &config).map_err(err)?
    };
    let preview = crate::formats::open_flat(&bytes, None)
        .map(|d| d.render(0))
        .unwrap_or_else(|_| img.clone());
    Ok(Exported {
        animation: None,
        bytes,
        preview,
        palette: Vec::new(),
        transparent: None,
        usage: Vec::new(),
    })
}

// --- AVIF --------------------------------------------------------------------------------------

fn avif(img: &RgbaImage, s: &ExportSettings) -> Result<Exported> {
    let bytes = encode_avif(img, s.quality, s.alpha_quality)?;
    let preview = crate::avif::read(&bytes)?.pop().map_or_else(|| img.clone(), |f| f.0);
    Ok(Exported {
        animation: None,
        bytes,
        preview,
        palette: Vec::new(),
        transparent: None,
        usage: Vec::new(),
    })
}

/// Fireworks MX's JPEG quality setting and the IJG (libjpeg) quality its tables equal, measured
/// on JPEGs Fireworks MX exported at each setting (estimated from their quantization tables).
const MX_JPEG_QUALITY: [(u8, u8); 12] = [
    (0, 8),
    (10, 9),
    (20, 11),
    (30, 17),
    (40, 40),
    (50, 51),
    (60, 64),
    (70, 74),
    (80, 86),
    (90, 94),
    (95, 96),
    (100, 100),
];

fn interpolate(table: &[(u8, u8)], q: u8) -> u8 {
    let q = f64::from(q.min(100));
    for w in table.windows(2) {
        let [(a0, b0), (a1, b1)] = [w.first().copied().unwrap_or_default(), w.get(1).copied().unwrap_or_default()];
        let (a0, b0, a1, b1) = (f64::from(a0), f64::from(b0), f64::from(a1), f64::from(b1));
        if q <= a1 {
            let t = if a1 > a0 { (q - a0) / (a1 - a0) } else { 0.0 };
            return (b0 + t * (b1 - b0)).round().clamp(1.0, 100.0) as u8;
        }
    }
    100
}

/// The libjpeg quality that encodes like Fireworks MX's quality `q`.
pub fn ijg_quality(q: u8) -> u8 {
    interpolate(&MX_JPEG_QUALITY, q)
}

/// Fireworks MX's quality setting for a JPEG whose tables equal libjpeg quality `ijg`.
pub fn mx_quality(ijg: u8) -> u8 {
    let inverse: Vec<(u8, u8)> = MX_JPEG_QUALITY.iter().map(|&(a, b)| (b, a)).collect();
    if ijg <= 8 {
        return 0;
    }
    interpolate(&inverse, ijg)
}

/// A file name for the export: the document's name with the format's extension. PNG exports
/// get "-export", so they don't replace the editable Fireworks PNG of the same name.
pub fn file_name(doc_title: &str, format: ExportFormat) -> String {
    let stem = doc_title.rsplit_once('.').map_or(doc_title, |(s, _)| s);
    match format.extension() {
        "png" => format!("{stem}-export.png"),
        ext => format!("{stem}.{ext}"),
    }
}

/// A page's name as a file name, without the characters systems don't allow in one.
fn page_file_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_end_matches('.');
    if clean.is_empty() { "_".to_owned() } else { clean.to_owned() }
}

/// The pages at the positions `only` lists, or every page but the master page, as files named after
/// them, each with its own export settings.
pub fn export_pages(doc: &Document, only: Option<&[usize]>) -> Result<Vec<ExportFile>> {
    let pages = doc.pages.as_deref().map(|p| p.list.as_slice()).unwrap_or_default();
    let mut out: Vec<ExportFile> = Vec::new();
    for (i, page) in pages.iter().enumerate().filter(|(i, p)| only.map_or(!p.master, |o| o.contains(i))) {
        let Some(view) = crate::page_view(doc, i) else { continue };
        let (stem, ext) = (page_file_name(&page.name), view.export.format.extension());
        // (Two names may differ only in case, which some systems don't tell apart.)
        let free = |n: &String| out.iter().all(|o| o.name.to_lowercase() != n.to_lowercase());
        let names = std::iter::once(format!("{stem}.{ext}")).chain((2..).map(|k| format!("{stem} {k}.{ext}")));
        let Some(name) = names.into_iter().find(free) else { continue };
        out.push(ExportFile::new(name, &view, &view.export)?);
    }
    Ok(out)
}

/// `files` as a ZIP archive, stored as they are (pictures are compressed already).
pub fn zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut directory) = (Vec::new(), Vec::new());
    for (name, bytes) in files {
        let (at, size) = (out.len() as u32, bytes.len() as u32);
        // Version 2.0, names in UTF-8, stored; 1980-01-01 00:00.
        let mut common = Vec::new();
        for v in [20u16, 0x0800, 0, 0, 0x0021] {
            common.extend(v.to_le_bytes());
        }
        for v in [crc32(bytes), size, size] {
            common.extend(v.to_le_bytes());
        }
        common.extend((name.len() as u16).to_le_bytes());
        common.extend(0u16.to_le_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&common);
        out.extend(name.as_bytes());
        out.extend(bytes);
        directory.extend(b"PK\x01\x02");
        directory.extend(20u16.to_le_bytes());
        directory.extend(&common);
        directory.extend([0u8; 10]);
        directory.extend(at.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let (at, size, count) = (out.len() as u32, directory.len() as u32, files.len() as u16);
    out.extend(directory);
    out.extend(b"PK\x05\x06");
    out.extend([0u8; 4]);
    out.extend([count.to_le_bytes(), count.to_le_bytes()].concat());
    out.extend([size.to_le_bytes(), at.to_le_bytes()].concat());
    out.extend([0u8; 2]);
    out
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, b| {
        (0..8).fold(crc ^ u32::from(*b), |c, _| if c & 1 == 1 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 })
    })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn pages_export_as_files_of_their_own() {
        let mut d = Document::new(20, 10, 72.0, None);
        let page = |name: &str| firecraft_doc::Page::new(name);
        for (i, name) in ["a/b", "A_b", "Last."].into_iter().enumerate() {
            crate::add_page(&mut d, i + 1, page(name));
        }
        crate::show_page(&mut d, 3);
        d.width = 33;
        d.export.format = ExportFormat::Png32;
        let files = export_pages(&d, None).expect("exports");
        let files: Vec<(String, Vec<u8>)> = files.into_iter().map(|f| (f.name, f.content.finish().expect("a file"))).collect();
        let names: Vec<&str> = files.iter().map(|(n, _)| n.rsplit_once('.').expect("an extension").0).collect();
        assert_eq!(names, ["Page 1", "a_b", "A_b 2", "Last"]);
        assert_eq!(crate::decode_png(&files[3].1).expect("a picture").width(), 33);
        crate::set_master_page(&mut d, Some(0));
        assert_eq!(export_pages(&d, None).expect("exports").len(), 3, "not the master page");
        // Chosen ones, the master page too.
        let all = export_pages(&d, Some(&[0, 1, 2, 3])).expect("exports");
        assert_eq!(export_pages(&d, Some(&[0, 2])).expect("exports").len(), 2);
        assert_eq!(all.len(), 4);
        // The archive: as the format says, and the known check sum.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let z = zip(&files);
        let end = &z[z.len() - 22..];
        assert_eq!((&end[..4], end[10]), (&b"PK\x05\x06"[..], 4));
        let at = u32::from_le_bytes(end[16..20].try_into().expect("four bytes")) as usize;
        assert_eq!(&z[at..at + 4], b"PK\x01\x02");
    }

    fn doc() -> Document {
        let mut d = Document::new(40, 30, 72.0, None);
        let mut img = RgbaImage::new(40, 30, Rgba::TRANSPARENT);
        for y in 0..30 {
            for x in 0..40 {
                let a = if x < 10 { 0 } else { 255 };
                img.set(x, y, Rgba::new((x * 6) as u8, (y * 8) as u8, 120, a));
            }
        }
        if let Some(c) = d.layers[0].elements_mut(0) {
            c.push(firecraft_doc::Element::new(firecraft_doc::ElementKind::Bitmap(
                firecraft_doc::Bitmap { x: 0, y: 0, image: img },
            )));
        }
        d
    }

    fn with(format: ExportFormat) -> ExportSettings {
        ExportSettings {
            format,
            ..ExportSettings::default()
        }
    }

    /// Left half red, right half blue, opaque.
    fn two_colors() -> Document {
        let mut d = Document::new(8, 4, 72.0, None);
        let mut img = RgbaImage::new(8, 4, Rgba::TRANSPARENT);
        for y in 0..4 {
            for x in 0..8 {
                img.set(x, y, if x < 4 { Rgba::new(255, 0, 0, 255) } else { Rgba::new(0, 0, 255, 255) });
            }
        }
        if let Some(c) = d.layers[0].elements_mut(0) {
            c.push(firecraft_doc::Element::new(firecraft_doc::ElementKind::Bitmap(
                firecraft_doc::Bitmap { x: 0, y: 0, image: img },
            )));
        }
        d
    }

    fn custom(table: Vec<firecraft_doc::PaletteEntry>) -> ExportSettings {
        ExportSettings {
            palette: PaletteKind::Custom,
            table,
            ..with(ExportFormat::Gif)
        }
    }

    #[test]
    fn a_custom_palette_exports_its_edits_and_transparent_colors() {
        use firecraft_doc::PaletteEntry;
        let d = two_colors();
        let (red, blue, green) = (Rgba::new(255, 0, 0, 255), Rgba::new(0, 0, 255, 255), Rgba::new(0, 255, 0, 255));
        // Red edited to green: the red pixels export green; the document keeps red.
        let edited = PaletteEntry {
            color: green,
            original: Some(red),
            ..PaletteEntry::new(green)
        };
        let e = export(&d, &custom(vec![edited, PaletteEntry::new(blue)])).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(e.preview.get(1, 1), Some(green));
        assert_eq!(e.preview.get(6, 1), Some(blue));
        assert_eq!(e.palette.len(), 2);
        assert_eq!(e.usage, vec![16, 16]);
        // Blue transparent: a GIF with blue's entry as its transparent index.
        let clear = PaletteEntry {
            transparent: true,
            ..PaletteEntry::new(blue)
        };
        let e = export(&d, &custom(vec![PaletteEntry::new(red), clear])).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(e.preview.get(6, 1).map(|p| p.a), Some(0));
        assert_eq!(e.preview.get(1, 1), Some(red));
        assert_eq!(e.transparent, Some(1));
        let back = crate::formats::open_flat(&e.bytes, Some("x.gif".into())).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(back.render(0).get(6, 1).map(|p| p.a), Some(0));
        // Index Transparency doesn't add the matte's entry when the table has transparent colors.
        let s = ExportSettings {
            transparency: Transparency::Index,
            ..custom(vec![PaletteEntry::new(red), clear])
        };
        let e = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(e.palette.len(), 2);
        assert_eq!(e.preview.get(1, 1), Some(red));
    }

    /// Side-by-side bands of (color, width), 10 pixels high.
    fn bands(spec: &[(Rgba, u32)]) -> Document {
        let w: u32 = spec.iter().map(|b| b.1).sum();
        let mut d = Document::new(w, 10, 72.0, None);
        let mut img = RgbaImage::new(w, 10, Rgba::TRANSPARENT);
        let mut x0 = 0;
        for &(c, bw) in spec {
            for y in 0..10 {
                for x in x0..x0 + bw {
                    img.set(i64::from(x), y, c);
                }
            }
            x0 += bw;
        }
        if let Some(c) = d.layers[0].elements_mut(0) {
            c.push(firecraft_doc::Element::new(firecraft_doc::ElementKind::Bitmap(
                firecraft_doc::Bitmap { x: 0, y: 0, image: img },
            )));
        }
        d
    }

    #[test]
    fn palettes_are_ordered_as_fireworks_mx_orders_them() {
        let hex = |v: u32| Rgba::new((v >> 16) as u8, (v >> 8) as u8, v as u8, 255);
        let rgb = |p: &[Entry]| -> Vec<u32> {
            p.iter().map(|c| u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2])).collect()
        };
        // probes/palette_order_mx/bands.png, exported by Fireworks MX.
        let d = bands(&[
            (hex(0xFF0000), 5),
            (hex(0x00C000), 30),
            (hex(0x0000FF), 10),
            (hex(0xFFFFFF), 2),
            (hex(0x000000), 20),
            (hex(0xFF8000), 13),
            (hex(0x8080FF), 7),
        ]);
        let gif = |palette| ExportSettings {
            palette,
            ..with(ExportFormat::Gif)
        };
        let e = export(&d, &gif(PaletteKind::Exact)).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(rgb(&e.palette), [0xFFFFFF, 0xFF8000, 0x8080FF, 0x00C000, 0xFF0000, 0x0000FF, 0x000000]);
        let e = export(&d, &gif(PaletteKind::Adaptive)).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(rgb(&e.palette), [0x000000, 0x0000FF, 0xFF0000, 0x00C000, 0x8080FF, 0xFF8000, 0xFFFFFF]);
        // An animated GIF's Adaptive goes the other way; its Exact doesn't.
        let anim = |palette| ExportSettings {
            palette,
            ..with(ExportFormat::AnimatedGif)
        };
        let e = export(&d, &anim(PaletteKind::Adaptive)).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(rgb(&e.palette), [0xFFFFFF, 0xFF8000, 0x8080FF, 0x00C000, 0xFF0000, 0x0000FF, 0x000000]);
        let e = export(&d, &anim(PaletteKind::Exact)).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(rgb(&e.palette), [0xFFFFFF, 0xFF8000, 0x8080FF, 0x00C000, 0xFF0000, 0x0000FF, 0x000000]);
        // probes/palette_order_mx/alpha.png as PNG 8 with alpha: Adaptive puts the clear entry
        // first, then the partly transparent ones by opacity, then the opaque ones lightest first.
        let d = bands(&[
            (hex(0xFFFFFF), 10),
            (Rgba::new(255, 0, 0, 128), 10),
            (hex(0x00C000), 10),
            (Rgba::new(0, 0, 255, 64), 10),
            (hex(0x000000), 10),
            (Rgba::TRANSPARENT, 10),
            (hex(0xFFFF00), 10),
        ]);
        let png8 = |palette| ExportSettings {
            palette,
            transparency: Transparency::Alpha,
            ..with(ExportFormat::Png8)
        };
        let e = export(&d, &png8(PaletteKind::Adaptive)).unwrap_or_else(|e| unreachable!("{e}"));
        let alphas: Vec<u8> = e.palette.iter().map(|c| c[3]).collect();
        assert_eq!(alphas, [0, 64, 128, 255, 255, 255, 255]);
        assert_eq!(rgb(&e.palette)[3..], [0xFFFFFF, 0xFFFF00, 0x00C000, 0x000000]);
        // Exact: the opaque colors lightest first, the transparent ones after.
        let e = export(&d, &png8(PaletteKind::Exact)).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(rgb(&e.palette)[..4], [0xFFFFFF, 0xFFFF00, 0x00C000, 0x000000]);
        assert_eq!(e.palette.last().map(|c| c[3]), Some(0));
    }

    #[test]
    fn edits_and_sorting_with_any_palette_as_fireworks_mx() {
        use firecraft_doc::{PaletteEntry, PaletteSort};
        let hex = |v: u32| Rgba::new((v >> 16) as u8, (v >> 8) as u8, v as u8, 255);
        let rgb = |p: &[Entry]| -> Vec<u32> {
            p.iter().map(|c| u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2])).collect()
        };
        let d = bands(&[
            (hex(0xFF0000), 5),
            (hex(0x00C000), 30),
            (hex(0x0000FF), 10),
            (hex(0xFFFFFF), 2),
            (hex(0x000000), 20),
            (hex(0xFF8000), 13),
            (hex(0x8080FF), 7),
        ]);
        // probes/sort_edit_mx: orange snapped to #FF9900 on an Adaptive table; the palette stays
        // Adaptive and the file has #FF9900 in orange's place.
        let s = ExportSettings {
            palette: PaletteKind::Adaptive,
            table: vec![PaletteEntry {
                original: Some(hex(0xFF8000)),
                ..PaletteEntry::new(hex(0xFF9900))
            }],
            ..with(ExportFormat::Png8)
        };
        let e = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(rgb(&e.palette), [0x000000, 0x0000FF, 0xFF0000, 0x00C000, 0x8080FF, 0xFF9900, 0xFFFFFF]);
        // A transparent color with Adaptive.
        let s = ExportSettings {
            table: vec![PaletteEntry {
                transparent: true,
                ..PaletteEntry::new(hex(0x0000FF))
            }],
            transparency: Transparency::Index,
            ..with(ExportFormat::Gif)
        };
        let e = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(e.transparent, Some(1));
        assert_eq!(e.preview.get(40, 5).map(|p| p.a), Some(0));
        // Sort by Popularity reorders an Exact file, not an Adaptive one.
        let sorted = |palette| ExportSettings {
            palette,
            sort: PaletteSort::Popularity,
            ..with(ExportFormat::Png8)
        };
        let e = export(&d, &sorted(PaletteKind::Exact)).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(rgb(&e.palette), [0x00C000, 0x000000, 0xFF8000, 0x0000FF, 0x8080FF, 0xFF0000, 0xFFFFFF]);
        let e = export(&d, &sorted(PaletteKind::Adaptive)).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(rgb(&e.palette), [0x000000, 0x0000FF, 0xFF0000, 0x00C000, 0x8080FF, 0xFF8000, 0xFFFFFF]);
    }

    #[test]
    fn remove_unused_colors_keeps_locked_ones() {
        use firecraft_doc::PaletteEntry;
        let d = two_colors();
        let (red, blue) = (Rgba::new(255, 0, 0, 255), Rgba::new(0, 0, 255, 255));
        let table = vec![
            PaletteEntry::new(Rgba::new(0, 255, 0, 255)),
            PaletteEntry::new(red),
            PaletteEntry {
                locked: true,
                ..PaletteEntry::new(Rgba::new(255, 255, 0, 255))
            },
            PaletteEntry::new(blue),
        ];
        // On (the default): the unused green goes, the unused but locked yellow stays, in order.
        let e = export(&d, &custom(table.clone())).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(e.palette, vec![[255, 0, 0, 255], [255, 255, 0, 255], [0, 0, 255, 255]]);
        assert_eq!(e.preview.get(1, 1), Some(red));
        assert_eq!(e.preview.get(6, 1), Some(blue));
        // Off: the whole table.
        let off = ExportSettings {
            remove_unused: false,
            ..custom(table)
        };
        assert_eq!(export(&d, &off).unwrap_or_else(|e| unreachable!("{e}")).palette.len(), 4);
        // Grayscale, 16 colors (measured in Fireworks MX: on, only the grays used; off, all 16).
        let gray = ExportSettings {
            palette: PaletteKind::Grayscale,
            colors: 16,
            ..with(ExportFormat::Gif)
        };
        assert_eq!(export(&d, &gray).unwrap_or_else(|e| unreachable!("{e}")).palette.len(), 2);
        let gray_off = ExportSettings {
            remove_unused: false,
            ..gray
        };
        assert_eq!(export(&d, &gray_off).unwrap_or_else(|e| unreachable!("{e}")).palette.len(), 16);
        // Web 216 below its size keeps only the colors used, either way (Fireworks MX).
        let web = ExportSettings {
            palette: PaletteKind::Web216,
            colors: 16,
            remove_unused: false,
            ..with(ExportFormat::Gif)
        };
        assert_eq!(export(&d, &web).unwrap_or_else(|e| unreachable!("{e}")).palette.len(), 2);
    }

    #[test]
    fn locked_colors_stay_in_every_palette() {
        use firecraft_doc::PaletteEntry;
        let d = two_colors();
        let yellow = Rgba::new(255, 255, 0, 255);
        for palette in [PaletteKind::Adaptive, PaletteKind::Web216, PaletteKind::Grayscale] {
            let s = ExportSettings {
                palette,
                colors: 4,
                table: vec![PaletteEntry {
                    locked: true,
                    ..PaletteEntry::new(yellow)
                }],
                ..with(ExportFormat::Gif)
            };
            let e = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
            assert!(e.palette.contains(&[255, 255, 0, 255]), "{palette:?}: {:?}", e.palette);
            assert!(e.palette.len() <= 4, "{palette:?}");
        }
    }

    #[test]
    fn jpeg_quality_follows_fireworks_scale() {
        assert_eq!(ijg_quality(80), 86);
        assert_eq!(ijg_quality(30), 17);
        assert_eq!(mx_quality(86), 80);
        // A libjpeg quality 92 file: Fireworks MX shows 86 (its own estimate); this gives 88.
        assert_eq!(mx_quality(92), 88);
        let d = doc();
        let s = ExportSettings {
            jpeg_quality: 80,
            ..with(ExportFormat::Jpeg)
        };
        let e = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(crate::formats::jpeg_quality(&e.bytes), Some(86));
    }

    #[test]
    fn every_format_encodes_and_reads_back() {
        let d = doc();
        for f in ExportFormat::ALL {
            let e = export(&d, &with(f)).unwrap_or_else(|e| unreachable!("{f:?}: {e}"));
            assert!(!e.bytes.is_empty(), "{f:?}");
            assert_eq!((e.preview.width(), e.preview.height()), (40, 30), "{f:?}");
            let back = crate::formats::open_flat(&e.bytes, Some(file_name("x.png", f)))
                .unwrap_or_else(|e| unreachable!("{f:?} reads back: {e}"));
            assert_eq!((back.width, back.height), (40, 30), "{f:?}");
        }
    }

    #[test]
    fn tiff_and_bmp_read_back_as_previewed_with_their_format() {
        let mut d = doc();
        (d.resolution, d.resolution_cm) = (300.0, false);
        for f in [ExportFormat::Tiff8, ExportFormat::Tiff24, ExportFormat::Tiff32, ExportFormat::Bmp8, ExportFormat::Bmp24] {
            // Transparency kept from another format doesn't apply.
            let s = ExportSettings {
                transparency: Transparency::Alpha,
                table: vec![firecraft_doc::PaletteEntry { transparent: true, ..firecraft_doc::PaletteEntry::new(Rgba::new(255, 255, 255, 255)) }],
                ..with(f)
            };
            let e = export(&d, &s).unwrap_or_else(|e| unreachable!("{f:?}: {e}"));
            assert_eq!(e.palette.is_empty(), !f.indexed(), "{f:?}");
            let clear = e.preview.pixels().iter().any(|p| p.a < 255);
            assert_eq!(clear, f == ExportFormat::Tiff32, "{f:?}");
            let back = crate::formats::open_flat(&e.bytes, None).unwrap_or_else(|e| unreachable!("{f:?}: {e}"));
            assert_eq!(back.render(0), e.preview, "{f:?}");
            assert_eq!(back.export.format, f, "opened, it exports as itself");
            assert_eq!((back.resolution, back.resolution_cm), (300.0, false), "{f:?}");
        }
    }

    #[test]
    fn a_tiff_of_many_strips_reads_back() {
        // Wide rows and more rows than a strip holds, with noise the LZW can't shrink.
        let mut v = 1u32;
        let px: Vec<Rgba> = (0..300 * 200)
            .map(|_| {
                v = v.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let [a, b, c, _] = v.to_be_bytes();
                Rgba::new(a, b, c, 255)
            })
            .collect();
        let img = RgbaImage::from_pixels(300, 200, px).unwrap_or_else(|| unreachable!());
        let e = tiff::tiff32(img.clone(), (72.0, false)).unwrap_or_else(|e| unreachable!("{e}"));
        let back = crate::formats::open_flat(&e.bytes, None).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(back.render(0), img);
    }

    #[test]
    fn gif_transparency_cuts_at_half_opacity() {
        let d = doc();
        let s = ExportSettings {
            transparency: Transparency::Index,
            ..with(ExportFormat::Gif)
        };
        let e = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(e.preview.get(2, 2).map(|p| p.a), Some(0));
        assert_eq!(e.preview.get(30, 2).map(|p| p.a), Some(255));
        // No transparency: flattened onto white.
        let e = export(&d, &with(ExportFormat::Gif)).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(e.preview.get(2, 2), Some(Rgba::new(255, 255, 255, 255)));
    }

    /// A white square on a transparent canvas, with a soft edge (alpha 12 and 19 bands).
    fn soft() -> Document {
        let mut d = Document::new(30, 10, 72.0, None);
        let mut img = RgbaImage::new(30, 10, Rgba::TRANSPARENT);
        for y in 0..10 {
            for x in 0..30 {
                let a = match x {
                    0..10 => 0,
                    10 => 12,
                    11 => 19,
                    _ => 255,
                };
                img.set(x, y, Rgba::new(40, 90, 200, a));
            }
        }
        if let Some(c) = d.layers[0].elements_mut(0) {
            c.push(firecraft_doc::Element::new(firecraft_doc::ElementKind::Bitmap(
                firecraft_doc::Bitmap { x: 0, y: 0, image: img },
            )));
        }
        d
    }

    #[test]
    fn png8_grayscale_with_alpha_keeps_the_background_clear() {
        let d = soft();
        let s = ExportSettings {
            palette: PaletteKind::Grayscale,
            transparency: Transparency::Alpha,
            ..with(ExportFormat::Png8)
        };
        // Grey, with its alphas 12, 19 and 255, and clear: 4 entries fit, alpha kept exactly.
        let e = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(e.preview.get(2, 2).map(|p| p.a), Some(0));
        assert_eq!(e.preview.get(10, 2).map(|p| p.a), Some(12));
        assert_eq!(e.preview.get(11, 2).map(|p| p.a), Some(19));
        let grey = e.preview.get(20, 2).expect("a pixel");
        assert!(grey.a == 255 && grey.r == grey.g && grey.g == grey.b, "{grey:?}");
        let back = crate::formats::open_flat(&e.bytes, None).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(back.render(0).get(2, 2).map(|p| p.a), Some(0));
        // 2 colors: neither exact nor rounded alpha fits, so Fireworks MX's cut: transparent
        // below alpha 16, opaque grey (over white) above.
        let two = ExportSettings { colors: 2, ..s };
        let e = export(&d, &two).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(e.preview.get(2, 2).map(|p| p.a), Some(0));
        assert_eq!(e.preview.get(10, 2).map(|p| p.a), Some(0));
        assert_eq!(e.preview.get(11, 2).map(|p| p.a), Some(255));
    }

    #[test]
    fn alpha_is_exact_when_it_fits_and_rounded_when_not() {
        let d = soft();
        for palette in [PaletteKind::Adaptive, PaletteKind::Exact] {
            let s = ExportSettings {
                palette,
                transparency: Transparency::Alpha,
                ..with(ExportFormat::Png8)
            };
            // 4 color+alpha combinations fit 256 colors: kept as they are.
            let e = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
            assert_eq!(e.preview.get(10, 2), Some(Rgba::new(40, 90, 200, 12)), "{palette:?}");
            assert_eq!(e.preview.get(11, 2), Some(Rgba::new(40, 90, 200, 19)), "{palette:?}");
            assert_eq!(e.preview.get(2, 2).map(|p| p.a), Some(0), "{palette:?}");
            // Not in 3 colors: Fireworks MX's 16 levels (12 and 19 both become 17), which fit.
            let few = ExportSettings { colors: 3, ..s };
            let e = export(&d, &few).unwrap_or_else(|e| unreachable!("{e}"));
            assert_eq!(e.preview.get(10, 2).map(|p| p.a), Some(17), "{palette:?}");
            assert_eq!(e.preview.get(11, 2).map(|p| p.a), Some(17), "{palette:?}");
            // Smoother Alpha: not rounded; the median cut merges 12 and 19 to their mean.
            let smooth = ExportSettings {
                smooth_alpha: true,
                ..few
            };
            let e = export(&d, &smooth).unwrap_or_else(|e| unreachable!("{e}"));
            let a = e.preview.get(10, 2).map_or(0, |p| p.a);
            assert!(a != 17 && (12..=19).contains(&a), "{palette:?}: {a}");
        }
    }

    #[test]
    fn no_matte_keeps_edge_colors_and_a_matte_blends_them() {
        let d = soft();
        for f in [ExportFormat::Gif, ExportFormat::Png8, ExportFormat::Png24] {
            let s = ExportSettings {
                transparency: Transparency::Index,
                ..with(f)
            };
            // No matte (Fireworks MX's default): the soft edge (alpha 12, 19) in its own color.
            let e = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
            assert_eq!(e.preview.get(11, 2), Some(Rgba::new(40, 90, 200, 255)), "{f:?}");
            // A white matte: the edge fades to white.
            let white = ExportSettings {
                matte: Some(Rgba::new(255, 255, 255, 255)),
                ..s
            };
            let e = export(&d, &white).unwrap_or_else(|e| unreachable!("{e}"));
            let p = e.preview.get(11, 2).expect("a pixel");
            assert!(p.r > 230 && p.g > 230, "{f:?}: {p:?}");
        }
    }

    #[test]
    fn index_transparency_keys_out_the_matte() {
        let d = soft();
        for f in [ExportFormat::Gif, ExportFormat::Png8] {
            let s = ExportSettings {
                transparency: Transparency::Index,
                ..with(f)
            };
            let e = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
            // Flattened onto white, and white is the transparent entry (Fireworks MX).
            assert_eq!(e.preview.get(2, 2).map(|p| p.a), Some(0), "{f:?}");
            assert_eq!(e.preview.get(20, 2).map(|p| p.a), Some(255), "{f:?}");
        }
    }

    fn two_frames(clear: bool) -> Document {
        let mut d = Document::new(20, 20, 72.0, if clear { None } else { Some(Rgba::WHITE) });
        d.frames.push(firecraft_doc::Frame::default());
        let mut a = RgbaImage::new(4, 4, Rgba::new(255, 0, 0, 255));
        a.set(0, 0, Rgba::new(0, 0, 255, 255));
        for (frame, x) in [(0usize, 2i64), (1, 10)] {
            if let Some(c) = d.layers[0].elements_mut(frame) {
                c.push(firecraft_doc::Element::new(firecraft_doc::ElementKind::Bitmap(
                    firecraft_doc::Bitmap { x, y: 2, image: a.clone() },
                )));
            }
        }
        d
    }

    #[test]
    fn animated_gif_preview_shows_the_current_frame() {
        // The square is at x 2 in frame 1 and x 10 in frame 2.
        let mut d = two_frames(false);
        let s = with(ExportFormat::AnimatedGif);
        let red_at = |e: &Exported, x| e.preview.get(x, 3).is_some_and(|p| p.r > 200 && p.g < 60);
        let first = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
        assert!(red_at(&first, 3) && !red_at(&first, 11));
        d.current_frame = 1;
        let second = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
        assert!(red_at(&second, 11) && !red_at(&second, 3), "the preview follows the current frame");
        // The first export already holds every frame: the same picture without exporting again.
        let kept = first.animation.as_ref().map(|a| a.frame(1));
        assert_eq!(kept.as_ref(), Some(&second.preview));
        // A frame that isn't exported shows the exported frame before it.
        d.frames[1].export = false;
        d.frames.push(firecraft_doc::Frame::default());
        let third = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
        assert!(red_at(&third, 3));
    }

    fn gif_frames(bytes: &[u8]) -> Vec<(u16, u16, u16, u16, Option<u8>, gif::DisposalMethod)> {
        let mut o = gif::DecodeOptions::new();
        o.set_color_output(gif::ColorOutput::Indexed);
        let mut dec = o.read_info(Cursor::new(bytes)).unwrap_or_else(|e| unreachable!("{e}"));
        let mut out = Vec::new();
        while let Ok(Some(f)) = dec.read_next_frame() {
            out.push((f.left, f.top, f.width, f.height, f.transparent, f.dispose));
        }
        out
    }

    #[test]
    fn auto_crop_and_difference_shape_the_frames() {
        let d = two_frames(false);
        let s = with(ExportFormat::AnimatedGif);
        let e = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
        let f = gif_frames(&e.bytes);
        assert_eq!(f.len(), 2);
        assert_eq!((f[0].0, f[0].1, f[0].2, f[0].3), (0, 0, 20, 20));
        // Frame 2 covers only the change: the square left x 2..6, arrived at 10..14.
        assert_eq!((f[1].0, f[1].1, f[1].2, f[1].3), (2, 2, 12, 4));
        assert!(f[1].4.is_some(), "Auto Difference uses a transparent entry");
        assert_eq!(f[1].5, gif::DisposalMethod::Keep);
        let back = crate::formats::open_flat(&e.bytes, None).unwrap_or_else(|e| unreachable!("{e}"));
        for i in 0..2 {
            assert_eq!(back.render(i), d.render(i), "frame {i}");
        }
        // Both off: whole frames, no transparent entry.
        let plain = ExportSettings {
            auto_crop: false,
            auto_difference: false,
            ..s
        };
        let f = gif_frames(&export(&d, &plain).map(|e| e.bytes).unwrap_or_default());
        assert_eq!((f[1].2, f[1].3, f[1].4), (20, 20, None));
    }

    #[test]
    fn transparent_animations_build_up_without_clearing() {
        // On a transparent canvas, each frame adds a square: nothing turns transparent, so every
        // frame keeps the previous one and covers only its new square.
        let mut d = Document::new(30, 10, 72.0, None);
        d.frames.push(firecraft_doc::Frame::default());
        d.frames.push(firecraft_doc::Frame::default());
        for frame in 0..3usize {
            if let Some(c) = d.layers[0].elements_mut(frame) {
                for k in 0..=frame {
                    c.push(firecraft_doc::Element::new(firecraft_doc::ElementKind::Bitmap(
                        firecraft_doc::Bitmap {
                            x: 2 + 10 * k as i64,
                            y: 2,
                            image: RgbaImage::new(4, 4, Rgba::new(200, 40 * k as u8, 0, 255)),
                        },
                    )));
                }
            }
        }
        let s = ExportSettings {
            transparency: Transparency::Alpha,
            ..with(ExportFormat::AnimatedGif)
        };
        let e = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
        let f = gif_frames(&e.bytes);
        assert_eq!(f.len(), 3);
        assert!(f.iter().all(|fr| fr.5 == gif::DisposalMethod::Keep));
        assert_eq!((f[1].0, f[1].1, f[1].2, f[1].3), (12, 2, 4, 4));
        assert_eq!((f[2].0, f[2].1, f[2].2, f[2].3), (22, 2, 4, 4));
        let back = crate::formats::open_flat(&e.bytes, None).unwrap_or_else(|e| unreachable!("{e}"));
        for i in 0..3 {
            assert_eq!(back.render(i), d.render(i), "frame {i}");
        }
    }

    #[test]
    fn transparent_animations_clear_each_frame() {
        let d = two_frames(true);
        let s = ExportSettings {
            transparency: Transparency::Alpha,
            ..with(ExportFormat::AnimatedGif)
        };
        let e = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
        let f = gif_frames(&e.bytes);
        // Auto Crop keeps each frame to its visible pixels; frames clear behind them.
        assert_eq!((f[1].0, f[1].1, f[1].2, f[1].3), (10, 2, 4, 4));
        assert_eq!(f[0].5, gif::DisposalMethod::Background);
        let back = crate::formats::open_flat(&e.bytes, None).unwrap_or_else(|e| unreachable!("{e}"));
        for i in 0..2 {
            assert_eq!(back.render(i), d.render(i), "frame {i}");
        }
    }

    /// Frames that each add 200 colors of their own (kept), in a 40 x 20 image.
    fn many_colors() -> Document {
        let mut d = Document::new(40, 20, 72.0, None);
        d.frames.push(firecraft_doc::Frame::default());
        for (frame, x0, base) in [(0usize, 0i64, 0u8), (1, 20, 128)] {
            let mut img = RgbaImage::new(20, 10, Rgba::TRANSPARENT);
            for i in 0..200u32 {
                let v = (i % 128) as u8 * 2;
                img.set(i64::from(i % 20), i64::from(i / 20), Rgba::new(v, base.wrapping_add((i / 128) as u8 * 60), 255 - v, 255));
            }
            if let Some(c) = d.layers[0].elements_mut(frame) {
                // Frame 2 shows frame 1's colors too.
                if frame == 1 {
                    let mut first = RgbaImage::new(20, 10, Rgba::TRANSPARENT);
                    for i in 0..200u32 {
                        let v = (i % 128) as u8 * 2;
                        first.set(i64::from(i % 20), i64::from(i / 20), Rgba::new(v, ((i / 128) as u8) * 60, 255 - v, 255));
                    }
                    c.push(firecraft_doc::Element::new(firecraft_doc::ElementKind::Bitmap(
                        firecraft_doc::Bitmap { x: 0, y: 0, image: first },
                    )));
                }
                c.push(firecraft_doc::Element::new(firecraft_doc::ElementKind::Bitmap(
                    firecraft_doc::Bitmap { x: x0, y: 0, image: img },
                )));
            }
        }
        d
    }

    #[test]
    fn frame_palettes_keep_more_than_256_colors() {
        let d = many_colors();
        let shown = d.render(1);
        let colors = |img: &RgbaImage| {
            let mut c: Vec<u32> = img
                .pixels()
                .iter()
                .filter(|p| p.a > 0)
                .map(|p| u32::from_be_bytes([p.r, p.g, p.b, 255]))
                .collect();
            c.sort_unstable();
            c.dedup();
            c.len()
        };
        assert!(colors(&shown) > 256, "{}", colors(&shown));
        let s = ExportSettings {
            transparency: Transparency::Alpha,
            ..with(ExportFormat::AnimatedGif)
        };
        let reopened = |s: &ExportSettings| {
            let e = export(&d, s).unwrap_or_else(|e| unreachable!("{e}"));
            let doc = crate::open(&e.bytes, None).unwrap_or_else(|e| unreachable!("{e}"));
            (doc.render(1), e)
        };
        // One palette for both frames: at most 256 colors.
        let (shared, _) = reopened(&s);
        assert!(colors(&shared) <= 256);
        // A palette per frame: every color, exactly, and the preview shows them too.
        let per_frame = ExportSettings {
            frame_palettes: true,
            ..s.clone()
        };
        let (exact, e) = reopened(&per_frame);
        assert_eq!(exact, shown);
        assert_eq!(e.animation.as_ref().map(|a| a.frame(1)), Some(shown.clone()));
        // Also without Auto Crop and Auto Difference (each frame's table covers the whole frame,
        // up to 256 colors).
        let plain = ExportSettings {
            auto_crop: false,
            auto_difference: false,
            ..per_frame
        };
        let (whole, _) = reopened(&plain);
        assert_eq!(whole.pixels().iter().filter(|p| p.a > 0).count(), 400);
        assert!(colors(&whole) <= 256);
    }

    #[test]
    fn png_optimizer_shrinks_without_changing_pixels() {
        let d = doc();
        // (The browser version takes 7 as 6.5.)
        assert_eq!([0, 6, 7, PNG_LEVEL_6_5, 200].map(png_level), [0, 6, 7, PNG_LEVEL_6_5, PNG_LEVEL_6_5]);
        let formats = [ExportFormat::Png8, ExportFormat::Png24, ExportFormat::Png32];
        for (f, level) in formats.into_iter().flat_map(|f| [(f, 3), (f, PNG_LEVEL_6_5), (f, 7)]) {
            let plain = export(&d, &with(f)).unwrap_or_else(|e| unreachable!("{e}"));
            let s = ExportSettings {
                png_optimize: level,
                ..with(f)
            };
            let small = export_file(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
            assert!(small.len() <= plain.bytes.len(), "{f:?}");
            let a = crate::formats::open_flat(&plain.bytes, None).map(|d| d.render(0));
            let b = crate::formats::open_flat(&small, None).map(|d| d.render(0));
            assert_eq!(a.ok(), b.ok(), "{f:?} pixels unchanged");
        }
    }

    #[test]
    fn png8_keeps_few_colors_exactly_at_a_small_depth() {
        let mut d = Document::new(8, 8, 72.0, Some(Rgba::new(255, 0, 0, 255)));
        d.layers.retain(|l| l.web);
        let s = ExportSettings {
            palette: PaletteKind::Exact,
            ..with(ExportFormat::Png8)
        };
        let e = export(&d, &s).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(e.palette.len(), 1);
        assert_eq!(e.preview.get(3, 3), Some(Rgba::new(255, 0, 0, 255)));
        let dec = png::Decoder::new(Cursor::new(&e.bytes)).read_info().map(|r| r.info().bit_depth);
        assert!(matches!(dec, Ok(png::BitDepth::One)));
    }

    #[test]
    fn animated_gif_keeps_frames_and_delays() {
        let mut d = doc();
        d.frames.push(firecraft_doc::Frame {
            delay: 50,
            ..firecraft_doc::Frame::default()
        });
        let e = export(&d, &with(ExportFormat::AnimatedGif)).unwrap_or_else(|e| unreachable!("{e}"));
        let back = crate::formats::open_flat(&e.bytes, None).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(back.frames.len(), 2);
        assert_eq!(back.frames[1].delay, 50);
    }

    #[test]
    fn modern_formats_honour_quality() {
        let d = doc();
        for f in [ExportFormat::WebP, ExportFormat::JpegXl, ExportFormat::Avif] {
            let size = |q: u8, aq: u8| {
                let s = ExportSettings {
                    quality: q,
                    alpha_quality: aq,
                    ..with(f)
                };
                export(&d, &s).map(|e| e.bytes.len()).unwrap_or(0)
            };
            assert!(size(20, 100) < size(95, 100), "{f:?}: lower quality is smaller");
            if f == ExportFormat::Avif {
                continue; // no lossless mode
            }
            let lossless = ExportSettings {
                lossless: true,
                ..with(f)
            };
            let e = export(&d, &lossless).unwrap_or_else(|e| unreachable!("{f:?}: {e}"));
            assert_eq!(e.preview.get(30, 5), d.render(0).get(30, 5), "{f:?} lossless");
        }
    }
}
