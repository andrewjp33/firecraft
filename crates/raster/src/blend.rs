//! Fireworks blend modes, measured against Fireworks MX and CS6 (see
//! docs/behavior/blend-modes.md).
//!
//! CS changed five of MX's modes and kept their numbers. Tint differs over semi-transparent pixels
//! only (see `ignores_base_alpha`). Hue, Saturation, Color and Luminosity
//! are CS6's (the W3C luminosity model); their classic versions are Fireworks MX's, which work in
//! HSV: Hue/Saturation/Color keep the base colour's HSV value; Luminosity sets the HSV value to
//! the blend colour's luma. Tint and its luma weights are Fireworks MX's own (its blend function
//! table: `0x56d9c4`).

// Pixel and geometry math: indices come from image sizes and loop bounds, which
// clippy::indexing_slicing can't see, so it would flag nearly every line.
#![allow(clippy::indexing_slicing)]

use crate::colormath::{self, ColorMath};
use crate::fwhsl;
use crate::image::Rgba;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BlendMode {
    #[default]
    Normal,
    Average,
    Dissolve,
    Darken,
    Multiply,
    ColorBurn,
    InverseColorBurn,
    SoftBurn,
    LinearBurn,
    Lighten,
    Screen,
    ColorDodge,
    InverseColorDodge,
    SoftDodge,
    LinearDodge,
    Overlay,
    SoftLight,
    FuzzyLight,
    HardLight,
    VividLight,
    LinearLight,
    PinLight,
    HardMix,
    Difference,
    Exclusion,
    Negation,
    Hue,
    HueClassic,
    Saturation,
    SaturationClassic,
    Color,
    ColorClassic,
    Luminosity,
    LuminosityClassic,
    Red,
    Green,
    Blue,
    Reflect,
    Glow,
    Freeze,
    Heat,
    Additive,
    Subtractive,
    Subtract,
    Interpolation,
    Stamp,
    Xor,
    Invert,
    Tint,
    TintClassic,
    Erase,
}

impl BlendMode {
    /// Every mode, in the order of Fireworks CS6's list (its Layers panel, 2026-12-24), each
    /// classic one below the mode it is the Fireworks MX version of.
    pub const ALL: [BlendMode; 51] = [
        BlendMode::Normal,
        BlendMode::Average,
        BlendMode::Dissolve,
        BlendMode::Darken,
        BlendMode::Multiply,
        BlendMode::ColorBurn,
        BlendMode::InverseColorBurn,
        BlendMode::SoftBurn,
        BlendMode::LinearBurn,
        BlendMode::Lighten,
        BlendMode::Screen,
        BlendMode::ColorDodge,
        BlendMode::InverseColorDodge,
        BlendMode::SoftDodge,
        BlendMode::LinearDodge,
        BlendMode::Overlay,
        BlendMode::SoftLight,
        BlendMode::FuzzyLight,
        BlendMode::HardLight,
        BlendMode::VividLight,
        BlendMode::LinearLight,
        BlendMode::PinLight,
        BlendMode::HardMix,
        BlendMode::Difference,
        BlendMode::Exclusion,
        BlendMode::Negation,
        BlendMode::Hue,
        BlendMode::HueClassic,
        BlendMode::Saturation,
        BlendMode::SaturationClassic,
        BlendMode::Color,
        BlendMode::ColorClassic,
        BlendMode::Luminosity,
        BlendMode::LuminosityClassic,
        BlendMode::Red,
        BlendMode::Green,
        BlendMode::Blue,
        BlendMode::Reflect,
        BlendMode::Glow,
        BlendMode::Freeze,
        BlendMode::Heat,
        BlendMode::Additive,
        BlendMode::Subtractive,
        BlendMode::Subtract,
        BlendMode::Interpolation,
        BlendMode::Stamp,
        BlendMode::Xor,
        BlendMode::Invert,
        BlendMode::Tint,
        BlendMode::TintClassic,
        BlendMode::Erase,
    ];

    /// Whether a divider comes before this mode in the blend-mode list (Fireworks CS6's groups).
    pub fn starts_group(self) -> bool {
        matches!(
            self,
            BlendMode::Darken
                | BlendMode::Lighten
                | BlendMode::Overlay
                | BlendMode::Difference
                | BlendMode::Hue
                | BlendMode::Reflect
                | BlendMode::Additive
                | BlendMode::Invert
                | BlendMode::Erase
        )
    }

