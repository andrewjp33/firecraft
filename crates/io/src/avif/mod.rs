//! AVIF: reading (stills, tiled ones, transparency, image sequences) with `rav1d`, the Rust port
//! of dav1d, and writing with `ravif`, which uses the `rav1e` encoder.
//!
//! The reader is adapted from FirePixel's `crates/fp-io/src/avif_in.rs` (Apache-2.0); color
//! management is FireCraft's.

mod container;
#[cfg(not(target_arch = "wasm32"))]
mod watched;

use std::panic::{AssertUnwindSafe, catch_unwind};

use container::{Coding, Property, Stills};
use firecraft_raster::RgbaImage;
use rav1d::{Decoder, PixelLayout, PlanarImageComponent, Rav1dError, Settings};

use crate::export::ExportStep;
use crate::formats::{MAX_ANIMATION_PIXELS, MAX_PIXELS, check_size};
use crate::{Error, Result};

pub(crate) use container::is_avif;

type Pixel = [u8; 4];

fn corrupt(what: &str) -> Error {
    Error::Decode(format!("AVIF: {what}"))
}

/// One plane of values, 8 to 12 bits each.
#[derive(Clone, Debug, Default)]
struct Plane {
    width: usize,
    height: usize,
    values: Vec<u16>,
}

/// A decoded AV1 picture.
#[derive(Clone, Debug)]
struct Picture {
    depth: u32,
    luma: Plane,
    /// Cb and Cr, at full or half size; `None`: gray.
    chroma: Option<[Plane; 2]>,
    coding: Coding,
    full_range: bool,
}

fn picture(p: &rav1d::Picture) -> Result<Picture> {
    let (w, h) = (p.width() as usize, p.height() as usize);
    check_size(w as u64, h as u64)?;
    let depth = p.bits_per_component().map_or(8, |b| b.0 as u32);
    let wide = p.bit_depth() > 8;
    let plane = |c: PlanarImageComponent, width: usize, height: usize| -> Result<Plane> {
        let data = p.plane(c);
        let row_len = width * if wide { 2 } else { 1 };
        let mut values = Vec::with_capacity(width * height);
        for row in data.chunks(p.stride(c) as usize).take(height) {
            let row = row.get(..row_len).ok_or_else(|| corrupt("a row is too short"))?;
            if wide {
                values.extend(row.as_chunks::<2>().0.iter().map(|b| u16::from_ne_bytes(*b)));
            } else {
                values.extend(row.iter().map(|&b| u16::from(b)));
            }
        }
        if values.len() == width * height {
            Ok(Plane { width, height, values })
        } else {
            Err(corrupt("rows are missing"))
        }
    };
    let size = match p.pixel_layout() {
        PixelLayout::I400 => None,
        PixelLayout::I420 => Some((w.div_ceil(2), h.div_ceil(2))),
        PixelLayout::I422 => Some((w.div_ceil(2), h)),
        PixelLayout::I444 => Some((w, h)),
    };
    let chroma = match size {
        Some((cw, ch)) => {
            Some([plane(PlanarImageComponent::U, cw, ch)?, plane(PlanarImageComponent::V, cw, ch)?])
        }
        None => None,
    };
    Ok(Picture {
        depth,
        luma: plane(PlanarImageComponent::Y, w, h)?,
        chroma,
        coding: Coding {
            primaries: p.color_primaries() as u8,
            transfer: p.transfer_characteristic() as u8,
            matrix: p.matrix_coefficients() as u8,
        },
        full_range: matches!(p.color_range(), rav1d::pixel::YUVRange::Full),
    })
}

