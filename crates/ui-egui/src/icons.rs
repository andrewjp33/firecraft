//! Tool icons drawn with the painter (FireCraft's own artwork; no third-party assets).

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use firecraft_doc::auto_shape::ShapeKind;
use firecraft_engine::Tool;

fn dashed_rect(p: &Painter, r: Rect, c: Color32) {
    let pts = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    p.extend(Shape::dashed_line(&pts, Stroke::new(1.0, c), 2.0, 2.0));
}

/// Paint `tool`'s icon into `r` (about 16x16) in the theme's ink.
pub fn paint(p: &Painter, r: Rect, tool: Tool, enabled: bool) {
    let pal = crate::theme::pal();
    paint_ink(p, r, tool, if enabled { pal.ink } else { pal.ink_disabled });
}

/// The arrow of the Pointer tools' icons, in the button rectangle `r`.
pub fn pointer_points(r: Rect) -> Vec<Pos2> {
    let r = r.shrink(2.0);
    let at = |fx: f32, fy: f32| pos2(r.left() + fx * r.width(), r.top() + fy * r.height());
    vec![
        at(0.25, 0.05),
        at(0.25, 0.85),
        at(0.45, 0.65),
        at(0.6, 0.95),
        at(0.72, 0.9),
        at(0.58, 0.6),
        at(0.85, 0.6),
    ]
}

/// The Pointer's arrow is black and the Subselect's white, outlined in the other
/// colour, whatever the tile behind them (their colours tell the two tools apart, as in
/// Fireworks). False for other tools.
/// Select Behind is black like the Pointer. Modern softens the outline.
pub fn paint_pointer_bw(p: &Painter, r: Rect, tool: Tool) -> bool {
    let soft = crate::theme::pal().modern;
    let black = Color32::from_gray(0x14);
    let (fill, edge) = match tool {
        Tool::Pointer | Tool::SelectBehind => (
            black,
            if soft { Color32::from_white_alpha(0x70) } else { Color32::WHITE },
        ),
        Tool::Subselect => (
            Color32::WHITE,
            if soft { Color32::from_black_alpha(0xA0) } else { black },
        ),
        _ => return false,
    };
    if tool == Tool::SelectBehind {
        // The object behind, as in its usual icon.
        let s = r.shrink(2.0);
        let at = |fx: f32, fy: f32| pos2(s.left() + fx * s.width(), s.top() + fy * s.height());
        p.rect_filled(Rect::from_min_max(at(0.5, 0.05), at(0.95, 0.5)), 0.0, Color32::from_gray(150));
    }
    p.add(Shape::convex_polygon(pointer_points(r), fill, Stroke::new(1.0, edge)));
    true
}

