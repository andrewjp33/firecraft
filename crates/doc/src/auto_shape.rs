//! Fireworks CS's Auto Shapes: a group whose paths are drawn from a few values and reshaped by
//! dragging control points. The file keeps them in the group's node: `ISSv` (the shape's name,
//! its JavaScript, its matrix and control points) and `DTAv` (its values). FireCraft keeps those
//! nodes as they are and changes only values, control points and the matrix, so a shape stays
//! editable in Fireworks; the shapes it knows ([`ShapeKind`]) it draws itself, without running the
//! script. New shapes carry a script of FireCraft's own, for Fireworks CS to run. Measured in
//! Fireworks CS6; see docs/behavior/auto-shapes.md.

use firecraft_fwpng::Node;
use firecraft_raster::transform::Affine;

use crate::{BezierPoint, Contour, Element, ElementKind, Fill, Path, Stroke};

/// The shapes FireCraft can draw and edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShapeKind {
    Star,
}

impl ShapeKind {
    pub const ALL: [Self; 1] = [Self::Star];

    /// Its name in the file (`FILs`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Star => "Star",
        }
    }

    fn script(self) -> &'static str {
        match self {
            Self::Star => include_str!("auto_shape/star.js"),
        }
    }
}

/// A control point, on the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Handle {
    /// Its number in the shape.
    pub index: usize,
    pub x: f64,
    pub y: f64,
}

type Pt = (f64, f64);

/// The shape's node (`ISSv`) in a group's node.
fn shape_node(raw: &Option<Node>) -> Option<&Node> {
    raw.as_ref().filter(|r| r.is("GRP"))?.child("ISS")
}

/// The name of the Auto Shape `el` is, known to FireCraft or not.
pub fn name(el: &Element) -> Option<&str> {
    matches!(el.kind, ElementKind::Group(_)).then(|| shape_node(&el.raw)?.str_of("FIL"))?
}

/// The shape `el` is, if FireCraft can edit it: a known one with all its values and points.
pub fn kind(el: &Element) -> Option<ShapeKind> {
    let name = name(el)?;
    let kind = ShapeKind::ALL.into_iter().find(|k| k.name() == name)?;
    Star::read(el).map(|_| kind)
}

/// The control points the user can drag; none for shapes FireCraft can't edit.
pub fn handles(el: &Element) -> Vec<Handle> {
    if kind(el).is_none() {
        return Vec::new();
    }
    let Some(points) = shape_node(&el.raw).and_then(|s| s.child("CPS")) else { return Vec::new() };
    points
        .children_tagged("CPT")
        .enumerate()
        .filter(|(_, p)| p.bool_of("VIS").unwrap_or(true))
        .filter_map(|(index, p)| Some(Handle { index, x: p.float_of("XLC")?, y: p.float_of("YLC")? }))
        .collect()
}

/// One of the shape's values (`DTAv`).
pub fn value(el: &Element, key: &str) -> Option<f64> {
    let data = el.raw.as_ref()?.child("DTA")?;
    let entry = data.children_tagged("DCE").find(|e| e.str_of("DCK") == Some(key))?;
    entry.str_of("DCV")?.trim().parse().ok().filter(|v: &f64| v.is_finite())
}

fn put(parent: &mut Node, node: Node) {
    match parent.children.iter_mut().find(|c| c.tag == node.tag) {
        Some(slot) => *slot = node,
        None => parent.children.push(node),
    }
}

fn set_value(raw: &mut Node, key: &str, v: f64) {
    if raw.child("DTA").is_none() {
        raw.children.push(Node::vector("DTA", vec![]));
    }
    let Some(data) = raw.child_mut("DTA") else { return };
    let text = Node::string("DCV", &v.to_string());
    match data.children.iter_mut().find(|e| e.is("DCE") && e.str_of("DCK") == Some(key)) {
        Some(entry) => put(entry, text),
        None => data.children.push(Node::vector("DCE", vec![Node::string("DCK", key), text])),
    }
}