/// The pictures of AV1 data: a still is one sample, a sequence several. Of a layered still only
/// the last, complete layer is kept.
fn decode_av1(samples: &[&[u8]], still: bool) -> Result<Vec<Picture>> {
    let err = |e: Rav1dError| Error::Decode(format!("AVIF: {e:?}"));
    let run = || -> Result<Vec<Picture>> {
        let mut s = Settings::new();
        // (The browser build has no threads and says so.)
        s.set_n_threads(std::thread::available_parallelism().map_or(1, |n| n.get().min(8) as u32));
        s.set_max_frame_delay(1);
        s.set_all_layers(!still);
        s.set_frame_size_limit(MAX_PIXELS as u32);
        let mut decoder = Decoder::with_settings(&s).map_err(err)?;
        let mut out: Vec<Picture> = Vec::new();
        let mut total = 0;
        let mut take = |decoder: &mut Decoder, out: &mut Vec<Picture>| -> Result<bool> {
            match decoder.get_picture() {
                Ok(p) => {
                    total += u64::from(p.width()) * u64::from(p.height());
                    if total > MAX_ANIMATION_PIXELS {
                        return Err(Error::Unsupported("the image is too large".into()));
                    }
                    if still {
                        out.clear();
                    }
                    out.push(picture(&p)?);
                    Ok(true)
                }
                Err(Rav1dError::TryAgain) => Ok(false),
                Err(e) => Err(err(e)),
            }
        };
        for sample in samples {
            let mut sent = decoder.send_data(sample.to_vec().into_boxed_slice(), None, None, None);
            while let Err(e) = sent {
                // Full: a picture has to be taken out first.
                if e != Rav1dError::TryAgain {
                    return Err(err(e));
                }
                if !take(&mut decoder, &mut out)? {
                    return Err(corrupt("the decoder is stuck"));
                }
                sent = decoder.send_pending_data();
            }
            while take(&mut decoder, &mut out)? {}
        }
        Ok(out)
    };
    // A decoder bug on a broken file shouldn't end the program.
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| Err(corrupt("the decoder failed")))
}

impl Picture {
    /// Zero and range of the luma (`true`) or chroma values.
    fn range(&self, luma: bool) -> (f32, f32) {
        let unit = (1u32 << (self.depth - 8)) as f32;
        let max = ((1u32 << self.depth) - 1) as f32;
        match (self.full_range, luma) {
            (true, true) => (0.0, max),
            (true, false) => (128.0 * unit, max),
            (false, true) => (16.0 * unit, 219.0 * unit),
            (false, false) => (128.0 * unit, 224.0 * unit),
        }
    }

    /// The luma as 8-bit values (a transparency picture).
    fn gray(&self) -> impl Iterator<Item = u8> + '_ {
        let (zero, range) = self.range(true);
        self.luma.values.iter().map(move |&v| to_byte((f32::from(v) - zero) / range))
    }

    /// Opaque pixels, with the color matrix `matrix` (H.273).
    fn rgba(&self, matrix: u8) -> Vec<Pixel> {
        let Some([cb, cr]) = &self.chroma else {
            return self.gray().map(|v| [v, v, v, 255]).collect();
        };
        let (y0, y_range) = self.range(true);
        // (Matrix 0 is RGB: all three planes are like luma.)
        let (c0, c_range) = self.range(matrix == 0);
        let (kr, kb) = match matrix {
            1 => (0.2126, 0.0722),
            4 => (0.30, 0.11),
            7 => (0.212, 0.087),
            9 | 10 => (0.2627, 0.0593),
            // 5, 6, and libavif's choice when the file doesn't say.
            _ => (0.299, 0.114),
        };
        let (w, h) = (self.luma.width, self.luma.height);
        let mut out = Vec::with_capacity(w * h);
        let (mut us, mut vs) = (Vec::new(), Vec::new());
        for (y, row) in self.luma.values.chunks_exact(w).enumerate() {
            cb.row(y, w, h, &mut us);
            cr.row(y, w, h, &mut vs);
            for ((&l, &u), &v) in row.iter().zip(&us).zip(&vs) {
                let l = (f32::from(l) - y0) / y_range;
                let (u, v) = ((u - c0) / c_range, (v - c0) / c_range);
                let (r, g, b) = match matrix {
                    0 => (v, l, u),
                    8 => (l - u + v, l + u, l - u - v),
                    _ => {
                        let r = l + 2.0 * (1.0 - kr) * v;
                        let b = l + 2.0 * (1.0 - kb) * u;
                        (r, (l - kr * r - kb * b) / (1.0 - kr - kb), b)
                    }
                };
                out.push([to_byte(r), to_byte(g), to_byte(b), 255]);
            }
        }
        out
    }
}

