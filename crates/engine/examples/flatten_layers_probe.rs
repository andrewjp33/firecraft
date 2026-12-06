//! Flatten Layers on a document, saved for comparing with Fireworks MX's result:
//! flatten_layers_probe <in.png> <out.png> (lists the layers and, frame by frame, the objects'
//! top-left corners after, top first).
use firecraft_engine::DocState;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (src, out) = (args.next().ok_or("usage: flatten_layers_probe <in.png> <out.png>")?, args.next().ok_or("out.png")?);
    let mut d = DocState::new(firecraft_io::open(&std::fs::read(&src)?, None)?);
    d.flatten_layers();
    for l in &d.doc.layers {
        let mut line = format!("'{}' visible {} locked {} shared {}", l.name, l.visible, l.locked, l.shared);
        for f in 0..d.doc.frames.len() {
            let objs: Vec<String> = l
                .elements(f)
                .iter()
                .rev()
                .filter_map(|e| e.bounds().map(|b| format!("{},{}", b.0.round(), b.1.round())))
                .collect();
            line += &format!(" | f{}: {}", f + 1, objs.join(" "));
        }
        println!("{line}");
    }
    std::fs::write(&out, firecraft_io::save_fireworks_png(&d.doc)?)?;
    Ok(())
}
