use super::*;

fn numbers(s: &str) -> Vec<f64> {
    s.split([' ', ',']).filter(|v| !v.is_empty()).map(|v| v.parse().unwrap()).collect()
}

/// Every path's contours: whether closed, and each node with its handles, on the canvas.
fn outline(el: &Element) -> Vec<(bool, Vec<f64>)> {
    let ElementKind::Group(c) = &el.kind else { panic!() };
    // In the file's order, as Fireworks numbers them (FireCraft keeps them the other way round).
    let paths = c.iter().rev().filter_map(|c| if let ElementKind::Path(p) = &c.kind { Some(p) } else { None });
    let nodes = |c: &Contour| -> Vec<f64> {
        c.points.iter().flat_map(|n| [n.x, n.y, n.x + n.pred.0, n.y + n.pred.1, n.x + n.succ.0, n.y + n.succ.1]).collect()
    };
    paths.flat_map(|p| p.contours.iter().map(|c| (c.closed, nodes(c)))).collect()
}

fn star_outline(el: &Element) -> Vec<f64> {
    outline(el).remove(0).1
}

fn points(el: &Element) -> Vec<f64> {
    let cps = shape_node(&el.raw).unwrap().child("CPS").unwrap();
    cps.children.iter().flat_map(|p| [p.float_of("XLC").unwrap(), p.float_of("YLC").unwrap()]).collect()
}

fn names(el: &Element) -> Vec<String> {
    let cps = shape_node(&el.raw).unwrap().child("CPS").unwrap();
    cps.children.iter().map(|p| p.str_of("OBN").unwrap_or_default().to_owned()).collect()
}

/// A click with the tool at `x`, `y`: the shape Fireworks' script call inserts there.
fn insert(kind: ShapeKind, x: f64, y: f64) -> Element {
    create(kind, (x, y), (x, y), Keys::default(), |_| None, None)
}

fn star_at(x: f64, y: f64) -> Element {
    insert(ShapeKind::Star, x, y)
}

fn drag_by(el: &mut Element, i: usize, by: (f64, f64)) -> bool {
    let p = points(el);
    drag(el, i, (p[2 * i] + by.0, p[2 * i + 1] + by.1), Keys::default())
}

