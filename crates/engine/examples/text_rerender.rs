//! Render a document with every text object redrawn by FireCraft, as editing it would (instead
//! of the image Fireworks stored with its effects baked in): text_rerender <in.png> <out.png>
use firecraft_doc::ElementKind;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [input, out] = a.as_slice() else {
        return Err("usage: text_rerender <in.png> <out.png>".into());
    };
    let mut doc = firecraft_io::open(&std::fs::read(input)?, Some(input.clone()))?;
    for layer in &mut doc.layers {
        for el in layer.elements_mut(0).into_iter().flatten() {
            if let ElementKind::Text(t) = &mut el.kind {
                firecraft_engine::text::refresh(t);
            }
        }
    }
    std::fs::write(out, firecraft_io::encode_png(&doc.render(0), doc.resolution)?)?;
    Ok(())
}
