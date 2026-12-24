//! A probe for Glow and Inner Glow at every kind of offset, negative ones too:
//! `glow_probe <out.png>` (FireCraft's own drawing goes to `<out>_fc.png`). One shape (opaque,
//! half transparent and very faint parts, a hole) per setting: rows are width and softness, columns
//! the offset; the settings are printed in the elements' order. Re-save it in Fireworks MX.
//! `SET=2`: other pictures instead of other settings, to see which pixels a glow starts from:
//! blocks of several alphas alone, touching and apart, and ramps, at offsets 0 and 1. `SET=3`: Inner Glow at more widths.
//! Open and save in Fireworks MX without moving anything (`left` includes the glow there).
use firecraft_doc::{Bitmap, Document, EffectEntry, Element, ElementKind};
use firecraft_raster::{Rgba, RgbaImage};

const OFFSETS: [i32; 12] = [-15, -10, -7, -5, -3, -2, -1, 0, 1, 2, 5, 10];
/// Inner Glow?, width, softness, opacity.
const ROWS: [(bool, i32, i32, i32); 11] = [
    (false, 0, 0, 100), (false, 0, 3, 100), (false, 1, 0, 100), (false, 2, 0, 65), (false, 5, 0, 100), (false, 5, 3, 100),
    (false, 12, 6, 65), (true, 2, 0, 100), (true, 5, 0, 100), (true, 5, 3, 100), (true, 0, 0, 100),
];

/// The rows of `SET=3`: Inner Glow by itself.
const INNER_ROWS: [(bool, i32, i32, i32); 14] = [
    (true, 1, 0, 100), (true, 2, 0, 100), (true, 3, 0, 100), (true, 4, 0, 100), (true, 5, 0, 100), (true, 6, 0, 100),
    (true, 7, 0, 100), (true, 9, 0, 100), (true, 2, 4, 100), (true, 3, 4, 100), (true, 4, 1, 100), (true, 4, 4, 65),
    (true, 7, 8, 100), (true, 12, 6, 100),
];

fn shape() -> RgbaImage {
    let mut img = RgbaImage::new(44, 44, Rgba::TRANSPARENT);
    for y in 0..44_i64 {
        for x in 0..44_i64 {
            let round = (x - 22).pow(2) + (y - 22).pow(2) <= 21 * 21 || (x < 22 && y > 22);
            let hole = (28..34).contains(&x) && (16..23).contains(&y);
            if round && !hole {
                let a = if y < 16 && x > 20 { 100 } else if y >= 32 && x > 20 { 8 } else { 255 };
                img.set(x, y, Rgba::new(30, 160, 60, a));
            }
        }
    }
    img
}

/// The pictures of `SET=2`: blocks (x0, x1, alpha) side by side, 24 high; the last two are ramps.
const BLOCKS: [&[(i64, i64, u8)]; 12] = [
    &[(0, 30, 8)], &[(0, 30, 100)], &[(0, 15, 255), (15, 30, 100)], &[(0, 15, 255), (15, 30, 127)],
    &[(0, 15, 255), (15, 30, 128)], &[(0, 15, 255), (15, 30, 200)], &[(0, 15, 100), (15, 30, 8)],
    &[(0, 12, 255), (13, 30, 100)], &[(0, 12, 255), (20, 34, 100)], &[(0, 15, 255), (15, 17, 100)], &[], &[],
];

fn picture(k: usize) -> RgbaImage {
    let mut img = RgbaImage::new(44, 24, Rgba::TRANSPARENT);
    for y in 0..24_i64 {
        for x in 0..44_i64 {
            let block = BLOCKS[k].iter().find(|b| (b.0..b.1).contains(&x)).map_or(0, |b| b.2);
            let a = match k {
                10 => (x * 6).min(255) as u8,
                11 => (y * 11).min(255) as u8,
                _ => block,
            };
            if a > 0 {
                img.set(x, y, Rgba::new(30, 160, 60, a));
            }
        }
    }
    img
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).ok_or("usage: glow_probe <out.png>")?;
    // Fireworks stores 1 with a Glow; 0 starts it from fully opaque pixels only.
    let edge = std::env::var("EDGE").unwrap_or_else(|_| "1".into());
    let second = std::env::var("SET").is_ok_and(|v| v == "2");
    let inner_only = std::env::var("SET").is_ok_and(|v| v == "3");
    let rows: &[(bool, i32, i32, i32)] = if inner_only {
        &INNER_ROWS
    } else if second {
        &[(false, 5, 0, 100), (false, 5, 0, 100), (false, 1, 0, 100), (true, 5, 0, 100)]
    } else {
        &ROWS
    };
    let mut doc = Document::new(90 * OFFSETS.len() as u32, 90 * rows.len() as u32, 72.0, None);
    let mut all = Vec::new();
    for (r, (inner, width, soft, opacity)) in rows.iter().copied().enumerate() {
        for (c, offset) in OFFSETS.into_iter().enumerate() {
            let offset = if second { i32::from(r == 1) } else { offset };
            let (w, s, o, k) = (width.to_string(), soft.to_string(), offset.to_string(), opacity.to_string());
            let mut e = Element::new(ElementKind::Bitmap(Bitmap { x: 90 * c as i64 + 23, y: 90 * r as i64 + 23, image: if second { picture(c) } else { shape() } }));
            let common = [("EdgeThreshold", edge.as_str()), ("BevelContrast", k.as_str()), ("GlowStartDistance", &o), ("GlowWidth", &w), ("MaskSoftness", &s), ("OuterBevelColor", "#df0000")];
            let mut pairs = vec![("EffectIsVisible", "true")];
            if inner {
                pairs.push(("EffectMoaID", "{2ba87123-8220-11d3-baad0000861f4d01}"));
            } else {
                pairs.extend([
                    ("EffectMoaID", "{7fe61102-6ce2-11d1-8c76000502701850}"), ("BevelType", "4"), ("BevelWidth", "10"),
                    ("AngleSoftness", "25"), ("ShadowColor", "#000000"), ("ShowObject", "false"),
                    ("LightAngle", "135"), ("HitBlendColor", "#ffffff3f"), ("ButtonState", "0"), ("HiliteColor", "#ffffff"),
                    ("EmbossFaceColor", "#00000000"), ("DownBlendColor", "#0000003f"), ("SlopeMultiplier", "1"),
                    ("LightDistance", "100"), ("SlopeType", "0"),
                ]);
            }
            pairs.extend(common);
            e.effects = vec![EffectEntry::from_pairs(&pairs)];
            println!("{} {width} {soft} {opacity} {offset}", if inner { "inner" } else { "glow" });
            all.push(e);
        }
    }
    let layer = doc.layers.iter_mut().find(|l| !l.web).ok_or("a layer")?;
    *layer.elements_mut(0).ok_or("a frame")? = all;
    std::fs::write(&out, firecraft_io::save_fireworks_png(&doc)?)?;
    std::fs::write(out.replace(".png", "_fc.png"), firecraft_io::export_png(&doc)?)?;
    Ok(())
}
