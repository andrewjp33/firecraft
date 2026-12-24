//! A probe that shows the weights Fireworks resamples an instance's bitmap with:
//! `shrink_probe <out.png>`. Two one-bitmap symbols: L, one-pixel lines (228 on grey 100, upper
//! half upright, lower half level), whose drawn profile is the kernel itself; and S, an opaque
//! shape with straight and slanted edges on nothing, for the rim's alpha. Each is placed at
//! several scales and sub-pixel places on a transparent canvas; the matrices are printed.
//! PLACING=moved marks them as moved a quarter pixel by the user (`FCXf`), PLACING=exact as given a
//! sub-pixel size (`FCEb`): Fireworks should ignore both.
//! Re-save it in Fireworks MX (tools/fwmx-oracle/run_jsf.sh) and read the profiles.
use firecraft_doc::{Bitmap, Document, Element, ElementKind, Placing, SymbolKind};
use firecraft_engine::{DocState, ElementRef};
use firecraft_raster::transform::Affine;
use firecraft_raster::{Rgba, RgbaImage};

const SIZE: i64 = 96;

fn lines() -> RgbaImage {
    let mut img = RgbaImage::new(SIZE as u32, SIZE as u32, Rgba::new(100, 100, 100, 255));
    for y in 0..SIZE {
        for x in 0..SIZE {
            if (if y < 48 { x } else { y }) % 17 == 9 {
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
    let mut d = DocState::new(Document::new(900, 620, 72.0, None));
    let mut ids = Vec::new();
    for (i, (name, image)) in [("L", lines()), ("S", shape())].into_iter().enumerate() {
        d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x: 110 * i as i64, y: 0, image })), "Bitmap");
        let n = d.doc.layers.first().map_or(0, |l| l.elements(0).len());
        d.selection = vec![ElementRef::new(0, n.saturating_sub(1))];
        ids.push(d.convert_to_symbol(name, SymbolKind::Graphic).ok_or("convert")?);
    }
    let tests = [
        (0.9, 0.0, 0.0), (0.9, 0.3, 0.6), (0.75, 0.0, 0.0), (0.7, 0.5, 0.25),
        (0.6, 0.0, 0.0), (0.5, 0.0, 0.0), (0.5, 0.5, 0.5), (0.4, 0.2, 0.7),
        (0.25, 0.0, 0.0), (1.0, 0.4, 0.7), (1.3, 0.0, 0.0), (1.3, 0.3, 0.6),
    ];
    for (k, id) in ids.into_iter().enumerate() {
        for (i, (s, fe, ff)) in tests.into_iter().enumerate() {
            let Some(def) = d.doc.symbols.iter().find(|x| x.id == id) else { continue };
            let (cx, cy) = (75.0 + (i % 6) as f64 * 145.0, 190.0 + (i / 6 + 2 * k) as f64 * 130.0 - 5.0);
            let matrix = Affine { a: s, d: s, e: cx + fe, f: cy + ff, ..Affine::translate(0.0, 0.0) };
            let content = def.content_bounds();
            let bounds = content.map(|(x, y, w, h)| matrix.map_rect(x, y, w, h));
            println!("{} {s} {} {} {content:?}", if k == 0 { 'L' } else { 'S' }, matrix.e, matrix.f);
            let el = Element::new(ElementKind::Instance {
                symbol: id, name: def.name.clone(), matrix, bounds, anim: Default::default(), interpolation: None,
                placing: match std::env::var("PLACING").as_deref() {
                    Ok("moved") => Placing::Moved(Affine::translate(-0.25, 0.0).then(&matrix)),
                    Ok("exact") => Placing::Exact,
                    _ => Placing::Grid,
                },
            });
            d.add_element(el, "Insert Instance");
        }
    }
    std::fs::write(&out, firecraft_io::save_fireworks_png(&d.doc)?)?;
    Ok(())
}
