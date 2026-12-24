//! Live Effects (Fireworks MX "Effects" list on an object), applied in list order to the
//! object's own pixels before its opacity and blend mode.
//!
//! Effects are identified in files by `EffectMoaID` and carry string parameters; [`Effect::parse`]
//! maps the ones FireCraft renders. Formulas are first implementations checked against Fireworks'
//! own renders with `parity_report`; exactness work per effect is tracked in
//! docs/behavior/effects.md. The bundled plug-ins (Eye Candy 4000 LE, Splat LE) have built-in
//! versions in `plugins`.

// Pixel and geometry math: indices come from image sizes and loop bounds, which
// clippy::indexing_slicing can't see, so it would flag nearly every line.
#![allow(clippy::indexing_slicing)]

use std::collections::HashMap;

use crate::blend::BlendMode;
use crate::image::{Rgba, RgbaImage};

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    HueSaturation {
        hue: f32,
        saturation: f32,
        lightness: f32,
        colorize: bool,
    },
    BrightnessContrast {
        brightness: f32,
        contrast: f32,
    },
    /// Input low/high, output low/high, gamma per channel: [rgb, r, g, b].
    Levels {
        channels: [[f32; 5]; 4],
    },
    /// Auto Levels: Levels from the object's own histogram (see [`crate::filters::auto_levels`]).
    AutoLevels,
    Invert,
    ConvertToAlpha,
    /// Blur (strength 3) and Blur More (7), a 3x3 filter.
    SimpleBlur {
        strength: i32,
    },
    /// Sharpen and Sharpen More, a 3x3 filter (`sharpen_amount`; Live Effects store none: 1).
    Sharpen {
        strength: i32,
    },
    FindEdges,
    UnsharpMask {
        radius: f32,
        amount: f32,
        threshold: i32,
    },
    /// FireCraft's Adjust Color > Grayscale: each pixel's perceived lightness, from its
    /// luminance (see [`perceptual_gray`]). Stored as Hue/Saturation at saturation −100 with a
    /// `firecraft_effect` marker, so Fireworks MX shows its own desaturation instead.
    Grayscale,
    ColorFill {
        color: Rgba,
        opacity: f32,
        mode: BlendMode,
    },
    GaussianBlur {
        radius: f32,
    },
    MotionBlur {
        distance: f32,
        angle: f32,
    },
    RadialBlur {
        amount: f32,
    },
    /// Drop shadow (`inner` = Inner Shadow).
    Shadow {
        color: Rgba,
        distance: f32,
        angle: f32,
        softness: f32,
        inner: bool,
        knock_out: bool,
    },
    /// Glow (outside) or Inner Glow.
    Glow {
        color: Rgba,
        width: f32,
        opacity: f32,
        softness: f32,
        offset: f32,
        /// `EdgeThreshold`: the alphas that count as the object (see [`GlowShape::is_object`]).
        /// Fireworks stores 1 (every visible pixel) with a Glow; Inner Glow has none.
        threshold: f32,
        inner: bool,
    },
    /// Curves: control points per channel ([rgb, r, g, b]), each (input, output) 0..255.
    Curves {
        channels: [Vec<(f32, f32)>; 4],
    },
    /// Inner/Outer Bevel, Raised/Inset Emboss.
    Bevel(crate::bevel::Bevel),
    /// The bundled plug-ins (the LE demo editions of Eye Candy 4000 and Splat), built in.
    BevelBoss(crate::plugins::BevelBoss),
    MotionTrail(crate::plugins::MotionTrail),
    Edges(crate::plugins::Edges),
    Marble(crate::plugins::Marble),
    /// Fireworks CS's layer-style effects ("PS Live Effects").
    PsLive(crate::psfx::PsLive),
}

const HUE_SAT: &str = "{3439b08d-1922-11d3-9bde00e02910d580}";
/// The parameter naming a FireCraft effect stored as a Fireworks one (Fireworks ignores it).
pub const FIRECRAFT_EFFECT: &str = "firecraft_effect";
const BRIGHT_CONTRAST: &str = "{3439b08c-1921-11d3-9bde00e02910d580}";
const CURVES: &str = "{3439b08e-1923-11d3-9bde00e02910d580}";
const LEVELS: &str = "{d04ef8c2-71b5-11d1-8c8200a024cdc039}";
const AUTO_LEVELS: &str = "{d04ef8c1-71b4-11d1-8c8200a024cdc039}";
const INVERT: &str = "{d2541291-70d6-11d1-8c8000a024cdc039}";
const BLUR: &str = "{f1cfce41-718e-11d1-8c8200a024cdc039}";
const BLUR_MORE: &str = "{f1cfce42-718e-11d1-8c8200a024cdc039}";
const SIMPLE_BLUR: &str = "{a2dea491-fd45-11d0-8be900a024cdc039}";
const SHARPEN: &str = "{c20952b1-fc76-11d0-8be700a024cdc039}";
const SHARPEN_MORE: &str = "{1f2f2591-9db7-11d1-8cad00a024cdc039}";
const UNSHARP_MASK: &str = "{f1cfce44-718e-11d1-8c8200a024cdc039}";
const FIND_EDGES: &str = "{fc7093f1-f95c-11d0-8be200a024cdc039}";
const GAUSSIAN: &str = "{d04ef8c0-71b3-11d1-8c8200a024cdc039}";
const MOTION_BLUR: &str = "{538016b6-ffd6-418f-a10c590e6ee841ae}";
const RADIAL_BLUR: &str = "{d1c33142-2ad8-4215-a39fc5d934c8fc0c}";
pub const COLOR_FILL: &str = "{dd54adc0-a279-11d3-b92a000502f3fdbe}";
/// Color Fill's `Blendmode` for Erase as Fireworks MX draws it, in memory (files have Erase's number
/// alone). Fireworks CS6 changed Erase in Color Fill only; as an object's blend mode both draw it alike.
pub const ERASE_CLASSIC: &str = "25c";
const DROP_SHADOW: &str = "{a7944db8-6ce2-11d1-8c76000502701850}";
const BEVEL_GLOW: &str = "{7fe61102-6ce2-11d1-8c76000502701850}";
const INNER_GLOW: &str = "{2ba87123-8220-11d3-baad0000861f4d01}";
const INNER_SHADOW: &str = "{5600f702-774c-11d3-baad0000861f4d01}";

impl Effect {
    /// The effect as it would look on an object drawn `factor` times larger: its pixel sizes grown
    /// to match. `None` for effects that can't be resized this way.
    pub fn scaled(&self, factor: f32) -> Option<Effect> {
        if self.is_scale_free() {
            return Some(self.clone());
        }
        let mut e = self.clone();
        match &mut e {
            Effect::GaussianBlur { radius } => *radius *= factor,
            Effect::MotionBlur { distance, .. } => *distance *= factor,
            Effect::Shadow {
                distance, softness, ..
            } => {
                *distance *= factor;
                *softness *= factor;
            }
            Effect::Glow {
                width,
                softness,
                offset,
                ..
            } => {
                *width *= factor;
                *softness *= factor;
                *offset *= factor;
            }
            Effect::Bevel(b) => {
                b.width *= factor;
                b.softness *= factor;
            }
            _ => return None,
        }
        Some(e)
    }

    /// Whether the effect works on each pixel by itself, so it looks the same at any drawing
    /// scale (colour adjustments), unlike blurs, shadows, glows and bevels, sized in pixels.
    pub fn is_scale_free(&self) -> bool {
        matches!(
            self,
            Effect::HueSaturation { .. }
                | Effect::BrightnessContrast { .. }
                | Effect::Levels { .. }
                | Effect::Curves { .. }
                | Effect::AutoLevels
                | Effect::Invert
                | Effect::ConvertToAlpha
                | Effect::Grayscale
                | Effect::ColorFill { .. }
        )
    }

