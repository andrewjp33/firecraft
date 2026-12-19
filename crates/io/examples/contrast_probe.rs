//! Probe documents for Fireworks MX's Brightness/Contrast Live Effect:
//! contrast_probe <out-dir>
//!
//! - `bc_sweep.png`: opaque grey ramps (0..255 left to right), one strip of 2 rows per setting:
//!   contrast -100..=100 at brightness 0 (201 strips), then every pair of [`BRIGHT`] x
//!   [`CONTRAST`]. Strip `i` starts at row `2 i`.
//! - `bc_alpha.png`: 256x256 cells, 4 per row, one per setting of [`ALPHA_SETTINGS`], on a
//!   transparent canvas: alpha is the row, red = x, green = 255 - x, blue = 7 x mod 256.
//!
//! - `bc_pivot.png`: 256x16 objects, one under the other, one per case of [`pivot_cases`]: the
//!   opaque grey ramp in the top 4 rows, a filler in the other 12. The filler changes the
//!   object's average colour, which is what the contrast scales around; the ramp shows it.
//!
//! Re-save them through tools/fwmx-oracle/fw_inspect.sh for Fireworks MX's render.
use firecraft_doc::{Bitmap, Document, EffectEntry, Element, ElementKind};
use firecraft_raster::{Rgba, RgbaImage};

const BRIGHT: [i32; 9] = [-100, -55, -50, -20, 1, 20, 47, 81, 100];
const CONTRAST: [i32; 9] = [-100, -70, -30, 33, 50, 80, 94, 99, 100];
const ALPHA_SETTINGS: [(i32, i32); 12] = [
    (0, 0),
    (47, 94),
    (-50, 33),
    (-55, 50),
    (0, 100),
    (0, 50),
    (0, -50),
    (50, 0),
    (-50, 0),
    (0, 94),
    (-30, -30),
    (30, 80),
];

/// (filler for the left half, for the right half, brightness, contrast).
fn pivot_cases() -> Vec<(Rgba, Rgba, i32, i32)> {
    let c = Rgba::new;
    let (black, white) = (c(0, 0, 0, 255), c(255, 255, 255, 255));
    let mut v: Vec<(Rgba, Rgba, i32, i32)> = [
        // Plain fillers: 0 black, 1 white, 2 grey, 3 half black half white.
        (black, black),
        (white, white),
        (c(200, 200, 200, 255), c(200, 200, 200, 255)),
        (black, white),
        // Colours (one pivot for all channels, or one each?): 4 red, 5 green, 6 blue, 7, 8.
        (c(255, 0, 0, 255), c(255, 0, 0, 255)),
        (c(0, 255, 0, 255), c(0, 255, 0, 255)),
        (c(0, 0, 255, 255), c(0, 0, 255, 255)),
        (c(200, 30, 90, 255), c(200, 30, 90, 255)),
        (c(10, 120, 250, 255), c(60, 220, 130, 255)),
        // Alpha: 9 clear black, 10 clear white, 11 white 128, 12 black 128, 13 white 20,
        // 14 black 20, 15 white 1, 16 half clear half white, 17 half clear half black.
        (Rgba::TRANSPARENT, Rgba::TRANSPARENT),
        (c(255, 255, 255, 0), c(255, 255, 255, 0)),
        (c(255, 255, 255, 128), c(255, 255, 255, 128)),
        (c(0, 0, 0, 128), c(0, 0, 0, 128)),
        (c(255, 255, 255, 20), c(255, 255, 255, 20)),
        (c(0, 0, 0, 20), c(0, 0, 0, 20)),
        (c(255, 255, 255, 1), c(255, 255, 255, 1)),
        (Rgba::TRANSPARENT, white),
        (Rgba::TRANSPARENT, black),
    ]
    .into_iter()
    .map(|(l, r)| (l, r, 0, 50))
    .collect();
    // 18..: brightness before or after the average, clamping, and other contrasts.
    for (b, k) in [(47, 50), (-55, 50), (100, 50), (-100, 50), (0, -50), (0, 75), (0, 80), (0, 94), (0, 100), (47, 94), (47, 100), (-55, 80)] {
        v.push((black, black, b, k));
        v.push((white, white, b, k));
        v.push((c(200, 30, 90, 255), c(10, 120, 250, 128), b, k));
    }
    v
}

fn object(x: i64, y: i64, image: RgbaImage, (b, c): (i32, i32)) -> Element {
    let mut el = Element::new(ElementKind::Bitmap(Bitmap { x, y, image }));
    el.name = Some(format!("b{b} c{c}"));
    el.effects.push(EffectEntry::from_pairs(&[
        ("name", "Brightness/Contrast..."),
        ("category", "Adjust Color"),
        ("EffectIsVisible", "true"),
        ("EffectMoaID", "{3439b08c-1921-11d3-9bde00e02910d580}"),
        ("MB_filter_preview_tile_size", "-1 -1"),
        ("mkbFile_WriteOnly_TemporaryEffectUiName", "Brightness/Contrast..."),
        ("brightness_amount", &b.to_string()),
        ("contrast_amount", &c.to_string()),
    ]));
    el
}

fn image(w: u32, h: u32, f: impl Fn(u32, u32) -> Rgba) -> RgbaImage {
    let mut img = RgbaImage::new(w, h, Rgba::TRANSPARENT);
    for y in 0..h {
        for x in 0..w {
            img.set(x as i64, y as i64, f(x, y));
        }
    }
    img
}

fn save(path: String, mut doc: Document, els: Vec<Element>) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(v) = doc.layers.first_mut().and_then(|l| l.elements_mut(0)) {
        v.extend(els);
    }
    std::fs::write(&path, firecraft_io::save_fireworks_png(&doc)?)?;
    println!("{path}");
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args().nth(1).ok_or("usage: contrast_probe <out-dir>")?;

    let mut settings: Vec<(i32, i32)> = (-100..=100).map(|c| (0, c)).collect();
    settings.extend(BRIGHT.iter().flat_map(|&b| CONTRAST.iter().map(move |&c| (b, c))));
    let ramp = image(256, 2, |x, _| Rgba::new(x as u8, x as u8, x as u8, 255));
    let strips = settings
        .iter()
        .enumerate()
        .map(|(i, &s)| object(0, 2 * i as i64, ramp.clone(), s))
        .collect();
    save(
        format!("{dir}/bc_sweep.png"),
        Document::new(256, 2 * settings.len() as u32, 72.0, None),
        strips,
    )?;

    let cell = image(256, 256, |x, y| {
        Rgba::new(x as u8, 255 - x as u8, (7 * x % 256) as u8, y as u8)
    });
    let cells = ALPHA_SETTINGS
        .iter()
        .enumerate()
        .map(|(i, &s)| object(i as i64 % 4 * 256, i as i64 / 4 * 256, cell.clone(), s))
        .collect();
    save(format!("{dir}/bc_alpha.png"), Document::new(1024, 768, 72.0, None), cells)?;

    let cases = pivot_cases();
    let objects = cases
        .iter()
        .enumerate()
        .map(|(i, &(l, r, b, c))| {
            let img = image(256, 16, |x, y| match (y < 4, x < 128) {
                (true, _) => Rgba::new(x as u8, x as u8, x as u8, 255),
                (_, true) => l,
                _ => r,
            });
            println!("case {i} {l:?} {r:?} {b} {c}");
            object(0, 16 * i as i64, img, (b, c))
        })
        .collect();
    save(
        format!("{dir}/bc_pivot.png"),
        Document::new(256, 16 * cases.len() as u32, 72.0, None),
        objects,
    )
}
