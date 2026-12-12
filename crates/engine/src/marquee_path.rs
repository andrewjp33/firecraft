//! Select > Convert Marquee to Path and Modify > Convert Path to Marquee: two Fireworks CS
//! commands (not in Fireworks MX), measured in Fireworks CS6 on 2026-12-11
//! (docs/behavior/marquee-path.md).
//!
//! * **Convert Path to Marquee...** (a dialog with Edge: Hard, Anti-alias, Feather + amount):
//!   the selected paths, and the paths in selected groups, become the pixel selection and are
//!   deleted; strokes don't count. CS6 rasterizes their fills with its AGM renderer (4 x 4
//!   samples, `16 n`, even-odd per path); Hard is that mask above 191. Paths join (union).
//!   Undo step "Convert Path to Marquee". CS6 puts the marquee on a bitmap already there;
//!   FireCraft (the user's choice) on a new empty bitmap, which goes away again if nothing is
//!   put into it, as after Insert > Empty Bitmap (Escape, another layer).
//! * **Convert Marquee to Path**: the pixels at least half selected become one new path with the
//!   current fill and stroke, on top of the current layer and selected; the marquee ends. Undo
//!   step "Convert Marquee to Path". CS6 puts a node on a pixel centre at each turn of the
//!   outline (a circle gets four, a single pixel none); FireCraft traces the edge itself and
//!   fits smooth curves to it (`firecraft_raster::trace`), with options its dialog previews.

use firecraft_doc::element::{BezierPoint, Contour, Element, ElementKind, Path};
use firecraft_doc::stroke_fw::fill_polygons;
use firecraft_fwpng::Node;
use firecraft_raster::trace::{Outline, TraceOptions};
use firecraft_raster::{Edge, Mask};
use firecraft_stroke::coverage::fill_coverage;
use firecraft_stroke::support::geom::{IRect, Vec2};

use crate::{DocState, ElementRef, PixelSelection, ToolOptions};

/// The path contours for a marquee's outline (its top-left pixel at canvas `at`) fitted with
/// `opts`.
pub fn marquee_contours(outline: &Outline, at: (i64, i64), opts: &TraceOptions) -> Vec<Contour> {
    let (ox, oy) = (at.0 as f64, at.1 as f64);
    outline
        .fit(opts)
        .into_iter()
        .map(|nodes| Contour {
            points: nodes
                .iter()
                .map(|n| {
                    let (x, y) = (n.pt.0 + ox, n.pt.1 + oy);
                    BezierPoint {
                        x,
                        y,
                        pred: (n.pred.0 + ox - x, n.pred.1 + oy - y),
                        succ: (n.succ.0 + ox - x, n.succ.1 + oy - y),
                    }
                })
                .collect(),
            closed: true,
        })
        .collect()
}

/// The paths of `e` for Convert Path to Marquee: itself, or those in a group (at any depth).
fn collect_paths<'a>(e: &'a Element, out: &mut Vec<(&'a Path, Option<&'a Node>)>) {
    match &e.kind {
        ElementKind::Path(p) => out.push((p, e.raw.as_ref())),
        ElementKind::Group(children) => children.iter().for_each(|c| collect_paths(c, out)),
        _ => {}
    }
}

impl DocState {
    /// The selected objects Convert Path to Marquee takes: paths and groups with paths in them.
    fn path_marquee_refs(&self) -> Vec<ElementRef> {
        if self.pixels.is_some() {
            return Vec::new();
        }
        self.selection
            .iter()
            .copied()
            .filter(|r| !r.in_mask())
            .filter(|r| {
                let mut paths = Vec::new();
                if let Some(e) = self.element(*r) {
                    collect_paths(e, &mut paths);
                }
                !paths.is_empty()
            })
            .collect()
    }

    /// Whether Modify > Convert Path to Marquee can run: a path (or a group of them) selected.
    pub fn can_convert_path_to_marquee(&self) -> bool {
        !self.path_marquee_refs().is_empty()
    }