    /// The `BLDi` value Fireworks stores (Normal is stored as an absent tag). A classic mode has
    /// the value of the mode it is a version of: Fireworks MX and CS6 store the same number and
    /// each draws it its own way.
    pub fn fw_code(self) -> i64 {
        match self {
            BlendMode::Normal => 0,
            BlendMode::Average => 30,
            BlendMode::Dissolve => 7,
            BlendMode::Darken => 9,
            BlendMode::Multiply => 2,
            BlendMode::ColorBurn => 37,
            BlendMode::InverseColorBurn => 39,
            BlendMode::SoftBurn => 41,
            BlendMode::LinearBurn => 8,
            BlendMode::Lighten => 10,
            BlendMode::Screen => 5,
            BlendMode::ColorDodge => 36,
            BlendMode::InverseColorDodge => 38,
            BlendMode::SoftDodge => 40,
            BlendMode::LinearDodge => 18,
            BlendMode::Overlay => 4,
            BlendMode::SoftLight => 34,
            BlendMode::FuzzyLight => 35,
            BlendMode::HardLight => 33,
            BlendMode::VividLight => 19,
            BlendMode::LinearLight => 20,
            BlendMode::PinLight => 21,
            BlendMode::HardMix => 22,
            BlendMode::Difference => 3,
            BlendMode::Exclusion => 32,
            BlendMode::Negation => 31,
            BlendMode::Hue | BlendMode::HueClassic => 11,
            BlendMode::Saturation | BlendMode::SaturationClassic => 12,
            BlendMode::Color | BlendMode::ColorClassic => 13,
            BlendMode::Luminosity | BlendMode::LuminosityClassic => 14,
            BlendMode::Red => 51,
            BlendMode::Green => 52,
            BlendMode::Blue => 53,
            BlendMode::Reflect => 42,
            BlendMode::Glow => 43,
            BlendMode::Freeze => 44,
            BlendMode::Heat => 45,
            BlendMode::Additive => 46,
            BlendMode::Subtractive => 47,
            BlendMode::Subtract => 54,
            BlendMode::Interpolation => 48,
            BlendMode::Stamp => 49,
            BlendMode::Xor => 50,
            BlendMode::Invert => 17,
            BlendMode::Tint | BlendMode::TintClassic => 29,
            BlendMode::Erase => 25,
        }
    }

    /// From a `BLDi` value, as Fireworks CS6 draws it (see [`classic`](Self::classic) for
    /// Fireworks MX's); unknown values fall back to Normal.
    pub fn from_fw_code(v: i64) -> Self {
        Self::ALL
            .into_iter()
            .find(|m| m.fw_code() == v && !m.is_classic())
            .unwrap_or_default()
    }

    /// The mode as Fireworks MX draws it: the classic version of the five that CS changed, any
    /// other mode itself.
    pub fn classic(self) -> Self {
        match self {
            BlendMode::Hue => BlendMode::HueClassic,
            BlendMode::Saturation => BlendMode::SaturationClassic,
            BlendMode::Color => BlendMode::ColorClassic,
            BlendMode::Luminosity => BlendMode::LuminosityClassic,
            BlendMode::Tint => BlendMode::TintClassic,
            m => m,
        }
    }

    /// Whether this is Fireworks MX's version of a mode CS changed.
    pub fn is_classic(self) -> bool {
        matches!(
            self,
            BlendMode::HueClassic
                | BlendMode::SaturationClassic
                | BlendMode::ColorClassic
                | BlendMode::LuminosityClassic
                | BlendMode::TintClassic
        )
    }

    /// Whether the stored number alone doesn't say which mode this is (Fireworks MX and CS6 draw
    /// it differently).
    pub fn has_two_versions(self) -> bool {
        self.is_classic() || self.classic() != self
    }

    /// Whether the blended color is drawn as it is where the base is faint, instead of letting
    /// the blend color show there: Invert, and Fireworks MX's Tint (measured, every pixel exact).
    /// That is all CS changed about Tint.
    fn ignores_base_alpha(self) -> bool {
        matches!(self, BlendMode::Invert | BlendMode::TintClassic)
    }

    /// The mode as FireCraft writes it in its settings and an effect's parameters: the number
    /// files have, with a "c" after it for a classic mode.
    pub fn key(self) -> String {
        format!("{}{}", self.fw_code(), if self.is_classic() { "c" } else { "" })
    }

    /// From [`key`](Self::key); an unknown number is Normal, `None` if it isn't a number.
    pub fn from_key(key: &str) -> Option<Self> {
        let key = key.trim();
        let number = key.strip_suffix('c');
        let mode = Self::from_fw_code(number.unwrap_or(key).parse::<f64>().ok()? as i64);
        Some(if number.is_some() { mode.classic() } else { mode })
    }