fn to_byte(v: f32) -> u8 {
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

impl Plane {
    /// The values for row `y` of a `w` x `h` picture; a smaller plane is scaled up, blending
    /// linearly between its values (each centered on the pixels it stands for).
    fn row(&self, y: usize, w: usize, h: usize, out: &mut Vec<f32>) {
        out.clear();
        let at = |i: usize, small: usize, full: usize| {
            let pos = if small == full { i as f32 } else { ((i as f32 + 0.5) / 2.0 - 0.5).max(0.0) };
            let first = (pos as usize).min(small - 1);
            (first, (first + 1).min(small - 1), pos - first as f32)
        };
        let row = |y: usize| self.values.get(y * self.width..(y + 1) * self.width).unwrap_or(&[]);
        let (y0, y1, fy) = at(y, self.height, h);
        let (upper, lower) = (row(y0), row(y1));
        if self.width == w && fy == 0.0 {
            out.extend(upper.iter().map(|&v| f32::from(v)));
            return;
        }
        let get = |row: &[u16], x: usize| row.get(x).copied().map_or(0.0, f32::from);
        out.extend((0..w).map(|x| {
            let (x0, x1, fx) = at(x, self.width, w);
            let mix = |row| get(row, x0) * (1.0 - fx) + get(row, x1) * fx;
            mix(upper) * (1.0 - fy) + mix(lower) * fy
        }));
    }
}

/// Pixels with their size.
struct Pixels {
    width: usize,
    height: usize,
    data: Vec<Pixel>,
}

impl Pixels {
    fn image(self) -> Result<RgbaImage> {
        check_size(self.width as u64, self.height as u64)?;
        RgbaImage::from_rgba_bytes(self.width as u32, self.height as u32, self.data.as_flattened())
            .ok_or_else(|| corrupt("bad image size"))
    }

    fn rows(&self) -> std::slice::ChunksExact<'_, Pixel> {
        self.data.chunks_exact(self.width.max(1))
    }

    fn crop(self, x: usize, y: usize, width: usize, height: usize) -> Self {
        let data = self.rows().skip(y).take(height).flat_map(|r| r.iter().skip(x).take(width).copied()).collect();
        Self { width, height, data }
    }

    /// A quarter turn counterclockwise.
    fn turn(self) -> Self {
        let data = (0..self.width).rev().flat_map(|x| self.rows().filter_map(move |r| r.get(x).copied())).collect();
        Self { width: self.height, height: self.width, data }
    }

    /// Crops, turns, and mirrors as the file says, in its order.
    fn apply(mut self, props: &[Property]) -> Self {
        for p in props {
            self = match p {
                Property::Crop(c) => {
                    let part = |size: usize, part: f64, offset: f64| {
                        let n = part.round().clamp(1.0, size as f64);
                        let start = ((size as f64 - n) / 2.0 + offset).round().clamp(0.0, size as f64 - n);
                        (start as usize, n as usize)
                    };
                    let (x, w) = part(self.width, c.width, c.x);
                    let (y, h) = part(self.height, c.height, c.y);
                    self.crop(x, y, w, h)
                }
                Property::Rotate(turns) => (0..*turns).fold(self, |s, _| s.turn()),
                Property::Mirror(axis) => {
                    let data = if *axis == 1 {
                        self.rows().flat_map(|r| r.iter().rev().copied()).collect()
                    } else {
                        self.rows().rev().flatten().copied().collect()
                    };
                    Self { data, ..self }
                }
                _ => self,
            };
        }
        self
    }
}