/// A shape's drags measured in Fireworks CS6 (`<name>_cs6.txt`): inserted at 200, 200, then
/// control points dragged by script. The same values, control point names and places, and nodes;
/// their handles too where `handles(case)`.
fn same_as_fireworks(kind: ShapeKind, cases: &str, handles: impl Fn(&str) -> bool) -> usize {
    let close = |a: &[f64], b: &[f64]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
    let is_rectangle = matches!(kind, ShapeKind::RoundedRectangle | ShapeKind::BeveledRectangle | ShapeKind::ChamferRectangle);
    // CS6 takes a drag that doesn't move a rectangle's corner sideways, and any drag of a spiral's
    // center, as a click.
    let step = |el: &mut Element, i: usize, by: (f64, f64)| {
        if (is_rectangle && i < 4 && by.0 == 0.0) || (kind == ShapeKind::Spiral && i == 0) {
            click(el, i, Keys::default())
        } else {
            drag_by(el, i, by)
        }
    };
    let mut count = 0;
    for line in cases.lines().filter(|l| !l.starts_with('#')) {
        let part: Vec<&str> = line.split(" | ").collect();
        if !handles(part[0]) && matches!(kind, ShapeKind::SmartPolygon | ShapeKind::Arrow) {
            continue;
        }
        let mut el = insert(kind, 200.0, 200.0);
        let case: Vec<&str> = part[0].split(' ').collect();
        match case[0] {
            "ins" => {}
            // Mouse measurements: drags and clicks one after another.
            "do" => {
                for step in part[0].trim_start_matches("do ").split("; ") {
                    // Point, what (a drag dx,dy or a click), keys held.
                    let words: Vec<&str> = step.split(' ').collect();
                    let (i, what) = (words[0].parse().unwrap(), words[1]);
                    let keys = Keys { alt: words.contains(&"alt"), shift: words.contains(&"shift"), ctrl: false };
                    let done = if what == "click" {
                        click(&mut el, i, keys)
                    } else {
                        let by = numbers(what);
                        let p = points(&el);
                        // A drag the shape doesn't take counts as a click, as in the canvas.
                        drag(&mut el, i, (p[2 * i] + by[0], p[2 * i + 1] + by[1]), keys) || click(&mut el, i, keys)
                    };
                    assert!(done || what == "click", "{line}");
                }
            }
            "seq" => {
                assert!(step(&mut el, case[1].parse().unwrap(), (-30.0, 20.0)), "{line}");
                assert!(step(&mut el, case[2].parse().unwrap(), (17.0, 11.0)), "{line}");
            }
            i => {
                let by = numbers(case[1]);
                assert!(step(&mut el, i.parse().unwrap(), (by[0], by[1])), "{line}");
            }
        }
        // A value may have spaces in it ("6; Alt/Opt-drag to split"): only its leading number counts.
        // Fireworks' own lists of tips and names (`[object FwDict]`) aren't FireCraft's, nor the
        // Arrow's limits kept while dragging (`awMin`, `atMin`).
        let ours_only = |kv: &&str| !kv.contains("=[object") && !kv.contains("={") && !kv.starts_with("awMin=") && !kv.starts_with("atMin=");
        let pairs: Vec<&str> = part[1].split(' ').filter(|kv| kv.contains('=') && ours_only(kv)).collect();
        for kv in pairs {
            let (k, v) = kv.split_once('=').unwrap();
            let v = v.trim_end_matches(';');
            let ours = text(&el, k).unwrap_or_else(|| panic!("{}: no {k}", part[0]));
            let same = match (ours.parse::<f64>(), v.parse::<f64>()) {
                (Ok(a), Ok(b)) => (a - b).abs() < 0.01,
                _ => ours == v,
            };
            assert!(same, "{}: {k} {ours}, Fireworks {v}", part[0]);
        }
        let want: Vec<&str> = part[2].split(' ').map(|n| n.trim_matches(['[', ']']).split('|').next().unwrap()).collect();
        let want: Vec<String> = want.iter().map(|n| if *n == "null" { String::new() } else { n.to_string() }).collect();
        assert_eq!(names(&el), want, "{}", part[0]);
        assert!(close(&points(&el), &numbers(part[3])), "{}: {:?} for {}", part[0], points(&el), part[3]);
        let ours = outline(&el);
        let theirs: Vec<(bool, Vec<f64>)> = part[4]
            .split(" / ")
            .flat_map(|p| p.split(" ; "))
            .map(|c| {
                let (shut, nodes) = c.split_once(' ').unwrap_or((c, ""));
                (shut == "closed", numbers(nodes))
            })
            // CS6 leaves an empty contour behind in a polygon drawn in part with a hole.
            .filter(|c| !c.1.is_empty())
            .collect();
        assert_eq!(ours.len(), theirs.len(), "{}: contours", part[0]);
        for (a, b) in ours.iter().zip(&theirs) {
            let nodes = |v: &[f64]| -> Vec<f64> { v.chunks(6).flat_map(|n| [n[0], n[1]]).collect() };
            let same = if handles(part[0]) { close(&a.1, &b.1) } else { close(&nodes(&a.1), &nodes(&b.1)) };
            assert!(a.0 == b.0 && same, "{}: {:?} for {:?}", part[0], a, b);
        }
        count += 1;
    }
    count
}

/// Every case the same, but for the handles of rounded corners once a corner was dragged: CS6
/// moves them by 0.55 of the drag where a quarter circle needs 0.45, and FireCraft keeps them
/// quarter circles.
#[test]
fn rectangles_are_fireworks_cs6s() {
    let all = |_: &str| true;
    assert_eq!(same_as_fireworks(ShapeKind::BeveledRectangle, include_str!("beveled_rectangle_cs6.txt"), all), 57);
    assert_eq!(same_as_fireworks(ShapeKind::ChamferRectangle, include_str!("chamfer_rectangle_cs6.txt"), all), 56);
    let sized = |case: &str| case == "ins" || case.starts_with("4 ") || case == "seq 4 4";
    assert_eq!(same_as_fireworks(ShapeKind::RoundedRectangle, include_str!("rounded_rectangle_cs6.txt"), sized), 64);
}

/// The arm's and the leg's ends, and the roundness, as CS6; thickness isn't measured (CS6's script
/// call refuses it).
#[test]
fn l_shape_is_fireworks_cs6s() {
    assert_eq!(same_as_fireworks(ShapeKind::LShape, include_str!("l_shape_cs6.txt"), |_| true), 37);
}