    /// The selection the selected paths' fills make with `edge`: its canvas position and mask,
    /// cut to the canvas. `None` if it selects nothing.
    fn paths_mask(&self, refs: &[ElementRef], edge: Edge) -> Option<(i64, i64, Mask)> {
        let mut paths = Vec::new();
        for r in refs {
            if let Some(e) = self.element(*r) {
                collect_paths(e, &mut paths);
            }
        }
        let feather = match edge {
            Edge::Feather(r) => i64::from(r.min(250)),
            _ => 0,
        };
        let polys: Vec<(Vec<Vec<Vec2>>, bool)> = paths
            .iter()
            .map(|(p, raw)| {
                let even_odd = raw.and_then(|r| r.bool_of("EOF")).unwrap_or(true);
                (fill_polygons(p, (0.0, 0.0)), even_odd)
            })
            .collect();
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for v in polys.iter().flat_map(|(ps, _)| ps.iter().flatten()) {
            if v.x.is_finite() && v.y.is_finite() {
                (x0, y0, x1, y1) = (x0.min(v.x), y0.min(v.y), x1.max(v.x), y1.max(v.y));
            }
        }
        // Only what can reach the canvas (a feather reaches in from `feather` pixels out).
        let (cw, ch) = (i64::from(self.doc.width), i64::from(self.doc.height));
        let pad = feather + 1;
        let ml = (x0.floor() as i64 - pad).max(-pad);
        let mt = (y0.floor() as i64 - pad).max(-pad);
        let mr = (x1.ceil() as i64 + pad).min(cw + pad);
        let mb = (y1.ceil() as i64 + pad).min(ch + pad);
        if x0 > x1 || mr <= ml || mb <= mt {
            return None;
        }
        let rect = IRect::new(ml as i32, mt as i32, mr as i32, mb as i32);
        let mut mask = Mask::new((mr - ml) as u32, (mb - mt) as u32);
        for (ps, even_odd) in &polys {
            let refs: Vec<&[Vec2]> = ps.iter().map(Vec::as_slice).collect();
            let cov = fill_coverage(&refs, rect, *even_odd, true, edge != Edge::Hard);
            for (m, c) in mask.data_mut().iter_mut().zip(&cov.data) {
                *m = (*m).max(*c);
            }
        }
        if let Edge::Feather(r) = edge {
            mask.feather(r);
        }
        self.cut_to_canvas(ml, mt, &mut mask);
        (!mask.is_empty()).then_some((ml, mt, mask))
    }

    /// Modify > Convert Path to Marquee: the selected paths' fills become the pixel selection,
    /// with `edge`, and the paths are deleted. The marquee applies to a new empty bitmap on top
    /// of the current layer, which goes away unless something is put into it. One undo step;
    /// nothing happens when the paths would select nothing (an open line).
    pub fn convert_path_to_marquee(&mut self, edge: Edge) {
        let refs = self.path_marquee_refs();
        let Some((ml, mt, mask)) = self.paths_mask(&refs, edge) else {
            return;
        };
        self.edit("Convert Path to Marquee", |s| {
            s.remove_objects(refs);
            s.selection.clear();
            s.bitmap_edit = None;
            let target = s.push_empty_bitmap();
            let next = PixelSelection {
                target,
                x: ml,
                y: mt,
                mask,
            };
            s.apply_pixels(Some(next), target);
        });
    }

    /// Whether Select > Convert Marquee to Path can run: there is a pixel selection.
    pub fn can_convert_marquee_to_path(&self) -> bool {
        self.pixels.is_some()
    }

    /// The pixel selection's outline, for [`marquee_contours`] (traced once, fitted as often as
    /// a preview needs), and the canvas position of the mask's top-left pixel.
    pub fn marquee_outline(&self) -> Option<(Outline, (i64, i64))> {
        let sel = self.pixels.as_ref()?;
        Some((Outline::new(&sel.mask), (sel.x, sel.y)))
    }

    /// Select > Convert Marquee to Path: a new path along the edge of the pixel selection,
    /// fitted with `opts.trace`, with the current fill and stroke (`opts`), selected on top of
    /// the current layer; the marquee ends. Nothing happens when no pixel is at least half
    /// selected.
    pub fn convert_marquee_to_path(&mut self, opts: &ToolOptions) {
        let Some((outline, at)) = self.marquee_outline() else { return };
        let contours = marquee_contours(&outline, at, &opts.trace);
        self.add_marquee_path(contours, opts);
    }

    /// Convert Marquee to Path with contours already fitted (its dialog's preview).
    pub fn add_marquee_path(&mut self, contours: Vec<Contour>, opts: &ToolOptions) {
        if self.pixels.is_none() {
            return;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in contours.iter().flat_map(|c| &c.points) {
            (x0, y0, x1, y1) = (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y));
        }
        if contours.is_empty() {
            return;
        }
        let path = Path {
            contours,
            fill: opts.new_fill((x0, y0, x1 - x0, y1 - y0)),
            stroke: opts.stroke.map(|color| opts.new_stroke(color)),
            rect: None,
            pcl: None,
            texture_origin: None,
        };
        self.add_element(Element::new(ElementKind::Path(path)), "Convert Marquee to Path");
    }
}