    /// Name as shown in the Property inspector.
    pub fn label(self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Average => "Average",
            BlendMode::Dissolve => "Dissolve",
            BlendMode::Darken => "Darken",
            BlendMode::Multiply => "Multiply",
            BlendMode::ColorBurn => "Color Burn",
            BlendMode::InverseColorBurn => "Inverse Color Burn",
            BlendMode::SoftBurn => "Soft Burn",
            BlendMode::LinearBurn => "Linear Burn",
            BlendMode::Lighten => "Lighten",
            BlendMode::Screen => "Screen",
            BlendMode::ColorDodge => "Color Dodge",
            BlendMode::InverseColorDodge => "Inverse Color Dodge",
            BlendMode::SoftDodge => "Soft Dodge",
            BlendMode::LinearDodge => "Linear Dodge",
            BlendMode::Overlay => "Overlay",
            BlendMode::SoftLight => "Soft Light",
            BlendMode::FuzzyLight => "Fuzzy Light",
            BlendMode::HardLight => "Hard Light",
            BlendMode::VividLight => "Vivid Light",
            BlendMode::LinearLight => "Linear Light",
            BlendMode::PinLight => "Pin Light",
            BlendMode::HardMix => "Hard Mix",
            BlendMode::Difference => "Difference",
            BlendMode::Exclusion => "Exclusion",
            BlendMode::Negation => "Negation",
            BlendMode::Hue => "Hue",
            BlendMode::HueClassic => "Hue (classic)",
            BlendMode::Saturation => "Saturation",
            BlendMode::SaturationClassic => "Saturation (classic)",
            BlendMode::Color => "Color",
            BlendMode::ColorClassic => "Color (classic)",
            BlendMode::Luminosity => "Luminosity",
            BlendMode::LuminosityClassic => "Luminosity (classic)",
            BlendMode::Red => "Red",
            BlendMode::Green => "Green",
            BlendMode::Blue => "Blue",
            BlendMode::Reflect => "Reflect",
            BlendMode::Glow => "Glow",
            BlendMode::Freeze => "Freeze",
            BlendMode::Heat => "Heat",
            BlendMode::Additive => "Additive",
            BlendMode::Subtractive => "Subtractive",
            BlendMode::Subtract => "Subtract",
            BlendMode::Interpolation => "Interpolation",
            BlendMode::Stamp => "Stamp",
            BlendMode::Xor => "XOR",
            BlendMode::Invert => "Invert",
            BlendMode::Tint => "Tint",
            BlendMode::TintClassic => "Tint (classic)",
            BlendMode::Erase => "Erase",
        }
    }

    /// Composite `top` (straight alpha) onto `base` with extra `opacity` (0..=255), bit-exact
    /// Fireworks MX.
    pub fn composite(self, base: Rgba, top: Rgba, opacity: u8) -> Rgba {
        self.composite_with(base, top, opacity, ColorMath::Classic)
    }

    /// [`composite`](Self::composite) with a choice of colour-math precision. Dissolve needs to
    /// know where the pixel is (see [`dissolve_shows`]): here it is Normal.
    pub fn composite_with(self, base: Rgba, top: Rgba, opacity: u8, math: ColorMath) -> Rgba {
        let sa = top.a as f64 * opacity as f64 / (255.0 * 255.0);
        if sa <= 0.0 {
            return base;
        }
        if matches!(self, BlendMode::Normal | BlendMode::Dissolve) {
            return match math {
                ColorMath::Classic => base.over(top, opacity),
                ColorMath::Precise => base.over_precise(top, opacity),
            };
        }
        if self == BlendMode::Erase {
            let a = (base.a as f64 * (1.0 - sa)).round() as u8;
            return if a == 0 {
                Rgba::TRANSPARENT
            } else {
                Rgba { a, ..base }
            };
        }
        let ba = base.a as f64 / 255.0;
        // Invert turns over what lies beneath, as strongly as that is there, and adds nothing of
        // its own (measured in Fireworks MX and CS6 on every pair of alphas).
        let sa = if self == BlendMode::Invert { sa * ba } else { sa };
        let cb = [base.r as f64, base.g as f64, base.b as f64];
        let cs = [top.r as f64, top.g as f64, top.b as f64];
        if math == ColorMath::Classic {
            return base.over(self.blended(base, top, math), opacity);
        }
        let mixed = self.mix_precise(cb, cs);
        // W3C compositing: where the base is transparent the source shows unblended.
        let out_a = sa + ba * (1.0 - sa);
        if out_a <= 0.0 {
            return Rgba::TRANSPARENT;
        }
        let ch = |i: usize| {
            let src = if self.ignores_base_alpha() { mixed[i] } else { (1.0 - ba) * cs[i] + ba * mixed[i] };
            ((src * sa + cb[i] * ba * (1.0 - sa)) / out_a)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Rgba::new(ch(0), ch(1), ch(2), (out_a * 255.0).round() as u8)
    }

    /// What this mode makes of `top` over `base`: the pixel that, laid over `base` as with Normal
    /// (at the same opacity), gives the mode's result. Every mode but Erase and Dissolve is that.
    pub fn blended(self, base: Rgba, top: Rgba, math: ColorMath) -> Rgba {
        if matches!(self, BlendMode::Normal | BlendMode::Dissolve | BlendMode::Erase) {
            return top;
        }
        let cb = [base.r as f64, base.g as f64, base.b as f64];
        let cs = [top.r as f64, top.g as f64, top.b as f64];
        let a = if self == BlendMode::Invert { crate::image::div255(u32::from(top.a) * u32::from(base.a)) as u8 } else { top.a };
        // Where the base is faint the source shows unblended.
        if math == ColorMath::Precise {
            let mixed = self.mix_precise(cb, cs);
            let strength = if self.ignores_base_alpha() { 1.0 } else { f64::from(base.a) / 255.0 };
            let c = |i: usize| (cs[i] * (1.0 - strength) + mixed[i] * strength).round().clamp(0.0, 255.0) as u8;
            return Rgba::new(c(0), c(1), c(2), a);
        }
        // In bytes, as Fireworks MX and CS6 (measured on semi-transparent pixels, 0.1% differ by 1).
        let mixed = self.mix(cb, cs).map(|v| v.round().clamp(0.0, 255.0) as u8);
        let strength = if self.ignores_base_alpha() { 255 } else { u32::from(base.a) };
        let c = |i: usize, s: u8| crate::image::div255(u32::from(s) * (255 - strength) + u32::from(mixed[i]) * strength) as u8;
        Rgba::new(c(0, top.r), c(1, top.g), c(2, top.b), a)
    }

    /// [`composite_with`](Self::composite_with) for the pixel at canvas (`x`, `y`).
    pub fn composite_at(self, base: Rgba, top: Rgba, opacity: u8, math: ColorMath, (x, y): (i64, i64)) -> Rgba {
        if self != BlendMode::Dissolve {
            self.composite_with(base, top, opacity, math)
        } else if dissolve_shows(x, y, top.a, opacity) {
            base.over(top, 255)
        } else {
            base
        }
    }

    /// The blend function B(base, blend) on opaque colours (0..=255 per channel).
    fn mix(self, b: [f64; 3], s: [f64; 3]) -> [f64; 3] {
        let per = |f: fn(f64, f64) -> f64| [f(b[0], s[0]), f(b[1], s[1]), f(b[2], s[2])];
        match self {
            BlendMode::Normal | BlendMode::Dissolve | BlendMode::Erase => s,
            BlendMode::Multiply => per(|b, s| b * s / 255.0),
            BlendMode::Screen => per(|b, s| 255.0 - (255.0 - b) * (255.0 - s) / 255.0),
            BlendMode::Darken => per(f64::min),
            BlendMode::Lighten => per(f64::max),
            BlendMode::Difference => per(|b, s| (b - s).abs()),
            BlendMode::Invert => per(|b, _| 255.0 - b),
            BlendMode::HueClassic => {
                // Bit-exact: the blend colour's hue with the base's lightness and saturation, in
                // Fireworks' byte HSL (blend function 0x56d270).
                let (bb, ss) = (byte(b), byte(s));
                let (sh, _, _) = fwhsl::to_hsl(ss[0], ss[1], ss[2]);
                let (_, bl, bs) = fwhsl::to_hsl(bb[0], bb[1], bb[2]);
                rgb(fwhsl::from_hsl(sh, bl, bs))
            }
            // Bit-exact: Fireworks' integer HSV (fwhsl::to_hsv / from_hsv).
            BlendMode::SaturationClassic => {
                let (bh, bs, bv) = hsv(b);
                let (_, ss, _) = hsv(s);
                // A grey base has no hue to saturate: unchanged.
                if bs == 0 {
                    b
                } else {
                    rgb(fwhsl::from_hsv(bh, ss, bv))
                }
            }
            BlendMode::ColorClassic => {
                let (_, _, bv) = hsv(b);
                let (sh, ss, _) = hsv(s);
                rgb(fwhsl::from_hsv(sh, ss, bv))
            }
            BlendMode::LuminosityClassic => {
                let (bh, bs, _) = hsv(b);
                rgb(fwhsl::from_hsv(bh, bs, luma(s).clamp(0, 255) as u8))
            }
            BlendMode::Hue => set_lum(set_sat(s, sat(b)), cs_luma(b)),
            BlendMode::Saturation => set_lum(set_sat(b, sat(s)), cs_luma(b)),
            BlendMode::Color => set_lum(s, cs_luma(b)),
            BlendMode::Luminosity => set_lum(b, cs_luma(s)),
            BlendMode::Red => [s[0], b[1], b[2]],
            BlendMode::Green => [b[0], s[1], b[2]],
            BlendMode::Blue => [b[0], b[1], s[2]],
            BlendMode::Tint | BlendMode::TintClassic => {
                // Fireworks MX (blend function at 0x56d6b0): move the base towards the blend colour
                // by how dark the base is, in integer arithmetic with /255 rounding.
                let k = 255 - luma(b);
                let ch = |b: f64, s: f64| -> f64 {
                    let v = (s as i32 - b as i32) * k + b as i32 * 255 + 0x80;
                    (((v >> 8) + v) >> 8) as f64
                };
                [ch(b[0], s[0]), ch(b[1], s[1]), ch(b[2], s[2])]
            }
            // Fireworks CS's other modes: bit-exact, one channel at a time in whole numbers.
            _ => {
                let (b, s) = (byte(b), byte(s));
                [0, 1, 2].map(|i| f64::from(self.cs_channel(b[i].into(), s[i].into()).clamp(0, 255)))
            }
        }
    }

    /// One channel of a mode only Fireworks CS has, in its whole-number arithmetic (measured on
    /// all 65,536 pairs of values). The result may lie outside 0..=255.
    fn cs_channel(self, b: i32, s: i32) -> i32 {
        // `n / d` in 0..=255; a zero divisor counts as full.
        let part = |n: i32, d: i32| if d == 0 { 255 } else { (n / d).min(255) };
        let dodge = |b: i32, s: i32| part(b << 8, 255 - s);
        let burn = |b: i32, s: i32| 255 - part((255 - b) << 8, s);
        let reflect = |b: i32, s: i32| part(b * b, 255 - s);
        let freeze = |b: i32, s: i32| 255 - part((255 - b) * (255 - b), s);
        let soft_dodge = |b: i32, s: i32| {
            if b + s < 256 {
                part(b << 7, 255 - s)
            } else {
                255 - part((255 - s) << 7, b)
            }
        };
        let (bf, sf) = (f64::from(b) / 255.0, f64::from(s) / 255.0);
        match self {
            BlendMode::Average => (b + s) >> 1,
            BlendMode::ColorBurn => burn(b, s),
            BlendMode::InverseColorBurn => burn(s, b),
            BlendMode::SoftBurn => soft_dodge(s, b),
            BlendMode::LinearBurn => b + s - 255,
            BlendMode::ColorDodge => dodge(b, s),
            BlendMode::InverseColorDodge => dodge(s, b),
            BlendMode::SoftDodge => soft_dodge(b, s),
            BlendMode::LinearDodge | BlendMode::Additive => b + s,
            // The rounded Multiply or Screen, doubled.
            BlendMode::Overlay if b < 128 => 2 * div255(b * s),
            BlendMode::Overlay => 255 - 2 * div255((255 - b) * (255 - s)),
            BlendMode::SoftLight => (soft_light(bf, sf) * 255.0) as i32,
            BlendMode::FuzzyLight => (fuzzy_light(bf, sf) * 255.0) as i32,
            BlendMode::HardLight if s < 128 => (b * s) >> 7,
            BlendMode::HardLight => 255 - (((255 - b) * (255 - s)) >> 7),
            // CS6 gives 128 whatever the base for exactly half.
            BlendMode::VividLight if s == 128 => 128,
            BlendMode::VividLight if s < 128 => burn(b, 2 * s),
            BlendMode::VividLight => dodge(b, 2 * s - 255),
            BlendMode::LinearLight => b + 2 * s - 255,
            BlendMode::PinLight if s < 128 => b.min(2 * s),
            BlendMode::PinLight => b.max(2 * (s - 128)),
            BlendMode::HardMix if b + s < 255 => 0,
            BlendMode::HardMix => 255,
            BlendMode::Exclusion => b + s - ((b * s) >> 7),
            BlendMode::Negation => 255 - (255 - b - s).abs(),
            BlendMode::Reflect => reflect(b, s),
            BlendMode::Glow => reflect(s, b),
            BlendMode::Freeze => freeze(b, s),
            BlendMode::Heat => freeze(s, b),
            BlendMode::Subtractive => b + s - 256,
            BlendMode::Subtract => b - s,
            BlendMode::Interpolation => {
                let half = |v: f64| (64.0 - 64.0 * (std::f64::consts::PI * v).cos()).round() as i32;
                half(bf) + half(sf)
            }
            BlendMode::Stamp => b + 2 * s - 256,
            BlendMode::Xor => b ^ s,
            // Handled by `mix`.
            _ => s,
        }
    }

    /// [`cs_channel`](Self::cs_channel)'s models in double precision on 0..=1. `None`: a mode
    /// that is exact in whole numbers, or not one of them.
    fn cs_channel_precise(self, b: f64, s: f64) -> Option<f64> {
        let part = |n: f64, d: f64| if d <= 0.0 { 1.0 } else { (n / d).min(1.0) };
        let dodge = |b: f64, s: f64| part(b, 1.0 - s);
        let burn = |b: f64, s: f64| 1.0 - part(1.0 - b, s);
        let reflect = |b: f64, s: f64| part(b * b, 1.0 - s);
        let freeze = |b: f64, s: f64| 1.0 - part((1.0 - b) * (1.0 - b), s);
        let soft_dodge = |b: f64, s: f64| {
            if b + s <= 1.0 {
                part(b / 2.0, 1.0 - s)
            } else {
                1.0 - part((1.0 - s) / 2.0, b)
            }
        };
        let hard = |b: f64, s: f64| {
            if s < 0.5 {
                2.0 * b * s
            } else {
                1.0 - 2.0 * (1.0 - b) * (1.0 - s)
            }
        };
        Some(match self {
            BlendMode::Average => (b + s) / 2.0,
            BlendMode::ColorBurn => burn(b, s),
            BlendMode::InverseColorBurn => burn(s, b),
            BlendMode::SoftBurn => soft_dodge(s, b),
            BlendMode::ColorDodge => dodge(b, s),
            BlendMode::InverseColorDodge => dodge(s, b),
            BlendMode::SoftDodge => soft_dodge(b, s),
            BlendMode::Overlay => hard(s, b),
            BlendMode::HardLight => hard(b, s),
            BlendMode::SoftLight => soft_light(b, s),
            BlendMode::FuzzyLight => fuzzy_light(b, s),
            BlendMode::VividLight if s < 0.5 => burn(b, 2.0 * s),
            BlendMode::VividLight => dodge(b, 2.0 * s - 1.0),
            BlendMode::PinLight if s < 0.5 => b.min(2.0 * s),
            BlendMode::PinLight => b.max(2.0 * s - 1.0),
            BlendMode::Exclusion => b + s - 2.0 * b * s,
            BlendMode::Reflect => reflect(b, s),
            BlendMode::Glow => reflect(s, b),
            BlendMode::Freeze => freeze(b, s),
            BlendMode::Heat => freeze(s, b),
            BlendMode::Interpolation => {
                let half = |v: f64| (1.0 - (std::f64::consts::PI * v).cos()) / 4.0;
                half(b) + half(s)
            }
            _ => return None,
        })
    }

    /// The blend function B(base, source) in double precision, unrounded.
    pub(crate) fn blend_precise(self, b: [f64; 3], s: [f64; 3]) -> [f64; 3] {
        self.mix_precise(b, s)
    }

    /// The same blend functions in double precision (no byte quantization in between).
    fn mix_precise(self, b: [f64; 3], s: [f64; 3]) -> [f64; 3] {
        match self {
            BlendMode::HueClassic => {
                let (sh, _, _) = colormath::to_hsl(s);
                let (_, bs, bl) = colormath::to_hsl(b);
                colormath::from_hsl(sh, bs, bl)
            }
            BlendMode::SaturationClassic => {
                let (bh, bs, bv) = colormath::to_hsv(b);
                let (_, ss, _) = colormath::to_hsv(s);
                if bs <= 0.0 {
                    b
                } else {
                    colormath::from_hsv(bh, ss, bv)
                }
            }
            BlendMode::ColorClassic => {
                let (_, _, bv) = colormath::to_hsv(b);
                let (sh, ss, _) = colormath::to_hsv(s);
                colormath::from_hsv(sh, ss, bv)
            }
            BlendMode::LuminosityClassic => {
                let (bh, bs, _) = colormath::to_hsv(b);
                colormath::from_hsv(bh, bs, colormath::luma(s))
            }
            BlendMode::Tint | BlendMode::TintClassic => {
                let k = (255.0 - colormath::luma(b)) / 255.0;
                [0, 1, 2].map(|i| b[i] + (s[i] - b[i]) * k)
            }
            BlendMode::Hue => set_lum_precise(set_sat_precise(s, sat(b)), cs_luma_precise(b)),
            BlendMode::Saturation => set_lum_precise(set_sat_precise(b, sat(s)), cs_luma_precise(b)),
            BlendMode::Color => set_lum_precise(s, cs_luma_precise(b)),
            BlendMode::Luminosity => set_lum_precise(b, cs_luma_precise(s)),
            _ => {
                let ch = |i: usize| self.cs_channel_precise(b[i] / 255.0, s[i] / 255.0);
                match (ch(0), ch(1), ch(2)) {
                    (Some(r), Some(g), Some(b)) => [r, g, b].map(|v| v.clamp(0.0, 1.0) * 255.0),
                    // The rest are already exact.
                    _ => self.mix(b, s),
                }
            }
        }
    }
}

