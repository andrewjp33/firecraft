//! Opening flat image files (everything that isn't a Fireworks PNG) as documents.
//!
//! What Fireworks MX makes of each format was measured with the oracle (documented in
//! docs/behavior/opening-files.md): the layers it creates, the resolution it keeps and how it
//! splits an animated GIF into frames. Formats Fireworks MX can't open (WebP, JPEG XL, AVIF,
//! animated PNG) follow the same conventions.

use std::io::Cursor;

use firecraft_doc::{Bitmap, Document, Element, ElementKind, Frame, Layer};
use firecraft_raster::{Rgba, RgbaImage};

use crate::{Error, Result};

/// Largest image we will decode (pixels per frame); guards hostile headers.
pub(crate) const MAX_PIXELS: u64 = 1 << 28;
/// Largest total of decoded frame pixels in an animation.
pub(crate) const MAX_ANIMATION_PIXELS: u64 = 1 << 30;

/// A file format recognised when opening.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Gif,
    Bmp,
    Tiff,
    Tga,
    WebP,
    JpegXl,
    Avif,
    Ico,
    /// Recognised, not opened yet (roadmap).
    Photoshop,
    Illustrator,
    FreeHand,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Gif => "GIF",
            Self::Bmp => "BMP",
            Self::Tiff => "TIFF",
            Self::Tga => "Targa",
            Self::WebP => "WebP",
            Self::JpegXl => "JPEG XL",
            Self::Avif => "AVIF",
            Self::Ico => "ICO",
            Self::Photoshop => "Photoshop",
            Self::Illustrator => "Illustrator",
            Self::FreeHand => "FreeHand",
        }
    }
}

/// File extensions FireCraft opens (for file dialogs), lower case, without dots.
pub const OPEN_EXTENSIONS: [&str; 14] = [
    "png", "jpg", "jpeg", "jpe", "gif", "bmp", "tif", "tiff", "tga", "webp", "jxl", "avif", "jfif",
    "ico",
];

fn extension(name: Option<&str>) -> String {
    name.and_then(|n| n.rsplit(['/', '\\']).next())
        .and_then(|n| n.rsplit_once('.'))
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

/// The format of a file, from its first bytes (and its name, for formats without a signature).
pub fn sniff(bytes: &[u8], name: Option<&str>) -> Option<Format> {
    let ext = extension(name);
    let starts = |sig: &[u8]| bytes.starts_with(sig);
    if starts(b"\x89PNG\r\n\x1a\n") {
        Some(Format::Png)
    } else if starts(&[0xFF, 0xD8, 0xFF]) {
        Some(Format::Jpeg)
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        Some(Format::Gif)
    } else if starts(b"BM") && bytes.len() > 26 {
        Some(Format::Bmp)
    } else if starts(b"II*\0") || starts(b"MM\0*") {
        Some(Format::Tiff)
    } else if starts(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(Format::WebP)
    } else if starts(&[0xFF, 0x0A]) || starts(b"\0\0\0\x0cJXL \r\n\x87\n") {
        Some(Format::JpegXl)
    } else if crate::avif::is_avif(bytes) {
        Some(Format::Avif)
    } else if crate::icon::is_icon(bytes) {
        Some(Format::Ico)
    } else if starts(b"8BPS") {
        Some(Format::Photoshop)
    } else if (starts(b"%PDF") || starts(b"%!PS-Adobe")) && ext == "ai" {
        Some(Format::Illustrator)
    } else if ext.starts_with("fh") || ext.starts_with("ft") && ext.len() <= 4 {
        Some(Format::FreeHand)
    } else if ext == "tga" || bytes.ends_with(b"TRUEVISION-XFILE.\0") {
        // Targa has no signature at the start (only version 2 files end with one).
        Some(Format::Tga)
    } else {
        None
    }
}

/// One picture of a decoded file: a bitmap at a position, shown for `delay` hundredths of a second.
struct Picture {
    x: i32,
    y: i32,
    image: RgbaImage,
}

/// How a flat file becomes a document, following what Fireworks MX does with each format.
struct Layout {
    /// Bottom to top: (name, shared across frames, the picture in each frame).
    layers: Vec<(String, bool, Vec<Picture>)>,
    delays: Option<Vec<u32>>,
    canvas: Option<Rgba>,
    resolution: (f64, bool),
    /// The canvas size when the file states one (a GIF's screen); otherwise the pictures' extent.
    size: Option<(u32, u32)>,
}

/// Open a flat image file of any supported format as a document.
pub fn open_flat(bytes: &[u8], name: Option<String>) -> Result<Document> {
    let format = sniff(bytes, name.as_deref()).ok_or_else(|| {
        Error::Unsupported("not an image format FireCraft can open".into())
    })?;
    let layout = match format {
        Format::Png => png_layout(bytes)?,
        Format::Jpeg => single(decode_with_image(bytes, image::ImageFormat::Jpeg)?, true, jfif_resolution(bytes)),
        Format::Gif => gif_layout(bytes)?,
        Format::Bmp => single(decode_with_image(bytes, image::ImageFormat::Bmp)?, false, crate::export::bmp::resolution(bytes)),
        Format::Tiff => single(
            match palette_tiff(bytes)? {
                Some(img) => img,
                None => decode_with_image(bytes, image::ImageFormat::Tiff)?,
            },
            false,
            tiff_resolution(bytes),
        ),
        Format::Tga => single(decode_with_image(bytes, image::ImageFormat::Tga)?, false, (72.0, false)),
        Format::WebP => webp_layout(bytes)?,
        Format::JpegXl => jxl_layout(bytes)?,
        Format::Avif => {
            let mut frames = crate::avif::read(bytes)?;
            match frames.pop() {
                Some((img, _)) if frames.is_empty() => single(img, true, (72.0, false)),
                last => {
                    frames.extend(last);
                    animation("AVIF", frames, (72.0, false))
                }
            }
        }
        Format::Ico => return Ok(open_icon(crate::icon::pictures(bytes)?, name)),
        Format::Photoshop | Format::Illustrator | Format::FreeHand => {
            return Err(Error::Unsupported(format!(
                "{} files can't be opened yet (it's on the roadmap)",
                format.name()
            )));
        }
    };
    let mut doc = build(layout, name);
    doc.export = export_settings_for(format, bytes, &doc);
    Ok(doc)
}

/// An icon's sizes as a document: the largest first, and if there are several each on its own
/// page, named by its size. It exports as an icon of the sizes it has (the largest as the full one).
fn open_icon(pictures: Vec<RgbaImage>, name: Option<String>) -> Document {
    use firecraft_doc::{ExportFormat, ExportSettings, Page, export::ICO_SIZES};
    let mut export = ExportSettings { format: ExportFormat::Ico, ico_sizes: 0, ..ExportSettings::default() };
    export.set_ico_full(true);
    for img in &pictures {
        if img.width() == img.height() && ICO_SIZES.contains(&img.width()) {
            export.set_ico_size(img.width(), true);
        }
    }
    let mut pages = pictures.into_iter().map(|img| {
        let title = format!("{} x {}", img.width(), img.height());
        let mut doc = build(single(img, true, (72.0, false)), None);
        doc.export = export.clone();
        (title, doc)
    });
    let (title, mut doc) = pages.next().unwrap_or_else(|| (String::new(), Document::new(1, 1, 72.0, None)));
    doc.path = name;
    for (i, (title, page)) in pages.enumerate() {
        let content = Some(page.page_content());
        crate::add_page(&mut doc, i + 1, Page { content, ..Page::new(title) });
    }
    if let Some(first) = doc.pages.as_mut().and_then(|p| std::sync::Arc::make_mut(p).list.first_mut()) {
        first.name = title;
    }
    doc
}

/// The export settings an opened image starts with, as Fireworks MX chooses them (measured with
/// `dom.exportOptions`): a JPEG exports as JPEG at the quality it was saved with; a GIF or PNG 8
/// with its exact palette and its own color count (PP-8.png: 32, win-8.png: 16). FireCraft also
/// keeps their transparency, which Fireworks MX drops (it reports none); with the Exact palette
/// a PNG 8's partly transparent entries stay as they are, so the file exports back unchanged.
/// PNG 24/32, WebP, JPEG XL, AVIF, TIFF and BMP files keep their own format (the last two as in
/// Fireworks MX, measured 2026-12-26: with a palette TIFF 8 or BMP 8, Exact).
fn export_settings_for(format: Format, bytes: &[u8], doc: &Document) -> firecraft_doc::ExportSettings {
    use firecraft_doc::{ExportFormat, ExportSettings, PaletteKind, Transparency};
    let d = ExportSettings::default();
    let clear = |a: bool| if a { Transparency::Alpha } else { Transparency::None };
    match format {
        Format::Jpeg => ExportSettings {
            format: ExportFormat::Jpeg,
            jpeg_quality: jpeg_quality(bytes).map_or(80, crate::export::mx_quality),
            ..d
        },
        Format::Gif => {
            let (colors, transparent) = visible_colors(doc);
            ExportSettings {
                format: if doc.frames.len() > 1 {
                    ExportFormat::AnimatedGif
                } else {
                    ExportFormat::Gif
                },
                palette: PaletteKind::Exact,
                // Counted like a palette: the transparent entry too.
                colors: (colors + usize::from(transparent)).clamp(2, 256) as u16,
                transparency: clear(transparent),
                ..d
            }
        }
        Format::Png => match png_palette(bytes) {
            Some((entries, alphas)) => ExportSettings {
                format: ExportFormat::Png8,
                palette: PaletteKind::Exact,
                colors: entries.clamp(2, 256) as u16,
                transparency: clear(alphas.iter().any(|&a| a < 255)),
                ..d
            },
            None => ExportSettings {
                format: match png_color_type(bytes) {
                    Some(png::ColorType::Rgb | png::ColorType::Grayscale) => ExportFormat::Png24,
                    _ => ExportFormat::Png32,
                },
                ..d
            },
        },
        Format::WebP => ExportSettings {
            format: ExportFormat::WebP,
            ..d
        },
        Format::JpegXl => ExportSettings {
            format: ExportFormat::JpegXl,
            ..d
        },
        Format::Avif => ExportSettings {
            format: ExportFormat::Avif,
            ..d
        },
        Format::Tiff | Format::Bmp => {
            use tiff::ColorType::{GrayA, RGBA};
            let color = tiff::decoder::Decoder::new(Cursor::new(bytes)).and_then(|mut t| t.colortype());
            let format = match format {
                Format::Bmp if bmp_bits(bytes).is_some_and(|b| b <= 8) => ExportFormat::Bmp8,
                Format::Bmp => ExportFormat::Bmp24,
                _ if palette_tag(bytes).is_some() => ExportFormat::Tiff8,
                _ => match color {
                    Ok(RGBA(_) | GrayA(_)) => ExportFormat::Tiff32,
                    _ => ExportFormat::Tiff24,
                },
            };
            if format.indexed() {
                let colors = visible_colors(doc).0.clamp(2, 256) as u16;
                ExportSettings { format, palette: PaletteKind::Exact, colors, ..d }
            } else {
                ExportSettings { format, ..d }
            }
        }
        _ => d,
    }
}

/// A BMP's bits per pixel.
fn bmp_bits(bytes: &[u8]) -> Option<u16> {
    // The oldest header, 12 bytes, has 16-bit sizes before it.
    let at = if bytes.get(14..18)? == 12u32.to_le_bytes() { 24 } else { 28 };
    Some(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]))
}

