//! Edit > Paste Attributes: the clipboard's top object's look on the selected objects. Measured
//! in Fireworks MX through its script API (`dom.clipCopy`, `dom.clipPasteAttributes`); see
//! docs/behavior/clipboard.md.

use firecraft_doc::{EffectEntry, Element, ElementKind, Fill, Stroke, Text, TextRun};
use firecraft_raster::BlendMode;

use crate::{Clipboard, DocState, ElementRef};

/// What Paste Attributes takes from an object.
#[derive(Clone, Debug)]
struct Attributes {
    opacity: f32,
    blend: BlendMode,
    effects: Vec<EffectEntry>,
    /// A path's or text's fill and stroke (`None` from bitmaps, groups, instances).
    paint: Option<Paint>,
}

#[derive(Clone, Debug)]
struct Paint {
    fill: Option<Fill>,
    stroke: Option<Stroke>,
    fill_over_stroke: bool,
    /// The box the fill's handles are placed in: a pasted gradient keeps its place relative to
    /// it, scaled to the target's box.
    frame: Option<(f64, f64, f64, f64)>,
    /// A text object's formatting (its first run's), for text targets.
    text: Option<TextStyle>,
}

#[derive(Clone, Debug)]
struct TextStyle {
    run: TextRun,
    anti_alias: u8,
    auto_kern: bool,
}

impl Attributes {
    fn of(e: &Element) -> Attributes {
        Attributes {
            opacity: e.opacity,
            blend: e.blend,
            effects: e.effects.clone(),
            paint: paint_of(paint_element(e)),
        }
    }
}

/// The object whose fill and stroke count for `e`: a masked object holding one object stands
/// for it (as [`DocState::paint_ref`]).
fn paint_element(e: &Element) -> &Element {
    match &e.kind {
        ElementKind::Masked { content, .. } if content.len() == 1 => content.first().map_or(e, paint_element),
        _ => e,
    }
}

fn paint_of(e: &Element) -> Option<Paint> {
    match &e.kind {
        ElementKind::Path(p) => Some(Paint {
            fill: p.fill.clone(),
            stroke: p.stroke.clone(),
            fill_over_stroke: e.raw.as_ref().and_then(|n| n.bool_of("FOT")).unwrap_or(false),
            frame: e.bounds(),
            text: None,
        }),
        ElementKind::Text(t) if !t.on_path => {
            let run = t.runs.first()?.clone();
            Some(Paint {
                // Plain-coloured text gives a path a solid fill of its colour (measured).
                fill: Some(t.fill.clone().unwrap_or_else(|| crate::fills::solid_fill(run.color))),
                stroke: t.stroke.clone(),
                fill_over_stroke: t.fill_over_stroke,
                frame: attribute_box(e),
                text: Some(TextStyle {
                    run,
                    anti_alias: t.anti_alias,
                    auto_kern: t.auto_kern,
                }),
            })
        }
        _ => None,
    }
}

/// The box Fireworks MX places a fill's handles in: a path's bounds; a text object's block
/// grown by 4 pixels on each side (its `left`/`top`/`width`/`height` in MX's script API).
fn attribute_box(e: &Element) -> Option<(f64, f64, f64, f64)> {
    match &e.kind {
        ElementKind::Text(t) if t.matrix == firecraft_raster::transform::Affine::IDENTITY && t.anchor.is_none() => {
            let (l, top, r, b) = t.rect;
            Some((l - 4.0, top - 4.0, r - l + 8.0, b - top + 8.0))
        }
        _ => e.bounds(),
    }
}

/// `fill`'s handles moved from box `from` to box `to`: where they were relative to `from`,
/// scaled to `to` on each axis (measured: a linear gradient pasted from a 50 x 40 rectangle
/// onto an 80 x 80 one).
fn placed(fill: &Fill, from: Option<(f64, f64, f64, f64)>, to: Option<(f64, f64, f64, f64)>) -> Fill {
    let mut f = fill.clone();
    let (Some(from), Some(to)) = (from, to) else {
        return f;
    };
    let axis = |v: f64, a0: f64, aw: f64, b0: f64, bw: f64| {
        if aw.abs() < 1e-9 {
            b0 + (v - a0)
        } else {
            b0 + (v - a0) / aw * bw
        }
    };
    for h in f.handles_mut() {
        *h = (axis(h.0, from.0, from.2, to.0, to.2), axis(h.1, from.1, from.3, to.1, to.3));
    }
    f
}