/// Paint `tool`'s icon into `r` with `c` for its lines (its coloured parts keep their colours).
pub fn paint_ink(p: &Painter, r: Rect, tool: Tool, c: Color32) {
    let s = Stroke::new(1.2, c);
    let pts = pointer_points(r);
    let r = r.shrink(2.0);
    let (x0, y0, w, h) = (r.left(), r.top(), r.width(), r.height());
    let at = |fx: f32, fy: f32| pos2(x0 + fx * w, y0 + fy * h);
    match tool {
        Tool::Pointer | Tool::Subselect | Tool::SelectBehind => {
            if tool == Tool::SelectBehind {
                // A pointer in front of a square (the object behind).
                p.rect_filled(
                    Rect::from_min_max(at(0.5, 0.05), at(0.95, 0.5)),
                    0.0,
                    Color32::from_gray(150),
                );
                p.add(Shape::convex_polygon(pts, c, Stroke::NONE));
            } else if tool == Tool::Pointer {
                p.add(Shape::convex_polygon(pts, c, Stroke::NONE));
            } else {
                p.add(Shape::closed_line(pts, s));
            }
        }
        Tool::Skew => {
            // A slanted box.
            let q = [at(0.3, 0.15), at(0.95, 0.15), at(0.7, 0.85), at(0.05, 0.85)];
            p.add(Shape::closed_line(q.to_vec(), s));
            p.line_segment([at(0.45, 0.02), at(0.8, 0.02)], s);
        }
        Tool::Distort => {
            // An irregular quadrilateral with corner dots.
            let q = [at(0.1, 0.2), at(0.85, 0.05), at(0.95, 0.9), at(0.25, 0.75)];
            let fill = s.color;
            p.add(Shape::closed_line(q.to_vec(), s));
            for c in q {
                p.rect_filled(Rect::from_center_size(c, egui::vec2(3.0, 3.0)), 0.0, fill);
            }
        }
        Tool::Scale => {
            p.rect_stroke(
                Rect::from_min_max(at(0.1, 0.35), at(0.65, 0.9)),
                0.0,
                s,
                egui::StrokeKind::Inside,
            );
            p.line_segment([at(0.4, 0.6), at(0.9, 0.1)], s);
            p.line_segment([at(0.65, 0.1), at(0.9, 0.1)], s);
            p.line_segment([at(0.9, 0.1), at(0.9, 0.35)], s);
        }
        Tool::NineSlice => {
            p.rect_stroke(
                Rect::from_min_max(at(0.1, 0.1), at(0.9, 0.9)),
                0.0,
                s,
                egui::StrokeKind::Inside,
            );
            for f in [0.37, 0.63] {
                p.extend(Shape::dashed_line(
                    &[at(f, 0.1), at(f, 0.9)],
                    Stroke::new(1.0, Color32::from_rgb(0, 120, 220)),
                    1.5,
                    1.5,
                ));
                p.extend(Shape::dashed_line(
                    &[at(0.1, f), at(0.9, f)],
                    Stroke::new(1.0, Color32::from_rgb(0, 120, 220)),
                    1.5,
                    1.5,
                ));
            }
        }
        // Two interlocking corner brackets turned as the Crop tool's cursor (and Fireworks'
        // icon): the left one runs down past the frame and right along its top, the other up
        // past it and left along its bottom; a thin tick across the frame.
        Tool::Crop => {
            p.line_segment([at(0.25, 0.25), at(0.25, 1.0)], s);
            p.line_segment([at(0.25, 0.25), at(1.0, 0.25)], s);
            p.line_segment([at(0.75, 0.0), at(0.75, 0.75)], s);
            p.line_segment([at(0.0, 0.75), at(0.75, 0.75)], s);
            p.line_segment([at(0.36, 0.36), at(0.64, 0.64)], Stroke::new(1.0, s.color));
        }
        Tool::Marquee => dashed_rect(p, Rect::from_min_max(at(0.1, 0.2), at(0.9, 0.8)), c),
        Tool::OvalMarquee => {
            let pts: Vec<Pos2> = (0..=24)
                .map(|i| {
                    let t = i as f32 / 24.0 * std::f32::consts::TAU;
                    at(0.5 + 0.42 * t.cos(), 0.5 + 0.3 * t.sin())
                })
                .collect();
            p.extend(Shape::dashed_line(&pts, Stroke::new(1.0, c), 2.0, 2.0));
        }
        Tool::Lasso => {
            let pts: Vec<Pos2> = (0..=20)
                .map(|i| {
                    let t = i as f32 / 20.0 * std::f32::consts::TAU;
                    at(0.5 + 0.4 * t.cos(), 0.4 + 0.25 * t.sin())
                })
                .collect();
            p.add(Shape::line(pts, s));
            p.line_segment([at(0.3, 0.6), at(0.25, 0.95)], s);
        }
        // A loop of straight sides, as the Lasso's, with its tail.
        Tool::PolygonLasso => {
            let pts = vec![
                at(0.15, 0.25),
                at(0.55, 0.12),
                at(0.9, 0.3),
                at(0.75, 0.62),
                at(0.3, 0.6),
                at(0.15, 0.25),
            ];
            p.add(Shape::line(pts, s));
            p.line_segment([at(0.3, 0.6), at(0.25, 0.95)], s);
        }
        // The Oval Marquee's dashes with a brush.
        Tool::SelectionBrush => {
            let pts: Vec<Pos2> = (0..=24)
                .map(|i| {
                    let t = i as f32 / 24.0 * std::f32::consts::TAU;
                    at(0.42 + 0.36 * t.cos(), 0.62 + 0.28 * t.sin())
                })
                .collect();
            p.extend(Shape::dashed_line(&pts, Stroke::new(1.0, c), 2.0, 2.0));
            p.line_segment([at(0.95, 0.04), at(0.72, 0.32)], Stroke::new(2.5, c));
            let tip = vec![at(0.76, 0.42), at(0.62, 0.28), at(0.5, 0.42), at(0.46, 0.6), at(0.64, 0.54)];
            p.add(Shape::convex_polygon(tip, Color32::from_gray(220), s));
        }
        // Turned as the Magic Wand's cursor (and Fireworks' icon): the sparkle top left, the
        // stick down to the right.
        Tool::MagicWand => {
            p.line_segment([at(0.85, 0.9), at(0.4, 0.45)], Stroke::new(2.0, c));
            let star = at(0.28, 0.3);
            for k in 0..4 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4 * 2.0;
                p.line_segment(
                    [star, star + vec2(a.cos(), a.sin()) * 4.0],
                    Stroke::new(1.0, Color32::from_rgb(230, 170, 0)),
                );
            }
        }
        Tool::Brush => {
            p.line_segment([at(0.85, 0.1), at(0.4, 0.6)], Stroke::new(1.6, c));
            p.circle_filled(at(0.3, 0.72), 3.0, Color32::from_rgb(60, 60, 200));
        }
        Tool::Pencil => {
            p.line_segment(
                [at(0.85, 0.1), at(0.2, 0.75)],
                Stroke::new(3.0, Color32::from_rgb(230, 190, 60)),
            );
            p.line_segment([at(0.2, 0.75), at(0.1, 0.9)], s);
        }
        Tool::Eraser => {
            let pts = vec![at(0.1, 0.65), at(0.5, 0.25), at(0.9, 0.45), at(0.5, 0.85)];
            p.add(Shape::convex_polygon(pts, Color32::from_rgb(250, 200, 200), s));
        }
        Tool::Blur => {
            p.circle(at(0.5, 0.6), w * 0.25, Color32::from_rgb(120, 160, 230), s);
        }
        // A hand stamp, light grey with a darker outline: a knob and a neck widening into a base
        // with rounded ends. The pink rubber sits flat against the base, a little narrower than it
        // and without an outline. The same colours in every theme and state.
        Tool::RubberStamp => {
            // Sizes are points in a tool button (22 x 19 here): the outline 1, the pad 3 high.
            // Straight edges are on whole screen pixels, so they stay sharp.
            let k = (w / 22.0).min(h / 19.0);
            let ppp = p.ctx().pixels_per_point();
            let snap = |v: f32| (v * ppp).round() / ppp;
            let pixel = 1.0 / ppp;
            let line = snap(k).max(pixel);
            // Centred by what shows on Modern's buttons, where the outline blends in.
            let (cx, top) = (snap(x0 + w / 2.0), snap(y0 + (h - 18.0 * k) / 2.0));
            let y = |v: f32| top + snap(v * k);
            // Half the base's width, and where the pad starts.
            let half = (8.5 * k * ppp).floor() / ppp;
            let base = y(14.0);
            // The grey part, grown by `d` for its outline.
            let body = |d: f32, c: Color32| {
                p.circle_filled(pos2(cx, top + 4.85 * k), 3.85 * k + d, c);
                let (a, b) = (2.2 * k + d, 3.1 * k + d);
                let (n0, n1) = (top + 7.0 * k, top + 11.5 * k);
                let neck = vec![pos2(cx - a, n0), pos2(cx + a, n0), pos2(cx + b, n1), pos2(cx - b, n1)];
                p.add(Shape::convex_polygon(neck, c, Stroke::NONE));
                let r = Rect::from_min_max(pos2(cx - half, y(10.5)), pos2(cx + half, base)).expand(d);
                p.rect_filled(r, (1.5 * k + d).round(), c);
            };
            body(line, Color32::from_gray(0x66));
            body(0.0, Color32::from_gray(0xDC));
            let inset = snap(0.5 * k).max(pixel);
            let r = (1.5 * k).round() as u8;
            p.rect_filled(
                Rect::from_min_max(pos2(cx - half + inset, base), pos2(cx + half - inset, y(17.0))),
                egui::CornerRadius { nw: 0, ne: 0, sw: r, se: r },
                Color32::from_rgb(0xC7, 0x6C, 0x8C),
            );
        }
        Tool::Eyedropper => {
            p.line_segment([at(0.15, 0.9), at(0.65, 0.4)], Stroke::new(1.5, c));
            p.circle_filled(at(0.75, 0.25), 3.0, c);
        }
        Tool::PaintBucket => {
            let pts = vec![at(0.2, 0.45), at(0.55, 0.15), at(0.85, 0.5), at(0.5, 0.85)];
            p.add(Shape::convex_polygon(pts, Color32::from_gray(220), s));
            p.circle_filled(at(0.15, 0.75), 2.5, Color32::from_rgb(40, 120, 220));
        }
        Tool::Gradient => {
            let pts = vec![at(0.2, 0.45), at(0.55, 0.15), at(0.85, 0.5), at(0.5, 0.85)];
            p.add(Shape::convex_polygon(pts, Color32::from_gray(150), s));
            p.line_segment([at(0.3, 0.5), at(0.75, 0.5)], Stroke::new(2.0, Color32::WHITE));
        }
        // The bucket pouring a sparkle.
        Tool::ContentFill => {
            let pts = vec![at(0.3, 0.38), at(0.6, 0.1), at(0.92, 0.42), at(0.62, 0.72)];
            p.add(Shape::convex_polygon(pts, Color32::from_gray(220), s));
            sparkle(p, at(0.24, 0.72), w * 0.26);
        }
        // A brush over a sparkle.
        Tool::ContentBrush => {
            p.line_segment([at(0.9, 0.08), at(0.62, 0.4)], Stroke::new(2.5, c));
            let tip = vec![at(0.66, 0.5), at(0.52, 0.36), at(0.4, 0.5), at(0.36, 0.68), at(0.54, 0.62)];
            p.add(Shape::convex_polygon(tip, Color32::from_gray(220), s));
            sparkle(p, at(0.24, 0.74), w * 0.24);
        }
        Tool::Line => {
            p.line_segment([at(0.1, 0.9), at(0.9, 0.1)], s);
        }
        Tool::Pen => {
            let pts = vec![at(0.5, 0.05), at(0.75, 0.55), at(0.5, 0.95), at(0.25, 0.55)];
            p.add(Shape::convex_polygon(pts, c, Stroke::NONE));
        }
        // Kept clear of the slot's flyout marker in the bottom right corner.
        Tool::Rectangle => {
            p.rect_stroke(
                Rect::from_min_max(at(0.12, 0.22), at(0.8, 0.72)),
                0.0,
                s,
                egui::StrokeKind::Inside,
            );
        }
        Tool::Ellipse => {
            p.add(egui::epaint::EllipseShape::stroke(
                at(0.5, 0.5),
                vec2(w * 0.42, h * 0.3),
                s,
            ));
        }
        Tool::Shape(kind) => auto_shape_icon(p, kind, at, s),
        Tool::Text => {
            p.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                "A",
                egui::FontId::proportional(15.0),
                c,
            );
        }
        Tool::Freeform | Tool::Knife => {
            let pts = vec![
                at(0.1, 0.8),
                at(0.3, 0.3),
                at(0.5, 0.7),
                at(0.7, 0.2),
                at(0.9, 0.6),
            ];
            p.add(Shape::line(pts, s));
        }
        Tool::Hotspot => {
            let rr = Rect::from_min_max(at(0.1, 0.15), at(0.9, 0.85));
            p.rect_filled(rr, 0.0, Color32::from_rgb(0, 200, 230));
            p.rect_stroke(rr, 0.0, s, egui::StrokeKind::Inside);
        }
        Tool::Slice => {
            let rr = Rect::from_min_max(at(0.1, 0.15), at(0.9, 0.85));
            p.rect_filled(rr, 0.0, Color32::from_rgb(120, 220, 120));
            p.line_segment(
                [at(0.1, 0.5), at(0.9, 0.5)],
                Stroke::new(1.0, Color32::from_rgb(200, 0, 0)),
            );
        }
        Tool::Hand => {
            p.circle_stroke(at(0.5, 0.6), w * 0.28, s);
            for k in 0..4 {
                let x = 0.3 + k as f32 * 0.13;
                p.line_segment([at(x, 0.15), at(x, 0.45)], s);
            }
        }
        Tool::Zoom => {
            p.circle_stroke(at(0.4, 0.4), w * 0.28, s);
            p.line_segment([at(0.6, 0.6), at(0.95, 0.95)], Stroke::new(2.0, c));
        }
    }
}