    /// From an effect's parameters (`EffectMoaID` plus the other keys), if FireCraft renders it.
    /// `vectors` holds vector-valued parameters (Curves points) as lists of (x, y).
    pub fn parse(p: &HashMap<String, String>, vectors: &HashMap<String, Vec<(f32, f32)>>) -> Option<Effect> {
        let num = |k: &str, d: f32| {
            p.get(k)
                .and_then(|v| v.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(d)
        };
        let color = |k: &str, d: Rgba| p.get(k).and_then(|v| Rgba::from_hex(v)).unwrap_or(d);
        let truthy = |k: &str| p.get(k).is_some_and(|v| v == "true" || v == "1");
        let name = p.get("name").map(String::as_str).unwrap_or("");
        let id = p.get("EffectMoaID").map(String::as_str).unwrap_or("");
        // FireCraft's own effects, stored as a Fireworks effect Fireworks MX renders instead:
        // only while the record is still exactly what FireCraft wrote. Fireworks MX keeps the
        // marker when the effect is edited there, but renames it "Hue/Saturation..." and stores
        // the new values (minions_banana2_gray.png: saturation -60), and then it's that effect.
        let is = |k: &str, v: &str| p.get(k).map(String::as_str) == Some(v);
        let untouched = name == "Grayscale"
            && num("saturation_amount", 0.0) == -100.0
            && num("hue_amount", 0.0) == 0.0
            && num("lightness_amount", 0.0) == 0.0
            && !truthy("hls_colorize");
        if is(FIRECRAFT_EFFECT, "grayscale") && untouched && id == HUE_SAT {
            return Some(Effect::Grayscale);
        }
        Some(match id {
            HUE_SAT => Effect::HueSaturation {
                hue: num("hue_amount", 0.0),
                saturation: num("saturation_amount", 0.0),
                lightness: num("lightness_amount", 0.0),
                colorize: truthy("hls_colorize"),
            },
            BRIGHT_CONTRAST => Effect::BrightnessContrast {
                brightness: num("brightness_amount", 0.0),
                contrast: num("contrast_amount", 0.0),
            },
            AUTO_LEVELS => Effect::AutoLevels,
            INVERT => Effect::Invert,
            BLUR => Effect::SimpleBlur { strength: 3 },
            BLUR_MORE => Effect::SimpleBlur { strength: 7 },
            SIMPLE_BLUR => Effect::SimpleBlur {
                strength: num("simple_blur_amount", 1.0) as i32,
            },
            // Live Effects store no `sharpen_amount`: both draw with strength 1 (measured).
            SHARPEN | SHARPEN_MORE => Effect::Sharpen {
                strength: num("sharpen_amount", 1.0) as i32,
            },
            FIND_EDGES => Effect::FindEdges,
            UNSHARP_MASK => Effect::UnsharpMask {
                radius: num("unsharp_mask_radius", 4.1),
                amount: num("unsharp_mask_amount", 50.0),
                threshold: num("unsharp_mask_threshold", 0.0) as i32,
            },
            LEVELS => {
                let ch = |c: &str| {
                    [
                        num(&format!("source_low_{c}"), 0.0),
                        num(&format!("source_high_{c}"), 255.0),
                        num(&format!("dest_low_{c}"), 0.0),
                        num(&format!("dest_high_{c}"), 255.0),
                        num(&format!("gamma_{c}"), 1.0),
                    ]
                };
                Effect::Levels {
                    channels: [ch("rgb"), ch("red"), ch("green"), ch("blue")],
                }
            }
            CURVES => {
                let pts = |k: &str| vectors.get(k).cloned().unwrap_or_default();
                Effect::Curves {
                    channels: [
                        pts("rgb_points"),
                        pts("red_points"),
                        pts("green_points"),
                        pts("blue_points"),
                    ],
                }
            }
            // Radius in pixels (measured: radius 100 spreads a square ~100 px each way).
            GAUSSIAN => Effect::GaussianBlur {
                radius: num("gaussian_blur_radius", 1.0),
            },
            MOTION_BLUR => Effect::MotionBlur {
                distance: num("motion_blur_distance", 10.0),
                angle: num("motion_blur_angle", 0.0),
            },
            RADIAL_BLUR => Effect::RadialBlur {
                amount: num("radial_blur_amount", 5.0),
            },
            COLOR_FILL => Effect::ColorFill {
                color: color("Color", Rgba::BLACK),
                opacity: num("Opacity", 100.0) / 100.0,
                mode: match p.get("Blendmode").and_then(|v| BlendMode::from_key(v)).unwrap_or_default() {
                    // Fireworks MX's Erase is its Normal, at every opacity.
                    BlendMode::Erase if p.get("Blendmode").is_some_and(|v| v.trim() == ERASE_CLASSIC) => BlendMode::Normal,
                    // Fireworks CS6 fills with these as Normal (measured 2026-12-24).
                    BlendMode::LinearDodge
                    | BlendMode::VividLight
                    | BlendMode::LinearLight
                    | BlendMode::PinLight
                    | BlendMode::HardMix => BlendMode::Normal,
                    m => m,
                },
            },
            DROP_SHADOW => Effect::Shadow {
                color: color("ShadowColor", Rgba::new(0, 0, 0, 165)),
                distance: num("ShadowDistance", 7.0),
                angle: num("ShadowAngle", 315.0),
                softness: num("ShadowBlur", 4.0),
                // `ShadowType` 1 is Knock Out (measured in Fireworks MX, knockout_doc: the shadow
                // alone, the object cut out); Inner Shadow is an effect of its own.
                inner: false,
                knock_out: num("ShadowType", 0.0) == 1.0,
            },
            // Measured: the glow's width is GlowWidth (0 with no softness = under the object only), colour OuterBevelColor,
            // softness MaskSoftness, gap GlowStartDistance, opacity BevelContrast.
            BEVEL_GLOW if num("BevelType", 0.0) == 4.0 => Effect::Glow {
                color: color("OuterBevelColor", Rgba::BLACK),
                width: num("GlowWidth", 0.0),
                opacity: num("BevelContrast", 100.0) / 100.0,
                softness: num("MaskSoftness", 0.0),
                offset: num("GlowStartDistance", 0.0),
                threshold: num("EdgeThreshold", 1.0),
                inner: false,
            },
            BEVEL_GLOW => Effect::Bevel(crate::bevel::Bevel::parse(p)?),
            crate::plugins::BEVEL_BOSS => {
                Effect::BevelBoss(crate::plugins::BevelBoss::parse(&crate::plugins::Params(p)))
            }
            crate::plugins::MOTION_TRAIL => {
                Effect::MotionTrail(crate::plugins::MotionTrail::parse(&crate::plugins::Params(p)))
            }
            crate::plugins::EDGES => Effect::Edges(crate::plugins::Edges::parse(&crate::plugins::Params(p))),
            crate::plugins::MARBLE => {
                Effect::Marble(crate::plugins::Marble::parse(&crate::plugins::Params(p)))
            }
            crate::psfx::MOA => Effect::PsLive(crate::psfx::PsLive::parse(p)),
            INNER_SHADOW => Effect::Shadow {
                color: color("ShadowColor", Rgba::new(0, 0, 0, 165)),
                distance: num("ShadowDistance", 7.0),
                angle: num("ShadowAngle", 315.0),
                softness: num("ShadowBlur", 4.0),
                inner: true,
                // Knock Out: the inner shadow alone, the object's own colours gone.
                knock_out: num("ShadowType", 0.0) == 1.0,
            },
            INNER_GLOW => Effect::Glow {
                color: color("OuterBevelColor", Rgba::BLACK),
                width: num("GlowWidth", 4.0),
                opacity: num("BevelContrast", 100.0) / 100.0,
                softness: num("MaskSoftness", 0.0),
                offset: num("GlowStartDistance", 0.0),
                threshold: 1.0,
                inner: true,
            },
            _ if name == "Invert" || id == "{3439b08f-1924-11d3-9bde00e02910d580}" => Effect::Invert,
            _ if name.starts_with("Convert to Alpha") => Effect::ConvertToAlpha,
            _ => return None,
        })
    }

    /// Apply to `img` (the object's pixels; effects may draw outside the object, so callers pass
    /// a buffer with room around it).
    /// Apply the effect, bit-exact Fireworks MX.
    pub fn apply(&self, img: &mut RgbaImage) {
        self.apply_with(img, crate::ColorMath::Classic);
    }

    /// Apply the effect with a choice of colour-math precision.
    pub fn apply_with(&self, img: &mut RgbaImage, math: crate::ColorMath) {
        let region = crate::filters::alpha_bounds(img).unwrap_or((0, 0, 0, 0));
        self.apply_in(img, math, region);
    }

    /// Apply the effect, `region` being the object's pixel rectangle in `img`: the classic
    /// filters (Blur, Sharpen, Find Edges, Unsharp Mask) work within it and repeat its edges.
    pub fn apply_in(&self, img: &mut RgbaImage, math: crate::ColorMath, region: crate::filters::Region) {
        let (x, y) = (f64::from(region.0), f64::from(region.1));
        let picture = (x, y, x + f64::from(region.2), y + f64::from(region.3));
        self.apply_at(img, math, region, (region.0 as i64, region.1 as i64), self.extent(picture));
    }

    /// [`apply_in`](Self::apply_in) with the object's own image's top-left in `img`, which can
    /// lie outside it when the buffer is cut to the output (plug-ins that anchor patterns to the
    /// object's image, as Splat's Edges does), and a rectangle (x0, y0, x1, y1) of the picture: what a
    /// Glow keeps, which a negative offset makes smaller than the object, or where a Gaussian blur
    /// ends, which is the picture of all the object's effects.
    pub fn apply_at(
        &self,
        img: &mut RgbaImage,
        math: crate::ColorMath,
        region: crate::filters::Region,
        origin: (i64, i64),
        keep: (f64, f64, f64, f64),
    ) {
        match self {
            Effect::HueSaturation {
                hue,
                saturation,
                lightness,
                colorize: false,
            } if math == crate::ColorMath::Precise => {
                for p in img.pixels_mut() {
                    if p.a != 0 {
                        let c = [p.r, p.g, p.b].map(f64::from);
                        let [r, g, b] = crate::colormath::hue_saturation(
                            c,
                            *hue as f64,
                            *saturation as f64,
                            *lightness as f64,
                        )
                        .map(|v| v.round().clamp(0.0, 255.0) as u8);
                        *p = Rgba::new(r, g, b, p.a);
                    }
                }
            }
            Effect::HueSaturation {
                hue,
                saturation,
                lightness,
                colorize: false,
            } => {
                // Bit-exact Fireworks MX (byte-quantized HSL, see fwhsl).
                for p in img.pixels_mut() {
                    if p.a != 0 {
                        let [r, g, b] = crate::fwhsl::hue_saturation(
                            p.r,
                            p.g,
                            p.b,
                            hue.round() as i32,
                            *saturation as f64,
                            *lightness as f64,
                        );
                        *p = Rgba::new(r, g, b, p.a);
                    }
                }
            }
            Effect::HueSaturation {
                hue,
                saturation,
                lightness,
                colorize: true,
            } => map_rgb(img, |c| hue_saturation(c, *hue, *saturation, *lightness, true)),
            Effect::BrightnessContrast { brightness, contrast } => {
                brightness_contrast(img, *brightness, *contrast, math);
            }
            Effect::Levels { channels } => {
                let ch = channels.map(|[il, ih, ol, oh, g]| crate::filters::LevelsChannel {
                    source_low: il as i32,
                    source_high: ih as i32,
                    dest_low: ol as i32,
                    dest_high: oh as i32,
                    gamma: g as f64,
                });
                crate::filters::levels_tables(&ch).apply(img);
            }
            Effect::AutoLevels => {
                let ch = crate::filters::auto_levels(img);
                crate::filters::levels_tables(&ch).apply(img);
            }
            Effect::Curves { channels } => crate::filters::curves_tables(channels).apply(img),
            // Measured: Fireworks MX draws the inverted pixels over the original ones, so a
            // semi-transparent pixel gains alpha (60 becomes 106: 1 - (1 - a)^2), in 8-bit
            // premultiplied colour (bit-exact on 56,320 semi-transparent pixels, stack_probe).
            Effect::Invert => {
                crate::filters::Tables::invert().apply(img);
                for p in img.pixels_mut() {
                    if p.a < 255 && p.a > 0 {
                        *p = invert_over_original(*p, math);
                    }
                }
            }
            Effect::SimpleBlur { strength } => crate::filters::simple_blur(img, region, *strength),
            Effect::Sharpen { strength } => crate::filters::sharpen(img, region, *strength),
            Effect::FindEdges => crate::filters::find_edges(img, region),
            Effect::UnsharpMask {
                radius,
                amount,
                threshold,
            } => crate::filters::unsharp_mask(img, region, *radius, *amount, *threshold),
            Effect::Grayscale => {
                let lin = srgb_to_linear_table();
                map_rgb(img, |v| {
                    let at = |x: f32| lin.get(x as usize).copied().unwrap_or(0.0);
                    let y = perceptual_gray(at(v[0]), at(v[1]), at(v[2]));
                    [y; 3]
                })
            }
            Effect::ConvertToAlpha => {
                for p in img.pixels_mut() {
                    let luma = (p.r as u32 * 109 + p.g as u32 * 366 + p.b as u32 * 37) >> 9;
                    let a = (255 - luma) * p.a as u32 / 255;
                    *p = if a == 0 {
                        Rgba::TRANSPARENT
                    } else {
                        Rgba::new(0, 0, 0, a as u8)
                    };
                }
            }
            Effect::ColorFill { color, opacity, mode } => color_fill(img, *color, *opacity, *mode, math),
            Effect::GaussianBlur { radius } => match gaussian_sigma(*radius) {
                Some(sigma) => gaussian_blur_in(img, keep, sigma),
                // Above 200 Fireworks fills the object's rectangle with its average colour.
                None if *radius > 200.0 => average_colour(img),
                None => {}
            },
            Effect::MotionBlur { distance, angle } => motion_blur(img, *distance, *angle),
            Effect::RadialBlur { amount } => radial_blur(img, *amount),
            Effect::Shadow {
                color,
                distance,
                angle,
                softness,
                inner,
                knock_out,
            } => {
                // Fireworks measures the angle counter-clockwise with y up.
                let (dx, dy) = shadow_offset(*angle, *distance);
                let radius = softness.round().max(0.0) as usize;
                let blurred = tent_plane(&alpha_plane(img), img.width(), img.height(), radius, math);
                let mut soft = shift_plane(&blurred, img.width(), img.height(), dx, dy, 0.0);
                if *inner {
                    soft.iter_mut().for_each(|x| *x = 255.0 - *x);
                }
                if *inner {
                    paint_inside(img, &soft, *color, *knock_out);
                } else {
                    paint_under(img, &soft, *color, *knock_out);
                }
            }
            Effect::Bevel(b) => b.apply_with(img, math),
            Effect::BevelBoss(b) => b.apply(img),
            Effect::MotionTrail(m) => m.apply_with(img, math),
            Effect::Edges(e) => e.apply_at(img, math, origin),
            // Marble anchors at the pixel rectangle Fireworks hands the plug-in (a bitmap's own,
            // otherwise the visible pixels'): exact on bitmaps and rectangles.
            Effect::Marble(m) => m.apply_at(img, (region.0 as i64, region.1 as i64), (region.2, region.3)),
            Effect::PsLive(p) => p.apply(img, math, region),
            Effect::Glow {
                color,
                width,
                opacity,
                softness,
                offset,
                threshold,
                inner,
            } => {
                let glow = GlowShape {
                    width: *width,
                    softness: *softness,
                    offset: *offset,
                    threshold: *threshold,
                };
                let plane = if *inner { glow.inside(img, math) } else { glow.outside(img, math) };
                let c = Rgba { a: 255, ..*color };
                let plane = with_opacity(plane, *opacity, *inner, math);
                if *inner && *offset != 0.0 {
                    paint_over(img, &plane, c);
                } else if *inner {
                    paint_inside(img, &plane, c, false);
                } else {
                    paint_under(img, &plane, c, false);
                    crop_to(img, keep);
                }
            }
        }
    }

    /// The rectangle (x0, y0, x1, y1) the effect's result covers when applied to an object
    /// covering `r`, as Fireworks MX sizes a copy's picture by it (measured 2026-11-28 on 50 x 40
    /// rectangles, docs/behavior/clipboard.md): a drop shadow adds the object moved by its
    /// offset (truncated, as it's drawn) and grown by its softness: 315 degrees, 7, 4 adds 8 on
    /// the right and bottom only; a glow adds offset + width + softness all round (17 for 5 and
    /// 12); an outer bevel its width; a Gaussian blur its reach; inner effects nothing. Others
    /// add their [`reach`](Self::reach) all round (not measured).
    pub fn extent(&self, r: (f64, f64, f64, f64)) -> (f64, f64, f64, f64) {
        let grow = |m: f64| (r.0 - m, r.1 - m, r.2 + m, r.3 + m);
        match self {
            Effect::Shadow { inner: true, .. } | Effect::Glow { inner: true, .. } => r,
            Effect::Shadow {
                distance,
                angle,
                softness,
                ..
            } => {
                let (dx, dy) = shadow_offset(*angle, *distance);
                let (dx, dy) = (dx as f64, dy as f64);
                let s = f64::from(softness.round().max(0.0));
                (
                    r.0.min(r.0 + dx - s),
                    r.1.min(r.1 + dy - s),
                    r.2.max(r.2 + dx + s),
                    r.3.max(r.3 + dy + s),
                )
            }
            // Less than nothing with a negative offset: the object is cut, down to nothing.
            Effect::Glow {
                width,
                softness,
                offset,
                ..
            } => {
                let half = ((r.2 - r.0).min(r.3 - r.1) / 2.0).max(0.0);
                grow(f64::from(offset + width.max(0.0) + softness.max(0.0)).max(-half))
            }
            Effect::Bevel(b) => grow(f64::from(b.reach())),
            _ => grow(f64::from(self.reach().clamp(0.0, 500.0))),
        }
    }

    /// How far a Glow with a negative offset cuts into the object's picture (0 for others).
    pub fn cut(&self) -> f32 {
        match self {
            Effect::Glow { width, softness, offset, inner: false, .. } => (-(offset + width.max(0.0) + softness.max(0.0))).max(0.0),
            _ => 0.0,
        }
    }

    /// Extra room an effect needs around the object, in pixels: its [`reach`](Self::reach)
    /// and 2 px to spare.
    pub fn margin(&self) -> u32 {
        match self {
            // Draws only on the object but looks Width + Margin past the output's edge.
            Effect::Edges(e) => e.lookahead().ceil() as u32,
            // A negative offset still looks as far for the object's edge, to glow or cut there.
            Effect::Glow {
                width,
                softness,
                offset,
                ..
            } => (width.abs().max(2.0) + offset.abs() + softness.abs()).min(500.0).ceil() as u32 + 2,
            _ => self.reach().clamp(0.0, 500.0).ceil() as u32 + 2,
        }
    }

    /// How far the effect draws beyond the object, in pixels (Fireworks' mask caches cover a
    /// glowing mask grown by exactly its width + offset + softness).
    pub fn reach(&self) -> f32 {
        match self {
            // Fireworks' blurred output reaches ceil(2.5 sigma) beyond the object.
            Effect::GaussianBlur { radius } => gaussian_sigma(*radius).map_or(0.0, gaussian_reach),
            Effect::MotionBlur { distance, .. } => *distance,
            Effect::Shadow {
                distance, softness, ..
            } => distance + softness * 2.0,
            Effect::Glow {
                width,
                softness,
                offset,
                ..
            } => (width + offset + softness).max(0.0),
            Effect::Bevel(b) => b.margin(),
            Effect::BevelBoss(b) => b.margin(),
            Effect::MotionTrail(m) => m.margin(),
            Effect::Edges(_) | Effect::Marble(_) => 0.0,
            Effect::PsLive(p) => p.reach(),
            _ => 0.0,
        }
    }
}

/// A drop or inner shadow's offset (x right, y down) for Fireworks' `angle` (degrees,
/// counter-clockwise with y up) and `distance`: truncated, not rounded (FirePixel's
/// measurement), in double precision: Fireworks MX draws a shadow at 30 degrees, distance 10,
/// 4 pixels up (10 sin 30 is 4.999... in doubles; in single precision it's 5).
pub fn shadow_offset(angle: f32, distance: f32) -> (i64, i64) {
    let (a, d) = (f64::from(angle).to_radians(), f64::from(distance));
    ((a.cos() * d).trunc() as i64, (-a.sin() * d).trunc() as i64)
}

/// Euclidean distance from each pixel to the nearest `true` pixel (0 on them). Exact squared
/// distance transform (Felzenszwalb & Huttenlocher), separable, O(pixels).
/// Euclidean distance to the nearest set pixel (for other effect modules).
pub(crate) fn distance_to_pub(set: &[bool], w: u32, h: u32) -> Vec<f32> {
    distance_to(set, w, h)
}

fn distance_to(set: &[bool], w: u32, h: u32) -> Vec<f32> {
    const INF: f32 = 1e20;
    let (w, h) = (w as usize, h as usize);
    let mut d: Vec<f32> = set.iter().map(|&s| if s { 0.0 } else { INF }).collect();
    let mut f = vec![0f32; w.max(h)];
    let mut out = vec![0f32; w.max(h)];
    for x in 0..w {
        for (y, fy) in f[..h].iter_mut().enumerate() {
            *fy = d.get(y * w + x).copied().unwrap_or(INF);
        }
        edt_1d(&f[..h], &mut out[..h]);
        for (y, &o) in out[..h].iter().enumerate() {
            if let Some(v) = d.get_mut(y * w + x) {
                *v = o;
            }
        }
    }
    for y in 0..h {
        f[..w].copy_from_slice(d.get(y * w..y * w + w).unwrap_or(&[]));
        edt_1d(&f[..w], &mut out[..w]);
        if let Some(row) = d.get_mut(y * w..y * w + w) {
            row.copy_from_slice(&out[..w]);
        }
    }
    d.iter().map(|v| v.sqrt()).collect()
}

fn edt_1d(f: &[f32], d: &mut [f32]) {
    let n = f.len();
    if n == 0 {
        return;
    }
    let mut v = vec![0usize; n];
    let mut z = vec![0f32; n + 1];
    let mut k = 0usize;
    z[0] = f32::NEG_INFINITY;
    z[1] = f32::INFINITY;
    for q in 1..n {
        loop {
            let p = v[k];
            let s = ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * q as f32 - 2.0 * p as f32);
            if s <= z[k] && k > 0 {
                k -= 1;
                continue;
            }
            if s <= z[k] {
                // k == 0: replace the only parabola.
                v[0] = q;
                z[1] = f32::INFINITY;
                break;
            }
            k += 1;
            v[k] = q;
            z[k] = s;
            z[k + 1] = f32::INFINITY;
            break;
        }
    }
    k = 0;
    for (q, dq) in d.iter_mut().enumerate().take(n) {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let p = v[k];
        *dq = (q as f32 - p as f32).powi(2) + f[p];
    }
}

