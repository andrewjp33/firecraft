//! Textures scaled and turned with their objects, for checking against Fireworks MX
//! (tools/fwmx-oracle): what FireCraft writes for it must draw as FireCraft draws.
//!   texture_scale_probe <out-dir>
//! Writes probe.png (Fireworks PNG) and probe_fc.png (FireCraft's render).
use firecraft_doc::{Attributes, Document, Element, ElementKind, Fill, Path, RectShape, Stroke, Texture};
use firecraft_raster::Rgba;
use firecraft_raster::transform::{Affine, Resample};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::path::PathBuf::from(std::env::args().nth(1).ok_or("out dir")?);
    // Uneven, so a wrong position, size or direction shows.
    let mask = (0..24 * 20u32).map(|i| if i % 24 < 5 || i / 24 < 3 { 0 } else { ((i * 7) % 200 + 55) as u8 }).collect();
    let tile = Texture::new("Grid", 24, 20, mask).ok_or("tile")?;
    let lin = |a: f64, b: f64, c: f64, d: f64| Affine { a, b, c, d, ..Affine::IDENTITY };
    let turn = |deg: f64, k: f64| {
        let (s, c) = deg.to_radians().sin_cos();
        lin(c * k, s * k, -s * k, c * k)
    };
    let cases = [
        Affine::IDENTITY,
        lin(0.5, 0.0, 0.0, 0.5),
        lin(0.37, 0.0, 0.0, 0.37),
        lin(1.6, 0.0, 0.0, 0.7),
        lin(-1.0, 0.0, 0.0, 1.0),
        turn(90.0, 1.0),
        turn(30.0, 1.0),
        lin(1.0, 0.0, 0.5, 1.0),
    ];
    let mut doc = Document::new(760, 640, 72.0, Some(Rgba::WHITE));
    let cell = doc.layers[0].elements_mut(0).ok_or("cell")?;
    for (k, m) in cases.iter().enumerate() {
        for row in 0..4 {
            // Fill; transparent fill; textured pencil stroke; both.
            let (filled, stroked) = (row != 2, row >= 2);
            let r = RectShape::new(-40.3, -30.6, 39.7, 29.4, 0.0);
            let mut stroke = Stroke::from_preset(Rgba::new(180, 20, 20, 255), 0, 12.0);
            stroke.set_texture_amount(900);
            stroke.texture = Some(tile.clone());
            let mut e = Element::new(ElementKind::Path(Path {
                contours: vec![r.contour()],
                rect: Some(r),
                stroke: stroked.then_some(stroke),
                fill: filled.then(|| Fill {
                    color: Rgba::new(20, 60, 200, 255),
                    category: "fc_Solid".into(),
                    anti_alias: true,
                    feather: 0,
                    gradient: None,
                    pattern: None,
                    dither: None,
                    dither_transparent: false,
                    texture: Some(tile.clone()),
                    texture_amount: 800,
                    texture_transparent: row == 1,
                }),
                ..Path::default()
            }));
            e.transform_attrs(m, Resample::Bilinear, Attributes::SCALE.with_textures(true));
            let (col, line) = (k % 4, k / 4);
            e.translate(95.0 + col as f64 * 190.0, 80.0 + (line * 4 + row) as f64 * 80.0);
            cell.push(e);
        }
    }
    std::fs::write(out.join("probe.png"), firecraft_io::save_fireworks_png(&doc)?)?;
    std::fs::write(out.join("probe_fc.png"), firecraft_io::encode_png(&doc.render(0), 72.0)?)?;
    Ok(())
}