/// Small UI glyphs, painted (the suite's font set carries no symbol/emoji faces).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    TriangleUp,
    TriangleDown,
    TriangleRight,
    Eye,
    Lock,
    /// A chain (the Layers panel's link between an object and its mask, Fireworks CS).
    Link,
    /// Add Mask (the Layers panel's footer): a frame with a filled circle in it.
    AddMask,
    Plus,
    /// New Layer: a folder with a plus.
    NewLayer,
    /// New Sublayer: the same, smaller, on a branch.
    NewSubLayer,
    /// New Page: a sheet with a plus.
    NewPage,
    Trash,
    /// The Layers panel's New Bitmap Image: a transparent (checkered) image.
    NewBitmap,
    Folder,
    /// A Bitmap symbol's Painting layer: a picture.
    Painting,
    Globe,
    Pencil,
    Bucket,
    Swap,
    Defaults,
    NoColor,
    Opacity,
    First,
    /// Turn clockwise / counter-clockwise (the Property inspector's animation rotation buttons).
    TurnCw,
    TurnCcw,
    /// Previous frame (Fireworks MX's footer: a left triangle, then a bar).
    PrevFrame,
    /// Next frame (a bar, then a right triangle).
    NextFrame,
    Play,
    Stop,
    Last,
    /// Edit Color (the Optimize panel): a color wheel.
    ColorWheel,
    /// Snap to Web Safe: a cube.
    WebCube,
    /// Add Color: a page with a plus.
    AddSwatch,
    /// The transparency eyedroppers: a checkered swatch, an eyedropper, and "=", "+" or "-"
    /// (Select Transparent Color, Add Color to Transparency, Remove Color from Transparency).
    ClearPick(char),
    /// A double-headed arrow across (width) or up and down (height): the Marquee's Style fields.
    ArrowsH,
    ArrowsV,
    /// A panel's options menu (the right end of its title): three lines over a small down
    /// triangle.
    Options,
    /// A layer shared across frames (the right end of its row in the Layers panel): a film
    /// strip, a frame between two sprocket edges.
    Shared,
    /// A layer shared with other pages: a sheet of paper between two arrows.
    SharedPages,
}

