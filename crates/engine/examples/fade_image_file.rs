//! Commands > Creative > Fade Image on the document measured in Fireworks (a red 240 x 120
//! rectangle at 60, 80 on 400 x 300): fade_image_file <folder> saves fade1.png to fade8.png, in
//! Fireworks MX's order, and fade_stroke.png (a 20 pixel blue stroke), in Classic color math.
use firecraft_engine::{DocState, ElementRef, Fade, ToolOptions};
use firecraft_raster::Rgba;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).ok_or("folder")?);
    let save = |name: String, fade: Fade, stroke: Option<Rgba>| -> Result<(), Box<dyn std::error::Error>> {
        let opts = ToolOptions {
            fill: Some(Rgba::new(255, 0, 0, 255)),
            stroke,
            stroke_size: 20,
            ..Default::default()
        };
        let mut d = DocState::new(firecraft_doc::Document::new(400, 300, 72.0, Some(Rgba::WHITE)));
        d.doc.color_math = firecraft_raster::ColorMath::Classic;
        d.add_shape((60.0, 80.0, 300.0, 200.0), false, &opts);
        d.fade_image(ElementRef::new(0, 0), fade, &opts);
        std::fs::write(dir.join(name), firecraft_io::save_fireworks_png(&d.doc)?)?;
        Ok(())
    };
    for (i, fade) in Fade::ALL.into_iter().enumerate() {
        save(format!("fade{}.png", i + 1), fade, None)?;
    }
    save("fade_stroke.png".into(), Fade::Left, Some(Rgba::new(0, 0, 255, 255)))
}
