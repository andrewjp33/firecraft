//! Time a live Ctrl (sub-pixel) Pointer drag of one object as the canvas does it:
//! `exact_drag_timing <file.png> [layer] [index]`: what the picture-or-redraw decision measures
//! (`bake` of the objects as they are), then per mouse step `move_from_live` by a fraction +
//! `render_cached`, and the object drawn alone at a fractional place.
use std::time::Instant;

use firecraft_engine::{DocState, ElementRef};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("usage: exact_drag_timing <file.png> [layer] [index]")?;
    let layer: usize = args.next().map_or(Ok(0), |s| s.parse())?;
    let index: usize = args.next().map_or(Ok(0), |s| s.parse())?;
    let doc = firecraft_io::open(&std::fs::read(&path)?, None)?;
    let mut d = DocState::new(doc);
    let mut cache = firecraft_doc::RenderCache::new();
    let t = Instant::now();
    d.doc.render_cached(d.doc.current_frame, &mut cache);
    println!("first render {:?} {:?}", t.elapsed(), cache.last);
    d.selection = vec![ElementRef::new(layer, index)];
    let originals = d.selected_elements();
    for i in 0..2 {
        let t = Instant::now();
        let baked = d.bake(&originals);
        println!("bake as it is {i}: {:?} ({} objects)", t.elapsed(), baked.len());
    }
    let mut moved = originals.clone();
    for (_, e) in &mut moved {
        e.move_exact(10.37, 4.21, d.interpolation);
    }
    for i in 0..2 {
        let t = Instant::now();
        d.bake(&moved);
        println!("bake moved by a fraction {i}: {:?}", t.elapsed());
    }
    d.begin_drag(false);
    for i in 1..=5 {
        let f = f64::from(i) * 2.17;
        let t = Instant::now();
        d.move_from_live(&originals, f, f / 2.0);
        let m = t.elapsed();
        let t = Instant::now();
        d.doc.render_cached(d.doc.current_frame, &mut cache);
        println!("step {i}: move {m:?} render {:?} {:?}", t.elapsed(), cache.last);
    }
    d.commit_live_edit();
    Ok(())
}
