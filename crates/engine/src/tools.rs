//! Tools and their options (what the Property inspector edits when a tool is active).

use firecraft_doc::auto_shape::ShapeKind;
use firecraft_raster::blend::BlendMode;
use firecraft_raster::{AntiAliasStyle, Edge, Rgba, WandOptions};

/// The Tools panel, in Fireworks MX's sections.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tool {
    // Select
    #[default]
    Pointer,
    /// Fireworks MX's Select Behind tool (the Pointer's flyout): each click on the same spot
    /// selects the next object down.
    SelectBehind,
    Subselect,
    Scale,
    Skew,
    Distort,
    /// Fireworks CS5's 9-slice Scaling tool (shares the Scale tool's slot).
    NineSlice,
    Crop,
    // Bitmap
    Marquee,
    OvalMarquee,
    Lasso,
    /// Fireworks MX's Polygon Lasso (the Lasso's flyout): clicks add corners.
    PolygonLasso,
    /// FireCraft's Selection Brush (the Lasso's flyout): painting adds to the pixel selection, with
    /// Alt it takes away.
    SelectionBrush,
    MagicWand,
    Brush,
    Pencil,
    Eraser,
    Blur,
    RubberStamp,
    ContentBrush,
    Eyedropper,
    PaintBucket,
    /// Fireworks MX's Gradient tool (the Paint Bucket's flyout).
    Gradient,
    /// FireCraft's Content-Aware Fill (the Paint Bucket's flyout): replaces an area with what
    /// continues its surroundings.
    ContentFill,
    // Vector
    Line,
    Pen,
    Rectangle,
    Ellipse,
    /// One of Fireworks CS's Auto Shapes (the Rectangle's flyout).
    Shape(ShapeKind),
    Text,
    Freeform,
    Knife,
    // Web
    Hotspot,
    Slice,
    // View
    Hand,
    Zoom,
}

