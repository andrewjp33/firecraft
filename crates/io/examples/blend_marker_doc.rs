//! A bitmap, a path and a group, each once with Color and once with Color (classic), over a
//! background, to check that Fireworks opens files with FireCraft's `FCBi`: blend_marker_doc <out>
use firecraft_doc::{BezierPoint, Bitmap, Contour, Document, Element, ElementKind, Fill, Path};
use firecraft_raster::{BlendMode, Rgba, RgbaImage};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).ok_or("usage: blend_marker_doc <out.png>")?;
    let bitmap = |x: i64, y: i64, w: u32, h: u32, c: Rgba| {
        Element::new(ElementKind::Bitmap(Bitmap { x, y, image: RgbaImage::new(w, h, c) }))
    };
    let orange = Rgba::new(224, 96, 16, 255);
    let mut doc = Document::new(200, 100, 72.0, None);
    let cell = doc.layers[0].elements_mut(0).ok_or("cell")?;
    cell.push(bitmap(0, 0, 200, 100, Rgba::new(160, 200, 230, 255)));
    for (row, blend) in [BlendMode::Color, BlendMode::ColorClassic].into_iter().enumerate() {
        let y = 10 + 45 * row as i64;
        let (l, t) = (70.0, y as f64);
        let corners = [(l, t), (l + 50.0, t), (l + 50.0, t + 35.0), (l, t + 35.0)];
        let path = Element::new(ElementKind::Path(Path {
            contours: vec![Contour {
                points: corners.map(|(x, y)| BezierPoint::corner(x, y)).to_vec(),
                closed: true,
            }],
            fill: Some(Fill {
                color: orange,
                category: "fc_Solid".into(),
                anti_alias: false,
                feather: 0,
                pattern: None,
                dither: None,
                dither_transparent: false,
                gradient: None,
                texture: None,
                texture_amount: 0,
                texture_transparent: false,
            }),
            ..Path::default()
        }));
        let group = Element::new(ElementKind::Group(vec![
            bitmap(130, y, 25, 35, orange),
            bitmap(155, y, 25, 35, Rgba::new(20, 160, 60, 255)),
        ]));
        for mut e in [bitmap(10, y, 50, 35, orange), path, group] {
            e.blend = blend;
            e.opacity = 80.0;
            cell.push(e);
        }
    }
    std::fs::write(&out, firecraft_io::save_fireworks_png(&doc)?)?;
    Ok(())
}
