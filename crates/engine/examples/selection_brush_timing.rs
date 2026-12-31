//! What one frame of a Selection Brush stroke takes on large canvases: brushing on, the selection it
//! makes, and its outline. `cargo run --release -p firecraft-engine --example selection_brush_timing`

use std::time::Instant;

use firecraft_doc::Document;
use firecraft_engine::{DocState, ToolOptions};
use firecraft_raster::trace::Outline;
use firecraft_raster::{Rgba, RgbaImage};

fn main() {
    let sizes = [(1000, 800, 30), (3000, 2000, 100), (6000, 4000, 300)];
    let tips = [(true, 2), (false, 2), (false, 100)];
    for ((w, h, size), (round, edge)) in sizes.into_iter().flat_map(|s| tips.map(|t| (s, t))) {
        let mut d = DocState::new(Document::from_image(RgbaImage::new(w, h, Rgba::new(200, 50, 50, 255)), None));
        let o = ToolOptions {
            selection_brush_size: size,
            selection_brush_round: round,
            selection_brush_edge: edge,
            ..Default::default()
        };
        let (fw, fh) = (f64::from(w), f64::from(h));
        // A selection all over the canvas already.
        let mut s = d.begin_marquee_stroke(0.0, 0.0, &o, false);
        for k in 0..60 {
            let t = f64::from(k) / 60.0;
            s.extend(fw * (0.5 + 0.5 * (t * 40.0).sin()), fh * t, false);
        }
        d.end_marquee_stroke(&s);
        let mut s = d.begin_marquee_stroke(fw * 0.1, fh * 0.1, &o, false);
        let mut ms = [0.0_f64; 3];
        for k in 1..=20 {
            let mut lap = |i: usize, from: Instant| ms[i] = ms[i].max(from.elapsed().as_secs_f64() * 1000.0);
            let t = Instant::now();
            s.extend(fw * (0.1 + 0.04 * f64::from(k)), fh * (0.1 + 0.03 * f64::from(k)), false);
            lap(0, t);
            let t = Instant::now();
            let shown = d.marquee_stroke_shown(&s);
            lap(1, t);
            let t = Instant::now();
            let loops = shown.map_or(0, |p| Outline::new(&p.mask).loops().len());
            lap(2, t);
            assert!(loops > 0);
        }
        let tip = if round { "round" } else { "square" };
        println!("{w} x {h}, {tip} tip {size}, Edge {edge}%: slowest of 20 frames: brush {:.1} ms, selection {:.1} ms, outline {:.1} ms", ms[0], ms[1], ms[2]);
    }
}
