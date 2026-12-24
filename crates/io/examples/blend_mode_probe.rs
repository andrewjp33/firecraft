//! Every pair of colors a blend mode can meet, for measuring Fireworks' blend modes
//! (tools/fwcs6-oracle, tools/fwmx-oracle):
//!   blend_mode_probe <out-dir>      writes base.png and top.png (flat) and probe.png (Fireworks
//!                                   PNG: both as bitmaps on a transparent canvas, top one last)
//!   blend_mode_probe <out-dir> <prefix> [opacity]   compares FireCraft's result for every mode with
//!                                   <prefix><mode>.png, Fireworks' save of probe.png with the
//!                                   mode set on the top bitmap (mode: its label in lower case
//!                                   without spaces): exact pixels and largest difference
//! 256 x 480. Rows 0..256: gray, base = column, top = row. 256..384: random opaque colors.
//! 384..448: random colors, base alpha = column, top alpha = 4 x row. 448..480: one color over
//! another, top alpha = column.
use firecraft_doc::{Bitmap, Document, Element, ElementKind};
use firecraft_raster::{BlendMode, ColorMath, Rgba, RgbaImage};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::path::PathBuf::from(std::env::args().nth(1).ok_or("out dir")?);
    let mut seed = 0x1234_5678_u32;
    let mut byte = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed >> 11) as u8
    };
    let (w, h) = (256, 480);
    let mut base = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    let mut top = base.clone();
    for y in 0..h {
        for x in 0..w {
            let (b, t) = match y {
                0..256 => {
                    let (b, t) = (x as u8, y as u8);
                    (Rgba::new(b, b, b, 255), Rgba::new(t, t, t, 255))
                }
                256..448 => {
                    let mut b = Rgba::new(byte(), byte(), byte(), 255);
                    let mut t = Rgba::new(byte(), byte(), byte(), 255);
                    if y >= 384 {
                        b.a = x as u8;
                        t.a = ((y - 384) * 4) as u8;
                    }
                    (b, t)
                }
                _ => (Rgba::new(200, 120, 40, 255), Rgba::new(60, 140, 220, x as u8)),
            };
            base.set(x.into(), y.into(), b);
            top.set(x.into(), y.into(), t);
        }
    }
    if let Some(prefix) = std::env::args().nth(2) {
        let opacity = std::env::args().nth(3).map_or(Ok(255), |o| o.parse())?;
        return compare(&out, &prefix, opacity, &base, &top);
    }
    let mut doc = Document::new(w, h, 72.0, None);
    let cell = doc.layers[0].elements_mut(0).ok_or("cell")?;
    for image in [&base, &top] {
        let image = image.clone();
        cell.push(Element::new(ElementKind::Bitmap(Bitmap { x: 0, y: 0, image })));
    }
    std::fs::write(out.join("probe.png"), firecraft_io::save_fireworks_png(&doc)?)?;
    for (name, image) in [("base.png", base), ("top.png", top)] {
        let mut flat = Document::new(w, h, 72.0, None);
        let cell = flat.layers[0].elements_mut(0).ok_or("cell")?;
        cell.push(Element::new(ElementKind::Bitmap(Bitmap { x: 0, y: 0, image })));
        std::fs::write(out.join(name), firecraft_io::export_png(&flat)?)?;
    }
    Ok(())
}

fn compare(
    dir: &std::path::Path,
    prefix: &str,
    opacity: u8,
    base: &RgbaImage,
    top: &RgbaImage,
) -> Result<(), Box<dyn std::error::Error>> {
    let suffix = if opacity == 255 { "" } else { "_50" };
    for mode in BlendMode::ALL {
        let name = mode.label().to_lowercase().replace(' ', "");
        let Ok(bytes) = std::fs::read(dir.join(format!("{prefix}{name}{suffix}.png"))) else { continue };
        // The flat picture, whatever program saved it.
        let theirs = firecraft_io::decode_png(&bytes)?;
        let mut line = format!("{:22}", mode.label());
        for math in [ColorMath::Classic, ColorMath::Precise] {
            let mut ours = base.clone();
            ours.draw_blend_with(top, 0, 0, opacity, mode, math);
            // Opaque rows, then the semi-transparent ones.
            for rows in [0..384, 384..480] {
                let range = rows.start * 256..rows.end * 256;
                let (mut exact, mut most) = (0, 0);
                for (a, b) in ours.pixels()[range.clone()].iter().zip(&theirs.pixels()[range.clone()]) {
                    let d = |x: u8, y: u8| x.abs_diff(y);
                    // Colors under no alpha don't matter.
                    let worst = if a.a == 0 && b.a == 0 {
                        0
                    } else {
                        d(a.r, b.r).max(d(a.g, b.g)).max(d(a.b, b.b)).max(d(a.a, b.a))
                    };
                    exact += usize::from(worst == 0);
                    most = most.max(worst);
                }
                line += &format!("  {:7.3}% max {most:3}", exact as f64 * 100.0 / range.len() as f64);
            }
        }
        println!("{line}");
    }
    Ok(())
}