/// Fireworks' luma: Rec. 709 weights 0.2125/0.7154/0.0721 scaled by 512 (109/366/37), computed
/// once at startup in Fireworks MX and shared by the blend functions.
fn luma(c: [f64; 3]) -> i32 {
    (c[0] as i32 * 109 + c[1] as i32 * 366 + c[2] as i32 * 37) >> 9
}

/// `v / 255` rounded to the nearest whole number.
fn div255(v: i32) -> i32 {
    (v + 127) / 255
}

/// Soft Light on 0..=1.
fn soft_light(b: f64, s: f64) -> f64 {
    if s < 0.5 {
        fuzzy_light(b, s)
    } else {
        2.0 * b * (1.0 - s) + b.sqrt() * (2.0 * s - 1.0)
    }
}

/// Fuzzy Light on 0..=1: Soft Light's darkening half for every blend value.
fn fuzzy_light(b: f64, s: f64) -> f64 {
    2.0 * b * s + b * b * (1.0 - 2.0 * s)
}

/// Fireworks CS's luma for the colour modes: Rec. 601 weights in 14-bit fixed point, rounded.
fn cs_luma(c: [f64; 3]) -> f64 {
    let [r, g, b] = c.map(|v| v.round() as i64);
    ((4915 * r + 9667 * g + 1802 * b + 8192) >> 14) as f64
}

