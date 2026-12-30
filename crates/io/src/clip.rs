//! Clipboard data shared with Fireworks MX.
//!
//! Fireworks MX copies objects to the system clipboard as a format named "PNG" (on Linux under
//! Wine: the X11 target `image/png`) holding a complete Fireworks PNG: a document cropped to
//! the copied objects, whose root origin (`XLCf`/`YLCf`) is their original top-left. It pastes
//! the same format back as editable objects (checked with Fireworks MX: paths, names and
//! effects survive both ways). Other applications see an ordinary PNG of the objects.

use firecraft_doc::{Document, Element, Layer, Symbol};
use firecraft_fwpng::{Node, Tile};

use crate::{Error, Result};

/// A Fireworks PNG holding `elements` (canvas coordinates; bottom first) and the symbols they
/// use, cropped to `bounds` (x, y, w, h) as Fireworks does.
/// `res` is the source document's resolution: Fireworks MX's clipboard PNG carries it
/// (`RESf`/`RSUi`, and `pHYs` by the same rule as its files: 150 ppi gave 150, 0 and 5905).
pub fn clipboard_png(
    elements: &[Element],
    symbols: &[Symbol],
    tiles: &[Tile],
    bounds: (f64, f64, f64, f64),
    res: crate::Resolution,
) -> Result<Vec<u8>> {
    let (x, y, w, h) = bounds;
    // Whole pixels; the tolerance keeps float noise (9.9999999) from adding a pixel.
    const EPS: f64 = 1e-6;
    let (ox, oy) = ((x + EPS).floor(), (y + EPS).floor());
    let (cw, ch) = (
        ((x + w - EPS).ceil() - ox).max(1.0) as u32,
        ((y + h - EPS).ceil() - oy).max(1.0) as u32,
    );
    let mut doc = Document::new(cw, ch, res.0, None);
    doc.resolution_cm = res.1;
    let mut root = crate::write::new_root();
    put(&mut root, Node::float("XLC", ox));
    put(&mut root, Node::float("YLC", oy));
    doc.raw = Some(root);
    doc.symbols = std::sync::Arc::new(symbols.to_vec());
    // The writer keeps the ones the objects refer to.
    doc.raw_tiles = std::sync::Arc::new(tiles.iter().map(|t| (t.id, t.clone())).collect());
    let mut layer = Layer::new("Layer 1");
    layer.cells = vec![
        elements
            .iter()
            .map(|e| {
                let mut e = e.clone();
                e.translate(-ox, -oy);
                e
            })
            .collect(),
    ];
    doc.layers.retain(|l| l.web);
    doc.layers.insert(0, layer);
    crate::save_fireworks_png(&doc)
}

/// The objects in a clipboard PNG from Fireworks (or FireCraft), in canvas coordinates of the
/// document they were copied from (bottom first), with the symbols they use. A plain PNG
/// (from another application) is one bitmap at (0, 0).
pub fn read_clipboard_png(bytes: &[u8]) -> Result<(Vec<Element>, Vec<Symbol>, Vec<Tile>)> {
    let fw = firecraft_fwpng::FwPng::read(bytes)?;
    if !fw.is_fireworks() {
        let img = crate::decode_png(bytes)?;
        let el = Element::new(firecraft_doc::ElementKind::Bitmap(firecraft_doc::Bitmap {
            x: 0,
            y: 0,
            image: img,
        }));
        return Ok((vec![el], Vec::new(), Vec::new()));
    }
    let root = fw
        .tree()?
        .ok_or_else(|| Error::Unsupported("no document tree".into()))?;
    let origin = (
        root.float_of("XLC").unwrap_or(0.0),
        root.float_of("YLC").unwrap_or(0.0),
    );
    let doc = crate::document_from_fireworks(&fw)?;
    let mut out = Vec::new();
    for layer in doc.layers.iter().filter(|l| !l.web) {
        for e in layer.elements(0) {
            let mut e = e.clone();
            e.translate(origin.0, origin.1);
            out.push(e);
        }
    }
    Ok((
        out,
        doc.symbols.to_vec(),
        doc.raw_tiles.values().cloned().collect(),
    ))
}

