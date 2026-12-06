//! A document for measuring Modify > Flatten Selection in Fireworks MX: overlapping objects in two
//! layers with opacity, a blend mode, a drop shadow, a stroke, a non-rectangular gradient bitmap
//! and an object partly off the canvas. flatten_doc <out.png>
//!
//! Layer 1: 0 red rectangle, 1 gradient disc bitmap (opacity 60), 2 blue ellipse (Multiply, Drop
//! Shadow). Layer 2: 0 green rectangle (opacity 70, black stroke), 1 orange rectangle partly off
//! the canvas's bottom right.
use firecraft_doc::{Bitmap, Document, Element, ElementKind};
use firecraft_engine::{DocState, ToolOptions};
use firecraft_raster::{BlendMode, Rgba, RgbaImage};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).ok_or("usage: flatten_doc <out.png>")?;
    let mut d = DocState::new(Document::new(300, 200, 72.0, Some(Rgba::WHITE)));
    let fill = |c, stroke| ToolOptions {
        fill: Some(c),
        stroke,
        stroke_size: 4,
        ..Default::default()
    };
    d.add_shape((20.0, 20.0, 120.0, 100.0), false, &fill(Rgba::new(220, 60, 40, 255), None));
    // A disc with a colour ramp, soft-edged, on transparency.
    let mut img = RgbaImage::new(80, 80, Rgba::TRANSPARENT);
    for y in 0..80i64 {
        for x in 0..80i64 {
            let (dx, dy) = (x as f64 - 39.5, y as f64 - 39.5);
            let r = (dx * dx + dy * dy).sqrt();
            let a = ((40.0 - r) * 64.0).clamp(0.0, 255.0) as u8;
            if a > 0 {
                img.set(x, y, Rgba::new((x * 3) as u8, (y * 3) as u8, 255 - (x * 3) as u8, a));
            }
        }
    }
    let mut disc = Element::new(ElementKind::Bitmap(Bitmap { x: 60, y: 40, image: img }));
    disc.opacity = 60.0;
    if let Some(cell) = d.doc.layers.get_mut(0).and_then(|l| l.elements_mut(0)) {
        cell.push(disc);
    }
    d.add_shape((100.0, 60.0, 200.0, 160.0), true, &fill(Rgba::new(40, 90, 220, 255), None));
    d.set_blend(BlendMode::Multiply);
    let shadow = firecraft_ui_egui::effects_ui::new_effect("Drop Shadow").ok_or("no Drop Shadow")?;
    d.set_effects(vec![shadow], "Add Effect");
    d.new_layer();
    d.add_shape(
        (150.0, 20.0, 280.0, 80.0),
        false,
        &fill(Rgba::new(40, 180, 90, 255), Some(Rgba::BLACK)),
    );
    d.set_opacity(70.0, false);
    d.add_shape((250.0, 150.0, 340.0, 230.0), false, &fill(Rgba::new(240, 150, 20, 255), None));
    std::fs::write(&out, firecraft_io::save_fireworks_png(&d.doc)?)?;
    println!("-> {out}");
    // A second document: a 60 x 60 bitmap whose pixels are only its middle 20 x 20 (does the
    // flattened bitmap keep the transparent margin?), and a hidden rectangle.
    let mut d = DocState::new(Document::new(200, 150, 72.0, Some(Rgba::WHITE)));
    let mut img = RgbaImage::new(60, 60, Rgba::TRANSPARENT);
    for y in 20..40 {
        for x in 20..40 {
            img.set(x, y, Rgba::new(30, 160, 200, 200));
        }
    }
    if let Some(cell) = d.doc.layers.get_mut(0).and_then(|l| l.elements_mut(0)) {
        cell.push(Element::new(ElementKind::Bitmap(Bitmap { x: 10, y: 20, image: img })));
    }
    d.add_shape((100.0, 30.0, 150.0, 80.0), false, &fill(Rgba::new(200, 40, 160, 255), None));
    if let Some(e) = d.doc.layers.get_mut(0).and_then(|l| l.elements_mut(0)).and_then(|c| c.last_mut()) {
        e.visible = false;
    }
    let out_b = out.replace(".png", "_b.png");
    std::fs::write(&out_b, firecraft_io::save_fireworks_png(&d.doc)?)?;
    println!("-> {out_b}");
    Ok(())
}
