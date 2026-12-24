//! Fireworks CS's Auto Shapes: a group whose paths are drawn from a few values and reshaped by
//! dragging control points. The file keeps them in the group's node: `ISSv` (the shape's name,
//! its JavaScript, its matrix and control points) and `DTAv` (its values). FireCraft keeps those
//! nodes as they are and changes only values, control points and the matrix, so a shape stays
//! editable in Fireworks; the shapes it knows ([`ShapeKind`]) it draws itself, without running the
//! script. New shapes carry a script of FireCraft's own, for Fireworks CS to run. Measured in
//! Fireworks CS6; see docs/behavior/auto-shapes.md.

mod arrow;
mod arrow_line;
mod connector;
mod l_shape;
mod measure;
mod rectangle;
mod ring;
mod smart_polygon;
mod spiral;
mod star;
#[cfg(test)]
mod tests;

use firecraft_fwpng::Node;
use firecraft_raster::transform::Affine;

use crate::{BezierPoint, Contour, Element, ElementKind, Fill, Path, Stroke};

/// The shapes FireCraft can draw and edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShapeKind {
    Star,
    RoundedRectangle,
    BeveledRectangle,
    ChamferRectangle,
    LShape,
    SmartPolygon,
    Spiral,
    ArrowLine,
    ConnectorLine,
    Doughnut,
    Pie,
    Arrow,
    MeasureTool,
}

impl ShapeKind {
    /// In the Rectangle tool's flyout's order (Fireworks CS6's: by name).
    pub const ALL: [Self; 13] = [
        Self::Arrow,
        Self::ArrowLine,
        Self::BeveledRectangle,
        Self::ChamferRectangle,
        Self::ConnectorLine,
        Self::Doughnut,
        Self::LShape,
        Self::MeasureTool,
        Self::Pie,
        Self::RoundedRectangle,
        Self::SmartPolygon,
        Self::Spiral,
        Self::Star,
    ];

    /// Its name in the file (`FILs`) and in the user interface.
    pub fn name(self) -> &'static str {
        match self {
            Self::Star => "Star",
            Self::RoundedRectangle => "Rounded Rectangle",
            Self::BeveledRectangle => "Beveled Rectangle",
            Self::ChamferRectangle => "Chamfer Rectangle",
            Self::LShape => "L-Shape",
            Self::SmartPolygon => "Smart Polygon",
            Self::Spiral => "Spiral",
            Self::ArrowLine => "Arrow Line",
            Self::ConnectorLine => "Connector Line",
            Self::Doughnut => "Doughnut",
            Self::Pie => "Pie",
            Self::Arrow => "Arrow",
            Self::MeasureTool => "Measure Tool",
        }
    }

    fn script(self) -> &'static str {
        match self {
            Self::Star => include_str!("auto_shape/star.js"),
            Self::RoundedRectangle | Self::BeveledRectangle | Self::ChamferRectangle => {
                include_str!("auto_shape/rectangle.js")
            }
            Self::LShape => include_str!("auto_shape/l_shape.js"),
            Self::SmartPolygon => include_str!("auto_shape/smart_polygon.js"),
            Self::Spiral => include_str!("auto_shape/spiral.js"),
            Self::ArrowLine => include_str!("auto_shape/arrow_line.js"),
            Self::ConnectorLine => include_str!("auto_shape/connector.js"),
            Self::Doughnut | Self::Pie => include_str!("auto_shape/ring.js"),
            Self::Arrow => include_str!("auto_shape/arrow.js"),
            Self::MeasureTool => include_str!("auto_shape/measure.js"),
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

/// What a control point does, in English (to be translated); `{n}` in it stands for `n`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tip {
    pub text: &'static str,
    pub n: Option<i64>,
}

impl Tip {
    const fn of(text: &'static str) -> Self {
        Self { text, n: None }
    }
}

/// The keys held during a drag or click on a control point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

type Pt = (f64, f64);

/// Fireworks' ellipse handle length, of the radius.
const KAPPA: f64 = 0.552_284_749_830_793_6;