/// The Fireworks PNG in clipboard HTML: FireCraft in a browser copies objects as their picture
/// (`image/png`) and as HTML holding `<img src="data:image/png;base64,...">` with the whole
/// Fireworks PNG, because browsers decode and re-encode a copied PNG, dropping Fireworks'
/// chunks (checked with Chromium 156 and Firefox 159), while HTML's data URLs come through as
/// written. `None` unless that PNG is a Fireworks document, so a web page's inline pictures
/// don't stand in for the clipboard's picture.
pub fn fireworks_png_in_html(html: &[u8]) -> Option<Vec<u8>> {
    const DATA: &[u8] = b"data:image/png;base64,";
    // UTF-16 HTML (some Linux programs): drop the high bytes of the ASCII it's made of.
    let narrow: Vec<u8>;
    let html = if html.iter().take(64).filter(|&&b| b == 0).count() > 8 {
        narrow = html.iter().copied().filter(|&b| b != 0).collect();
        &narrow[..]
    } else {
        html
    };
    let mut rest = html;
    while let Some(at) = rest.windows(DATA.len()).position(|w| w.eq_ignore_ascii_case(DATA)) {
        rest = rest.get(at + DATA.len()..)?;
        let len = rest
            .iter()
            .position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')))
            .unwrap_or(rest.len());
        let (text, after) = rest.split_at(len);
        if let Some(png) = base64_decode(text)
            && firecraft_fwpng::FwPng::read(&png).is_ok_and(|fw| fw.is_fireworks())
        {
            return Some(png);
        }
        rest = after;
    }
    None
}

/// Standard base64 (padding optional). `None` on a character outside the alphabet.
fn base64_decode(text: &[u8]) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(u32::from(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        }))
    };
    let text = text.strip_suffix(b"==").or_else(|| text.strip_suffix(b"=")).unwrap_or(text);
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    for group in text.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in group.iter().enumerate() {
            n |= value(c)? << (18 - 6 * i);
        }
        out.extend(n.to_be_bytes().into_iter().skip(1).take(group.len().saturating_sub(1)));
    }
    Some(out)
}

/// Where a clipboard Fireworks PNG's picture was copied from: (x, y, w, h), its document's origin
/// (`XLCf`/`YLCf`) and the picture's size. Fireworks MX's picture includes the objects' effects
/// (a drop shadow), so it can be bigger than their paths. `None` for a plain picture.
pub fn clipboard_picture(bytes: &[u8]) -> Option<(f64, f64, f64, f64)> {
    let fw = firecraft_fwpng::FwPng::read(bytes).ok().filter(firecraft_fwpng::FwPng::is_fireworks)?;
    let root = fw.tree().ok()??;
    let (w, h, _) = clipboard_image_info(bytes)?;
    Some((
        root.float_of("XLC").unwrap_or(0.0),
        root.float_of("YLC").unwrap_or(0.0),
        f64::from(w),
        f64::from(h),
    ))
}

/// What a paste brings in.
pub enum Pasted {
    /// Objects from Fireworks (or FireCraft), at their places, with the symbols and tiles they
    /// use.
    Objects(Vec<Element>, Vec<Symbol>, Vec<Tile>),
    /// A picture from another application (a screenshot, a browser image...): Fireworks MX
    /// pastes it as a bitmap object centred on the canvas.
    Image(firecraft_raster::RgbaImage),
}

/// The system clipboard's data: a Fireworks PNG (objects), or a picture as a PNG, a DIB
/// (`CF_DIB`/`CF_DIBV5`), a BMP file, a JPEG or a TIFF.
pub fn read_clipboard(bytes: &[u8]) -> Result<Pasted> {
    if bytes.starts_with(b"\x89PNG") {
        if firecraft_fwpng::FwPng::read(bytes).is_ok_and(|fw| fw.is_fireworks()) {
            let (e, s, t) = read_clipboard_png(bytes)?;
            return Ok(Pasted::Objects(e, s, t));
        }
        return crate::decode_png(bytes).map(Pasted::Image);
    }
    if bytes.starts_with(b"BM") {
        return crate::dib::decode_bmp(bytes).map(Pasted::Image);
    }
    // JPEG, or TIFF (how many Mac applications copy pictures).
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) || bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        return crate::textures::decode_image(bytes).map(Pasted::Image);
    }
    crate::dib::decode_dib(bytes).map(Pasted::Image)
}