/// From the shape's own coordinates to the canvas (`MTXv`).
fn matrix(shape: &Node) -> Affine {
    let Some(m) = shape.child("MTX") else { return Affine::IDENTITY };
    let at = |tag: &str, d: f64| m.float_of(tag).unwrap_or(d);
    Affine {
        a: at("M00", 1.0),
        b: at("M01", 0.0),
        g: at("M02", 0.0),
        c: at("M10", 0.0),
        d: at("M11", 1.0),
        h: at("M12", 0.0),
        e: at("M20", 0.0),
        f: at("M21", 0.0),
        i: at("M22", 1.0),
    }
}

fn matrix_node(m: &Affine) -> Node {
    let cells = [m.a, m.b, m.g, m.c, m.d, m.h, m.e, m.f, m.i];
    let tags = ["M00", "M01", "M02", "M10", "M11", "M12", "M20", "M21", "M22"];
    Node::vector("MTX", tags.iter().zip(cells).map(|(t, v)| Node::float(t, v)).collect())
}

/// Every control point of a group's node through `f`.
fn map_points(raw: &mut Option<Node>, f: impl Fn(f64, f64) -> Pt) {
    let shape = raw.as_mut().filter(|r| r.is("GRP")).and_then(|r| r.child_mut("ISS"));
    let Some(points) = shape.and_then(|s| s.child_mut("CPS")) else { return };
    for p in points.children.iter_mut().filter(|c| c.is("CPT")) {
        if let (Some(x), Some(y)) = (p.float_of("XLC"), p.float_of("YLC")) {
            let (x, y) = f(x, y);
            put(p, Node::float("XLC", x));
            put(p, Node::float("YLC", y));
        }
    }
}

/// The group moved: its control points go with it (Fireworks CS6 leaves the matrix as it is).
pub fn shift(raw: &mut Option<Node>, dx: f64, dy: f64) {
    map_points(raw, |x, y| (x + dx, y + dy));
}

/// The group was transformed: its control points with it, and its matrix takes the transform on.
pub(crate) fn transform(raw: &mut Option<Node>, m: &Affine) {
    map_points(raw, |x, y| m.apply(x, y));
    if let Some(shape) = raw.as_mut().filter(|r| r.is("GRP")).and_then(|r| r.child_mut("ISS")) {
        let joined = m.then(&matrix(shape));
        put(shape, matrix_node(&joined));
    }
}

/// Drag control point `index` of a shape to canvas point `to`; `false` if it can't be.
pub fn drag(el: &mut Element, index: usize, to: Pt) -> bool {
    if kind(el).is_none() || !to.0.is_finite() || !to.1.is_finite() {
        return false;
    }
    let Some(mut star) = Star::read(el) else { return false };
    let Some(back) = shape_node(&el.raw).and_then(|s| matrix(s).invert()) else { return false };
    if !star.drag(index, back.apply(to.0, to.1)) {
        return false;
    }
    star.write(el);
    true
}