/// Sides, sections, hole, size and turn as CS6 (but split, with Alt, which its script call can't
/// do). Left out, where CS6's path disagrees with its own values: the center dragged nowhere (a
/// hole of 1, none drawn; in FireCraft a press without a move does nothing), and the hole's
/// control point dragged in a polygon drawn in part and without a hole (none, one drawn).
#[test]
fn smart_polygon_is_fireworks_cs6s() {
    let all_but = |case: &str| case != "0 0,0" && case != "seq 4 1";
    assert_eq!(same_as_fireworks(ShapeKind::SmartPolygon, include_str!("smart_polygon_cs6.txt"), all_but), 58);
}

/// A click on the polygon's center fills its hole in again.
#[test]
fn polygon_holes_close() {
    let mut el = insert(ShapeKind::SmartPolygon, 200.0, 200.0);
    assert!(!click(&mut el, 0, Keys::default()), "no hole, nothing to do");
    assert!(drag(&mut el, 0, (330.0, 300.0), Keys::default()));
    assert_eq!(value(&el, "radius1"), Some(31.0));
    assert!(click(&mut el, 0, Keys::default()));
    assert_eq!((value(&el, "radius1"), outline(&el).len()), (Some(0.0), 1));
}

/// New arrow lines take the tool's stroke; a head switched back on takes the line's.
#[test]
fn arrow_lines_take_the_stroke() {
    let red = Stroke::from_preset(firecraft_raster::Rgba::new(255, 0, 0, 255), 3, 2.0);
    let mut el = create(ShapeKind::ArrowLine, (0.0, 0.0), (100.0, 0.0), Keys::default(), |_| None, Some(red.clone()));
    // None (no stroke), then Head1, Head2, Tail and Box.
    for _ in 0..4 {
        assert!(click(&mut el, 0, Keys::default()));
    }
    let ElementKind::Group(parts) = &el.kind else { panic!() };
    for p in parts {
        let ElementKind::Path(p) = &p.kind else { panic!() };
        assert_eq!(p.stroke.as_ref(), Some(&red));
    }
}

/// Changing the sides keeps the sections where their control point is: 4 of 11, then 4 of 12.
#[test]
fn polygon_sections_stay() {
    let mut el = insert(ShapeKind::SmartPolygon, 200.0, 200.0);
    let sides_at = |n: f64| 400.0 - 200.0 * (n - 3.0) / 22.0;
    assert!(drag(&mut el, 3, (200.0, sides_at(11.0)), Keys::default()));
    assert!(drag(&mut el, 4, (400.0, 400.0 - 3.0 * 20.0), Keys::default()));
    assert_eq!((text(&el, "nodes").as_deref(), text(&el, "sides").as_deref()), (Some("11"), Some("4")));
    assert!(drag(&mut el, 3, (200.0, sides_at(12.0)), Keys::default()));
    assert_eq!((text(&el, "nodes").as_deref(), text(&el, "sides").as_deref()), (Some("12"), Some("4")));
}

#[test]
fn counts_end_tips() {
    assert_eq!(with_count("Points: 5", 7), "Points: 7");
    assert_eq!(with_count("Sides: 7; Alt/Opt-drag to split", 12), "Sides: 12; Alt/Opt-drag to split");
    assert_eq!(with_count("Sides", 4), "Sides4");
    assert_eq!(with_count("Head: 2 of 5", 3), "Head: 3 of 5");
}

/// Winding, opening and closing as CS6, the curve within its 3 decimals.
#[test]
fn spiral_is_fireworks_cs6s() {
    assert_eq!(same_as_fireworks(ShapeKind::Spiral, include_str!("spiral_cs6.txt"), |_| true), 28);
}

/// A spiral drawn smaller or larger has the same turns: it is drawn at 100 and scaled.
#[test]
fn spirals_scale() {
    let small = create(ShapeKind::Spiral, (0.0, 0.0), (50.0, 50.0), Keys::default(), |_| None, None);
    let big = insert(ShapeKind::Spiral, 0.0, 0.0);
    let (a, b) = (outline(&small), outline(&big));
    assert_eq!(a[0].1.len(), b[0].1.len());
    assert!(a[0].1.iter().zip(&b[0].1).all(|(a, b)| (a * 4.0 - b).abs() < 1e-6));
    let ElementKind::Group(parts) = &small.kind else { panic!() };
    let ElementKind::Path(p) = &parts[0].kind else { panic!() };
    assert!(p.fill.is_none() && p.stroke.as_ref().is_some_and(|s| s.diameter == 1.0), "a line, black without the tool's stroke");
}