/// The Content-Aware tools' blue four-pointed sparkle, `long` from its middle to its tips.
fn sparkle(p: &egui::Painter, o: Pos2, long: f32) {
    let short = long * 0.29;
    // Two slim diamonds: egui fills convex shapes only.
    for (a, b) in [(long, short), (short, long)] {
        let tips = vec![o + vec2(-a, 0.0), o + vec2(0.0, -b), o + vec2(a, 0.0), o + vec2(0.0, b)];
        p.add(Shape::convex_polygon(tips, Color32::from_rgb(40, 120, 220), Stroke::NONE));
    }
}

/// A layer's folder filling `r`.
/// An Auto Shape tool's icon: the shape's outline, kept clear of the flyout marker in the bottom
/// right corner. `at` places a point given as fractions of the icon's box.
fn auto_shape_icon(p: &Painter, kind: ShapeKind, at: impl Fn(f32, f32) -> Pos2, s: Stroke) {
    // A rectangle 0.12..0.8 by 0.22..0.72 with corners cut by `c`: each corner's two ends, and
    // where its curve's handles point (none: straight).
    let cut = |toward: fn(Pos2, Pos2, Pos2) -> Option<Pos2>| {
        let (x0, y0, x1, y1, c) = (0.12, 0.22, 0.8, 0.72, 0.16);
        let corners = [
            ((x0, y0), (x0, y0 + c), (x0 + c, y0)),
            ((x1, y0), (x1 - c, y0), (x1, y0 + c)),
            ((x1, y1), (x1, y1 - c), (x1 - c, y1)),
            ((x0, y1), (x0 + c, y1), (x0, y1 - c)),
        ];
        let mut ends: Vec<(Pos2, Pos2, Option<Pos2>)> = Vec::new();
        for (k, a, b) in corners {
            let (k, a, b) = (at(k.0, k.1), at(a.0, a.1), at(b.0, b.1));
            ends.push((a, b, toward(k, a, b)));
        }
        for (i, (a, b, t)) in ends.iter().enumerate() {
            match t {
                Some(t) => {
                    let pull = |q: Pos2| q + (*t - q) * 0.55;
                    p.add(egui::epaint::CubicBezierShape::from_points_stroke([*a, pull(*a), pull(*b), *b], false, Color32::TRANSPARENT, s));
                }
                None => {
                    p.line_segment([*a, *b], s);
                }
            }
            if let Some(next) = ends.get((i + 1) % 4) {
                p.line_segment([*b, next.0], s);
            }
        }
    };
    match kind {
        ShapeKind::RoundedRectangle => cut(|k, _, _| Some(k)),
        ShapeKind::BeveledRectangle => cut(|_, _, _| None),
        ShapeKind::ChamferRectangle => cut(|k, a, b| Some(a + (b - k))),
        ShapeKind::LShape => {
            let pts = [(0.15, 0.15), (0.85, 0.15), (0.85, 0.42), (0.42, 0.42), (0.42, 0.85), (0.15, 0.85)];
            p.add(Shape::closed_line(pts.iter().map(|q| at(q.0, q.1)).collect(), s));
        }
        ShapeKind::SmartPolygon => {
            let corner = |i: u32| {
                let a = std::f32::consts::TAU * (i as f32) / 7.0;
                at(0.47 + 0.36 * a.sin(), 0.5 - 0.36 * a.cos())
            };
            p.add(Shape::closed_line((0..7).map(corner).collect(), s));
        }
        ShapeKind::Spiral => {
            // Two turns, from 0.03 of the box out to 0.42.
            let point = |i: u32| {
                let t = i as f32 * 0.2;
                let far = 0.03 * (t * 0.21).exp();
                at(0.47 + far * t.cos(), 0.5 + far * t.sin())
            };
            p.add(Shape::line((0..=63).map(point).collect(), s));
        }
        ShapeKind::ArrowLine => {
            let (a, b) = (at(0.12, 0.78), at(0.78, 0.22));
            p.line_segment([a, b], s);
            p.add(Shape::convex_polygon(vec![b, at(0.5, 0.3), at(0.7, 0.5)], s.color, Stroke::NONE));
        }
        ShapeKind::ConnectorLine => {
            let pts = [(0.12, 0.25), (0.47, 0.25), (0.47, 0.75), (0.82, 0.75)];
            p.add(Shape::line(pts.iter().map(|q| at(q.0, q.1)).collect(), s));
        }
        ShapeKind::Doughnut => {
            p.circle_stroke(at(0.47, 0.5), 0.36 * (at(1.0, 0.0).x - at(0.0, 0.0).x), s);
            p.circle_stroke(at(0.47, 0.5), 0.14 * (at(1.0, 0.0).x - at(0.0, 0.0).x), s);
        }
        ShapeKind::Pie => {
            let r = 0.36 * (at(1.0, 0.0).x - at(0.0, 0.0).x);
            let c = at(0.47, 0.5);
            let arc: Vec<Pos2> = (0..=27).map(|i| {
                let a = std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI * 1.5 / 27.0;
                c + vec2(r * a.sin(), -r * a.cos())
            }).collect();
            let mut pts = vec![c];
            pts.extend(arc);
            p.add(Shape::closed_line(pts, s));
            p.line_segment([c, c + vec2(0.0, -r)], s);
        }
        ShapeKind::Arrow => {
            let pts = [(0.1, 0.38), (0.5, 0.38), (0.5, 0.2), (0.86, 0.5), (0.5, 0.8), (0.5, 0.62), (0.1, 0.62)];
            p.add(Shape::closed_line(pts.iter().map(|q| at(q.0, q.1)).collect(), s));
        }
        ShapeKind::MeasureTool => {
            p.line_segment([at(0.1, 0.55), at(0.84, 0.55)], s);
            p.line_segment([at(0.1, 0.35), at(0.1, 0.75)], s);
            p.line_segment([at(0.84, 0.35), at(0.84, 0.75)], s);
            p.line_segment([at(0.22, 0.25), at(0.72, 0.25)], Stroke::new(1.0, s.color));
        }
        ShapeKind::Star => {
            let point = |i: u32| {
                let far = if i.is_multiple_of(2) { 0.45 } else { 0.19 };
                let a = std::f32::consts::PI * (i as f32) / 5.0;
                at(0.5 + far * a.sin(), 0.54 - far * a.cos())
            };
            p.add(Shape::closed_line((0..10).map(point).collect(), s));
        }
    }
}

