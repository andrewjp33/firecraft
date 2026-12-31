//! The same grayscale mask (17 gray steps) on the canvas, in a Graphic symbol at 100% and 50%, and
//! as a Bitmap symbol's erased area at 100% and 50%, one below the other, to compare with Fireworks
//! MX (tools/fwmx-oracle/fw_inspect.sh). The last row is masked by a mask with a see-through part.
//!
//!   cargo run -p firecraft-engine --example mask_place_probe -- OUT.png

use firecraft_doc::{Bitmap, Document, Element, ElementKind, MaskFlags, MaskMode, Retouch, SymbolKind};
use firecraft_engine::DocState;
use firecraft_raster::{Rgba, RgbaImage};

const W: u32 = 272;
const H: u32 = 40;

fn steps(of: impl Fn(u8) -> Rgba) -> RgbaImage {
    let mut image = RgbaImage::new(W, H, Rgba::TRANSPARENT);
    for (i, p) in image.pixels_mut().iter_mut().enumerate() {
        *p = of(((i as u32 % W) / 16 * 255 / 16) as u8);
    }
    image
}

fn bitmap(y: i64, image: RgbaImage) -> Element {
    Element::new(ElementKind::Bitmap(Bitmap { x: 10, y, image }))
}

fn masked(y: i64, mask: RgbaImage) -> Element {
    Element::new(ElementKind::Masked {
        content: vec![bitmap(y, RgbaImage::new(W, H, Rgba::new(40, 110, 200, 255)))],
        mask: Box::new(bitmap(y, mask)),
        mode: MaskMode::Grayscale,
        cache: None,
        cache_key: 0,
        flags: MaskFlags::default(),
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).ok_or("OUT.png")?;
    let mut d = DocState::new(Document::new(300, 300, 72.0, Some(Rgba::WHITE)));
    let gray = || steps(|v| Rgba::new(v, v, v, 255));
    d.add_element(masked(5, gray()), "Add");
    for (i, (kind, scale)) in [(SymbolKind::Graphic, 1.0), (SymbolKind::Graphic, 0.5), (SymbolKind::Bitmap, 1.0), (SymbolKind::Bitmap, 0.5)].into_iter().enumerate() {
        let y = 50 + 48 * i as i64;
        match kind {
            SymbolKind::Bitmap => d.add_element(bitmap(y, RgbaImage::new(W, H, Rgba::new(40, 110, 200, 255))), "Add"),
            _ => d.add_element(masked(y, gray()), "Add"),
        };
        let id = d.convert_to_symbol(&format!("S{i}"), kind).ok_or("symbol")?;
        if kind == SymbolKind::Bitmap {
            let s = std::sync::Arc::make_mut(&mut d.doc.symbols).iter_mut().find(|s| s.id == id).ok_or("symbol")?;
            let mut r = Retouch::default();
            let at = Bitmap { x: -i64::from(W) / 2, y: -i64::from(H) / 2, image: steps(|v| Rgba::new(255, 0, 0, 255 - v)) };
            r.set_erased(Some(at));
            s.retouch = r;
        }
        let e = d.doc.layers.iter_mut().flat_map(|l| l.cells.iter_mut()).flatten().last();
        if let Some(ElementKind::Instance { matrix, .. }) = e.map(|e| &mut e.kind) {
            (matrix.a, matrix.d) = (scale, scale);
        }
    }
    d.add_element(masked(250, steps(|v| Rgba::new(255, 255, 255, v))), "Add");
    std::fs::write(&out, firecraft_io::save_fireworks_png(&d.doc)?)?;
    Ok(())
}