impl Tool {
    /// Name shown in the Property inspector.
    pub fn label(self) -> &'static str {
        match self {
            Tool::Pointer => "Pointer tool",
            Tool::SelectBehind => "Select Behind tool",
            Tool::Subselect => "Subselection tool",
            Tool::Scale => "Scale tool",
            Tool::Skew => "Skew tool",
            Tool::Distort => "Distort tool",
            Tool::NineSlice => "9-slice Scaling tool",
            Tool::Crop => "Crop tool",
            Tool::Marquee => "Marquee tool",
            Tool::OvalMarquee => "Oval Marquee tool",
            Tool::Lasso => "Lasso tool",
            Tool::PolygonLasso => "Polygon Lasso tool",
            Tool::SelectionBrush => "Selection Brush tool",
            Tool::MagicWand => "Magic Wand tool",
            Tool::Brush => "Brush tool",
            Tool::Pencil => "Pencil tool",
            Tool::Eraser => "Eraser tool",
            Tool::Blur => "Blur tool",
            Tool::RubberStamp => "Rubber Stamp tool",
            Tool::ContentBrush => "Content-Aware Brush tool",
            Tool::Eyedropper => "Eyedropper tool",
            Tool::PaintBucket => "Paint Bucket tool",
            Tool::Gradient => "Gradient tool",
            Tool::ContentFill => "Content-Aware Fill tool",
            Tool::Line => "Line tool",
            Tool::Pen => "Pen tool",
            Tool::Rectangle => "Rectangle tool",
            Tool::Ellipse => "Ellipse tool",
            Tool::Shape(k) => match k {
                ShapeKind::BeveledRectangle => "Beveled Rectangle tool",
                ShapeKind::ChamferRectangle => "Chamfer Rectangle tool",
                ShapeKind::LShape => "L-Shape tool",
                ShapeKind::SmartPolygon => "Smart Polygon tool",
                ShapeKind::Spiral => "Spiral tool",
                ShapeKind::ArrowLine => "Arrow Line tool",
                ShapeKind::ConnectorLine => "Connector Line tool",
                ShapeKind::Doughnut => "Doughnut tool",
                ShapeKind::Pie => "Pie tool",
                ShapeKind::Arrow => "Arrow tool",
                ShapeKind::MeasureTool => "Measure Tool",
                ShapeKind::RoundedRectangle => "Rounded Rectangle tool",
                ShapeKind::Star => "Star tool",
            },
            Tool::Text => "Text tool",
            Tool::Freeform => "Freeform tool",
            Tool::Knife => "Knife tool",
            Tool::Hotspot => "Rectangle Hotspot tool",
            Tool::Slice => "Slice tool",
            Tool::Hand => "Hand tool",
            Tool::Zoom => "Zoom tool",
        }
    }

    /// Single-key shortcut (Fireworks MX defaults).
    pub fn shortcut(self) -> Option<char> {
        Some(match self {
            Tool::Pointer | Tool::SelectBehind => 'V',
            Tool::Subselect => 'A',
            Tool::Scale | Tool::Skew | Tool::Distort | Tool::NineSlice => 'Q',
            Tool::Crop => 'C',
            Tool::Marquee | Tool::OvalMarquee => 'M',
            Tool::Lasso | Tool::PolygonLasso | Tool::SelectionBrush => 'L',
            Tool::MagicWand => 'W',
            Tool::Brush => 'B',
            Tool::Pencil => 'Y',
            Tool::Eraser => 'E',
            Tool::Blur => 'R',
            Tool::RubberStamp | Tool::ContentBrush => 'S',
            Tool::Eyedropper => 'I',
            Tool::PaintBucket | Tool::Gradient | Tool::ContentFill => 'G',
            Tool::Line => 'N',
            Tool::Pen => 'P',
            Tool::Rectangle | Tool::Ellipse | Tool::Shape(_) => 'U',
            Tool::Text => 'T',
            Tool::Freeform => 'O',
            Tool::Knife => 'K',
            Tool::Hotspot => 'J',
            Tool::Slice => 'K',
            Tool::Hand => 'H',
            Tool::Zoom => 'Z',
        })
    }

    /// Implemented in this build (others are visible but inactive).
    pub fn implemented(self) -> bool {
        matches!(
            self,
            Tool::Pointer
                | Tool::SelectBehind
                | Tool::Subselect
                | Tool::Pen
                | Tool::Text
                | Tool::Brush
                | Tool::Pencil
                | Tool::Eraser
                | Tool::RubberStamp
                | Tool::ContentBrush
                | Tool::PaintBucket
                | Tool::Gradient
                | Tool::ContentFill
                | Tool::Scale
                | Tool::Crop
                | Tool::Skew
                | Tool::Distort
                | Tool::NineSlice
                | Tool::Marquee
                | Tool::OvalMarquee
                | Tool::Lasso
                | Tool::PolygonLasso
                | Tool::SelectionBrush
                | Tool::MagicWand
                | Tool::Line
                | Tool::Rectangle
                | Tool::Ellipse
                | Tool::Shape(_)
                | Tool::Hand
                | Tool::Zoom
                | Tool::Eyedropper
        )
    }
}

