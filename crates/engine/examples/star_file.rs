//! Auto Shapes for checking in Fireworks CS6: star_file <folder> [a Star saved by CS6] saves
//! star.png (as CS6 inserts one at 200, 200), turned.png (turned 30 degrees and widened) and
//! edited.png (CS6's own, reshaped here), and prints what each control point dragged by 17, 11
//! and -30, 20 should give in each: "== file point dx,dy", its control points, its nodes.
use firecraft_doc::auto_shape;
use firecraft_doc::{ElementKind, Path};
use firecraft_engine::{DocState, ElementRef, ToolOptions};
use firecraft_raster::{Rgba, transform::Affine};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn outline(d: &DocState, r: ElementRef) -> Option<&Path> {
    let ElementKind::Group(parts) = &d.element(r)?.kind else { return None };
    match &parts.first()?.kind {
        ElementKind::Path(p) => Some(p),
        _ => None,
    }
}

fn report(name: &str, d: &DocState, r: ElementRef) {
    for h in d.shape_handles(r) {
        for (dx, dy) in [(17.0, 11.0), (-30.0, 20.0)] {
            let mut e = DocState::new(d.doc.clone());
            e.drag_shape_handle(r, h.index, (h.x + dx, h.y + dy));
            println!("== {name} {} {dx},{dy}", h.index);
            let points: Vec<String> = e.shape_handles(r).iter().map(|h| format!("{:.2},{:.2}", h.x, h.y)).collect();
            println!("CP {}", points.join(" "));
            let nodes = outline(&e, r).and_then(|p| p.contours.first()).map(|c| c.points.clone()).unwrap_or_default();
            let nodes: Vec<String> = nodes
                .iter()
                .map(|n| format!("{:.2},{:.2},{:.2},{:.2},{:.2},{:.2}", n.x, n.y, n.x + n.pred.0, n.y + n.pred.1, n.x + n.succ.0, n.y + n.succ.1))
                .collect();
            println!("C {}", nodes.join(" "));
        }
    }
}

fn main() -> Res<()> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).ok_or("folder")?);
    let r = ElementRef::new(0, 0);
    let opts = ToolOptions { fill: Some(Rgba::new(255, 0, 0, 255)), stroke: None, ..Default::default() };
    let save = |name: &str, d: &DocState| -> Res<()> {
        std::fs::write(dir.join(name).with_extension("png"), firecraft_io::save_fireworks_png(&d.doc)?)?;
        report(name, d, r);
        Ok(())
    };
    let mut d = DocState::new(firecraft_doc::Document::new(600, 500, 72.0, Some(Rgba::WHITE)));
    d.add_star((200.0, 200.0), (200.0, 200.0), false, &opts);
    save("star", &d)?;
    if let Some(e) = d.doc.layers.first_mut().and_then(|l| l.cells.first_mut()).and_then(|c| c.first_mut()) {
        e.transform(&Affine { a: 1.3, d: 0.8, e: -90.0, f: 60.0, ..Affine::IDENTITY });
        let (s, c) = 30f64.to_radians().sin_cos();
        e.transform(&Affine { a: c, b: s, c: -s, d: c, e: 200.0, f: -110.0, ..Affine::IDENTITY });
        e.move_by(-12.0, 7.0);
    }
    save("turned", &d)?;
    if let Some(file) = std::env::args().nth(2) {
        let mut d = DocState::new(firecraft_io::open(&std::fs::read(file)?, None)?);
        for (i, to) in [(4, (100.0, 270.0)), (2, (310.0, 150.0)), (1, (215.0, 140.0))] {
            d.drag_shape_handle(r, i, to);
        }
        println!("# edited: kind {:?}", d.element(r).and_then(auto_shape::kind));
        save("edited", &d)?;
    }
    Ok(())
}
