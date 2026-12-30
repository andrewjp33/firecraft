//! A document with a Bitmap symbol, painted, erased and stamped on through its instance at half
//! size, to open in FireCraft and in Fireworks MX (tools/fwmx-oracle/fw_inspect.sh), and how long
//! each update of a stroke on a large symbol takes.
//!
//!   cargo run -p firecraft-engine --example bitmap_symbol_doc -- OUT.png

use firecraft_doc::{Bitmap, Document, Element, ElementKind, SymbolKind};
use firecraft_engine::{DocState, PaintTool, StampSource, ToolOptions};
use firecraft_raster::mask::Combine;
use firecraft_raster::{Rgba, RgbaImage};
use instant::Instant;

fn art(w: u32, h: u32) -> RgbaImage {
    let mut image = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    for (i, p) in image.pixels_mut().iter_mut().enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        let tile = (x * 8 / w + y * 6 / h) % 2 == 0;
        *p = if tile { Rgba::new(40, 110, 200, 255) } else { Rgba::new((x * 255 / w) as u8, 190, 90, 255) };
    }
    image
}

/// A canvas with a Bitmap symbol of `w` x `h`, its instance at `scale` in the middle.
fn doc(canvas: (u32, u32), (w, h): (u32, u32), scale: f64) -> DocState {
    let mut d = DocState::new(Document::new(canvas.0, canvas.1, 72.0, Some(Rgba::WHITE)));
    d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x: 0, y: 0, image: art(w, h) })), "Add");
    d.convert_to_symbol("Painted", SymbolKind::Bitmap);
    let instance = d.doc.layers.iter_mut().flat_map(|l| l.cells.iter_mut()).flatten().next();
    if let Some(ElementKind::Instance { matrix, bounds, .. }) = instance.map(|e| &mut e.kind) {
        (matrix.a, matrix.d) = (scale, scale);
        (matrix.e, matrix.f) = (f64::from(canvas.0) / 2.0, f64::from(canvas.1) / 2.0);
        let (x, y) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
        *bounds = Some(matrix.map_rect(-x, -y, 2.0 * x, 2.0 * y));
    }
    d
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).ok_or("OUT.png")?;
    let mut o = ToolOptions { stroke: Some(Rgba::new(220, 30, 20, 255)), stroke_size: 9, ..Default::default() };
    o.paint.eraser_size = 24;
    o.paint.stamp_size = 40;
    let mut d = doc((400, 300), (640, 480), 0.5);
    let line = |d: &mut DocState, to: &[(f64, f64)]| {
        for p in to {
            d.extend_paint(p.0, p.1, false);
            d.flush_paint();
        }
        d.end_paint();
    };
    d.begin_paint(PaintTool::Brush, 60.5, 60.5, &o);
    line(&mut d, &[(140.5, 90.5), (330.5, 80.5), (385.5, 60.5)]);
    d.begin_paint(PaintTool::Eraser, 90.5, 230.5, &o);
    line(&mut d, &[(200.5, 180.5)]);
    o.paint.eraser_opacity = 50;
    d.begin_paint(PaintTool::Eraser, 200.5, 60.5, &o);
    line(&mut d, &[(200.5, 120.5)]);
    let mut source = StampSource::default();
    source.pick(120.5, 90.5);
    d.begin_stamp(&mut source, 290.5, 200.5, &o);
    line(&mut d, &[(300.5, 205.5)]);
    std::fs::write(&out, firecraft_io::save_fireworks_png(&d.doc)?)?;
    // One command each on a large symbol.
    for (canvas, size, scale) in [((1280, 800), (1200, 800), 1.0), ((1920, 1080), (4000, 3000), 0.25)] {
        let (cx, cy) = (f64::from(canvas.0) / 2.0, f64::from(canvas.1) / 2.0);
        let mut o = o.clone();
        o.fill = Some(Rgba::new(0, 40, 255, 255));
        let mut d = doc(canvas, size, scale);
        let marquee = (cx - 40.0, cy - 40.0, cx + 40.0, cy + 40.0);
        let mut timed = |name: &str, f: &dyn Fn(&mut DocState)| {
            let t = Instant::now();
            f(&mut d);
            println!("{size:?} at {scale}, {name}: {:.0?}", t.elapsed());
        };
        timed("Paint Bucket", &|d| d.paint_bucket(cx + 5.0, cy + 5.0, &o));
        timed("Magic Wand", &|d| d.magic_wand(cx - 45.0, cy + 5.0, &o, Combine::Replace));
        timed("Marquee", &|d| d.marquee(marquee, false, &o, Combine::Replace));
        timed("Content-Aware Fill", &|d| {
            d.content_aware_fill(cx, cy, &o);
        });
        timed("Delete", &|d| d.delete());
    }

    // (The last ones with 9-slice guides.)
    let sizes = [
        ((1280, 800), (1200, 800), 1.0, false),
        ((1280, 800), (2400, 1600), 0.5, false),
        ((1920, 1080), (4000, 3000), 0.25, false),
        ((1200, 800), (900, 600), 1.2, true),
        ((1280, 800), (2400, 1600), 0.7, true),
    ];
    for (canvas, size, scale, sliced) in sizes {
        for tool in [PaintTool::Brush, PaintTool::Eraser] {
            let mut d = doc(canvas, size, scale);
            if sliced {
                let id = d.doc.symbols[0].id;
                d.set_symbol_nine(id, true);
            }
            let mut cache = firecraft_doc::RenderCache::new();
            d.doc.render_cached(0, &mut cache);
            let (cx, cy) = (f64::from(canvas.0) / 2.0, f64::from(canvas.1) / 2.0);
            let t = Instant::now();
            d.begin_paint(tool, cx, cy, &o);
            d.doc.render_cached(0, &mut cache);
            let begin = t.elapsed();
            let (mut worst, mut all) = (0.0_f64, 0.0);
            for i in 0..20 {
                let t = Instant::now();
                d.paint_damage = None;
                d.extend_paint(cx + 6.0 * f64::from(i), cy + 3.0 * f64::from(i), false);
                d.flush_paint();
                cache.changed_within = d.paint_damage.map(|p| p.2);
                d.doc.render_cached(0, &mut cache);
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                (worst, all) = (worst.max(ms), all + ms);
            }
            let t = Instant::now();
            d.end_paint();
            d.doc.render_cached(0, &mut cache);
            println!(
                "{size:?} at {scale} on {canvas:?}, sliced {sliced}, {tool:?}: press {:.0} ms, update {:.1} ms (worst {worst:.1}), release {:.0} ms",
                begin.as_secs_f64() * 1000.0,
                all / 20.0,
                t.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
    Ok(())
}