/// A new star for the drag from `from` to `to` (`centered`: around `from`), or of the default
/// size for a click.
pub fn star(from: Pt, to: Pt, centered: bool, fill: impl FnOnce((f64, f64, f64, f64)) -> Option<Fill>, stroke: Option<Stroke>) -> Element {
    let (cx, cy, radius) = Star::placed(from, to, centered);
    let star = Star {
        center: (cx, cy),
        radius: [radius, radius / 2.0],
        round: [radius, radius / 2.0],
        points: 5,
    };
    let path = Path {
        contours: Vec::new(),
        fill: fill((cx - radius, cy - radius, 2.0 * radius, 2.0 * radius)),
        stroke,
        rect: None,
        pcl: None,
        texture_origin: None,
    };
    let mut el = Element::new(ElementKind::Group(vec![Element::new(ElementKind::Path(path))]));
    // The control points with Fireworks' flags: a tip that follows the drag, the hidden center.
    let tips = [("Radius 1", false), ("Radius 2", false), ("Roundness 1", true), ("Roundness 2", true), ("Points: 5", true), ("", false)];
    let points = tips.iter().enumerate().map(|(i, (tip, follows))| {
        Node::vector(
            "CPT",
            vec![
                Node::float("XLC", cx),
                Node::float("YLC", cy),
                Node::int("CTY", 0),
                Node::string("TTP", tip),
                Node::bool("TTD", *follows),
                Node::bool("VIS", i != 5),
            ],
        )
    });
    let kind = ShapeKind::Star;
    let mut raw = Node::vector(
        "GRP",
        vec![
            Node::int("GRT", 0),
            Node::vector("ELM", vec![]),
            Node::vector("DTA", vec![]),
            Node::vector(
                "ISS",
                vec![
                    Node::string("FIL", kind.name()),
                    Node::vector("JSV", vec![Node::string("JSS", kind.script())]),
                    matrix_node(&Affine::IDENTITY),
                    Node::vector("CPS", points.collect()),
                ],
            ),
        ],
    );
    let entry = |key: &str, v: &str| Node::vector("DCE", vec![Node::string("DCK", key), Node::string("DCV", v)]);
    if let Some(data) = raw.child_mut("DTA") {
        data.children.push(entry("shapeName", "star"));
        // Without its limits Fireworks CS6 refuses to drag a star's control points, whatever its
        // script (measured).
        let limits = vec![entry("maxNodes", &Star::MAX.to_string()), entry("minNodes", &Star::MIN.to_string())];
        data.children.push(Node::vector("DCE", vec![Node::string("DCK", "constants"), Node::vector("GDT", limits)]));
    }
    el.raw = Some(raw);
    star.write(&mut el);
    el
}

/// A star, in its own coordinates.
#[derive(Clone, Debug, PartialEq)]
struct Star {
    center: Pt,
    /// How far the points and the corners between them are from the center.
    radius: [f64; 2],
    /// How far their anchors are drawn; other than `radius`: rounded.
    round: [f64; 2],
    points: u32,
}

// `radius` and `round` are only indexed 0 (the points) or 1 (the corners between them).
#[allow(clippy::indexing_slicing)]
impl Star {
    const MIN: f64 = 3.0;
    const MAX: f64 = 50.0;
    /// A click's radius.
    const RADIUS: f64 = 100.0;