/// Fireworks MX's contrast steps: at contrast `c` (0..=99), how much farther from the average a
/// value moves, in percent of its distance (50 doubles the distance, 80 makes it 5 times). Read
/// off a grey ramp in Fireworks MX at every contrast (contrast_probe, `bc_sweep`).
const CONTRAST_STEPS: [u16; 100] = [
    0, 1, 2, 4, 5, 6, 7, 8, 10, 11, 12, 14, 15, 16, 17, 18, 20, 21, 22, 24, // 0..
    25, 27, 28, 30, 32, 34, 36, 38, 40, 42, 44, 46, 48, 50, 53, 56, 59, 62, 65, 68, // 20..
    71, 74, 77, 80, 83, 86, 89, 92, 95, 98, 100, 106, 112, 118, 124, 130, 136, 142, 148, 154, // 40..
    160, 166, 172, 178, 184, 190, 196, 200, 212, 225, 237, 250, 262, 275, 287, 300, 320, 340, 360, 380, // 60..
    400, 430, 470, 490, 500, 550, 600, 650, 680, 700, 730, 750, 780, 800, 840, 870, 900, 940, 960, 980, // 80..
];

/// What contrast scales around: the average lightness (30% red, 60% green, 10% blue) of the
/// object's visible pixels, each counting the same however faint it is. Measured in Fireworks MX
/// (contrast_probe, `bc_pivot`). 0 when nothing is visible.
fn average_lightness(img: &RgbaImage) -> f64 {
    let (sum, n) = img
        .pixels()
        .iter()
        .filter(|p| p.a != 0)
        .fold((0u64, 0u64), |(sum, n), p| {
            (sum + 3 * p.r as u64 + 6 * p.g as u64 + p.b as u64, n + 1)
        });
    if n == 0 { 0.0 } else { sum as f64 / (10 * n) as f64 }
}

/// Brightness/Contrast on the visible pixels (see [`contrast_levels`]).
fn brightness_contrast(img: &mut RgbaImage, brightness: f32, contrast: f32, math: crate::ColorMath) {
    let levels = contrast_levels(brightness, contrast, average_lightness(img), math);
    for p in img.pixels_mut() {
        if p.a != 0 {
            let [r, g, b] = [p.r, p.g, p.b].map(|v| levels.get(v as usize).copied().unwrap_or(v));
            *p = Rgba::new(r, g, b, p.a);
        }
    }
}

/// Brightness/Contrast as Fireworks MX does it: the new value of each channel value. Brightness
/// is added and clamped first. Contrast then moves the value away from `average` (the object's
/// average lightness before the effect, see [`average_lightness`]) by [`CONTRAST_STEPS`], or
/// toward it by `-contrast` percent; 100 makes everything from the average up 255, the rest 0.
/// Classic rounds the average and the move as Fireworks MX does (bit-exact on every contrast
/// and on 54 averages); Precise rounds only the result.
fn contrast_levels(brightness: f32, contrast: f32, average: f64, math: crate::ColorMath) -> [u8; 256] {
    let classic = math == crate::ColorMath::Classic;
    let contrast = contrast.round().clamp(-100.0, 100.0);
    let average = if classic { average.round() } else { average };
    std::array::from_fn(|x| {
        let v = (x as f64 + brightness as f64).clamp(0.0, 255.0);
        if contrast >= 100.0 {
            return if v >= average { 255 } else { 0 };
        }
        let step = if contrast < 0.0 {
            // In this order: Fireworks MX's halves fall where this product's float error puts them.
            (v - average) * 0.01 * contrast as f64
        } else {
            let percent = CONTRAST_STEPS.get(contrast as usize).copied().unwrap_or(0);
            (v - average) * percent as f64 / 100.0
        };
        let step = if classic { step.round() } else { step };
        (v + step).round().clamp(0.0, 255.0) as u8
    })
}

/// The 256 sRGB levels in linear light (IEC 61966-2-1).
fn srgb_to_linear_table() -> [f32; 256] {
    std::array::from_fn(|i| {
        let c = i as f64 / 255.0;
        (if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }) as f32
    })
}

/// The grey (0..255, sRGB) that looks as light as a color given in linear light: its luminance
/// Y = 0.2126 R + 0.7152 G + 0.0722 B (the sRGB / Rec. 709 primaries), encoded back to sRGB.
/// Weighting the gamma-encoded values instead (the usual shortcut, and Fireworks MX's
/// desaturation) makes saturated blues too dark and greens too light.
fn perceptual_gray(r: f32, g: f32, b: f32) -> f32 {
    let y = (0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)).clamp(0.0, 1.0);
    let e = if y <= 0.003_130_8 {
        12.92 * y
    } else {
        1.055 * y.powf(1.0 / 2.4) - 0.055
    };
    (e * 255.0) as f32
}

/// Fireworks MX's Invert on a semi-transparent pixel (`inv` already inverted, alpha a): the
/// inverted pixel drawn over the original one. Alpha A = a + round(a·(255−a)/255); colour
/// o + (i − o)·a/A, the step truncated toward zero. Faint pixels land near the middle (alpha 1
/// gives about 128 whatever the colour). Oracle, bit-exact: SOLAR.png's sun (white at every
/// alpha) and supermarket.png's shading (black at every alpha), crates/io/examples/stack_probe.rs.
/// Precise colour math: the same blend in f64, rounded once.
fn invert_over_original(inv: Rgba, math: crate::ColorMath) -> Rgba {
    if math == crate::ColorMath::Precise {
        let a = inv.a as f64;
        let out_a = a + a * (255.0 - a) / 255.0;
        let ch = |i: u8| {
            let (i, o) = (i as f64, 255.0 - i as f64);
            (o + (i - o) * a / out_a).round().clamp(0.0, 255.0) as u8
        };
        return Rgba::new(ch(inv.r), ch(inv.g), ch(inv.b), out_a.round().min(255.0) as u8);
    }
    let a = inv.a as i32;
    let out_a = a + (a * (255 - a) + 127) / 255;
    let ch = |i: u8| {
        let (i, o) = (i as i32, 255 - i as i32);
        (o + (i - o) * a / out_a).clamp(0, 255) as u8
    };
    Rgba::new(ch(inv.r), ch(inv.g), ch(inv.b), out_a.min(255) as u8)
}

/// Whether Fireworks MX and CS6 draw Color Fill differently with `mode`: with the modes that blend
/// objects differently too, but for Tint, and with Erase (see [`ERASE_CLASSIC`]).
pub fn color_fill_has_two_versions(mode: BlendMode) -> bool {
    mode == BlendMode::Erase || (mode.has_two_versions() && mode.classic() != BlendMode::TintClassic)
}