/// A spiral drawn by a drag lies in the drag's square, its center in the middle.
#[test]
fn spirals_fill_the_drag() {
    let el = create(ShapeKind::Spiral, (190.0, 312.0), (290.0, 412.0), Keys::default(), |_| None, None);
    let nodes: Vec<f64> = outline(&el).into_iter().flat_map(|c| c.1).collect();
    let xs: Vec<f64> = nodes.chunks(6).map(|n| n[0]).collect();
    let ys: Vec<f64> = nodes.chunks(6).map(|n| n[1]).collect();
    let (x0, x1) = (xs.iter().cloned().fold(f64::MAX, f64::min), xs.iter().cloned().fold(f64::MIN, f64::max));
    let (y0, y1) = (ys.iter().cloned().fold(f64::MAX, f64::min), ys.iter().cloned().fold(f64::MIN, f64::max));
    assert!(x0 >= 189.9 && x1 <= 290.1 && y0 >= 311.9 && y1 <= 412.1, "{x0} {x1} {y0} {y1}");
    assert_eq!(all_points(&el)[0], (240.0, 362.0));
}

/// The ends as CS6 (its script call can't click, so the heads are checked on their own).
#[test]
fn arrow_line_is_fireworks_cs6s() {
    assert_eq!(same_as_fireworks(ShapeKind::ArrowLine, include_str!("arrow_line_cs6.txt"), |_| true), 20);
}

/// Each head as CS6 draws it (measured by setting `t1`, `t2` and redrawing): a click goes to the
/// next; Head2, Tail and Box are filled, None has no stroke.
#[test]
fn arrow_line_heads() {
    let mut el = insert(ShapeKind::ArrowLine, 200.0, 200.0);
    let heads = |el: &Element| outline(el).into_iter().skip(1).map(|c| (c.0, c.1.chunks(6).map(|n| (n[0], n[1])).collect::<Vec<_>>())).collect::<Vec<_>>();
    let close = |a: &[(f64, f64)], b: &[(f64, f64)]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01);
    // Head2 at the end (two clicks: Head1, then Head2), Tail at the start (three).
    for (i, n) in [(1, 1), (0, 3)] {
        for _ in 0..n {
            assert!(click(&mut el, i, Keys::default()));
        }
    }
    let h = heads(&el);
    assert!(h[0].0 && close(&h[0].1, &[(192.929, 192.929), (200.0, 200.0), (192.929, 207.071), (207.929, 207.071), (220.0, 200.0), (207.929, 192.929)]), "{:?}", h[0]);
    assert!(h[1].0 && close(&h[1].1, &[(291.34, 195.0), (300.0, 200.0), (291.34, 205.0)]), "{:?}", h[1]);
    assert_eq!(text(&el, "t1").as_deref(), Some("Tail,None,Head1,Head2,Tail,Box"));
    let ElementKind::Group(parts) = &el.kind else { panic!() };
    let painted: Vec<(bool, bool)> = parts.iter().rev().map(|p| if let ElementKind::Path(p) = &p.kind { (p.stroke.is_some(), p.fill.is_some()) } else { panic!() }).collect();
    assert_eq!(painted, [(true, false), (true, true), (true, true)]);
    // A box turns with the line; None takes the stroke away.
    assert!(click(&mut el, 0, Keys::default()));
    assert!(drag(&mut el, 1, (300.0, 260.0), Keys::default()));
    assert!(close(&heads(&el)[0].1, &[(198.787, 195.149), (195.149, 201.213), (201.213, 204.851), (204.851, 198.787)]), "{:?}", heads(&el)[0]);
    assert!(close(&heads(&el)[1].1, &[(295.146, 251.257), (300.0, 260.0), (290.001, 259.832)]), "{:?}", heads(&el)[1]);
    assert!(click(&mut el, 0, Keys::default()));
    let ElementKind::Group(parts) = &el.kind else { panic!() };
    assert!(matches!(&parts[1].kind, ElementKind::Path(p) if p.stroke.is_none() && p.fill.is_none()));
}

/// Middle line, ends, corners and quarter turns as CS6, measured with the mouse.
#[test]
fn connector_line_is_fireworks_cs6s() {
    assert_eq!(same_as_fireworks(ShapeKind::ConnectorLine, include_str!("connector_line_cs6.txt"), |_| true), 56);
}

