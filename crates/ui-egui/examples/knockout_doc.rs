//! A document for measuring Drop Shadow and Inner Shadow with Knock Out (`ShadowType` 1) in
//! Fireworks MX: knockout_doc <out.png>. Four soft-edged discs with a colour ramp on a grey canvas:
//! Drop Shadow, Drop Shadow knocked out, Inner Shadow, Inner Shadow knocked out.
use firecraft_doc::{Bitmap, Document, Element, ElementKind};
use firecraft_engine::DocState;
use firecraft_raster::{Rgba, RgbaImage};

fn disc(x: i64, y: i64) -> Element {
    let mut img = RgbaImage::new(80, 80, Rgba::TRANSPARENT);
    for py in 0..80i64 {
        for px in 0..80i64 {
            let (dx, dy) = (px as f64 - 39.5, py as f64 - 39.5);
            let a = ((40.0 - (dx * dx + dy * dy).sqrt()) * 64.0).clamp(0.0, 255.0) as u8;
            if a > 0 {
                img.set(px, py, Rgba::new((px * 3) as u8, (py * 3) as u8, 255 - (px * 3) as u8, a));
            }
        }
    }
    Element::new(ElementKind::Bitmap(Bitmap { x, y, image: img }))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).ok_or("usage: knockout_doc <out.png>")?;
    let mut d = DocState::new(Document::new(460, 140, 72.0, Some(Rgba::new(200, 200, 200, 255))));
    for (i, (name, knock)) in [("Drop Shadow", false), ("Drop Shadow", true), ("Inner Shadow", false), ("Inner Shadow", true)]
        .iter()
        .enumerate()
    {
        let mut e = disc(20 + 110 * i as i64, 20);
        let mut fx = firecraft_ui_egui::effects_ui::new_effect(name).ok_or("no effect")?;
        if *knock {
            fx.set("ShadowType", "1");
        }
        e.effects = vec![fx];
        if let Some(cell) = d.doc.layers.get_mut(0).and_then(|l| l.elements_mut(0)) {
            cell.push(e);
        }
    }
    std::fs::write(&out, firecraft_io::save_fireworks_png(&d.doc)?)?;
    println!("-> {out}");
    Ok(())
}
