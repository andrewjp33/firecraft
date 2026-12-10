//! Fireworks CS's "Photoshop Live Effects" (`EffectMoaID` {8eeadf50-9efe-11da-a7460800200c9a66}),
//! shown in FireCraft as "PS Live Effects": one Live Effect holding up to ten layer-style
//! sub-effects, each stored as an `&`-separated record under its layer-style name (`dropShadow`,
//! `innerShadow`, `outerGlow`, `innerGlow`, `bevelEmboss`, `satin`, `solidFill`, `gradientFill`,
//! `patternFill`, `stroke`).
//!
//! Started from FirePixel's port (`fp-effects/src/photoshop.rs`, `ps_relief.rs`); what was
//! re-measured against Fireworks CS6 is in docs/behavior/ps-live-effects.md. Records are kept as
//! their tokens, so editing one field rewrites only that field and unknown trailing data survives.

// Pixel math: indices come from the buffer size and loop bounds.
#![allow(clippy::indexing_slicing)]

use std::collections::HashMap;

use crate::ColorMath;
use crate::image::{Rgba, RgbaImage};

/// The effect's `EffectMoaID`.
pub const MOA: &str = "{8eeadf50-9efe-11da-a7460800200c9a66}";

/// The sub-effects in the order Fireworks CS6 writes them into a new effect.
pub const NAMES: [&str; 10] = [
    "dropShadow",
    "innerShadow",
    "outerGlow",
    "innerGlow",
    "bevelEmboss",
    "satin",
    "solidFill",
    "gradientFill",
    "patternFill",
    "stroke",
];

/// How a field's text is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldType {
    /// `1` / `0`.
    Bool,
    Num,
    /// A keyword (`multiply`, `softMatte`...).
    Str,
    /// `RGBColor;r;g;b` (or another colour class).
    Color,
    /// A contour curve: `count$$x;y;corner$...`.
    Contour,
    /// A gradient: `name,customStops,...`.
    Gradient,
    /// Glows: `opacity:chokeMatte:blur:noise:shadingNoise:inputRange`.
    GlowFloats,
    /// Everything after (the stroke's paint sub-record).
    Rest,
}

/// The fields of a sub-effect's record, in stored order.
pub fn fields(effect: &str) -> &'static [(&'static str, FieldType)] {
    use FieldType::*;
    const SHADOW: &[(&str, FieldType)] = &[
        ("enabled", Bool),
        ("opacity", Num),
        ("useGlobalAngle", Bool),
        ("localLightingAngle", Num),
        ("noise", Num),
        ("distance", Num),
        ("blur", Num),
        ("chokeMatte", Num),
        ("antiAlias", Bool),
        ("layerConceals", Bool),
        ("mode", Str),
        ("color", Color),
        ("transferSpec", Contour),
    ];
    const GLOW: &[(&str, FieldType)] = &[
        ("enabled", Bool),
        ("antiAlias", Bool),
        ("mode", Str),
        ("params", GlowFloats),
        ("glowTechnique", Str),
        ("color", Color),
        ("gradient", Gradient),
        ("transferSpec", Contour),
        ("innerGlowSource", Str),
    ];
    match effect {
        "dropShadow" | "innerShadow" => SHADOW,
        "outerGlow" | "innerGlow" => GLOW,
        "bevelEmboss" => &[
            ("enabled", Bool),
            ("useGlobalAngle", Bool),
            ("useShape", Bool),
            ("useTexture", Bool),
            ("antialiasGloss", Bool),
            ("highlightOpacity", Num),
            ("shadowOpacity", Num),
            ("localLightingAngle", Num),
            ("localLightingAltitude", Num),
            ("strengthRatio", Num),
            ("blur", Num),
            ("softness", Num),
            ("highlightMode", Str),
            ("highlightColor", Color),
            ("shadowMode", Str),
            ("shadowColor", Color),
            ("bevelTechnique", Str),
            ("bevelStyle", Str),
            ("bevelDirection", Str),
            ("transparencyShape", Contour),
            ("shape", Str),
            ("texture", Str),
        ],
        "satin" => &[
            ("enabled", Bool),
            ("antiAlias", Bool),
            ("invert", Bool),
            ("opacity", Num),
            ("localLightingAngle", Num),
            ("distance", Num),
            ("blur", Num),
            ("mode", Str),
            ("color", Color),
            ("mappingShape", Contour),
        ],
        "solidFill" => &[
            ("enabled", Bool),
            ("opacity", Num),
            ("mode", Str),
            ("color", Color),
        ],
        "gradientFill" => &[
            ("enabled", Bool),
            ("reverse", Bool),
            ("align", Bool),
            ("opacity", Num),
            ("angle", Num),
            ("scale", Num),
            ("horizontal", Num),
            ("vertical", Num),
            ("mode", Str),
            ("type", Str),
            ("gradient", Gradient),
        ],
        "patternFill" => &[
            ("enabled", Bool),
            ("align", Bool),
            ("opacity", Num),
            ("scale", Num),
            ("horizontal", Num),
            ("vertical", Num),
            ("mode", Str),
            ("patternName", Str),
            ("patternID", Str),
        ],
        "stroke" => &[
            ("enabled", Bool),
            ("opacity", Num),
            ("size", Num),
            ("mode", Str),
            ("color", Color),
            ("style", Str),
            ("paintType", Str),
            ("sub", Rest),
        ],
        _ => &[],
    }
}

/// A linear contour (the default of every contour field).
pub const LINEAR_CONTOUR: &str = "2$$0.000000;0.000000;1$255.000000;255.000000;1";

/// The record of each sub-effect for a new PS Live Effect: the defaults of Fireworks CS6's dialog
/// (Photoshop's), all off. CS6 itself writes records only once its dialog is used.
pub const DEFAULTS: [(&str, &str); 10] = [
    (
        "dropShadow",
        "0&75.000000&1&120.000000&0.000000&5.000000&5.000000&0.000000&0&1&multiply&RGBColor;0.000000;0.000000;0.000000&2$$0.000000;0.000000;1$255.000000;255.000000;1",
    ),
    (
        "innerShadow",
        "0&75.000000&1&120.000000&0.000000&5.000000&5.000000&0.000000&0&0&multiply&RGBColor;0.000000;0.000000;0.000000&2$$0.000000;0.000000;1$255.000000;255.000000;1",
    ),
    (
        "outerGlow",
        "0&0&screen&75.000000:0.000000:5.000000:0.000000:0.000000:50.000000&softMatte&RGBColor;255.000000;255.000000;189.996109&nogradient&2$$0.000000;0.000000;1$255.000000;255.000000;1&",
    ),
    (
        "innerGlow",
        "0&0&screen&75.000000:0.000000:5.000000:0.000000:0.000000:50.000000&softMatte&RGBColor;255.000000;255.000000;189.996109&nogradient&2$$0.000000;0.000000;1$255.000000;255.000000;1&edgeGlow",
    ),
    (
        "bevelEmboss",
        "0&1&0&0&0&75.000000&75.000000&120.000000&30.000000&100.000000&5.000000&0.000000&screen&RGBColor;255.000000;255.000000;255.000000&multiply&RGBColor;0.000000;0.000000;0.000000&softMatte&innerBevel&stampUp&2$$0.000000;0.000000;1$255.000000;255.000000;1&noshape&notexture",
    ),
    (
        "satin",
        "0&1&1&50.000000&19.000000&11.000000&14.000000&multiply&RGBColor;0.000000;0.000000;0.000000&9$$0.000000;0.000000;1$32.000000;7.000000;1$64.000000;38.000000;1$96.000000;101.000000;1$128.000000;166.000000;1$159.000000;209.000000;1$191.000000;235.000000;1$223.000000;248.000000;1$255.000000;255.000000;1",
    ),
    (
        "solidFill",
        "0&100.000000&normal&RGBColor;255.000000;0.000000;0.000000",
    ),
    (
        "gradientFill",
        "0&0&1&100.000000&90.000000&100.000000&0.000000&0.000000&normal&linear&Two_Color,customStops,4096.000000$2$2,0$50$userStop$RGBColor;0.000000;0.000000;0.000000,4096$50$userStop$RGBColor;255.000000;255.000000;255.000000,100.000000$0$50,100.000000$4096$50",
    ),
    (
        "patternFill",
        "0&1&100.000000&100.000000&0.000000&0.000000&normal&Bubbles&b7334da0-122f-11d4-8bb5-e27e45023b5f",
    ),
    (
        "stroke",
        "0&100.000000&3.000000&normal&RGBColor;255.000000;0.000000;0.000000&outsetFrame&solidColor&",
    ),
];

/// A sub-effect's default record ([`DEFAULTS`]); empty for unknown names.
pub fn default_record(effect: &str) -> &'static str {
    DEFAULTS.iter().find(|(n, _)| *n == effect).map_or("", |(_, r)| r)
}

