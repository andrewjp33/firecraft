//! Where Fireworks CS puts FireCraft's text when it lays it out itself: baseline_probe OUT.png.
//! Rows of "Hdxg" in DejaVu Sans, Open Sans Light and Open Sans Extrabold at 24 and 48 px, a
//! dragged block (CS box) at x 20 and a click (CS point text) at x 420, row i at y 20 + 150 i.
//! Compare FireCraft's render with Fireworks CS's re-layout (probes/text_fonts/relayout.jsf).
//! With LINES=2 each text is two lines (and LEADING=1.2, say, sets their leading).
use firecraft_doc::Document;
use firecraft_engine::text::{self, new_text};
use firecraft_engine::{DocState, ToolOptions};
use firecraft_raster::Rgba;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).ok_or("usage: baseline_probe OUT.png")?;
    let mut o = ToolOptions {
        fill: Some(Rgba::BLACK),
        ..ToolOptions::default()
    };
    let fonts = [("DejaVu Sans", "Book"), ("Open Sans", "Light"), ("Open Sans", "Extrabold")];
    let sizes = [24.0, 48.0];
    let mut d = DocState::new(Document::new(800, 40 + 150 * 6, 72.0, Some(Rgba::WHITE)));
    let mut row = 0;
    for (family, style) in fonts {
        for size in sizes {
            text::set_family(&mut o.text_style, family);
            text::set_style(&mut o.text_style, style);
            o.text_style.size = size;
            o.text_style.leading = std::env::var("LEADING").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0);
            let y = 20.0 + 150.0 * f64::from(row);
            for (x, auto) in [(20.0, false), (420.0, true)] {
                let right = if auto { x + 1.0 } else { x + 360.0 };
                let r = d.start_new_text(new_text((x, y, right, y + size), auto, &o));
                let words = if std::env::var_os("LINES").is_some() { "Hdxg\rHdxg" } else { "Hdxg" };
                d.change_text(r, |t| text::insert(t, 0, words, None));
                d.commit_live_edit();
            }
            row += 1;
        }
    }
    std::fs::write(out, firecraft_io::save_fireworks_png(&d.doc)?)?;
    Ok(())
}