/// Where Fireworks MX puts a pasted picture of `size`: centred on `area` (x, y, w, h), the part
/// of the canvas in view (the whole canvas when it all shows), halves rounded away from zero
/// (measured 2026-11-16: 101 x 61 on 300 x 200 at (100, 70), 303 x 203 at (-2, -2), 500 x 400
/// at (-100, -100); the canvas doesn't grow. 2026-11-27: on a 2000 x 1500 canvas in a window
/// showing its top-left 827 x 796, 101 x 61 went to (363, 368)).
pub fn pasted_image_origin(area: (f64, f64, f64, f64), size: (u32, u32)) -> (i64, i64) {
    let c = |at: f64, len: f64, size: u32| (at + (len - f64::from(size)) / 2.0).round() as i64;
    (c(area.0, area.2, size.0), c(area.1, area.3, size.1))
}

/// The size (pixels) and resolution of the picture in clipboard data, as File > New in
/// Fireworks MX starts from it (measured 2026-11-16 by opening File > New with a picture on the
/// clipboard), but for the unit of other programs' pictures:
/// * a Fireworks PNG: its document's resolution and unit (`RESf`, `RSUi`): 2540 Pixels/Inch,
///   28.9899 Pixels/cm, though their `pHYs` say 1000 and 28 px/cm;
/// * another PNG: its `pHYs` as [`resolution_from_ppm`](crate::resolution_from_ppm) reads it
///   (7559 px/m: 192 Pixels/Inch, where Fireworks MX shows 75.59 Pixels/cm); without `pHYs` 72
///   Pixels/Inch (Fireworks MX: the same as 28.34 Pixels/cm).
///
/// A DIB's pixels/metre is taken the same way; other formats give their size at 72 Pixels/Inch.
pub fn clipboard_image_info(bytes: &[u8]) -> Option<(u32, u32, crate::Resolution)> {
    let default = (72.0, false);
    let be = |at: usize| -> Option<u32> { Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?)) };
    let le = |b: &[u8], at: usize| -> Option<u32> { Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?)) };
    let stored = |per_metre: u32| (per_metre > 0).then(|| crate::resolution_from_ppm(per_metre));
    if bytes.starts_with(b"\x89PNG") {
        let (w, h) = (be(16)?, be(20)?);
        if let Ok(fw) = firecraft_fwpng::FwPng::read(bytes)
            && fw.is_fireworks()
            && let Ok(Some(root)) = fw.tree()
            && let Some(res) = root.float_of("RES")
        {
            return Some((w, h, (res, root.int_of("RSU") == Some(1))));
        }
        // pHYs (unit 1 = metre) somewhere before the image data.
        let mut at = 8;
        let mut res = None;
        while let (Some(len), Some(kind)) = (be(at), bytes.get(at + 4..at + 8)) {
            if kind == b"IDAT" {
                break;
            }
            if kind == b"pHYs" && bytes.get(at + 16) == Some(&1) {
                res = be(at + 8).and_then(stored);
            }
            at += 12 + len as usize;
        }
        return Some((w, h, res.unwrap_or(default)));
    }
    let dib = if bytes.starts_with(b"BM") { bytes.get(14..)? } else { bytes };
    if !bytes.starts_with(&[0xff, 0xd8, 0xff]) && le(dib, 0).is_some_and(|n| n >= 40) {
        let (w, h) = (le(dib, 4)? as i32, le(dib, 8)? as i32);
        let res = le(dib, 24).and_then(stored).unwrap_or(default);
        return (w > 0 && h != 0).then_some((w.unsigned_abs(), h.unsigned_abs(), res));
    }
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    Some((w, h, default))
}