fn folder(p: &Painter, r: Rect) {
    let (w, h) = (r.width(), r.height());
    let body = Rect::from_min_max(pos2(r.left(), r.top() + h * 0.15), r.max);
    let tab = Rect::from_min_size(r.min, vec2(w * 0.44, h * 0.23));
    p.rect_filled(body, 1.0, Color32::from_rgb(240, 200, 90));
    p.rect_filled(tab, 1.0, Color32::from_rgb(220, 170, 60));
}

/// A framed picture, 11 by 9 points: hills under a sunny sky. Its edges are on whole pixels.
fn painting(p: &Painter, r: Rect) {
    let scale = p.pixels_per_point();
    let o = r.min + vec2(0.0, 1.0);
    let at = |x: f32, y: f32| pos2(((o.x + x) * scale).round() / scale, ((o.y + y) * scale).round() / scale);
    let area = |x0, y0, x1, y1| Rect::from_min_max(at(x0, y0), at(x1, y1));
    p.rect_filled(area(0.0, 0.0, 11.0, 9.0), 0.0, Color32::from_rgb(120, 82, 48));
    p.rect_filled(area(1.0, 1.0, 10.0, 8.0), 0.0, Color32::from_rgb(140, 200, 245));
    p.rect_filled(area(7.0, 2.0, 9.0, 4.0), 0.0, Color32::from_rgb(255, 225, 70));
    let hill = vec![at(1.0, 6.0), at(4.0, 3.0), at(9.0, 8.0), at(1.0, 8.0)];
    p.add(Shape::convex_polygon(hill, Color32::from_rgb(50, 140, 70), Stroke::NONE));
    let hill = vec![at(5.0, 8.0), at(8.0, 5.0), at(10.0, 7.0), at(10.0, 8.0)];
    p.add(Shape::convex_polygon(hill, Color32::from_rgb(90, 175, 80), Stroke::NONE));
}

/// The Layers panel's New buttons: what they make in gray, with a plus over its lower right corner
/// (the user's design, newLayerSketch_fc.png). Positions are in points from `o`, edges on whole
/// pixels.
struct NewIcon<'a> {
    p: &'a Painter,
    o: egui::Pos2,
    c: Color32,
    enabled: bool,
    dark: bool,
    /// Physical pixels per point.
    scale: f32,
}

impl<'a> NewIcon<'a> {
    fn new(p: &'a Painter, o: egui::Pos2, c: Color32) -> Self {
        let pal = crate::theme::pal();
        Self { p, o, c, enabled: c != pal.glyph_disabled, dark: pal.dark, scale: p.pixels_per_point() }
    }

    fn snap(&self, v: f32) -> f32 {
        (v * self.scale).round() / self.scale
    }

    /// A line's width: about a point.
    fn line(&self) -> f32 {
        self.scale.round().max(1.0) / self.scale
    }

    fn fill(&self, x0: f32, y0: f32, x1: f32, y1: f32, radius: f32, color: Color32) {
        let at = |x: f32, y: f32| pos2(self.snap(self.o.x + x), self.snap(self.o.y + y));
        self.p.rect_filled(Rect::from_min_max(at(x0, y0), at(x1, y1)), radius, color);
    }

    /// `light` in light themes: the grays as bright as the layers' yellow folder. `dark` in dark
    /// ones: as many steps of perceived lightness (L*) from the panel, the other way.
    fn gray(&self, light: u8, dark: u8) -> Color32 {
        Color32::from_gray(if self.dark { dark } else { light }).gamma_multiply(if self.enabled { 1.0 } else { 0.5 })
    }

    /// New Layer, or New Sublayer (`sub`): a folder, the sublayer's smaller and on a branch.
    fn folder(&self, sub: bool) {
        let (left, top, tab_width) = if sub { (2.5, 1.0, 4.0) } else { (0.0, 0.0, 4.5) };
        if sub {
            self.fill(-0.5, -1.5, -0.5 + self.line(), 6.0, 0.0, self.c);
            self.fill(-0.5, 6.0 - self.line(), left, 6.0, 0.0, self.c);
        }
        self.fill(left, top + 1.5, 11.0, 9.0, 1.5, self.gray(0xCC, 0x5E));
        self.fill(left, top, left + tab_width, top + 2.0, 1.0, self.gray(0xB2, 0x77));
        self.plus();
    }

