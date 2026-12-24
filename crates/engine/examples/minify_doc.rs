//! A probe for how Fireworks shrinks symbol instances' bitmaps: `minify_doc <out.png>`.
//! Two one-bitmap symbols (A: 401 x 301, odd; B: 400 x 300, even) with a colourful pattern of
//! medium-sized features and hard lines, and instances named `A208_104_604` and so on (symbol,
//! scale in thousandths, the fractions of the matrix's e and f in thousandths) at chosen scales
//! and sub-pixel places. Re-save it in Fireworks (tools/fwmx-oracle/fw_inspect.sh) to get its
//! render, then fit each instance with `minify_probe` (NAME=A208_104_604 ...).
use firecraft_doc::{Bitmap, Document, Element, ElementKind, SymbolKind};
use firecraft_engine::{DocState, ElementRef};
use firecraft_raster::transform::Affine;
use firecraft_raster::{Rgba, RgbaImage};

fn pattern(w: u32, h: u32) -> RgbaImage {
    let mut img = RgbaImage::new(w, h, Rgba::WHITE);
    let (cx, cy) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
    for y in 0..i64::from(h) {
        for x in 0..i64::from(w) {
            let (fx, fy) = (x as f64, y as f64);
            let wave = |v: f64| (128.0 + 127.0 * v.sin()).round().clamp(0.0, 255.0) as u8;
            let ring = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            let mut c = Rgba::new(
                wave(0.11 * fx + 0.05 * fy),
                wave(0.07 * fy - 0.03 * fx + 1.0),
                wave(0.15 * ring),
                255,
            );
            // Hard-edged lines and blocks, for sharpness.
            if (x + 2 * y).rem_euclid(97) < 6 {
                c = Rgba::new(10, 10, 10, 255);
            }
            if (x / 40 + y / 40) % 5 == 0 && x % 40 < 12 && y % 40 < 12 {
                c = Rgba::new(250, 250, 250, 255);
            }
            img.set(x, y, c);
        }
    }
    img
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).ok_or("usage: minify_doc <out.png>")?;
    let mut d = DocState::new(Document::new(1400, 1400, 72.0, Some(Rgba::WHITE)));
    let symbol = |d: &mut DocState, name: &str, w: u32, h: u32, at: i64| -> Result<u32, String> {
        d.add_element(
            Element::new(ElementKind::Bitmap(Bitmap { x: at, y: 0, image: pattern(w, h) })),
            "Bitmap",
        );
        let n = d.doc.layers.first().map_or(0, |l| l.elements(0).len());
        d.selection = vec![ElementRef::new(0, n.saturating_sub(1))];
        d.convert_to_symbol(name, SymbolKind::Graphic).ok_or_else(|| "convert".to_owned())
    };
    let a = symbol(&mut d, "A", 401, 301, 0)?;
    let b = symbol(&mut d, "B", 400, 300, 500)?;
    // (symbol, scale, e fraction, f fraction); SET=2: the milder scales.
    let first: [(char, f64, f64, f64); 12] = [
        ('A', 0.208, 0.104, 0.604),
        ('A', 0.208, 0.0, 0.0),
        ('A', 0.208, 0.5, 0.5),
        ('A', 0.208, 0.25, 0.75),
        ('B', 0.208, 0.104, 0.604),
        ('B', 0.208, 0.0, 0.0),
        ('B', 0.208, 0.5, 0.5),
        ('A', 0.25, 0.0, 0.0),
        ('A', 0.25, 0.5, 0.5),
        ('A', 0.5, 0.0, 0.0),
        ('A', 0.5, 0.3, 0.7),
        ('B', 0.264, 0.136, 0.236),
    ];
    let second: [(char, f64, f64, f64); 12] = [
        ('B', 0.9, 0.0, 0.0),
        ('B', 0.9, 0.3, 0.6),
        ('B', 0.8, 0.0, 0.0),
        ('B', 0.75, 0.25, 0.5),
        ('B', 0.66, 0.0, 0.0),
        ('B', 0.6, 0.4, 0.1),
        ('B', 0.55, 0.0, 0.0),
        ('B', 0.5, 0.0, 0.0),
        ('B', 0.45, 0.2, 0.3),
        ('B', 0.4, 0.0, 0.0),
        ('B', 0.35, 0.5, 0.5),
        ('A', 0.66, 0.0, 0.0),
    ];
    let tests = if std::env::var("SET").is_ok_and(|v| v == "2") { second } else { first };
    for (i, (sym, s, fe, ff)) in tests.into_iter().enumerate() {
        let id = if sym == 'A' { a } else { b };
        let Some(def) = d.doc.symbols.iter().find(|x| x.id == id) else { continue };
        // A grid of cells 340 x 320 below the two originals.
        let (col, row) = ((i % 4) as f64, (i / 4) as f64);
        let (e, f) = (170.0 + col * 340.0 + fe, 500.0 + row * 320.0 + ff);
        let matrix = Affine { a: s, d: s, e, f, ..Affine::translate(0.0, 0.0) };
        let bounds = def.content_bounds().map(|(x, y, w, h)| matrix.map_rect(x, y, w, h));
        let name = format!("{sym}{}_{}_{}", (s * 1000.0).round(), (fe * 1000.0).round(), (ff * 1000.0).round());
        let mut el = Element::new(ElementKind::Instance {
            symbol: id,
            name: def.name.clone(),
            matrix,
            bounds,
            anim: Default::default(),
            interpolation: None,
            placing: Default::default(),
        });
        el.name = Some(name);
        d.add_element(el, "Insert Instance");
    }
    std::fs::write(&out, firecraft_io::save_fireworks_png(&d.doc)?)?;
    println!("{} instances -> {out}", tests.len());
    Ok(())
}
