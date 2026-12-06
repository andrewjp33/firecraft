//! Flatten Layers on a document, saved for comparing with Fireworks MX's result:
//! flatten_layers_probe <in.png> <out.png> (lists the layers and objects after).
use firecraft_engine::DocState;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (src, out) = (args.next().ok_or("usage: flatten_layers_probe <in.png> <out.png>")?, args.next().ok_or("out.png")?);
    let mut d = DocState::new(firecraft_io::open(&std::fs::read(&src)?, None)?);
    d.flatten_layers();
    for l in &d.doc.layers {
        let objs: Vec<String> = l
            .elements(0)
            .iter()
            .rev()
            .map(|e| format!("{} {:?}", e.label(), e.bounds()))
            .collect();
        println!("'{}' visible {} locked {} (top first): {}", l.name, l.visible, l.locked, objs.join("; "));
    }
    std::fs::write(&out, firecraft_io::save_fireworks_png(&d.doc)?)?;
    Ok(())
}