/// Convert to sRGB from the file's color profile, or the color space it names. What can't be
/// converted (an unusable profile; HDR, which would need tone mapping) stays as it is.
fn to_srgb(data: &mut [Pixel], props: &[Property], coding: Coding) {
    use moxcms::{CicpProfile, ColorProfile, Layout, TransformOptions};
    let icc = props.iter().find_map(|p| match p {
        Property::Icc(bytes) => Some(bytes),
        _ => None,
    });
    let profile = match icc {
        Some(bytes) => ColorProfile::new_from_slice(bytes).ok(),
        // BT.709 colors with its curve or sRGB's (many files name the first and mean the second),
        // unknown ones, and HDR curves.
        None if matches!(coding.primaries, 0..=2) && matches!(coding.transfer, 0..=2 | 6 | 13..) => None,
        None if matches!(coding.transfer, 16 | 18) => None,
        None => {
            // (Video's curve is meant as sRGB's with wider colors too.)
            let transfer = if matches!(coding.transfer, 0..=2 | 6 | 14 | 15) { 13 } else { coding.transfer };
            let primaries = if matches!(coding.primaries, 0 | 2) { 1 } else { coding.primaries };
            match (primaries.try_into(), transfer.try_into()) {
                (Ok(color_primaries), Ok(transfer_characteristics)) => {
                    Some(ColorProfile::new_from_cicp(CicpProfile {
                        color_primaries,
                        transfer_characteristics,
                        matrix_coefficients: moxcms::MatrixCoefficients::Identity,
                        full_range: true,
                    }))
                }
                _ => None,
            }
        }
    };
    let Some(profile) = profile else { return };
    let srgb = ColorProfile::new_srgb();
    let Ok(transform) =
        profile.create_transform_8bit(Layout::Rgba, &srgb, Layout::Rgba, TransformOptions::default())
    else {
        return;
    };
    let mut row = Vec::new();
    for pixels in data.chunks_mut(4096) {
        row.clear();
        row.extend_from_slice(pixels.as_flattened());
        if transform.transform(&row, pixels.as_flattened_mut()).is_err() {
            return;
        }
    }
}

/// The color space of an item or track: what the container says, else the AV1 data.
fn coding_of(props: &[Property], picture: Coding) -> Coding {
    let named = props.iter().find_map(|p| match p {
        Property::Coding(c) => Some(*c),
        _ => None,
    });
    let pick = |a: u8, b: u8| if a == 2 { b } else { a };
    named.map_or(picture, |n| Coding {
        primaries: pick(n.primaries, picture.primaries),
        transfer: pick(n.transfer, picture.transfer),
        matrix: pick(n.matrix, picture.matrix),
    })
}

/// The picture of an item, which can be made of tiles.
fn item_pixels(file: &Stills<'_>, id: u32, props: &[Property], alpha: bool) -> Result<(Pixels, Coding)> {
    let one = |id: u32| -> Result<(Pixels, Coding)> {
        let p = decode_av1(&[&file.data(id)?], true)?.pop().ok_or_else(|| corrupt("no image"))?;
        let coding = coding_of(props, p.coding);
        let data = if alpha { p.gray().map(|v| [v; 4]).collect() } else { p.rgba(coding.matrix) };
        Ok((Pixels { width: p.luma.width, height: p.luma.height, data }, coding))
    };
    let kind = file.items.get(&id).map(|i| i.kind).ok_or_else(|| corrupt("no image"))?;
    match &kind {
        b"av01" => one(id),
        b"grid" => {
            let grid = file.grid(id)?;
            check_size(grid.width.into(), grid.height.into())?;
            let tiles = file.refs_from(id, b"dimg");
            if tiles.len() != grid.rows as usize * grid.columns as usize {
                return Err(corrupt("tiles are missing"));
            }
            let (width, height) = (grid.width as usize, grid.height as usize);
            let mut data = vec![[0, 0, 0, 255]; width * height];
            let mut first = None;
            for (k, &tile) in tiles.iter().enumerate() {
                if file.items.get(&tile).is_none_or(|i| &i.kind != b"av01") {
                    return Err(Error::Unsupported("AVIF tiles that aren't AV1".into()));
                }
                let (p, coding) = one(tile)?;
                let (tw, th, _) = *first.get_or_insert((p.width, p.height, coding));
                let (x, y) = (k % grid.columns as usize * tw, k / grid.columns as usize * th);
                for (from, to) in p.rows().take(th).zip(data.chunks_exact_mut(width).skip(y)) {
                    for (a, b) in from.iter().take(tw).zip(to.iter_mut().skip(x)) {
                        *b = *a;
                    }
                }
            }
            let coding = first.map(|f| f.2).ok_or_else(|| corrupt("no image"))?;
            Ok((Pixels { width, height, data }, coding))
        }
        _ => Err(Error::Unsupported("the image in this file isn't AV1".into())),
    }
}

