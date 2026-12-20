//! Commands > Creative > Fade Image (Auto Vector Mask in Fireworks CS6): the selected object
//! fades out through a vector mask, a rectangle over it with a black-to-white gradient.
//! Measured in both programs, which make the same eight masks; see docs/behavior/masks.md.

use firecraft_doc::{Contour, Element, ElementKind, Fill, MaskFlags, MaskMode, Path, RectShape, RenderCtx};
use firecraft_raster::Rgba;
use firecraft_raster::gradient::{Gradient, GradientKind};

use crate::masks::masked_one;
use crate::{DocState, ElementRef, ToolOptions};

/// The eight fades, in Fireworks MX's order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fade {
    /// The left side fades out.
    #[default]
    Left,
    Right,
    Top,
    Bottom,
    /// Fades out from the center, in a circle (as wide as the object).
    Radial,
    Ellipse,
    Rectangle,
    Waves,
}

impl Fade {
    pub const ALL: [Self; 8] = [
        Self::Left,
        Self::Right,
        Self::Top,
        Self::Bottom,
        Self::Radial,
        Self::Ellipse,
        Self::Rectangle,
        Self::Waves,
    ];

    /// The name it is kept by in the settings.
    pub fn key(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Radial => "radial",
            Self::Ellipse => "ellipse",
            Self::Rectangle => "rectangle",
            Self::Waves => "waves",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.key() == key)
    }

    fn category(self) -> &'static str {
        match self {
            Self::Left | Self::Right | Self::Top | Self::Bottom => "fc_Linear",
            Self::Radial => "fc_Circular",
            Self::Ellipse => "fc_Elliptical",
            Self::Rectangle => "fc_Rectangular",
            Self::Waves => "fc_Waves",
        }
    }

    /// The mask's gradient over `bounds` (x, y, w, h): white shows the object, black hides it.
    pub fn gradient(self, bounds: (f64, f64, f64, f64)) -> Gradient {
        let (x, y, w, h) = bounds;
        let kind = GradientKind::from_category(self.category()).unwrap_or(GradientKind::Linear);
        // Left and Top run from black to white, the others from white to black.
        let (from, to) = match self {
            Self::Left | Self::Top => (Rgba::BLACK, Rgba::WHITE),
            _ => (Rgba::WHITE, Rgba::BLACK),
        };
        let mut g = crate::fills::new_gradient(
            kind,
            vec![(0.0, from), (1.0, to)],
            crate::fills::opaque_ramp(),
            bounds,
        );
        if matches!(self, Self::Top | Self::Bottom) {
            let cx = x + w / 2.0;
            (g.start, g.end, g.side) = ((cx, y), (cx, y + h), (cx - w, y));
        }
        g
    }
}

impl DocState {
    /// The object Fade Image applies to: the one selected object, or the owner of the selected
    /// mask (a fade just made leaves its mask selected, and fading again replaces it). Fireworks
    /// refuses several objects ("Please group your selection or select just one object").
    pub fn fade_target(&self) -> Option<ElementRef> {
        if self.pixels.is_some() {
            return None;
        }
        self.selected_mask_owner().or_else(|| self.paste_as_mask_target())
    }

    /// Fade Image: `target` gets a grayscale vector mask, a rectangle over all it draws filled
    /// with `fade`'s gradient, in place of any mask it had. The mask is selected, its gradient's
    /// handles ready to drag; one undo step, "Fade Image".
    pub fn fade_image(&mut self, target: ElementRef, fade: Fade, opts: &ToolOptions) {
        if self.fade_area(target).is_some() {
            self.edit("Fade Image", |s| s.fade_now(target, fade, opts));
        }
    }

    /// The Fade Image dialog's preview, during a live edit begun when it opened: the document as
    /// it was then, with `fade` applied (`None`: as it was, `target` selected).
    pub fn preview_fade(&mut self, target: ElementRef, fade: Option<Fade>, opts: &ToolOptions) {
        let Some(e) = &self.live_edit else { return };
        self.doc = e.before.clone();
        self.selection = vec![target];
        if let Some(fade) = fade {
            self.fade_now(target, fade, opts);
        }
        self.touch();
    }