/// Color Fill: `fill` blended with every pixel at `opacity` (0..=1), the pixels' alpha kept.
fn color_fill(img: &mut RgbaImage, color: Rgba, opacity: f32, mode: BlendMode, math: crate::ColorMath) {
    let op = (opacity.clamp(0.0, 1.0) * 255.0) as u8;
    let w = i64::from(img.width()).max(1);
    for (i, p) in img.pixels_mut().iter_mut().enumerate() {
        if p.a == 0 {
            continue;
        }
        // Dissolve leaves pixels out by chance and fills the others as Normal.
        let at = (i as i64 % w, i as i64 / w);
        if mode == BlendMode::Dissolve && !crate::blend::dissolve_shows(at.0, at.1, 255, op) {
            continue;
        }
        // Measured (fill_probe, every mode at 100% and 50% on alpha 5..255): the fill
        // is composited onto the pixel with the pixel's own alpha, so it shows through
        // unblended where the pixel is faint (W3C compositing), and the pixel keeps
        // its alpha. Invert and Tint instead draw their blended result over the
        // pixel (at 100% alpha doesn't matter).
        if math == crate::ColorMath::Precise {
            *p = color_fill_precise(*p, color, opacity as f64, mode);
            continue;
        }
        // Classic, in bytes: the opacity as a byte (50% is 127), the blend rounded
        // before it is mixed in.
        let c = match mode {
            BlendMode::Invert | BlendMode::Tint | BlendMode::TintClassic => {
                let opaque = Rgba { a: 255, ..*p };
                p.over(mode.composite_with(opaque, color, 255, math), op)
            }
            BlendMode::Erase => erase_fill(*p, color, op),
            _ if op < 255 && opacity_counts_twice(mode) => {
                // The blend at the fill's opacity, let through where the pixel is faint, then
                // drawn at that opacity again.
                let b = mode.composite_with(Rgba { a: 255, ..*p }, color, op, math);
                let a = u32::from(p.a);
                let ch = |f: u8, b: u8| crate::image::div255(u32::from(f) * (255 - a) + u32::from(b) * a) as u8;
                p.over(Rgba::new(ch(color.r, b.r), ch(color.g, b.g), ch(color.b, b.b), color.a), op)
            }
            // Bit-exact for Normal at every opacity, and for every mode at 100%.
            _ => mode.composite_with(*p, color, op, math),
        };
        *p = Rgba { a: p.a, ..c };
    }
}

/// Whether Fireworks CS6's Color Fill counts its opacity twice with `mode`, once in the blend and
/// once in mixing that in: its Hue, Saturation, Color and Luminosity (measured: 50% goes a quarter
/// of the way on an opaque pixel).
fn opacity_counts_twice(mode: BlendMode) -> bool {
    matches!(mode, BlendMode::Hue | BlendMode::Saturation | BlendMode::Color | BlendMode::Luminosity)
}

/// Color Fill with Fireworks CS6's Erase at strength `sa` (measured at 1..=100% on alpha 5..=255):
/// the fill is drawn at `sa²` over the pixel, whose alpha `ba` is erased to `ba * (1 - sa)`, and that
/// result at `sa` over the pixel. An opaque pixel goes `sa³ / (1 - sa + sa²)` of the way (a sixth
/// at 50%), and all of it at 100%. The pixel keeps its alpha.
fn erase_fill_precise(p: Rgba, fill: Rgba, sa: f64) -> Rgba {
    let left = p.a as f64 / 255.0 * (1.0 - sa);
    let share = |s: f64| if s + left > 0.0 { s / (s + left) } else { 0.0 };
    let share = share(sa * sa) * share(sa);
    let ch = |c: u8, f: u8| (f64::from(c) + (f64::from(f) - f64::from(c)) * share).round().clamp(0.0, 255.0) as u8;
    Rgba::new(ch(p.r, fill.r), ch(p.g, fill.g), ch(p.b, fill.b), p.a)
}

/// [`erase_fill_precise`] in bytes, bit-exact with CS6.
fn erase_fill(p: Rgba, fill: Rgba, op: u8) -> Rgba {
    use crate::image::div255;
    let op = div255(u32::from(op) * u32::from(fill.a));
    let (twice, left) = (div255(op * op), div255(u32::from(p.a) * (255 - op)));
    let share = twice * 255 / (twice + left).max(1);
    let ch = |c: u8, f: u8| div255(u32::from(c) * (255 - share) + u32::from(f) * share) as u8;
    p.over(Rgba::new(ch(p.r, fill.r), ch(p.g, fill.g), ch(p.b, fill.b), 255), op as u8)
}

/// Color Fill's compositing (W3C) of `blend`, the fill blended with the pixel's color, at
/// strength `sa`: where the pixel is faint the `fill` itself shows. The pixel keeps its alpha.
fn fill_through(p: Rgba, fill: Rgba, blend: [f64; 3], sa: f64) -> Rgba {
    let ba = p.a as f64 / 255.0;
    let out_a = sa + ba * (1.0 - sa);
    if out_a <= 0.0 {
        return p;
    }
    let ch = |c: u8, f: u8, b: f64| {
        let src = (1.0 - ba) * f as f64 + ba * b;
        ((src * sa + c as f64 * ba * (1.0 - sa)) / out_a).round().clamp(0.0, 255.0) as u8
    };
    Rgba::new(ch(p.r, fill.r, blend[0]), ch(p.g, fill.g, blend[1]), ch(p.b, fill.b, blend[2]), p.a)
}

/// Color Fill on one pixel in Precise colour math: Fireworks MX's model (see the Classic code in
/// `Effect::apply_in`) in f64 with the exact opacity, rounded once. W3C compositing onto the
/// pixel's own alpha: the source is the fill where the pixel is transparent and the blend where
/// it is opaque; Invert and Tint use their blend as the source everywhere.
/// The pixel keeps its alpha.
fn color_fill_precise(p: Rgba, fill: Rgba, opacity: f64, mode: BlendMode) -> Rgba {
    let sa = opacity.clamp(0.0, 1.0) * fill.a as f64 / 255.0;
    if sa <= 0.0 {
        return p;
    }
    if mode == BlendMode::Erase {
        return erase_fill_precise(p, fill, sa);
    }
    let ba = p.a as f64 / 255.0;
    let cb = [p.r, p.g, p.b].map(f64::from);
    let cs = [fill.r, fill.g, fill.b].map(f64::from);
    let blend = match mode {
        BlendMode::Normal | BlendMode::Dissolve => cs,
        _ => mode.blend_precise(cb, cs),
    };
    if opacity_counts_twice(mode) {
        return fill_through(p, fill, [0, 1, 2].map(|i| cb[i] + (blend[i] - cb[i]) * sa), sa);
    }
    let out_a = sa + ba * (1.0 - sa);
    let ch = |i: usize| {
        let src = match mode {
            BlendMode::Invert | BlendMode::Tint | BlendMode::TintClassic => blend[i],
            _ => (1.0 - ba) * cs[i] + ba * blend[i],
        };
        ((src * sa + cb[i] * ba * (1.0 - sa)) / out_a).round().clamp(0.0, 255.0) as u8
    };
    Rgba::new(ch(0), ch(1), ch(2), p.a)
}

fn map_rgb(img: &mut RgbaImage, f: impl Fn([f32; 3]) -> [f32; 3]) {
    for p in img.pixels_mut() {
        if p.a == 0 {
            continue;
        }
        let o = f([p.r as f32, p.g as f32, p.b as f32]);
        let c = |v: f32| v.round().clamp(0.0, 255.0) as u8;
        *p = Rgba::new(c(o[0]), c(o[1]), c(o[2]), p.a);
    }
}

/// Gaussian Blur's sigma for a `gaussian_blur_radius`: the radius itself (FirePixel's
/// reconstruction, `fp-raster/src/filters/gauss.rs`; it also matches FireCraft's step-edge
/// measurements in Fireworks MX, which fitted 1.021 x radius); radii above 70 blur like 70. Radii
/// above 200 don't blur (`None`): the object becomes its average colour instead (see
/// [`average_colour`]; measured in Fireworks MX).
/// Fireworks' Gaussian Blur above radius 200: the object's pixel rectangle (the bounds of its
/// pixels with alpha > 0) is filled, fully opaque, with the plain average of every pixel in that
/// rectangle, transparent ones counting as white (Fireworks' empty buffer). Verified in Fireworks
/// MX: a red circle became a (255, 53, 53) square (circleBlur.png); the rule follows FirePixel's
/// reconstruction (`gauss.rs`, Apache-2.0).
pub fn average_colour(img: &mut RgbaImage) {
    let (w, h) = (img.width() as i64, img.height() as i64);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, -1i64, -1i64);
    for y in 0..h {
        for x in 0..w {
            if img.get(x, y).is_some_and(|p| p.a > 0) {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
    }
    if x1 < x0 {
        // No visible pixels: the whole area (white when empty).
        (x0, y0, x1, y1) = (0, 0, w - 1, h - 1);
    }
    let mut sum = [0u64; 3];
    let mut n = 0u64;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let p = img.get(x, y).unwrap_or(Rgba::TRANSPARENT);
            let c = if p.a == 0 {
                [255, 255, 255]
            } else {
                [p.r, p.g, p.b]
            };
            for (s, v) in sum.iter_mut().zip(c) {
                *s += v as u64;
            }
            n += 1;
        }
    }
    if n == 0 {
        return;
    }
    let avg = |k: usize| (sum[k] / n).min(255) as u8;
    let fill = Rgba::new(avg(0), avg(1), avg(2), 255);
    for y in y0..=y1 {
        for x in x0..=x1 {
            img.set(x, y, fill);
        }
    }
}

pub fn gaussian_sigma(radius: f32) -> Option<f32> {
    if !(radius > 0.0 && radius <= 200.0) {
        return None;
    }
    Some(radius.clamp(0.1, 70.0))
}

/// How far a Gaussian blur draws beyond the object: ceil(2.5 sigma). (Rounded in single precision:
/// 0.8 reaches 2 px, though the nearest `f32` to 0.8 is a little more.)
fn gaussian_reach(sigma: f32) -> f32 {
    (sigma * 2.5).ceil()
}

/// [`gaussian_blur`] in the picture `frame` (x0, y0, x1, y1) alone, where Fireworks MX cuts the
/// blur's window (measured with `blur_probe`; a larger picture makes the rim fainter by up to 3
/// levels).
fn gaussian_blur_in(img: &mut RgbaImage, frame: (f64, f64, f64, f64), sigma: f32) {
    let (x0, y0) = (frame.0.floor().max(0.0) as i64, frame.1.floor().max(0.0) as i64);
    let x1 = (frame.2.ceil() as i64).min(i64::from(img.width()));
    let y1 = (frame.3.ceil() as i64).min(i64::from(img.height()));
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let mut part = RgbaImage::new((x1 - x0) as u32, (y1 - y0) as u32, Rgba::TRANSPARENT);
    part.copy_from(img, -x0, -y0);
    gaussian_blur(&mut part, sigma);
    img.copy_from(&part, x0, y0);
}

/// Fireworks MX's Gaussian blur, exact (arithmetic read from its code and checked with
/// `blur_probe`, 2026-12-24; the structure was adapted from FirePixel's `gaussian_blur_raw`,
/// Apache-2.0): a separable kernel of half-width ceil(3 sigma), weights
/// exp(-x^2 / 2 sigma^2) / sqrt(6.28318 sigma) in single precision; horizontal pass, then vertical,
/// each rounding down to 8 bits. Per output pixel the window is cut at the image edge (weights
/// renormalized); alpha is the weighted mean over the window, colour the weighted mean over
/// the window's pixels with alpha above 0 (not alpha-weighted). The sums are double precision, so
/// an opaque area stays opaque; green and blue are divided by a weight rounded to single
/// precision, which costs them a level at some radii.
pub fn gaussian_blur(img: &mut RgbaImage, sigma: f32) {
    /// 2 pi as Fireworks writes it.
    #[allow(clippy::approx_constant, reason = "Fireworks MX's own rounded value, needed to match it")]
    const TWO_PI: f64 = 6.28318;
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w == 0 || h == 0 || sigma.is_nan() || sigma <= 0.0 {
        return;
    }
    let s = f64::from(sigma);
    let n = (s * 3.0).ceil().max(0.0) as usize;
    let two = s * s + s * s;
    let norm = f64::from((1.0 / (s * TWO_PI)).sqrt() as f32);
    let mut kernel: Vec<f64> = (0..=n)
        .map(|i| {
            let x = i as f64 - n as f64;
            f64::from(((-(x * x) / two).exp() * norm) as f32)
        })
        .collect();
    let tail: Vec<f64> = kernel.iter().rev().skip(1).copied().collect();
    kernel.extend(tail);
    let pass = |src: &[[u8; 4]], dst: &mut [[u8; 4]]| {
        let len = src.len();
        for (t, d) in dst.iter_mut().enumerate() {
            let (lo, hi) = (t.saturating_sub(n), (len - 1).min(t + n));
            let (mut sw, mut sa, mut swc) = (0.0f64, 0.0f64, 0.0f64);
            let mut sc = [0.0f64; 3];
            for (j, p) in src.iter().enumerate().take(hi + 1).skip(lo) {
                let k = kernel.get(j + n - t).copied().unwrap_or(0.0);
                if p[3] != 0 {
                    for (c, acc) in sc.iter_mut().enumerate() {
                        *acc += f64::from(p[c]) * k;
                    }
                    swc += k;
                }
                sa += f64::from(p[3]) * k;
                sw += k;
            }
            let fl = |v: f64| v.clamp(0.0, 255.0) as u8;
            let [r, g, b] = if swc == 0.0 {
                [0; 3]
            } else {
                let rounded = f64::from(swc as f32);
                [fl(f64::from((sc[0] / swc) as f32)), fl(sc[1] / rounded), fl(sc[2] / rounded)]
            };
            *d = [r, g, b, if sw != 0.0 { fl(sa / sw) } else { 0 }];
        }
    };
    let src: Vec<[u8; 4]> = img.pixels().iter().map(|p| [p.r, p.g, p.b, p.a]).collect();
    // Horizontal pass, row by row.
    let mut tmp = vec![[0u8; 4]; w * h];
    for (row_in, row_out) in src.chunks(w).zip(tmp.chunks_mut(w)) {
        pass(row_in, row_out);
    }
    // Vertical pass, column by column.
    let mut col_in = vec![[0u8; 4]; h];
    let mut col_out = vec![[0u8; 4]; h];
    let px = img.pixels_mut();
    for x in 0..w {
        for (y, c) in col_in.iter_mut().enumerate() {
            *c = tmp[y * w + x];
        }
        pass(&col_in, &mut col_out);
        for (y, c) in col_out.iter().enumerate() {
            if let Some(p) = px.get_mut(y * w + x) {
                *p = if c[3] == 0 {
                    Rgba::TRANSPARENT
                } else {
                    Rgba::new(c[0], c[1], c[2], c[3])
                };
            }
        }
    }
}

