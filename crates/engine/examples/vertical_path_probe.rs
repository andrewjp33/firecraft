//! Vertical, right-to-left and on-path texts as FireCraft makes them, to see how Fireworks CS
//! reads them: vertical_path_probe OUT.png. With NO_IMAGES set the texts are saved without their
//! stored images, so Fireworks lays them out itself; with MX_TEXT the document's Text is Legacy.
//!
//! Rows: vertical with columns right to left, vertical left to right, horizontal right to left;
//! in each, clicks aligned left, center and right, then dragged blocks the same. Below, text on an
//! ellipse in the four orientations, the last two with an offset of 60. FONT and SIZE set the font.
use firecraft_doc::{Document, Element, ElementKind, TextPath};
use firecraft_engine::text::{self, new_text};
use firecraft_engine::{DocState, ToolOptions};
use firecraft_raster::Rgba;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).ok_or("usage: vertical_path_probe OUT.png")?;
    let env = |k: &str| std::env::var(k).ok();
    let size: f64 = env("SIZE").and_then(|v| v.parse().ok()).unwrap_or(30.0);
    let mut o = ToolOptions {
        fill: Some(Rgba::BLACK),
        ..ToolOptions::default()
    };
    text::set_family(&mut o.text_style, &env("FONT").unwrap_or_else(|| "DejaVu Sans".into()));
    o.text_style.size = size;
    o.text_style.leading = env("LEADING").and_then(|v| v.parse().ok()).unwrap_or(1.2);
    let mut d = DocState::new(Document::new(1200, 1000, 72.0, Some(Rgba::WHITE)));
    for (row, orientation) in [1u8, 3, 2].into_iter().enumerate() {
        for k in 0..6u8 {
            let (x, y) = (40.0 + 195.0 * f64::from(k), 20.0 + 200.0 * row as f64);
            let auto = k < 3;
            o.text_style.align = k % 3;
            let rect = if auto { (x, y, x + 1.0, y + size) } else { (x, y, x + 150.0, y + 170.0) };
            let r = d.start_new_text(new_text(rect, auto, &o));
            d.change_text(r, |t| text::insert(t, 0, "Hdxg\rFgh", None));
            d.commit_live_edit();
            d.selection = vec![r];
            d.set_text_orientation(orientation);
            if !auto {
                d.change_text(r, |t| {
                    t.auto_width = false;
                    t.rect = rect;
                });
                d.commit_live_edit();
            }
        }
    }
    o.text_style.align = 0;
    for mode in 0..4u8 {
        let x = 40.0 + 290.0 * f64::from(mode);
        let oval = d.doc.layers[0].cells[0].len();
        d.add_shape((x, 720.0, x + 250.0, 860.0), true, &o);
        let path = match d.doc.layers[0].elements_mut(0) {
            Some(cell) => cell.remove(oval),
            None => return Err("no cell".into()),
        };
        let r = d.start_new_text(new_text((x, 640.0, x + 1.0, 640.0 + size), true, &o));
        d.change_text(r, |t| {
            text::insert(t, 0, "On a path", None);
            t.path = Some(TextPath {
                mode,
                offset: if mode > 1 { 60.0 } else { 0.0 },
                path: Box::new(path.clone()),
            });
        });
        d.commit_live_edit();
    }
    let mut doc = d.doc.clone();
    doc.mx_text = env("MX_TEXT").is_some();
    if env("NO_IMAGES").is_some() {
        let drop_image = |e: &mut Element| {
            if let ElementKind::Text(t) = &mut e.kind {
                t.cached = None;
            }
        };
        doc.layers.iter_mut().flat_map(|l| &mut l.cells).flatten().for_each(drop_image);
    }
    std::fs::write(out, firecraft_io::save_fireworks_png(&doc)?)?;
    Ok(())
}