    /// New Page: a sheet with its upper right corner turned down.
    fn page(&self) {
        let (edge, sheet) = (self.gray(0xB2, 0x77), self.gray(0xFF, 0x2C));
        self.fill(1.5, 0.0, 9.5, 10.0, 0.0, edge);
        self.fill(2.5, 1.0, 8.5, 9.0, 0.0, sheet);
        self.fill(6.5, 0.0, 9.5, 3.0, 0.0, self.gray(0xCC, 0x5E));
        self.plus();
    }

    /// A layer shared with other pages, 15 by 10: a sheet with a folded corner between two arrows.
    fn shared_pages(&self) {
        let (left, right, bottom, fold) = (4.0, 11.0, 10.0, 3.0);
        // (A mesh: single pixels vanish as filled rectangles.)
        let mut mesh = egui::Mesh::default();
        let at = |x: f32, y: f32| pos2(self.snap(self.o.x + x), self.snap(self.o.y + y));
        let mut line = |x0: f32, y0: f32, x1: f32, y1: f32| mesh.add_colored_rect(Rect::from_min_max(at(x0, y0), at(x1, y1)), self.c);
        line(left, 0.0, left + 1.0, bottom);
        line(left, bottom - 1.0, right, bottom);
        line(right - 1.0, fold, right, bottom);
        line(left, 0.0, right - fold, 1.0);
        // The corner: its two edges and the slope.
        line(right - fold - 1.0, 0.0, right - fold, fold + 1.0);
        line(right - fold - 1.0, fold, right, fold + 1.0);
        for i in [1.0, 2.0] {
            line(right - fold + i - 1.0, i, right - fold + i, i + 1.0);
        }
        for i in [0.0, 1.0, 2.0] {
            let (top, end) = (bottom / 2.0 - i - 1.0, bottom / 2.0 + i + 1.0);
            line(i, top, i + 1.0, end);
            line(14.0 - i, top, 15.0 - i, end);
        }
        self.p.add(Shape::mesh(mesh));
    }

    /// New Bitmap Image: an empty (checkered) picture.
    fn bitmap(&self) {
        self.fill(0.0, 1.0, 11.0, 9.0, 0.0, self.gray(0xB2, 0x77));
        self.fill(1.0, 2.0, 10.0, 8.0, 0.0, self.gray(0xFF, 0x2C));
        for (x, y) in [(1.0, 2.0), (7.0, 2.0), (4.0, 5.0)] {
            self.fill(x, y, x + 3.0, y + 3.0, 0.0, self.gray(0xCC, 0x5E));
        }
        self.plus();
    }

    /// The plus: both arms equally long on either side of the same square.
    fn plus(&self) {
        let line = self.line();
        let at = |v: f32| self.snap(v - line / 2.0);
        let square = Rect::from_min_size(pos2(at(self.o.x + 10.0), at(self.o.y + 7.75)), vec2(line, line));
        let arm = at(3.25);
        // Black on the light themes' grays; otherwise the color of the other icons.
        let color = if self.enabled && !self.dark { Color32::BLACK } else { self.c };
        self.p.rect_filled(square.expand2(vec2(arm, 0.0)), 0.0, color);
        self.p.rect_filled(square.expand2(vec2(0.0, arm)), 0.0, color);
    }
}