impl DocState {
    /// Whether Edit > Paste Attributes has something to paste onto.
    pub fn can_paste_attributes(&self) -> bool {
        !self.selection.is_empty()
    }

    /// Edit > Paste Attributes (measured in Fireworks MX): the top object of `clip` lends every
    /// selected object its opacity, blend mode and Live Effects; paths and text objects take its
    /// fill and stroke too (a group's or masked object's member paths and text objects take them,
    /// the group its own opacity, blend mode and effects), and text objects its formatting, all
    /// but the font, baseline shift, indent, paragraph spacing and orientation. One undo step.
    pub fn paste_attributes(&mut self, clip: &Clipboard) {
        let Some(attrs) = clip.elements.last().map(Attributes::of) else {
            return;
        };
        if self.selection.is_empty() {
            return;
        }
        let mut targets = self.motion_refs();
        targets.sort();
        targets.dedup();
        self.edit("Paste Attributes", |s| {
            for &r in &targets {
                if let Some(e) = s.element_mut(r) {
                    e.opacity = attrs.opacity;
                    e.blend = attrs.blend;
                }
                let er = s.effect_ref(r);
                if let Some(e) = s.element_mut(er) {
                    crate::set_element_effects(e, &attrs.effects);
                }
                if let Some(paint) = &attrs.paint {
                    let mut leaves = Vec::new();
                    s.paint_leaves(s.paint_ref(r), &mut leaves);
                    for leaf in leaves {
                        s.paste_paint(leaf, paint);
                    }
                }
            }
        });
    }

    /// The paths and text objects in `r`: itself, or a group's or masked object's members
    /// (not masks), through nested ones.
    fn paint_leaves(&self, r: ElementRef, out: &mut Vec<ElementRef>) {
        let Some(e) = self.element(r) else { return };
        match &e.kind {
            ElementKind::Path(_) | ElementKind::Text(_) => out.push(r),
            ElementKind::Group(c) | ElementKind::Masked { content: c, .. } => {
                for i in 0..c.len() {
                    if let Some(child) = r.child(i) {
                        self.paint_leaves(child, out);
                    }
                }
            }
            _ => {}
        }
    }

    fn paste_paint(&mut self, r: ElementRef, paint: &Paint) {
        let Some(e) = self.element(r) else { return };
        let to = attribute_box(e);
        let fill = paint.fill.as_ref().map(|f| placed(f, paint.frame, to));
        match &e.kind {
            ElementKind::Path(_) => {
                let Some(e) = self.element_mut(r) else { return };
                if let ElementKind::Path(p) = &mut e.kind {
                    p.fill = fill;
                    p.stroke.clone_from(&paint.stroke);
                }
                let raw = e
                    .raw
                    .get_or_insert_with(|| firecraft_fwpng::Node::vector("PTH", Vec::new()));
                let flag = firecraft_fwpng::Node::bool("FOT", paint.fill_over_stroke);
                match raw.children.iter_mut().find(|c| c.is("FOT")) {
                    Some(c) => *c = flag,
                    None => raw.children.push(flag),
                }
            }
            ElementKind::Text(t) if !t.on_path => {
                self.change_text(r, |t| paste_into_text(t, paint, fill));
            }
            _ => {}
        }
    }
}