fn hue_saturation(c: [f32; 3], hue: f32, sat: f32, light: f32, colorize: bool) -> [f32; 3] {
    let (mut h, mut s, mut l) = rgb_to_hsl(c);
    if colorize {
        h = hue.rem_euclid(360.0) / 360.0;
        s = (sat.clamp(0.0, 100.0) / 100.0).max(0.25);
    } else {
        // Measured in Fireworks MX: hue adds degrees; saturation and lightness move towards 0 by
        // (1 + k) for negative k and towards 1 by (1 - x) * k for positive k (k = amount / 100).
        h = (h + hue / 360.0).rem_euclid(1.0);
        let k = sat.clamp(-100.0, 100.0) / 100.0;
        s = if k >= 0.0 {
            s + (1.0 - s) * k
        } else {
            s * (1.0 + k)
        }
        .clamp(0.0, 1.0);
    }
    l = if light >= 0.0 {
        l + (1.0 - l) * light / 100.0
    } else {
        l * (1.0 + light / 100.0)
    };
    hsl_to_rgb(h, s, l.clamp(0.0, 1.0))
}

fn rgb_to_hsl(c: [f32; 3]) -> (f32, f32, f32) {
    let [r, g, b] = c.map(|v| v / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d <= 0.0 {
        return (0.0, 0.0, l);
    }
    let s = if l <= 0.5 {
        d / (max + min)
    } else {
        d / (2.0 - max - min)
    };
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> [f32; 3] {
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |t: f32| {
        let t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        v * 255.0
    };
    [f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0)]
}

fn alpha_plane(img: &RgbaImage) -> Vec<f32> {
    img.pixels().iter().map(|p| p.a as f32).collect()
}

fn shift_plane(a: &[f32], w: u32, h: u32, dx: i64, dy: i64, fill: f32) -> Vec<f32> {
    let (w, h) = (w as i64, h as i64);
    let mut out = vec![fill; a.len()];
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = (x - dx, y - dy);
            if sx >= 0
                && sy >= 0
                && sx < w
                && sy < h
                && let (Some(o), Some(&v)) =
                    (out.get_mut((y * w + x) as usize), a.get((sy * w + sx) as usize))
            {
                *o = v;
            }
        }
    }
    out
}

/// Gaussian blur of a single plane with standard deviation `sigma`, as three box passes (box
/// radius r gives sigma ~ r + 0.5).
/// Fireworks' softness: a triangle filter of radius `r` along each axis (FirePixel's measurement,
/// `fp-raster/src/mask.rs`). Fireworks MX's colour math truncates to whole levels after each pass;
/// FireCraft's keeps the fractions. Outside the image counts as 0.
pub(crate) fn tent_plane(a: &[f32], w: u32, h: u32, r: usize, math: crate::ColorMath) -> Vec<f32> {
    let (w, h) = (w as usize, h as usize);
    if r == 0 || w == 0 || h == 0 {
        return a.to_vec();
    }
    let classic = math == crate::ColorMath::Classic;
    let denominator = ((r + 1) * (r + 1)) as f64;
    let along = |line: &[f64], out: &mut [f64]| {
        let n = line.len();
        let mut first = vec![0f64; n + 1];
        for i in 0..n {
            first[i + 1] = first[i] + line[i];
        }
        let mut second = vec![0f64; n + 1];
        for i in 0..n {
            let boxed = first[i + 1] - first[i.saturating_sub(r)];
            second[i + 1] = second[i] + boxed;
        }
        for i in 0..n {
            let value = (second[(i + r + 1).min(n)] - second[i]) / denominator;
            out[i] = if classic { value.floor() } else { value };
        }
    };
    let mut v: Vec<f64> = a
        .iter()
        .map(|x| {
            let x = f64::from(x.clamp(0.0, 255.0));
            if classic { x.round() } else { x }
        })
        .collect();
    let mut out = vec![0f64; w.max(h)];
    for row in v.chunks_mut(w) {
        along(row, &mut out[..w]);
        row.copy_from_slice(&out[..w]);
    }
    let mut column = vec![0f64; h];
    for x in 0..w {
        for y in 0..h {
            column[y] = v[y * w + x];
        }
        along(&column, &mut out[..h]);
        for y in 0..h {
            v[y * w + x] = out[y];
        }
    }
    v.into_iter().map(|x| x.clamp(0.0, 255.0) as f32).collect()
}

/// A Glow's or Inner Glow's measures, and the coverage they give (docs/behavior/effects.md, "Glow
/// probes": measured in Fireworks MX with crates/io/examples/glow_probe.rs).
struct GlowShape {
    width: f32,
    softness: f32,
    offset: f32,
    threshold: f32,
}

impl GlowShape {
    /// Whether a pixel of alpha `a` is part of the object a Glow starts from: visible, and at
    /// least the threshold less 1, a byte (so 0 leaves only fully opaque pixels).
    fn is_object(&self, a: u8) -> bool {
        let least = (self.threshold.clamp(0.0, 65535.0).round() as u32 as u8).wrapping_sub(1);
        a > 0 && a >= least
    }

    /// Glow: coverage by the Euclidean distance d to the object. Hard, its band is anti-aliased,
    /// clamp(offset + width + 1 - d, 0, 1); softened, it is a hard band one pixel wider. With no
    /// offset the visible pixels are filled too, whatever the threshold: that keeps the softened
    /// glow's strength at the edge, and shows through a semi-transparent object. Pixels too faint
    /// to be the object are filled from the glow's reach on, softness included, so a softened glow
    /// dips between its band and them (`blur_probe`, `SET=3`). A width of 0 is no exception to
    /// any of this.
    fn outside(&self, img: &RgbaImage, math: crate::ColorMath) -> Vec<f32> {
        let (w, h) = (img.width(), img.height());
        let object: Vec<bool> = img.pixels().iter().map(|p| self.is_object(p.a)).collect();
        let soft = self.softness > 0.0;
        let end = self.offset + self.width.max(0.0) + 1.0;
        let reach = end + self.softness.max(0.0);
        let distance = distance_to(&object, w, h);
        let band: Vec<f32> = distance
            .iter()
            .zip(img.pixels())
            .map(|(&d, p)| {
                let filled = self.offset == 0.0 && p.a > 0;
                if filled && d == 0.0 {
                    return 255.0;
                }
                let cover = if d <= self.offset.max(0.0) {
                    0.0
                } else if soft {
                    if d <= end { 1.0 } else { 0.0 }
                } else {
                    (end - d).clamp(0.0, 1.0)
                };
                // The band's anti-aliased rim stays where it crosses faint pixels.
                if filled && cover == 0.0 && d >= reach { 255.0 } else { cover * 255.0 }
            })
            .collect();
        let mut plane = tent_plane(&band, w, h, self.softness.round().max(0.0) as usize, math);
        if soft {
            // Softened, it fades out at its reach as a hard one does.
            for ((v, &d), p) in plane.iter_mut().zip(&distance).zip(img.pixels()) {
                if d > reach - 1.0 && !(self.offset == 0.0 && p.a > 0 && d >= reach) {
                    *v *= (reach - d).clamp(0.0, 1.0);
                }
            }
        }
        plane
    }

    /// Inner Glow: a hard band by the distance to the outside (every visible pixel is inside).
    /// A width below 2 draws as 2. A negative offset moves the band out by at most a third of the
    /// width. An odd width gives a band of even width once the offset isn't 0 (3 gives 2, 5 gives
    /// 6, starting a pixel sooner), as Fireworks MX draws it; its widths from 7 up differ by a
    /// pixel more at some offsets, which isn't copied here.
    fn inside(&self, img: &RgbaImage, math: crate::ColorMath) -> Vec<f32> {
        let (w, h) = (img.width(), img.height());
        let width = self.width.max(2.0);
        let odd = width.fract() == 0.0 && width as i64 % 2 == 1;
        let whole = match width {
            w if !odd => w,
            3.0 => 2.0,
            w => w + 1.0,
        };
        let (start, end) = if self.offset > 0.0 {
            let start = if odd && width > 3.0 { self.offset - 1.0 } else { self.offset };
            (start, start + whole)
        } else if self.offset < 0.0 {
            let end = width + self.offset.max(-(width / 3.0).floor());
            (end - whole, end)
        } else {
            // Softened, the glow doesn't fade towards the edge: all outside is filled.
            (f32::NEG_INFINITY, width)
        };
        let outside: Vec<bool> = img.pixels().iter().map(|p| p.a == 0).collect();
        let object: Vec<bool> = outside.iter().map(|o| !o).collect();
        let (depth, away) = (distance_to(&outside, w, h), distance_to(&object, w, h));
        let band: Vec<f32> = depth
            .iter()
            .zip(&away)
            .map(|(&d, &a)| {
                // Pixels count 1, 2, 3 inwards and 0, -1, -2 outwards.
                let d = if d > 0.0 { d } else { 1.0 - a };
                if d > start && d <= end { 255.0 } else { 0.0 }
            })
            .collect();
        tent_plane(&band, w, h, self.softness.round().max(0.0) as usize, math)
    }
}

/// A glow's coverage at its opacity. Precise colour math keeps the fractions; the result is
/// rounded once, when it is painted. Fireworks MX takes the opacity as a byte (65% is 165) and
/// truncates the product: coverage 230 at 65% paints 148.
fn with_opacity(mut plane: Vec<f32>, opacity: f32, inner: bool, math: crate::ColorMath) -> Vec<f32> {
    let opacity = opacity.clamp(0.0, 1.0);
    if inner || math == crate::ColorMath::Precise {
        plane.iter_mut().for_each(|v| *v *= opacity);
    } else {
        let byte = (opacity * 255.0).floor();
        plane.iter_mut().for_each(|v| *v = (v.floor() * byte / 255.0).floor());
    }
    plane
}

/// Clears `img` outside (x0, y0, x1, y1), widened to whole pixels; all of it when that is empty.
fn crop_to(img: &mut RgbaImage, (x0, y0, x1, y1): (f64, f64, f64, f64)) {
    let empty = x1 <= x0 || y1 <= y0;
    let (xs, ys) = (x0.floor() as i64..x1.ceil() as i64, y0.floor() as i64..y1.ceil() as i64);
    let w = i64::from(img.width()).max(1);
    for (i, p) in (0_i64..).zip(img.pixels_mut()) {
        if empty || !(xs.contains(&(i % w)) && ys.contains(&(i / w))) {
            *p = Rgba::TRANSPARENT;
        }
    }
}

/// Composite a coloured plane underneath the object's pixels.
fn paint_under(img: &mut RgbaImage, plane: &[f32], color: Rgba, knock_out: bool) {
    for (p, &a) in img.pixels_mut().iter_mut().zip(plane) {
        let sa = (a * color.a as f32 / 255.0).round().clamp(0.0, 255.0) as u8;
        let under = Rgba { a: sa, ..color };
        *p = if knock_out {
            // Only the shadow, cut out where the object is.
            Rgba {
                a: (sa as u32 * (255 - p.a as u32) / 255) as u8,
                ..color
            }
        } else {
            under.over(*p, 255)
        };
    }
}

/// Composite a coloured plane over the object at the object's own alpha, which makes its
/// semi-transparent pixels more solid (Fireworks MX's Inner Glow with an offset: 100 becomes 161).
fn paint_over(img: &mut RgbaImage, plane: &[f32], color: Rgba) {
    for (p, &a) in img.pixels_mut().iter_mut().zip(plane) {
        if p.a > 0 {
            let k = (a * f32::from(p.a) / 255.0).round().clamp(0.0, 255.0) as u8;
            *p = p.over(Rgba { a: k, ..color }, 255);
        }
    }
}