fn cs_luma_precise(c: [f64; 3]) -> f64 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn min_max(c: [f64; 3]) -> (f64, f64) {
    (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]))
}

/// The spread of a colour's channels.
fn sat(c: [f64; 3]) -> f64 {
    let (lo, hi) = min_max(c);
    hi - lo
}

/// `c` with its channels spread over 0..=`s`; `round` is applied to each.
fn spread(c: [f64; 3], s: f64, round: fn(f64) -> f64) -> [f64; 3] {
    let (lo, hi) = min_max(c);
    if hi <= lo {
        return [0.0; 3];
    }
    c.map(|v| round((v - lo) * s / (hi - lo)))
}

/// `c` moved to luma `target`, then pulled towards its luma where it leaves 0..=255.
fn move_lum(c: [f64; 3], target: f64, luma: fn([f64; 3]) -> f64, round: fn(f64) -> f64) -> [f64; 3] {
    let d = target - luma(c);
    let c = c.map(|v| v + d);
    let l = luma(c);
    let (lo, hi) = min_max(c);
    let mut out = c;
    if lo < 0.0 && l > lo {
        out = out.map(|v| l + round((v - l) * l / (l - lo)));
    }
    if hi > 255.0 && hi > l {
        out = out.map(|v| l + round((v - l) * (255.0 - l) / (hi - l)));
    }
    out.map(|v| v.clamp(0.0, 255.0))
}