/// A control point as the file has it, in the shape's own coordinates.
#[derive(Clone, Debug, PartialEq)]
struct Stored {
    at: Pt,
    name: String,
}

/// A control point as the shape places it, in its own coordinates.
#[derive(Clone, Debug, PartialEq)]
struct Point {
    at: Pt,
    /// Its name when it carries a value (a corner's type, the number of points).
    name: Option<String>,
    /// A number that ends its tip in the file (the number of points).
    tip_count: Option<i64>,
}

impl Point {
    fn at(x: f64, y: f64) -> Self {
        Self { at: (x, y), name: None, tip_count: None }
    }

    fn named(x: f64, y: f64, name: impl ToString) -> Self {
        Self { at: (x, y), name: Some(name.to_string()), tip_count: None }
    }
}

/// A shape's text (the Measure Tool's length): its words and its block (left, top, right, bottom),
/// in the shape's own coordinates.
#[derive(Clone, Debug, PartialEq)]
struct Label {
    text: String,
    rect: (f64, f64, f64, f64),
}

/// How a new shape's path is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    /// With the tool's fill and stroke.
    Filled,
    /// A line: no fill, the tool's stroke, or a black one of a pixel without one (Fireworks CS6's
    /// Arrow Line and Connector Line, inserted by script, are always the black one; drawn with
    /// the tool they take the tool's stroke here, as the user expects of later ones).
    Line,
    /// A line as `Line` that keeps the tool's fill for the shape's filled parts (an Arrow Line's).
    LineFill,
}

/// How a shape wants one of its paths painted now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Paint {
    /// As it is.
    Keep,
    /// A stroke (a black line of a pixel if it has none), no fill.
    Line,
    /// A stroke and a fill (solid, the stroke's color, if it has none).
    Filled,
    /// Neither.
    Hidden,
    /// A stroke, and the fill it has (an open line, which draws none: it keeps the shape's fill
    /// for the parts that are filled).
    KeepFill,
}

/// A black, hard line of a pixel.
fn black_line() -> Stroke {
    Stroke::from_preset(firecraft_raster::Rgba::new(0, 0, 0, 255), 1, 1.0)
}