fn still(file: &Stills<'_>) -> Result<RgbaImage> {
    let id = file.primary;
    let props = file.items.get(&id).map(|i| i.props.as_slice()).ok_or_else(|| corrupt("no image"))?;
    let (mut pixels, coding) = item_pixels(file, id, props, false)?;
    if let Some(alpha_id) = file.alpha_of(id) {
        let (alpha, _) = item_pixels(file, alpha_id, &[], true)?;
        if (alpha.width, alpha.height) != (pixels.width, pixels.height) {
            return Err(Error::Unsupported("AVIF with transparency of another size".into()));
        }
        // (Before the color profile, which applies to the real colors.)
        let premultiplied = file.refs_from(id, b"prem").contains(&alpha_id);
        set_alpha(&mut pixels.data, alpha.data.iter().map(|p| p[3]), premultiplied);
    }
    to_srgb(&mut pixels.data, props, coding);
    pixels.apply(props).image()
}

fn set_alpha(data: &mut [Pixel], alpha: impl Iterator<Item = u8>, premultiplied: bool) {
    for ([r, g, b, a], alpha) in data.iter_mut().zip(alpha) {
        *a = alpha;
        if premultiplied && alpha > 0 && alpha < 255 {
            for c in [r, g, b] {
                *c = ((u32::from(*c) * 255 + u32::from(alpha) / 2) / u32::from(alpha)).min(255) as u8;
            }
        }
    }
}

/// An image sequence's frames, with their times in hundredths of a second.
fn sequence(file: &[u8], tracks: &[container::Track]) -> Result<Vec<(RgbaImage, u32)>> {
    let pictures = |t: &container::Track| -> Result<Vec<Picture>> {
        let samples = t.samples.iter().map(|&s| container::sample(file, s)).collect::<Result<Vec<_>>>()?;
        decode_av1(&samples, false)
    };
    let is_color = |t: &&container::Track| &t.codec == b"av01" && (&t.handler == b"pict" || &t.handler == b"vide");
    let Some(color) = tracks.iter().find(is_color) else { return Ok(Vec::new()) };
    let alpha = tracks.iter().find(|t| &t.codec == b"av01" && t.about.contains(&color.id));
    let mut alphas = alpha.map_or(Ok(Vec::new()), pictures)?.into_iter();
    let mut out = Vec::new();
    for (k, p) in pictures(color)?.into_iter().enumerate() {
        let coding = coding_of(&color.color, p.coding);
        let mut pixels = Pixels { width: p.luma.width, height: p.luma.height, data: p.rgba(coding.matrix) };
        if let Some(a) = alphas.next().filter(|a| (a.luma.width, a.luma.height) == (pixels.width, pixels.height)) {
            set_alpha(&mut pixels.data, a.gray(), false);
        }
        to_srgb(&mut pixels.data, &color.color, coding);
        let ticks = color.durations.get(k).copied().unwrap_or(0);
        let delay = f64::from(ticks) * 100.0 / f64::from(color.timescale.max(1));
        out.push((pixels.image()?, delay.round() as u32));
    }
    Ok(out)
}

/// The frames of an AVIF: one for a still, with delay 0.
pub(crate) fn read(file: &[u8]) -> Result<Vec<(RgbaImage, u32)>> {
    let tracks = container::tracks(file)?;
    let stills = Stills::parse(file)?.filter(|s| s.items.contains_key(&s.primary));
    let animated = tracks.iter().any(|t| t.samples.len() > 1);
    match stills {
        Some(s) if !animated => Ok(vec![(still(&s)?, 0)]),
        _ => {
            let frames = sequence(file, &tracks)?;
            if frames.is_empty() { Err(corrupt("no image")) } else { Ok(frames) }
        }
    }
}

/// How hard the encoder tries, 1 (slowest) to 10. 8 is as good as 6 in a little less time; 9 takes
/// half as long, but its pictures are clearly less like the original (measured 2026-12-26).
const SPEED: u8 = 8;

/// The parts a picture is split into, so that they can be encoded at the same time. Fixed, so that the file
/// doesn't depend on how many threads there are (the browser version has none). It still isn't the same
/// everywhere: Windows and Linux files differ a little, probably as their math functions round differently,
/// and the encoder then decides otherwise here and there. Of 16 pairs (4 pictures at 4 qualities, 2027-01-02), 15
/// had other pixels, 2-45% of them, by less than 0.5 levels on average and up to 65 at single ones; sizes were
/// within 0.2%, and both were equally close to the original (within 0.02 dB).
const PARTS: usize = 8;