/// The bitmap painting tools' settings (Property inspector).
#[derive(Clone, Debug, PartialEq)]
pub struct PaintOptions {
    /// Brush, Pencil, Rubber Stamp, Paint Bucket: percent.
    pub opacity: u8,
    pub blend: BlendMode,
    /// Only change pixels that already have some opacity, keeping that opacity.
    pub preserve_transparency: bool,
    pub pencil_anti_alias: bool,
    /// Pencil pressed on a pixel of the stroke colour draws in the fill colour.
    pub pencil_auto_erase: bool,
    pub eraser_size: u32,
    pub eraser_round: bool,
    /// Softness of the Eraser's edge, percent.
    pub eraser_edge: u8,
    /// Percent.
    pub eraser_opacity: u8,
    /// Rubber Stamp: its tip's size and the softness of its edge (percent).
    pub stamp_size: u32,
    pub stamp_edge: u8,
    /// Source Aligned: the source goes along with the pointer from stroke to stroke, instead of
    /// starting again from where it was picked.
    pub stamp_aligned: bool,
    /// Use Entire Document: copy from all visible objects, not just the bitmap painted on.
    pub stamp_entire_document: bool,
    pub bucket_tolerance: u8,
    pub bucket_edge: Edge,
    /// Paint Bucket fills the whole pixel selection instead of the similar pixels in it.
    pub bucket_fill_selection: bool,
    /// Content-Aware Fill (it shares the Paint Bucket's tolerance and edge): fill the whole pixel
    /// selection instead of the similar pixels in it.
    pub aware_fill_selection: bool,
    /// Pixels replaced around the similar ones too, for their soft edge.
    pub aware_expand: u32,
    /// Use Entire Document: copy from all visible objects, not just the bitmap filled.
    pub aware_entire_document: bool,
    /// Even out slight steps in color where copied parts meet.
    pub aware_match_colors: bool,
    /// Content-Aware Brush: transparent pixels brushed over are filled too.
    pub aware_fill_transparent: bool,
    /// Content-Aware Brush: the whole area is filled again at once when the brush rests or the
    /// button goes up. Without it what the drag showed stays.
    pub aware_refine: bool,
    /// Content-Aware Brush: its tip's size and the softness of its edge (percent).
    pub aware_size: u32,
    pub aware_edge: u8,
}

impl Default for PaintOptions {
    fn default() -> Self {
        Self {
            opacity: 100,
            blend: BlendMode::Normal,
            preserve_transparency: false,
            pencil_anti_alias: false,
            pencil_auto_erase: false,
            // Fireworks MX's defaults (its preferences file; the Edge is stored in tenths).
            eraser_size: 13,
            eraser_round: true,
            eraser_edge: 2,
            eraser_opacity: 100,
            stamp_size: 16,
            stamp_edge: 50,
            stamp_aligned: true,
            stamp_entire_document: false,
            bucket_tolerance: 32,
            bucket_edge: Edge::AntiAlias,
            bucket_fill_selection: false,
            aware_fill_selection: true,
            aware_expand: 2,
            aware_entire_document: false,
            aware_match_colors: true,
            aware_fill_transparent: true,
            aware_refine: true,
            aware_size: 30,
            aware_edge: 10,
        }
    }
}

/// How Shift and Alt shape a Marquee drag's box (`DocState::marquee_drag_box`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MarqueeShape {
    /// Shift: a square (or circle).
    pub square: bool,
    /// Alt: around where the drag started.
    pub center: bool,
}

/// The Marquee tools' Style (Property inspector), measured in Fireworks MX and CS6 (2026-11-26).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MarqueeStyle {
    /// The box spans the drag.
    #[default]
    Normal,
    /// Width to height as `ToolOptions::marquee_ratio`.
    FixedRatio,
    /// Always `ToolOptions::marquee_size`, its top-left corner under the pointer.
    FixedSize,
}