/// Hole, cuts and reset as CS6, measured with the mouse and by moving the cuts and redrawing.
#[test]
fn doughnut_and_pie_are_fireworks_cs6s() {
    assert_eq!(same_as_fireworks(ShapeKind::Doughnut, include_str!("doughnut_cs6.txt"), |_| true), 30);
    assert_eq!(same_as_fireworks(ShapeKind::Pie, include_str!("pie_cs6.txt"), |_| true), 36);
}

/// A pie reset by its center is one disk: a path and a control point fewer, in the file too.
#[test]
fn pies_reset() {
    let mut el = insert(ShapeKind::Pie, 0.0, 0.0);
    assert!(click(&mut el, 0, Keys::default()));
    let ElementKind::Group(parts) = &el.kind else { panic!() };
    assert_eq!((parts.len(), all_points(&el).len(), handles(&el).len()), (1, 4, 4));
    assert!(drag(&mut el, 3, (200.0, 100.0), Keys::default()));
    assert_eq!(outline(&el).len(), 1);
}

/// Shift keeps an arrow line in steps of 45 degrees, drawn or dragged, as the Line tool.
#[test]
fn arrow_lines_snap() {
    let shift = Keys { shift: true, ..Keys::default() };
    let el = create(ShapeKind::ArrowLine, (100.0, 100.0), (180.0, 120.0), shift, |_| None, None);
    assert_eq!(all_points(&el), [(100.0, 100.0), (180.0, 100.0)]);
    let mut el = create(ShapeKind::ArrowLine, (100.0, 100.0), (180.0, 160.0), shift, |_| None, None);
    assert_eq!(all_points(&el)[1], (180.0, 180.0));
    assert!(drag(&mut el, 0, (90.0, 150.0), shift));
    assert_eq!(all_points(&el)[0], (90.0, 180.0));
}

/// Every part as CS6 (by script, the thickness with the mouse). Left out: the head's control point
/// dragged forward past the tip, where CS6's values go wrong (`atMin` NaN, the head as high as the
/// shaft).
#[test]
fn arrow_is_fireworks_cs6s() {
    let all_but = |case: &str| case != "4 150,5";
    assert_eq!(same_as_fireworks(ShapeKind::Arrow, include_str!("arrow_cs6.txt"), all_but), 65);
}

/// A drag counts from where it began, whatever it did on the way: the shaft's end, dragged far
/// down and then back up, lengthens the arrow and lifts the shaft, from the arrow it was.
#[test]
fn drags_count_from_their_start() {
    let el = insert(ShapeKind::Arrow, 200.0, 200.0);
    let mut moved = el.clone();
    assert!(drag_from(&mut moved, 2, (400.0, 300.0), (500.0, 500.0), Keys::default()));
    let mut moved = el.clone();
    assert!(drag_from(&mut moved, 2, (400.0, 300.0), (430.0, 260.0), Keys::default()));
    assert_eq!((value(&moved, "width"), value(&moved, "height")), (Some(230.0), Some(140.0)));
}

/// Ends and moves as CS6, measured with the mouse (a click there changes nothing measured).
#[test]
fn measure_tool_is_fireworks_cs6s() {
    assert_eq!(same_as_fireworks(ShapeKind::MeasureTool, include_str!("measure_tool_cs6.txt"), |_| true), 24);
}

/// The length in the label, its block centered on the line, rounded to whole pixels (CS6: "84 px"
/// at 229, 198, 58 by 13 for the start dragged to 217, 211).
#[test]
fn measure_labels() {
    let mut el = insert(ShapeKind::MeasureTool, 200.0, 200.0);
    assert!(drag(&mut el, 0, (217.0, 211.0), Keys::default()));
    let ElementKind::Group(parts) = &el.kind else { panic!() };
    let ElementKind::Text(t) = &parts[0].kind else { panic!("the text, on top: {parts:?}") };
    assert_eq!((t.text.as_str(), t.rect), ("84 px", (229.0, 198.0, 287.0, 211.0)));
    assert_eq!(kind(&el), Some(ShapeKind::MeasureTool));
}