fn png_color_type(bytes: &[u8]) -> Option<png::ColorType> {
    let r = png::Decoder::new(Cursor::new(bytes)).read_info().ok()?;
    Some(r.info().color_type)
}

/// A palette PNG's number of palette entries and their alphas (`tRNS`).
fn png_palette(bytes: &[u8]) -> Option<(usize, Vec<u8>)> {
    let r = png::Decoder::new(Cursor::new(bytes)).read_info().ok()?;
    let info = r.info();
    if info.color_type != png::ColorType::Indexed {
        return None;
    }
    let entries = info.palette.as_ref().map_or(0, |p| p.len() / 3);
    let alphas = info.trns.as_ref().map(|t| t.to_vec()).unwrap_or_default();
    Some((entries, alphas))
}

/// The distinct opaque colors over every frame, and whether any pixel is transparent.
fn visible_colors(doc: &Document) -> (usize, bool) {
    let mut seen = std::collections::HashSet::new();
    let mut transparent = false;
    for f in 0..doc.frames.len().max(1) {
        for p in doc.render(f).pixels() {
            if p.a < 255 {
                transparent = true;
            } else if seen.len() <= 256 {
                seen.insert((p.r, p.g, p.b));
            }
        }
    }
    (seen.len(), transparent)
}

/// A JPEG's quality, estimated from its luminance quantization table against the IJG standard
/// table (the scaling libjpeg's quality setting applies).
pub(crate) fn jpeg_quality(bytes: &[u8]) -> Option<u8> {
    const STD: [u16; 64] = [
        16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14,
        17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92,
        49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
    ];
    // Find the first DQT segment (FFDB) and its table 0.
    let mut at = 2;
    while at + 4 <= bytes.len() {
        if bytes.get(at) != Some(&0xFF) {
            return None;
        }
        let marker = *bytes.get(at + 1)?;
        let len = usize::from(u16::from_be_bytes([*bytes.get(at + 2)?, *bytes.get(at + 3)?]));
        if marker == 0xDB {
            let pq = bytes.get(at + 4)? >> 4;
            let table: Vec<u16> = if pq == 0 {
                bytes.get(at + 5..at + 69)?.iter().map(|&v| u16::from(v)).collect()
            } else {
                bytes
                    .get(at + 5..at + 133)?
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&c| u16::from_be_bytes(c))
                    .collect()
            };
            // Tables are stored in zig-zag order; the standard table above is in natural order.
            const ZIGZAG: [usize; 64] = [
                0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27,
                20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51,
                58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
            ];
            let mut sum = 0f64;
            for (k, &q) in table.iter().enumerate() {
                let std = f64::from(*STD.get(*ZIGZAG.get(k)?)?);
                sum += f64::from(q) * 100.0 / std;
            }
            let scale = sum / 64.0;
            let q = if scale <= 100.0 { (200.0 - scale) / 2.0 } else { 5000.0 / scale };
            return Some(q.round().clamp(1.0, 100.0) as u8);
        }
        if marker == 0xDA {
            return None;
        }
        at += 2 + len;
    }
    None
}

