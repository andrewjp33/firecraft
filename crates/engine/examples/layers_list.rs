//! The top-level objects of a document, for `drag_timing`'s layer and index: `layers_list <file.png>`.
use firecraft_doc::{Element, ElementKind};

fn count(e: &Element) -> usize {
    1 + match &e.kind {
        ElementKind::Group(c) => c.iter().map(count).sum(),
        ElementKind::Masked { content, mask, .. } => content.iter().map(count).sum::<usize>() + count(mask),
        _ => 0,
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: layers_list <file.png>")?;
    let doc = firecraft_io::open(&std::fs::read(&path)?, None)?;
    println!("{} x {}, frame {}", doc.width, doc.height, doc.current_frame);
    for (l, layer) in doc.layers.iter().enumerate() {
        println!("layer {l} {:?}", layer.name);
        for (i, e) in layer.elements(doc.current_frame).iter().enumerate() {
            let kind = format!("{:?}", e.kind);
            let kind: String = kind.chars().take_while(|c| c.is_alphanumeric()).collect();
            println!(
                "  {i}: {kind} {:?} objects {} bounds {:?} effects {} opacity {} visible {}",
                e.name, count(e), e.bounds().map(|b| [b.0, b.1, b.2, b.3].map(|v| v.round())),
                e.effects.iter().map(|x| x.name()).collect::<Vec<_>>().join(", "), e.opacity, e.visible
            );
        }
    }
    Ok(())
}