pub fn paint_glyph(p: &Painter, r: Rect, g: Glyph, c: Color32) {
    let s = Stroke::new(1.2, c);
    let at = |fx: f32, fy: f32| pos2(r.left() + fx * r.width(), r.top() + fy * r.height());
    match g {
        Glyph::ArrowsH | Glyph::ArrowsV => {
            // Drawn across, then turned for the vertical one.
            let pt = |a: f32, b: f32| if g == Glyph::ArrowsH { at(a, b) } else { at(b, a) };
            p.line_segment([pt(0.1, 0.5), pt(0.9, 0.5)], s);
            for (tip, back) in [(0.1, 0.32), (0.9, 0.68)] {
                p.add(Shape::convex_polygon(
                    vec![pt(tip, 0.5), pt(back, 0.28), pt(back, 0.72)],
                    c,
                    Stroke::NONE,
                ));
            }
        }
        Glyph::TriangleUp => {
            p.add(Shape::convex_polygon(
                vec![at(0.2, 0.7), at(0.8, 0.7), at(0.5, 0.25)],
                c,
                Stroke::NONE,
            ));
        }
        Glyph::TriangleDown => {
            p.add(Shape::convex_polygon(
                vec![at(0.2, 0.3), at(0.8, 0.3), at(0.5, 0.75)],
                c,
                Stroke::NONE,
            ));
        }
        Glyph::TriangleRight | Glyph::Play => {
            p.add(Shape::convex_polygon(
                vec![at(0.3, 0.2), at(0.75, 0.5), at(0.3, 0.8)],
                c,
                Stroke::NONE,
            ));
        }
        Glyph::Eye => {
            p.add(egui::epaint::EllipseShape::stroke(
                at(0.5, 0.5),
                vec2(r.width() * 0.4, r.height() * 0.22),
                s,
            ));
            p.circle_filled(at(0.5, 0.5), r.height() * 0.13, c);
        }
        Glyph::Lock => {
            p.rect_filled(Rect::from_min_max(at(0.25, 0.45), at(0.75, 0.85)), 1.0, c);
            p.circle_stroke(at(0.5, 0.42), r.width() * 0.17, s);
        }
        Glyph::Link => {
            // Two links of a vertical chain, overlapping in the middle.
            let w = r.width() * 0.34;
            for (top, bottom) in [(0.08, 0.58), (0.42, 0.92)] {
                p.rect_stroke(
                    Rect::from_min_max(pos2(r.center().x - w / 2.0, at(0.0, top).y), pos2(r.center().x + w / 2.0, at(0.0, bottom).y)),
                    w / 2.0,
                    s,
                    egui::StrokeKind::Middle,
                );
            }
        }
        Glyph::AddMask => {
            let box_ = Rect::from_min_max(at(0.15, 0.2), at(0.85, 0.8));
            p.rect_stroke(box_, 0.0, s, egui::StrokeKind::Inside);
            p.circle_filled(box_.center(), box_.height() * 0.3, c);
        }
        Glyph::Options => {
            for y in [0.2, 0.38, 0.56] {
                p.line_segment([at(0.15, y), at(0.85, y)], Stroke::new(1.0, c));
            }
            p.add(egui::Shape::convex_polygon(
                vec![at(0.32, 0.7), at(0.68, 0.7), at(0.5, 0.9)],
                c,
                Stroke::NONE,
            ));
        }
        Glyph::SharedPages => NewIcon::new(p, r.center() - vec2(7.5, 5.0), c).shared_pages(),
        Glyph::Shared => {
            // Two sprocket edges with a frame between them.
            for x in [0.12, 0.88] {
                p.line_segment([at(x, 0.15), at(x, 0.85)], Stroke::new(1.0, c));
                for y in [0.28, 0.5, 0.72] {
                    let dx = if x < 0.5 { 0.1 } else { -0.1 };
                    p.line_segment([at(x, y), at(x + dx, y)], Stroke::new(1.0, c));
                }
            }
            p.rect_stroke(
                Rect::from_min_max(at(0.32, 0.25), at(0.68, 0.75)),
                0.0,
                Stroke::new(1.0, c),
                egui::StrokeKind::Inside,
            );
        }
        Glyph::Plus => {
            p.line_segment([at(0.2, 0.5), at(0.8, 0.5)], Stroke::new(1.5, c));
            p.line_segment([at(0.5, 0.2), at(0.5, 0.8)], Stroke::new(1.5, c));
        }
        Glyph::Trash => {
            p.rect_stroke(
                Rect::from_min_max(at(0.28, 0.32), at(0.72, 0.88)),
                0.0,
                s,
                egui::StrokeKind::Inside,
            );
            p.line_segment([at(0.18, 0.25), at(0.82, 0.25)], s);
            p.line_segment([at(0.42, 0.15), at(0.58, 0.15)], s);
        }
        Glyph::NewLayer | Glyph::NewSubLayer => NewIcon::new(p, r.min, c).folder(g == Glyph::NewSubLayer),
        Glyph::NewPage => NewIcon::new(p, r.min, c).page(),
        Glyph::NewBitmap => NewIcon::new(p, r.min, c).bitmap(),
        Glyph::Folder => folder(p, Rect::from_min_max(at(0.1, 0.2), at(0.9, 0.85))),
        Glyph::Painting => painting(p, r),
        Glyph::Globe => {
            p.circle_stroke(
                at(0.5, 0.5),
                r.width() * 0.38,
                Stroke::new(1.0, Color32::from_rgb(40, 110, 200)),
            );
            p.line_segment(
                [at(0.12, 0.5), at(0.88, 0.5)],
                Stroke::new(1.0, Color32::from_rgb(40, 110, 200)),
            );
            p.add(egui::epaint::EllipseShape::stroke(
                at(0.5, 0.5),
                vec2(r.width() * 0.16, r.height() * 0.38),
                Stroke::new(1.0, Color32::from_rgb(40, 110, 200)),
            ));
        }
        Glyph::Pencil => paint_ink(p, r.expand(2.0), Tool::Pencil, c),
        Glyph::Bucket => paint_ink(p, r.expand(2.0), Tool::PaintBucket, c),
        Glyph::Swap => {
            p.line_segment([at(0.25, 0.75), at(0.75, 0.25)], s);
            p.line_segment([at(0.75, 0.25), at(0.5, 0.25)], s);
            p.line_segment([at(0.75, 0.25), at(0.75, 0.5)], s);
            p.line_segment([at(0.25, 0.75), at(0.5, 0.75)], s);
            p.line_segment([at(0.25, 0.75), at(0.25, 0.5)], s);
        }
        Glyph::Defaults => {
            p.rect_filled(
                Rect::from_min_max(at(0.1, 0.1), at(0.6, 0.6)),
                0.0,
                Color32::BLACK,
            );
            p.rect_filled(
                Rect::from_min_max(at(0.4, 0.4), at(0.9, 0.9)),
                0.0,
                Color32::from_gray(153),
            );
        }
        Glyph::NoColor => {
            p.rect_stroke(
                Rect::from_min_max(at(0.15, 0.15), at(0.85, 0.85)),
                0.0,
                Stroke::new(1.0, c),
                egui::StrokeKind::Inside,
            );
            p.line_segment([at(0.15, 0.85), at(0.85, 0.15)], Stroke::new(1.5, Color32::RED));
        }
        Glyph::Opacity => {
            p.rect_stroke(
                Rect::from_min_max(at(0.15, 0.15), at(0.85, 0.85)),
                0.0,
                s,
                egui::StrokeKind::Inside,
            );
            p.rect_filled(Rect::from_min_max(at(0.15, 0.15), at(0.5, 0.5)), 0.0, c);
            p.rect_filled(Rect::from_min_max(at(0.5, 0.5), at(0.85, 0.85)), 0.0, c);
        }
        Glyph::Stop => {
            p.rect_filled(Rect::from_min_max(at(0.25, 0.25), at(0.75, 0.75)), 0.0, c);
        }
        Glyph::TurnCw | Glyph::TurnCcw => {
            // An arc most of the way round, open at the top, with an arrowhead at its end.
            let cw = g == Glyph::TurnCw;
            let c0 = at(0.5, 0.55);
            let rad = r.width() * 0.32;
            let pts: Vec<Pos2> = (0..=20)
                .map(|i| {
                    let t = -80.0_f32 + i as f32 * (300.0 / 20.0);
                    let a = if cw { t } else { 180.0 - t }.to_radians();
                    pos2(c0.x + rad * a.cos(), c0.y + rad * a.sin())
                })
                .collect();
            let [.., before, end] = pts.as_slice() else { return };
            let (before, end) = (*before, *end);
            p.add(Shape::line(pts, s));
            // Arrowhead at the arc's end, pointing the way it turns.
            let dir = (end - before).normalized();
            let side = vec2(-dir.y, dir.x);
            let tip = end + dir * r.width() * 0.12;
            p.add(Shape::convex_polygon(
                vec![tip, end - side * r.width() * 0.14, end + side * r.width() * 0.14],
                c,
                Stroke::NONE,
            ));
        }
        Glyph::PrevFrame | Glyph::NextFrame => {
            let (bar, tip, base) = if g == Glyph::PrevFrame {
                (0.72, 0.2, 0.6)
            } else {
                (0.28, 0.8, 0.4)
            };
            p.line_segment([at(bar, 0.2), at(bar, 0.8)], Stroke::new(1.5, c));
            p.add(Shape::convex_polygon(
                vec![at(base, 0.2), at(tip, 0.5), at(base, 0.8)],
                c,
                Stroke::NONE,
            ));
        }
        Glyph::ColorWheel => {
            if c == crate::theme::pal().glyph_disabled {
                p.circle_filled(r.center(), r.width() * 0.42, c);
            } else {
                crate::fpui::color_picker::paint_wheel(p, r.center(), r.width() * 0.42);
            }
        }
        Glyph::WebCube => {
            // An isometric cube: hexagon outline, and the three edges meeting at the front corner.
            let hex = [at(0.5, 0.1), at(0.88, 0.3), at(0.88, 0.72), at(0.5, 0.92), at(0.12, 0.72), at(0.12, 0.3)];
            p.add(Shape::closed_line(hex.to_vec(), s));
            let mid = at(0.5, 0.5);
            for q in [at(0.12, 0.3), at(0.88, 0.3), at(0.5, 0.92)] {
                p.line_segment([mid, q], s);
            }
        }
        Glyph::AddSwatch => {
            p.rect_stroke(Rect::from_min_max(at(0.3, 0.12), at(0.85, 0.78)), 0.0, s, egui::StrokeKind::Inside);
            let plus = Stroke::new(1.6, c);
            p.line_segment([at(0.08, 0.72), at(0.48, 0.72)], plus);
            p.line_segment([at(0.28, 0.52), at(0.28, 0.92)], plus);
        }
        Glyph::ClearPick(sign) => {
            // A 2 x 2 checkered swatch.
            let sw = Rect::from_min_max(at(0.05, 0.35), at(0.55, 0.85));
            p.rect_filled(sw, 0.0, Color32::WHITE);
            let h = sw.size() / 2.0;
            p.rect_filled(Rect::from_min_size(sw.min, h), 0.0, Color32::from_gray(170));
            p.rect_filled(Rect::from_min_size(sw.min + h, h), 0.0, Color32::from_gray(170));
            p.rect_stroke(sw, 0.0, Stroke::new(1.0, c), egui::StrokeKind::Inside);
            // The eyedropper, from the top right down to the swatch.
            p.line_segment([at(0.42, 0.52), at(0.78, 0.16)], Stroke::new(1.6, c));
            p.circle_filled(at(0.82, 0.12), r.width() * 0.09, c);
            let sign_at = |fx: f32, fy: f32| at(fx, fy);
            let st = Stroke::new(1.2, c);
            match sign {
                '+' => {
                    p.line_segment([sign_at(0.64, 0.8), sign_at(0.96, 0.8)], st);
                    p.line_segment([sign_at(0.8, 0.64), sign_at(0.8, 0.96)], st);
                }
                '-' => {
                    p.line_segment([sign_at(0.64, 0.8), sign_at(0.96, 0.8)], st);
                }
                _ => {
                    p.line_segment([sign_at(0.64, 0.72), sign_at(0.96, 0.72)], st);
                    p.line_segment([sign_at(0.64, 0.88), sign_at(0.96, 0.88)], st);
                }
            }
        }
        Glyph::First | Glyph::Last => {
            let (bar, tip, base) = if g == Glyph::First {
                (0.25, 0.3, 0.75)
            } else {
                (0.75, 0.7, 0.25)
            };
            p.line_segment([at(bar, 0.2), at(bar, 0.8)], Stroke::new(1.5, c));
            p.add(Shape::convex_polygon(
                vec![at(base, 0.2), at(tip, 0.5), at(base, 0.8)],
                c,
                Stroke::NONE,
            ));
        }
    }
}

