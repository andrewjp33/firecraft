//! What documents look like (through the render cache) and what the Pointer hits on a grid over
//! them, for comparing builds: `hit_grid <step> <file.png>...`, one line per file.
use firecraft_engine::DocState;
use std::hash::{Hash, Hasher};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let step: usize = args.next().ok_or("usage: hit_grid <step> <file.png>...")?.parse()?;
    for path in args {
        let name = path.rsplit('/').next().unwrap_or_default().to_owned();
        let Ok(doc) = firecraft_io::open(&std::fs::read(&path)?, None) else { continue };
        let d = DocState::new(doc);
        let mut cache = firecraft_doc::RenderCache::new();
        let picture = d.doc.render_cached(d.doc.current_frame, &mut cache);
        let mut look = std::collections::hash_map::DefaultHasher::new();
        picture.to_rgba_bytes().hash(&mut look);
        let t = std::time::Instant::now();
        let (mut hits, mut n) = (std::collections::hash_map::DefaultHasher::new(), 0);
        for y in (0..d.doc.height).step_by(step) {
            for x in (0..d.doc.width).step_by(step) {
                let at = d.hits_at(f64::from(x), f64::from(y));
                n += at.len();
                format!("{x},{y} {at:?}").hash(&mut hits);
            }
        }
        println!("{name} look {:016x} hits {:016x} {n}", look.finish(), hits.finish());
        eprintln!("{name} {:?}", t.elapsed());
    }
    Ok(())
}