/// A colour of a record (`RGBColor;r;g;b`, `HSBColorClass;h;s;b`, `grayscale;k`...).
pub fn parse_color(s: &str) -> Option<[f64; 3]> {
    let mut it = s.split(';');
    let model = it.next()?;
    let v: Vec<f64> = it.filter_map(|t| t.trim().parse::<f64>().ok()).collect();
    let at = |i: usize| v.get(i).copied().unwrap_or(0.0);
    let rgb = match model {
        "RGBColor" => [at(0), at(1), at(2)],
        "HSBColorClass" => {
            let (h, s, b) = (at(0).rem_euclid(360.0) / 60.0, at(1) / 100.0, at(2) / 100.0 * 255.0);
            let c = b * s;
            let x = c * (1.0 - (h % 2.0 - 1.0).abs());
            let m = b - c;
            let (r, g, bl) = match h as u32 {
                0 => (c, x, 0.0),
                1 => (x, c, 0.0),
                2 => (0.0, c, x),
                3 => (0.0, x, c),
                4 => (x, 0.0, c),
                _ => (c, 0.0, x),
            };
            [r + m, g + m, bl + m]
        }
        "grayscale" => [255.0 * (1.0 - at(0) / 100.0); 3],
        "CMYKColorClass" => {
            let k = 1.0 - at(3) / 100.0;
            [0, 1, 2].map(|i| 255.0 * (1.0 - at(i) / 100.0) * k)
        }
        _ => return None,
    };
    Some(rgb.map(|c| c.clamp(0.0, 255.0)))
}

/// `RGBColor;r;g;b` as Fireworks CS6 writes it.
pub fn format_color(c: [u8; 3]) -> String {
    format!("RGBColor;{:.6};{:.6};{:.6}", c[0] as f64, c[1] as f64, c[2] as f64)
}

/// One sub-effect's record: its tokens as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub effect: String,
    pub tokens: Vec<String>,
}

impl Record {
    pub fn parse(effect: &str, s: &str) -> Record {
        Record {
            effect: effect.to_owned(),
            tokens: s.split('&').map(str::to_owned).collect(),
        }
    }

    /// The record text (tokens joined by `&`).
    pub fn text(&self) -> String {
        self.tokens.join("&")
    }

    fn index(&self, name: &str) -> Option<usize> {
        fields(&self.effect).iter().position(|(n, _)| *n == name)
    }

    /// A field's text (`Rest` fields: everything from there on).
    pub fn get(&self, name: &str) -> Option<String> {
        let i = self.index(name)?;
        if fields(&self.effect).get(i).map(|f| f.1) == Some(FieldType::Rest) {
            return Some(self.tokens.get(i..).map(|t| t.join("&")).unwrap_or_default());
        }
        self.tokens.get(i).cloned()
    }

    /// Set a field's text (missing fields before it become empty).
    pub fn set(&mut self, name: &str, value: &str) {
        let Some(i) = self.index(name) else { return };
        if self.tokens.len() <= i {
            self.tokens.resize(i + 1, String::new());
        }
        if fields(&self.effect).get(i).map(|f| f.1) == Some(FieldType::Rest) {
            self.tokens.truncate(i);
            self.tokens.extend(value.split('&').map(str::to_owned));
        } else {
            self.tokens[i] = value.to_owned();
        }
    }

    pub fn flag(&self, name: &str) -> bool {
        self.get(name).as_deref() == Some("1")
    }

    pub fn str(&self, name: &str, default: &str) -> String {
        self.get(name).filter(|s| !s.is_empty()).unwrap_or_else(|| default.to_owned())
    }

    pub fn num(&self, name: &str, default: f64) -> f64 {
        self.get(name)
            .and_then(|t| t.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(default)
    }

    pub fn color(&self, name: &str, default: [f64; 3]) -> [f64; 3] {
        self.get(name).as_deref().and_then(parse_color).unwrap_or(default)
    }

    /// Glows: `opacity:chokeMatte:blur:noise:shadingNoise:inputRange`.
    pub fn glow(&self) -> [f64; 6] {
        let mut out = [75.0, 0.0, 5.0, 0.0, 0.0, 50.0];
        if let Some(t) = self.get("params") {
            for (o, v) in out.iter_mut().zip(t.split(':')) {
                if let Ok(x) = v.trim().parse::<f64>() {
                    *o = x;
                }
            }
        }
        out
    }

    pub fn set_glow(&mut self, v: [f64; 6]) {
        let s: Vec<String> = v.iter().map(|x| format!("{x:.6}")).collect();
        self.set("params", &s.join(":"));
    }

    pub fn enabled(&self) -> bool {
        self.flag("enabled")
    }

    fn contour(&self, name: &str) -> Option<Contour> {
        self.get(name).as_deref().and_then(Contour::parse).filter(|c| !c.is_linear())
    }
}

/// A PS Live Effect: its sub-effects' records, in stored order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PsLive {
    pub records: Vec<Record>,
}

impl PsLive {
    /// From an effect's parameters.
    pub fn parse(p: &HashMap<String, String>) -> PsLive {
        PsLive {
            records: NAMES
                .iter()
                .filter_map(|n| p.get(*n).map(|s| Record::parse(n, s)))
                .collect(),
        }
    }

    pub fn get(&self, name: &str) -> Option<&Record> {
        self.records.iter().find(|r| r.effect == name)
    }

    fn on(&self, name: &str) -> Option<&Record> {
        self.get(name).filter(|r| r.enabled())
    }

    /// How far the effect draws beyond the object, in pixels.
    pub fn reach(&self) -> f32 {
        let mut m: f64 = 0.0;
        if let Some(r) = self.on("dropShadow") {
            m = m.max(r.num("distance", 0.0).abs() + r.num("blur", 0.0) + 2.0);
        }
        if let Some(r) = self.on("outerGlow") {
            m = m.max(r.glow()[2] + 2.0);
        }
        if let Some(r) = self.on("stroke") {
            m = m.max(r.num("size", 0.0) + 1.0);
        }
        if let Some(r) = self.on("bevelEmboss")
            && matches!(r.str("bevelStyle", "innerBevel").as_str(), "outerBevel" | "emboss" | "pillowEmboss")
        {
            m = m.max(r.num("blur", 0.0) + r.num("softness", 0.0) + 2.0);
        }
        m.clamp(0.0, 1000.0) as f32
    }

    /// Apply to `img` (the object's pixels with room around it). `region` is the object's
    /// pixel rectangle in `img` (the layer bounds gradients and aligned patterns follow).
    pub fn apply(&self, img: &mut RgbaImage, math: ColorMath, region: crate::filters::Region) {
        let (w, h) = (img.width() as usize, img.height() as usize);
        if w == 0 || h == 0 {
            return;
        }
        let classic = math == ColorMath::Classic;
        let obj: Vec<f64> = img.pixels().iter().map(|p| p.a as f64).collect();
        if obj.iter().all(|&a| a == 0.0) {
            return;
        }
        let mut px: Vec<[f64; 4]> =
            img.pixels().iter().map(|p| [p.r as f64, p.g as f64, p.b as f64, p.a as f64]).collect();
        // The layer's box gradients and aligned patterns follow: its pixels at least half covered
        // (measured on a soft-edged probe: 116..128 fit, any alpha or opaque only don't).
        let visible = {
            let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
            for (i, p) in img.pixels().iter().enumerate() {
                if p.a >= 128 {
                    let (x, y) = ((i % w) as u32, (i / w) as u32);
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x + 1);
                    y1 = y1.max(y + 1);
                }
            }
            if x0 == u32::MAX { region } else { (x0, y0, x1 - x0, y1 - y0) }
        };
        let cx = Ctx { w, h, classic, visible, region };
        if let Some(r) = self.on("patternFill") {
            pattern_fill(&cx, &mut px, r);
        }
        if let Some(r) = self.on("gradientFill") {
            gradient_fill(&cx, &mut px, r);
        }
        if let Some(r) = self.on("solidFill") {
            let c = r.color("color", [255.0, 0.0, 0.0]);
            let op = cx.opacity(r.num("opacity", 100.0));
            let mode = r.str("mode", "normal");
            for p in px.iter_mut().filter(|p| p[3] > 0.0) {
                cx.mix(p, c, op, &mode);
            }
        }
        if let Some(r) = self.on("satin") {
            satin(&cx, &mut px, &obj, r);
        }
        if let Some(r) = self.on("innerGlow") {
            inner_glow(&cx, &mut px, &obj, r);
        }
        if let Some(r) = self.on("innerShadow") {
            inner_shadow(&cx, &mut px, &obj, r);
        }
        let mut behind: Vec<Vec<[f64; 4]>> = Vec::new();
        if let Some(r) = self.on("dropShadow") {
            behind.push(drop_shadow(&cx, &obj, r));
        }
        if let Some(r) = self.on("outerGlow") {
            behind.push(outer_glow(&cx, &obj, r));
        }
        if let Some(r) = self.on("bevelEmboss")
            && let Some(outer) = bevel(&cx, &mut px, &obj, r)
        {
            behind.push(outer);
        }
        if let Some(r) = self.on("stroke") {
            stroke(&cx, &mut px, &obj, r);
        }
        if !behind.is_empty() {
            let mut base = vec![[0.0; 4]; w * h];
            for layer in &behind {
                for (d, s) in base.iter_mut().zip(layer) {
                    *d = cx.over(*s, *d);
                }
            }
            for (d, s) in base.iter_mut().zip(&px) {
                *d = cx.over(*s, *d);
            }
            px = base;
        }
        for (p, v) in img.pixels_mut().iter_mut().zip(&px) {
            let b = |x: f64| (x + 0.5).floor().clamp(0.0, 255.0) as u8;
            *p = if b(v[3]) == 0 {
                Rgba::TRANSPARENT
            } else {
                Rgba::new(b(v[0]), b(v[1]), b(v[2]), b(v[3]))
            };
        }
    }
}