/// What a new shape's file carries besides what its drawing writes.
struct Template {
    /// Per control point: its tip in the file, whether the tip follows the drag, whether it shows.
    points: Vec<(&'static str, bool, bool)>,
    /// Values written once (`shapeName`, limits).
    fixed: Vec<(&'static str, String)>,
    /// Its limits (`constants`); Fireworks CS6 refuses to drag a star's control points without
    /// them.
    constants: Vec<(&'static str, String)>,
    paths: Vec<Style>,
    /// Drawn at its own size around a point and scaled by its matrix (the Spiral, whose turns
    /// depend on its size).
    scale: Option<(Pt, f64)>,
}

/// A shape FireCraft draws: its values, in its own coordinates.
trait Shape {
    /// Control point `i` dragged to `p`; `false` if it can't be.
    fn drag(&mut self, i: usize, p: Pt, keys: Keys) -> bool;
    /// Control point `i` dragged from `from` (where it was when the drag began) to `p`, for shapes
    /// that go by the whole drag (an Arrow's shaft end follows its longer way).
    fn drag_from(&mut self, i: usize, _from: Pt, p: Pt, keys: Keys) -> bool {
        self.drag(i, p, keys)
    }
    /// Control point `i` clicked; `false` if that does nothing.
    fn click(&mut self, _i: usize, _keys: Keys) -> bool {
        false
    }
    /// Its paths, each a list of contours.
    fn paths(&self) -> Vec<Vec<Contour>>;
    /// All its control points, hidden ones too, in the file's order.
    fn points(&self) -> Vec<Point>;
    /// Its values (`DTAv`), as Fireworks writes them.
    fn values(&self) -> Vec<(&'static str, String)>;
    fn tip(&self, i: usize) -> Tip;
    /// Its texts, after its paths in the group.
    fn labels(&self) -> Vec<Label> {
        Vec::new()
    }
    /// How path `path` is painted now.
    fn paint(&self, _path: usize) -> Paint {
        Paint::Keep
    }
    /// Where a new shape's gradient or pattern is placed: its outline's bounds.
    fn bounds(&self) -> (f64, f64, f64, f64) {
        let nodes = self.paths().into_iter().flatten().flat_map(|c| c.points);
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for n in nodes {
            (x0, y0, x1, y1) = (x0.min(n.x), y0.min(n.y), x1.max(n.x), y1.max(n.y));
        }
        if x0 > x1 { (0.0, 0.0, 0.0, 0.0) } else { (x0, y0, x1 - x0, y1 - y0) }
    }
}

/// A value as Fireworks writes it: `37.5`, `200`.
fn num(v: f64) -> String {
    v.to_string()
}

/// A contour node with its handles where `pred` and `succ` are, all in the same coordinates.
fn node(at: Pt, pred: Pt, succ: Pt) -> BezierPoint {
    BezierPoint { x: at.0, y: at.1, pred: (pred.0 - at.0, pred.1 - at.1), succ: (succ.0 - at.0, succ.1 - at.1) }
}

/// The shape's node (`ISSv`) in a group's node.
fn shape_node(raw: &Option<Node>) -> Option<&Node> {
    raw.as_ref().filter(|r| r.is("GRP"))?.child("ISS")
}

/// The name of the Auto Shape `el` is, known to FireCraft or not.
pub fn name(el: &Element) -> Option<&str> {
    matches!(el.kind, ElementKind::Group(_)).then(|| shape_node(&el.raw)?.str_of("FIL"))?
}

/// The shape `el` is, if FireCraft can draw it, with all its values and control points.
fn read(el: &Element) -> Option<Box<dyn Shape>> {
    let name = name(el)?;
    let kind = ShapeKind::ALL.into_iter().find(|k| k.name() == name)?;
    let shape = shape_node(&el.raw)?;
    let back = matrix(shape).invert()?;
    let stored: Vec<Stored> = shape
        .child("CPS")?
        .children_tagged("CPT")
        .map(|p| {
            let at = back.apply(p.float_of("XLC")?, p.float_of("YLC")?);
            Some(Stored { at, name: p.str_of("OBN").unwrap_or_default().to_owned() })
        })
        .collect::<Option<_>>()?;
    let s: Box<dyn Shape> = match kind {
        ShapeKind::Star => Box::new(star::Star::read(el, &stored)?),
        ShapeKind::RoundedRectangle | ShapeKind::BeveledRectangle | ShapeKind::ChamferRectangle => {
            Box::new(rectangle::Rectangle::read(kind, el, &stored)?)
        }
        ShapeKind::LShape => Box::new(l_shape::LShape::read(el, &stored)?),
        ShapeKind::SmartPolygon => Box::new(smart_polygon::SmartPolygon::read(el, &stored)?),
        ShapeKind::Spiral => Box::new(spiral::Spiral::read(el, &stored)?),
        ShapeKind::ArrowLine => Box::new(arrow_line::ArrowLine::read(el, &stored)?),
        ShapeKind::ConnectorLine => Box::new(connector::Connector::read(el, &stored)?),
        ShapeKind::Doughnut | ShapeKind::Pie => Box::new(ring::Ring::read(kind, el, &stored)?),
        ShapeKind::Arrow => Box::new(arrow::Arrow::read(el, &stored)?),
        ShapeKind::MeasureTool => Box::new(measure::Measure::read(el, &stored)?),
    };
    // Its paths, one child each, then its labels' texts (in the file's order, the other way round
    // from FireCraft's), and a control point for each of its own.
    let ElementKind::Group(children) = &el.kind else { return None };
    let (paths, labels) = (s.paths().len(), s.labels().len());
    let kinds = children.iter().rev().enumerate().all(|(k, c)| match c.kind {
        ElementKind::Path(_) => k < paths,
        ElementKind::Text(_) => k >= paths,
        _ => false,
    });
    (kinds && children.len() == paths + labels && stored.len() == s.points().len()).then_some(s)
}

/// The shape `el` is, if FireCraft can edit it: a known one with all its values and points.
pub fn kind(el: &Element) -> Option<ShapeKind> {
    read(el)?;
    let name = name(el)?;
    ShapeKind::ALL.into_iter().find(|k| k.name() == name)
}

/// The control points the user can drag; none for shapes FireCraft can't edit.
pub fn handles(el: &Element) -> Vec<Handle> {
    if read(el).is_none() {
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

/// The paths of the Auto Shape `el` that fill and stroke changes go to (its children's numbers):
/// all of them, but those the shape keeps unpainted (an Arrow Line's end without a head). `None`
/// for anything that isn't an Auto Shape.
pub fn painted_paths(el: &Element) -> Option<Vec<usize>> {
    name(el)?;
    let ElementKind::Group(children) = &el.kind else { return None };
    let shape = read(el);
    // The shape numbers its paths in the file's order; FireCraft's children go the other way.
    let last = children.len().saturating_sub(1);
    let paths = children.iter().rev().enumerate().filter(|(_, c)| matches!(c.kind, ElementKind::Path(_)));
    Some(paths.map(|(k, _)| k).filter(|k| shape.as_ref().is_none_or(|s| s.paint(*k) != Paint::Hidden)).map(|k| last - k).collect())
}

/// What control point `index` of `el` does.
pub fn tip(el: &Element, index: usize) -> Option<Tip> {
    read(el).map(|s| s.tip(index))
}

/// The entry `key` of the shape's values (`DTAv`).
fn entry<'a>(el: &'a Element, key: &str) -> Option<&'a Node> {
    let data = el.raw.as_ref()?.child("DTA")?;
    data.children_tagged("DCE").find(|e| e.str_of("DCK") == Some(key))
}

/// One of the shape's values (`DTAv`).
pub fn value(el: &Element, key: &str) -> Option<f64> {
    entry(el, key)?.str_of("DCV")?.trim().parse().ok().filter(|v: &f64| v.is_finite())
}

/// One of the shape's values as text (`true`).
fn text(el: &Element, key: &str) -> Option<String> {
    Some(entry(el, key)?.str_of("DCV")?.trim().to_owned())
}

fn put(parent: &mut Node, node: Node) {
    match parent.children.iter_mut().find(|c| c.tag == node.tag) {
        Some(slot) => *slot = node,
        None => parent.children.push(node),
    }
}

fn set_value(raw: &mut Node, key: &str, v: &str) {
    if raw.child("DTA").is_none() {
        raw.children.push(Node::vector("DTA", vec![]));
    }
    let Some(data) = raw.child_mut("DTA") else { return };
    let text = Node::string("DCV", v);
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
pub fn drag(el: &mut Element, index: usize, to: Pt, keys: Keys) -> bool {
    let Some(from) = all_points(el).get(index).copied() else { return false };
    drag_from(el, index, from, to, keys)
}

/// Drag control point `index` of a shape from canvas point `from` (where it was when the drag
/// began: `el` is the shape as it was then) to `to`; `false` if it can't be.
pub fn drag_from(el: &mut Element, index: usize, from: Pt, to: Pt, keys: Keys) -> bool {
    if !to.0.is_finite() || !to.1.is_finite() || !from.0.is_finite() || !from.1.is_finite() {
        return false;
    }
    let Some(mut s) = read(el) else { return false };
    let Some(back) = shape_node(&el.raw).and_then(|s| matrix(s).invert()) else { return false };
    if !s.drag_from(index, back.apply(from.0, from.1), back.apply(to.0, to.1), keys) {
        return false;
    }
    write(s.as_ref(), el);
    true
}

/// Click control point `index` of a shape; `false` if that does nothing.
pub fn click(el: &mut Element, index: usize, keys: Keys) -> bool {
    let Some(mut s) = read(el) else { return false };
    if !s.click(index, keys) {
        return false;
    }
    write(s.as_ref(), el);
    true
}

/// A contour through `out`.
fn mapped(c: &Contour, out: &Affine) -> Contour {
    let points = c
        .points
        .iter()
        .map(|n| {
            let p = out.apply(n.x, n.y);
            let pred = out.apply(n.x + n.pred.0, n.y + n.pred.1);
            let succ = out.apply(n.x + n.succ.0, n.y + n.succ.1);
            BezierPoint { x: p.0, y: p.1, pred: (pred.0 - p.0, pred.1 - p.1), succ: (succ.0 - p.0, succ.1 - p.1) }
        })
        .collect();
    Contour { points, closed: c.closed }
}

/// A label's words and block into a text: its first run's formatting, the block's corners through
/// `out`. Its picture is drawn again by whoever draws text (the engine).
fn relabel(t: &mut crate::Text, label: &Label, out: &Affine) {
    let mut run = t.runs.first().cloned().unwrap_or_else(|| default_run(firecraft_raster::Rgba::new(0, 0, 0, 255)));
    run.text.clone_from(&label.text);
    t.runs = vec![run];
    t.text.clone_from(&label.text);
    let (l, top, r, b) = label.rect;
    let corners = [out.apply(l, top), out.apply(r, top), out.apply(r, b), out.apply(l, b)];
    let (x0, y0) = corners.iter().fold((f64::MAX, f64::MAX), |m, p| (m.0.min(p.0), m.1.min(p.1)));
    let (x1, y1) = corners.iter().fold((f64::MIN, f64::MIN), |m, p| (m.0.max(p.0), m.1.max(p.1)));
    t.rect = (x0, y0, x1, y1);
    t.anchor = None;
    t.edited = true;
    t.cached = None;
}

/// Arial 12, centered, in `color`: a new label's formatting (Fireworks CS6's Measure Tool's).
fn default_run(color: firecraft_raster::Rgba) -> crate::TextRun {
    crate::TextRun {
        text: String::new(),
        font: "Arial".into(),
        size: 12.0,
        color,
        bold: false,
        italic: false,
        faux_bold: false,
        faux_italic: false,
        underline: false,
        h_scale: 1.0,
        tracking: 0.0,
        baseline_shift: 0.0,
        leading: 1.0,
        leading_px: false,
        align: 1,
        indent: 0.0,
        space_before: 0.0,
        space_after: 0.0,
    }
}

/// A new label's text: empty, Arial 12 centered in `color`, its block set when it is written.
fn new_label(color: firecraft_raster::Rgba) -> crate::Text {
    let run = default_run(color);
    crate::Text {
        runs: vec![run.clone()],
        rect: (0.0, 0.0, 58.0, 13.0),
        auto_kern: true,
        anti_alias: 0,
        cs_layout: false,
        cs_drawing: false,
        matrix: Affine::IDENTITY,
        fill: None,
        stroke: None,
        orientation: 0,
        fill_over_stroke: false,
        auto_width: false,
        anchor: None,
        on_path: false,
        path: None,
        edited: true,
        baked_effects: false,
        text: String::new(),
        font: run.font,
        size: run.size,
        color: run.color,
        bold: false,
        italic: false,
        underline: false,
        cached: None,
    }
}

/// A shape's members (in the file's order) painted as the shape wants them: each path's stroke
/// and fill (the shape's stroke and fill are its first path's that has one: an Arrow Line's line
/// keeps both), and its labels in the shape's fill color (the Measure Tool's length).
fn paint_members(s: &dyn Shape, children: &mut [Element]) {
    let path = |c: &Element| if let ElementKind::Path(p) = &c.kind { Some(p.clone()) } else { None };
    let stroke = children.iter().filter_map(path).find_map(|p| p.stroke);
    let fill = children.iter().filter_map(path).find_map(|p| p.fill);
    for (k, child) in children.iter_mut().enumerate() {
        match &mut child.kind {
            ElementKind::Path(p) => repaint(p, s.paint(k), stroke.as_ref(), fill.as_ref()),
            ElementKind::Text(t) => {
                if let Some(f) = &fill {
                    for run in &mut t.runs {
                        run.color = f.color;
                    }
                    t.color = f.color;
                }
            }
            _ => {}
        }
    }
}

/// Paint `el`'s members as its shape wants them, after a fill or stroke change, and nothing else
/// (its geometry stays as it is, Fireworks' own too). `false` if it isn't a shape FireCraft
/// knows.
pub fn repaint_members(el: &mut Element) -> bool {
    let Some(s) = read(el) else { return false };
    let ElementKind::Group(group) = &mut el.kind else { return false };
    let mut children: Vec<Element> = group.drain(..).rev().collect();
    paint_members(s.as_ref(), &mut children);
    *group = children.into_iter().rev().collect();
    true
}

/// Stroke and fill as `paint` wants them, keeping what the path has where it can; a path that
/// gets its stroke back takes `stroke` (the shape's), or a black line of a pixel; one that gets
/// its fill back, `fill` (the shape's), or its stroke's color.
fn repaint(p: &mut Path, paint: Paint, stroke: Option<&Stroke>, fill: Option<&Fill>) {
    match paint {
        Paint::Keep => {}
        Paint::Hidden => (p.stroke, p.fill) = (None, None),
        Paint::KeepFill => {
            p.stroke.get_or_insert_with(|| stroke.cloned().unwrap_or_else(black_line));
        }
        Paint::Line | Paint::Filled => {
            let stroke = p.stroke.get_or_insert_with(|| stroke.cloned().unwrap_or_else(black_line));
            let color = stroke.color;
            if paint == Paint::Line {
                p.fill = None;
            } else if p.fill.is_none() && let Some(f) = fill {
                p.fill = Some(f.clone());
            } else if p.fill.is_none() {
                p.fill = Some(Fill {
                    color,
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
                });
            }
        }
    }
}

/// The shape's outline, values and control points into `el`.
fn write(s: &dyn Shape, el: &mut Element) {
    let Some(out) = shape_node(&el.raw).map(matrix) else { return };
    let ElementKind::Group(group) = &mut el.kind else { return };
    // In the file's order (FireCraft keeps a group's members the other way round), as Fireworks'
    // scripts number them: the paths, then the texts.
    let mut children: Vec<Element> = group.drain(..).rev().collect();
    // A shape whose paths come and go (a pie reset to one disk): the last path stands in for new
    // ones.
    let paths = s.paths();
    let texts: Vec<Element> = children.iter().filter(|c| matches!(c.kind, ElementKind::Text(_))).cloned().collect();
    children.retain(|c| matches!(c.kind, ElementKind::Path(_)));
    children.truncate(paths.len().max(1));
    while children.len() < paths.len() {
        let Some(last) = children.last().cloned() else { break };
        children.push(last);
    }
    for (mut t, label) in texts.into_iter().zip(s.labels()) {
        if let ElementKind::Text(text) = &mut t.kind {
            relabel(text, &label, &out);
        }
        children.push(t);
    }
    for (child, contours) in children.iter_mut().zip(paths) {
        if let ElementKind::Path(p) = &mut child.kind {
            p.contours = contours.iter().map(|c| mapped(c, &out)).collect();
            p.rect = None;
            p.pcl = None;
        }
    }
    paint_members(s, &mut children);
    *group = children.into_iter().rev().collect();
    let Some(raw) = el.raw.as_mut() else { return };
    s.values().iter().for_each(|(k, v)| set_value(raw, k, v));
    let Some(points) = raw.child_mut("ISS").and_then(|s| s.child_mut("CPS")) else { return };
    // Control points that come and go likewise.
    let wanted = s.points();
    let mut count = 0;
    points.children.retain(|c| {
        count += usize::from(c.is("CPT"));
        !c.is("CPT") || count <= wanted.len()
    });
    while points.children.iter().filter(|c| c.is("CPT")).count() < wanted.len() {
        let Some(last) = points.children.iter().rev().find(|c| c.is("CPT")).cloned() else { break };
        points.children.push(last);
    }
    let nodes = points.children.iter_mut().filter(|c| c.is("CPT"));
    for (node, p) in nodes.zip(wanted) {
        let (x, y) = out.apply(p.at.0, p.at.1);
        put(node, Node::float("XLC", x));
        put(node, Node::float("YLC", y));
        if let Some(name) = &p.name {
            put(node, Node::string("OBN", name));
        }
        if let Some(n) = p.tip_count {
            put(node, Node::string("TTP", &with_count(node.str_of("TTP").unwrap_or_default(), n)));
        }
    }
}

/// A tip in the file's language with its first number (the number of points) now `n`.
fn with_count(tip: &str, n: i64) -> String {
    let Some(start) = tip.find(|c: char| c.is_ascii_digit()) else { return format!("{tip}{n}") };
    let end = tip.get(start..).and_then(|t| t.find(|c: char| !c.is_ascii_digit())).map_or(tip.len(), |i| start + i);
    format!("{}{n}{}", tip.get(..start).unwrap_or_default(), tip.get(end..).unwrap_or_default())
}

/// The new shape of `kind` for a drag from `from` to `to`, and what its file carries.
fn placed(kind: ShapeKind, from: Pt, to: Pt, keys: Keys) -> (Box<dyn Shape>, Template) {
    match kind {
        ShapeKind::Star => {
            let (s, t) = star::Star::new(from, to, keys);
            (Box::new(s), t)
        }
        ShapeKind::RoundedRectangle | ShapeKind::BeveledRectangle | ShapeKind::ChamferRectangle => {
            let (s, t) = rectangle::Rectangle::new(kind, from, to, keys);
            (Box::new(s), t)
        }
        ShapeKind::LShape => {
            let (s, t) = l_shape::LShape::new(from, to, keys);
            (Box::new(s), t)
        }
        ShapeKind::SmartPolygon => {
            let (s, t) = smart_polygon::SmartPolygon::new(from, to, keys);
            (Box::new(s), t)
        }
        ShapeKind::Spiral => {
            let (s, t) = spiral::Spiral::new(from, to, keys);
            (Box::new(s), t)
        }
        ShapeKind::ArrowLine => {
            let (s, t) = arrow_line::ArrowLine::new(from, to, keys);
            (Box::new(s), t)
        }
        ShapeKind::ConnectorLine => {
            let (s, t) = connector::Connector::new(from, to, keys);
            (Box::new(s), t)
        }
        ShapeKind::Doughnut | ShapeKind::Pie => {
            let (s, t) = ring::Ring::new(kind, from, to, keys);
            (Box::new(s), t)
        }
        ShapeKind::Arrow => {
            let (s, t) = arrow::Arrow::new(from, to, keys);
            (Box::new(s), t)
        }
        ShapeKind::MeasureTool => {
            let (s, t) = measure::Measure::new(from, to, keys);
            (Box::new(s), t)
        }
    }
}

/// A new shape of `kind` for the drag from `from` to `to` (Alt: around `from`; Shift: square), or
/// of its default size for a click.
pub fn create(
    kind: ShapeKind,
    from: Pt,
    to: Pt,
    keys: Keys,
    fill: impl Fn((f64, f64, f64, f64)) -> Option<Fill>,
    stroke: Option<Stroke>,
) -> Element {
    let (s, template) = placed(kind, from, to, keys);
    let scaled = template.scale.map_or(Affine::IDENTITY, |((cx, cy), k)| Affine {
        a: k,
        d: k,
        e: cx - k * cx,
        f: cy - k * cy,
        ..Affine::IDENTITY
    });
    let b = s.bounds();
    let corner = scaled.apply(b.0, b.1);
    let bounds = (corner.0, corner.1, b.2 * scaled.a, b.3 * scaled.d);
    let children = template
        .paths
        .iter()
        .map(|style| {
            let (fill, stroke) = match style {
                Style::Filled => (fill(bounds), stroke.clone()),
                Style::Line => (None, Some(stroke.clone().unwrap_or_else(black_line))),
                Style::LineFill => (fill(bounds), Some(stroke.clone().unwrap_or_else(black_line))),
            };
            let path = Path { contours: Vec::new(), fill, stroke, rect: None, pcl: None, texture_origin: None };
            Element::new(ElementKind::Path(path))
        })
        .collect::<Vec<_>>();
    // Labels take the tool's fill color, as Fireworks CS6's Measure Tool (black without one).
    let ink = fill(bounds).map_or(firecraft_raster::Rgba::new(0, 0, 0, 255), |f| f.color);
    let mut children = children;
    children.extend(s.labels().iter().map(|_| Element::new(ElementKind::Text(new_label(ink)))));
    // FireCraft keeps a group's members the other way round from the file.
    children.reverse();
    let mut el = Element::new(ElementKind::Group(children));
    let points = template.points.iter().map(|(tip, follows, shown)| {
        Node::vector(
            "CPT",
            vec![
                Node::float("XLC", 0.0),
                Node::float("YLC", 0.0),
                Node::int("CTY", 0),
                Node::string("TTP", tip),
                Node::bool("TTD", *follows),
                Node::bool("VIS", *shown),
            ],
        )
    });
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
                    matrix_node(&scaled),
                    Node::vector("CPS", points.collect()),
                ],
            ),
        ],
    );
    let entry = |key: &str, v: &str| Node::vector("DCE", vec![Node::string("DCK", key), Node::string("DCV", v)]);
    if let Some(data) = raw.child_mut("DTA") {
        data.children.extend(template.fixed.iter().map(|(k, v)| entry(k, v)));
        if !template.constants.is_empty() {
            let limits = template.constants.iter().map(|(k, v)| entry(k, v)).collect();
            data.children.push(Node::vector("DCE", vec![Node::string("DCK", "constants"), Node::vector("GDT", limits)]));
        }
    }
    el.raw = Some(raw);
    write(s.as_ref(), &mut el);
    el
}

/// `p` from `from` in steps of 45 degrees, keeping the larger of its distances across and down:
/// Fireworks MX's Line tool with Shift (measured: 80, 20 gave a level line 80 long; 80, 60 gave
/// 80, 80).
fn snap(from: Pt, p: Pt) -> Pt {
    let (dx, dy) = (p.0 - from.0, p.1 - from.1);
    let far = dx.abs().max(dy.abs());
    if far == 0.0 {
        return from;
    }
    let step = (dy.atan2(dx) / std::f64::consts::FRAC_PI_4).round() * std::f64::consts::FRAC_PI_4;
    let unit = |v: f64| if v > 0.5 { 1.0 } else if v < -0.5 { -1.0 } else { 0.0 };
    (from.0 + unit(step.cos()) * far, from.1 + unit(step.sin()) * far)
}

/// The drag that draws a shape with a box: from where it began to the pointer, around the start
/// with Alt, square with Shift (the longer side, in the drag's direction).
fn drag_box(from: Pt, to: Pt, keys: Keys) -> (f64, f64, f64, f64) {
    let (mut dx, mut dy) = (to.0 - from.0, to.1 - from.1);
    if keys.shift {
        let side = dx.abs().max(dy.abs());
        let way = |d: f64, other: f64| if d == 0.0 { if other == 0.0 { 1.0 } else { other.signum() } } else { d.signum() };
        (dx, dy) = (way(dx, dy) * side, way(dy, dx) * side);
    }
    let (x0, y0, x1, y1) = if keys.alt {
        (from.0 - dx, from.1 - dy, from.0 + dx, from.1 + dy)
    } else {
        (from.0, from.1, from.0 + dx, from.1 + dy)
    };
    (x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs())
}

/// Every control point on the canvas, hidden ones too (for checks against Fireworks).
pub fn all_points(el: &Element) -> Vec<Pt> {
    let Some(points) = shape_node(&el.raw).and_then(|s| s.child("CPS")) else { return Vec::new() };
    points.children_tagged("CPT").filter_map(|p| Some((p.float_of("XLC")?, p.float_of("YLC")?))).collect()
}

/// Every control point's name (`OBNs`).
pub fn point_names(el: &Element) -> Vec<String> {
    let Some(points) = shape_node(&el.raw).and_then(|s| s.child("CPS")) else { return Vec::new() };
    points.children_tagged("CPT").map(|p| p.str_of("OBN").unwrap_or_default().to_owned()).collect()
}