/// A copied image file (from a file manager) as pasted objects: a Fireworks PNG's objects
/// (frame 1 of its visible layers) or a flat image's bitmap, placed so the file's canvas is
/// centred on `area` (the part of the canvas in view), as a pasted picture is. Fireworks MX doesn't paste
/// files (Edit > Paste stays disabled with only a file on the clipboard, checked 2026-11-16).
pub fn file_as_paste(
    bytes: &[u8],
    name: &str,
    area: (f64, f64, f64, f64),
) -> Result<(Vec<Element>, Vec<Symbol>, Vec<Tile>)> {
    let doc = crate::open(bytes, Some(name.to_owned()))?;
    let (dx, dy) = pasted_image_origin(area, (doc.width, doc.height));
    let elements: Vec<Element> = doc
        .layers
        .iter()
        .filter(|l| !l.web && l.visible)
        .flat_map(|l| l.elements(0).iter().cloned())
        .map(|mut e| {
            e.translate(dx as f64, dy as f64);
            e
        })
        .collect();
    if elements.is_empty() {
        return Err(Error::Unsupported(format!("{name} has nothing to paste")));
    }
    Ok((elements, doc.symbols.to_vec(), doc.raw_tiles.values().cloned().collect()))
}

fn put(n: &mut Node, child: Node) {
    match n.children.iter_mut().find(|c| c.tag == child.tag) {
        Some(slot) => *slot = child,
        None => n.children.push(child),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_doc::{Bitmap, ElementKind};
    use firecraft_raster::{Rgba, RgbaImage};

    #[test]
    fn round_trips_objects_at_their_place() {
        let mut e = Element::new(ElementKind::Bitmap(Bitmap {
            x: 37,
            y: 12,
            image: RgbaImage::new(5, 4, Rgba::new(1, 2, 3, 255)),
        }));
        e.name = Some("piece".into());
        let png = clipboard_png(std::slice::from_ref(&e), &[], &[], (37.0, 12.0, 5.0, 4.0), (150.0, false)).expect("written");
        let (back, _, _) = read_clipboard_png(&png).expect("read");
        assert_eq!(clipboard_picture(&png), Some((37.0, 12.0, 5.0, 4.0)));
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].name.as_deref(), Some("piece"));
        assert_eq!(back[0].bounds(), Some((37.0, 12.0, 5.0, 4.0)));
        // Other applications see the objects' picture.
        let flat = crate::decode_png(&png).expect("plain png");
        assert_eq!((flat.width(), flat.height()), (5, 4));
        // It carries the document's resolution, as Fireworks MX's does.
        assert_eq!(clipboard_image_info(&png), Some((5, 4, (150.0, false))));
        let doc = crate::open(&png, None).expect("opens");
        assert_eq!((doc.resolution, doc.resolution_cm), (150.0, false));
    }

    fn base64(bytes: &[u8]) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for g in bytes.chunks(3) {
            let n = g.iter().enumerate().fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
            for i in 0..4 {
                out.push(if i <= g.len() { char::from(A[(n >> (18 - 6 * i) & 63) as usize]) } else { '=' });
            }
        }
        out
    }

    #[test]
    fn fireworks_png_from_browser_html() {
        let e = Element::new(ElementKind::Bitmap(Bitmap {
            x: 3,
            y: 4,
            image: RgbaImage::new(7, 5, Rgba::new(9, 8, 7, 200)),
        }));
        let png = clipboard_png(std::slice::from_ref(&e), &[], &[], (3.0, 4.0, 7.0, 5.0), (72.0, false)).expect("written");
        for cut in 0..3 {
            // Every padding length.
            let png = if cut == 0 { png.clone() } else { [&png[..], &vec![0; cut]].concat() };
            assert_eq!(base64_decode(base64(&png).as_bytes()).as_deref(), Some(&png[..]));
        }
        let plain = crate::encode_png(&RgbaImage::new(2, 2, Rgba::new(1, 1, 1, 255)), 72.0).expect("png");
        // As Chromium writes it, after an ordinary inline picture.
        let html = format!(
            r#"<meta charset='utf-8'><img src="data:image/png;base64,{}"><img src="data:image/png;base64,{}">"#,
            base64(&plain),
            base64(&png)
        );
        assert_eq!(fireworks_png_in_html(html.as_bytes()).as_deref(), Some(&png[..]));
        // Windows "HTML Format": a header first.
        let cf = format!("Version:0.9\r\nStartHTML:0000000105\r\n<!--StartFragment-->{html}<!--EndFragment-->");
        assert_eq!(fireworks_png_in_html(cf.as_bytes()).as_deref(), Some(&png[..]));
        // UTF-16.
        let wide: Vec<u8> = html.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(fireworks_png_in_html(&wide).as_deref(), Some(&png[..]));
        // A web page's picture alone isn't objects.
        let page = format!(r#"<img src="data:image/png;base64,{}">"#, base64(&plain));
        assert_eq!(fireworks_png_in_html(page.as_bytes()), None);
        assert_eq!(fireworks_png_in_html(b"<b>text</b>"), None);
    }

    #[test]
    fn picture_size_and_resolution_from_headers() {
        let img = RgbaImage::new(123, 45, Rgba::new(0, 90, 200, 255));
        // A plain PNG: pHYs, as the whole pixels/inch it was made from.
        let png = crate::encode_png(&img, 150.0).expect("png");
        assert_eq!(clipboard_image_info(&png), Some((123, 45, (150.0, false))));
        // A screenshot DIB without a resolution: 72 ppi.
        let mut dib = vec![0u8; 40];
        dib[0] = 40;
        dib[4..8].copy_from_slice(&1920i32.to_le_bytes());
        dib[8..12].copy_from_slice(&1080i32.to_le_bytes());
        assert_eq!(clipboard_image_info(&dib), Some((1920, 1080, (72.0, false))));
        // A top-down DIB's height is negative.
        dib[8..12].copy_from_slice(&(-1080i32).to_le_bytes());
        dib[24..28].copy_from_slice(&3780u32.to_le_bytes());
        assert_eq!(clipboard_image_info(&dib), Some((1920, 1080, (96.0, false))));
        assert_eq!(clipboard_image_info(b"nothing"), None);
    }

    #[test]
    fn a_copied_file_pastes_centred() {
        let img = RgbaImage::new(101, 61, Rgba::new(200, 30, 30, 255));
        let png = crate::encode_png(&img, 72.0).expect("png");
        let (els, _, _) = file_as_paste(&png, "odd.png", (0.0, 0.0, 300.0, 200.0)).expect("pasted");
        assert_eq!(els.len(), 1);
        assert_eq!(els[0].bounds(), Some((100.0, 70.0, 101.0, 61.0)));
        assert!(file_as_paste(b"not a picture", "x.png", (0.0, 0.0, 300.0, 200.0)).is_err());
    }

    #[test]
    fn a_tiff_picture_pastes_as_an_image() {
        // How many Mac applications copy pictures (public.tiff).
        let rgba =
            image::RgbaImage::from_fn(3, 2, |x, y| image::Rgba([x as u8 * 80, y as u8 * 90, 7, 255]));
        let mut tiff = std::io::Cursor::new(Vec::new());
        assert!(rgba.write_to(&mut tiff, image::ImageFormat::Tiff).is_ok());
        let Ok(Pasted::Image(img)) = read_clipboard(tiff.get_ref()) else {
            panic!("a TIFF should paste as a picture");
        };
        assert_eq!((img.width(), img.height()), (3, 2));
        assert_eq!(img.get(2, 1), Some(Rgba::new(160, 90, 7, 255)));
    }
}

