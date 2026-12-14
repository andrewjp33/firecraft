//! Save a copy with every text changed one way, to see how Fireworks reads it:
//! text_variant <in> <out> edited|nocache|plain|mxfirst|red
//! (red = stored images filled red; mxfirst = the first object made a text as FireCraft's Text tool writes it; edited = written as FireCraft writes an edited text; nocache = without its stored image;
//! plain = edited and without the stored image).
use firecraft_doc::{Element, ElementKind};

fn walk(els: &mut [Element], f: &dyn Fn(&mut firecraft_doc::Text)) {
    for e in els {
        match &mut e.kind {
            ElementKind::Text(t) => f(t),
            ElementKind::Group(g) => walk(g, f),
            _ => {}
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [input, out, mode] = a.as_slice() else { return Err("usage: text_variant <in> <out> edited|nocache|plain".into()) };
    let mut doc = firecraft_io::open(&std::fs::read(input)?, None)?;
    let f: &dyn Fn(&mut firecraft_doc::Text) = match mode.as_str() {
        "edited" => &|t| t.edited = true,
        "nocache" => &|t| t.cached = None,
        "plain" => &|t| {
            t.edited = true;
            t.cached = None;
        },
        "mxfirst" => &|_| {},
        "red" => &|t| {
            if let Some(b) = &mut t.cached {
                for p in b.image.pixels_mut() {
                    *p = firecraft_raster::Rgba::new(255, 0, 0, 255);
                }
            }
        },
        _ => return Err("mode: edited|nocache|plain|mxfirst|red".into()),
    };
    // mxfirst: the first object becomes a text as FireCraft's Text tool makes it (MX record).
    if mode == "mxfirst"
        && let Some(e) = doc.layers.iter_mut().flat_map(|l| l.cells.iter_mut()).flat_map(|c| c.iter_mut()).find(|e| matches!(e.kind, ElementKind::Text(_)))
        && let ElementKind::Text(t) = &mut e.kind
    {
        e.raw = None;
        t.edited = true;
        t.cs_layout = false;
        t.anchor = None;
    }
    for l in &mut doc.layers {
        for c in &mut l.cells {
            walk(c, f);
        }
    }
    std::fs::write(out, firecraft_io::save_fireworks_png(&doc)?)?;
    Ok(())
}
