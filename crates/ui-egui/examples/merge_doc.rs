//! Documents for measuring Modify > Merge Down and Flatten Layers in Fireworks MX:
//! merge_doc <dir>, writes <dir>/merge.png and <dir>/layers.png.
//!
//! merge.png, 300 x 200 (bottom first, as FireCraft counts):
//! * Layer 1: 0 "base" bitmap (ramp, 40,30 120 x 100), 1 "disc" bitmap (soft disc, 140,60
//!   80 x 80, opacity 60), 2 red rectangle (100,20 to 200,90), 3 blue ellipse (60,80 to 160,180,
//!   Multiply, Drop Shadow).
//! * Layer 2: 0 green rectangle (180,100 to 280,180, opacity 70, stroke), 1 "top" bitmap (purple,
//!   230,20 50 x 50, Drop Shadow), 2 orange rectangle (200,40 to 260,120).
//!
//! layers.png, 200 x 150: Layer 1 (a rectangle), Layer 2 hidden (a rectangle), Layer 3 locked (a
//! rectangle), Layer 4 (the current layer: a bitmap and a rectangle), the Web Layer.
use firecraft_doc::{Bitmap, Document, Element, ElementKind};
use firecraft_engine::{DocState, ToolOptions};
use firecraft_raster::{BlendMode, Rgba, RgbaImage};

fn push(d: &mut DocState, layer: usize, e: Element) {
    if let Some(cell) = d.doc.layers.get_mut(layer).and_then(|l| l.elements_mut(0)) {
        cell.push(e);
    }
}

fn named(mut e: Element, name: &str) -> Element {
    e.name = Some(name.into());
    e
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).ok_or("usage: merge_doc <dir>")?);
    let fill = |c, stroke| ToolOptions {
        fill: Some(c),
        stroke,
        stroke_size: 4,
        ..Default::default()
    };
    let shadow = || firecraft_ui_egui::effects_ui::new_effect("Drop Shadow").ok_or("no Drop Shadow");

    let mut d = DocState::new(Document::new(300, 200, 72.0, Some(Rgba::WHITE)));
    let mut base = RgbaImage::new(120, 100, Rgba::TRANSPARENT);
    for y in 0..100i64 {
        for x in 0..120i64 {
            base.set(x, y, Rgba::new((x * 2) as u8, 120, (y * 2) as u8, 255));
        }
    }
    push(&mut d, 0, named(Element::new(ElementKind::Bitmap(Bitmap { x: 40, y: 30, image: base })), "base"));
    let mut disc = RgbaImage::new(80, 80, Rgba::TRANSPARENT);
    for y in 0..80i64 {
        for x in 0..80i64 {
            let (dx, dy) = (x as f64 - 39.5, y as f64 - 39.5);
            let a = ((40.0 - (dx * dx + dy * dy).sqrt()) * 64.0).clamp(0.0, 255.0) as u8;
            if a > 0 {
                disc.set(x, y, Rgba::new((x * 3) as u8, (y * 3) as u8, 255 - (x * 3) as u8, a));
            }
        }
    }
    let mut disc = named(Element::new(ElementKind::Bitmap(Bitmap { x: 140, y: 60, image: disc })), "disc");
    disc.opacity = 60.0;
    push(&mut d, 0, disc);
    d.add_shape((100.0, 20.0, 200.0, 90.0), false, &fill(Rgba::new(220, 60, 40, 255), None));
    d.add_shape((60.0, 80.0, 160.0, 180.0), true, &fill(Rgba::new(40, 90, 220, 255), None));
    d.set_blend(BlendMode::Multiply);
    d.set_effects(vec![shadow()?], "Add Effect");
    d.new_layer();
    d.add_shape(
        (180.0, 100.0, 280.0, 180.0),
        false,
        &fill(Rgba::new(40, 180, 90, 255), Some(Rgba::BLACK)),
    );
    d.set_opacity(70.0, false);
    let top = Element::new(ElementKind::Bitmap(Bitmap {
        x: 230,
        y: 20,
        image: RgbaImage::new(50, 50, Rgba::new(150, 40, 200, 255)),
    }));
    d.add_element(named(top, "top"), "Add");
    d.set_effects(vec![shadow()?], "Add Effect");
    d.add_shape((200.0, 40.0, 260.0, 120.0), false, &fill(Rgba::new(240, 150, 20, 255), None));
    std::fs::write(dir.join("merge.png"), firecraft_io::save_fireworks_png(&d.doc)?)?;

    let mut d = DocState::new(Document::new(200, 150, 72.0, Some(Rgba::WHITE)));
    let colors = [
        Rgba::new(220, 60, 40, 255),
        Rgba::new(40, 180, 90, 255),
        Rgba::new(40, 90, 220, 255),
        Rgba::new(240, 150, 20, 255),
    ];
    for (i, c) in colors.iter().enumerate() {
        if i > 0 {
            d.new_layer();
        }
        let x = 10.0 + 40.0 * i as f64;
        d.add_shape((x, 10.0 + 20.0 * i as f64, x + 60.0, 70.0 + 20.0 * i as f64), false, &fill(*c, None));
    }
    let bitmap = Element::new(ElementKind::Bitmap(Bitmap {
        x: 120,
        y: 100,
        image: RgbaImage::new(40, 30, Rgba::new(150, 40, 200, 255)),
    }));
    push(&mut d, 3, named(bitmap, "bitmap"));
    if let Some(l) = d.doc.layers.get_mut(1) {
        l.visible = false;
    }
    if let Some(l) = d.doc.layers.get_mut(2) {
        l.locked = true;
    }
    d.doc.current_layer = 3;
    std::fs::write(dir.join("layers.png"), firecraft_io::save_fireworks_png(&d.doc)?)?;
    println!("-> {}", dir.display());
    Ok(())
}