#[cfg(test)]
mod nine_tests {
    use firecraft_doc::{Bitmap, Document, Element, ElementKind, Layer, Symbol, SymbolKind};
    use firecraft_raster::{Rgba, RgbaImage};

    #[test]
    fn nine_slice_guides_round_trip_as_fireworks_cs_writes_them() {
        let mut doc = Document::new(200, 100, 72.0, Some(Rgba::WHITE));
        let mut layer = Layer::new("Layer 1");
        layer.cells = vec![vec![Element::new(ElementKind::Bitmap(Bitmap {
            x: -30,
            y: -20,
            image: RgbaImage::new(60, 40, Rgba::new(1, 2, 3, 255)),
        }))]];
        let sym = Symbol {
            id: 0x1234,
            name: "nine".into(),
            kind: SymbolKind::Graphic,
            layers: vec![layer, Layer::web_layer()],
            frames: 1,
            nine: Some((-10.0, 10.0, -7.0, 7.0)),
            retouch: Default::default(),
            raw: None,
        };
        doc.symbols = std::sync::Arc::new(vec![sym]);
        let bytes = crate::save_fireworks_png(&doc).expect("saved");
        let back = crate::open(&bytes, None).expect("opened");
        assert_eq!(
            back.symbols.first().and_then(|s| s.nine),
            Some((-10.0, 10.0, -7.0, 7.0))
        );
        // NGSv right after GDSv, with NGCf top, bottom, left, right.
        let (tree, _) = crate::fireworks_tree(&back);
        let mst = tree
            .child("MSL")
            .and_then(|m| m.child("MST"))
            .expect("symbol node");
        let tags: Vec<String> = mst
            .children
            .iter()
            .map(|c| String::from_utf8_lossy(&c.tag).into_owned())
            .collect();
        let gds = tags.iter().position(|t| t == "GDS").expect("GDS");
        assert_eq!(tags.get(gds + 1).map(String::as_str), Some("NGS"));
        let ngc: Vec<f64> = mst
            .child("NGS")
            .expect("NGS")
            .children
            .iter()
            .filter(|c| c.is("NGC"))
            .filter_map(|c| c.text.parse().ok())
            .collect();
        assert_eq!(ngc, [-7.0, 7.0, -10.0, 10.0]);
    }
}