/// The working context: buffer size and colour math.
#[derive(Clone, Copy)]
struct Ctx {
    w: usize,
    h: usize,
    classic: bool,
    /// The object's visible pixels' rectangle.
    visible: crate::filters::Region,
    /// The object's own rectangle (a bitmap's, transparent margin included).
    region: crate::filters::Region,
}

impl Ctx {
    /// A value as stored between steps: whole levels in Classic colour math.
    fn q(&self, v: f64) -> f64 {
        // floor(v + 1/2); a cast truncates, the same for v >= 0 and cheaper than floor().
        match self.classic {
            true if (0.0..1e15).contains(&v) => (v + 0.5) as i64 as f64,
            true => (v + 0.5).floor(),
            false => v,
        }
    }

    /// A percentage as a coverage 0..1 (a byte in Classic colour math).
    fn opacity(&self, pct: f64) -> f64 {
        self.q(pct.clamp(0.0, 100.0) * 255.0 / 100.0) / 255.0
    }

    /// Mix colour `c` at coverage `a` (0..1) with `mode` into pixel `p`'s colour; alpha stays.
    fn mix(&self, p: &mut [f64; 4], c: [f64; 3], a: f64, mode: &str) {
        if a <= 0.0 {
            return;
        }
        for i in 0..3 {
            let b = self.q(blend(p[i], c[i], mode));
            p[i] = self.q(p[i] + (b - p[i]) * a);
        }
    }

    /// `s` over `d` (straight alpha).
    fn over(&self, s: [f64; 4], d: [f64; 4]) -> [f64; 4] {
        if s[3] >= 255.0 || d[3] <= 0.0 {
            return s;
        }
        if s[3] <= 0.0 {
            return d;
        }
        let (sa, da) = (s[3] / 255.0, d[3] / 255.0);
        let oa = sa + da * (1.0 - sa);
        if oa <= 0.0 {
            return [0.0; 4];
        }
        let mut o = [0.0; 4];
        for i in 0..3 {
            o[i] = self.q((s[i] * sa + d[i] * da * (1.0 - sa)) / oa);
        }
        o[3] = self.q(oa * 255.0);
        o
    }

    fn at(&self, x: i64, y: i64) -> Option<usize> {
        (x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h).then(|| y as usize * self.w + x as usize)
    }
}

/// A layer-style blend of `s` onto `o` (0..255 each).
fn blend(o: f64, s: f64, mode: &str) -> f64 {
    let (of, sf) = (o / 255.0, s / 255.0);
    let r = match mode {
        "multiply" => of * sf,
        "screen" => 1.0 - (1.0 - of) * (1.0 - sf),
        "overlay" => {
            if of < 0.5 {
                2.0 * of * sf
            } else {
                1.0 - 2.0 * (1.0 - of) * (1.0 - sf)
            }
        }
        "hardLight" => {
            if sf < 0.5 {
                2.0 * of * sf
            } else {
                1.0 - 2.0 * (1.0 - of) * (1.0 - sf)
            }
        }
        "darken" => of.min(sf),
        "lighten" => of.max(sf),
        "difference" => (of - sf).abs(),
        "exclusion" => of + sf - 2.0 * of * sf,
        "linearDodge" => (of + sf).min(1.0),
        "linearBurn" => (of + sf - 1.0).max(0.0),
        "colorBurn" => {
            if of >= 1.0 {
                1.0
            } else if sf <= 0.0 {
                0.0
            } else {
                (1.0 - (1.0 - of) / sf).max(0.0)
            }
        }
        "colorDodge" => {
            if of <= 0.0 {
                0.0
            } else if sf >= 1.0 {
                1.0
            } else {
                (of / (1.0 - sf)).min(1.0)
            }
        }
        "softLight" => {
            if sf <= 0.5 {
                of - (1.0 - 2.0 * sf) * of * (1.0 - of)
            } else {
                let d = if of <= 0.25 {
                    ((16.0 * of - 12.0) * of + 4.0) * of
                } else {
                    of.sqrt()
                };
                of + (2.0 * sf - 1.0) * (d - of)
            }
        }
        _ => sf,
    };
    r * 255.0
}

/// The layer-style blend modes the dialogs offer: (stored keyword, label).
pub const BLEND_MODES: &[(&str, &str)] = &[
    ("normal", "Normal"),
    ("multiply", "Multiply"),
    ("screen", "Screen"),
    ("overlay", "Overlay"),
    ("softLight", "Soft Light"),
    ("hardLight", "Hard Light"),
    ("darken", "Darken"),
    ("lighten", "Lighten"),
    ("colorBurn", "Color Burn"),
    ("colorDodge", "Color Dodge"),
    ("linearBurn", "Linear Burn"),
    ("linearDodge", "Linear Dodge"),
    ("difference", "Difference"),
    ("exclusion", "Exclusion"),
];

/// A shadow's offset for the light `angle` (degrees, counter-clockwise, y up): the shadow lies
/// opposite the light; halves round up.
pub fn offset(distance: f64, angle: f64) -> (i64, i64) {
    let a = angle.to_radians();
    let f = |v: f64| if v.is_finite() { (v + 0.5 + 1e-9).floor().clamp(-1e6, 1e6) as i64 } else { 0 };
    (f(-distance * a.cos()), f(distance * a.sin()))
}

/// The angle a record uses: the document's global light (120, Fireworks CS6's fixed value)
/// when `useGlobalAngle` is set.
fn angle(r: &Record) -> f64 {
    if r.flag("useGlobalAngle") { 120.0 } else { r.num("localLightingAngle", 120.0) }
}

/// The triangle filter of radius `r` the layer styles blur with (weights 1, 2 .. r+1 .. 2, 1 per
/// axis, sum (r+1)^2), rounded once after both passes in Classic colour math. Outside counts as
/// `edge`. Two running box sums per axis (a triangle is two boxes of r+1), divided once at the
/// end so whole-number inputs stay exact.
fn tent(cx: &Ctx, v: &[f64], r: usize, edge: f64) -> Vec<f64> {
    if r == 0 {
        return v.to_vec();
    }
    let (w, h) = (cx.w, cx.h);
    // Triangle sums of one line (no division), outside = `edge`.
    let line = |src: &mut dyn Iterator<Item = f64>, n: usize, out: &mut [f64], first: &mut Vec<f64>, second: &mut Vec<f64>| {
        // Padded line: r of `edge` each side; prefix sums of it.
        let m = n + 2 * r;
        first.clear();
        first.push(0.0);
        let mut acc = 0.0;
        let it = src;
        for k in 0..m {
            acc += if k < r || k >= r + n { edge } else { it.next().unwrap_or(edge) };
            first.push(acc);
        }
        // box1[j] = sum of padded[j - r ..= j] for j in r..m, as prefix sums of box1.
        second.clear();
        second.push(0.0);
        let mut acc2 = 0.0;
        for j in 0..m {
            let b = if j >= r { first[j + 1] - first[j - r] } else { 0.0 };
            acc2 += b;
            second.push(acc2);
        }
        // tri[i] (padded index i + r) = sum of box1[i + r ..= i + 2r].
        for (i, o) in out.iter_mut().enumerate().take(n) {
            *o = second[i + 2 * r + 1] - second[i + r];
        }
    };
    let (mut first, mut second) = (Vec::new(), Vec::new());
    let mut rows = vec![0.0; w * h];
    for y in 0..h {
        let mut src = v[y * w..y * w + w].iter().copied();
        line(&mut src, w, &mut rows[y * w..y * w + w], &mut first, &mut second);
    }
    // Columns: outside the image the rows are `edge` all along: edge x (r+1)^2.
    let n1 = ((r + 1) * (r + 1)) as f64;
    let mut out = vec![0.0; w * h];
    for x in 0..w {
        let mut src = (0..h).map(|y| rows[y * w + x]);
        let edge_row = edge * n1;
        // The column pass pads with the row sum of an all-`edge` row.
        let mut tmp = vec![0.0; h];
        {
            let line2 = |src: &mut dyn Iterator<Item = f64>, out: &mut [f64], first: &mut Vec<f64>, second: &mut Vec<f64>| {
                let m = h + 2 * r;
                first.clear();
                first.push(0.0);
                let mut acc = 0.0;
                for k in 0..m {
                    acc += if k < r || k >= r + h { edge_row } else { src.next().unwrap_or(edge_row) };
                    first.push(acc);
                }
                second.clear();
                second.push(0.0);
                let mut acc2 = 0.0;
                for j in 0..m {
                    let b = if j >= r { first[j + 1] - first[j - r] } else { 0.0 };
                    acc2 += b;
                    second.push(acc2);
                }
                for (i, o) in out.iter_mut().enumerate() {
                    *o = second[i + 2 * r + 1] - second[i + r];
                }
            };
            line2(&mut src, &mut tmp, &mut first, &mut second);
        }
        let n = n1 * n1;
        for y in 0..h {
            out[y * w + x] = cx.q(tmp[y] / n);
        }
    }
    out
}

/// Blur radius for a size in pixels.
fn blur_radius(size: f64) -> usize {
    if size <= 0.0 { 0 } else { ((size.round() as i64) - 1).clamp(1, 1000) as usize }
}