fn build(layout: Layout, name: Option<String>) -> Document {
    let extent_w = layout
        .layers
        .iter()
        .flat_map(|l| &l.2)
        .map(|p| p.x.max(0) as u32 + p.image.width())
        .max()
        .unwrap_or(1);
    let extent_h = layout
        .layers
        .iter()
        .flat_map(|l| &l.2)
        .map(|p| p.y.max(0) as u32 + p.image.height())
        .max()
        .unwrap_or(1);
    let (width, height) = layout.size.unwrap_or((extent_w, extent_h));
    let (res, cm) = layout.resolution;
    let mut doc = Document::new(width, height, res, layout.canvas);
    doc.resolution_cm = cm;
    doc.layers.clear();
    let frames = layout.delays.as_ref().map_or(1, |d| d.len().max(1));
    for (layer_name, shared, pictures) in layout.layers {
        let mut layer = Layer::new(layer_name);
        layer.shared = shared;
        for (frame, p) in pictures.into_iter().enumerate() {
            if let Some(cell) = layer.elements_mut(frame) {
                cell.push(Element::new(ElementKind::Bitmap(Bitmap {
                    x: p.x.into(),
                    y: p.y.into(),
                    image: p.image,
                })));
            }
        }
        if !shared {
            layer.cells.resize_with(frames, Vec::new);
        }
        doc.layers.push(layer);
    }
    doc.layers.push(Layer::web_layer());
    if let Some(delays) = layout.delays {
        doc.frames = delays
            .iter()
            .enumerate()
            .map(|(i, &delay)| Frame {
                name: format!("Frame {}", i + 1),
                delay,
                ..Frame::default()
            })
            .collect();
    }
    // Start on the top normal layer, as with any document Fireworks opens.
    doc.current_layer = doc.layers.len().saturating_sub(2);
    doc.path = name;
    doc
}

/// One still image: a "Background" layer, with an empty "Layer 1" above it for the formats
/// Fireworks MX opens that way (PNG, JPEG; TIFF, Targa and BMP get the Background only).
fn single(image: RgbaImage, layer_1: bool, resolution: (f64, bool)) -> Layout {
    let mut layers = vec![("Background".to_owned(), false, vec![Picture { x: 0, y: 0, image }])];
    if layer_1 {
        layers.push(("Layer 1".to_owned(), false, Vec::new()));
    }
    Layout {
        layers,
        delays: None,
        canvas: None,
        resolution,
        size: None,
    }
}

/// Full-canvas frames of an animation (WebP, JPEG XL, AVIF, animated PNG) on one layer named after the
/// format, as Fireworks MX does with an animated GIF it can't split more cleverly.
fn animation(format: &str, frames: Vec<(RgbaImage, u32)>, resolution: (f64, bool)) -> Layout {
    let delays = frames.iter().map(|f| f.1).collect();
    let pictures = frames
        .into_iter()
        .map(|(image, _)| Picture { x: 0, y: 0, image })
        .collect();
    Layout {
        layers: vec![(format.to_owned(), false, pictures)],
        delays: Some(delays),
        canvas: None,
        resolution,
        size: None,
    }
}

fn to_rgba(img: image::RgbaImage) -> Result<RgbaImage> {
    let (w, h) = img.dimensions();
    RgbaImage::from_rgba_bytes(w, h, img.as_raw()).ok_or_else(|| Error::Decode("bad image dimensions".into()))
}

fn limits() -> image::Limits {
    let mut l = image::Limits::default();
    l.max_alloc = Some(MAX_PIXELS * 4 + (64 << 20));
    l
}

pub(crate) fn check_size(w: u64, h: u64) -> Result<()> {
    if w == 0 || h == 0 {
        Err(Error::Decode("the image is empty".into()))
    } else if w * h > MAX_PIXELS {
        Err(Error::Unsupported(format!("{w} x {h} image is too large")))
    } else {
        Ok(())
    }
}

/// Decode a still image with the `image` crate, turned upright by its EXIF orientation (photos
/// from phones and cameras). Fireworks MX ignored the orientation and showed such photos sideways.
fn decode_with_image(bytes: &[u8], format: image::ImageFormat) -> Result<RgbaImage> {
    use image::ImageDecoder;
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits());
    let mut decoder = reader.into_decoder().map_err(decode_error)?;
    let (w, h) = decoder.dimensions();
    check_size(w.into(), h.into())?;
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(decoder).map_err(decode_error)?;
    img.apply_orientation(orientation);
    to_rgba(img.into_rgba8())
}

fn decode_error(e: image::ImageError) -> Error {
    match e {
        image::ImageError::Unsupported(u) => Error::Unsupported(u.to_string()),
        e => Error::Decode(e.to_string()),
    }
}

/// An animation's frames as full canvases, with their delays in 1/100 s.
fn collect_frames(frames: image::Frames<'_>) -> Result<Vec<(RgbaImage, u32)>> {
    let mut out = Vec::new();
    let mut total = 0u64;
    for frame in frames {
        let frame = frame.map_err(decode_error)?;
        let (num, den) = frame.delay().numer_denom_ms();
        let delay = (f64::from(num) / f64::from(den.max(1)) / 10.0).round() as u32;
        let buffer = frame.into_buffer();
        total += u64::from(buffer.width()) * u64::from(buffer.height());
        if total > MAX_ANIMATION_PIXELS {
            return Err(Error::Unsupported("the animation is too large".into()));
        }
        out.push((to_rgba(buffer)?, delay));
    }
    Ok(out)
}

/// A PNG that isn't a Fireworks PNG: one bitmap, or the frames of an animated PNG.
fn png_layout(bytes: &[u8]) -> Result<Layout> {
    use image::AnimationDecoder;
    let resolution = png_resolution(bytes);
    let decoder = image::codecs::png::PngDecoder::with_limits(Cursor::new(bytes), limits()).map_err(decode_error)?;
    if decoder.is_apng().unwrap_or(false) {
        let frames = collect_frames(decoder.apng().map_err(decode_error)?.into_frames())?;
        if frames.len() > 1 {
            return Ok(animation("PNG", frames, resolution));
        }
    }
    Ok(single(crate::decode_png(bytes)?, true, resolution))
}

fn webp_layout(bytes: &[u8]) -> Result<Layout> {
    use image::AnimationDecoder;
    let decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes)).map_err(decode_error)?;
    if decoder.has_animation() {
        let frames = collect_frames(decoder.into_frames())?;
        if frames.len() > 1 {
            return Ok(animation("WebP", frames, (72.0, false)));
        }
    }
    Ok(single(decode_with_image(bytes, image::ImageFormat::WebP)?, true, (72.0, false)))
}

/// Resolution from a PNG's `pHYs` (Fireworks MX shows it in pixels/cm, the unit PNG stores; see
/// [`resolution_from_ppm`](crate::resolution_from_ppm)).
fn png_resolution(bytes: &[u8]) -> (f64, bool) {
    let dec = png::Decoder::new(Cursor::new(bytes));
    let dims = dec.read_info().ok().and_then(|r| r.info().pixel_dims);
    match dims {
        Some(png::PixelDimensions {
            xppu,
            unit: png::Unit::Meter,
            ..
        }) if xppu > 0 => crate::resolution_from_ppm(xppu),
        _ => (72.0, false),
    }
}