impl MarqueeStyle {
    pub const ALL: [Self; 3] = [Self::Normal, Self::FixedRatio, Self::FixedSize];

    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::FixedRatio => "Fixed Ratio",
            Self::FixedSize => "Fixed Size",
        }
    }

    /// Fireworks MX's `MarqueeToolMode` number.
    pub fn code(self) -> u8 {
        self as u8
    }

    pub fn from_code(c: u8) -> Option<Self> {
        Self::ALL.get(usize::from(c)).copied()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolOptions {
    pub tolerance: u8,
    pub wand_edge: Edge,
    pub aa_style: AntiAliasStyle,
    /// The Magic Wand's Close gaps: openings up to this many pixels wide count as closed.
    pub wand_gaps: u32,
    /// The Magic Wand looks at the picture as it's seen, not at one bitmap.
    pub wand_entire_document: bool,
    /// Live marquee (Fireworks CS3 and later): changing the Magic Wand's Tolerance or Edge redoes
    /// the selection it just made.
    pub wand_live: bool,
    pub marquee_edge: Edge,
    /// The Marquee and Oval Marquee's Style and its two numbers (Fireworks MX's
    /// `MarqueeToolMode`, `MarqueeToolModeRatioX/Y`, `MarqueeToolModeWidthX/Y`).
    pub marquee_style: MarqueeStyle,
    pub marquee_ratio: (u32, u32),
    pub marquee_size: (u32, u32),
    /// Live marquee for the Marquee and Oval Marquee: changing the Edge redoes the selection
    /// the tool just made.
    pub marquee_live: bool,
    /// The Lasso and Polygon Lasso's Edge (Fireworks MX's `LassoToolAntiAliased` and
    /// `LassoToolFeatherAmount`; Anti-alias by default, as the Marquee and Magic Wand, where
    /// Fireworks MX starts with Hard) and Live marquee (Fireworks CS6's `LassoToolLiveRedo`).
    pub lasso_edge: Edge,
    pub lasso_live: bool,
    /// The Selection Brush's tip: its size and the softness of its edge (percent).
    pub selection_brush_size: u32,
    /// Round, or square (the Eraser's shapes).
    pub selection_brush_round: bool,
    pub selection_brush_edge: u8,
    /// Modify > Convert Path to Marquee's Edge (Fireworks CS6's `ConvertMarqueeMode` and
    /// `ConvertMarqueeAmount`; Anti-alias by default).
    pub path_marquee_edge: Edge,
    /// Select > Expand Marquee, Contract Marquee, Border Marquee, and Smooth Marquee: the last
    /// amounts, pixels.
    pub expand_by: u32,
    pub contract_by: u32,
    pub border_by: u32,
    pub smooth_by: u32,
    /// Select > Convert Marquee to Path's fit (FireCraft's options; its dialog).
    pub trace: firecraft_raster::trace::TraceOptions,
    /// Commands > Creative > Fade Image's last choice.
    pub fade: crate::Fade,
    /// Stroke colour (`None` = no stroke), as the Tools panel's colour boxes.
    pub stroke: Option<Rgba>,
    pub fill: Option<Rgba>,
    pub stroke_size: u32,
    /// Rectangle tool: corner roundness, 0..=1 (Property inspector "Rectangle roundness", %).
    pub roundness: f64,
    /// Stroke preset for new strokes (index into `firecraft_doc::brush_presets`) and its edge
    /// softness (percent).
    pub stroke_preset: usize,
    pub stroke_softness: u8,
    /// A brush edited in the Edit Stroke dialog (its `BPLv`), used for new strokes instead of
    /// the preset until a stroke category is chosen again.
    pub stroke_brush: Option<firecraft_fwpng::Node>,
    /// The texture new strokes get (Fireworks: "Grain"; set by the UI from its texture list).
    pub stroke_texture: Option<firecraft_doc::Texture>,
    /// The texture new fills get (at 0%, as Fireworks keeps one on every fill).
    pub fill_texture: Option<firecraft_doc::Texture>,
    /// New strokes' placement (0 inside, 1 centred, 2 outside).
    pub stroke_placement: u8,
    /// New fills' texture amount (tenths of a percent) and Transparent option.
    pub fill_texture_amount: u16,
    pub fill_texture_transparent: bool,
    /// New text's formatting (its colour comes from the fill colour, as in Fireworks).
    pub text_style: firecraft_doc::TextRun,
    /// New text's anti-alias mode and auto-kerning.
    pub text_anti_alias: u8,
    pub text_auto_kern: bool,
    /// The fill category new objects get (`fc_Solid`, `fc_Linear`, ...).
    pub fill_category: String,
    /// New objects' gradient, when the category is one (its handles are set per object).
    pub fill_gradient: Option<firecraft_raster::gradient::Gradient>,
    /// The pattern new objects get when `fill_category` is Pattern.
    pub fill_pattern: Option<firecraft_raster::pattern::PatternFill>,
    /// Web Dither's Transparent option for new objects.
    pub fill_dither_transparent: bool,
    pub fill_anti_alias: bool,
    /// New objects' feathered edge, pixels (0: none).
    pub fill_feather: u16,
    /// The Gradient tool's own fill: its category and gradient (its last-used one).
    pub gradient_category: String,
    pub gradient_tool: firecraft_raster::gradient::Gradient,
    pub paint: PaintOptions,
}

impl ToolOptions {
    /// A new stroke with the tool settings, in `color`.
    pub fn new_stroke(&self, color: Rgba) -> firecraft_doc::Stroke {
        let mut s = firecraft_doc::Stroke::from_preset(color, self.stroke_preset, self.stroke_size as f64);
        s.softness = self.stroke_softness.min(100);
        if let Some(b) = &self.stroke_brush {
            s.category = b.str_of("CAT").unwrap_or_default().to_owned();
            s.name = b.str_of("INM").unwrap_or_default().to_owned();
            s.anti_alias = b.bool_of("BIA").unwrap_or(s.anti_alias);
            s.brush = Some(b.clone());
        }
        s.texture = self.stroke_texture.clone();
        s.placement = self.stroke_placement;
        s
    }
}

impl Default for ToolOptions {
    fn default() -> Self {
        Self {
            tolerance: 32,
            wand_edge: Edge::AntiAlias,
            aa_style: AntiAliasStyle::Smooth,
            wand_gaps: 0,
            wand_entire_document: false,
            wand_live: true,
            marquee_edge: Edge::AntiAlias,
            // Fireworks MX's and CS6's preferences both start with 1:2 and 64 x 64.
            marquee_style: MarqueeStyle::Normal,
            marquee_ratio: (1, 2),
            marquee_size: (64, 64),
            marquee_live: true,
            lasso_edge: Edge::AntiAlias,
            lasso_live: true,
            selection_brush_size: 30,
            selection_brush_round: true,
            // Just enough to be anti-aliased (0 is hard), as the Eraser's.
            selection_brush_edge: 2,
            expand_by: 10,
            contract_by: 10,
            border_by: 10,
            smooth_by: 10,
            path_marquee_edge: Edge::AntiAlias,
            trace: firecraft_raster::trace::TraceOptions::default(),
            fade: crate::Fade::default(),
            stroke: Some(Rgba::BLACK),
            fill: Some(Rgba::new(0x99, 0x99, 0x99, 255)),
            stroke_size: 1,
            roundness: 0.0,
            stroke_preset: firecraft_doc::brush_presets::default_index(),
            stroke_softness: 0,
            stroke_brush: None,
            stroke_texture: None,
            fill_texture: None,
            stroke_placement: 1,
            text_style: crate::text::default_style(),
            text_anti_alias: 0,
            text_auto_kern: true,
            fill_texture_amount: 0,
            fill_texture_transparent: false,
            fill_category: "fc_Solid".into(),
            fill_gradient: None,
            fill_pattern: None,
            fill_dither_transparent: false,
            fill_anti_alias: true,
            fill_feather: 0,
            gradient_category: "fc_Linear".into(),
            gradient_tool: crate::fills::new_gradient(
                firecraft_raster::gradient::GradientKind::Linear,
                vec![(0.0, Rgba::BLACK), (1.0, Rgba::WHITE)],
                crate::fills::opaque_ramp(),
                (0.0, 0.0, 1.0, 1.0),
            ),
            paint: PaintOptions::default(),
        }
    }
}

impl ToolOptions {
    pub fn wand(&self) -> WandOptions {
        WandOptions {
            tolerance: self.tolerance,
            edge: self.wand_edge,
            aa_style: self.aa_style,
            close_gaps: self.wand_gaps,
            contiguous: true,
        }
    }
}