fn shifted(cx: &Ctx, v: &[f64], dx: i64, dy: i64, fill: f64) -> Vec<f64> {
    let mut out = vec![fill; v.len()];
    for y in 0..cx.h as i64 {
        for x in 0..cx.w as i64 {
            if let Some(s) = cx.at(x - dx, y - dy) {
                out[y as usize * cx.w + x as usize] = v[s];
            }
        }
    }
    out
}

/// Spread (shadows, outer glow) and choke (inner shadow and glow), measured in CS6: the
/// matte grows by d = size x spread%, halves up, whole pixels, and the rest of the size
/// (size - d) blurs it. Returns (grown matte, blur size).
fn spread(cx: &Ctx, a: &[f64], size: f64, pct: f64) -> (Vec<f64>, f64) {
    let size = size.max(0.0);
    let d = (size * pct.clamp(0.0, 100.0) / 100.0 + 0.5).floor();
    if d <= 0.0 {
        return (a.to_vec(), size);
    }
    (dilate(cx, a, d), (size - d).max(0.0))
}

/// Distance from each pixel to a matte's edge, the edge placed inside its partly covered
/// pixels by their coverage (measured in CS6: a stroke reaches `width` past a pixel of alpha 13
/// by 13/255 of a pixel, past a 50% pixel by a half). Every pixel with any coverage is inside
/// (0); outside, d = |p - q| - m(q) / 255 + 1/2, q the nearest covered pixel centre, so a hard
/// edge is k - 1/2 from the k-th pixel out.
fn edge_distance(cx: &Ctx, m: &[f64]) -> Vec<f64> {
    let set: Vec<bool> = m.iter().map(|&v| v >= 0.5).collect();
    let (d2, near) = nearest_site(&set, cx.w, cx.h);
    d2.iter()
        .zip(&near)
        .zip(&set)
        .map(|((&d2, &q), &inside)| {
            if inside {
                0.0
            } else if q == usize::MAX {
                f64::MAX
            } else {
                d2.sqrt() - m[q].min(255.0) / 255.0 + 0.5
            }
        })
        .collect()
}

/// Grows a matte by `r` pixels: everything covered becomes solid, and the band of width r
/// around its edge ([`edge_distance`]) is added, anti-aliased over its last pixel. Exact on
/// straight edges; CS6's corners are a slightly polygonal circle (up to ~60 levels apart on a
/// few pixels per corner).
fn dilate(cx: &Ctx, a: &[f64], r: f64) -> Vec<f64> {
    edge_distance(cx, a).iter().map(|&d| (r + 0.5 - d).clamp(0.0, 1.0) * 255.0).collect()
}

/// Squared Euclidean distance to the nearest set pixel and that pixel's index (`usize::MAX`
/// without any), by the separable lower-envelope transform (Felzenszwalb & Huttenlocher).
fn nearest_site(set: &[bool], w: usize, h: usize) -> (Vec<f64>, Vec<usize>) {
    const INF: f64 = 1e20;
    // Columns: distance to the nearest set row in the same column, and that row.
    let mut col_d = vec![INF; w * h];
    let mut col_r = vec![usize::MAX; w * h];
    let n = w.max(h);
    let mut f = vec![0.0f64; n];
    let mut v = vec![0usize; n];
    let mut z = vec![0.0f64; n + 1];
    let env = |f: &[f64], len: usize, v: &mut [usize], z: &mut [f64], out: &mut dyn FnMut(usize, f64, usize)| {
        let mut k = 0usize;
        v[0] = 0;
        z[0] = f64::NEG_INFINITY;
        z[1] = f64::INFINITY;
        for q in 1..len {
            let isect = |p: usize| ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2.0 * (q as f64 - p as f64));
            let mut sct = isect(v[k]);
            while sct <= z[k] {
                k -= 1;
                sct = isect(v[k]);
            }
            k += 1;
            v[k] = q;
            z[k] = sct;
            z[k + 1] = f64::INFINITY;
        }
        k = 0;
        for q in 0..len {
            while z[k + 1] < q as f64 {
                k += 1;
            }
            let p = v[k];
            let dq = q as f64 - p as f64;
            out(q, dq * dq + f[p], p);
        }
    };
    for x in 0..w {
        for y in 0..h {
            f[y] = if set[y * w + x] { 0.0 } else { INF };
        }
        env(&f, h, &mut v, &mut z, &mut |y, d, p| {
            col_d[y * w + x] = d;
            col_r[y * w + x] = p;
        });
    }
    let mut d2 = vec![INF; w * h];
    let mut near = vec![usize::MAX; w * h];
    for y in 0..h {
        f[..w].copy_from_slice(&col_d[y * w..y * w + w]);
        env(&f, w, &mut v, &mut z, &mut |x, d, p| {
            d2[y * w + x] = d;
            let r = col_r[y * w + p];
            near[y * w + x] = if d >= INF / 2.0 || r == usize::MAX { usize::MAX } else { r * w + p };
        });
    }
    (d2, near)
}

/// A glow's range (`inputRange` %): the matte stretched so `range` reaches full, the range taken
/// as a byte (measured: 50% divides by 128, 25% by 64).
fn glow_range(cx: &Ctx, m: f64, range: f64) -> f64 {
    let r = (range.clamp(1.0, 100.0) * 255.0 / 100.0 + 0.5).floor();
    cx.q((m * 255.0 / r).min(255.0))
}

fn apply_contour(v: &mut [f64], c: Option<&Contour>) {
    if let Some(c) = c {
        v.iter_mut().for_each(|x| *x = c.eval(*x / 255.0) * 255.0);
    }
}

/// Noise: a fixed per-pixel lowering of the mask (not measured).
fn noise(v: &mut [f64], w: usize, pct: f64) {
    let n = (pct / 100.0).clamp(0.0, 1.0);
    if n <= 0.0 {
        return;
    }
    for (i, m) in v.iter_mut().enumerate() {
        let (x, y) = ((i % w.max(1)) as u32, (i / w.max(1)) as u32);
        let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77) ^ 0x27D4_EB2F;
        h ^= h >> 15;
        h = h.wrapping_mul(0x2C1B_3C6D);
        h ^= h >> 12;
        let r = (h & 0xFFFF) as f64 / 65535.0;
        *m *= (1.0 - n * 2.0 * r).max(0.0);
    }
}

fn drop_shadow(cx: &Ctx, obj: &[f64], r: &Record) -> Vec<[f64; 4]> {
    let (grown, size) = spread(cx, obj, r.num("blur", 0.0), r.num("chokeMatte", 0.0));
    let mut mask = tent(cx, &grown, blur_radius(size), 0.0);
    apply_contour(&mut mask, r.contour("transferSpec").as_ref());
    noise(&mut mask, cx.w, r.num("noise", 0.0));
    let (dx, dy) = offset(r.num("distance", 0.0), angle(r));
    let mask = shifted(cx, &mask, dx, dy, 0.0);
    let op = cx.opacity(r.num("opacity", 75.0));
    let c = r.color("color", [0.0; 3]);
    // "Layer knocks out drop shadow" (`layerConceals`) changes nothing here: CS6 shows the
    // shadow through semi-transparent pixels either way (it acts on a fill opacity, which
    // Fireworks doesn't have).
    mask.iter().map(|&m| [c[0], c[1], c[2], cx.q(m * op)]).collect()
}

fn outer_glow(cx: &Ctx, obj: &[f64], r: &Record) -> Vec<[f64; 4]> {
    let [opacity, choke, size, noise_pct, _, range] = r.glow();
    let precise = r.str("glowTechnique", "softMatte") == "preciseMatte";
    let mut mask = if precise {
        precise_ramp(cx, obj, size, choke)
    } else {
        let (a, size) = spread(cx, obj, size, choke);
        tent(&Ctx { classic: false, ..*cx }, &a, blur_radius(size), 0.0)
    };
    mask.iter_mut().for_each(|m| *m = glow_range(cx, *m, range));
    apply_contour(&mut mask, r.contour("transferSpec").as_ref());
    noise(&mut mask, cx.w, noise_pct);
    let op = cx.opacity(opacity);
    let c = r.color("color", [255.0, 255.0, 190.0]);
    mask.iter().map(|&m| [c[0], c[1], c[2], cx.q(m * op)]).collect()
}

/// The "Precise" glow technique (measured in CS6): a straight ramp falling from the matte's
/// edge, (size + 1 - k) / (2 (size + 1 - sp)) on the k-th pixel out from a hard edge, sp the
/// spread or choke in whole pixels (it steepens the ramp instead of growing the matte). 0.5 at
/// the edge, before the glow's range stretches it.
fn precise_ramp(cx: &Ctx, a: &[f64], size: f64, spread_pct: f64) -> Vec<f64> {
    let n = size.max(0.0) + 1.0;
    let sp = (size.max(0.0) * spread_pct.clamp(0.0, 100.0) / 100.0 + 0.5).floor();
    let den = 2.0 * (n - sp).max(0.5);
    // A hard edge's k-th pixel out is k - 1/2 from the edge and gets (n - k) / den.
    edge_distance(cx, a).iter().map(|&d| ((n - 0.5 - d) / den).clamp(0.0, 1.0) * 255.0).collect()
}

