//! Lay every text of a document out again, as an edit in FireCraft does, and save it:
//! text_refresh IN.png OUT.png. With NO_IMAGES set the texts are saved without their stored
//! images, so Fireworks lays them out itself too (to compare its layout of FireCraft's records).
use firecraft_doc::{Element, ElementKind};

fn walk(els: &mut [Element], no_images: bool) {
    for e in els {
        match &mut e.kind {
            ElementKind::Text(t) => {
                firecraft_engine::text::refresh(t);
                if no_images {
                    t.cached = None;
                }
            }
            ElementKind::Group(g) => walk(g, no_images),
            _ => {}
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [input, out] = a.as_slice() else { return Err("usage: text_refresh IN.png OUT.png".into()) };
    let mut doc = firecraft_io::open(&std::fs::read(input)?, None)?;
    let no_images = std::env::var_os("NO_IMAGES").is_some();
    for l in &mut doc.layers {
        for c in &mut l.cells {
            walk(c, no_images);
        }
    }
    std::fs::write(out, firecraft_io::save_fireworks_png(&doc)?)?;
    Ok(())
}