    /// The whole pixels `target`'s mask covers: all that its objects draw, strokes included, and
    /// not its own effects (they apply to the faded look).
    fn fade_area(&self, target: ElementRef) -> Option<(f64, f64, f64, f64)> {
        let ctx = RenderCtx {
            symbols: &self.doc.symbols,
            frame: self.frame(),
            math: self.doc.color_math,
            interpolation: self.doc.interpolation,
            mx_perspective: self.doc.mx_perspective,
            ..RenderCtx::EMPTY
        };
        let el = self.element(target)?;
        let rects: Vec<_> = match &el.kind {
            ElementKind::Masked { content, .. } => content.iter().filter_map(|c| c.picture_bounds(&ctx)).collect(),
            _ => {
                let mut bare = el.clone();
                bare.effects.clear();
                bare.picture_bounds(&ctx).into_iter().collect()
            }
        };
        const EPS: f64 = 1e-6;
        let x0 = rects.iter().map(|r| r.0).fold(f64::MAX, f64::min);
        let y0 = rects.iter().map(|r| r.1).fold(f64::MAX, f64::min);
        let x1 = rects.iter().map(|r| r.0 + r.2).fold(f64::MIN, f64::max);
        let y1 = rects.iter().map(|r| r.1 + r.3).fold(f64::MIN, f64::max);
        let (x0, y0) = ((x0 + EPS).floor(), (y0 + EPS).floor());
        let (x1, y1) = ((x1 - EPS).ceil(), (y1 - EPS).ceil());
        (!rects.is_empty() && x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
    }

    fn fade_now(&mut self, target: ElementRef, fade: Fade, opts: &ToolOptions) {
        let Some(bounds) = self.fade_area(target) else { return };
        let (x, y, w, h) = bounds;
        let rect = RectShape::new(x, y, x + w, y + h, 0.0);
        let new_mask = Element::new(ElementKind::Path(Path {
            contours: vec![Contour {
                points: rect.contour().points,
                closed: true,
            }],
            fill: Some(Fill {
                color: Rgba::BLACK,
                category: fade.category().to_owned(),
                anti_alias: true,
                feather: 0,
                gradient: Some(fade.gradient(bounds)),
                pattern: None,
                dither: None,
                dither_transparent: false,
                texture: opts.fill_texture.clone(),
                texture_amount: 0,
                texture_transparent: false,
            }),
            stroke: None,
            rect: Some(rect),
            pcl: None,
            texture_origin: None,
        }));
        let Some(el) = self.element_mut(target) else { return };
        if let ElementKind::Masked {
            mask,
            mode,
            cache,
            cache_key,
            flags,
            ..
        } = &mut el.kind
        {
            **mask = new_mask;
            *mode = MaskMode::Grayscale;
            *cache = None;
            *cache_key = 0;
            *flags = MaskFlags::default();
        } else {
            let content = std::mem::replace(el, Element::new(ElementKind::Group(Vec::new())));
            *el = masked_one(content, new_mask, MaskMode::Grayscale);
        }
        self.selection = target.mask().into_iter().collect();
        self.make_current(target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_doc::Document;

    /// The document measured: a red 240 x 120 rectangle at 60, 80 on 400 x 300.
    fn doc(stroke: Option<Rgba>, size: u32) -> (DocState, ToolOptions) {
        let opts = ToolOptions {
            fill: Some(Rgba::new(255, 0, 0, 255)),
            stroke,
            stroke_size: size as _,
            ..Default::default()
        };
        let mut d = DocState::new(Document::new(400, 300, 72.0, Some(Rgba::WHITE)));
        d.add_shape((60.0, 80.0, 300.0, 200.0), false, &opts);
        d.selection = vec![ElementRef::new(0, 0)];
        (d, opts)
    }

    fn mask_of(d: &DocState) -> (&Path, MaskMode, MaskFlags) {
        match &d.element(ElementRef::new(0, 0)).unwrap().kind {
            ElementKind::Masked { mask, mode, flags, .. } => match &mask.kind {
                ElementKind::Path(p) => (p, *mode, *flags),
                k => panic!("not a path: {}", matches!(k, ElementKind::Bitmap(_))),
            },
            _ => panic!("not masked"),
        }
    }

    /// Fireworks MX's fill handles and first stop for each fade (read back 2026-12-20; CS6's are
    /// the same but for the side handle of the linear ones, which nothing uses).
    #[test]
    fn fades_are_fireworks() {
        type Row = (Fade, &'static str, (f64, f64), (f64, f64), (f64, f64), Rgba);
        let (b, w) = (Rgba::BLACK, Rgba::WHITE);
        let measured: [Row; 8] = [
            (Fade::Left, "fc_Linear", (60.0, 140.0), (300.0, 140.0), (60.0, 380.0), b),
            (Fade::Right, "fc_Linear", (60.0, 140.0), (300.0, 140.0), (60.0, 380.0), w),
            (Fade::Top, "fc_Linear", (180.0, 80.0), (180.0, 200.0), (-60.0, 80.0), b),
            (Fade::Bottom, "fc_Linear", (180.0, 80.0), (180.0, 200.0), (-60.0, 80.0), w),
            (Fade::Radial, "fc_Circular", (180.0, 140.0), (300.0, 140.0), (180.0, 80.0), w),
            (Fade::Ellipse, "fc_Elliptical", (180.0, 140.0), (300.0, 140.0), (180.0, 80.0), w),
            (Fade::Rectangle, "fc_Rectangular", (180.0, 140.0), (300.0, 140.0), (180.0, 80.0), w),
            (Fade::Waves, "fc_Waves", (180.0, 140.0), (240.0, 170.0), (180.0, 80.0), w),
        ];
        for (fade, category, start, end, side, first) in measured {
            let (mut d, opts) = doc(None, 1);
            let target = d.fade_target().unwrap();
            d.fade_image(target, fade, &opts);
            let (p, mode, flags) = mask_of(&d);
            assert_eq!((mode, flags), (MaskMode::Grayscale, MaskFlags::default()), "{fade:?}");
            let r = p.rect.unwrap();
            assert_eq!((r.left, r.top, r.right, r.bottom), (60.0, 80.0, 300.0, 200.0), "{fade:?}");
            let f = p.fill.as_ref().unwrap();
            let g = f.gradient.as_ref().unwrap();
            assert_eq!((f.category.as_str(), g.start, g.end, g.side), (category, start, end, side), "{fade:?}");
            assert_eq!(g.colors[0].1, first, "{fade:?}");
            assert!(p.stroke.is_none());
            assert_eq!(d.selection, vec![target.mask().unwrap()], "{fade:?}: the mask is selected");
            assert_eq!(Fade::from_key(fade.key()), Some(fade));
        }
    }

    /// A wide stroke fades whole: MX lets the stroke onto the mask too and CS6 shifts the mask by
    /// half of it, cutting the far sides off.
    #[test]
    fn the_mask_covers_the_stroke() {
        let (mut d, opts) = doc(Some(Rgba::new(0, 0, 255, 255)), 20);
        let target = d.fade_target().unwrap();
        d.fade_image(target, Fade::Left, &opts);
        let r = mask_of(&d).0.rect.unwrap();
        assert!(r.left <= 50.0 && r.top <= 70.0 && r.right >= 310.0 && r.bottom >= 210.0, "{r:?}");
        assert!(mask_of(&d).0.stroke.is_none());
        // Blue at the far right edge of the stroke, where CS6 shows nothing.
        let p = d.doc.render(0).get(307, 140).unwrap();
        assert!(p.b > 240 && p.r < 20, "{p:?}");
    }

    /// Fading again (with the mask still selected) replaces the mask, as in Fireworks, and one
    /// undo brings each back.
    #[test]
    fn fading_again_replaces_the_mask() {
        let (mut d, opts) = doc(None, 1);
        let target = d.fade_target().unwrap();
        d.fade_image(target, Fade::Left, &opts);
        assert_eq!(d.fade_target(), Some(target));
        d.fade_image(target, Fade::Waves, &opts);
        assert_eq!(mask_of(&d).0.fill.as_ref().unwrap().category, "fc_Waves");
        assert!(matches!(&d.element(target).unwrap().kind,
            ElementKind::Masked { content, .. } if matches!(content[0].kind, ElementKind::Path(_))));
        d.undo();
        assert_eq!(mask_of(&d).0.fill.as_ref().unwrap().category, "fc_Linear");
        d.undo();
        assert!(matches!(d.element(target).unwrap().kind, ElementKind::Path(_)));
    }

    /// Previews never pile up; Cancel leaves the document as it was with no undo step, OK one.
    #[test]
    fn previews_leave_one_step_or_none() {
        for keep in [false, true] {
            let (mut d, opts) = doc(None, 1);
            let target = d.fade_target().unwrap();
            let (before, label) = (d.doc.render(0), d.history.next_undo().map(str::to_owned));
            d.begin_live_edit("Fade Image");
            for f in Fade::ALL {
                d.preview_fade(target, Some(f), &opts);
            }
            d.preview_fade(target, None, &opts);
            assert!(d.doc.render(0) == before, "Preview off shows the object as it was");
            d.preview_fade(target, Some(Fade::Top), &opts);
            if keep {
                d.commit_live_edit();
                assert_eq!(mask_of(&d).0.fill.as_ref().unwrap().gradient.as_ref().unwrap().start, (180.0, 80.0));
                d.undo();
            } else {
                d.cancel_live_edit();
            }
            assert!(d.doc.render(0) == before);
            assert_eq!(d.history.next_undo().map(str::to_owned), label);
        }
    }

    /// Several objects, or none, can't be faded (Fireworks asks to group them first).
    #[test]
    fn one_object_only() {
        let (mut d, opts) = doc(None, 1);
        d.add_shape((0.0, 0.0, 20.0, 20.0), true, &opts);
        d.selection = vec![ElementRef::new(0, 0), ElementRef::new(0, 1)];
        assert_eq!(d.fade_target(), None);
        d.selection.clear();
        assert_eq!(d.fade_target(), None);
    }
}