fn inner_shadow(cx: &Ctx, px: &mut [[f64; 4]], obj: &[f64], r: &Record) {
    let choke = r.num("chokeMatte", 0.0);
    let (dx, dy) = offset(r.num("distance", 0.0), angle(r));
    let inv: Vec<f64> = shifted(cx, obj, dx, dy, 0.0).iter().map(|v| 255.0 - v).collect();
    let (inv, size) = spread(cx, &inv, r.num("blur", 0.0), choke);
    let mut mask = tent(cx, &inv, blur_radius(size), 255.0);
    apply_contour(&mut mask, r.contour("transferSpec").as_ref());
    noise(&mut mask, cx.w, r.num("noise", 0.0));
    let op = cx.opacity(r.num("opacity", 75.0));
    let c = r.color("color", [0.0; 3]);
    let mode = r.str("mode", "multiply");
    for (p, &m) in px.iter_mut().zip(&mask) {
        if p[3] > 0.0 {
            cx.mix(p, c, cx.q(m * op) / 255.0, &mode);
        }
    }
}

fn inner_glow(cx: &Ctx, px: &mut [[f64; 4]], obj: &[f64], r: &Record) {
    let [opacity, choke, size, noise_pct, _, range] = r.glow();
    let center = r.str("innerGlowSource", "edgeGlow") == "centerGlow";
    let precise = r.str("glowTechnique", "softMatte") == "preciseMatte";
    let src: Vec<f64> = if center { obj.to_vec() } else { obj.iter().map(|v| 255.0 - v).collect() };
    let mut mask = if precise {
        // From the edge inward; a centre glow is its complement (not measured).
        let inv: Vec<f64> = obj.iter().map(|v| 255.0 - v).collect();
        let ramp = precise_ramp(cx, &inv, size, choke);
        if center { ramp.iter().map(|v| 255.0 - v).collect() } else { ramp }
    } else {
        let (src, size) = spread(cx, &src, size, choke);
        tent(&Ctx { classic: false, ..*cx }, &src, blur_radius(size), if center { 0.0 } else { 255.0 })
    };
    let rb = (range.clamp(1.0, 100.0) * 255.0 / 100.0 + 0.5).floor();
    for m in &mut mask {
        *m = if center {
            cx.q(((*m - (255.0 - rb)) * 255.0 / rb).clamp(0.0, 255.0))
        } else {
            glow_range(cx, *m, range)
        };
    }
    apply_contour(&mut mask, r.contour("transferSpec").as_ref());
    noise(&mut mask, cx.w, noise_pct);
    let op = cx.opacity(opacity);
    let c = r.color("color", [255.0, 255.0, 190.0]);
    let mode = r.str("mode", "screen");
    for (p, &m) in px.iter_mut().zip(&mask) {
        if p[3] > 0.0 {
            cx.mix(p, c, cx.q(m * op) / 255.0, &mode);
        }
    }
}

/// Stroke (measured in CS6): the outside band is a solid matte (the object and `width` pixels
/// around its edge, [`dilate`]) drawn under the object, so it shows through semi-transparent
/// pixels; the inside band covers every partly transparent pixel and `width` pixels into the
/// opaque ones, painted over the object within its alpha. Centred: half each. CS6 ignores the
/// blend mode here (a multiply stroke draws its plain colour).
fn stroke(cx: &Ctx, px: &mut [[f64; 4]], obj: &[f64], r: &Record) {
    let size = r.num("size", 3.0).max(0.0);
    let (outer, inner) = match r.str("style", "outsetFrame").as_str() {
        "insetFrame" => (0.0, size),
        "centeredFrame" => (size / 2.0, size / 2.0),
        _ => (size, 0.0),
    };
    let op = cx.opacity(r.num("opacity", 100.0));
    let c = r.color("color", [255.0, 0.0, 0.0]);
    if inner > 0.0 {
        let inv: Vec<f64> = obj.iter().map(|a| 255.0 - a).collect();
        let band = dilate(cx, &inv, inner);
        for (p, &m) in px.iter_mut().zip(&band) {
            if p[3] > 0.0 {
                cx.mix(p, c, cx.q(m * op) / 255.0, "normal");
            }
        }
    }
    if outer > 0.0 {
        let band = dilate(cx, obj, outer);
        for (p, &m) in px.iter_mut().zip(&band) {
            let under = [c[0], c[1], c[2], cx.q(m * op)];
            *p = cx.over(*p, under);
        }
    }
}

/// A gradient's colour and opacity stops (locations 0..1, opacity 0..255).
type Stops = (Vec<(f64, [f64; 3])>, Vec<(f64, f64)>);

/// Parse `name,customStops,4096$nc$na,loc$mid$userStop$color,...,opacity$loc$mid,...`.
pub fn gradient_stops(s: &str) -> Stops {
    let parts: Vec<&str> = s.split(',').collect();
    let mut colors = Vec::new();
    let mut alphas = Vec::new();
    if parts.len() >= 3 && parts[1] == "customStops" {
        let head: Vec<&str> = parts[2].split('$').collect();
        let count = |i: usize| head.get(i).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
        let (nc, na) = (count(1), count(2));
        for p in parts.iter().skip(3).take(nc) {
            let f: Vec<&str> = p.split('$').collect();
            let loc = f.first().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) / 4096.0;
            let col = f.get(3).and_then(|c| parse_color(c)).unwrap_or([0.0; 3]);
            colors.push((loc, col));
        }
        for p in parts.iter().skip(3 + nc).take(na) {
            let f: Vec<&str> = p.split('$').collect();
            let opa = f.first().and_then(|v| v.parse::<f64>().ok()).unwrap_or(100.0);
            let loc = f.get(1).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) / 4096.0;
            alphas.push((loc, opa * 255.0 / 100.0));
        }
    }
    if colors.is_empty() {
        colors = vec![(0.0, [0.0; 3]), (1.0, [255.0; 3])];
    }
    if alphas.is_empty() {
        alphas = vec![(0.0, 255.0), (1.0, 255.0)];
    }
    (colors, alphas)
}

/// The gradient text for two colours (the dialog's simple gradient editor).
pub fn two_color_gradient(a: [u8; 3], b: [u8; 3]) -> String {
    format!(
        "Two_Color,customStops,4096.000000$2$2,0$50$userStop${},4096$50$userStop${},100.000000$0$50,100.000000$4096$50",
        format_color(a),
        format_color(b)
    )
}

fn smooth(t: f64) -> f64 {
    0.5 * (t + t * t * (3.0 - 2.0 * t))
}

fn lerp_stops<const N: usize>(st: &[(f64, [f64; N])], t: f64) -> [f64; N] {
    let (first, last) = (st[0], st[st.len() - 1]);
    if t <= first.0 {
        return first.1;
    }
    if t >= last.0 {
        return last.1;
    }
    let k = st.windows(2).position(|w| t >= w[0].0 && t <= w[1].0).unwrap_or(0);
    let (p, q) = (st[k], st[k + 1]);
    let f = if q.0 > p.0 { smooth((t - p.0) / (q.0 - p.0)) } else { 0.0 };
    let mut out = p.1;
    for (o, b) in out.iter_mut().zip(q.1) {
        *o += (b - *o) * f;
    }
    out
}

/// The rectangle (x0, y0, x1, y1) of the object's pixels at least half covered, in buffer pixels:
/// what gradients and aligned patterns follow (CS6: a bitmap's transparent margin doesn't count).
fn bounds(cx: &Ctx) -> (f64, f64, f64, f64) {
    let (x, y, w, h) = cx.visible;
    (x as f64, y as f64, (x + w) as f64, (y + h) as f64)
}

/// The point a gradient runs to from the centre of a `w` x `h` box for `angle` (degrees,
/// counter-clockwise, y down in the result). Measured in CS6: the angle moves linearly along the
/// box's sides (0 = middle of the right side, 45 = top-right corner), so 30 degrees on a square
/// aims at (w/2, -h/2 x 30/45), 33.7 degrees, not along 30 degrees.
pub fn gradient_vector(angle: f64, w: f64, h: f64) -> (f64, f64) {
    let (hw, hh) = (w / 2.0, h / 2.0);
    let a = (angle + 180.0).rem_euclid(360.0) - 180.0;
    if (-45.0..=45.0).contains(&a) {
        (hw, -hh * a / 45.0)
    } else if a > 45.0 && a <= 135.0 {
        (hw * (90.0 - a) / 45.0, -hh)
    } else if (-135.0..-45.0).contains(&a) {
        (hw * (90.0 + a) / 45.0, hh)
    } else {
        let a = if a < 0.0 { a + 360.0 } else { a };
        (-hw, -hh * (180.0 - a) / 45.0)
    }
}

