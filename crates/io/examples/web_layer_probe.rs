//! Variants of a document for checking how Fireworks MX treats its Web Layer:
//! web_layer_probe <in.png> <out.png> [into_web]
//!
//! Every Live Effect is removed (objects' and symbols'), so Fireworks MX opens the file without
//! the missing-effects dialog (PS Live Effects stop a headless run). With `into_web`, the first
//! object of the first normal layer is moved into the Web Layer. Then open `out.png` with
//! tools/fwmx-oracle/fw_inspect.sh and read the layer order and contents it logs.
use std::sync::Arc;

use firecraft_doc::Element;

fn strip(e: &mut Element) {
    e.effects.clear();
    if let firecraft_doc::ElementKind::Group(c) = &mut e.kind {
        c.iter_mut().for_each(strip);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [input, out, rest @ ..] = a.as_slice() else {
        return Err("usage: web_layer_probe <in.png> <out.png> [into_web]".into());
    };
    let mut doc = firecraft_io::open(&std::fs::read(input)?, Some(input.clone()))?;
    for l in &mut doc.layers {
        l.cells.iter_mut().flatten().for_each(strip);
    }
    for s in Arc::make_mut(&mut doc.symbols) {
        s.layers
            .iter_mut()
            .flat_map(|l| l.cells.iter_mut().flatten())
            .for_each(strip);
    }
    if rest.iter().any(|r| r == "into_web") {
        let from = doc.layers.iter().position(|l| !l.web && l.elements(0).iter().next().is_some());
        let web = doc.layers.iter().position(|l| l.web);
        if let (Some(from), Some(web)) = (from, web) {
            let moved = doc.layers.get_mut(from).and_then(|l| l.elements_mut(0)).map(|c| c.remove(0));
            if let (Some(e), Some(cell)) = (moved, doc.layers.get_mut(web).and_then(|l| l.elements_mut(0))) {
                cell.push(e);
            }
        }
    }
    std::fs::write(out, firecraft_io::save_fireworks_png(&doc)?)?;
    Ok(())
}