/// A text object takes a path's or text's fill, stroke and formatting. With no fill to give,
/// it keeps its own (text always has one).
fn paste_into_text(t: &mut Text, paint: &Paint, fill: Option<Fill>) {
    if let Some(f) = fill {
        let c = f.color;
        t.color = c;
        t.runs.iter_mut().for_each(|run| run.color = c);
        // Plain colour lives in the runs (as `read_text` keeps it).
        t.fill = Some(f).filter(|f| {
            f.gradient.is_some() || f.pattern.is_some() || f.dither.is_some() || f.texture_amount > 0
        });
    }
    t.stroke.clone_from(&paint.stroke);
    t.fill_over_stroke = paint.fill_over_stroke;
    if let Some(style) = &paint.text {
        let s = &style.run;
        // Measured: the font, baseline shift, indent and paragraph spacing stay the target's
        // (each run's own), the rest is the source's first run's, in every run.
        for run in &mut t.runs {
            run.size = s.size;
            run.bold = s.bold;
            run.italic = s.italic;
            run.faux_bold = s.faux_bold;
            run.faux_italic = s.faux_italic;
            run.underline = s.underline;
            run.h_scale = s.h_scale;
            run.tracking = s.tracking;
            run.leading = s.leading;
            run.leading_px = s.leading_px;
            run.align = s.align;
        }
        t.size = s.size;
        t.bold = s.bold;
        t.italic = s.italic;
        t.underline = s.underline;
        t.anti_alias = style.anti_alias;
        t.auto_kern = style.auto_kern;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ToolOptions;
    use firecraft_doc::{Bitmap, Document};
    use firecraft_raster::{Rgba, RgbaImage};

    fn doc() -> DocState {
        DocState::new(Document::new(400, 300, 72.0, None))
    }

    fn rect(d: &mut DocState, r: (f64, f64, f64, f64), fill: Rgba, stroke: Option<Rgba>) -> ElementRef {
        let opts = ToolOptions {
            fill: Some(fill),
            stroke,
            ..ToolOptions::default()
        };
        d.add_shape(r, false, &opts);
        d.selection[0]
    }

    fn text(d: &mut DocState, at: (f64, f64), f: impl Fn(&mut TextRun)) -> ElementRef {
        let mut t = crate::text::new_text((at.0, at.1, at.0 + 150.0, at.1 + 30.0), false, &ToolOptions::default());
        crate::text::insert(&mut t, 0, "Text", None);
        t.runs.iter_mut().for_each(|r| f(r));
        crate::text::refresh(&mut t);
        d.add_element(Element::new(ElementKind::Text(t)), "Text");
        d.selection[0]
    }

    fn copy_of(d: &DocState, r: ElementRef) -> Clipboard {
        Clipboard {
            elements: vec![d.element(r).cloned().unwrap()],
            ..Clipboard::default()
        }
    }

    fn path(d: &DocState, r: ElementRef) -> &firecraft_doc::Path {
        match d.element(r).map(|e| &e.kind) {
            Some(ElementKind::Path(p)) => p,
            k => panic!("a path, not {k:?}"),
        }
    }

    fn text_of(d: &DocState, r: ElementRef) -> &Text {
        match d.element(r).map(|e| &e.kind) {
            Some(ElementKind::Text(t)) => t,
            k => panic!("text, not {k:?}"),
        }
    }

    fn shadow() -> EffectEntry {
        EffectEntry::new(vec![("EffectIsVisible".into(), firecraft_doc::EffectParam::Text("true".into()))])
    }

    #[test]
    fn a_path_takes_another_paths_look() {
        let mut d = doc();
        let a = rect(&mut d, (10.0, 10.0, 60.0, 50.0), Rgba::new(255, 0, 0, 255), Some(Rgba::new(0, 0, 255, 255)));
        d.set_opacity(50.0, false);
        d.set_blend(BlendMode::Multiply);
        d.set_effects(vec![shadow()], "Effects");
        d.edit_stroke("Stroke", false, |s| s.placement = 0);
        let b = rect(&mut d, (100.0, 10.0, 160.0, 50.0), Rgba::new(0, 255, 0, 255), None);
        let clip = copy_of(&d, a);
        d.selection = vec![b];
        d.paste_attributes(&clip);
        let e = d.element(b).unwrap();
        assert_eq!((e.opacity, e.blend, e.effects.len()), (50.0, BlendMode::Multiply, 1));
        let p = path(&d, b);
        assert_eq!(p.fill.as_ref().map(|f| f.color), Some(Rgba::new(255, 0, 0, 255)));
        assert_eq!(p.stroke.as_ref().map(|s| (s.color, s.placement)), Some((Rgba::new(0, 0, 255, 255), 0)));
        // Its shape stays.
        let r = e.bounds().map(|(x, y, w, h)| [x, y, w, h].map(|v| (v * 1e6).round() / 1e6));
        assert_eq!(r, Some([100.0, 10.0, 60.0, 40.0]));
        assert_eq!(d.selection, vec![b]);
        assert_eq!(d.history.labels().last(), Some("Paste Attributes"));
        d.undo();
        assert_eq!(d.element(b).map(|e| e.opacity), Some(100.0));
    }

    #[test]
    fn no_stroke_and_the_top_object_win() {
        let mut d = doc();
        let a = rect(&mut d, (10.0, 10.0, 60.0, 50.0), Rgba::new(255, 0, 0, 255), Some(Rgba::BLACK));
        let top = rect(&mut d, (10.0, 100.0, 60.0, 150.0), Rgba::new(0x12, 0x34, 0x56, 255), None);
        let t1 = rect(&mut d, (100.0, 10.0, 160.0, 50.0), Rgba::WHITE, Some(Rgba::BLACK));
        let t2 = rect(&mut d, (200.0, 10.0, 260.0, 50.0), Rgba::WHITE, Some(Rgba::BLACK));
        // Copied bottom first, as `DocState::copy` makes it.
        let clip = Clipboard {
            elements: vec![d.element(a).cloned().unwrap(), d.element(top).cloned().unwrap()],
            ..Clipboard::default()
        };
        d.selection = vec![t1, t2];
        d.paste_attributes(&clip);
        for t in [t1, t2] {
            let p = path(&d, t);
            assert_eq!(p.fill.as_ref().map(|f| f.color), Some(Rgba::new(0x12, 0x34, 0x56, 255)));
            assert!(p.stroke.is_none());
        }
    }

    #[test]
    fn gradient_handles_keep_their_place_in_the_box() {
        let mut d = doc();
        let a = rect(&mut d, (10.0, 10.0, 60.0, 50.0), Rgba::WHITE, None);
        d.set_fill_category("fc_Linear", &ToolOptions::default());
        d.set_fill_handles(false, (15.0, 33.0), (65.0, 33.0), (15.0, 83.0));
        let b = rect(&mut d, (200.0, 100.0, 280.0, 180.0), Rgba::WHITE, None);
        let clip = copy_of(&d, a);
        d.selection = vec![b];
        d.paste_attributes(&clip);
        let g = path(&d, b).fill.as_ref().and_then(|f| f.gradient.clone()).unwrap();
        // Fireworks MX: (208, 146), (288, 146), (208, 246).
        let r = |p: (f64, f64)| (p.0.round(), p.1.round());
        assert!([g.start, g.end, g.side].iter().all(|p| (p.0 - p.0.round()).abs() < 1e-6 && (p.1 - p.1.round()).abs() < 1e-6));
        assert_eq!((r(g.start), r(g.end), r(g.side)), ((208.0, 146.0), (288.0, 146.0), (208.0, 246.0)));
    }

    #[test]
    fn text_keeps_its_font_and_takes_the_rest() {
        let mut d = doc();
        let s = text(&mut d, (10.0, 10.0), |r| {
            r.font = "Arial".into();
            r.size = 24.0;
            r.italic = true;
            r.underline = true;
            r.align = 1;
            r.leading = 1.5;
            r.tracking = 0.1;
            r.h_scale = 1.2;
            r.baseline_shift = 3.0;
            r.indent = 5.0;
            r.color = Rgba::new(0xaa, 0, 0, 255);
        });
        let x = text(&mut d, (10.0, 100.0), |r| {
            r.font = "Times New Roman".into();
            r.size = 12.0;
        });
        let clip = copy_of(&d, s);
        d.selection = vec![x];
        d.paste_attributes(&clip);
        let t = text_of(&d, x);
        let r = &t.runs[0];
        assert_eq!(r.font, "Times New Roman");
        assert_eq!((r.size, r.italic, r.underline, r.align), (24.0, true, true, 1));
        assert_eq!((r.leading, r.tracking, r.h_scale), (1.5, 0.1, 1.2));
        assert_eq!((r.baseline_shift, r.indent), (0.0, 0.0));
        assert_eq!(r.color, Rgba::new(0xaa, 0, 0, 255));
    }

    #[test]
    fn a_path_colours_text_and_text_colours_a_path() {
        let mut d = doc();
        let a = rect(&mut d, (10.0, 10.0, 60.0, 50.0), Rgba::new(255, 0, 0, 255), Some(Rgba::BLACK));
        let x = text(&mut d, (10.0, 100.0), |r| r.size = 14.0);
        let clip = copy_of(&d, a);
        d.selection = vec![x];
        d.paste_attributes(&clip);
        let t = text_of(&d, x);
        assert_eq!((t.runs[0].color, t.runs[0].size), (Rgba::new(255, 0, 0, 255), 14.0));
        assert!(t.stroke.is_some() && t.fill.is_none());
        // And back: the text's colour as a solid fill, its (no) stroke.
        let b = rect(&mut d, (200.0, 10.0, 260.0, 50.0), Rgba::WHITE, None);
        let y = text(&mut d, (10.0, 200.0), |r| r.color = Rgba::new(0, 0, 0xaa, 255));
        let clip = copy_of(&d, y);
        d.selection = vec![b];
        d.paste_attributes(&clip);
        let p = path(&d, b);
        assert_eq!(p.fill.as_ref().map(|f| f.color), Some(Rgba::new(0, 0, 0xaa, 255)));
        assert!(p.stroke.is_none());
    }

    #[test]
    fn a_group_takes_effects_its_members_paint() {
        let mut d = doc();
        let a = rect(&mut d, (10.0, 10.0, 60.0, 50.0), Rgba::new(255, 0, 0, 255), None);
        d.set_opacity(50.0, false);
        let g1 = rect(&mut d, (100.0, 10.0, 150.0, 50.0), Rgba::WHITE, None);
        let g2 = rect(&mut d, (160.0, 10.0, 210.0, 50.0), Rgba::WHITE, None);
        let clip = copy_of(&d, a);
        d.selection = vec![g1, g2];
        d.group();
        let g = d.selection[0];
        d.paste_attributes(&clip);
        assert_eq!(d.element(g).map(|e| e.opacity), Some(50.0));
        for i in 0..2 {
            let c = g.child(i).unwrap();
            assert_eq!(d.element(c).map(|e| e.opacity), Some(100.0));
            assert_eq!(path(&d, c).fill.as_ref().map(|f| f.color), Some(Rgba::new(255, 0, 0, 255)));
        }
    }

    #[test]
    fn a_bitmap_lends_and_takes_only_opacity_blend_and_effects() {
        let mut d = doc();
        let mut bm = Element::new(ElementKind::Bitmap(Bitmap {
            x: 0,
            y: 0,
            image: RgbaImage::new(10, 10, Rgba::WHITE),
        }));
        bm.opacity = 30.0;
        d.add_element(bm, "Add");
        let b = d.selection[0];
        let a = rect(&mut d, (10.0, 10.0, 60.0, 50.0), Rgba::new(255, 0, 0, 255), Some(Rgba::BLACK));
        let clip = copy_of(&d, b);
        d.selection = vec![a];
        d.paste_attributes(&clip);
        assert_eq!(d.element(a).map(|e| e.opacity), Some(30.0));
        assert!(path(&d, a).stroke.is_some(), "a bitmap has no stroke to give");
        d.set_opacity(80.0, false);
        let clip = copy_of(&d, a);
        d.selection = vec![b];
        d.paste_attributes(&clip);
        assert_eq!(d.element(b).map(|e| e.opacity), Some(80.0));
    }
}