#[cfg(test)]
mod cs_compat_tests {
    use firecraft_doc::{Bitmap, Document, Element, ElementKind, Layer, Symbol, SymbolKind};
    use firecraft_fwpng::Node;
    use firecraft_raster::transform::Affine;
    use firecraft_raster::{Rgba, RgbaImage};

    fn symbol(id: u32) -> Symbol {
        let mut layer = Layer::new("Layer 1");
        layer.cells = vec![vec![Element::new(ElementKind::Bitmap(Bitmap {
            x: -30,
            y: -20,
            image: RgbaImage::new(60, 40, Rgba::new(9, 9, 9, 255)),
        }))]];
        Symbol {
            id,
            name: format!("s{id}"),
            kind: SymbolKind::Graphic,
            layers: vec![layer, Layer::web_layer()],
            frames: 1,
            nine: Some((-10.0, 10.0, -7.0, 7.0)),
            retouch: Default::default(),
            raw: None,
        }
    }

    #[test]
    fn object_lock_and_visibility_round_trip() {
        let mut doc = Document::new(100, 100, 72.0, Some(Rgba::WHITE));
        let bitmap = |x| {
            Element::new(ElementKind::Bitmap(Bitmap {
                x,
                y: 0,
                image: RgbaImage::new(8, 8, Rgba::new(1, 2, 3, 255)),
            }))
        };
        if let Some(cell) = doc.layers[0].elements_mut(0) {
            let mut locked = bitmap(0);
            locked.locked = true;
            let mut hidden = bitmap(20);
            hidden.locked = true;
            hidden.visible = false;
            cell.extend([locked, hidden, bitmap(40)]);
        }
        let back = crate::open(&crate::save_fireworks_png(&doc).expect("saved"), None).expect("opened");
        let flags: Vec<(bool, bool)> = back.layers[0]
            .elements(0)
            .iter()
            .map(|e| (e.locked, e.visible))
            .collect();
        assert_eq!(flags, vec![(true, true), (true, false), (false, true)]);
        // Exactly the two locked objects are written locked.
        fn count(n: &Node) -> usize {
            usize::from(n.is("LCK") && n.text.trim() == "1") + n.children.iter().map(count).sum::<usize>()
        }
        let (tree, _) = crate::fireworks_tree(&back);
        assert_eq!(count(&tree), 2);
    }

