//! Drags an object step by step through the render cache and checks every picture against one
//! drawn without it: `drag_check <file.png> <layer> <index>`. Prints the first render's hash too,
//! for comparing builds.
use firecraft_engine::{DocState, ElementRef};
use std::hash::{Hash, Hasher};

fn hash(img: &firecraft_raster::RgbaImage) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    img.to_rgba_bytes().hash(&mut h);
    h.finish()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [path, layer, index] = a.as_slice() else { return Err("usage: drag_check <file.png> <layer> <index>".into()) };
    let mut d = DocState::new(firecraft_io::open(&std::fs::read(path)?, None)?);
    let mut cache = firecraft_doc::RenderCache::new();
    let frame = d.doc.current_frame;
    let first = d.doc.render_cached(frame, &mut cache);
    println!("first {:016x}", hash(&first));
    d.selection = vec![ElementRef::new(layer.parse()?, index.parse()?)];
    d.begin_live_edit("Move");
    let mut bad = 0;
    for (k, (dx, dy)) in [(7.0, 4.0), (-60.0, 33.0), (200.0, -150.0), (-900.0, 0.0), (3.0, 800.0)].into_iter().enumerate() {
        d.move_selection_live(dx, dy);
        let cached = d.doc.render_cached(frame, &mut cache);
        let plain = d.doc.render(frame);
        let off = cached.pixels().iter().zip(plain.pixels()).filter(|(a, b)| a != b).count();
        println!("step {k}: {:016x} {:016x} {off} pixels differ {:?}", hash(&cached), hash(&plain), cache.dirty);
        bad += off;
    }
    println!("{}", if bad == 0 { "ok" } else { "DIFFERENT" });
    Ok(())
}