/// A frameless glyph button.
pub fn glyph_button(ui: &mut egui::Ui, g: Glyph, size: f32, enabled: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(
        vec2(size, size),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    if resp.hovered() && enabled {
        hover_frame(ui, r);
    }
    let pal = crate::theme::pal();
    let c = if enabled { ink(ui) } else { pal.glyph_disabled };
    paint_glyph(ui.painter(), r.shrink(2.0), g, c);
    resp
}

/// The glyph colour here: the theme's ink, or the text colour a panel overrides it with (the
/// Modern Tools sidebar's light ink).
fn ink(ui: &egui::Ui) -> Color32 {
    ui.visuals().override_text_color.unwrap_or(crate::theme::pal().glyph)
}

/// A glyph button's hover outline (Modern: a soft rounded backing).
fn hover_frame(ui: &egui::Ui, r: Rect) {
    let pal = crate::theme::pal();
    if pal.modern {
        let fill = if ui.visuals().override_text_color.is_some() { pal.tool_hover } else { pal.button_active };
        ui.painter().rect_filled(r, r.height() * 0.3, fill);
    } else {
        ui.painter().rect_stroke(
            r,
            1.0,
            Stroke::new(1.0, if pal.dark { pal.text_weak } else { Color32::from_gray(150) }),
            egui::StrokeKind::Inside,
        );
    }
}

/// A frameless glyph button whose glyph shows only while `shown` (the Layers panel's eye and
/// lock columns); clickable either way.
pub fn glyph_toggle(ui: &mut egui::Ui, g: Glyph, size: f32, shown: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(size, size), egui::Sense::click());
    if resp.hovered() {
        hover_frame(ui, r);
    }
    if shown {
        paint_glyph(ui.painter(), r.shrink(2.0), g, ink(ui));
    }
    resp
}

/// A non-interactive glyph.
pub fn glyph(ui: &mut egui::Ui, g: Glyph, size: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    paint_glyph(ui.painter(), r.shrink(2.0), g, ink(ui));
}