/// Resolution from a JPEG's JFIF header (pixels/inch or pixels/cm).
fn jfif_resolution(bytes: &[u8]) -> (f64, bool) {
    let app0 = bytes.get(2..20).filter(|s| s.starts_with(&[0xFF, 0xE0]) && s.get(4..9) == Some(b"JFIF\0"));
    let Some(s) = app0 else { return (72.0, false) };
    let density = s
        .get(12..14)
        .map_or(0, |d| u16::from_be_bytes([d.first().copied().unwrap_or(0), d.get(1).copied().unwrap_or(0)]));
    match (s.get(11), density) {
        (Some(1), d) if d > 0 => (f64::from(d), false),
        (Some(2), d) if d > 0 => (f64::from(d), true),
        _ => (72.0, false),
    }
}

/// Where a TIFF's first picture says it has a color palette: the position of that value (low byte
/// first or last as the file's others). `None`: it hasn't one.
fn palette_tag(bytes: &[u8]) -> Option<usize> {
    let big = bytes.starts_with(b"MM");
    let u16_at = |i: usize| {
        let b = [*bytes.get(i)?, *bytes.get(i + 1)?];
        Some(if big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) })
    };
    let (hi, lo) = if big { (4, 6) } else { (6, 4) };
    let ifd = (usize::from(u16_at(hi)?) << 16) | usize::from(u16_at(lo)?);
    let photometric = (0..usize::from(u16_at(ifd)?))
        .map(|i| ifd + 2 + 12 * i)
        .find(|&at| u16_at(at) == Some(262))?;
    let value = photometric + 8;
    (u16_at(value) == Some(3)).then_some(if big { value + 1 } else { value })
}

/// A TIFF's bytes for the TIFF reader, which refuses one with a color palette: its indices are
/// stored as a gray TIFF's levels are, so it is passed off as one ([`palette_tiff`] colors it).
fn readable_tiff(bytes: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    let Some(at) = palette_tag(bytes) else { return bytes.into() };
    let mut gray = bytes.to_vec();
    if let Some(v) = gray.get_mut(at) {
        *v = 1;
    }
    gray.into()
}

/// A TIFF with a color palette; `None` for any other TIFF.
fn palette_tiff(bytes: &[u8]) -> Result<Option<RgbaImage>> {
    use tiff::decoder::{Decoder, DecodingResult};
    let err = |e: tiff::TiffError| Error::Decode(e.to_string());
    if palette_tag(bytes).is_none() {
        return Ok(None);
    }
    let mut dec = Decoder::new(Cursor::new(readable_tiff(bytes))).map_err(err)?;
    let bits = match dec.colortype().map_err(err)? {
        tiff::ColorType::Gray(bits @ (1 | 2 | 4 | 8)) => bits,
        other => return Err(Error::Unsupported(format!("a palette TIFF of the kind {other:?}"))),
    };
    let (w, h) = dec.dimensions().map_err(err)?;
    check_size(w.into(), h.into())?;
    let map = dec.get_tag_u16_vec(tiff::tags::Tag::ColorMap).map_err(err)?;
    // 16 bits per color; some old programs wrote 8.
    let shift = if map.iter().all(|&v| v < 256) { 0 } else { 8 };
    let n = map.len() / 3;
    let palette: Vec<Rgba> = (0..n)
        .map(|i| {
            let [r, g, b] = [0, 1, 2].map(|c| map.get(i + c * n).map_or(0, |v| (v >> shift) as u8));
            Rgba::new(r, g, b, 255)
        })
        .collect();
    let DecodingResult::U8(data) = dec.read_image().map_err(err)? else {
        return Err(Error::Decode("TIFF: unexpected palette data".into()));
    };
    // Rows start on a whole byte, the first pixel in the high bits.
    let bits = usize::from(bits);
    let stride = (w as usize * bits).div_ceil(8);
    let pixels = data
        .chunks(stride.max(1))
        .take(h as usize)
        .flat_map(|row| {
            (0..w as usize).map(|x| {
                let v = row.get(x * bits / 8).copied().unwrap_or(0);
                let index = (usize::from(v) >> (8 - bits - x * bits % 8)) & ((1 << bits) - 1);
                palette.get(index).copied().unwrap_or(Rgba::new(0, 0, 0, 255))
            })
        })
        .collect();
    RgbaImage::from_pixels(w, h, pixels)
        .map(Some)
        .ok_or_else(|| Error::Decode("TIFF: the picture is cut short".into()))
}

/// Resolution from a TIFF's XResolution / ResolutionUnit tags.
fn tiff_resolution(bytes: &[u8]) -> (f64, bool) {
    use tiff::tags::Tag;
    let Ok(mut dec) = tiff::decoder::Decoder::new(Cursor::new(readable_tiff(bytes))) else {
        return (72.0, false);
    };
    // (A fraction; `get_tag_f64` only takes a tag stored as a float.)
    let res = match dec.get_tag_u32_vec(Tag::XResolution).ok().as_deref() {
        Some(&[n, d]) if n > 0 && d > 0 => Some(f64::from(n) / f64::from(d)),
        _ => None,
    };
    let unit = dec.find_tag_unsigned::<u16>(Tag::ResolutionUnit).ok().flatten().unwrap_or(2);
    match (res, unit) {
        (Some(r), 2) => (r, false),
        (Some(r), 3) => (r, true),
        _ => (72.0, false),
    }
}

// --- GIF ---------------------------------------------------------------------------------------

struct GifFrame {
    rect: (i32, i32, u32, u32),
    /// The frame's own pixels (transparent where the GIF leaves the previous picture showing).
    image: RgbaImage,
    delay: u32,
    dispose: gif::DisposalMethod,
}

