//! Compare the Rubber Stamp with Fireworks MX: replays mouse gestures performed in Fireworks MX
//! (tools/fwmx-oracle) on a probe image, and reports how the two flattened results differ.
//!
//!   cargo run -p firecraft-engine --example stamp_probe -- PROBE.png FIREWORKS.png COMMANDS...
//!
//! Commands, in canvas pixels: `alt X Y` (pick the source), `click X Y`, `drag X0 Y0 X1 Y1 STEP`
//! (in moves of about STEP pixels), `path N X Y ...`; settings: `size N`, `edge N`, `opacity N`,
//! `blend KEY`, `aligned 0|1`, `entire 0|1`; the document: `canvas RRGGBB`,
//! `rect X Y W H RRGGBB` (on top), `wand X Y`.

use firecraft_doc::{Bitmap, Element, ElementKind};
use firecraft_engine::{DocState, StampSource, ToolOptions};
use firecraft_raster::blend::BlendMode;
use firecraft_raster::mask::Combine;
use firecraft_raster::{Rgba, RgbaImage};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [probe, want, commands @ ..] = a.as_slice() else {
        return Err("usage: stamp_probe PROBE.png FIREWORKS.png COMMANDS...".into());
    };
    let mut d = DocState::new(firecraft_io::open(&std::fs::read(probe)?, Some(probe.clone()))?);
    let want = firecraft_io::textures::decode_image(&std::fs::read(want)?)?;
    let mut o = ToolOptions::default();
    let mut source = StampSource::default();
    let mut words = commands.iter().flat_map(|c| c.split_whitespace());
    while let Some(c) = words.next() {
        let mut text = || words.next().ok_or("a command is cut short");
        let mut num = || -> Result<f64, Box<dyn std::error::Error>> { Ok(text()?.parse()?) };
        let mut points: Vec<(f64, f64)> = Vec::new();
        match c {
            "alt" => d.pick_stamp_source(&mut source, num()?, num()?),
            "click" => points.push((num()?, num()?)),
            "drag" => {
                let (x, y, u, v, step) = (num()?, num()?, num()?, num()?, num()?);
                // The harness's own moves, cut to whole pixels.
                let n = ((u - x).abs().max((v - y).abs()) / step).round().max(1.0);
                points.push((x, y));
                for i in 1..=n as i32 {
                    let f = f64::from(i);
                    points.push(((x + (u - x) * f / n).trunc(), (y + (v - y) * f / n).trunc()));
                }
            }
            "path" => {
                for _ in 0..num()? as usize {
                    points.push((num()?, num()?));
                }
            }
            "size" => o.paint.stamp_size = num()? as u32,
            "edge" => o.paint.stamp_edge = num()? as u8,
            "opacity" => o.paint.opacity = num()? as u8,
            "aligned" => o.paint.stamp_aligned = num()? != 0.0,
            "entire" => o.paint.stamp_entire_document = num()? != 0.0,
            "blend" => o.paint.blend = BlendMode::from_key(text()?).ok_or("unknown blend mode")?,
            "canvas" => d.doc.canvas = Rgba::from_hex(text()?),
            "rect" => {
                let (x, y, w, h) = (num()? as i64, num()? as i64, num()? as u32, num()? as u32);
                let color = Rgba::from_hex(text()?).ok_or("not a color")?;
                let image = RgbaImage::new(w, h, color);
                d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x, y, image })), "Rectangle");
                d.deselect();
            }
            "wand" => {
                let (x, y) = (num()?, num()?);
                // Fireworks MX's own default.
                o.wand_edge = firecraft_raster::Edge::Hard;
                d.magic_wand(x, y, &o, Combine::Replace);
            }
            _ => return Err(format!("unknown command {c}").into()),
        }
        let Some(((x, y), rest)) = points.split_first() else { continue };
        if !d.begin_stamp(&mut source, *x, *y, &o) {
            println!("{c} {x} {y}: nothing begun");
        }
        for p in rest {
            d.extend_paint(p.0, p.1, false);
            d.flush_paint();
        }
        d.end_paint();
    }
    let got = d.doc.render(d.frame());
    let (mut pixels, mut worst, mut first) = (0, 0, None);
    for y in 0..i64::from(want.height()) {
        for x in 0..i64::from(want.width()) {
            let (Some(g), Some(w)) = (got.get(x, y), want.get(x, y)) else { continue };
            // The color of a fully transparent pixel doesn't show.
            if g == w || g.a == 0 && w.a == 0 {
                continue;
            }
            let by = [(g.r, w.r), (g.g, w.g), (g.b, w.b), (g.a, w.a)].map(|(a, b)| a.abs_diff(b));
            pixels += 1;
            worst = worst.max(by.into_iter().max().unwrap_or(0));
            first.get_or_insert((x, y, g, w));
        }
    }
    println!("{pixels} pixels differ, by at most {worst}; first {first:?}");
    Ok(())
}
