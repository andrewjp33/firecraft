//! How long the everyday steps take in a document of many layers (GitHub issue 3: 500 or more):
//! many_layers_timing <layers>... : each layer has one object, by turns a bitmap, a rectangle,
//! an ellipse and a rectangle with a 4 pixel stroke, on a 1600 x 1200 canvas.
//! Prints the median of several runs, in milliseconds. Run it with --release. SAVE_TO=folder keeps
//! the documents (layers500.png), to try in the app.
use firecraft_doc::{Bitmap, Document, Element, ElementKind, Layer, RenderCache};
use firecraft_engine::{DocState, ElementRef, ToolOptions};
use firecraft_raster::{Rgba, RgbaImage};
use std::time::Instant;

fn median(n: usize, mut f: impl FnMut()) -> f64 {
    let mut t: Vec<f64> = (0..n)
        .map(|_| {
            let s = Instant::now();
            f();
            s.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    t.sort_by(f64::total_cmp);
    t[n / 2]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("layers   open   save  first-draw  redraw-same  undo-copy  move+redraw  hit-top  hit-none");
    for n in std::env::args().skip(1) {
        let n: usize = n.parse()?;
        let mut doc = Document::new(1600, 1200, 72.0, Some(Rgba::WHITE));
        let proto: Layer = doc.layers.iter().find(|l| !l.web).cloned().ok_or("layer")?;
        // One drawing document makes the shapes, each then put on a layer of its own.
        let mut maker = DocState::new(Document::new(1600, 1200, 72.0, None));
        let mut layers = Vec::new();
        for i in 0..n {
            let (x, y) = (((i * 137) % 1400) as f64, ((i * 89) % 1050) as f64);
            let c = Rgba::new((i * 53 % 256) as u8, (i * 97 % 256) as u8, (i * 31 % 256) as u8, 255);
            let el = if i % 4 == 0 {
                Element::new(ElementKind::Bitmap(Bitmap { x: x as i64, y: y as i64, image: RgbaImage::new(180, 130, c) }))
            } else {
                let opts = ToolOptions { fill: Some(c), stroke: (i % 4 == 3).then_some(Rgba::BLACK), stroke_size: 4, ..Default::default() };
                maker.add_shape((x, y, x + 180.0, y + 130.0), i % 4 == 2, &opts);
                let top = maker.doc.layers.iter().find(|l| !l.web).map_or(0, |l| l.cells[0].len() - 1);
                maker.element(ElementRef::new(0, top)).cloned().ok_or("shape")?
            };
            let mut l = proto.clone();
            l.name = format!("Layer {i}");
            l.cells = vec![vec![el]];
            layers.push(l);
        }
        doc.layers.retain(|l| l.web);
        doc.layers.splice(0..0, layers);
        let file = firecraft_io::save_fireworks_png(&doc)?;
        if let Some(dir) = std::env::var_os("SAVE_TO") {
            std::fs::write(std::path::Path::new(&dir).join(format!("layers{n}.png")), &file)?;
        }
        let save = median(3, || drop(firecraft_io::save_fireworks_png(&doc)));
        let open = median(3, || drop(firecraft_io::open(&file, None)));
        let mut d = DocState::new(firecraft_io::open(&file, None)?);
        let first = median(3, || drop(d.doc.render_cached(0, &mut RenderCache::default())));
        let mut cache = RenderCache::default();
        d.doc.render_cached(0, &mut cache);
        let same = median(15, || drop(d.doc.render_cached(0, &mut cache)));
        let copy = median(15, || drop(d.doc.clone()));
        d.selection = vec![ElementRef::new(n / 2, 0)];
        let mv = median(15, || {
            d.move_selection(1.0, 0.0, "Move");
            d.doc.render_cached(0, &mut cache);
        });
        // The pointer over the top layer's object, and over none (every object is tested).
        let top = d.doc.layers.iter().rposition(|l| !l.web).ok_or("layer")?;
        let (tx, ty) = d.element(ElementRef::new(top, 0)).and_then(Element::bounds).map(|b| (b.0 + 5.0, b.1 + 5.0)).ok_or("bounds")?;
        let hit = median(15, || _ = std::hint::black_box(d.hit_test(tx, ty)));
        let miss = median(15, || _ = std::hint::black_box(d.hit_test(1599.0, 1199.0)));
        println!("{n:6} {open:6.1} {save:6.1} {first:11.1} {same:12.2} {copy:10.2} {mv:12.2} {hit:8.3} {miss:9.3}");
    }
    Ok(())
}
