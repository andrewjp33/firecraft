//! A document for checking which font names Fireworks MX on Windows finds: font_name_probe
//! OUT.png. Each line's text says how its font is recorded (`FONs`, `BOLb`, `ITLb`), and the texts
//! are saved without their stored images, so Fireworks MX lays every line out with what it finds.
//! Uses fonts every Windows has (Arial, Arial Black, Times New Roman); written on a computer
//! without them, so FireCraft keeps the names exactly as given.
use firecraft_doc::Document;
use firecraft_engine::text::{self, new_text};
use firecraft_engine::{DocState, ToolOptions};
use firecraft_raster::Rgba;

/// (font name, bold, italic) as recorded.
const LINES: [(&str, bool, bool); 12] = [
    ("Arial", false, false),
    ("Arial", true, false),
    ("Arial Bold", false, false),
    ("Arial-BoldMT", false, false),
    ("Arial", false, true),
    ("Arial Italic", false, false),
    ("Arial", true, true),
    ("Arial Bold Italic", false, false),
    ("Arial Black", false, false),
    ("Times New Roman", true, false),
    ("Times New Roman Bold", false, false),
    ("TimesNewRomanPS-BoldMT", false, false),
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).ok_or("usage: font_name_probe OUT.png")?;
    let mut o = ToolOptions {
        fill: Some(Rgba::BLACK),
        ..ToolOptions::default()
    };
    o.text_style.size = 24.0;
    let mut d = DocState::new(Document::new(800, 40 + 45 * LINES.len() as u32, 72.0, Some(Rgba::WHITE)));
    for (i, (font, bold, italic)) in LINES.iter().enumerate() {
        let y = 20.0 + 45.0 * i as f64;
        let label = format!(
            "{}. \"{font}\"{}{}",
            i + 1,
            if *bold { " + Bold" } else { "" },
            if *italic { " + Italic" } else { "" }
        );
        let r = d.start_new_text(new_text((20.0, y, 780.0, y + 24.0), false, &o));
        d.change_text(r, |t| {
            text::insert(t, 0, &label, None);
            for run in &mut t.runs {
                run.font = (*font).to_owned();
                run.bold = *bold;
                run.italic = *italic;
            }
        });
        d.commit_live_edit();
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
