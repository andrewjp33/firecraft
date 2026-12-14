//! How Fireworks CS places text against the block FireCraft writes: anchor_probe OUT.png. "HH"
//! (its ink bottom is the baseline) in Arial, Arial Black, DejaVu Sans and Open Sans at 48 and 96
//! px, a dragged block (CS box) at x 20 and a click (CS point text) at x 420, row i at y 20 +
//! 150 i, saved without stored images so Fireworks CS lays them out. Fonts FireCraft doesn't have
//! keep their names (the block is then FireCraft's guess, which doesn't matter: the file records
//! where the block is, `LFAf`..). With LEADING=1.2 (say) every text has that leading.
use firecraft_doc::Document;
use firecraft_engine::text::{self, new_text};
use firecraft_engine::{DocState, ToolOptions};
use firecraft_raster::Rgba;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).ok_or("usage: anchor_probe OUT.png")?;
    let mut o = ToolOptions {
        fill: Some(Rgba::BLACK),
        ..ToolOptions::default()
    };
    let fonts = ["Arial", "Arial-Black", "DejaVu Sans", "Open Sans"];
    let sizes = [48.0, 96.0];
    let mut d = DocState::new(Document::new(800, 40 + 150 * 8, 72.0, Some(Rgba::WHITE)));
    let mut row = 0;
    for font in fonts {
        for size in sizes {
            o.text_style.font = font.to_owned();
            o.text_style.size = size;
            o.text_style.leading = std::env::var("LEADING").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0);
            let y = 20.0 + 150.0 * f64::from(row);
            for (x, auto) in [(20.0, false), (420.0, true)] {
                let right = if auto { x + 1.0 } else { x + 360.0 };
                let r = d.start_new_text(new_text((x, y, right, y + size), auto, &o));
                d.change_text(r, |t| text::insert(t, 0, "HH", None));
                d.commit_live_edit();
            }
            row += 1;
        }
    }
    let mut doc = d.doc.clone();
    for l in &mut doc.layers {
        for cell in &mut l.cells {
            for e in cell {
                if let firecraft_doc::ElementKind::Text(t) = &mut e.kind {
                    t.cached = None;
                }
            }
        }
    }
    std::fs::write(out, firecraft_io::save_fireworks_png(&doc)?)?;
    Ok(())
}
