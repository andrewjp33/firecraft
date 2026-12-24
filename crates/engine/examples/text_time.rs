//! How long each text of a document takes to lay out, draw and resize: text_time FILE.png.
//! With STROKE set each has a stroke that wide; DISTORT shows a Distort drag's steps too.
use std::time::Instant;

use firecraft_doc::{Document, ElementKind};
use firecraft_engine::DocState;
use firecraft_engine::text::{self, TextHandle};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let file = std::env::args().nth(1).ok_or("usage: text_time FILE.png")?;
    let doc = firecraft_io::open(&std::fs::read(file)?, None)?;
    for e in doc.layers.iter().flat_map(|l| &l.cells).flatten() {
        let mut e = e.clone();
        if let (ElementKind::Text(t), Ok(size)) = (&mut e.kind, std::env::var("STROKE")) {
            t.stroke = Some(firecraft_doc::Stroke::from_preset(
                firecraft_raster::Rgba::new(255, 0, 0, 255),
                firecraft_doc::brush_presets::default_index(),
                size.parse()?,
            ));
            text::refresh(t);
        }
        let ElementKind::Text(t) = &e.kind else { continue };
        let ms = |f: &mut dyn FnMut()| {
            let at = Instant::now();
            f();
            at.elapsed().as_secs_f64() * 1000.0
        };
        let layout = ms(&mut || drop(text::layout_of(t)));
        let mut drawn = None;
        let draw = ms(&mut || drawn = text::rasterize(t));
        let size = drawn.map(|b| (b.x, b.y, b.image.width(), b.image.height()));
        let mut wider = text::resized(t, TextHandle::Right, 30.0, 0.0);
        let resize = ms(&mut || text::refresh(&mut wider));
        let after = wider.cached.map(|b| (b.x, b.y, b.image.width(), b.image.height()));
        if std::env::var_os("DISTORT").is_some()
            && let Some((x, y, w, h)) = e.bounds()
        {
            let mut d = DocState::new(Document::new(doc.width, doc.height, 72.0, None));
            d.add_element(e.clone(), "text");
            let r = *d.selection.first().ok_or("nothing selected")?;
            let originals = vec![(r, e.clone())];
            for k in 1..=4 {
                let by = f64::from(k) * 0.3;
                let quad = [(x, y), (x + w, y + h * by), (x + w * (1.0 - by), y + h), (x, y + h)];
                let Some(m) = firecraft_raster::transform::Affine::rect_to_quad((x, y, w, h), quad) else { continue };
                let step = ms(&mut || d.transform_from_live(&originals, &m, false));
                let size = d.element(r).and_then(|e| e.bounds()).map(|b| (b.2, b.3));
                let end = ms(&mut || d.transform_from(&originals, &m, "Distort"));
                println!("  distorted by {by:.1}: step {step:.1} ms {size:?}, let go {end:.1} ms");
            }
        }
        println!("{:?}: layout {layout:.1} ms, drawn {draw:.1} ms {size:?}, 30 px wider {resize:.1} ms {after:?}", t.text);
    }
    Ok(())
}
