//! A document made in FireCraft with sublayers, for checking in Fireworks: sublayers_doc OUT_DIR
//! writes new.png (nested, hidden, locked and empty ones) and frames.png (one in the second frame).
use firecraft_doc::{BezierPoint, Branch, Contour, Document, Element, ElementKind, Fill, Frame, Path, Sublayer};
use firecraft_raster::Rgba;

fn rect(x: f64, color: Rgba) -> Branch {
    let corner = |x, y| BezierPoint::corner(x, y);
    let points = vec![corner(x, 10.0), corner(x + 16.0, 10.0), corner(x + 16.0, 50.0), corner(x, 50.0)];
    Branch::Object(Box::new(Element::new(ElementKind::Path(Path {
        contours: vec![Contour { closed: true, points }],
        fill: Some(Fill {
            color,
            category: "fc_Solid".into(),
            anti_alias: true,
            feather: 0,
            pattern: None,
            dither: None,
            dither_transparent: false,
            gradient: None,
            texture: None,
            texture_amount: 0,
            texture_transparent: false,
        }),
        stroke: None,
        rect: None,
        pcl: None,
        texture_origin: None,
    }))))
}

fn sub(s: Sublayer, inside: Vec<Branch>) -> Branch {
    Branch::Sublayer(Box::new(s), inside)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::path::PathBuf::from(std::env::args().nth(1).ok_or("usage: sublayers_doc OUT_DIR")?);
    let (red, green, blue) = (Rgba::new(220, 0, 0, 255), Rgba::new(0, 160, 0, 255), Rgba::new(0, 0, 220, 255));
    let named = Sublayer::new;
    let mut doc = Document::new(200, 100, 72.0, Some(Rgba::WHITE));
    let layer = doc.layers.first_mut().ok_or("no layer")?;
    layer.put_tree(
        0,
        vec![
            rect(10.0, red),
            sub(named("Empty"), vec![]),
            sub(named("Outer"), vec![rect(30.0, green), sub(named("Inner"), vec![rect(50.0, blue)]), rect(70.0, red)]),
            sub(Sublayer { visible: false, ..named("Hidden") }, vec![rect(90.0, green)]),
            sub(Sublayer { locked: true, ..named("Locked") }, vec![rect(110.0, blue)]),
        ],
    );
    std::fs::write(out.join("new.png"), firecraft_io::save_fireworks_png(&doc)?)?;
    let mut doc = Document::new(200, 100, 72.0, Some(Rgba::WHITE));
    doc.frames = vec![Frame::default(); 2];
    let layer = doc.layers.first_mut().ok_or("no layer")?;
    layer.cells = vec![Vec::new(); 2];
    layer.put_tree(0, vec![rect(10.0, red)]);
    layer.put_tree(1, vec![rect(30.0, green), sub(named("Second"), vec![rect(50.0, blue)])]);
    std::fs::write(out.join("frames.png"), firecraft_io::save_fireworks_png(&doc)?)?;
    Ok(())
}