/// Shift keeps a measure in steps of 45 degrees, drawn or dragged, as the Line tool; a fill colors
/// its length, and an arrow line's filled heads.
#[test]
fn measures_snap_and_take_the_fill() {
    let shift = Keys { shift: true, ..Keys::default() };
    let mut el = create(ShapeKind::MeasureTool, (100.0, 100.0), (180.0, 120.0), shift, |_| None, None);
    assert_eq!(all_points(&el)[..2], [(100.0, 100.0), (180.0, 100.0)]);
    assert!(drag(&mut el, 1, (160.0, 170.0), shift));
    assert_eq!(all_points(&el)[1], (170.0, 170.0));
    let red = firecraft_raster::Rgba::new(255, 0, 0, 255);
    let solid = |c| Fill {
        color: c,
        category: "fc_Solid".into(),
        anti_alias: true,
        feather: 0,
        gradient: None,
        pattern: None,
        dither: None,
        dither_transparent: false,
        texture: None,
        texture_amount: 0,
        texture_transparent: false,
    };
    // As a fill change does: on every painted path, then the shape painted again.
    let paint = |el: &mut Element| {
        let ElementKind::Group(parts) = &mut el.kind else { panic!() };
        for p in parts.iter_mut() {
            if let ElementKind::Path(p) = &mut p.kind {
                p.fill = Some(solid(red));
            }
        }
        assert!(repaint_members(el));
    };
    paint(&mut el);
    let ElementKind::Group(parts) = &el.kind else { panic!() };
    let (ElementKind::Text(t), ElementKind::Path(p)) = (&parts[0].kind, &parts[1].kind) else { panic!() };
    assert_eq!((t.runs[0].color, p.fill.is_none()), (red, true), "the length red, the line unfilled");
    let mut line = create(ShapeKind::ArrowLine, (0.0, 0.0), (100.0, 0.0), Keys::default(), |_| None, None);
    paint(&mut line);
    for _ in 0..2 {
        assert!(click(&mut line, 1, Keys::default()));
    }
    let ElementKind::Group(parts) = &line.kind else { panic!() };
    let fills: Vec<_> = parts.iter().rev().map(|p| if let ElementKind::Path(p) = &p.kind { p.fill.as_ref().map(|f| f.color) } else { None }).collect();
    assert_eq!(fills, [Some(red), None, Some(red)], "the line keeps the fill, the end's Tail takes it");
}

/// Clicking a corner switches all four to the next type, rounded, chamfered, beveled; with Alt
/// only that one. Dragging a corner sizes all four by as much, with Alt only that one; the corners
/// stay locked (measured with the mouse).
#[test]
fn corners_switch_with_a_click() {
    let mut el = insert(ShapeKind::RoundedRectangle, 0.0, 0.0);
    assert!(click(&mut el, 1, Keys::default()));
    assert_eq!(names(&el), ["2", "2", "2", "2", ""]);
    let alt = Keys { alt: true, ..Keys::default() };
    assert!(click(&mut el, 1, alt));
    assert_eq!(names(&el), ["2", "0", "2", "2", ""]);
    let p = points(&el);
    assert!(drag(&mut el, 0, (p[0] + 10.0, p[1]), alt));
    assert!(drag_by(&mut el, 1, (-5.0, 0.0)));
    assert_eq!(["corner0", "corner1", "corner2"].map(|k| value(&el, k)), [Some(52.5), Some(42.5), Some(42.5)]);
    assert_eq!(text(&el, "locked").as_deref(), Some("true"));
    assert!(!drag_by(&mut el, 2, (0.0, 30.0)), "not along the side: a click, when let go");
    assert!(!click(&mut el, 4, Keys::default()), "the size's control point has no click");
}

/// Alt-dragging a cut adds one there: a doughnut gets a slice more, a pie too (CS6's pie loses its
/// last slice instead); a click on the center takes a doughnut back to its first two cuts.
#[test]
fn alt_drags_add_cuts() {
    let alt = Keys { alt: true, ..Keys::default() };
    let mut el = insert(ShapeKind::Doughnut, 200.0, 200.0);
    assert!(drag(&mut el, 2, (317.0, 211.0), alt));
    assert_eq!((all_points(&el).len(), outline(&el).len()), (5, 2));
    let mut pie = insert(ShapeKind::Pie, 200.0, 200.0);
    assert!(drag(&mut pie, 3, (370.0, 360.0), alt));
    assert_eq!((all_points(&pie).len(), outline(&pie).len()), (6, 3));
    assert!(click(&mut el, 0, Keys::default()));
    assert_eq!((all_points(&el).len(), outline(&el).len(), value(&el, "radius1")), (4, 1, Some(0.0)));
}