#[cfg(test)]
mod tests {
    use firecraft_doc::Document;
    use firecraft_doc::element::{BezierPoint, Contour, Element, ElementKind, Path};
    use firecraft_raster::{Edge, Rgba, RgbaImage};

    use crate::{DocState, ElementRef, ToolOptions};

    fn doc() -> DocState {
        DocState::new(Document::from_image(RgbaImage::new(200, 150, Rgba::new(255, 255, 255, 255)), None))
    }

    /// Fireworks CS6's `addNewOval`: four nodes, handles 0.55229187 of the radii.
    fn oval(l: f64, t: f64, r: f64, b: f64) -> Element {
        let k = 0.552_291_87;
        let (cx, cy, rx, ry) = ((l + r) / 2.0, (t + b) / 2.0, (r - l) / 2.0, (b - t) / 2.0);
        let p = |x, y, pred, succ| BezierPoint { x, y, pred, succ };
        let points = vec![
            p(l, cy, (0.0, ry * k), (0.0, -ry * k)),
            p(cx, t, (-rx * k, 0.0), (rx * k, 0.0)),
            p(r, cy, (0.0, -ry * k), (0.0, ry * k)),
            p(cx, b, (rx * k, 0.0), (-rx * k, 0.0)),
        ];
        Element::new(ElementKind::Path(Path {
            contours: vec![Contour { points, closed: true }],
            fill: None,
            stroke: None,
            rect: None,
            pcl: None,
            texture_origin: None,
        }))
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
    }

    fn selected_rows(d: &DocState, l: i64, t: i64, w: i64, h: i64) -> Vec<u8> {
        let p = d.pixels.as_ref().unwrap();
        (t..t + h).flat_map(|y| (l..l + w).map(move |x| p.mask.get(x - p.x, y - p.y))).collect()
    }

    /// Fireworks CS6, `addNewOval({left:10.5, top:10.25, right:30, bottom:25})` then
    /// `convertPathToMarquee`: Anti-alias over canvas 10..30 x 10..25, Hard over 11..30 x 10..25
    /// (`getPixelMask`, 2026-12-11).
    const CS6_AA: &str = concat!(
        "0000000000005090c0c0c0c0b070200000000000",
        "0000000080f0ffffffffffffffffffc030000000",
        "000030d0ffffffffffffffffffffffffff800000",
        "0020f0ffffffffffffffffffffffffffffff9000",
        "00c0ffffffffffffffffffffffffffffffffff40",
        "40ffffffffffffffffffffffffffffffffffffc0",
        "80ffffffffffffffffffffffffffffffffffffff",
        "80ffffffffffffffffffffffffffffffffffffff",
        "80ffffffffffffffffffffffffffffffffffffff",
        "60ffffffffffffffffffffffffffffffffffffe0",
        "00e0ffffffffffffffffffffffffffffffffff60",
        "0040ffffffffffffffffffffffffffffffffc000",
        "000060f0ffffffffffffffffffffffffffc01000",
        "00000020c0fffffffffffffffffffff070000000",
        "00000000003090d0fffffffff0b0601000000000",
    );

    #[test]
    fn path_to_marquee_matches_fireworks_cs6() {
        let mut d = doc();
        d.add_element(oval(10.5, 10.25, 30.0, 25.0), "Ellipse");
        assert!(d.can_convert_path_to_marquee());
        d.convert_path_to_marquee(Edge::AntiAlias);
        assert_eq!(selected_rows(&d, 10, 10, 20, 15), hex(CS6_AA));
        // The path is gone; a new empty bitmap on top gets the marquee.
        let layer = d.doc.current_layer;
        assert_eq!(d.doc.layers[layer].elements(d.frame()).len(), 2);
        let target = d.pixels.as_ref().unwrap().target.unwrap();
        assert_eq!(target, ElementRef::new(layer, 1));
        assert!(d.is_empty_bitmap(target));
        assert_eq!(d.history.labels().last(), Some("Convert Path to Marquee"));

        // Hard: the anti-aliased mask above 191.
        let mut d = doc();
        d.add_element(oval(10.5, 10.25, 30.0, 25.0), "Ellipse");
        d.convert_path_to_marquee(Edge::Hard);
        let aa = hex(CS6_AA);
        let hard = selected_rows(&d, 10, 10, 20, 15);
        for (h, a) in hard.iter().zip(&aa) {
            assert_eq!(*h, if *a > 191 { 255 } else { 0 });
        }
    }