fn gradient_fill(cx: &Ctx, px: &mut [[f64; 4]], r: &Record) {
    let (colors, alphas) = gradient_stops(&r.str("gradient", ""));
    let alphas: Vec<(f64, [f64; 1])> = alphas.into_iter().map(|(t, a)| (t, [a])).collect();
    // Aligned with the layer: the visible pixels' box; otherwise (measured) the object's own
    // rectangle (a bitmap's, transparent margin included).
    let (x0, y0, x1, y1) = if r.flag("align") {
        bounds(cx)
    } else {
        let (x, y, w, h) = cx.region;
        (x as f64, y as f64, (x + w) as f64, (y + h) as f64)
    };
    let (cx0, cy0) = (
        (x0 + x1) / 2.0 + r.num("horizontal", 0.0) / 100.0 * (x1 - x0),
        (y0 + y1) / 2.0 + r.num("vertical", 0.0) / 100.0 * (y1 - y0),
    );
    let scale = (r.num("scale", 100.0) / 100.0).max(0.01);
    let (ex, ey) = gradient_vector(r.num("angle", 90.0), x1 - x0, y1 - y0);
    let (ex, ey) = (ex * scale, ey * scale);
    let len2 = (ex * ex + ey * ey).max(1e-9);
    let len = len2.sqrt();
    let dir = ey.atan2(ex);
    let ty = r.str("type", "linear");
    let rev = r.flag("reverse");
    let op = cx.opacity(r.num("opacity", 100.0));
    let mode = r.str("mode", "normal");
    for (i, p) in px.iter_mut().enumerate() {
        if p[3] <= 0.0 {
            continue;
        }
        // Measured: sampled at the pixel's top-left corner (a 160-pixel bar runs x / 160).
        let (x, y) = ((i % cx.w) as f64, (i / cx.w) as f64);
        let (vx, vy) = (x - cx0, y - cy0);
        // Along the gradient (1 at its end point) and across it.
        let along = (vx * ex + vy * ey) / len2;
        let across = (-vx * ey + vy * ex) / len2;
        let mut t = match ty.as_str() {
            "radial" => vx.hypot(vy) / len,
            "reflected" => along.abs(),
            "diamond" => along.abs() + across.abs(),
            "angle" => (vy.atan2(vx) - dir).rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU,
            _ => (along + 1.0) / 2.0,
        }
        .clamp(0.0, 1.0);
        if rev {
            t = 1.0 - t;
        }
        let c = lerp_stops(&colors, t).map(|v| cx.q(v));
        let a = cx.q(lerp_stops(&alphas, t)[0]) / 255.0;
        cx.mix(p, c, cx.q(a * op * 255.0) / 255.0, &mode);
    }
}

/// A stand-in tile for a named pattern (the layer-style patterns are Adobe's and aren't
/// shipped): 64 x 64 grey-brown, bubbles for "Bubbles"/dots, otherwise checks, stripes or
/// grain by the name.
fn own_pattern(name: &str) -> (usize, Vec<[f64; 3]>) {
    const N: usize = 64;
    let lower = name.to_ascii_lowercase();
    let hash = name.bytes().fold(2_166_136_261u32, |h, c| (h ^ c as u32).wrapping_mul(16_777_619));
    let kind = if lower.contains("bubble") || lower.contains("dot") { 0 } else { 1 + hash % 3 };
    let mut px = vec![[0.0; 3]; N * N];
    let mut rnd = hash | 1;
    for y in 0..N {
        for x in 0..N {
            let v: f64 = match kind {
                0 => {
                    let mut best: f64 = 0.0;
                    for &(cx, cy, r) in &[(16.0, 18.0, 13.0), (46.0, 40.0, 15.0), (30.0, 54.0, 8.0)] {
                        let dx = (x as f64 + 0.5 - cx + 32.0).rem_euclid(64.0) - 32.0;
                        let dy = (y as f64 + 0.5 - cy + 32.0).rem_euclid(64.0) - 32.0;
                        let d = dx.hypot(dy) / r;
                        if d < 1.0 {
                            best = best.max(0.35 + 0.65 * d * d);
                        }
                    }
                    if best > 0.0 { best } else { 0.15 }
                }
                1 => {
                    if ((x / 8) + (y / 8)) % 2 == 0 { 0.8 } else { 0.35 }
                }
                2 => {
                    if (x + y) % 16 < 8 { 0.75 } else { 0.3 }
                }
                _ => {
                    rnd ^= rnd << 13;
                    rnd ^= rnd >> 17;
                    rnd ^= rnd << 5;
                    0.3 + 0.5 * (rnd % 1000) as f64 / 1000.0
                }
            };
            let g = (v * 255.0).round().clamp(0.0, 255.0);
            px[y * N + x] = [g, (g * 0.9).floor(), (g * 0.8).floor()];
        }
    }
    (N, px)
}

fn pattern_fill(cx: &Ctx, px: &mut [[f64; 4]], r: &Record) {
    let (n, tile) = own_pattern(&r.str("patternName", ""));
    let scale = (r.num("scale", 100.0) / 100.0).clamp(0.01, 10.0);
    let (phx, phy) = (r.num("horizontal", 0.0), r.num("vertical", 0.0));
    let (x0, y0, _, _) = bounds(cx);
    let origin = if r.flag("align") { (x0, y0) } else { (0.0, 0.0) };
    let op = cx.opacity(r.num("opacity", 100.0));
    let mode = r.str("mode", "normal");
    for (i, p) in px.iter_mut().enumerate() {
        if p[3] <= 0.0 {
            continue;
        }
        let (x, y) = ((i % cx.w) as f64, (i / cx.w) as f64);
        let u = (((x - origin.0 - phx) / scale).floor() as i64).rem_euclid(n as i64) as usize;
        let v = (((y - origin.1 - phy) / scale).floor() as i64).rem_euclid(n as i64) as usize;
        cx.mix(p, tile[v * n + u], op, &mode);
    }
}

/// A contour curve (x, y in 0..255): natural cubic splines through its points, broken at corner
/// points (third value 0; Cone's peak), so a segment between corners is straight.
#[derive(Debug, Clone)]
pub struct Contour {
    /// Pieces between corners: (xs, ys, second-derivative coefficients).
    pieces: Vec<(Vec<f64>, Vec<f64>, Vec<f64>)>,
}

/// A natural cubic spline's coefficients c (the y'' / 2 at each point).
fn spline_coefficients(xs: &[f64], ys: &[f64]) -> Vec<f64> {
    let n = xs.len();
    let mut c = vec![0.0; n];
    if n > 2 {
        let h: Vec<f64> = xs.windows(2).map(|w| w[1] - w[0]).collect();
        let m = n - 2;
        let mut diag = vec![0.0; m];
        let mut rhs = vec![0.0; m];
        for i in 1..n - 1 {
            diag[i - 1] = 2.0 * (h[i - 1] + h[i]);
            rhs[i - 1] = 3.0 * ((ys[i + 1] - ys[i]) / h[i] - (ys[i] - ys[i - 1]) / h[i - 1]);
        }
        for i in 1..m {
            let f = h[i] / diag[i - 1];
            diag[i] -= f * h[i];
            rhs[i] -= f * rhs[i - 1];
        }
        for i in (0..m).rev() {
            let next = if i + 1 < m { h[i + 1] * c[i + 2] } else { 0.0 };
            c[i + 1] = (rhs[i] - next) / diag[i];
        }
    }
    c
}

impl Contour {
    pub fn parse(spec: &str) -> Option<Contour> {
        let mut pts: Vec<(f64, f64, bool)> = spec
            .split('$')
            .skip(2)
            .filter_map(|q| {
                let mut it = q.split(';');
                let x = it.next()?.trim().parse::<f64>().ok()?;
                let y = it.next()?.trim().parse::<f64>().ok()?;
                let corner = it.next().map(str::trim) == Some("0");
                (x.is_finite() && y.is_finite()).then_some((x, y, corner))
            })
            .collect();
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        pts.dedup_by(|a, b| a.0 == b.0);
        if pts.len() < 2 {
            return None;
        }
        let mut pieces = Vec::new();
        let mut start = 0;
        for k in 1..pts.len() {
            if pts[k].2 || k == pts.len() - 1 {
                let xs: Vec<f64> = pts[start..=k].iter().map(|p| p.0).collect();
                let ys: Vec<f64> = pts[start..=k].iter().map(|p| p.1).collect();
                let c = spline_coefficients(&xs, &ys);
                pieces.push((xs, ys, c));
                start = k;
            }
        }
        Some(Contour { pieces })
    }

    fn is_linear(&self) -> bool {
        self.pieces.iter().all(|(xs, ys, _)| xs.iter().zip(ys).all(|(x, y)| (x - y).abs() < 1e-6))
    }

    /// The curve at `v` (0..1), 0..1.
    pub fn eval(&self, v: f64) -> f64 {
        let x = v.clamp(0.0, 1.0) * 255.0;
        let piece = self
            .pieces
            .iter()
            .find(|(xs, _, _)| x <= xs[xs.len() - 1])
            .or(self.pieces.last());
        let Some((xs, ys, c)) = piece else { return v };
        let n = xs.len();
        let i = match xs.iter().position(|&xi| xi >= x) {
            Some(0) => 0,
            Some(p) => p - 1,
            None => n - 2,
        }
        .min(n - 2);
        let hh = xs[i + 1] - xs[i];
        let dx = x - xs[i];
        let (y0, y1, c0, c1) = (ys[i], ys[i + 1], c[i], c[i + 1]);
        let b = (y1 - y0) / hh - hh * (2.0 * c0 + c1) / 3.0;
        let d = (c1 - c0) / (3.0 * hh);
        ((y0 + b * dx + c0 * dx * dx + d * dx * dx * dx) / 255.0).clamp(0.0, 1.0)
    }
}

/// A contour's points (x, y).
pub fn contour_points(spec: &str) -> Vec<(f64, f64)> {
    spec.split('$')
        .skip(2)
        .filter_map(|q| {
            let mut it = q.split(';');
            let x = it.next()?.trim().parse::<f64>().ok()?;
            let y = it.next()?.trim().parse::<f64>().ok()?;
            (x.is_finite() && y.is_finite()).then_some((x, y))
        })
        .collect()
}

/// Contour text for points (all smooth), as Fireworks CS6 writes it.
pub fn format_contour(pts: &[(f64, f64)]) -> String {
    let mut s = format!("{}$", pts.len());
    for (x, y) in pts {
        s.push_str(&format!("${x:.6};{y:.6};1"));
    }
    s
}

