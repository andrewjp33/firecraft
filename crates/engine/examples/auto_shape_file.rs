//! Auto Shapes for checking in Fireworks CS6: auto_shape_file <folder> [<shape name> [<file saved by
//! CS6 with that shape>]]. For each shape (or the one named) it saves <slug>.png (as CS6 inserts
//! one at 200, 200) and <slug>_turned.png (turned 30 degrees and widened), and with a file,
//! <slug>_edited.png (CS6's own, reshaped here). It prints what each control point dragged by
//! 17, 11, by -30, 20 and by 0, 0 (a click) should give in each: "== file point dx,dy", its control
//! points and their names, then each contour's nodes.
use firecraft_doc::auto_shape::{self, Keys, ShapeKind};
use firecraft_doc::ElementKind;
use firecraft_engine::{DocState, ElementRef, ToolOptions};
use firecraft_raster::{Rgba, transform::Affine};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn report(name: &str, d: &DocState, r: ElementRef) {
    for h in d.shape_handles(r) {
        for (dx, dy) in [(17.0, 11.0), (-30.0, 20.0), (0.0, 0.0)] {
            let mut e = DocState::new(d.doc.clone());
            // A drag the control point doesn't take is a click, as in the canvas.
            let dragged = (dx != 0.0 || dy != 0.0) && e.drag_shape_handle(r, h.index, (h.x + dx, h.y + dy), Keys::default());
            if !dragged && !e.click_shape_handle(r, h.index, Keys::default()) {
                continue;
            }
            println!("== {name} {} {dx},{dy}", h.index);
            let Some(el) = e.element(r) else { continue };
            let names: Vec<String> = auto_shape::point_names(el);
            let points: Vec<String> = auto_shape::all_points(el).iter().map(|p| format!("{:.2},{:.2}", p.0, p.1)).collect();
            println!("CP {} | {}", points.join(" "), names.join(" "));
            let ElementKind::Group(parts) = &el.kind else { continue };
            // In the file's order, as Fireworks numbers them (FireCraft keeps them the other way).
            for part in parts.iter().rev() {
                let ElementKind::Path(p) = &part.kind else { continue };
                for c in &p.contours {
                    let nodes: Vec<String> = c
                        .points
                        .iter()
                        .map(|n| format!("{:.2},{:.2},{:.2},{:.2},{:.2},{:.2}", n.x, n.y, n.x + n.pred.0, n.y + n.pred.1, n.x + n.succ.0, n.y + n.succ.1))
                        .collect();
                    println!("C {}", nodes.join(" "));
                }
            }
        }
    }
}

fn slug(kind: ShapeKind) -> String {
    kind.name().to_lowercase().replace([' ', '-'], "_")
}

fn main() -> Res<()> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).ok_or("folder")?);
    let only = std::env::args().nth(2);
    let r = ElementRef::new(0, 0);
    let opts = ToolOptions { fill: Some(Rgba::new(255, 0, 0, 255)), stroke: None, ..Default::default() };
    let save = |name: &str, d: &DocState| -> Res<()> {
        std::fs::write(dir.join(name).with_extension("png"), firecraft_io::save_fireworks_png(&d.doc)?)?;
        report(name, d, r);
        Ok(())
    };
    for kind in ShapeKind::ALL.into_iter().filter(|k| only.as_deref().is_none_or(|n| n == k.name())) {
        let mut d = DocState::new(firecraft_doc::Document::new(600, 500, 72.0, Some(Rgba::WHITE)));
        d.add_auto_shape(kind, (200.0, 200.0), (200.0, 200.0), Keys::default(), &opts);
        save(&slug(kind), &d)?;
        if let Some(e) = d.doc.layers.first_mut().and_then(|l| l.cells.first_mut()).and_then(|c| c.first_mut()) {
            e.transform(&Affine { a: 1.3, d: 0.8, e: -90.0, f: 60.0, ..Affine::IDENTITY });
            let (s, c) = 30f64.to_radians().sin_cos();
            e.transform(&Affine { a: c, b: s, c: -s, d: c, e: 200.0, f: -110.0, ..Affine::IDENTITY });
            e.move_by(-12.0, 7.0);
        }
        save(&format!("{}_turned", slug(kind)), &d)?;
        if let (Some(_), Some(file)) = (&only, std::env::args().nth(3)) {
            let mut d = DocState::new(firecraft_io::open(&std::fs::read(file)?, None)?);
            println!("# edited: kind {:?}", d.element(r).and_then(auto_shape::kind));
            // Two control points dragged, one clicked.
            let h = d.shape_handles(r);
            for (h, by) in h.iter().take(2).zip([(25.0, -15.0), (-12.0, 30.0)]) {
                d.drag_shape_handle(r, h.index, (h.x + by.0, h.y + by.1), Keys::default());
            }
            d.click_shape_handle(r, 0, Keys::default());
            save(&format!("{}_edited", slug(kind)), &d)?;
        }
    }
    Ok(())
}