    #[test]
    fn the_new_bitmap_goes_unless_used() {
        // Escape (Exit Bitmap Mode): the marquee and the empty bitmap go; the white one stays.
        let mut d = doc();
        d.add_element(oval(20.0, 20.0, 80.0, 60.0), "Ellipse");
        d.convert_path_to_marquee(Edge::AntiAlias);
        assert!(d.exit_bitmap_mode());
        d.drop_empty_bitmaps();
        assert!(d.pixels.is_none());
        assert_eq!(d.doc.layers[d.doc.current_layer].elements(d.frame()).len(), 1);

        // Filled, it stays.
        let mut d = doc();
        d.add_element(oval(20.0, 20.0, 80.0, 60.0), "Ellipse");
        d.convert_path_to_marquee(Edge::AntiAlias);
        let target = d.pixels.as_ref().unwrap().target.unwrap();
        let mut opts = ToolOptions { fill: Some(Rgba::new(255, 0, 0, 255)), ..Default::default() };
        opts.paint.bucket_fill_selection = true;
        d.paint_bucket(50.0, 40.0, &opts);
        assert!(!d.is_empty_bitmap(target));
        assert!(d.exit_bitmap_mode());
        d.drop_empty_bitmaps();
        assert_eq!(d.doc.layers[d.doc.current_layer].elements(d.frame()).len(), 2);
    }

    #[test]
    fn undo_brings_the_path_back() {
        let mut d = doc();
        d.add_element(oval(20.0, 20.0, 80.0, 60.0), "Ellipse");
        let before = d.doc.clone();
        d.convert_path_to_marquee(Edge::Feather(10));
        assert!(d.pixels.is_some());
        d.undo();
        assert_eq!(d.doc, before);
        assert!(d.pixels.is_none());
    }

    #[test]
    fn marquee_to_path_and_back_keeps_the_selection() {
        let mut d = doc();
        d.add_element(oval(20.0, 20.0, 120.0, 100.0), "Ellipse");
        d.convert_path_to_marquee(Edge::Hard);
        let first = d.pixels.clone().unwrap();
        let opts = ToolOptions::default();
        assert!(d.can_convert_marquee_to_path());
        d.convert_marquee_to_path(&opts);
        assert!(d.pixels.is_none());
        assert_eq!(d.history.labels().last(), Some("Convert Marquee to Path"));
        let r = d.selection[0];
        let Some(ElementKind::Path(p)) = d.element(r).map(|e| &e.kind) else { panic!("no path") };
        assert_eq!(p.contours.len(), 1);
        assert!(p.contours[0].points.len() <= 12, "{} nodes", p.contours[0].points.len());
        // On top of its layer.
        assert_eq!(r.position() + 1, d.doc.layers[r.layer].elements(d.frame()).len());
        // Back with Anti-alias: the path keeps to the 50% level of the hard edge (Hard would
        // need three quarters of a pixel, as in Fireworks CS6).
        d.convert_path_to_marquee(Edge::AntiAlias);
        let second = d.pixels.clone().unwrap();
        // Only pixels the outline crosses may change (the curves keep within half a pixel of
        // the stair steps, so a crossed pixel can fall either side of half selected).
        for y in 0..150 {
            for x in 0..200 {
                let a = first.mask.get(x - first.x, y - first.y) > 127;
                let v = second.mask.get(x - second.x, y - second.y);
                assert!(a == (v > 127) || (1..255).contains(&v), "({x}, {y}): {a} then {v}");
            }
        }
    }

    #[test]
    fn path_with_thousands_of_points_converts() {
        // A path with a node per pixel step, as other tools trace selections.
        let points: Vec<BezierPoint> = (0..4000)
            .map(|i| {
                let a = i as f64 / 4000.0 * std::f64::consts::TAU;
                BezierPoint::corner(100.0 + 60.0 * a.cos(), 75.0 + 60.0 * a.sin() + (i % 2) as f64 * 0.5)
            })
            .collect();
        let mut d = doc();
        d.add_element(
            Element::new(ElementKind::Path(Path {
                contours: vec![Contour { points, closed: true }],
                fill: None,
                stroke: None,
                rect: None,
                pcl: None,
                texture_origin: None,
            })),
            "Path",
        );
        d.convert_path_to_marquee(Edge::AntiAlias);
        assert!(d.pixels.as_ref().unwrap().mask.get(100, 75) > 0 || d.pixels_contain(100.0, 75.0));
    }

    #[test]
    fn nothing_to_convert_does_nothing() {
        let mut d = doc();
        assert!(!d.can_convert_path_to_marquee());
        assert!(!d.can_convert_marquee_to_path());
        d.convert_path_to_marquee(Edge::AntiAlias);
        d.convert_marquee_to_path(&ToolOptions::default());
        assert!(d.history.labels().last().is_none());
    }
}
