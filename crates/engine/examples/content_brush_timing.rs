//! How long the parts of a Content-Aware Brush stroke take, on a flat bitmap and on Bitmap symbols
//! shown at several sizes and distorted: the press, the first fill, and those that follow.
//!
//!   cargo run -p firecraft-engine --example content_brush_timing [-- TIP [FILE.png [X Y]]]
//!
//! With a file: on what is at X, Y in it, else on the middle of its first Bitmap symbol's instance.

use firecraft_doc::{Bitmap, Document, Element, ElementKind, RenderCache, SymbolKind};
use firecraft_engine::{DocState, ToolOptions};
use firecraft_raster::transform::Affine;
use firecraft_raster::{Rgba, RgbaImage};
use instant::Instant;

/// Something like a photo: soft shapes with grain.
fn art(w: u32, h: u32) -> RgbaImage {
    let mut image = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    let mut grain = 1u32;
    for (i, p) in image.pixels_mut().iter_mut().enumerate() {
        let (x, y) = (f64::from(i as u32 % w) / f64::from(w), f64::from(i as u32 / w) / f64::from(h));
        grain = grain.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let g = f64::from(grain >> 28) - 8.0;
        let v = |a: f64, b: f64| (128.0 + 90.0 * (a * x * 9.0 + 3.0 * (b * y * 7.0).sin()).sin() + g).clamp(0.0, 255.0) as u8;
        *p = Rgba::new(v(1.0, 0.7), v(0.6, 1.3), v(1.4, 0.4), 255);
    }
    image
}

/// Print how long a stroke of a `tip` pixels wide brush takes from `at` on.
fn time(name: &str, mut d: DocState, at: (f64, f64), tip: u32, whole: bool) {
    let mut o = ToolOptions::default();
    o.paint.aware_size = tip as _;
    o.paint.aware_entire_document = whole;
    let mut cache = RenderCache::new();
    d.doc.render_cached(0, &mut cache);
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    print!("{name:16} whole {whole:5}");
    let t = Instant::now();
    if d.begin_content_stroke(at.0, at.1, &o).is_err() {
        println!(": can't begin");
        return;
    }
    print!(" press {:5.0}", ms(t));
    for step in 0..4 {
        let t = Instant::now();
        if step > 0 {
            d.extend_content_stroke(at.0 + 15.0 * f64::from(step), at.1 + 4.0 * f64::from(step));
        }
        let moved = ms(t);
        let t = Instant::now();
        std::hint::black_box(d.content_area());
        let area = ms(t);
        let t = Instant::now();
        let Some(job) = d.content_job(false) else { continue };
        let work = job.run();
        let run = ms(t);
        let t = Instant::now();
        d.content_work_done(work);
        let done = ms(t);
        let t = Instant::now();
        d.doc.render_cached(0, &mut cache);
        print!(" | {moved:.0}+{area:.0}, fill {run:.0}, show {done:.0}, draw {:.0}", ms(t));
    }
    let t = Instant::now();
    if let Some(job) = d.content_job(true) {
        d.content_work_done(job.run());
    }
    print!(" | rest {:.0}", ms(t));
    let t = Instant::now();
    d.end_content_stroke();
    println!(" | release {:.0}", ms(t));
}

fn main() {
    let tip: u32 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(40);
    if let Some(path) = std::env::args().nth(2) {
        let Some(doc) = std::fs::read(&path).ok().and_then(|b| firecraft_io::open(&b, None).ok()) else {
            println!("can't open {path}");
            return;
        };
        let number = |n: usize| std::env::args().nth(n).and_then(|a| a.parse::<f64>().ok());
        let middle = doc.layers.iter().flat_map(|l| l.elements(0)).find_map(|e| match &e.kind {
            ElementKind::Instance { symbol, .. }
                if doc.symbols.iter().any(|s| s.id == *symbol && s.kind == SymbolKind::Bitmap) =>
            {
                e.bounds().map(|(x, y, w, h)| (x + w / 2.0, y + h / 2.0))
            }
            _ => None,
        });
        let Some(at) = number(3).zip(number(4)).or(middle) else {
            println!("no Bitmap symbol in {path}");
            return;
        };
        println!("{} x {}, at {at:?}", doc.width, doc.height);
        for whole in [false, true] {
            time("file", DocState::new(doc.clone()), at, tip, whole);
        }
        return;
    }
    let (cw, ch) = (1200u32, 800u32);
    let lean = |w: f64, h: f64| {
        let quad = [(-250.0, -300.0), (250.0, -300.0), (450.0, 300.0), (-450.0, 300.0)];
        Affine::rect_to_quad((-w / 2.0, -h / 2.0, w, h), quad).unwrap_or(Affine::IDENTITY)
    };
    let at = |s: f64| Affine { a: s, d: s, ..Affine::IDENTITY };
    let cases: [(&str, (u32, u32), Option<Affine>); 7] = [
        ("flat", (900, 600), None),
        ("100%", (900, 600), Some(at(1.0))),
        ("50%", (1800, 1200), Some(at(0.5))),
        ("25%", (3600, 2400), Some(at(0.25))),
        ("distorted", (900, 600), Some(lean(900.0, 600.0))),
        ("distorted, 3x", (2700, 1800), Some(lean(2700.0, 1800.0))),
        ("distorted, 12 MP", (4000, 3000), Some(lean(4000.0, 3000.0))),
    ];
    for whole in [false, true] {
        for (name, (w, h), m) in cases {
            let mut d = DocState::new(Document::new(cw, ch, 72.0, Some(Rgba::WHITE)));
            let (x, y) = (i64::from(cw / 2) - i64::from(w / 2), i64::from(ch / 2) - i64::from(h / 2));
            d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x, y, image: art(w, h) })), "Add");
            if let Some(m) = m {
                d.convert_to_symbol("Painted", SymbolKind::Bitmap);
                let instance = d.doc.layers.iter_mut().flat_map(|l| l.cells.iter_mut()).flatten().next();
                if let Some(ElementKind::Instance { matrix, bounds, .. }) = instance.map(|e| &mut e.kind) {
                    *matrix = m.then(&Affine::translate(f64::from(cw) / 2.0, f64::from(ch) / 2.0));
                    let (x, y) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
                    *bounds = Some(matrix.map_rect(-x, -y, 2.0 * x, 2.0 * y));
                }
            }
            time(name, d, (500.5, 420.5), tip, whole);
        }
    }
}