    /// Center and radius for a drag: the radius half the longer side, the star growing from where
    /// the drag began toward the pointer.
    fn placed(from: Pt, to: Pt, centered: bool) -> (f64, f64, f64) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let side = dx.abs().max(dy.abs());
        if side < 1.0 {
            return (from.0 + Self::RADIUS, from.1 + Self::RADIUS, Self::RADIUS);
        }
        if centered {
            return (from.0, from.1, side);
        }
        // A level or upright drag goes the same way on both axes.
        let way = |d: f64, other: f64| if d == 0.0 { other.signum() } else { d.signum() };
        (from.0 + way(dx, dy) * side / 2.0, from.1 + way(dy, dx) * side / 2.0, side / 2.0)
    }

    fn read(el: &Element) -> Option<Self> {
        let ElementKind::Group(children) = &el.kind else { return None };
        if !matches!(children.as_slice(), [one] if matches!(one.kind, ElementKind::Path(_))) {
            return None;
        }
        let shape = shape_node(&el.raw)?;
        let center = shape.child("CPS")?.children_tagged("CPT").nth(5)?;
        let center = matrix(shape).invert()?.apply(center.float_of("XLC")?, center.float_of("YLC")?);
        Some(Self {
            center,
            radius: [value(el, "radius0")?, value(el, "radius1")?],
            round: [value(el, "round0")?, value(el, "round1")?],
            points: value(el, "nodes")?.clamp(Self::MIN, Self::MAX) as u32,
        })
    }

    /// The longer radius: the points' control point runs along it.
    fn reach(&self) -> f64 {
        self.radius[0].max(self.radius[1]).max(1e-3)
    }

    /// Control point `i` dragged to `p` (measured: only where it is let go counts, and Shift, Ctrl
    /// and Alt change nothing).
    fn drag(&mut self, i: usize, p: Pt) -> bool {
        let far = (p.0 - self.center.0).hypot(p.1 - self.center.1);
        match i {
            // The roundness keeps its distance from the radius.
            0 | 1 => {
                let far = if i == 0 { far.max(1.0) } else { far };
                self.round[i] += far - self.radius[i];
                self.radius[i] = far;
            }
            2 | 3 => self.round[i - 2] = far,
            // 3 points at the bottom of the star's height, 50 at its top, rounded down.
            4 => {
                let up = self.center.1 + self.reach() - p.1;
                let n = Self::MIN + up * (Self::MAX - Self::MIN) / (2.0 * self.reach()) + 1e-6;
                self.points = n.floor().clamp(Self::MIN, Self::MAX) as u32;
            }
            _ => return false,
        }
        true
    }

    fn step(&self) -> f64 {
        std::f64::consts::PI / f64::from(self.points)
    }

    /// `far` from the center, `angle` clockwise from straight up.
    fn at(&self, far: f64, angle: f64) -> Pt {
        (self.center.0 + far * angle.sin(), self.center.1 - far * angle.cos())
    }

    /// The outline through `out`, its first node at the top, clockwise.
    fn contour(&self, out: &Affine) -> Contour {
        let step = self.step();
        let [r, q] = [self.radius, self.round];
        let points = (0..2 * self.points)
            .map(|i| {
                let (k, a) = ((i % 2) as usize, f64::from(i) * step);
                let other = r[1 - k];
                // A rounded corner's handles end on the sharp star's sides.
                let mut h = 0.0;
                if (q[k] - r[k]).abs() > 1e-5 {
                    let side = if k == 0 { r[0] - other * step.cos() } else { other * step.cos() - r[1] };
                    let way = if k == 0 { 1.0 } else { -1.0 };
                    // A flat corner (3 points, one radius half the other) has no sides to end
                    // on: it stays sharp, where Fireworks CS6 draws spikes 3000 pixels long.
                    if side.abs() > 1e-3 * self.reach() {
                        h = (q[k] - r[k]) * other * step.sin() / side * way;
                    }
                }
                let (x, y) = self.at(q[k], a);
                let p = out.apply(x, y);
                let before = out.apply(x + h * a.cos(), y + h * a.sin());
                let after = out.apply(x - h * a.cos(), y - h * a.sin());
                BezierPoint {
                    x: p.0,
                    y: p.1,
                    pred: (before.0 - p.0, before.1 - p.1),
                    succ: (after.0 - p.0, after.1 - p.1),
                }
            })
            .collect();
        Contour { points, closed: true }
    }

    fn handles(&self) -> [Pt; 6] {
        let (step, big) = (self.step(), self.reach());
        let up = (f64::from(self.points) - Self::MIN) * 2.0 * big / (Self::MAX - Self::MIN);
        [
            self.at(self.radius[0], 0.0),
            self.at(self.radius[1], step),
            self.at(self.round[0], 2.0 * step),
            self.at(self.round[1], 3.0 * step),
            (self.center.0 - big, self.center.1 + big - up),
            self.center,
        ]
    }

    /// The star's outline, values and control points into `el`.
    fn write(&self, el: &mut Element) {
        let Some(out) = shape_node(&el.raw).map(matrix) else { return };
        let ElementKind::Group(children) = &mut el.kind else { return };
        if let Some(Element { kind: ElementKind::Path(p), .. }) = children.first_mut() {
            p.contours = vec![self.contour(&out)];
            p.rect = None;
            p.pcl = None;
        }
        let Some(raw) = el.raw.as_mut() else { return };
        let values = [
            ("radius0", self.radius[0]),
            ("radius1", self.radius[1]),
            ("round0", self.round[0]),
            ("round1", self.round[1]),
            ("nodes", f64::from(self.points)),
        ];
        values.iter().for_each(|(k, v)| set_value(raw, k, *v));
        let Some(points) = raw.child_mut("ISS").and_then(|s| s.child_mut("CPS")) else { return };
        let nodes = points.children.iter_mut().filter(|c| c.is("CPT"));
        for (i, (node, h)) in nodes.zip(self.handles()).enumerate() {
            let (x, y) = out.apply(h.0, h.1);
            put(node, Node::float("XLC", x));
            put(node, Node::float("YLC", y));
            if i == 4 {
                // Its name is the number of points, which ends its tip too, in the file's language.
                let tip = node.str_of("TTP").unwrap_or_default().trim_end_matches(|c: char| c.is_ascii_digit()).to_owned();
                put(node, Node::string("TTP", &format!("{tip}{}", self.points)));
                put(node, Node::string("OBN", &self.points.to_string()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(s: &str) -> Vec<f64> {
        s.split([' ', ',']).map(|v| v.parse().unwrap()).collect()
    }

    fn outline(el: &Element) -> Vec<f64> {
        let ElementKind::Group(c) = &el.kind else { panic!() };
        let ElementKind::Path(p) = &c[0].kind else { panic!() };
        let nodes = p.contours[0].points.iter();
        nodes.flat_map(|n| [n.x, n.y, n.x + n.pred.0, n.y + n.pred.1, n.x + n.succ.0, n.y + n.succ.1]).collect()
    }

    fn points(el: &Element) -> Vec<f64> {
        let cps = shape_node(&el.raw).unwrap().child("CPS").unwrap();
        cps.children.iter().flat_map(|p| [p.float_of("XLC").unwrap(), p.float_of("YLC").unwrap()]).collect()
    }

    fn click(x: f64, y: f64) -> Element {
        star((x, y), (x, y), false, |_| None, None)
    }

    /// Every drag measured in Fireworks CS6: the same values, control points and nodes.
    #[test]
    fn star_is_fireworks_cs6s() {
        let mut cases = 0;
        for line in include_str!("auto_shape/star_cs6.txt").lines().filter(|l| !l.starts_with('#')) {
            let part: Vec<&str> = line.split(" | ").collect();
            let mut el = click(200.0, 200.0);
            if part[0] != "-" {
                for step in part[0].split("; ") {
                    let (i, by) = step.split_once(' ').unwrap();
                    let (i, by) = (i.parse::<usize>().unwrap(), numbers(by));
                    // The points' control point starts lower in a star nobody has dragged yet.
                    let at = if points(&el)[9] > 391.4 && i == 4 && !part[0].contains(';') { (200.0, 388.0) } else { (points(&el)[2 * i], points(&el)[2 * i + 1]) };
                    assert!(drag(&mut el, i, (at.0 + by[0], at.1 + by[1])), "{line}");
                }
            }
            let got = ["radius0", "radius1", "round0", "round1", "nodes"].map(|k| value(&el, k).unwrap());
            let close = |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.02);
            assert!(close(&got, &numbers(part[1])), "{}: {got:?} for {}", part[0], part[1]);
            let (cps, want) = (points(&el), numbers(part[2]));
            if part[0] != "-" {
                assert!(cps.len() == want.len() && close(&cps, &want), "{}: {cps:?} for {want:?}", part[0]);
            }
            assert!(close(&outline(&el), &numbers(part[3])), "{}: {:?} for {}", part[0], outline(&el), part[3]);
            cases += 1;
        }
        assert_eq!(cases, 36);
    }

    /// Three points with flat inner corners, rounded: no spikes (Fireworks CS6 draws them).
    #[test]
    fn flat_corners_stay_sharp() {
        let mut el = click(200.0, 200.0);
        for (i, to) in [(4, (200.0, 399.0)), (3, (300.0, 335.0))] {
            assert!(drag(&mut el, i, to));
        }
        assert_eq!((value(&el, "nodes"), value(&el, "round1")), (Some(3.0), Some(35.0)));
        assert!(outline(&el).iter().all(|v| (190.0..410.0).contains(v)), "{:?}", outline(&el));
    }

    /// The drag that draws one: a square from where it began toward the pointer, or around it.
    #[test]
    fn placed_by_the_drag() {
        let at = |a, b, c| Star::placed(a, b, c);
        assert_eq!(at((100.0, 100.0), (220.0, 200.0), false), (160.0, 160.0, 60.0));
        assert_eq!(at((100.0, 100.0), (60.0, 180.0), false), (60.0, 140.0, 40.0));
        assert_eq!(at((100.0, 100.0), (100.0, 40.0), false), (70.0, 70.0, 30.0));
        assert_eq!(at((100.0, 100.0), (130.0, 110.0), true), (100.0, 100.0, 30.0));
        assert_eq!(at((10.0, 20.0), (10.0, 20.0), false), (110.0, 120.0, 100.0));
    }

    /// Moved, turned and stretched, a star's control points stay on it, and dragging one reshapes
    /// it in place.
    #[test]
    fn transforms_take_the_control_points_along() {
        let mut el = click(100.0, 100.0);
        el.translate(30.0, -20.0);
        assert_eq!((points(&el)[0], points(&el)[1]), (330.0 - 100.0, 80.0));
        let turn = Affine { a: 0.0, b: 1.0, c: -1.0, d: 0.0, e: 400.0, f: 0.0, ..Affine::IDENTITY };
        let stretch = Affine { a: 2.0, ..Affine::IDENTITY };
        for m in [turn, stretch] {
            el.transform(&m);
        }
        let h = handles(&el);
        assert_eq!(h.len(), 5, "the center is hidden");
        let tip = outline(&el);
        assert!((tip[0] - h[0].x).abs() < 1e-3 && (tip[1] - h[0].y).abs() < 1e-3, "{tip:?} {h:?}");
        let before = outline(&el);
        assert!(drag(&mut el, 0, (h[0].x, h[0].y)));
        let same = outline(&el).iter().zip(&before).all(|(a, b)| (a - b).abs() < 1e-2);
        assert!(same, "a drag that goes nowhere changes nothing");
    }

    /// What Fireworks CS6 needs to let a new star's control points be dragged: its limits among its
    /// values, and a script complete in itself.
    #[test]
    fn new_stars_are_editable_in_fireworks() {
        let el = click(0.0, 0.0);
        let raw = el.raw.as_ref().unwrap();
        let limits = raw.child("DTA").unwrap().children.iter().find(|e| e.str_of("DCK") == Some("constants")).unwrap();
        let limits: Vec<_> = limits.child("GDT").unwrap().children.iter().map(|e| (e.str_of("DCK"), e.str_of("DCV"))).collect();
        assert_eq!(limits, [(Some("maxNodes"), Some("50")), (Some("minNodes"), Some("3"))]);
        let script = raw.child("ISS").unwrap().child("JSV").unwrap().str_of("JSS").unwrap();
        assert!(script.len() < 32767 && script.contains("(function () {") && script.contains("\"EndDragControlPoint\""));
    }

    /// Other groups, unknown shapes and broken ones are left alone.
    #[test]
    fn only_known_whole_shapes() {
        assert!(kind(&Element::new(ElementKind::Group(vec![]))).is_none());
        let mut cog = click(0.0, 0.0);
        let rename = |el: &mut Element, n: &str| put(el.raw.as_mut().unwrap().child_mut("ISS").unwrap(), Node::string("FIL", n));
        rename(&mut cog, "Cog");
        assert_eq!((name(&cog), kind(&cog), handles(&cog).len()), (Some("Cog"), None, 0));
        assert!(!drag(&mut cog, 0, (5.0, 5.0)));
        let mut broken = click(0.0, 0.0);
        broken.raw.as_mut().unwrap().children.retain(|c| !c.is("DTA"));
        assert_eq!(kind(&broken), None);
        assert!(!drag(&mut click(0.0, 0.0), 5, (5.0, 5.0)), "the center can't be dragged");
    }
}
