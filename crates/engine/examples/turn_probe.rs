//! A probe for how Fireworks draws a turned instance's bitmap: `turn_probe <out.png>`. As
//! shrink_probe, but D is single dots of 228 on grey 100 (each drawn dot is the kernel itself) and
//! S an opaque shape on nothing, for the rim's alpha; placed at several angles and scales on a
//! transparent canvas. The matrices are printed. Re-save it in Fireworks MX. SET=2: flips, slants and
//! uneven scales instead; SET=3: turned 30 degrees at scales near 1; SET=4: upright, uneven scales
//! and scales near 1.
use firecraft_doc::{Bitmap, Document, Element, ElementKind, Placing, SymbolKind};
use firecraft_engine::{DocState, ElementRef};
use firecraft_raster::transform::Affine;
use firecraft_raster::{Rgba, RgbaImage};

const SIZE: i64 = 96;

fn dots() -> RgbaImage {
    let mut img = RgbaImage::new(SIZE as u32, SIZE as u32, Rgba::new(100, 100, 100, 255));
    for y in 0..SIZE {
        for x in 0..SIZE {
            if x % 17 == 9 && y % 17 == 9 {
                img.set(x, y, Rgba::new(228, 228, 228, 255));
            }
        }
    }
    img
}

fn shape() -> RgbaImage {
    let mut img = RgbaImage::new(SIZE as u32, SIZE as u32, Rgba::TRANSPARENT);
    for y in 10..86 {
        for x in 10..86 {
            if x + y > 50 && 2 * x - y < 120 && !(40..56).contains(&x) | !(40..56).contains(&y) {
                img.set(x, y, Rgba::new((x * 2) as u8, 200, 50, 255));
            }
        }
    }
    img
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).ok_or("usage: shrink_probe <out.png>")?;
    let mut d = DocState::new(Document::new(1140, 870, 72.0, None));
    let mut ids = Vec::new();
    for (i, (name, image)) in [("D", dots()), ("S", shape())].into_iter().enumerate() {
        d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x: 110 * i as i64, y: 0, image })), "Bitmap");
        let n = d.doc.layers.first().map_or(0, |l| l.elements(0).len());
        d.selection = vec![ElementRef::new(0, n.saturating_sub(1))];
        ids.push(d.convert_to_symbol(name, SymbolKind::Graphic).ok_or("convert")?);
    }
    // Degrees, scale, sub-pixel place.
    let tests = [
        (45.0, 0.9, 0.0, 0.0), (45.0, 1.0, 0.0, 0.0), (30.0, 1.0, 0.3, 0.6), (10.0, 1.0, 0.0, 0.0),
        (45.0, 0.5, 0.0, 0.0), (30.0, 0.7, 0.5, 0.25), (45.0, 1.3, 0.0, 0.0), (90.0, 0.9, 0.0, 0.0),
        (-45.0, 0.9, 0.3, 0.6), (180.0, 0.9, 0.0, 0.0), (1.0, 1.0, 0.0, 0.0), (0.0, 1.0, 0.4, 0.7),
    ];
    let set = std::env::var("SET").unwrap_or_default();
    let m = |a: f64, b: f64, c: f64, d: f64| Affine { a, b, c, d, ..Affine::IDENTITY };
    let slanted = [
        m(-0.9, 0.0, 0.0, 0.9), m(0.9, 0.0, 0.0, -0.9), m(-1.0, 0.0, 0.0, 1.0), m(0.0, 0.9, 0.9, 0.0),
        m(1.0, 0.0, 0.4, 1.0), m(0.9, 0.3, 0.0, 0.9), m(0.6, 0.3, -0.5, 1.1), m(-0.6, 0.6, 0.6, 0.6),
        m(1.0, 0.2, 0.3, 0.8), m(0.5, 0.0, 0.5, 0.5), m(1.2, 0.0, -0.2, 0.7), m(-0.8, 0.0, 0.0, 1.2),
    ];
    let near = [0.93, 0.94, 0.95, 0.96, 0.97, 0.985, 0.995, 1.005, 1.02, 1.03, 1.05, 1.08]
        .map(|s: f64| m(s * 0.75f64.sqrt(), s * 0.5, s * -0.5, s * 0.75f64.sqrt()));
    let upright = [
        (1.2, 0.7), (0.5, 0.9), (1.0, 0.8), (0.97, 0.97), (0.985, 0.985), (1.02, 1.02),
        (1.04, 1.04), (1.1, 0.95), (0.96, 0.6), (1.35, 1.0), (0.95, 0.95), (0.3, 1.3),
    ]
    .map(|(x, y)| m(x, 0.0, 0.0, y));
    let given = match set.as_str() {
        "2" => Some(slanted),
        "3" => Some(near),
        "4" => Some(upright),
        _ => None,
    };
    for (k, id) in ids.into_iter().enumerate() {
        for (i, (deg, s, fe, ff)) in tests.into_iter().enumerate() {
            let Some(def) = d.doc.symbols.iter().find(|x| x.id == id) else { continue };
            let (cx, cy) = (95.0 + (i % 6) as f64 * 190.0, 205.0 + (i / 6 + 2 * k) as f64 * 190.0);
            let (sin, cos) = f64::to_radians(deg).sin_cos();
            let matrix = Affine { a: s * cos, b: s * sin, c: -s * sin, d: s * cos, e: cx + fe, f: cy + ff, ..Affine::IDENTITY }.tidied();
            let matrix = given.as_ref().and_then(|g| g.get(i)).map_or(matrix, |m| Affine { e: cx + fe, f: cy + ff, ..*m });
            let content = def.content_bounds();
            let bounds = content.map(|(x, y, w, h)| matrix.map_rect(x, y, w, h));
            let Affine { a, b, c, d: dd, e, f, .. } = matrix;
            println!("{} {deg} {s} {a} {b} {c} {dd} {e} {f} {content:?}", if k == 0 { 'D' } else { 'S' });
            let el = Element::new(ElementKind::Instance {
                symbol: id, name: def.name.clone(), matrix, bounds, anim: Default::default(), interpolation: None,
                placing: Placing::Grid,
            });
            d.add_element(el, "Insert Instance");
        }
    }
    std::fs::write(&out, firecraft_io::save_fireworks_png(&d.doc)?)?;
    std::fs::write(out.replace(".png", "_fc.png"), firecraft_io::export_png(&d.doc)?)?;
    Ok(())
}