/// How Fireworks CS rounds in the colour modes: a half added, then cut towards zero. Below zero
/// that is one more than rounding gives, so a channel pulled up to black ends at 1.
fn cs_round(v: f64) -> f64 {
    (v + 0.5).trunc()
}

fn set_sat(c: [f64; 3], s: f64) -> [f64; 3] {
    spread(c, s, cs_round)
}

fn set_lum(c: [f64; 3], l: f64) -> [f64; 3] {
    move_lum(c, l, cs_luma, cs_round)
}

fn set_sat_precise(c: [f64; 3], s: f64) -> [f64; 3] {
    spread(c, s, |v| v)
}

fn set_lum_precise(c: [f64; 3], l: f64) -> [f64; 3] {
    move_lum(c, l, cs_luma_precise, |v| v)
}

/// Whether Dissolve shows a pixel of alpha `a` at canvas (`x`, `y`): by chance, as often as the
/// alpha and the object's opacity say; a pixel that shows is drawn with its own alpha. Fireworks
/// CS6 draws new chances at every redraw; FireCraft's belong to the place on the canvas, so the
/// picture holds still and every save and export is the same.
pub fn dissolve_shows(x: i64, y: i64, a: u8, opacity: u8) -> bool {
    let mut h = (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (y as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    // 0..65025 (255 x 255) against alpha x opacity: full strength always shows.
    (h >> 32) % 65025 < u64::from(a) * u64::from(opacity)
}

fn byte(c: [f64; 3]) -> [u8; 3] {
    c.map(|v| v.round().clamp(0.0, 255.0) as u8)
}

fn hsv(c: [f64; 3]) -> (u8, u8, u8) {
    let [r, g, b] = byte(c);
    fwhsl::to_hsv(r, g, b)
}

fn rgb(c: [u8; 3]) -> [f64; 3] {
    c.map(f64::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(r: u8, g: u8, b: u8) -> Rgba {
        Rgba::new(r, g, b, 255)
    }

    // Values measured in Fireworks MX (docs/behavior/blend-modes.md).
    #[test]
    fn matches_fireworks_measurements() {
        let cases = [
            (
                BlendMode::Multiply,
                op(128, 128, 128),
                op(100, 200, 150),
                op(50, 100, 75),
            ),
            (BlendMode::Screen, op(200, 40, 40), op(255, 0, 0), op(255, 40, 40)),
            (
                BlendMode::Difference,
                op(128, 128, 128),
                op(100, 200, 150),
                op(28, 72, 22),
            ),
            (
                BlendMode::ColorClassic,
                op(128, 128, 128),
                op(100, 200, 150),
                op(64, 128, 96),
            ),
            (
                BlendMode::SaturationClassic,
                op(40, 180, 60),
                op(255, 0, 0),
                op(0, 180, 26),
            ),
            (
                BlendMode::SaturationClassic,
                op(128, 128, 128),
                op(255, 0, 0),
                op(128, 128, 128),
            ),
            (
                BlendMode::LuminosityClassic,
                op(200, 40, 40),
                op(255, 0, 0),
                op(54, 10, 10),
            ),
            (
                BlendMode::LuminosityClassic,
                op(128, 128, 128),
                op(240, 120, 20),
                op(138, 138, 138),
            ),
            (BlendMode::Invert, op(200, 40, 40), op(1, 2, 3), op(55, 215, 215)),
        ];
        for (mode, base, top, want) in cases {
            let got = mode.composite(base, top, 255);
            let close = |a: u8, b: u8| a.abs_diff(b) <= 1;
            assert!(
                close(got.r, want.r) && close(got.g, want.g) && close(got.b, want.b),
                "{mode:?}: {got:?} vs {want:?}"
            );
        }
        // Hue: bit-exact (byte HSL).
        assert_eq!(
            BlendMode::HueClassic.composite(op(40, 180, 60), op(255, 0, 0), 255),
            op(178, 39, 39)
        );
        assert_eq!(
            BlendMode::Erase.composite(op(1, 2, 3), op(9, 9, 9), 255),
            Rgba::TRANSPARENT
        );
        // Tint: exact (Fireworks MX's formula, values measured in Fireworks MX).
        for (base, top, want) in [
            (op(200, 40, 40), op(255, 0, 0), op(239, 12, 12)),
            (op(40, 180, 60), op(255, 0, 0), op(136, 100, 33)),
            (op(250, 250, 250), op(255, 0, 0), op(250, 245, 245)),
            (op(220, 200, 40), op(60, 60, 60), op(180, 165, 45)),
        ] {
            assert_eq!(BlendMode::Tint.composite(base, top, 255), want);
        }
    }

    #[test]
    fn codes_round_trip() {
        for m in BlendMode::ALL {
            let back = BlendMode::from_fw_code(m.fw_code());
            assert_eq!(if m.is_classic() { back.classic() } else { back }, m);
        }
        assert_eq!(BlendMode::from_fw_code(13), BlendMode::Color);
        assert_eq!(BlendMode::from_fw_code(999), BlendMode::Normal);
        for m in BlendMode::ALL {
            assert_eq!(BlendMode::from_key(&m.key()), Some(m));
        }
    }

    /// Values Fireworks CS6 gives for its own modes (probes/cs6_blend, 2026-12-24).
    #[test]
    fn matches_fireworks_cs6_measurements() {
        let grey = |v: u8| op(v, v, v);
        for (mode, base, top, want) in [
            (BlendMode::ColorBurn, 254, 2, 127),
            (BlendMode::ColorDodge, 127, 1, 128),
            (BlendMode::InverseColorDodge, 127, 1, 2),
            (BlendMode::Overlay, 64, 2, 2),
            (BlendMode::Overlay, 128, 1, 1),
            (BlendMode::SoftLight, 19, 254, 69),
            (BlendMode::FuzzyLight, 16, 255, 30),
            (BlendMode::HardLight, 243, 69, 130),
            (BlendMode::VividLight, 0, 128, 128),
            (BlendMode::VividLight, 75, 129, 76),
            (BlendMode::Exclusion, 246, 205, 58),
            (BlendMode::Freeze, 222, 5, 38),
            (BlendMode::Heat, 232, 12, 1),
            (BlendMode::Interpolation, 245, 72, 152),
            (BlendMode::Subtractive, 255, 1, 0),
            (BlendMode::Subtract, 255, 200, 55),
        ] {
            assert_eq!(mode.composite(grey(base), grey(top), 255), grey(want), "{mode:?} {base} {top}");
        }
        for (mode, base, top, want) in [
            (BlendMode::Color, op(201, 79, 37), op(243, 140, 200), op(177, 74, 134)),
            (BlendMode::Color, op(39, 68, 94), op(246, 156, 31), op(97, 57, 1)),
            (BlendMode::Color, op(35, 121, 223), op(34, 15, 225), op(99, 83, 255)),
            (BlendMode::Luminosity, op(213, 186, 22), op(49, 26, 180), op(62, 53, 1)),
            (BlendMode::Hue, op(201, 243, 101), op(81, 200, 204), op(133, 251, 255)),
            (BlendMode::Saturation, op(37, 168, 148), op(248, 154, 91), op(20, 177, 153)),
        ] {
            assert_eq!(mode.composite(base, top, 255), want, "{mode:?} {base:?} {top:?}");
        }
        // White stays white under CS6's Color and takes the color under Fireworks MX's.
        let white = op(255, 255, 255);
        let orange = op(224, 96, 16);
        assert_eq!(BlendMode::Color.composite(white, orange, 255), white);
        assert_ne!(BlendMode::ColorClassic.composite(white, orange, 255), white);
    }

    #[test]
    fn high_precision_follows_the_same_models() {
        // Not 128: CS6's Vivid Light is a flat 128 there, which high precision doesn't copy.
        let values = [0u8, 1, 40, 100, 126, 129, 200, 254, 255];
        for mode in BlendMode::ALL {
            if mode.is_classic() {
                continue;
            }
            for b in values {
                for s in values {
                    let (base, top) = (op(b, 255 - b, 90), op(s, 60, 255 - s));
                    let classic = mode.composite_with(base, top, 255, ColorMath::Classic);
                    let precise = mode.composite_with(base, top, 255, ColorMath::Precise);
                    let far = [(classic.r, precise.r), (classic.g, precise.g), (classic.b, precise.b)]
                        .into_iter()
                        .map(|(a, b)| a.abs_diff(b))
                        .max();
                    // Near its middle Vivid Light divides by small numbers.
                    assert!(far <= Some(8), "{mode:?} {base:?} {top:?}: {classic:?} {precise:?}");
                }
            }
        }
    }

    #[test]
    fn dissolve_shows_as_many_pixels_as_the_opacity_says_and_keeps_its_pattern() {
        use crate::RgbaImage;
        let ink = RgbaImage::new(100, 100, Rgba::new(255, 0, 0, 255));
        let canvas = RgbaImage::new(100, 100, op(255, 255, 255));
        let draw = |opacity| {
            let mut out = canvas.clone();
            out.draw_blend_with(&ink, 0, 0, opacity, BlendMode::Dissolve, ColorMath::Classic);
            out
        };
        assert!(draw(255).pixels().iter().all(|p| *p == op(255, 0, 0)));
        let half = draw(128);
        let shown = half.pixels().iter().filter(|p| **p == op(255, 0, 0)).count();
        assert!((4700..5300).contains(&shown), "{shown}");
        assert!(half.pixels().iter().all(|p| [op(255, 0, 0), op(255, 255, 255)].contains(p)));
        // A part of the canvas drawn alone has the same pixels.
        let mut part = RgbaImage::new(30, 30, op(255, 255, 255));
        part.draw_blend_at(&ink, (0, 0), (40, 50), 128, BlendMode::Dissolve, ColorMath::Classic);
        assert!((0..30).all(|y| (0..30).all(|x| part.get(x, y) == half.get(x + 40, y + 50))));
    }

    #[test]
    fn invert_adds_nothing_over_transparency() {
        let top = |a| Rgba::new(173, 10, 149, a);
        let got = BlendMode::Invert.composite(Rgba::TRANSPARENT, top(200), 255);
        assert_eq!(got.a, 0);
        let got = BlendMode::Invert.composite(Rgba::new(113, 135, 210, 60), top(184), 255);
        assert_eq!(got.a, 93);
    }

    #[test]
    fn transparent_base_shows_source() {
        let got = BlendMode::Multiply.composite(Rgba::TRANSPARENT, op(10, 20, 30), 255);
        assert_eq!(got, op(10, 20, 30));
    }
}