    /// Parameters (marks in an effect's dictionary) are saved and read back.
    #[test]
    fn parameter_marks_round_trip() {
        use firecraft_doc::EffectEntry;
        use firecraft_doc::params::Mark;
        let mut doc = Document::new(100, 100, 72.0, Some(Rgba::WHITE));
        let mut e = Element::new(ElementKind::Bitmap(Bitmap {
            x: 0,
            y: 0,
            image: RgbaImage::new(8, 8, Rgba::new(1, 2, 3, 255)),
        }));
        let mut fx = EffectEntry::from_pairs(&[
            ("EffectIsVisible", "true"),
            ("EffectMoaID", "{d04ef8c0-71b3-11d1-8c8200a024cdc039}"),
            ("gaussian_blur_radius", "3"),
        ]);
        let mark = Mark {
            id: 0xabc,
            rank: 1.5,
            name: "Glow softness".into(),
        };
        fx.set_mark("gaussian_blur_radius", Some(mark.clone()));
        e.effects = vec![fx];
        if let Some(cell) = doc.layers[0].elements_mut(0) {
            cell.push(e);
        }
        let back = crate::open(&crate::save_fireworks_png(&doc).expect("saved"), None).expect("opened");
        let fx = &back.layers[0].elements(0)[0].effects[0];
        assert_eq!(fx.mark("gaussian_blur_radius"), Some(mark));
        assert_eq!(fx.get("gaussian_blur_radius"), Some("3"));
    }

    #[test]
    fn cs_markers_dropped_and_skewed_nine_slices_hidden_from_cs() {
        let mut doc = Document::new(300, 200, 72.0, Some(Rgba::WHITE));
        doc.symbols = std::sync::Arc::new(vec![symbol(1), symbol(2)]);
        let inst = |id, m: Affine| {
            Element::new(ElementKind::Instance {
                symbol: id,
                name: String::new(),
                matrix: m,
                bounds: None,
                anim: firecraft_doc::Animation::default(),
                interpolation: None,
                placing: Default::default(),
            })
        };
        let rotated = Affine {
            a: 0.0,
            b: 2.0,
            c: -2.0,
            d: 0.0,
            e: 100.0,
            f: 100.0,
            ..Affine::IDENTITY
        };
        let perspective = Affine {
            g: 0.001,
            e: 200.0,
            f: 100.0,
            ..Affine::IDENTITY
        };
        if let Some(cell) = doc.layers[0].elements_mut(0) {
            cell.push(inst(1, rotated));
            cell.push(inst(2, perspective));
        }
        // As if read from a Fireworks CS file.
        let mut root = crate::write::new_root();
        root.children.push(Node::int("VRS", 10));
        root.children.push(Node::int("VRM", 1));
        doc.raw = Some(root);
        let back = crate::open(&crate::save_fireworks_png(&doc).expect("saved"), None).expect("opened");
        let (tree, _) = crate::fireworks_tree(&back);
        assert!(tree.child("VRS").is_none() && tree.child("VRM").is_none());
        let msts: Vec<&Node> = tree
            .child("MSL")
            .expect("symbols")
            .children
            .iter()
            .filter(|c| c.is("MST"))
            .collect();
        // Rotated only: CS's node. Perspective: FireCraft's own, which CS ignores.
        assert!(msts[0].child("NGS").is_some() && msts[0].child("FNG").is_none());
        assert!(msts[1].child("NGS").is_none() && msts[1].child("FNG").is_some());
        assert!(
            back.symbols
                .iter()
                .all(|s| s.nine == Some((-10.0, 10.0, -7.0, 7.0)))
        );
    }
}