/// Open a GIF the way Fireworks MX does (measured; see docs/behavior/opening-files.md):
///
/// * one frame: a "Layer 1" with the picture;
/// * every frame cleared to the background afterwards: a "GIF" layer with each frame's own
///   picture at its position;
/// * every frame kept, an opaque full first frame and later frames changing only part of the
///   canvas: a shared "Background" layer with the first frame, and a "GIF" layer with each
///   frame's picture over the area the later frames change; the canvas takes the GIF's
///   background colour;
/// * otherwise: a "GIF" layer with each frame as the whole picture shows it.
fn gif_layout(bytes: &[u8]) -> Result<Layout> {
    let mut opts = gif::DecodeOptions::new();
    opts.set_color_output(gif::ColorOutput::RGBA);
    opts.set_memory_limit(gif::MemoryLimit::Bytes(
        std::num::NonZeroU64::new(MAX_PIXELS * 4).unwrap_or(std::num::NonZeroU64::MIN),
    ));
    opts.check_lzw_end_code(false);
    let mut dec = opts.read_info(Cursor::new(bytes)).map_err(|e| Error::Decode(e.to_string()))?;
    let (w, h) = (u32::from(dec.width()), u32::from(dec.height()));
    check_size(w.into(), h.into())?;
    let background = dec.bg_color().and_then(|i| {
        let p = dec.global_palette()?;
        Some(Rgba::new(*p.get(i * 3)?, *p.get(i * 3 + 1)?, *p.get(i * 3 + 2)?, 255))
    });
    let mut frames = Vec::new();
    let mut total = 0u64;
    loop {
        let frame = match dec.read_next_frame() {
            Ok(Some(f)) => f,
            Ok(None) => break,
            // A damaged later frame: keep what was read (as browsers do).
            Err(_) if !frames.is_empty() => break,
            Err(e) => return Err(Error::Decode(e.to_string())),
        };
        let (fw, fh) = (u32::from(frame.width), u32::from(frame.height));
        total += u64::from(fw) * u64::from(fh);
        if total > MAX_ANIMATION_PIXELS {
            return Err(Error::Unsupported("the animation is too large".into()));
        }
        let image = RgbaImage::from_rgba_bytes(fw, fh, &frame.buffer)
            .ok_or_else(|| Error::Decode("GIF frame size mismatch".into()))?;
        frames.push(GifFrame {
            rect: (i32::from(frame.left), i32::from(frame.top), fw, fh),
            image,
            delay: u32::from(frame.delay),
            dispose: frame.dispose,
        });
    }
    if frames.is_empty() {
        return Err(Error::Decode("the GIF has no image".into()));
    }
    Ok(gif_frames_layout(w, h, frames, background))
}

fn gif_frames_layout(w: u32, h: u32, frames: Vec<GifFrame>, background: Option<Rgba>) -> Layout {
    use gif::DisposalMethod as D;
    let delays: Vec<u32> = frames.iter().map(|f| f.delay).collect();
    let layout = |layers, canvas| Layout {
        layers,
        delays: Some(delays.clone()),
        canvas,
        resolution: (72.0, false),
        size: Some((w, h)),
    };
    if frames.len() == 1 {
        let pictures = frames.into_iter().map(|f| own_picture(w, h, f)).collect();
        return layout(vec![("Layer 1".to_owned(), false, pictures)], None);
    }
    if frames.iter().all(|f| f.dispose == D::Background) {
        let pictures = frames.into_iter().map(|f| own_picture(w, h, f)).collect();
        return layout(vec![("GIF".to_owned(), false, pictures)], None);
    }
    let composites = composite_gif(w, h, &frames);
    let kept = frames.iter().all(|f| matches!(f.dispose, D::Keep | D::Any));
    let first_full = frames.first().is_some_and(|f| {
        f.rect == (0, 0, w, h) && f.image.pixels().iter().all(|p| p.a == 255)
    });
    // The area the later frames change (the box around their rectangles).
    let mut area: Option<(i32, i32, i32, i32)> = None;
    for f in frames.iter().skip(1) {
        let (x, y, fw, fh) = clip_rect(f.rect, w, h);
        if fw == 0 || fh == 0 {
            continue;
        }
        let r = (x, y, x + fw as i32, y + fh as i32);
        area = Some(area.map_or(r, |a| (a.0.min(r.0), a.1.min(r.1), a.2.max(r.2), a.3.max(r.3))));
    }
    // Fireworks MX makes a Background layer only when the later frames change part of the
    // canvas: when they cover all of it (tubes.gif, every frame 500x500) there is just "GIF".
    let partial = area != Some((0, 0, w as i32, h as i32));
    if kept && first_full && partial {
        let mut composites = composites.into_iter();
        let first = composites.next().unwrap_or_else(|| RgbaImage::new(w, h, Rgba::TRANSPARENT));
        let mut layers = Vec::new();
        let changes = area.map(|(x0, y0, x1, y1)| {
            std::iter::once(&first)
                .chain(composites.as_slice())
                .map(|c| Picture {
                    x: x0,
                    y: y0,
                    image: crop(c, x0, y0, (x1 - x0) as u32, (y1 - y0) as u32),
                })
                .collect::<Vec<_>>()
        });
        layers.push((
            "Background".to_owned(),
            true,
            vec![Picture {
                x: 0,
                y: 0,
                image: first.clone(),
            }],
        ));
        layers.push(("GIF".to_owned(), false, changes.unwrap_or_default()));
        return layout(layers, Some(background.unwrap_or(Rgba::new(255, 255, 255, 255))));
    }
    // The first frame keeps its own picture and position (anim2.gif: 167x221 at 5,4 on a 495x228
    // screen); the later ones are whole pictures.
    let mut pictures: Vec<Picture> = frames.into_iter().take(1).map(|f| own_picture(w, h, f)).collect();
    pictures.extend(composites.into_iter().skip(1).map(|image| Picture { x: 0, y: 0, image }));
    layout(vec![("GIF".to_owned(), false, pictures)], None)
}

/// A frame's own picture, clipped to the canvas.
fn own_picture(w: u32, h: u32, f: GifFrame) -> Picture {
    let (x, y, cw, ch) = clip_rect(f.rect, w, h);
    let image = if (x, y, cw, ch) == f.rect {
        f.image
    } else {
        crop(&f.image, x - f.rect.0, y - f.rect.1, cw.max(1), ch.max(1))
    };
    Picture { x, y, image }
}

fn clip_rect((x, y, fw, fh): (i32, i32, u32, u32), w: u32, h: u32) -> (i32, i32, u32, u32) {
    let x1 = (x as i64 + fw as i64).min(w as i64);
    let y1 = (y as i64 + fh as i64).min(h as i64);
    let (x0, y0) = (x.max(0) as i64, y.max(0) as i64);
    (x0 as i32, y0 as i32, (x1 - x0).max(0) as u32, (y1 - y0).max(0) as u32)
}

fn crop(src: &RgbaImage, x: i32, y: i32, w: u32, h: u32) -> RgbaImage {
    let mut out = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    out.copy_from(src, -i64::from(x), -i64::from(y));
    out
}

/// Each frame as the GIF shows it: drawn over what the previous frame's disposal left.
fn composite_gif(w: u32, h: u32, frames: &[GifFrame]) -> Vec<RgbaImage> {
    use gif::DisposalMethod as D;
    let mut canvas = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    let mut out = Vec::with_capacity(frames.len());
    for f in frames {
        let saved = (f.dispose == D::Previous).then(|| canvas.clone());
        let (x, y, _, _) = f.rect;
        for (i, p) in f.image.pixels().iter().enumerate() {
            if p.a > 0 {
                let (px, py) = (i as u32 % f.rect.2, i as u32 / f.rect.2.max(1));
                canvas.set(i64::from(x) + i64::from(px), i64::from(y) + i64::from(py), *p);
            }
        }
        out.push(canvas.clone());
        match f.dispose {
            D::Background => {
                let (cx, cy, cw, ch) = clip_rect(f.rect, w, h);
                for yy in cy..cy + ch as i32 {
                    for xx in cx..cx + cw as i32 {
                        canvas.set(xx.into(), yy.into(), Rgba::TRANSPARENT);
                    }
                }
            }
            D::Previous => {
                if let Some(s) = saved {
                    canvas = s;
                }
            }
            D::Keep | D::Any => {}
        }
    }
    out
}

// --- JPEG XL -----------------------------------------------------------------------------------