/// The named contours the dialogs offer: (label, text).
pub const CONTOURS: &[(&str, &str)] = &[
    ("Linear", LINEAR_CONTOUR),
    (
        "Gaussian",
        "9$$0.000000;0.000000;1$32.000000;7.000000;1$64.000000;38.000000;1$96.000000;101.000000;1$128.000000;166.000000;1$159.000000;209.000000;1$191.000000;235.000000;1$223.000000;248.000000;1$255.000000;255.000000;1",
    ),
    ("Cone", "3$$0.000000;0.000000;1$128.000000;255.000000;0$255.000000;0.000000;1"),
    ("Cone - Inverted", "3$$0.000000;255.000000;1$128.000000;0.000000;0$255.000000;255.000000;1"),
    ("Half Round", "5$$0.000000;0.000000;1$64.000000;160.000000;1$128.000000;217.000000;1$191.000000;245.000000;1$255.000000;255.000000;1"),
    ("Ring", "5$$0.000000;0.000000;1$64.000000;255.000000;1$128.000000;0.000000;1$191.000000;255.000000;1$255.000000;0.000000;1"),
];

// --- Satin and Bevel and Emboss -------------------------------------------------------------

fn gradient2(v: &[f64], w: usize, h: usize) -> (Vec<f64>, Vec<f64>) {
    let at = |x: usize, y: usize| v[y * w + x];
    let mut gx = vec![0.0; w * h];
    let mut gy = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            gx[y * w + x] = if w < 2 {
                0.0
            } else if x == 0 {
                at(1, y) - at(0, y)
            } else if x == w - 1 {
                at(x, y) - at(x - 1, y)
            } else {
                (at(x + 1, y) - at(x - 1, y)) / 2.0
            };
            gy[y * w + x] = if h < 2 {
                0.0
            } else if y == 0 {
                at(x, 1) - at(x, 0)
            } else if y == h - 1 {
                at(x, y) - at(x, y - 1)
            } else {
                (at(x, y + 1) - at(x, y - 1)) / 2.0
            };
        }
    }
    (gx, gy)
}

fn satin(cx: &Ctx, px: &mut [[f64; 4]], obj: &[f64], r: &Record) {
    let dist = r.num("distance", 0.0).clamp(0.0, 1000.0);
    let th = r.num("localLightingAngle", 19.0).to_radians();
    let round = |v: f64| (v + 0.5).floor() as i64;
    let (ox, oy) = (round(dist * th.cos()), round(-dist * th.sin()));
    let rad = blur_radius(r.num("blur", 0.0).clamp(0.0, 1000.0));
    let b1 = tent(&Ctx { classic: false, ..*cx }, &shifted(cx, obj, ox, oy, 0.0), rad, 0.0);
    let b2 = tent(&Ctx { classic: false, ..*cx }, &shifted(cx, obj, -ox, -oy, 0.0), rad, 0.0);
    let contour = r.get("mappingShape").as_deref().and_then(Contour::parse);
    let map = |v: f64| {
        let v = (v / 255.0).clamp(0.0, 1.0);
        contour.as_ref().map_or(v, |c| c.eval(v))
    };
    let inv = r.flag("invert");
    let op = cx.opacity(r.num("opacity", 50.0));
    let c = r.color("color", [0.0; 3]);
    let mode = r.str("mode", "multiply");
    for (k, p) in px.iter_mut().enumerate() {
        if p[3] <= 0.0 {
            continue;
        }
        let mut s = (map(b1[k]) - map(b2[k])).abs();
        if inv {
            s = 1.0 - s;
        }
        let al = cx.q(s * op * 255.0) / 255.0;
        cx.mix(p, c, al, &mode);
    }
}

