//! A probe for Gaussian Blur: `blur_probe <out.png>` (FireCraft's own drawing goes to
//! `<out>_fc.png`). Eight rows of flat opaque squares at radius 0.1 to 8.0, whose middles show whether
//! the blur keeps a flat area as it is, then four of detailed ones (noise, ramps, alphas) at the radii
//! printed. `SET=2`: a blur, then a Glow on a round shape, by the settings printed. `SET=3`:
//! no blur, softened Glows of threshold 0 on a solid block with a faint one beside it (its alpha by the
//! column). Re-save it in Fireworks MX.
use firecraft_doc::{Bitmap, Document, EffectEntry, Element, ElementKind};
use firecraft_raster::{Rgba, RgbaImage};

const CELL: i64 = 96;
const DETAILED: [f32; 40] = [
    0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.1, 1.2, 1.3, 1.4, 1.5, 1.6, 1.7, 1.8, 1.9, 2.0, 2.1, 2.2, 2.3, 2.4, 2.5,
    2.6, 2.8, 3.0, 3.2, 3.5, 3.8, 4.0, 4.4, 5.0, 5.5, 6.0, 6.5, 7.0, 7.5, 8.0,
];

fn picture(flat: bool) -> RgbaImage {
    let mut img = RgbaImage::new(54, 54, Rgba::TRANSPARENT);
    let mut seed = 12345u32;
    for y in 0..54_i64 {
        for x in 0..54_i64 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let n = (seed >> 16) as u8;
            let ramp = (x * 255 / 53) as u8;
            let a = if y < 36 { 255 } else if x < 27 { n } else { (x * 9 - 230).clamp(0, 255) as u8 };
            let c = if y < 18 { Rgba::new(n, ramp, 255 - n, a) } else { Rgba::new(ramp, 200, 255 - ramp, a) };
            img.set(x, y, if flat { Rgba::new(200, 100, 255, 255) } else { c });
        }
    }
    img
}

/// `SET=2`'s rows: the Glow's `EdgeThreshold`, width, offset and softness; its columns: the blur's radius.
const GLOWS: [(i32, i32, i32, i32); 12] = [
    (0, 14, 0, 0), (0, 5, 0, 0), (0, 5, 2, 0), (0, 5, -3, 0), (0, 5, 0, 4), (0, 5, 3, 4),
    (1, 5, 0, 0), (1, 5, 2, 0), (1, 5, -3, 0), (1, 5, 0, 4), (1, 5, 3, 4), (1, 0, 0, 6),
];
const RADII: [f32; 10] = [0.4, 0.8, 1.0, 1.2, 1.5, 2.0, 3.0, 4.2, 5.0, 6.5];

/// `SET=3`'s rows (as [`GLOWS`]) and the faint block's alpha by column.
const SOFT: [(i32, i32, i32, i32); 12] = [
    (0, 5, 0, 1), (0, 5, 0, 2), (0, 5, 0, 4), (0, 5, 0, 8), (0, 0, 0, 4), (0, 2, 0, 4),
    (0, 10, 0, 4), (0, 10, 0, 1), (0, 5, 2, 4), (0, 5, -2, 4), (100, 5, 0, 4), (1, 5, 0, 4),
];
const FAINT: [u8; 10] = [1, 8, 30, 60, 100, 128, 160, 200, 240, 254];

fn blocks(faint: u8) -> RgbaImage {
    let mut img = RgbaImage::new(40, 40, Rgba::TRANSPARENT);
    for y in 0..40_i64 {
        for x in 0..40_i64 {
            img.set(x, y, Rgba::new(200, 160, 60, if x < 14 { 255 } else { faint }));
        }
    }
    img
}

fn round() -> RgbaImage {
    let mut img = RgbaImage::new(40, 40, Rgba::TRANSPARENT);
    for y in 0..40_i64 {
        for x in 0..40_i64 {
            if (x - 20).pow(2) + (y - 20).pow(2) <= 19 * 19 || (x < 20 && y > 20) {
                img.set(x, y, Rgba::new((x * 6) as u8, 160, 60, 255));
            }
        }
    }
    img
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).ok_or("usage: blur_probe <out.png>")?;
    let mut doc = Document::new(10 * CELL as u32, 12 * CELL as u32, 72.0, None);
    let mut all = Vec::new();
    let set = std::env::var("SET").unwrap_or_default();
    let (plain, glows) = (set == "3", set == "2" || set == "3");
    for i in 0..120_i64 {
        let radius = if i < 80 { (i + 1) as f32 / 10.0 } else { DETAILED[i as usize - 80] };
        let radius = if glows { RADII[i as usize % 10] } else { radius };
        let (x, y) = (CELL * (i % 10) + if glows { 28 } else { 21 }, CELL * (i / 10) + if glows { 28 } else { 21 });
        let mut e = Element::new(ElementKind::Bitmap(Bitmap { x, y, image: if plain { blocks(FAINT[i as usize % 10]) } else if glows { round() } else { picture(i < 80) } }));
        e.effects = vec![EffectEntry::from_pairs(&[
            ("name", "Gaussian Blur..."), ("category", "Blur"), ("EffectIsVisible", "true"),
            ("EffectMoaID", "{d04ef8c0-71b3-11d1-8c8200a024cdc039}"), ("gaussian_blur_radius", &radius.to_string()),
        ])];
        println!("{i} {radius}");
        if plain {
            e.effects.clear();
        }
        if glows {
            let (edge, w, o, soft) = if plain { SOFT } else { GLOWS }[i as usize / 10];
            let (edge, w, o, soft) = (edge.to_string(), w.to_string(), o.to_string(), soft.to_string());
            e.effects.push(EffectEntry::from_pairs(&[
                ("EffectIsVisible", "true"), ("EffectMoaID", "{7fe61102-6ce2-11d1-8c76000502701850}"), ("BevelType", "4"),
                ("BevelWidth", "10"), ("AngleSoftness", "25"), ("ShadowColor", "#000000"), ("ShowObject", "false"),
                ("LightAngle", "135"), ("HitBlendColor", "#ffffff3f"), ("ButtonState", "0"), ("HiliteColor", "#ffffff"),
                ("EmbossFaceColor", "#00000000"), ("DownBlendColor", "#0000003f"), ("SlopeMultiplier", "1"),
                ("LightDistance", "100"), ("SlopeType", "0"), ("EdgeThreshold", &edge), ("BevelContrast", "100"),
                ("GlowStartDistance", &o), ("GlowWidth", &w), ("MaskSoftness", &soft), ("OuterBevelColor", "#2040df"),
            ]));
        }
        all.push(e);
    }
    let layer = doc.layers.iter_mut().find(|l| !l.web).ok_or("a layer")?;
    *layer.elements_mut(0).ok_or("a frame")? = all;
    std::fs::write(&out, firecraft_io::save_fireworks_png(&doc)?)?;
    std::fs::write(out.replace(".png", "_fc.png"), firecraft_io::export_png(&doc)?)?;
    Ok(())
}