/// An AVIF file, with `quality` and `alpha_quality` from 0 to 100. `tell` hears how far it is and may
/// stop it with `false` (not in the browser version, whose worker listens to the encoder itself).
///
/// 8 bits per channel: `ravif` advises 10 for quality, but at the highest quality those files were
/// up to 75% larger, and up to about 80 the two were equally close to the picture.
pub(crate) fn write(
    img: &RgbaImage,
    (quality, alpha_quality): (u8, u8),
    tell: &(dyn Fn(ExportStep) -> bool + Sync),
) -> Result<Vec<u8>> {
    let pixels: Vec<ravif::RGBA8> =
        img.pixels().iter().map(|p| ravif::RGBA8::new(p.r, p.g, p.b, p.a)).collect();
    let q = |v: u8| f32::from(v.clamp(1, 100));
    let encoder = ravif::Encoder::new()
        .with_quality(q(quality))
        .with_alpha_quality(q(alpha_quality))
        .with_speed(SPEED)
        .with_bit_depth(ravif::BitDepth::Eight)
        // (None: the threads it is called on, as many as parts.)
        .with_num_threads(if cfg!(target_arch = "wasm32") { Some(PARTS) } else { None });
    let encode = || encoder.encode_rgba(ravif::Img::new(&pixels, img.width() as usize, img.height() as usize));
    #[cfg(target_arch = "wasm32")]
    let made = {
        let _ = tell;
        encode()
    };
    #[cfg(not(target_arch = "wasm32"))]
    let made = watched::run(PARTS, crate::export::AvifProgress::on_threads(img), tell, encode)
        .ok_or_else(|| Error::Unsupported("the export was stopped".into()))?;
    made.map(|f| f.avif_file).map_err(|e| Error::Png(format!("AVIF: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_raster::Rgba;

    fn png() -> RgbaImage {
        let img = image::load_from_memory(include_bytes!("../../testdata/avif/src.png")).map(|i| i.into_rgba8());
        let img = img.unwrap_or_else(|e| unreachable!("{e}"));
        RgbaImage::from_rgba_bytes(img.width(), img.height(), img.as_raw()).unwrap_or_else(|| unreachable!())
    }

    fn one(bytes: &[u8]) -> RgbaImage {
        let mut frames = read(bytes).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(frames.len(), 1);
        frames.remove(0).0
    }

    /// The mean difference of the colors, and of the alphas.
    fn difference(a: &RgbaImage, b: &RgbaImage) -> (f64, f64) {
        assert_eq!((a.width(), a.height()), (b.width(), b.height()));
        let n = a.pixels().len() as f64;
        let sum = |f: fn(&Rgba) -> [u8; 3]| -> f64 {
            let d = |(p, q): (&Rgba, &Rgba)| f(p).iter().zip(f(q)).map(|(&x, y)| f64::from(x.abs_diff(y))).sum::<f64>();
            a.pixels().iter().zip(b.pixels()).map(d).sum::<f64>() / n / 3.0
        };
        (sum(|p| [p.r, p.g, p.b]), sum(|p| [p.a; 3]))
    }

    /// Files of another encoder (testdata/avif/README.md). Colors at half size lose detail at the
    /// picture's hard edges: ffmpeg's decoded pictures are 3.5, 1.9, 3.4, and 0.2 from it.
    #[test]
    fn reads_every_way_of_storing_colors() {
        let files: [(&str, &[u8], f64); 4] = [
            ("4:2:0, video range, BT.709", include_bytes!("../../testdata/avif/420.avif"), 4.0),
            ("4:2:2, 10 bits, BT.601", include_bytes!("../../testdata/avif/422_10.avif"), 2.5),
            ("4:2:0, 12 bits, BT.2020 matrix", include_bytes!("../../testdata/avif/420_12.avif"), 4.0),
            ("RGB", include_bytes!("../../testdata/avif/gbr.avif"), 1.5),
        ];
        for (name, bytes, limit) in files {
            let d = difference(&one(bytes), &png()).0;
            assert!(d < limit, "{name}: {d}");
        }
        let gray = one(include_bytes!("../../testdata/avif/gray.avif"));
        assert!(gray.pixels().iter().all(|p| p.r == p.g && p.g == p.b && p.a == 255));
    }

    #[test]
    fn reads_transparency() {
        let img = one(include_bytes!("../../testdata/avif/alpha.avif"));
        assert!(img.get(48, 30).is_some_and(|p| p.a > 245) && img.get(0, 0).is_some_and(|p| p.a < 10));
        assert!(difference(&img, &png()).0 < 2.0);
    }

    #[test]
    fn reads_animations_with_their_times() {
        let frames = read(include_bytes!("../../testdata/avif/anim.avif")).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(frames.iter().map(|f| f.1).collect::<Vec<_>>(), [20, 20, 20]);
        let colors: Vec<_> = frames.iter().filter_map(|f| f.0.get(30, 20)).collect();
        for (c, want) in colors.iter().zip([[255, 0, 0], [0, 0, 255], [0, 255, 0]]) {
            assert!([c.r, c.g, c.b].iter().zip(want).all(|(a, b)| a.abs_diff(b) < 6), "{c:?} for {want:?}");
        }
    }

    #[test]
    fn converts_wide_colors_to_srgb() {
        let img = one(include_bytes!("../../testdata/avif/p3.avif"));
        // The same numbers mean stronger colors in Display P3: converted, they move apart.
        let plain = png();
        let spread = |i: &RgbaImage| {
            let one = |p: &Rgba| u32::from(p.r.max(p.g).max(p.b)) - u32::from(p.r.min(p.g).min(p.b));
            i.pixels().iter().map(one).sum::<u32>()
        };
        assert!(spread(&img) > spread(&plain));
        assert!(difference(&img, &plain).0 > 2.0);
        // (200, 100, 100) in Display P3 is (215, 93, 97) in sRGB.
        let mut p = [[200, 100, 100, 7]];
        to_srgb(&mut p, &[], Coding { primaries: 12, transfer: 13, matrix: 1 });
        let near = p[0].iter().zip([215u8, 93, 97, 7]).all(|(a, b)| a.abs_diff(b) <= 1);
        assert!(near, "{p:?}");
    }

    #[test]
    fn writes_quality_and_alpha_quality() {
        let mut img = png();
        let w = img.width();
        for (i, p) in img.pixels_mut().iter_mut().enumerate() {
            p.a = (i as u32 % w * 255 / (w - 1)) as u8;
        }
        let file = |q, aq| write(&img, (q, aq), &|_| true).unwrap_or_else(|e| unreachable!("{e}"));
        let (best, coarse, rough) = (file(100, 100), file(30, 100), file(100, 0));
        assert!(coarse.len() < best.len() && rough.len() < best.len());
        let alpha = |f: &[u8]| difference(&one(f), &img).1;
        assert!(alpha(&best) < 0.5 && alpha(&coarse) < 0.5, "{} {}", alpha(&best), alpha(&coarse));
        assert!(alpha(&rough) > alpha(&best));
        // The same file every time: nothing depends on the computer's threads.
        assert_eq!(best, file(100, 100));
    }

    fn boxed(kind: &[u8], parts: &[&[u8]]) -> Vec<u8> {
        let body = parts.concat();
        [&(body.len() as u32 + 8).to_be_bytes(), kind, &body].concat()
    }

    /// The AV1 data of a one-colored picture, cut out of a file.
    fn tile(color: Rgba) -> Vec<u8> {
        let img = RgbaImage::new(64, 64, color);
        let file = write(&img, (90, 100), &|_| true).unwrap_or_else(|e| unreachable!("{e}"));
        let stills = Stills::parse(&file).ok().flatten().unwrap_or_else(|| unreachable!());
        stills.data(stills.primary).unwrap_or_else(|e| unreachable!("{e}"))
    }

    /// Two tiles side by side, the right one cut to 36 pixels, turned as `turn` says.
    fn grid(turn: u8) -> Vec<u8> {
        let tiles = [tile(Rgba::new(255, 0, 0, 255)), tile(Rgba::new(0, 0, 255, 255))];
        let layout = [0, 0, 0, 1, 0, 100, 0, 50];
        let idat = [&layout[..], &tiles[0], &tiles[1]].concat();
        let entry = |id: u8, kind: &[u8]| boxed(b"infe", &[&[2, 0, 0, 0, 0, id, 0, 0], kind, &[0]]);
        let mut iloc = vec![1, 0, 0, 0, 0x44, 0, 0, 3];
        let mut at = 0u32;
        for (id, len) in [(1u8, 8), (2, tiles[0].len()), (3, tiles[1].len())] {
            iloc.extend([0, id, 0, 1, 0, 0, 0, 1]);
            iloc.extend(at.to_be_bytes());
            iloc.extend((len as u32).to_be_bytes());
            at += len as u32;
        }
        let meta = boxed(b"meta", &[
            &[0; 4],
            &boxed(b"pitm", &[&[0, 0, 0, 0, 0, 1]]),
            &boxed(b"iinf", &[&[0, 0, 0, 0, 0, 3], &entry(1, b"grid"), &entry(2, b"av01"), &entry(3, b"av01")]),
            &boxed(b"iloc", &[&iloc]),
            &boxed(b"iref", &[&[0; 4], &boxed(b"dimg", &[&[0, 1, 0, 2, 0, 2, 0, 3]])]),
            &boxed(b"iprp", &[
                &boxed(b"ipco", &[&boxed(b"irot", &[&[turn]])]),
                &boxed(b"ipma", &[&[0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 1, 1]]),
            ]),
            &boxed(b"idat", &[&idat]),
        ]);
        [boxed(b"ftyp", &[b"avif\0\0\0\0avifmif1"]), meta].concat()
    }

    #[test]
    fn joins_tiles_and_turns_the_picture() {
        let red = |p: Option<Rgba>| p.is_some_and(|p| p.r > 240 && p.b < 15);
        let blue = |p: Option<Rgba>| p.is_some_and(|p| p.b > 240 && p.r < 15);
        let img = one(&grid(0));
        assert_eq!((img.width(), img.height()), (100, 50));
        assert!(red(img.get(60, 49)) && blue(img.get(67, 0)));
        // A quarter turn counterclockwise: the right side comes to the top.
        let img = one(&grid(1));
        assert_eq!((img.width(), img.height()), (50, 100));
        assert!(blue(img.get(0, 0)) && red(img.get(49, 99)));
    }

    #[test]
    fn crops_and_mirrors() {
        let pixels = || Pixels { width: 3, height: 2, data: (1..=6).map(|v| [v; 4]).collect() };
        let values = |p: Pixels| p.data.iter().map(|p| p[0]).collect::<Vec<_>>();
        assert_eq!(values(pixels().apply(&[Property::Mirror(1)])), [3, 2, 1, 6, 5, 4]);
        assert_eq!(values(pixels().apply(&[Property::Mirror(0)])), [4, 5, 6, 1, 2, 3]);
        assert_eq!(values(pixels().apply(&[Property::Rotate(1)])), [3, 6, 2, 5, 1, 4]);
        let crop = container::CleanAperture { width: 1.0, height: 2.0, x: 1.0, y: 0.0 };
        assert_eq!(values(pixels().apply(&[Property::Crop(crop)])), [3, 6]);
    }

    #[test]
    fn premultiplied_colors_are_converted_back() {
        let mut p = [[50, 100, 0, 255], [9, 9, 9, 255]];
        set_alpha(&mut p, [128, 0].into_iter(), true);
        assert_eq!(p, [[100, 199, 0, 128], [9, 9, 9, 0]]);
    }

    #[test]
    fn damaged_files_are_errors_not_crashes() {
        let file: &[u8] = include_bytes!("../../testdata/avif/alpha.avif");
        for cut in (0..file.len()).step_by(37) {
            let _ = read(file.get(..cut).unwrap_or(file));
        }
        for at in (0..file.len()).step_by(7) {
            let mut bad = file.to_vec();
            for b in bad.iter_mut().skip(at).take(1) {
                *b ^= 0xFF;
            }
            let _ = read(&bad);
        }
        assert!(read(b"\0\0\0\x14ftypavif\0\0\0\0avif").is_err());
    }
}