/// Bevel and Emboss: highlights and shadows mixed into the object (inner bevel, emboss); the
/// part outside the object (outer bevel, emboss) comes back as a layer to put behind it.
fn bevel(cx: &Ctx, px: &mut [[f64; 4]], obj: &[f64], r: &Record) -> Option<Vec<[f64; 4]>> {
    let style = r.str("bevelStyle", "innerBevel");
    if style == "strokeEmboss" {
        return None;
    }
    let (w, h) = (cx.w, cx.h);
    let tech = r.str("bevelTechnique", "softMatte");
    let size_raw = r.num("blur", 5.0).clamp(0.0, 250.0);
    let half = matches!(style.as_str(), "emboss" | "pillowEmboss");
    let size = if half { (size_raw / 2.0).ceil() } else { size_raw.floor() }.max(1.0);
    let rad = ((size as usize).saturating_sub(1)).max(1);
    let depth = r.num("strengthRatio", 100.0).clamp(1.0, 1000.0) / 100.0;
    let soft = r.num("softness", 0.0).clamp(0.0, 16.0);
    let rs = if soft > 0.0 { ((soft as usize).saturating_sub(1)).max(1) } else { 0 };
    let a: Vec<f64> = obj.iter().map(|v| v / 255.0).collect();
    let fcx = Ctx { classic: false, ..*cx };
    let (hmap, gain) = if tech == "softMatte" {
        (tent(&fcx, &a, rad, 0.0), (depth * (rad + 1) as f64).max(1.0))
    } else {
        // Signed distance to the edge, the edge placed by coverage ([`edge_distance`]): inside
        // only the opaque pixels (CS6 leaves a 50% square flat), outside only the clear ones;
        // partly covered pixels sit on the edge.
        let opaque: Vec<f64> = obj.to_vec();
        let clear: Vec<f64> = obj.iter().map(|v| 255.0 - v).collect();
        let din = edge_distance(cx, &clear);
        let dout = edge_distance(cx, &opaque);
        let edge = if tech == "slopeLimitMatte" { 0.6 } else { 0.0 };
        let hv = (0..w * h)
            .map(|k| {
                let sd = if din[k] > 0.0 {
                    din[k] - 0.5
                } else if dout[k] > 0.0 {
                    -(dout[k] + 0.5) - edge
                } else {
                    0.0
                };
                (sd / size).clamp(-1.0, 1.0)
            })
            .collect();
        // Measured in CS6: the slope across the band is depth x size / (2 (size + 1)).
        (hv, 0.5 * depth * size * size / (size + 1.0))
    };
    let sign = if r.str("bevelDirection", "stampUp") == "stampIn" { -1.0 } else { 1.0 };
    let (gx, gy) = gradient2(&hmap, w, h);
    let th = angle(r).to_radians();
    let alt = r.num("localLightingAltitude", 30.0).clamp(0.0, 90.0).to_radians();
    let l = (alt.cos() * th.cos(), -alt.cos() * th.sin(), alt.sin());
    let flat = alt.sin();
    // The gloss contour (measured in CS6): the shading as 0..1 with a flat surface at 0.5
    // (highlight above, shadow below) goes through the curve and is split again.
    let gloss = r.contour("transparencyShape");
    let light = |k: usize, s_sign: f64| -> (f64, f64) {
        let (x, y) = (gx[k] * gain * s_sign, gy[k] * gain * s_sign);
        let s = (x * l.0 + y * l.1 + l.2) / (x * x + y * y + 1.0).sqrt();
        let hi = if flat < 1.0 - 1e-9 { ((s - flat) / (1.0 - flat)).clamp(0.0, 1.0) } else { 0.0 };
        let sh = if flat > 1e-9 { ((flat - s) / flat).clamp(0.0, 1.0) } else { 0.0 };
        match &gloss {
            Some(g) => {
                let v = g.eval(0.5 + 0.5 * hi - 0.5 * sh);
                ((2.0 * v - 1.0).max(0.0), (1.0 - 2.0 * v).max(0.0))
            }
            None => (hi, sh),
        }
    };
    let pillow = style == "pillowEmboss";
    let mut hi = vec![0.0; w * h];
    let mut sh = vec![0.0; w * h];
    let mut hi_o = vec![0.0; w * h];
    let mut sh_o = vec![0.0; w * h];
    for k in 0..w * h {
        (hi[k], sh[k]) = light(k, sign);
        (hi_o[k], sh_o[k]) = if pillow { light(k, -sign) } else { (hi[k], sh[k]) };
    }
    if rs > 0 {
        hi = tent(&fcx, &hi, rs, 0.0);
        sh = tent(&fcx, &sh, rs, 0.0);
        hi_o = tent(&fcx, &hi_o, rs, 0.0);
        sh_o = tent(&fcx, &sh_o, rs, 0.0);
    }
    let hop = cx.opacity(r.num("highlightOpacity", 75.0));
    let sop = cx.opacity(r.num("shadowOpacity", 75.0));
    let hc = r.color("highlightColor", [255.0; 3]);
    let sc = r.color("shadowColor", [0.0; 3]);
    let hmode = r.str("highlightMode", "screen");
    let smode = r.str("shadowMode", "multiply");
    if matches!(style.as_str(), "innerBevel" | "emboss" | "pillowEmboss") {
        for (k, p) in px.iter_mut().enumerate() {
            if p[3] <= 0.0 {
                continue;
            }
            cx.mix(p, sc, cx.q(sh[k] * sop * 255.0) / 255.0, &smode);
            cx.mix(p, hc, cx.q(hi[k] * hop * 255.0) / 255.0, &hmode);
        }
    }
    if !matches!(style.as_str(), "outerBevel" | "emboss" | "pillowEmboss") {
        return None;
    }
    Some(
        (0..w * h)
            .map(|k| {
                // Measured: nothing where the relief and the pixel to its left are flat at 0 (CS6
                // stops a pixel before the slope's central difference does on the left side, not
                // on the right).
                let flat_here = hmap[k] <= 0.0 && (k % w == 0 || hmap[k - 1] <= 0.0);
                let outside = if flat_here && tech == "softMatte" { 0.0 } else { 1.0 - a[k] };
                let (s, hh) = (sh_o[k] * sop, hi_o[k] * hop);
                let a2 = s + hh * (1.0 - s);
                if outside <= 0.0 || a2 <= 0.0 {
                    return [0.0; 4];
                }
                let ch = |i: usize| cx.q((sc[i] * s * (1.0 - hh) + hc[i] * hh) / a2);
                [ch(0), ch(1), ch(2), cx.q(a2 * outside * 255.0)]
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const REF: &str = "1&75.000000&0&120.000000&0.000000&5.000000&5.000000&0.000000&0&1&multiply&RGBColor;0.000000;0.000000;0.000000&2$$0.000000;0.000000;1$255.000000;255.000000;1";

    #[test]
    fn records_round_trip_and_edit_one_field() {
        let mut r = Record::parse("dropShadow", REF);
        assert_eq!(r.text(), REF);
        assert!(r.enabled());
        assert_eq!(r.num("blur", 0.0), 5.0);
        assert_eq!(r.str("mode", ""), "multiply");
        assert_eq!(r.color("color", [1.0; 3]), [0.0; 3]);
        r.set("distance", "9.000000");
        assert_eq!(r.text(), REF.replace("&5.000000&5.000000&", "&9.000000&5.000000&"));
        let mut s = Record::parse("stroke", default_record("stroke"));
        assert_eq!(s.get("sub").as_deref(), Some(""));
        s.set("sub", "a&b");
        assert_eq!(s.text(), default_record("stroke").to_owned() + "a&b");
        for n in NAMES {
            assert_eq!(Record::parse(n, default_record(n)).text(), default_record(n));
        }
    }

    /// Every sub-effect on, on a soft-edged multicoloured disc: Precise colour math differs from
    /// Classic only by rounding.
    #[test]
    fn precise_differs_only_by_rounding() {
        let mut img = RgbaImage::new(90, 90, Rgba::TRANSPARENT);
        for y in 0..90 {
            for x in 0..90 {
                let r = ((x as f64 - 45.0).powi(2) + (y as f64 - 45.0).powi(2)).sqrt();
                let a = ((30.0 - r) / 6.0).clamp(0.0, 1.0) * 255.0;
                if a > 0.0 {
                    img.set(x, y, Rgba::new((x * 2) as u8, (y * 2) as u8, 120, a.round() as u8));
                }
            }
        }
        let mut records = Vec::new();
        for n in NAMES {
            let mut r = Record::parse(n, default_record(n));
            r.set("enabled", "1");
            records.push(r);
        }
        let fx = PsLive { records };
        let (mut a, mut b) = (img.clone(), img);
        fx.apply(&mut a, ColorMath::Classic, (15, 15, 60, 60));
        fx.apply(&mut b, ColorMath::Precise, (15, 15, 60, 60));
        let worst = a
            .pixels()
            .iter()
            .zip(b.pixels())
            // Premultiplied: colours of nearly transparent pixels carry no weight.
            .map(|(p, q)| {
                let pm = |c: u8, a: u8| (c as u32 * a as u32 + 127) / 255;
                [
                    pm(p.r, p.a).abs_diff(pm(q.r, q.a)),
                    pm(p.g, p.a).abs_diff(pm(q.g, q.a)),
                    pm(p.b, p.a).abs_diff(pm(q.b, q.a)),
                    p.a.abs_diff(q.a) as u32,
                ]
                .into_iter()
                .max()
                .unwrap_or(0)
            })
            .max()
            .unwrap_or(0);
        assert!(worst <= 4, "Classic and Precise differ by {worst}");
    }

    /// Timing on a large object: `cargo test --release -p firecraft-raster psfx_timing -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn psfx_timing() {
        let mut img = RgbaImage::new(900, 700, Rgba::TRANSPARENT);
        for y in 100..600 {
            for x in 100..800 {
                img.set(x, y, Rgba::new(120, 80, 200, 255));
            }
        }
        let big = |n: &str| {
            let mut r = Record::parse(n, default_record(n));
            r.set("enabled", "1");
            match n {
                "dropShadow" | "innerShadow" | "bevelEmboss" | "satin" => r.set("blur", "50.000000"),
                "outerGlow" | "innerGlow" => r.set("params", "75.000000:0.000000:50.000000:0.000000:0.000000:50.000000"),
                _ => {}
            }
            r
        };
        for n in NAMES {
            let fx = PsLive { records: vec![big(n)] };
            let mut im = img.clone();
            let t = std::time::Instant::now();
            fx.apply(&mut im, ColorMath::Classic, (100, 100, 700, 500));
            eprintln!("{n}: {:?}", t.elapsed());
        }
        let fx = PsLive { records: NAMES.iter().map(|n| big(n)).collect() };
        let t = std::time::Instant::now();
        fx.apply(&mut img, ColorMath::Classic, (100, 100, 700, 500));
        eprintln!("all ten, size 50, 900x700: {:?}", t.elapsed());
    }

    /// The running-sum triangle filter equals the direct convolution, exactly on whole numbers.
    #[test]
    fn tent_matches_direct_convolution() {
        let (w, h) = (23usize, 17usize);
        let v: Vec<f64> = (0..w * h).map(|i| ((i * 37 + i / 7 * 11) % 256) as f64).collect();
        for classic in [true, false] {
            for (r, edge) in [(1usize, 0.0), (4, 0.0), (9, 255.0), (30, 0.0)] {
                let cx = Ctx { w, h, classic, visible: (0, 0, 1, 1), region: (0, 0, 1, 1) };
                let fast = tent(&cx, &v, r, edge);
                let at = |x: i64, y: i64| {
                    if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 { edge } else { v[y as usize * w + x as usize] }
                };
                for y in 0..h as i64 {
                    for x in 0..w as i64 {
                        let mut s = 0.0;
                        for dy in -(r as i64)..=r as i64 {
                            for dx in -(r as i64)..=r as i64 {
                                let wt = ((r as i64 + 1 - dx.abs()) * (r as i64 + 1 - dy.abs())) as f64;
                                s += wt * at(x + dx, y + dy);
                            }
                        }
                        let n = ((r + 1) * (r + 1)) as f64;
                        let want = cx.q(s / (n * n));
                        let got = fast[y as usize * w + x as usize];
                        assert!((got - want).abs() < 1e-9, "r {r} at {x},{y}: {got} vs {want}");
                    }
                }
            }
        }
    }

    #[test]
    fn gradient_vector_follows_the_box_sides() {
        assert_eq!(gradient_vector(0.0, 100.0, 100.0), (50.0, 0.0));
        assert_eq!(gradient_vector(45.0, 100.0, 100.0), (50.0, -50.0));
        let (x, y) = gradient_vector(30.0, 100.0, 100.0);
        assert!((x - 50.0).abs() < 1e-9 && (y + 100.0 / 3.0).abs() < 1e-9);
        assert_eq!(gradient_vector(90.0, 100.0, 60.0), (0.0, -30.0));
        assert_eq!(gradient_vector(180.0, 100.0, 60.0), (-50.0, 0.0));
        assert_eq!(gradient_vector(-90.0, 100.0, 60.0), (0.0, 30.0));
        assert_eq!(gradient_vector(-135.0, 100.0, 60.0), (-50.0, 30.0));
    }

    #[test]
    fn colours_and_contours() {
        assert_eq!(parse_color("RGBColor;255.000000;127.000000;0.000000"), Some([255.0, 127.0, 0.0]));
        assert_eq!(parse_color("HSBColorClass;120;100;100"), Some([0.0, 255.0, 0.0]));
        assert!(Contour::parse(LINEAR_CONTOUR).is_some_and(|c| c.is_linear()));
        let g = Contour::parse(CONTOURS[1].1).unwrap();
        assert!((g.eval(128.0 / 255.0) - 166.0 / 255.0).abs() < 1e-9);
        assert_eq!(contour_points(&format_contour(&[(0.0, 0.0), (255.0, 255.0)])).len(), 2);
    }

    #[test]
    fn stroke_outside_and_fill() {
        let mut img = RgbaImage::new(40, 40, Rgba::TRANSPARENT);
        for y in 10..30 {
            for x in 10..30 {
                img.set(x, y, Rgba::new(128, 128, 128, 255));
            }
        }
        let mut stroke = Record::parse("stroke", default_record("stroke"));
        stroke.set("enabled", "1");
        let fx = PsLive { records: vec![stroke] };
        fx.apply(&mut img, ColorMath::Classic, (10, 10, 20, 20));
        assert_eq!(img.get(7, 20), Some(Rgba::new(255, 0, 0, 255)));
        assert_eq!(img.get(6, 20).map(|p| p.a), Some(0));
        assert_eq!(img.get(15, 20), Some(Rgba::new(128, 128, 128, 255)));
        assert_eq!(img.get(10, 20), Some(Rgba::new(128, 128, 128, 255)));
        assert_eq!(offset(5.0, 120.0), (3, 4));
    }
}