/// Composite a coloured plane over the object, inside its alpha.
/// `knock_out`: only the shadow stays, within the object's alpha (Fireworks MX's Knock Out).
fn paint_inside(img: &mut RgbaImage, plane: &[f32], color: Rgba, knock_out: bool) {
    for (p, &a) in img.pixels_mut().iter_mut().zip(plane) {
        if p.a == 0 {
            continue;
        }
        let k = (a * color.a as f32 / 255.0).round().clamp(0.0, 255.0) as u8;
        if knock_out {
            *p = Rgba {
                a: (u32::from(k) * u32::from(p.a) / 255) as u8,
                ..color
            };
            continue;
        }
        let mixed = Rgba { a: 255, ..*p }.over(Rgba { a: 255, ..color }, k);
        *p = Rgba { a: p.a, ..mixed };
    }
}

fn motion_blur(img: &mut RgbaImage, distance: f32, angle: f32) {
    let steps = distance.clamp(0.0, 200.0).round() as i64;
    if steps < 1 {
        return;
    }
    let (ca, sa) = (angle.to_radians().cos(), -angle.to_radians().sin());
    let src = img.clone();
    let (w, h) = (img.width() as i64, img.height() as i64);
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0f32; 4];
            for s in 0..=steps {
                let t = s as f32 - steps as f32 / 2.0;
                let p = src
                    .get(x + (ca * t).round() as i64, y + (sa * t).round() as i64)
                    .unwrap_or_default();
                let a = p.a as f32;
                acc[0] += p.r as f32 * a;
                acc[1] += p.g as f32 * a;
                acc[2] += p.b as f32 * a;
                acc[3] += a;
            }
            let n = (steps + 1) as f32;
            let out = if acc[3] <= 0.0 {
                Rgba::TRANSPARENT
            } else {
                Rgba::new(
                    (acc[0] / acc[3]) as u8,
                    (acc[1] / acc[3]) as u8,
                    (acc[2] / acc[3]) as u8,
                    (acc[3] / n) as u8,
                )
            };
            img.set(x, y, out);
        }
    }
}