fn jxl_layout(bytes: &[u8]) -> Result<Layout> {
    let mut frames = jxl_frames(bytes)?;
    match frames.len() {
        0 => Err(Error::Decode("JPEG XL: no image".into())),
        1 => {
            let (img, _) = frames.remove(0);
            Ok(single(img, true, (72.0, false)))
        }
        _ => Ok(animation("JPEG XL", frames, (72.0, false))),
    }
}

/// A JPEG XL file's pictures, with their delays in hundredths of a second.
pub(crate) fn jxl_frames(bytes: &[u8]) -> Result<Vec<(RgbaImage, u32)>> {
    let err = |e: Box<dyn std::error::Error + Send + Sync>| Error::Decode(format!("JPEG XL: {e}"));
    let mut image = jxl_oxide::JxlImage::builder().read(Cursor::new(bytes)).map_err(err)?;
    check_size(image.width().into(), image.height().into())?;
    image.set_cms(jxl_oxide::Moxcms);
    image.request_color_encoding(jxl_oxide::EnumColourEncoding::srgb(
        jxl_oxide::RenderingIntent::Relative,
    ));
    // Seconds per tick, for animation delays.
    let tick = image
        .image_header()
        .metadata
        .animation
        .as_ref()
        .filter(|a| a.tps_numerator > 0)
        .map(|a| f64::from(a.tps_denominator) / f64::from(a.tps_numerator));
    let count = image.num_loaded_keyframes();
    let mut frames = Vec::with_capacity(count);
    let mut total = 0u64;
    for k in 0..count {
        let render = image.render_frame(k).map_err(err)?;
        let mut stream = render.stream();
        let (w, h, ch) = (stream.width(), stream.height(), stream.channels() as usize);
        total += u64::from(w) * u64::from(h);
        if total > MAX_ANIMATION_PIXELS {
            return Err(Error::Unsupported("the image is too large".into()));
        }
        let mut buf = vec![0u8; w as usize * h as usize * ch];
        stream.write_to_buffer(&mut buf);
        let rgba: Vec<u8> = match ch {
            1 => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            2 => buf.as_chunks::<2>().0.iter().flat_map(|&[g, a]| [g, g, g, a]).collect(),
            3 => buf.as_chunks::<3>().0.iter().flat_map(|&[r, g, b]| [r, g, b, 255]).collect(),
            4 => buf,
            n => return Err(Error::Unsupported(format!("JPEG XL with {n} channels"))),
        };
        let img = RgbaImage::from_rgba_bytes(w, h, &rgba)
            .ok_or_else(|| Error::Decode("JPEG XL frame size mismatch".into()))?;
        let delay = tick.map_or(0, |t| (f64::from(render.duration()) * t * 100.0).round() as u32);
        frames.push((img, delay));
    }
    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_signatures_and_extensions() {
        assert_eq!(sniff(b"\xFF\xD8\xFF\xE0", None), Some(Format::Jpeg));
        assert_eq!(sniff(b"GIF89a....", None), Some(Format::Gif));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 ", None), Some(Format::WebP));
        assert_eq!(sniff(b"\xFF\x0A....", None), Some(Format::JpegXl));
        assert_eq!(sniff(b"\0\0\0\x14ftypavif\0\0\0\0avif", None), Some(Format::Avif));
        assert_eq!(sniff(b"8BPS\0\x01", Some("a.psd")), Some(Format::Photoshop));
        assert_eq!(sniff(b"%PDF-1.4", Some("logo.AI")), Some(Format::Illustrator));
        assert_eq!(sniff(b"%PDF-1.4", Some("doc.pdf")), None);
        assert_eq!(sniff(b"FHD3....", Some("art.fh10")), Some(Format::FreeHand));
        assert_eq!(sniff(b"\0\0\x02\0", Some("C:\\x\\pic.TGA")), Some(Format::Tga));
        assert_eq!(sniff(b"\0\0\x02\0", Some("pic.dat")), None);
    }

    #[test]
    fn only_png_documents_save_in_place() {
        assert!(crate::saves_in_place("/a/b/Pic.PNG"));
        assert!(!crate::saves_in_place("/a/b/photo.jpg"));
        assert_eq!(crate::png_name("C:\\x\\photo.final.jpg"), "photo.final.png");
        assert_eq!(crate::png_name("handle://3/anim.gif"), "anim.png");
        assert_eq!(crate::png_name("Untitled-1.png"), "Untitled-1.png");
    }

    #[test]
    fn roadmap_formats_explain_themselves() {
        let e = open_flat(b"8BPS\0\x01\0\0", Some("a.psd".into())).err().map(|e| e.to_string());
        assert!(e.is_some_and(|m| m.contains("Photoshop") && m.contains("roadmap")));
    }

    fn encode(img: &image::RgbaImage, format: image::ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img.clone())
            .to_rgb8()
            .write_to(&mut out, format)
            .unwrap_or_default();
        out.into_inner()
    }

    fn probe() -> image::RgbaImage {
        image::RgbaImage::from_fn(6, 4, |x, y| image::Rgba([x as u8 * 40, y as u8 * 60, 200, 255]))
    }

    /// An icon opens with a page for each size, and exports as one with the same sizes.
    #[test]
    fn opens_an_icons_sizes_as_pages() {
        let mut img = RgbaImage::new(64, 64, Rgba::new(200, 30, 60, 255));
        img.set(0, 0, Rgba::TRANSPARENT);
        let mut doc = build(single(img, true, (72.0, false)), None);
        doc.export.format = firecraft_doc::ExportFormat::Ico;
        for n in [16, 32, 48, 256] {
            doc.export.set_ico_size(n, true);
        }
        let first = crate::export::export(&doc, &doc.export).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(sniff(&first.bytes, None), Some(Format::Ico));
        let mut doc = open_flat(&first.bytes, Some("a.ico".into())).unwrap_or_else(|e| unreachable!("{e}"));
        let names = |d: &Document| d.pages.as_ref().map(|p| p.list.iter().map(|p| p.name.clone()).collect::<Vec<_>>());
        assert_eq!(names(&doc), Some(vec!["64 x 64".into(), "48 x 48".into(), "32 x 32".into(), "16 x 16".into()]));
        assert_eq!((doc.width, doc.export.format), (64, firecraft_doc::ExportFormat::Ico));
        assert_eq!([16, 24, 32, 48, 64, 128, 256].map(|n| doc.export.has_ico_size(n)), [true, false, true, true, true, false, false]);
        assert!(doc.export.ico_full());
        let again = crate::export::export(&doc, &doc.export).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(open_flat(&again.bytes, None).ok().as_ref().and_then(names), names(&doc));
        crate::show_page(&mut doc, 3);
        assert_eq!((doc.width, doc.height), (16, 16));
        assert_eq!(doc.render(0).get(8, 8), Some(Rgba::new(200, 30, 60, 255)));

        // One size: a plain document.
        for n in [16, 32] {
            doc.export.set_ico_size(n, false);
        }
        let one = crate::export::export(&doc, &doc.export).unwrap_or_else(|e| unreachable!("{e}"));
        let one = open_flat(&one.bytes, None).unwrap_or_else(|e| unreachable!("{e}"));
        assert!(one.pages.is_none() && one.width == 16);
        assert!(open_flat(&first.bytes[..40], None).is_err());
    }

    /// Palette TIFFs, written by ImageMagick: 2 bits, uncompressed; 4 bits, big-endian, Deflate.
    #[test]
    fn opens_palette_tiffs_of_any_depth() {
        for (bytes, last) in [
            (&include_bytes!("../testdata/palette2.tif")[..], [(170, 0, 0), (85, 0, 85), (0, 0, 170)]),
            (&include_bytes!("../testdata/palette4_be.tif")[..], [(255, 0, 0), (119, 0, 119), (0, 0, 255)]),
        ] {
            let doc = open_flat(bytes, None).unwrap_or_else(|e| unreachable!("{e}"));
            assert_eq!((doc.width, doc.height), (13, 9));
            assert_eq!(doc.export.format, firecraft_doc::ExportFormat::Tiff8);
            let img = doc.render(0);
            assert_eq!([img.get(12, 0), img.get(12, 4), img.get(12, 8)], last.map(|(r, g, b)| Some(Rgba::new(r, g, b, 255))));
        }
    }

    #[test]
    fn opens_still_formats_like_fireworks() {
        for (format, layers) in [
            (image::ImageFormat::Bmp, vec!["Background", "Web Layer"]),
            (image::ImageFormat::Tiff, vec!["Background", "Web Layer"]),
            (image::ImageFormat::Jpeg, vec!["Background", "Layer 1", "Web Layer"]),
        ] {
            let bytes = encode(&probe(), format);
            let doc = open_flat(&bytes, Some("x".into())).unwrap_or_else(|e| unreachable!("{format:?}: {e}"));
            assert_eq!((doc.width, doc.height), (6, 4), "{format:?}");
            let names: Vec<&str> = doc.layers.iter().map(|l| l.name.as_str()).collect();
            assert_eq!(names, layers, "{format:?}");
            assert_eq!(doc.current_layer, layers.len() - 2);
            let px = doc.render(0).get(5, 3);
            if format != image::ImageFormat::Jpeg {
                assert_eq!(px, Some(Rgba::new(200, 180, 200, 255)), "{format:?}");
            }
        }
    }

    // --- JPEG XL ---

    /// 6x4 lossless JPEG XL codestream (testdata/README.md).
    const JXL_6X4: &[u8] = include_bytes!("../testdata/6x4.jxl");
    /// An Exif box's payload: TIFF header offset 0, then a TIFF whose one tag is Orientation = 6
    /// ("rotate 90 degrees clockwise").
    const EXIF_ROTATE_90: [u8; 30] = [
        0, 0, 0, 0, b'M', b'M', 0, 0x2a, 0, 0, 0, 8, 0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0,
        0, 0, 0, 0,
    ];
    /// `EXIF_ROTATE_90` Brotli-compressed (Python's brotli module, quality 11).
    const EXIF_ROTATE_90_BROTLI: [u8; 29] = [
        0x1b, 0x1d, 0x00, 0xf8, 0x8f, 0xd4, 0x51, 0x8d, 0xcb, 0xdd, 0x10, 0x37, 0xb6, 0x23, 0x88,
        0xd9, 0xda, 0x1f, 0x2a, 0x31, 0x51, 0x20, 0x70, 0x68, 0xe1, 0x24, 0x6f, 0x10, 0x0b,
    ];

    /// A JPEG XL container: signature and `ftyp` boxes, then `boxes` (type, payload).
    fn jxl_container(boxes: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut out = b"\0\0\0\x0cJXL \r\n\x87\n\0\0\0\x14ftypjxl \0\0\0\0jxl ".to_vec();
        for (ty, payload) in boxes {
            out.extend_from_slice(&(8 + payload.len() as u32).to_be_bytes());
            out.extend_from_slice(*ty);
            out.extend_from_slice(payload);
        }
        out
    }

    /// A `brob` box's payload: Brotli-compressed contents of a box of type `ty`.
    fn brob(ty: &[u8; 4], compressed: &[u8]) -> Vec<u8> {
        [ty.as_slice(), compressed].concat()
    }

    fn assert_jxl_6x4(bytes: &[u8], what: &str) {
        let doc = open_flat(bytes, Some("x.jxl".into())).unwrap_or_else(|e| unreachable!("{what}: {e}"));
        assert_eq!((doc.width, doc.height), (6, 4), "{what}");
        let img = doc.render(0);
        assert_eq!(img.get(0, 0), Some(Rgba::new(0, 0, 255, 255)), "{what}");
        assert_eq!(img.get(5, 3), Some(Rgba::new(200, 180, 125, 255)), "{what}");
    }

    #[test]
    fn opens_jpeg_xl_codestreams_and_containers() {
        assert_jxl_6x4(JXL_6X4, "codestream");
        assert_jxl_6x4(&jxl_container(&[(b"jxlc", JXL_6X4)]), "container");
    }

    #[test]
    fn jpeg_xl_brotli_compressed_exif_decodes_but_does_not_turn_the_picture() {
        let bytes = jxl_container(&[
            (b"brob", &brob(b"Exif", &EXIF_ROTATE_90_BROTLI)),
            (b"jxlc", JXL_6X4),
        ]);
        // The Brotli decoder (brotli-decompressor, via jxl-oxide) gives back the Exif exactly.
        let image = jxl_oxide::JxlImage::builder()
            .read(Cursor::new(&bytes))
            .unwrap_or_else(|e| unreachable!("{e}"));
        let exif = image.aux_boxes().first_exif().unwrap_or_else(|e| unreachable!("{e}"));
        assert!(exif.has_data());
        assert_eq!(exif.unwrap().payload(), EXIF_ROTATE_90.get(4..).unwrap_or_default());
        // The picture's orientation is the codestream header's (upright here), not the Exif's.
        assert_jxl_6x4(&bytes, "Brotli-compressed Exif");
    }

    #[test]
    fn damaged_jpeg_xl_metadata_is_an_error_not_a_crash() {
        let mut flipped = EXIF_ROTATE_90_BROTLI;
        for b in flipped.iter_mut().skip(2) {
            *b ^= 0x5a;
        }
        let truncated = EXIF_ROTATE_90_BROTLI.get(..12).unwrap_or_default();
        let garbage = [0xffu8; 64];
        for (what, ty, payload) in [
            ("flipped Brotli Exif", b"brob", brob(b"Exif", &flipped)),
            ("truncated Brotli Exif", b"brob", brob(b"Exif", truncated)),
            ("garbage Brotli XML", b"brob", brob(b"xml ", &garbage)),
            ("garbage JPEG reconstruction data", b"jbrd", garbage.to_vec()),
        ] {
            for bytes in [
                jxl_container(&[(ty, &payload), (b"jxlc", JXL_6X4)]),
                jxl_container(&[(b"jxlc", JXL_6X4), (ty, &payload)]),
            ] {
                // Either outcome is fine; panicking (or hanging) is not.
                match open_flat(&bytes, Some("x.jxl".into())) {
                    Ok(doc) => assert_eq!((doc.width, doc.height), (6, 4), "{what}"),
                    Err(e) => assert!(e.to_string().contains("JPEG XL"), "{what}: {e}"),
                }
            }
        }
    }

    #[test]
    fn jpeg_quality_is_estimated_from_its_tables() {
        for q in [30u8, 50, 75, 86, 95] {
            let mut out = Vec::new();
            let enc = jpeg_encoder::Encoder::new(&mut out, q);
            enc.encode(&[200u8; 8 * 8 * 3], 8, 8, jpeg_encoder::ColorType::Rgb)
                .unwrap_or_else(|e| unreachable!("{e}"));
            assert_eq!(jpeg_quality(&out), Some(q));
        }
    }

    #[test]
    fn jfif_density_is_the_resolution() {
        let mut bytes = encode(&probe(), image::ImageFormat::Jpeg);
        // Patch the JFIF header to 300 dpi.
        if let Some(s) = bytes.get_mut(13..18) {
            s.copy_from_slice(&[1, 1, 44, 1, 44]);
        }
        assert_eq!(jfif_resolution(&bytes), (300.0, false));
    }

    #[test]
    fn png_resolution_is_whole_where_it_can_be() {
        for (ppm, resolution) in [(5905, (150.0, false)), (7559, (192.0, false)), (3000, (30.0, true))] {
            let mut out = Vec::new();
            let mut enc = png::Encoder::new(&mut out, 1, 1);
            enc.set_color(png::ColorType::Rgba);
            enc.set_pixel_dims(Some(png::PixelDimensions {
                xppu: ppm,
                yppu: ppm,
                unit: png::Unit::Meter,
            }));
            if let Ok(mut w) = enc.write_header() {
                w.write_image_data(&[1, 2, 3, 255]).unwrap_or_default();
            }
            let doc = open_flat(&out, None).unwrap_or_else(|e| unreachable!("{e}"));
            assert_eq!((doc.resolution, doc.resolution_cm), resolution, "{ppm} px/m");
            // Saved, the picture says what it said.
            assert_eq!(crate::png_ppm((doc.resolution, doc.resolution_cm)), ppm);
        }
    }

    fn frame(rect: (i32, i32, u32, u32), color: Rgba, dispose: gif::DisposalMethod) -> GifFrame {
        GifFrame {
            rect,
            image: RgbaImage::new(rect.2, rect.3, color),
            delay: 50,
            dispose,
        }
    }

    const RED: Rgba = Rgba::new(255, 0, 0, 255);
    const BLUE: Rgba = Rgba::new(0, 0, 255, 255);
    const GREEN: Rgba = Rgba::new(0, 255, 0, 255);

    #[test]
    fn kept_gif_frames_split_into_background_and_changes() {
        use gif::DisposalMethod as D;
        let frames = vec![
            frame((0, 0, 60, 40), RED, D::Keep),
            frame((30, 20, 20, 10), BLUE, D::Keep),
            frame((5, 25, 10, 10), GREEN, D::Keep),
        ];
        let doc = build(gif_frames_layout(60, 40, frames, None), None);
        let names: Vec<&str> = doc.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Background", "GIF", "Web Layer"]);
        assert!(doc.layers[0].shared);
        assert_eq!(doc.frames.len(), 3);
        for f in 0..3 {
            let b = doc.layers[1].elements(f).first().and_then(|e| e.bounds());
            assert_eq!(b, Some((5.0, 20.0, 45.0, 15.0)), "frame {f}");
        }
        assert_eq!(doc.canvas, Some(Rgba::new(255, 255, 255, 255)));
        // Frame 3 still shows frame 2's blue (kept) and its own green.
        let r = doc.render(2);
        assert_eq!(r.get(35, 22), Some(BLUE));
        assert_eq!(r.get(6, 26), Some(GREEN));
        assert_eq!(doc.render(1).get(6, 26), Some(RED));
    }

    #[test]
    fn kept_gif_frames_covering_the_canvas_have_no_background_layer() {
        // Fireworks MX (tubes.gif, every frame 500x500; and a probe whose second frame covers
        // the canvas and third is a patch): only a "GIF" layer, whole pictures, transparent
        // canvas.
        use gif::DisposalMethod as D;
        let frames = vec![
            frame((0, 0, 60, 40), RED, D::Keep),
            frame((0, 0, 60, 40), BLUE, D::Keep),
            frame((5, 5, 10, 10), GREEN, D::Keep),
        ];
        let doc = build(gif_frames_layout(60, 40, frames, None), None);
        let names: Vec<&str> = doc.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["GIF", "Web Layer"]);
        assert_eq!(doc.canvas, None);
        for f in 0..3 {
            let b = doc.layers[0].elements(f).first().and_then(|e| e.bounds());
            assert_eq!(b, Some((0.0, 0.0, 60.0, 40.0)), "frame {f}");
        }
        let r = doc.render(2);
        assert_eq!((r.get(6, 6), r.get(30, 30)), (Some(GREEN), Some(BLUE)));
    }

    #[test]
    fn cleared_gif_frames_keep_their_own_pictures() {
        use gif::DisposalMethod as D;
        let frames = vec![
            frame((0, 0, 60, 40), RED, D::Background),
            frame((30, 20, 20, 10), BLUE, D::Background),
        ];
        let doc = build(gif_frames_layout(60, 40, frames, None), None);
        let names: Vec<&str> = doc.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["GIF", "Web Layer"]);
        let b = doc.layers[0].elements(1).first().and_then(|e| e.bounds());
        assert_eq!(b, Some((30.0, 20.0, 20.0, 10.0)));
        assert_eq!(doc.canvas, None);
        assert_eq!(doc.frames.iter().map(|f| f.delay).collect::<Vec<_>>(), [50, 50]);
    }

    #[test]
    fn growing_gif_keeps_its_first_frame_and_composites_the_rest() {
        use gif::DisposalMethod as D;
        // anim2.gif's shape: frames grow from the left on a larger screen; the last is cleared.
        let frames = vec![
            frame((5, 4, 167, 221), RED, D::Keep),
            frame((5, 4, 239, 221), BLUE, D::Keep),
            frame((5, 4, 489, 221), GREEN, D::Background),
        ];
        let doc = build(gif_frames_layout(495, 228, frames, None), None);
        assert_eq!((doc.width, doc.height), (495, 228));
        let bounds = |f| doc.layers[0].elements(f).first().and_then(|e| e.bounds());
        assert_eq!(bounds(0), Some((5.0, 4.0, 167.0, 221.0)));
        assert_eq!(bounds(1), Some((0.0, 0.0, 495.0, 228.0)));
        assert_eq!(doc.render(1).get(4, 4), Some(Rgba::TRANSPARENT));
    }

    #[test]
    fn restored_gif_frames_become_whole_pictures() {
        use gif::DisposalMethod as D;
        let frames = vec![
            frame((0, 0, 60, 40), RED, D::Any),
            frame((30, 20, 20, 10), BLUE, D::Previous),
            frame((5, 25, 10, 10), GREEN, D::Any),
        ];
        let doc = build(gif_frames_layout(60, 40, frames, None), None);
        assert_eq!(doc.layers.len(), 2);
        let r = doc.render(2);
        // Frame 2's blue was restored away before frame 3.
        assert_eq!(r.get(35, 22), Some(RED));
        assert_eq!(r.get(6, 26), Some(GREEN));
    }
}