/// Alt with the sides' control point splits a polygon into a piece per side; without, it's whole.
#[test]
fn polygons_split() {
    let alt = Keys { alt: true, ..Keys::default() };
    let mut el = insert(ShapeKind::SmartPolygon, 200.0, 200.0);
    assert!(drag_by(&mut el, 3, (17.0, 11.0)));
    assert!(drag(&mut el, 3, (200.0, 372.0), alt));
    assert_eq!((text(&el, "split").as_deref(), outline(&el).len(), names(&el)[3].as_str()), (Some("true"), 6, "split"));
    assert!(drag(&mut el, 3, (200.0, 372.0), Keys::default()));
    assert_eq!((text(&el, "split").as_deref(), outline(&el).len()), (Some("false"), 1));
}

/// A drag draws the box; Shift a square, Alt around the start.
#[test]
fn rectangles_take_the_drag() {
    let el = create(ShapeKind::BeveledRectangle, (10.0, 20.0), (110.0, 60.0), Keys::default(), |_| None, None);
    assert_eq!(["width", "height", "corner0"].map(|k| value(&el, k)), [Some(100.0), Some(40.0), Some(10.0)]);
    let keys = Keys { shift: true, alt: true, ctrl: false };
    let el = create(ShapeKind::BeveledRectangle, (10.0, 20.0), (40.0, 30.0), keys, |_| None, None);
    assert_eq!(["width", "height"].map(|k| value(&el, k)), [Some(60.0), Some(60.0)]);
    assert_eq!(handles(&el)[4], Handle { index: 4, x: 50.0, y: 60.0 });
}

/// Every drag measured in Fireworks CS6: the same values, control points and nodes.
#[test]
fn star_is_fireworks_cs6s() {
    let mut cases = 0;
    for line in include_str!("star_cs6.txt").lines().filter(|l| !l.starts_with('#')) {
        let part: Vec<&str> = line.split(" | ").collect();
        let mut el = star_at(200.0, 200.0);
        if part[0] != "-" {
            for step in part[0].split("; ") {
                let (i, by) = step.split_once(' ').unwrap();
                let (i, by) = (i.parse::<usize>().unwrap(), numbers(by));
                // The points' control point starts lower in a star nobody has dragged yet.
                let at = if points(&el)[9] > 391.4 && i == 4 && !part[0].contains(';') { (200.0, 388.0) } else { (points(&el)[2 * i], points(&el)[2 * i + 1]) };
                assert!(drag(&mut el, i, (at.0 + by[0], at.1 + by[1]), Keys::default()), "{line}");
            }
        }
        let got = ["radius0", "radius1", "round0", "round1", "nodes"].map(|k| value(&el, k).unwrap());
        let close = |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.02);
        assert!(close(&got, &numbers(part[1])), "{}: {got:?} for {}", part[0], part[1]);
        let (cps, want) = (points(&el), numbers(part[2]));
        if part[0] != "-" {
            assert!(cps.len() == want.len() && close(&cps, &want), "{}: {cps:?} for {want:?}", part[0]);
        }
        assert!(close(&star_outline(&el), &numbers(part[3])), "{}: {:?} for {}", part[0], star_outline(&el), part[3]);
        cases += 1;
    }
    assert_eq!(cases, 36);
}

/// Three points with flat inner corners, rounded: no spikes (Fireworks CS6 draws them).
#[test]
fn flat_corners_stay_sharp() {
    let mut el = star_at(200.0, 200.0);
    for (i, to) in [(4, (200.0, 399.0)), (3, (300.0, 335.0))] {
        assert!(drag(&mut el, i, to, Keys::default()));
    }
    assert_eq!((value(&el, "nodes"), value(&el, "round1")), (Some(3.0), Some(35.0)));
    assert!(star_outline(&el).iter().all(|v| (190.0..410.0).contains(v)), "{:?}", star_outline(&el));
}

/// The drag that draws one: a square from where it began toward the pointer, or around it.
#[test]
fn placed_by_the_drag() {
    let at = |a, b, c| star::Star::placed(a, b, c);
    assert_eq!(at((100.0, 100.0), (220.0, 200.0), false), (160.0, 160.0, 60.0));
    assert_eq!(at((100.0, 100.0), (60.0, 180.0), false), (60.0, 140.0, 40.0));
    assert_eq!(at((100.0, 100.0), (100.0, 40.0), false), (70.0, 70.0, 30.0));
    assert_eq!(at((100.0, 100.0), (130.0, 110.0), true), (100.0, 100.0, 30.0));
    assert_eq!(at((10.0, 20.0), (10.0, 20.0), false), (110.0, 120.0, 100.0));
}