fn radial_blur(img: &mut RgbaImage, amount: f32) {
    // Spin blur around the image centre: average samples along an arc.
    let (w, h) = (img.width() as f32, img.height() as f32);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let src = img.clone();
    let arc = amount.clamp(0.0, 100.0).to_radians();
    let n = 12;
    for y in 0..img.height() as i64 {
        for x in 0..img.width() as i64 {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            let mut acc = [0f32; 4];
            for k in 0..n {
                let t = (k as f32 / (n - 1) as f32 - 0.5) * arc;
                let (s, c) = t.sin_cos();
                let p = src
                    .get(
                        (cx + dx * c - dy * s).round() as i64,
                        (cy + dx * s + dy * c).round() as i64,
                    )
                    .unwrap_or_default();
                let a = p.a as f32;
                acc[0] += p.r as f32 * a;
                acc[1] += p.g as f32 * a;
                acc[2] += p.b as f32 * a;
                acc[3] += a;
            }
            let out = if acc[3] <= 0.0 {
                Rgba::TRANSPARENT
            } else {
                Rgba::new(
                    (acc[0] / acc[3]) as u8,
                    (acc[1] / acc[3]) as u8,
                    (acc[2] / acc[3]) as u8,
                    (acc[3] / n as f32) as u8,
                )
            };
            img.set(x, y, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fireworks MX, 2026-11-28: how much bigger a copy of a 50 x 40 rectangle at (40, 40) is
    /// with each effect (copy, File > New, paste: docs/behavior/clipboard.md).
    #[test]
    fn copy_extent_as_fireworks_sizes_it() {
        let r = (40.0, 40.0, 90.0, 80.0);
        let shadow = |angle: f32, distance: f32, softness: f32, inner: bool| Effect::Shadow {
            color: Rgba::BLACK,
            distance,
            angle,
            softness,
            inner,
            knock_out: false,
        };
        assert_eq!(shadow(315.0, 7.0, 4.0, false).extent(r), (40.0, 40.0, 98.0, 88.0));
        assert_eq!(shadow(135.0, 7.0, 4.0, false).extent(r), (32.0, 32.0, 90.0, 80.0));
        assert_eq!(shadow(30.0, 10.0, 0.0, false).extent(r), (40.0, 36.0, 98.0, 80.0));
        assert_eq!(shadow(0.0, 0.0, 10.0, false).extent(r), (30.0, 30.0, 100.0, 90.0));
        assert_eq!(shadow(315.0, 7.0, 4.0, true).extent(r), r);
        let glow = |width: f32, softness: f32, offset: f32, inner: bool| Effect::Glow {
            color: Rgba::BLACK,
            width,
            opacity: 65.0,
            softness,
            offset,
            threshold: 1.0,
            inner,
        };
        assert_eq!(glow(5.0, 12.0, 0.0, false).extent(r), (23.0, 23.0, 107.0, 97.0));
        assert_eq!(glow(2.0, 6.0, 3.0, false).extent(r), (29.0, 29.0, 101.0, 91.0));
        assert_eq!(glow(4.0, 4.0, 0.0, true).extent(r), r);
        // A negative offset takes away from that, and in the end from the object.
        assert_eq!(glow(5.0, 3.0, -3.0, false).extent(r), (35.0, 35.0, 95.0, 85.0));
        assert_eq!(glow(0.0, 0.0, -4.0, false).extent(r), (44.0, 44.0, 86.0, 76.0));
        assert_eq!(Effect::GaussianBlur { radius: 3.0 }.extent(r), (32.0, 32.0, 98.0, 88.0));
        // Fireworks draws the 30-degree shadow 4 pixels up, as it sizes the copy.
        assert_eq!(shadow_offset(30.0, 10.0), (8, -4));
        assert_eq!(shadow_offset(315.0, 7.0), (4, 4));
    }

    /// Precise colour math keeps Fireworks MX's model for Invert and Color Fill on
    /// semi-transparent pixels and only drops its intermediate rounding: within 1 level, or 3
    /// for Invert on very faint pixels (MX rounds the new alpha first: 23.44 → 23 at alpha 12).
    #[test]
    fn invert_and_color_fill_precise_round_once() {
        use crate::ColorMath::{Classic, Precise};
        for a in [1u8, 12, 60, 128, 200, 254] {
            for v in [0u8, 77, 255] {
                let p = Rgba::new(v, 255 - v, 128, a);
                let (c, q) = (invert_over_original(p, Classic), invert_over_original(p, Precise));
                let tol = if a < 32 { 3 } else { 1 };
                for (x, y) in [(c.r, q.r), (c.g, q.g), (c.b, q.b), (c.a, q.a)] {
                    assert!(x.abs_diff(y) <= tol, "invert {p:?}: {c:?} vs {q:?}");
                }
                let modes = [BlendMode::Normal, BlendMode::Multiply, BlendMode::Screen, BlendMode::Tint, BlendMode::Invert, BlendMode::Erase];
                for (mode, opacity) in modes.into_iter().flat_map(|m| [(m, 1.0), (m, 0.5)]) {
                    let fill = Effect::ColorFill {
                        color: Rgba::new(200, 60, 30, 255),
                        opacity,
                        mode,
                    };
                    let (mut c, mut q) = (RgbaImage::new(1, 1, p), RgbaImage::new(1, 1, p));
                    fill.apply_with(&mut c, Classic);
                    fill.apply_with(&mut q, Precise);
                    let (c, q) = (c.pixels()[0], q.pixels()[0]);
                    // At 50% on very faint pixels Classic's byte opacity, rounded blend and
                    // integer compositing add up to 2 levels (Tint at alpha 12: exact 132.87).
                    // Erase cuts two shares to bytes, as CS6 does: 3.
                    let tol = match mode {
                        _ if opacity == 1.0 || a >= 32 => 1,
                        BlendMode::Erase => 3,
                        _ => 2,
                    };
                    for (x, y) in [(c.r, q.r), (c.g, q.g), (c.b, q.b)] {
                        assert!(x.abs_diff(y) <= tol, "{mode:?} {opacity} on {p:?}: {c:?} vs {q:?}");
                    }
                    assert_eq!(q.a, a, "Color Fill keeps the pixel's alpha");
                }
            }
        }
        // Precise takes the opacity exactly: white at 50% on black is 127.5, rounded to 128
        // (Classic takes 50% as the byte 127 and gives 127, as Fireworks MX).
        let half = Effect::ColorFill {
            color: Rgba::WHITE,
            opacity: 0.5,
            mode: BlendMode::Normal,
        };
        let black = Rgba::new(0, 0, 0, 255);
        let (mut c, mut q) = (RgbaImage::new(1, 1, black), RgbaImage::new(1, 1, black));
        half.apply_with(&mut c, Classic);
        half.apply_with(&mut q, Precise);
        assert_eq!((c.pixels()[0].r, q.pixels()[0].r), (127, 128));
    }

    /// Values from Fireworks CS6 (probes/cs6_blend/op, 2026-12-24); MX fills as with Normal.
    #[test]
    fn color_fill_erase_as_each_fireworks_draws_it() {
        let fill = |mode: &str, opacity: &str, p: Rgba, math| {
            let text = [("EffectMoaID", COLOR_FILL), ("Color", "#c83c1e"), ("Opacity", opacity), ("Blendmode", mode)];
            let text = text.map(|(k, v)| (k.to_owned(), v.to_owned())).into();
            let mut img = RgbaImage::new(1, 1, p);
            Effect::parse(&text, &HashMap::new()).expect("Color Fill").apply_with(&mut img, math);
            img.pixels()[0]
        };
        let base = Rgba::new(0, 255, 128, 255);
        let half = Rgba { a: 130, ..base };
        for math in [crate::ColorMath::Classic, crate::ColorMath::Precise] {
            for (opacity, p, want) in [
                ("10", base, [0, 255, 128]),
                ("50", base, [33, 223, 112]),
                ("80", base, [122, 137, 68]),
                ("100", base, [200, 60, 30]),
                ("50", half, [65, 192, 96]),
            ] {
                let c = fill("25", opacity, p, math);
                let tol = u8::from(math == crate::ColorMath::Precise);
                let near = [c.r, c.g, c.b].iter().zip(want).all(|(a, b)| a.abs_diff(b) <= tol);
                assert!(near && c.a == p.a, "{opacity}% {math:?} on {p:?}: {c:?}, CS6 {want:?}");
                assert_eq!(fill(ERASE_CLASSIC, opacity, p, math), fill("0", opacity, p, math));
            }
        }
    }

    #[test]
    fn only_fireworks_mx_math_truncates_the_softness_filter() {
        let plane = vec![101.0f32; 81];
        let classic = tent_plane(&plane, 9, 9, 4, crate::ColorMath::Classic);
        let precise = tent_plane(&plane, 9, 9, 4, crate::ColorMath::Precise);
        assert!(classic.iter().all(|v| v.fract() == 0.0), "whole levels");
        assert!(precise.iter().any(|v| v.fract() != 0.0), "keeps fractions");
        assert!(
            classic.iter().zip(&precise).all(|(c, p)| c <= p),
            "truncation only lowers"
        );
    }

    #[test]
    fn inner_shadow_softness_matches_fireworks_mx_exactly() {
        // innerShadowZero.png: #33FFFF, black at 65%, distance 0, softness 4: green along the edge.
        let mut img = RgbaImage::new(60, 40, Rgba::TRANSPARENT);
        for y in 10..30 {
            for x in 10..50 {
                img.set(x, y, Rgba::new(51, 255, 255, 255));
            }
        }
        Effect::Shadow {
            color: Rgba::new(0, 0, 0, 166),
            distance: 0.0,
            angle: 315.0,
            softness: 4.0,
            inner: true,
            knock_out: false,
        }
        .apply(&mut img);
        let green: Vec<u8> = (10..15).filter_map(|x| img.get(x, 20)).map(|p| p.g).collect();
        assert_eq!(green, [189, 215, 235, 248, 255]);
    }

    #[test]
    fn a_zero_width_glow_still_shows_its_softness() {
        let square = || {
            let mut img = RgbaImage::new(80, 80, Rgba::TRANSPARENT);
            for y in 30..50 {
                for x in 30..50 {
                    img.set(x, y, Rgba::new(10, 20, 200, 255));
                }
            }
            img
        };
        let glow = |softness| Effect::Glow {
            color: Rgba::new(255, 0, 0, 255),
            width: 0.0,
            opacity: 1.0,
            softness,
            offset: 0.0,
            threshold: 1.0,
            inner: false,
        };
        let mut soft = square();
        glow(7.0).apply(&mut soft);
        assert!(soft.get(28, 40).is_some_and(|p| p.a > 40), "softness shows");
        let mut hard = square();
        glow(0.0).apply(&mut hard);
        let seen = |img: &RgbaImage| -> Vec<Rgba> {
            // Colors under no alpha don't show.
            img.pixels().iter().map(|p| if p.a == 0 { Rgba::TRANSPARENT } else { *p }).collect()
        };
        assert!(seen(&hard) == seen(&square()), "no width and no softness: hidden under an opaque object");
        // Under faint pixels it shows, at full strength.
        let mut faint = square();
        faint.set(29, 40, Rgba::new(10, 20, 200, 3));
        glow(0.0).apply(&mut faint);
        assert!(faint.get(29, 40).is_some_and(|p| p.a == 255 && p.r > 250), "solid under a faint pixel");
        assert_eq!(faint.get(28, 40).map(|p| p.a), Some(0), "nothing beyond the object");
    }

    /// Alphas along the row through the middle of a 20-pixel square at x 20..40, from x = `from`.
    fn glow_row(width: f32, softness: f32, offset: f32, from: i64, n: i64) -> Vec<u8> {
        let mut img = RgbaImage::new(60, 60, Rgba::TRANSPARENT);
        for y in 20..40 {
            for x in 20..40 {
                img.set(x, y, Rgba::new(0, 0, 255, 255));
            }
        }
        Effect::Glow { color: Rgba::BLACK, width, opacity: 1.0, softness, offset, threshold: 1.0, inner: false }.apply(&mut img);
        (from..from + n).map(|x| img.get(x, 30).map_or(0, |p| p.a)).collect()
    }

    /// Glow with an offset, as Fireworks MX draws it (docs/behavior/effects.md, "Glow with an offset").
    #[test]
    fn a_glow_offset_can_be_negative_or_have_no_width() {
        assert_eq!(glow_row(5.0, 3.0, 1.0, 10, 10), [0, 47, 95, 159, 207, 239, 239, 207, 159, 95]);
        assert_eq!(glow_row(5.0, 3.0, -3.0, 13, 7), [0, 0, 47, 95, 143, 159, 143]);
        assert_eq!(glow_row(5.0, 0.0, -3.0, 16, 4), [0, 0, 255, 255]);
        // Width 0 with an offset glows when softened (the user's mech), 2 px out here.
        assert_eq!(glow_row(0.0, 3.0, 2.0, 14, 6), [0, 31, 47, 63, 47, 31]);
        // Less than nothing left: the object is cut on each side, in the end down to nothing.
        assert_eq!(glow_row(0.0, 0.0, -3.0, 20, 5), [0, 0, 0, 255, 255]);
        assert!(glow_row(0.0, 0.0, -30.0, 0, 60).iter().all(|a| *a == 0));
    }

    /// A blurred opaque area stays opaque at every radius, as in Fireworks MX; a sum in single
    /// precision left alpha 254 at most of them.
    #[test]
    fn a_gaussian_blur_keeps_an_opaque_area_opaque() {
        for tenths in 1..=80 {
            let mut img = RgbaImage::new(60, 60, Rgba::new(200, 100, 255, 255));
            gaussian_blur(&mut img, tenths as f32 / 10.0);
            let c = img.get(30, 30).unwrap_or(Rgba::TRANSPARENT);
            assert_eq!((c.r, c.a), (200, 255), "radius {tenths} / 10");
        }
    }

    /// A Glow of threshold 0 starts from opaque pixels only: after a blur of 1.2 its width and
    /// offset must still count (emoji4_p2_mx.png).
    #[test]
    fn a_glow_after_a_blur_follows_its_width_and_offset() {
        // The glow's columns left of a block that starts at 40, in the row through its middle.
        let glowing = |width: f32, offset: f32| -> Vec<i64> {
            let mut img = RgbaImage::new(120, 120, Rgba::TRANSPARENT);
            for y in 40..80 {
                for x in 40..80 {
                    img.set(x, y, Rgba::new(0, 0, 0, 255));
                }
            }
            Effect::GaussianBlur { radius: 1.2 }.apply(&mut img);
            let white = Rgba::new(255, 255, 255, 255);
            Effect::Glow { color: white, width, opacity: 1.0, softness: 0.0, offset, threshold: 0.0, inner: false }.apply(&mut img);
            (0..60).filter(|x| img.get(*x, 60).is_some_and(|p| p.a == 255 && p.r > 128)).collect()
        };
        // The blur leaves alpha 255 from column 44 on; its fainter rim, 37 to 43, is filled at offset 0.
        assert_eq!(glowing(8.0, 0.0).first(), Some(&36));
        assert_eq!(glowing(14.0, 0.0).first(), Some(&30));
        assert_eq!(glowing(5.0, 8.0), [31, 32, 33, 34, 35]);
    }

    /// Softened, a Glow of threshold 0 dips between its band and the faint pixels filled at offset
    /// 0 (measured, `blur_probe` `SET=3`: alpha 8 beside a solid block, softness 4, width 5).
    #[test]
    fn a_softened_glow_dips_before_faint_pixels() {
        let shape = GlowShape { width: 5.0, softness: 4.0, offset: 0.0, threshold: 0.0 };
        let mut img = RgbaImage::new(60, 40, Rgba::new(200, 160, 60, 8));
        for y in 0..40 {
            for x in 0..14 {
                img.set(x, y, Rgba::new(200, 160, 60, 255));
            }
        }
        let plane = shape.outside(&img, crate::ColorMath::Classic);
        let row: Vec<i32> = plane.iter().skip(20 * 60 + 14).take(14).map(|v| v.round() as i32).collect();
        assert_eq!(row, [255, 255, 244, 224, 193, 163, 132, 122, 132, 163, 193, 224, 244, 255]);
    }

    /// `EdgeThreshold` decides which alphas a Glow starts from; Fireworks stores 1.
    #[test]
    fn a_glow_starts_from_pixels_at_its_threshold() {
        let is = |threshold: f32, a: u8| GlowShape { width: 1.0, softness: 0.0, offset: 0.0, threshold }.is_object(a);
        for (threshold, no, yes) in [(1.0, 0, 1), (2.0, 0, 1), (100.0, 96, 99), (128.0, 126, 127), (254.0, 252, 253), (0.0, 254, 255), (300.0, 42, 44)] {
            assert!(!is(threshold, no) && is(threshold, yes), "threshold {threshold}");
        }
    }

    /// Inner Glow's band by width and offset, in from a straight edge (measured).
    #[test]
    fn an_inner_glow_band_is_where_fireworks_draws_it() {
        let band = |width: f32, offset: f32| -> (usize, usize) {
            let mut img = RgbaImage::new(80, 80, Rgba::TRANSPARENT);
            for y in 0..80 {
                for x in 10..80 {
                    img.set(x, y, Rgba::new(0, 255, 0, 255));
                }
            }
            Effect::Glow { color: Rgba::BLACK, width, opacity: 1.0, softness: 0.0, offset, threshold: 1.0, inner: true }.apply(&mut img);
            let dark: Vec<usize> = (0..30).filter(|x| img.get(10 + *x as i64, 40).is_some_and(|p| p.g == 0)).collect();
            (dark[0], dark.len())
        };
        for (width, offset, start, wide) in [
            (0.0, 0.0, 0, 2), (3.0, 0.0, 0, 3), (5.0, 0.0, 0, 5), (2.0, -5.0, 0, 2), (4.0, -1.0, 0, 3), (4.0, -9.0, 0, 3),
            (5.0, -2.0, 0, 4), (9.0, -2.0, 0, 7), (9.0, -9.0, 0, 6), (4.0, 2.0, 2, 4), (3.0, 2.0, 2, 2), (5.0, 2.0, 1, 6),
        ] {
            assert_eq!(band(width, offset), (start, wide), "width {width}, offset {offset}");
        }
        // With an offset it's painted over the object at the object's alpha.
        let mut faint = block(100);
        Effect::Glow { color: Rgba::BLACK, width: 4.0, opacity: 1.0, softness: 0.0, offset: 1.0, threshold: 1.0, inner: true }.apply(&mut faint);
        assert_eq!(faint.get(22, 30).map(|p| p.a), Some(161));
        assert_eq!(faint.get(20, 30).map(|p| p.a), Some(100));
    }

    #[test]
    fn a_softened_glow_keeps_its_strength_at_the_edge() {
        let mut img = RgbaImage::new(120, 120, Rgba::TRANSPARENT);
        for y in 30..90 {
            for x in 30..90 {
                img.set(x, y, Rgba::new(10, 20, 200, 128));
            }
        }
        Effect::Glow {
            color: Rgba::new(255, 0, 0, 255),
            width: 5.0,
            opacity: 1.0,
            softness: 12.0,
            offset: 0.0,
            threshold: 1.0,
            inner: false,
        }
        .apply(&mut img);
        let edge = img.get(29, 60).expect("a pixel");
        assert!(edge.a > 150, "the glow next to the object: {edge:?}");
        // Painted under a semi-transparent object too (measured in Fireworks MX).
        let under = img.get(60, 60).expect("a pixel");
        assert!(under.a == 255 && under.r > 100, "the glow shows through: {under:?}");
    }

    /// Fireworks MX's Glow, width 5 at 65%, measured with the oracle on blocks of white at
    /// alpha 1..255 (docs/behavior/effects.md).
    fn measured_glow(softness: f32) -> Effect {
        Effect::Glow {
            color: Rgba::new(0xdf, 0, 0, 255),
            width: 5.0,
            opacity: 0.65,
            softness,
            offset: 0.0,
            threshold: 1.0,
            inner: false,
        }
    }

    fn block(alpha: u8) -> RgbaImage {
        let mut img = RgbaImage::new(60, 60, Rgba::TRANSPARENT);
        for y in 20..40 {
            for x in 20..40 {
                img.set(x, y, Rgba::new(255, 255, 255, alpha));
            }
        }
        img
    }

    #[test]
    fn grayscale_keeps_perceived_lightness() {
        let gray = |c: [u8; 3]| {
            let mut img = RgbaImage::new(1, 1, Rgba::new(c[0], c[1], c[2], 255));
            Effect::Grayscale.apply(&mut img);
            let p = img.get(0, 0).expect("a pixel");
            assert!(p.r == p.g && p.g == p.b, "{p:?}");
            p.r
        };
        // Greys stay as they are; white and black too.
        for v in [0u8, 1, 50, 128, 200, 255] {
            assert_eq!(gray([v, v, v]), v);
        }
        // Luminance of the primaries (Y 0.2126, 0.7152, 0.0722) encoded as sRGB.
        assert_eq!(gray([255, 0, 0]), 127);
        assert_eq!(gray([0, 255, 0]), 220);
        assert_eq!(gray([0, 0, 255]), 76);
        let p = params(&[
            ("EffectMoaID", HUE_SAT),
            ("saturation_amount", "-100"),
            (FIRECRAFT_EFFECT, "grayscale"),
        ]);
        let plain = Effect::HueSaturation {
            hue: 0.0,
            saturation: -100.0,
            lightness: 0.0,
            colorize: false,
        };
        assert_eq!(Effect::parse(&p, &HashMap::new()), Some(plain), "no Grayscale name");
        let mine = params(&[
            ("EffectMoaID", HUE_SAT),
            ("name", "Grayscale"),
            ("saturation_amount", "-100"),
            (FIRECRAFT_EFFECT, "grayscale"),
        ]);
        assert_eq!(Effect::parse(&mine, &HashMap::new()), Some(Effect::Grayscale));
        // Edited in Fireworks MX (minions_banana2_gray.png): renamed, new saturation, marker kept.
        let edited = params(&[
            ("EffectMoaID", HUE_SAT),
            ("name", "Hue/Saturation..."),
            ("saturation_amount", "-60"),
            (FIRECRAFT_EFFECT, "grayscale"),
        ]);
        assert!(matches!(
            Effect::parse(&edited, &HashMap::new()),
            Some(Effect::HueSaturation { saturation, .. }) if saturation == -60.0
        ));
    }

    /// A 256x16 picture as in contrast_probe's `bc_pivot`: a grey ramp in the top 4 rows, the
    /// rest filled, the left half with `left` and the right half with `right`.
    fn ramp_over(left: Rgba, right: Rgba) -> RgbaImage {
        let mut img = RgbaImage::new(256, 16, Rgba::TRANSPARENT);
        for y in 0..16 {
            for x in 0..256 {
                let v = x as u8;
                let fill = if x < 128 { left } else { right };
                img.set(x, y, if y < 4 { Rgba::new(v, v, v, 255) } else { fill });
            }
        }
        img
    }

    #[test]
    fn brightness_contrast_matches_fireworks_mx() {
        // Fireworks MX's output on the ramp (measured, bc_pivot), for inputs:
        let inputs = [0, 16, 32, 48, 64, 73, 96, 102, 128, 160, 200, 223, 240, 255];
        let black = Rgba::new(0, 0, 0, 255);
        let mixed = (Rgba::new(200, 30, 90, 255), Rgba::new(10, 120, 250, 128));
        let cases: [(Rgba, Rgba, f32, f32, [u8; 14]); 10] = [
            (black, black, 0.0, 50.0, [0, 0, 32, 64, 96, 114, 160, 172, 224, 255, 255, 255, 255, 255]),
            (mixed.0, mixed.1, 47.0, 50.0, [0, 24, 56, 88, 120, 138, 184, 196, 248, 255, 255, 255, 255, 255]),
            (black, black, 0.0, -50.0, [16, 24, 32, 40, 48, 52, 64, 67, 80, 96, 116, 127, 136, 143]),
            (mixed.0, mixed.1, 0.0, -50.0, [51, 59, 67, 75, 83, 87, 99, 102, 115, 131, 151, 162, 171, 178]),
            (black, black, 0.0, 75.0, [0, 0, 32, 96, 160, 196, 255, 255, 255, 255, 255, 255, 255, 255]),
            (black, black, 0.0, 94.0, [0, 0, 32, 182, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255]),
            (black, black, 47.0, 94.0, [173, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255]),
            (mixed.0, mixed.1, 47.0, 94.0, [0, 0, 0, 36, 187, 255, 255, 255, 255, 255, 255, 255, 255, 255]),
            (mixed.0, mixed.1, 47.0, 100.0, [0, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255]),
            (mixed.0, mixed.1, -55.0, 80.0, [0, 0, 0, 0, 0, 0, 0, 0, 0, 117, 255, 255, 255, 255]),
        ];
        for (left, right, brightness, contrast, want) in cases {
            let mut img = ramp_over(left, right);
            Effect::BrightnessContrast { brightness, contrast }.apply_with(&mut img, crate::ColorMath::Classic);
            let got = inputs.map(|x| img.get(x, 1).map_or(0, |p| p.r));
            assert_eq!(got, want, "brightness {brightness} contrast {contrast}");
        }
    }

    #[test]
    fn contrast_scales_around_the_average_of_the_visible_pixels() {
        let average = |left, right| average_lightness(&ramp_over(left, right)).round();
        let solid = |r, g, b, a| average(Rgba::new(r, g, b, a), Rgba::new(r, g, b, a));
        // Measured in Fireworks MX (bc_pivot): lightness is 30% red, 60% green, 10% blue...
        assert_eq!(solid(255, 0, 0, 255), 89.0);
        assert_eq!(solid(0, 255, 0, 255), 147.0);
        assert_eq!(solid(0, 0, 255, 255), 51.0);
        // ...a faint pixel counts as much as an opaque one, a clear one not at all.
        assert_eq!(solid(255, 255, 255, 1), 223.0);
        assert_eq!(solid(255, 255, 255, 0), 128.0);
        assert_eq!(average(Rgba::TRANSPARENT, Rgba::new(255, 255, 255, 255)), 204.0);
        assert_eq!(average_lightness(&RgbaImage::new(4, 4, Rgba::TRANSPARENT)), 0.0);
    }

    #[test]
    fn precise_contrast_differs_from_classic_only_by_rounding() {
        let dark = Rgba::new(40, 30, 20, 255);
        for (brightness, contrast) in [(0.0, 0.0), (12.0, -35.0), (-20.0, 45.0), (47.0, 94.0)] {
            let effect = Effect::BrightnessContrast { brightness, contrast };
            let (mut classic, mut precise) = (ramp_over(dark, dark), ramp_over(dark, dark));
            effect.apply_with(&mut classic, crate::ColorMath::Classic);
            effect.apply_with(&mut precise, crate::ColorMath::Precise);
            // The unrounded average is up to 0.5 away, times the contrast's step, plus rounding.
            let percent = if contrast < 0.0 { -contrast } else { CONTRAST_STEPS[contrast as usize] as f32 };
            let most = (0.5 * percent / 100.0 + 1.0).ceil() as i32;
            for (c, p) in classic.pixels().iter().zip(precise.pixels()) {
                assert!((c.r as i32 - p.r as i32).abs() <= most, "{brightness}/{contrast}: {c:?} {p:?}");
            }
        }
    }

    #[test]
    fn a_faint_object_glows_like_an_opaque_one() {
        let (mut faint, mut opaque) = (block(1), block(255));
        measured_glow(0.0).apply(&mut faint);
        measured_glow(0.0).apply(&mut opaque);
        let alphas = |img: &RgbaImage| (10..20).map(|x| img.get(x, 30).map_or(0, |p| p.a)).collect::<Vec<_>>();
        // Five pixels at 65% (truncated: 165), as Fireworks MX paints them.
        assert_eq!(alphas(&opaque), [0, 0, 0, 0, 0, 165, 165, 165, 165, 165]);
        assert_eq!(alphas(&faint), alphas(&opaque));
        // And under the faint block (Fireworks MX: df0101 at 165).
        assert_eq!(faint.get(25, 30), Some(Rgba::new(0xdf, 1, 1, 165)));
    }

    #[test]
    fn precise_colour_math_rounds_the_glow_once() {
        let (mut classic, mut precise) = (block(255), block(255));
        measured_glow(0.0).apply_with(&mut classic, crate::ColorMath::Classic);
        measured_glow(0.0).apply_with(&mut precise, crate::ColorMath::Precise);
        // 65% of 255 is 165.75: Fireworks MX truncates, Precise rounds.
        assert_eq!(classic.get(18, 30).map(|p| p.a), Some(165));
        assert_eq!(precise.get(18, 30).map(|p| p.a), Some(166));
        // Corner coverage 0.901 (229.75 of 255) at 65%: Fireworks MX truncates twice to 148;
        // Precise keeps 149.34 and rounds it to 149.
        assert_eq!(classic.get(19, 15).map(|p| p.a), Some(148));
        assert_eq!(precise.get(19, 15).map(|p| p.a), Some(149));
    }

    #[test]
    fn a_hard_glow_is_anti_aliased_round_corners() {
        let mut img = block(255);
        measured_glow(0.0).apply(&mut img);
        // Fireworks MX: 1 across and 5 up from the corner (d = 5.10) is 148; (4, 4) is 56.
        assert_eq!(img.get(19, 15).map(|p| p.a), Some(148));
        assert_eq!(img.get(16, 16).map(|p| p.a), Some(56));
    }

    #[test]
    fn a_softened_glow_falls_off_as_in_fireworks() {
        let mut img = RgbaImage::new(80, 60, Rgba::TRANSPARENT);
        for y in 0..60 {
            for x in 40..80 {
                img.set(x, y, Rgba::new(255, 255, 255, 255));
            }
        }
        measured_glow(12.0).apply_with(&mut img, crate::ColorMath::Classic);
        // Fireworks MX, the 24 pixels left of an opaque edge.
        let mx = [
            0, 0, 0, 0, 0, 0, 0, 2, 5, 9, 14, 20, 27, 35, 43, 53, 64, 76, 88, 100, 111, 121, 129, 137,
        ];
        for (x, want) in (16..40).zip(mx) {
            let got = i32::from(img.get(x, 30).map_or(0, |p| p.a));
            assert!((got - want).abs() <= 2, "x {x}: {got} vs Fireworks MX {want}");
        }
    }

    #[test]
    fn only_effects_that_ignore_neighbouring_pixels_are_scale_free() {
        assert!(Effect::Invert.is_scale_free());
        assert!(!Effect::GaussianBlur { radius: 2.0 }.is_scale_free());
        assert_eq!(
            Effect::GaussianBlur { radius: 2.0 }.scaled(4.0),
            Some(Effect::GaussianBlur { radius: 8.0 })
        );
    }

    fn params(kv: &[(&str, &str)]) -> HashMap<String, String> {
        kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn parses_known_effects() {
        let e = Effect::parse(
            &params(&[("EffectMoaID", GAUSSIAN), ("gaussian_blur_radius", "100")]),
            &HashMap::new(),
        );
        assert_eq!(e, Some(Effect::GaussianBlur { radius: 100.0 }));
        assert_eq!(gaussian_sigma(100.0), gaussian_sigma(70.0));
        assert_eq!(gaussian_sigma(201.0), None);
        // Above 200: the object's rectangle filled opaque with the plain average of its pixels.
        let mut img = RgbaImage::new(4, 1, Rgba::TRANSPARENT);
        img.set(0, 0, Rgba::new(0, 0, 0, 255));
        img.set(1, 0, Rgba::new(200, 100, 50, 255));
        img.set(2, 0, Rgba::new(100, 100, 100, 128));
        Effect::GaussianBlur { radius: 250.0 }.apply_with(&mut img, crate::ColorMath::Classic);
        assert_eq!(img.get(0, 0), Some(Rgba::new(100, 66, 50, 255)));
        assert_eq!(img.get(2, 0), Some(Rgba::new(100, 66, 50, 255)));
        assert_eq!(img.get(3, 0), Some(Rgba::TRANSPARENT));
        // Transparent pixels inside the rectangle count as white (a red circle: (255, 53, 53)).
        let mut img = RgbaImage::new(3, 1, Rgba::TRANSPARENT);
        img.set(0, 0, Rgba::new(255, 0, 0, 255));
        img.set(2, 0, Rgba::new(255, 0, 0, 255));
        Effect::GaussianBlur { radius: 250.0 }.apply_with(&mut img, crate::ColorMath::Classic);
        assert_eq!(img.get(1, 0), Some(Rgba::new(255, 85, 85, 255)));
        let e = Effect::parse(
            &params(&[("EffectMoaID", BEVEL_GLOW), ("BevelType", "0")]),
            &HashMap::new(),
        );
        assert!(matches!(e, Some(Effect::Bevel(_))));
        assert!(Effect::parse(&params(&[("name", "Invert")]), &HashMap::new()).is_some());
    }

    #[test]
    fn shadow_and_glow_add_pixels_outside() {
        let mut img = RgbaImage::new(40, 40, Rgba::TRANSPARENT);
        for y in 15..25 {
            for x in 15..25 {
                img.set(x, y, Rgba::new(255, 0, 0, 255));
            }
        }
        let mut s = img.clone();
        Effect::Shadow {
            color: Rgba::new(0, 0, 0, 165),
            distance: 5.0,
            angle: 315.0,
            softness: 2.0,
            inner: false,
            knock_out: false,
        }
        .apply(&mut s);
        assert!(s.get(26, 26).is_some_and(|p| p.a > 50), "shadow down-right");
        assert_eq!(s.get(20, 20), Some(Rgba::new(255, 0, 0, 255)), "object on top");
        let mut g = img.clone();
        Effect::Glow {
            color: Rgba::WHITE,
            width: 4.0,
            opacity: 1.0,
            softness: 0.0,
            offset: 0.0,
            threshold: 1.0,
            inner: false,
        }
        .apply(&mut g);
        assert!(
            g.get(12, 20)
                .is_some_and(|p| p.a == 255 && p.r == 255 && p.g == 255)
        );
        assert!(
            g.get(10, 20).is_some_and(|p| p.a == 0),
            "width 4 stops at distance 4"
        );
        // Measured corner rounding: diagonal distance 4*sqrt2 = 5.66 is outside a width-4 glow.
        assert!(g.get(11, 11).is_some_and(|p| p.a == 0));
    }

    #[test]
    fn distance_transform_is_euclidean() {
        let mut set = vec![false; 25];
        set[12] = true; // centre of 5x5
        let d = distance_to(&set, 5, 5);
        assert_eq!(d[12], 0.0);
        assert!((d[0] - 8f32.sqrt()).abs() < 1e-4);
        assert!((d[14] - 2.0).abs() < 1e-4);
    }

    /// Fireworks MX renders (oracle_hsl): (input, [hue, sat, light], output).
    #[test]
    fn hue_saturation_matches_fireworks() {
        let cases: [([u8; 3], [f32; 3], [u8; 3]); 8] = [
            ([200, 40, 40], [-172.0, 0.0, 0.0], [40, 175, 199]),
            ([40, 180, 60], [-172.0, 0.0, 0.0], [178, 39, 140]),
            ([30, 60, 200], [45.0, 0.0, 0.0], [121, 30, 199]),
            ([128, 128, 128], [0.0, 50.0, 0.0], [191, 64, 64]),
            ([200, 40, 40], [0.0, 50.0, 0.0], [219, 20, 20]),
            ([200, 40, 40], [0.0, -50.0, 0.0], [160, 80, 80]),
            ([200, 40, 40], [0.0, 0.0, -40.0], [119, 24, 24]),
            ([200, 40, 40], [0.0, 0.0, 40.0], [228, 119, 119]),
        ];
        for (input, [h, s, l], want) in cases {
            let mut img = RgbaImage::new(1, 1, Rgba::new(input[0], input[1], input[2], 255));
            Effect::HueSaturation {
                hue: h,
                saturation: s,
                lightness: l,
                colorize: false,
            }
            .apply(&mut img);
            let p = img.get(0, 0).unwrap();
            let close = [p.r, p.g, p.b].iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 2);
            assert!(close, "{input:?} {h},{s},{l}: got {p:?}, want {want:?}");
        }
    }

    #[test]
    fn hue_shift_rotates_colour() {
        let mut img = RgbaImage::new(1, 1, Rgba::new(255, 0, 0, 255));
        Effect::HueSaturation {
            hue: 120.0,
            saturation: 0.0,
            lightness: 0.0,
            colorize: false,
        }
        .apply(&mut img);
        let p = img.get(0, 0).unwrap();
        assert!(p.g > 250 && p.r < 5, "{p:?}");
    }
}
