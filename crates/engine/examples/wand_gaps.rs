//! The Magic Wand's Close gaps on a picture, drawn over a white canvas: how much is selected with each
//! gap, and how long it takes. `cargo run --release -p firecraft-engine --example wand_gaps -- <file.png>
//! <x> <y> [folder for pictures]`

use firecraft_doc::Document;
use firecraft_engine::{DocState, ToolOptions};
use firecraft_raster::mask::Combine;
use firecraft_raster::{Rgba, RgbaImage};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut next = || args.next().ok_or("usage: wand_gaps <file.png> <x> <y> [folder]");
    let (file, x, y) = (next()?, next()?.parse::<f64>()?, next()?.parse::<f64>()?);
    let folder = next().ok();
    let shown = firecraft_io::open(&std::fs::read(file)?, None)?.render(0);
    let mut flat = RgbaImage::new(shown.width(), shown.height(), Rgba::WHITE);
    for y in 0..i64::from(flat.height()) {
        for x in 0..i64::from(flat.width()) {
            let from = shown.get(x, y).unwrap_or_default();
            let over = |c: u8| ((u32::from(c) * u32::from(from.a) + 255 * (255 - u32::from(from.a))) / 255) as u8;
            flat.set(x, y, Rgba::new(over(from.r), over(from.g), over(from.b), 255));
        }
    }
    for gaps in [0, 5, 10, 14, 15, 16, 20, 30, 50, 100] {
        let mut d = DocState::new(Document::from_image(flat.clone(), None));
        let start = std::time::Instant::now();
        d.magic_wand(x, y, &ToolOptions { wand_gaps: gaps, ..Default::default() }, Combine::Replace);
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        let Some(p) = &d.pixels else { continue };
        println!("gaps {gaps}: {} pixels, {ms:.0} ms", p.mask.data().iter().filter(|&&v| v > 127).count());
        if let Some(folder) = &folder {
            let mut out = flat.clone();
            for y in 0..i64::from(out.height()) {
                for x in 0..i64::from(out.width()) {
                    let (v, c) = (u32::from(p.mask.get(x - p.x, y - p.y)), out.get(x, y).unwrap_or_default());
                    let mix = |c: u8, to: u32| ((u32::from(c) * (255 - v) + to * v) / 255) as u8;
                    out.set(x, y, Rgba::new(mix(c.r, 255), mix(c.g, 80), mix(c.b, 80), 255));
                }
            }
            std::fs::write(format!("{folder}/gaps_{gaps:03}.png"), firecraft_io::encode_png(&out, 72.0)?)?;
        }
    }
    Ok(())
}