/// Moved, turned and stretched, a shape's control points stay on it, and dragging one reshapes
/// it in place.
#[test]
fn transforms_take_the_control_points_along() {
    let mut el = star_at(100.0, 100.0);
    el.translate(30.0, -20.0);
    assert_eq!((points(&el)[0], points(&el)[1]), (330.0 - 100.0, 80.0));
    let turn = Affine { a: 0.0, b: 1.0, c: -1.0, d: 0.0, e: 400.0, f: 0.0, ..Affine::IDENTITY };
    let stretch = Affine { a: 2.0, ..Affine::IDENTITY };
    for m in [turn, stretch] {
        el.transform(&m);
    }
    let h = handles(&el);
    assert_eq!(h.len(), 5, "the center is hidden");
    let tip = star_outline(&el);
    assert!((tip[0] - h[0].x).abs() < 1e-3 && (tip[1] - h[0].y).abs() < 1e-3, "{tip:?} {h:?}");
    let before = outline(&el);
    for (i, h) in handles(&el).iter().enumerate().take(4) {
        assert!(drag(&mut el, i, (h.x, h.y), Keys::default()));
    }
    assert_eq!(outline(&el).len(), before.len());
    let same = outline(&el).iter().zip(&before).all(|(a, b)| a.1.iter().zip(&b.1).all(|(a, b)| (a - b).abs() < 1e-2));
    assert!(same, "a drag that goes nowhere changes nothing");
    // A rectangle likewise.
    let mut el = insert(ShapeKind::ChamferRectangle, 100.0, 100.0);
    el.transform(&turn);
    let before = outline(&el);
    // (A corner not moved along its side is a click, so the rectangle takes no drag at all.)
    for h in handles(&el) {
        drag(&mut el, h.index, (h.x, h.y), Keys::default());
    }
    let same = outline(&el).iter().zip(&before).all(|(a, b)| a.1.iter().zip(&b.1).all(|(a, b)| (a - b).abs() < 1e-2));
    assert!(same, "{:?} {:?}", outline(&el), before);
}

/// What Fireworks CS6 needs to let a new star's control points be dragged: its limits among its
/// values, and a script complete in itself.
#[test]
fn new_shapes_are_editable_in_fireworks() {
    let el = star_at(0.0, 0.0);
    let raw = el.raw.as_ref().unwrap();
    let limits = raw.child("DTA").unwrap().children.iter().find(|e| e.str_of("DCK") == Some("constants")).unwrap();
    let limits: Vec<_> = limits.child("GDT").unwrap().children.iter().map(|e| (e.str_of("DCK"), e.str_of("DCV"))).collect();
    assert_eq!(limits, [(Some("maxNodes"), Some("50")), (Some("minNodes"), Some("3"))]);
    for kind in ShapeKind::ALL {
        let el = insert(kind, 0.0, 0.0);
        let raw = el.raw.as_ref().unwrap();
        let script = raw.child("ISS").unwrap().child("JSV").unwrap().str_of("JSS").unwrap();
        assert!(script.len() < 32767 && script.contains("(function () {") && script.contains("\"EndDragControlPoint\""));
        assert_eq!((name(&el), self::kind(&el)), (Some(kind.name()), Some(kind)));
    }
}

/// Other groups, unknown shapes and broken ones are left alone.
#[test]
fn only_known_whole_shapes() {
    assert!(kind(&Element::new(ElementKind::Group(vec![]))).is_none());
    let mut cog = star_at(0.0, 0.0);
    let rename = |el: &mut Element, n: &str| put(el.raw.as_mut().unwrap().child_mut("ISS").unwrap(), Node::string("FIL", n));
    rename(&mut cog, "Cog");
    assert_eq!((name(&cog), kind(&cog), handles(&cog).len()), (Some("Cog"), None, 0));
    assert!(!drag(&mut cog, 0, (5.0, 5.0), Keys::default()));
    let mut broken = star_at(0.0, 0.0);
    broken.raw.as_mut().unwrap().children.retain(|c| !c.is("DTA"));
    assert_eq!(kind(&broken), None);
    assert!(!drag(&mut star_at(0.0, 0.0), 5, (5.0, 5.0), Keys::default()), "the center can't be dragged");
    let mut one_less = insert(ShapeKind::RoundedRectangle, 0.0, 0.0);
    let ElementKind::Group(children) = &mut one_less.kind else { panic!() };
    children.push(children[0].clone());
    assert_eq!(kind(&one_less), None, "a path too many");
}

