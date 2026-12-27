//! The Content-Aware Brush on a flat picture: a stroke in steps, each timed, against filling the
//! stroke's whole area at once.
//! `content_brush_probe IN.png OUT.png SIZE STEP x,y x,y ...` (STEP: pixels brushed per update).
//! Writes OUT.png (in steps), OUT.png.whole.png, and OUT.png.N.png every tenth of the way.
use firecraft_raster::content_fill::{ContentFillOptions, GrowingFill, content_fill};
use firecraft_raster::{Mask, RgbaImage};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, output, size, step, points @ ..] = args.as_slice() else {
        return Err("usage: IN OUT SIZE STEP x,y ...".into());
    };
    let doc = firecraft_io::open(&std::fs::read(input)?, None)?;
    let image: RgbaImage = firecraft_io::decode_png(&firecraft_io::export_png(&doc)?)?;
    let (size, step): (f64, f64) = (size.parse()?, step.parse()?);
    let mut way: Vec<(f64, f64)> = Vec::new();
    for p in points {
        let (x, y) = p.split_once(',').ok_or("bad point")?;
        let to: (f64, f64) = (x.parse()?, y.parse()?);
        let from = way.last().copied().unwrap_or(to);
        let n = (to.0 - from.0).hypot(to.1 - from.1).ceil().max(1.0);
        way.extend((1..=n as usize).map(|k| {
            let s = k as f64 / n;
            (from.0 + (to.0 - from.0) * s, from.1 + (to.1 - from.1) * s)
        }));
    }
    let seed = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let opts = ContentFillOptions { seed, ..Default::default() };
    let mut mask = Mask::new(image.width(), image.height());
    let mut fill = GrowingFill::new(image.clone(), false, opts);
    let (mut times, mut flicker) = (Vec::new(), Vec::new());
    let steps = way.chunks(step.max(1.0) as usize).count();
    for (k, part) in way.chunks(step.max(1.0) as usize).enumerate() {
        let before = mask.clone();
        for &(x, y) in part {
            let r = size / 2.0;
            for j in (y - r) as i64..=(y + r) as i64 {
                for i in (x - r) as i64..=(x + r) as i64 {
                    if (i as f64 + 0.5 - x).hypot(j as f64 + 0.5 - y) <= r {
                        mask.set(i, j, 255);
                    }
                }
            }
        }
        let shown = fill.filled().clone();
        let start = std::time::Instant::now();
        fill.grow(&mask);
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        let changed = shown.pixels().iter().zip(fill.filled().pixels()).zip(before.data()).filter(|((a, b), m)| **m > 0 && a != b);
        flicker.push(100.0 * changed.count() as f64 / before.data().iter().filter(|m| **m > 0).count().max(1) as f64);
        if steps >= 10 && k % (steps / 10) == 0 {
            std::fs::write(format!("{output}.{}.png", k / (steps / 10)), firecraft_io::encode_png(fill.filled(), 72.0)?)?;
        }
    }
    let n = mask.data().iter().filter(|m| **m > 0).count();
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    println!(
        "{n} pixels in {steps} steps: mean {:.0} ms, most {:.0} ms, last {:.0} ms; changed again {:.0}% a step",
        mean(&times),
        times.iter().copied().fold(0.0, f64::max),
        times.last().copied().unwrap_or(0.0),
        mean(&flicker)
    );
    std::fs::write(output, firecraft_io::encode_png(fill.filled(), 72.0)?)?;
    let mut whole = image;
    let start = std::time::Instant::now();
    content_fill(&mut whole, &mask, opts);
    println!("at once: {:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
    std::fs::write(format!("{output}.whole.png"), firecraft_io::encode_png(&whole, 72.0)?)?;
    Ok(())
}
