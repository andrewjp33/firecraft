//! An object's Live Effects list as stored by Fireworks (`EFLv` > `EPSv` per effect > `DCEv`
//! key/value pairs), with what FireCraft renders for each.
//!
//! The stored parameters are the source of truth: editing changes them and re-parses the
//! rendered effect, and saving writes them back in their original order, so effects FireCraft
//! doesn't render (or render yet) survive untouched.

use std::collections::HashMap;

use firecraft_fwpng::{Kind, Node};
use firecraft_raster::BlendMode;
use firecraft_raster::effects::{ERASE_CLASSIC, Effect, color_fill_has_two_versions};

/// A stored parameter value: text (`DCVs`), or a vector node kept as read (Curves points).
#[derive(Clone, Debug, PartialEq)]
pub enum EffectParam {
    Text(String),
    Node(Node),
}

/// One effect in an object's list.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectEntry {
    /// (key, value) in stored order.
    pub params: Vec<(String, EffectParam)>,
    /// What FireCraft renders for it (`None`: kept but not rendered).
    pub effect: Option<Effect>,
}

/// The parameter with a Color Fill's version of a blend mode Fireworks MX and CS draw differently
/// (`cs` or `classic`); Fireworks ignores it.
const BLEND_VERSION: &str = "firecraft_blend";

impl EffectEntry {
    pub fn new(mut params: Vec<(String, EffectParam)>) -> Self {
        // Parameter marks FireCraft stored with keys Fireworks MX can't script (see params.rs).
        crate::params::upgrade_keys(&mut params);
        let mut e = EffectEntry { params, effect: None };
        e.reparse();
        e
    }

    /// From text pairs (new effects).
    pub fn from_pairs(pairs: &[(&str, &str)]) -> Self {
        Self::new(
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), EffectParam::Text(v.to_string())))
                .collect(),
        )
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| match v {
                EffectParam::Text(t) => Some(t.as_str()),
                EffectParam::Node(_) => None,
            })
    }

    /// Set a text parameter (appended if new) and re-parse.
    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        let value = EffectParam::Text(value.into());
        match self.params.iter_mut().find(|(k, _)| k == key) {
            Some((_, v)) => *v = value,
            None => self.params.push((key.to_owned(), value)),
        }
        self.reparse();
    }

    /// A list of points (Curves' `rgb_points` etc.: `GPLv` of `GPTv{XLCf, YLCf}`); `None` when
    /// missing or not a list.
    pub fn points(&self, key: &str) -> Option<Vec<(f32, f32)>> {
        self.params.iter().find(|(k, _)| k == key).and_then(|(_, v)| match v {
            EffectParam::Node(list) => Some(
                list.children
                    .iter()
                    .map(|p| {
                        (
                            p.float_of("XLC").unwrap_or(0.0) as f32,
                            p.float_of("YLC").unwrap_or(0.0) as f32,
                        )
                    })
                    .collect(),
            ),
            EffectParam::Text(_) => None,
        })
    }

    /// Set a list of points (appended if new) and re-parse.
    pub fn set_points(&mut self, key: &str, points: &[(f32, f32)]) {
        let list = Node::vector(
            "GPL",
            points
                .iter()
                .map(|&(x, y)| {
                    Node::vector(
                        "GPT",
                        vec![Node::float("XLC", x as f64), Node::float("YLC", y as f64)],
                    )
                })
                .collect(),
        );
        let value = EffectParam::Node(list);
        match self.params.iter_mut().find(|(k, _)| k == key) {
            Some((_, v)) => *v = value,
            None => self.params.push((key.to_owned(), value)),
        }
        self.reparse();
    }

    /// The checkbox in the effects list (`EffectIsVisible`).
    pub fn visible(&self) -> bool {
        self.get("EffectIsVisible") != Some("false")
    }

    pub fn set_visible(&mut self, on: bool) {
        self.set("EffectIsVisible", if on { "true" } else { "false" });
    }

    pub fn moa_id(&self) -> &str {
        self.get("EffectMoaID").unwrap_or("")
    }

    /// The name shown in the list ("Gaussian Blur...", "Drop Shadow").
    pub fn name(&self) -> String {
        // Fireworks CS stores "Photoshop Live Effects"; FireCraft shows its own name.
        if self.moa_id() == firecraft_raster::psfx::MOA {
            return "PS Live Effects".to_owned();
        }
        self.get("name")
            .or_else(|| self.get("mkbFile_WriteOnly_TemporaryEffectUiName"))
            .map(str::to_owned)
            .unwrap_or_else(|| "Effect".to_owned())
    }

    /// Whether FireCraft renders it (shown and understood).
    /// The effect FireCraft renders for this entry, visible or not.
    pub fn effect(&self) -> Option<&Effect> {
        self.effect.as_ref()
    }

    pub fn active(&self) -> Option<&Effect> {
        self.effect.as_ref().filter(|_| self.visible())
    }

    /// Recompute the rendered effect from the parameters.
    pub fn reparse(&mut self) {
        let mut text = HashMap::new();
        let mut vectors = HashMap::new();
        for (k, v) in &self.params {
            match v {
                EffectParam::Text(t) => {
                    text.insert(k.clone(), t.clone());
                }
                EffectParam::Node(list) => {
                    let pts = list
                        .children
                        .iter()
                        .map(|p| {
                            (
                                p.float_of("XLC").unwrap_or(0.0) as f32,
                                p.float_of("YLC").unwrap_or(0.0) as f32,
                            )
                        })
                        .collect();
                    vectors.insert(k.clone(), pts);
                }
            }
        }
        self.effect = Effect::parse(&text, &vectors);
    }

    /// After reading the entry from a file: which version of a blend mode that Fireworks MX and
    /// CS draw differently a Color Fill has. The file has one number for both, and
    /// [`BLEND_VERSION`] where that isn't what the file's own Fireworks (`cs`: CS) would draw.
    fn resolve_blend(&mut self, cs: bool) {
        if self.moa_id() != firecraft_raster::effects::COLOR_FILL {
            return;
        }
        let version = self.get(BLEND_VERSION).map(str::to_owned);
        self.params.retain(|(k, _)| k != BLEND_VERSION);
        let Some(mode) = self.get("Blendmode").and_then(BlendMode::from_key) else { return };
        let cs = version.map_or(cs, |v| v == "cs");
        if !cs && color_fill_has_two_versions(mode) {
            let classic = if mode == BlendMode::Erase { ERASE_CLASSIC.to_owned() } else { mode.classic().key() };
            self.set("Blendmode", classic);
        }
    }

    /// The entry as it is stored in a file of Fireworks CS's (`cs`) or MX's
    /// (see [`resolve_blend`](Self::resolve_blend)).
    fn for_file(&self, cs: bool) -> Self {
        let mut e = self.clone();
        if e.moa_id() == firecraft_raster::effects::COLOR_FILL
            && let Some(key) = e.get("Blendmode").map(|k| k.trim().to_owned())
            && let Some(mode) = BlendMode::from_key(&key)
            && color_fill_has_two_versions(mode)
        {
            e.set("Blendmode", mode.fw_code().to_string());
            if key.ends_with('c') == cs {
                e.set(BLEND_VERSION, if cs { "classic" } else { "cs" });
            }
        }
        e
    }

    /// From an `EPSv` node.
    pub fn read(eps: &Node) -> Self {
        let params = eps
            .children_tagged("DCE")
            .filter_map(|dce| {
                let key = dce.str_of("DCK")?.to_owned();
                if let Some(v) = dce.str_of("DCV") {
                    return Some((key, EffectParam::Text(v.to_owned())));
                }
                let list = dce.children.iter().find(|c| c.kind == Kind::Vector)?;
                Some((key, EffectParam::Node(list.clone())))
            })
            .collect();
        Self::new(params)
    }

    /// As an `EPSv` node.
    pub fn write(&self) -> Node {
        Node::vector(
            "EPS",
            self.params
                .iter()
                .map(|(k, v)| {
                    let value = match v {
                        EffectParam::Text(t) => Node::string("DCV", t),
                        EffectParam::Node(n) => n.clone(),
                    };
                    Node::vector("DCE", vec![Node::string("DCK", k), value])
                })
                .collect(),
        )
    }
}

/// An `EFLv` node's effects.
/// `cs`: the file is Fireworks CS's.
pub fn read_list(efl: &Node, cs: bool) -> Vec<EffectEntry> {
    let entries = efl.children_tagged("EPS").map(EffectEntry::read);
    entries
        .map(|mut e| {
            e.resolve_blend(cs);
            e
        })
        .collect()
}

/// An `EFLv` node for `list`, keeping `previous`'s other children (`CATs`/`INMs`, the list's
/// preset name) when there was one.
/// `cs`: the file is Fireworks CS's.
pub fn write_list(list: &[EffectEntry], previous: Option<&Node>, cs: bool) -> Node {
    let mut children: Vec<Node> = match previous {
        Some(p) => p.children.iter().filter(|c| !c.is("EPS")).cloned().collect(),
        None => vec![Node::string("CAT", "UNUSED"), Node::string("INM", "UNUSED")],
    };
    children.extend(list.iter().map(|e| e.for_file(cs).write()));
    Node::vector("EFL", children)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_edits() {
        let mut e = EffectEntry::from_pairs(&[
            ("EffectIsVisible", "true"),
            ("EffectMoaID", "{d04ef8c0-71b3-11d1-8c8200a024cdc039}"),
            ("gaussian_blur_radius", "4"),
            ("name", "Gaussian Blur..."),
        ]);
        assert!(matches!(e.active(), Some(Effect::GaussianBlur { radius }) if *radius == 4.0));
        let back = EffectEntry::read(&e.write());
        assert_eq!(back, e);
        e.set("gaussian_blur_radius", "10");
        assert!(matches!(e.effect, Some(Effect::GaussianBlur { radius }) if radius == 10.0));
        e.set_visible(false);
        assert!(e.active().is_none());
        assert_eq!(e.name(), "Gaussian Blur...");
        // A list keeps its preset name and order.
        let efl = write_list(&[e.clone()], None, false);
        assert_eq!(read_list(&efl, false), vec![e]);
    }

    #[test]
    fn color_fill_keeps_the_version_of_its_blend_mode() {
        let fill = |mode: &str| {
            EffectEntry::from_pairs(&[
                ("EffectIsVisible", "true"),
                ("EffectMoaID", firecraft_raster::effects::COLOR_FILL),
                ("Color", "#c83c1e"),
                ("Opacity", "100"),
                ("Blendmode", mode),
            ])
        };
        // One number in the file; a marker only where the file's own Fireworks draws the other.
        for (mode, cs, marker) in [("13", false, true), ("13c", false, false), ("13", true, false), ("13c", true, true)] {
            let e = fill(mode);
            let stored = e.for_file(cs);
            assert_eq!(stored.get("Blendmode"), Some("13"));
            assert_eq!(stored.get(BLEND_VERSION).is_some(), marker, "{mode} {cs}");
            assert_eq!(read_list(&write_list(&[e.clone()], None, cs), cs), vec![e]);
        }
        // Erase too, which only Color Fill has twice.
        for (mode, cs, marker) in [("25", false, true), ("25c", false, false), ("25", true, false), ("25c", true, true)] {
            let e = fill(mode);
            let stored = e.for_file(cs);
            assert_eq!(stored.get("Blendmode"), Some("25"));
            assert_eq!(stored.get(BLEND_VERSION).is_some(), marker, "{mode} {cs}");
            assert_eq!(read_list(&write_list(&[e.clone()], None, cs), cs), vec![e]);
        }
        // Tint has two versions only as an object's blend mode.
        for mode in ["2", "29"] {
            assert_eq!(fill(mode).for_file(false), fill(mode));
            assert_eq!(read_list(&write_list(&[fill(mode)], None, false), false), vec![fill(mode)]);
        }
    }
}

/// Drop Shadow, Inner Shadow, the bevel family (Inner and Outer Bevel, Emboss, Glow) and Inner
/// Glow: the Live Effects whose sizes Fireworks MX scales with the object.
const SHADOWS: [&str; 2] = ["{a7944db8-6ce2-11d1-8c76000502701850}", "{5600f702-774c-11d3-baad0000861f4d01}"];
const BEVELS: [&str; 2] = ["{7fe61102-6ce2-11d1-8c76000502701850}", "{2ba87123-8220-11d3-baad0000861f4d01}"];

/// Scale the effects' sizes and turn their directions with the object, as Fireworks MX does
/// when an object is transformed with Scale Attributes (Numeric Transform, the Scale tool, Image
/// Size, an instance drawn at its matrix; measured 2026-12-15, docs/behavior/effects.md):
///
/// * sizes (shadow distance and softness; bevel width, softness and light distance; glow width,
///   softness and offset) by the square root of the area scale, √|det|, rounded to whole
///   pixels (half up: 2.5 to 3): 50% x 100% makes a softness of 4 into 3;
/// * a shadow's angle and a bevel's light angle follow the transformed direction (a shadow at
///   315° squeezed to 50% wide points at 297°; rotating 90° clockwise turns 315° to 225°,
///   flipping turns it to 225°), rounded to whole degrees. Fireworks MX writes a shadow's angle
///   as the direction's (-180, 180] angle plus 360 (so 0° comes out as 360), a light angle within
///   0..360; FireCraft writes the same.
///
/// Blurs, sharpening and the rest keep their values (Gaussian Blur's radius stays 8 at 50% in
/// Fireworks MX). A perspective transform leaves them all, as it leaves stroke widths.
///
/// FireCraft also scales the bundled plug-ins (Eye Candy 4000 LE, Splat LE; see
/// [`scale_plugin`]) and PS Live Effects ([`scale_psfx`]), which Fireworks MX and CS6 leave as
/// they were. [`scale_fireworks_effects`] leaves them too.
pub fn scale_effects(effects: &mut [EffectEntry], m: &firecraft_raster::transform::Affine) {
    scale_entries(effects, m, true);
}

/// [`scale_effects`] for drawing a symbol's contents in an instance: only the effects Fireworks
/// scales, so files look as they do there.
pub fn scale_fireworks_effects(effects: &mut [EffectEntry], m: &firecraft_raster::transform::Affine) {
    scale_entries(effects, m, false);
}

fn scale_entries(effects: &mut [EffectEntry], m: &firecraft_raster::transform::Affine, additions: bool) {
    if !m.is_affine() {
        return;
    }
    let k = m.scale();
    let resize = (k - 1.0).abs() > 1e-9;
    // A positive uniform scale keeps directions.
    let turns = !(m.b.abs() < 1e-12 && m.c.abs() < 1e-12 && (m.a - m.d).abs() < 1e-12 && m.a > 0.0);
    if !resize && !turns {
        return;
    }
    // A direction in degrees (counter-clockwise, y up) through the linear part (y down).
    let turn = |degrees: f64| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (vx, vy) = (cos, -sin);
        let (x, y) = (m.a * vx + m.c * vy, m.b * vx + m.d * vy);
        (-y).atan2(x).to_degrees()
    };
    let whole = |v: f64| format!("{}", v.round() as i64);
    for e in effects.iter_mut() {
        let id = e.get("EffectMoaID").unwrap_or("").to_owned();
        let (sizes, angle, shadow): (&[&str], &str, bool) = if SHADOWS.contains(&id.as_str()) {
            (&["ShadowDistance", "ShadowBlur"], "ShadowAngle", true)
        } else if BEVELS.contains(&id.as_str()) {
            (
                &["BevelWidth", "AngleSoftness", "MaskSoftness", "LightDistance", "GlowStartDistance", "GlowWidth"],
                "LightAngle",
                false,
            )
        } else {
            if additions {
                let turn: Option<&dyn Fn(f64) -> f64> = if turns { Some(&turn) } else { None };
                if id == firecraft_raster::psfx::MOA {
                    scale_psfx(e, k, turn);
                } else {
                    scale_plugin(e, &id, k, turn);
                }
            }
            continue;
        };
        if resize {
            for key in sizes {
                if let Some(v) = e.get(key).and_then(|v| v.trim().parse::<f64>().ok()) {
                    e.set(key, whole(v * k));
                }
            }
        }
        if turns && let Some(a) = e.get(angle).and_then(|v| v.trim().parse::<f64>().ok()) {
            let to = turn(a);
            let to = if shadow { to + 360.0 } else { to.rem_euclid(360.0) };
            e.set(angle, whole(to));
        }
    }
}

/// A plug-in parameter's key as stored: `external_filter_key__Wdth`, or with the code in hex
/// (`external_filter_key__0x53636c20` for 'Scl ') when it isn't alphanumeric.
fn plugin_key(e: &EffectEntry, code: &str) -> Option<String> {
    let plain = format!("external_filter_key__{code}");
    let hex = format!(
        "external_filter_key__0x{}",
        code.bytes().map(|b| format!("{b:02x}")).collect::<String>()
    );
    [plain, hex].into_iter().find(|k| e.get(k).is_some())
}

fn unhex(hex: &str) -> Option<String> {
    let bytes: Option<Vec<u8>> = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok())
        .collect();
    String::from_utf8(bytes?).ok()
}

/// A FireCraft addition: the bundled plug-ins' sizes scale with the object (√|det|, kept to
/// two decimals as the plug-ins write them, within their own limits) and their directions turn
/// with it, as Fireworks MX does for its own effects:
///
/// * Bevel Boss: Bevel Width (1..500 px), and Smoothness, which is a blur of Smoothness / 5
///   pixels whatever the width; the light's Direction;
/// * Motion Trail: Length (1..1000 px), and Taper, which narrows the trail by so much a pixel, so
///   it goes the other way (stronger on a smaller object); Direction;
/// * Marble: Vein Size (3..1000 px);
/// * Edges: Edge Width (1..500 px), Margin (0..200 px), and Feature Size in the noise modes
///   (Lumpy, Rough, Torn Paper: their noise cells are 2 × Feature Size pixels; in the halftone
///   and Pixels modes the cells follow the Edge Width already); Direction.
///
/// Lengths keep their unit ("1.50 inches" at 50% is "0.75 inches"); limits apply to pixels.
/// Smoothness and Taper are kept to whole numbers within 0..100, as in the plug-ins' dialogs.
/// Random seeds, the other percentages and colours stay.
fn scale_plugin(e: &mut EffectEntry, id: &str, k: f64, turn: Option<&dyn Fn(f64) -> f64>) {
    use firecraft_raster::plugins::{BEVEL_BOSS, EDGES, MARBLE, MOTION_TRAIL};
    let (lengths, direction): (&[(&str, f64, f64)], bool) = match id {
        BEVEL_BOSS => (&[("Wdth", 1.0, 500.0)], true),
        MOTION_TRAIL => (&[("Lngt", 1.0, 1000.0)], true),
        MARBLE => (&[("FEsi", 3.0, 1000.0)], false),
        EDGES => (&[("Wdth", 1.0, 500.0), ("BrdT", 0.0, 200.0)], true),
        _ => return,
    };
    if (k - 1.0).abs() > 1e-9 {
        for &(code, lo, hi) in lengths {
            let Some(key) = plugin_key(e, code) else { continue };
            let value = e.get(&key).unwrap_or("").to_owned();
            let mut words = value.split_whitespace();
            let Some(text) = words.next().and_then(unhex) else { continue };
            let rest: Vec<&str> = words.collect();
            let Some((number, unit)) = text.split_once(' ') else { continue };
            let Ok(v) = number.parse::<f64>() else { continue };
            let mut to = v * k;
            if unit == "pixels" {
                to = to.clamp(lo, hi);
            }
            let text = format!("{to:.2} {unit}");
            let hex: String = text.bytes().map(|b| format!("{b:02x}")).collect();
            e.set(&key, std::iter::once(hex.as_str()).chain(rest).collect::<Vec<_>>().join(" "));
        }
        // The percentages that work in pixels. Both are formulas of the plug-ins' drawing
        // (docs/behavior/plugins.md): a Gaussian of sigma (Smoothness / 5 + 1) / 2√2, and a trail
        // narrowing by 1 + Taper / 5000 each pixel.
        let percent: Option<(&str, &dyn Fn(f64) -> f64)> = match id {
            BEVEL_BOSS => Some(("Smth", &|v| 5.0 * (k * (v / 5.0 + 1.0) - 1.0))),
            MOTION_TRAIL => Some(("TApe", &|v| 5000.0 * (((v / 5000.0).ln_1p() / k).exp() - 1.0))),
            _ => None,
        };
        if let Some((code, to)) = percent
            && let Some(key) = plugin_key(e, code)
            && let Some(v) = e.get(&key).and_then(|v| v.trim().parse::<f64>().ok())
            && v > 0.0
        {
            e.set(&key, format!("{}", to(v).clamp(0.0, 100.0).round() as i64));
        }
        // Edges' Feature Size sizes the noise only in the noise modes.
        if id == EDGES
            && let Some(mode) = plugin_key(e, "Edg ").and_then(|key| e.get(&key)?.split_whitespace().nth(1).and_then(unhex))
            && matches!(mode.as_str(), "edM0" | "edM1" | "edM6")
            && let Some(key) = plugin_key(e, "Scl ")
            && let Some(v) = e.get(&key).and_then(|v| v.trim().parse::<f64>().ok())
        {
            let to = ((v * k).max(0.2) * 100.0).round() / 100.0;
            e.set(&key, format!("{to}"));
        }
    }
    if direction
        && let Some(turn) = turn
        && let Some(key) = plugin_key(e, "Drct")
        && let Some(a) = e.get(&key).and_then(|v| v.trim().parse::<f64>().ok())
    {
        let to = turn(a).rem_euclid(360.0);
        let to = if to.round() >= 360.0 { 0.0 } else { to };
        e.set(&key, format!("{}", to.round() as i64));
    }
}

/// A FireCraft addition (CS6 leaves them): PS Live Effects' sizes scale with the object (√|det|,
/// whole pixels with halves up, as the other Live Effects and CS6's own dialog, within its
/// ranges), and their angles turn with it:
///
/// * shadows: distance, size; the angle unless it uses the global light;
/// * glows: size; bevel and emboss: size, soften, and the angle as for shadows;
/// * satin: distance, size, angle; stroke: size (at least 1 px);
/// * pattern overlay: its offset, and its Scale, which is what sizes the pattern's pixels;
/// * gradient overlay: the angle (its size and offset are already percentages of the object).
///
/// Other percentages, altitude and colors stay. Sub-effects that are off scale too, so switching
/// one on later fits. Fields that don't change keep their stored text.
fn scale_psfx(e: &mut EffectEntry, k: f64, turn: Option<&dyn Fn(f64) -> f64>) {
    use firecraft_raster::psfx::{NAMES, Record};
    let resize = (k - 1.0).abs() > 1e-9;
    for name in NAMES {
        let Some(text) = e.get(name).filter(|t| !t.is_empty()) else { continue };
        let mut r = Record::parse(name, text);
        let before = r.clone();
        let sizes: &[(&str, f64, f64)] = match name {
            "dropShadow" | "innerShadow" => &[("distance", 0.0, 1000.0), ("blur", 0.0, 250.0)],
            "bevelEmboss" => &[("blur", 0.0, 250.0), ("softness", 0.0, 16.0)],
            "satin" => &[("distance", 1.0, 250.0), ("blur", 0.0, 250.0)],
            "patternFill" => &[
                ("scale", 1.0, 1000.0),
                ("horizontal", -1000.0, 1000.0),
                ("vertical", -1000.0, 1000.0),
            ],
            "stroke" => &[("size", 1.0, 250.0)],
            _ => &[],
        };
        if resize {
            for &(field, lo, hi) in sizes {
                if let Some(v) = r.get(field).and_then(|t| t.trim().parse::<f64>().ok()) {
                    r.set(field, &format!("{:.6}", (v * k).round().clamp(lo, hi)));
                }
            }
            if matches!(name, "outerGlow" | "innerGlow") && r.get("params").is_some_and(|t| t.contains(':')) {
                let mut g = r.glow();
                g[2] = (g[2] * k).round().clamp(0.0, 250.0);
                r.set_glow(g);
            }
        }
        if let Some(turn) = turn {
            let field = match name {
                "dropShadow" | "innerShadow" | "bevelEmboss" if !r.flag("useGlobalAngle") => "localLightingAngle",
                "satin" => "localLightingAngle",
                "gradientFill" => "angle",
                _ => "",
            };
            if let Some(a) = r.get(field).and_then(|t| t.trim().parse::<f64>().ok()) {
                // CS6's dialog has -180..180 degrees.
                let to = turn(a).round();
                r.set(field, &format!("{:.6}", if to <= -180.0 { to + 360.0 } else { to }));
            }
        }
        if r != before {
            e.set(name, r.text());
        }
    }
}

#[cfg(test)]
mod scale_tests {
    use super::*;
    use firecraft_raster::transform::Affine;

    fn shadow(angle: &str) -> EffectEntry {
        EffectEntry::from_pairs(&[
            ("EffectMoaID", "{a7944db8-6ce2-11d1-8c76000502701850}"),
            ("ShadowDistance", "8"),
            ("ShadowBlur", "4"),
            ("ShadowAngle", angle),
        ])
    }

    fn bevel() -> EffectEntry {
        EffectEntry::from_pairs(&[
            ("EffectMoaID", "{7fe61102-6ce2-11d1-8c76000502701850}"),
            ("BevelType", "4"),
            ("BevelWidth", "10"),
            ("AngleSoftness", "25"),
            ("LightDistance", "100"),
            ("LightAngle", "135"),
            ("GlowWidth", "8"),
            ("MaskSoftness", "6"),
            ("GlowStartDistance", "4"),
            ("BevelContrast", "75"),
        ])
    }

    fn scaled(mut e: EffectEntry, m: Affine, keys: &[&str]) -> Vec<String> {
        scale_effects(std::slice::from_mut(&mut e), &m);
        keys.iter().map(|k| e.get(k).unwrap_or("-").to_owned()).collect()
    }

    fn scale(sx: f64, sy: f64) -> Affine {
        Affine { a: sx, d: sy, ..Affine::IDENTITY }
    }

    /// Clockwise on screen, as Numeric Transform turns.
    fn rotate(degrees: f64) -> Affine {
        let (s, c) = degrees.to_radians().sin_cos();
        Affine { a: c, b: s, c: -s, d: c, ..Affine::IDENTITY }
    }

    const SHADOW: [&str; 3] = ["ShadowDistance", "ShadowBlur", "ShadowAngle"];
    const BEVEL: [&str; 7] = ["BevelWidth", "AngleSoftness", "LightDistance", "LightAngle", "GlowWidth", "MaskSoftness", "GlowStartDistance"];

    #[test]
    fn effects_scale_as_in_fireworks_mx() {
        // Fireworks MX's values, measured with dom.scaleSelection / rotateSelection /
        // reflectSelection and "transformAttributes" (probes/effect_scale).
        assert_eq!(scaled(shadow("315"), scale(0.5, 0.5), &SHADOW), ["4", "2", "315"]);
        assert_eq!(scaled(shadow("315"), scale(0.5, 1.0), &SHADOW), ["6", "3", "297"]);
        assert_eq!(scaled(shadow("315"), scale(2.0, 2.0), &SHADOW), ["16", "8", "315"]);
        assert_eq!(scaled(shadow("315"), rotate(90.0), &SHADOW), ["8", "4", "225"]);
        assert_eq!(scaled(shadow("315"), scale(-1.0, 1.0), &SHADOW), ["8", "4", "225"]);
        // A shadow's angle comes out plus 360 (10 px at 0° squeezed: 7 px at "360").
        let mut e = shadow("0");
        e.set("ShadowDistance", "10");
        assert_eq!(scaled(e.clone(), scale(0.5, 1.0), &SHADOW), ["7", "3", "360"]);
        e.set("ShadowAngle", "90");
        assert_eq!(scaled(e, scale(0.5, 1.0), &SHADOW)[2], "450");
        assert_eq!(scaled(bevel(), scale(0.5, 0.5), &BEVEL), ["5", "13", "50", "135", "4", "3", "2"]);
        assert_eq!(scaled(bevel(), scale(0.5, 1.0), &BEVEL), ["7", "18", "71", "117", "6", "4", "3"]);
        assert_eq!(scaled(bevel(), scale(2.0, 2.0), &BEVEL), ["20", "50", "200", "135", "16", "12", "8"]);
        assert_eq!(scaled(bevel(), rotate(90.0), &BEVEL)[3], "45");
        assert_eq!(scaled(bevel(), scale(1.0, -1.0), &BEVEL)[3], "225");
    }

    #[test]
    fn blurs_and_moves_keep_their_values() {
        let blur = EffectEntry::from_pairs(&[
            ("EffectMoaID", "{d04ef8c0-71b3-11d1-8c8200a024cdc039}"),
            ("gaussian_blur_radius", "8"),
        ]);
        assert_eq!(scaled(blur, scale(0.5, 0.5), &["gaussian_blur_radius"]), ["8"]);
        let mut e = shadow("315.4");
        e.set("ShadowDistance", "7.5");
        let moved = Affine { e: 10.0, f: 20.0, ..Affine::IDENTITY };
        assert_eq!(scaled(e, moved, &SHADOW), ["7.5", "4", "315.4"]);
    }

    fn hex(t: &str) -> String {
        t.bytes().map(|b| format!("{b:02x}")).collect()
    }

    fn pixels(e: &EffectEntry, key: &str) -> Option<String> {
        e.get(key)?.split_whitespace().next().and_then(unhex)
    }

    #[test]
    fn plugins_scale_and_turn_too() {
        // A FireCraft addition: Fireworks MX leaves these as they were.
        let bevel = EffectEntry::from_pairs(&[
            ("EffectMoaID", firecraft_raster::plugins::BEVEL_BOSS),
            ("external_filter_key__Wdth", &format!("{} 0", hex("10.00 pixels"))),
            ("external_filter_key__Drct", "135"),
            ("external_filter_key__INcl", "45"),
        ]);
        let mut e = bevel.clone();
        scale_effects(std::slice::from_mut(&mut e), &scale(0.5, 0.5));
        assert_eq!(pixels(&e, "external_filter_key__Wdth").as_deref(), Some("5.00 pixels"));
        // The second word of the value stays.
        assert!(e.get("external_filter_key__Wdth").is_some_and(|v| v.ends_with(" 0")));
        assert_eq!(e.get("external_filter_key__Drct"), Some("135"));
        assert_eq!(e.get("external_filter_key__INcl"), Some("45"));
        // Within the plug-in's limits: 1 px at most down to 1.
        let mut e = bevel.clone();
        scale_effects(std::slice::from_mut(&mut e), &scale(0.05, 0.05));
        assert_eq!(pixels(&e, "external_filter_key__Wdth").as_deref(), Some("1.00 pixels"));
        let mut e = bevel;
        scale_effects(std::slice::from_mut(&mut e), &rotate(90.0));
        assert_eq!(e.get("external_filter_key__Drct"), Some("45"));
        assert_eq!(pixels(&e, "external_filter_key__Wdth").as_deref(), Some("10.00 pixels"));

        // Motion Trail: other units keep theirs; a flip mirrors the direction.
        let mut trail = EffectEntry::from_pairs(&[
            ("EffectMoaID", firecraft_raster::plugins::MOTION_TRAIL),
            ("external_filter_key__Lngt", &format!("{} 0", hex("1.50 inches"))),
            ("external_filter_key__Drct", "30"),
        ]);
        scale_effects(std::slice::from_mut(&mut trail), &scale(-0.5, 0.5));
        assert_eq!(pixels(&trail, "external_filter_key__Lngt").as_deref(), Some("0.75 inches"));
        assert_eq!(trail.get("external_filter_key__Drct"), Some("150"));

        // Edges: Feature Size scales in the noise modes only.
        let edges = |mode: &str| {
            EffectEntry::from_pairs(&[
                ("EffectMoaID", firecraft_raster::plugins::EDGES),
                ("external_filter_key__Wdth", &format!("{} 0", hex("12.00 pixels"))),
                ("external_filter_key__BrdT", &format!("{} 0", hex("3.00 pixels"))),
                ("external_filter_key__0x53636c20", "20"),
                ("external_filter_key__0x45646720", &format!("45646d6f {}", hex(mode))),
                ("external_filter_key__Drct", "45.5"),
            ])
        };
        let mut lumpy = edges("edM0");
        scale_effects(std::slice::from_mut(&mut lumpy), &scale(2.0, 2.0));
        assert_eq!(pixels(&lumpy, "external_filter_key__Wdth").as_deref(), Some("24.00 pixels"));
        assert_eq!(pixels(&lumpy, "external_filter_key__BrdT").as_deref(), Some("6.00 pixels"));
        assert_eq!(lumpy.get("external_filter_key__0x53636c20"), Some("40"));
        // A uniform scale doesn't turn, so the direction is left exactly as it was.
        assert_eq!(lumpy.get("external_filter_key__Drct"), Some("45.5"));
        let mut dots = edges("edM3");
        scale_effects(std::slice::from_mut(&mut dots), &scale(2.0, 2.0));
        assert_eq!(dots.get("external_filter_key__0x53636c20"), Some("20"));

        // Marble's vein size.
        let mut marble = EffectEntry::from_pairs(&[
            ("EffectMoaID", firecraft_raster::plugins::MARBLE),
            ("external_filter_key__FEsi", &format!("{} 0", hex("50.00 pixels"))),
        ]);
        scale_effects(std::slice::from_mut(&mut marble), &scale(0.5, 1.0));
        assert_eq!(pixels(&marble, "external_filter_key__FEsi").as_deref(), Some("35.36 pixels"));
    }

    /// Smoothness and Taper work in pixels: an object at half size with the scaled values looks
    /// like the full-size one shrunk, and not with them left as they were.
    #[test]
    fn smoothness_and_taper_keep_the_look() {
        use firecraft_raster::plugins::{BEVEL_BOSS, MOTION_TRAIL};
        use firecraft_raster::{ColorMath, Rgba, RgbaImage};
        let bevel = EffectEntry::from_pairs(&[
            ("EffectMoaID", BEVEL_BOSS),
            ("external_filter_key__Wdth", &format!("{} 0", hex("40.00 pixels"))),
            ("external_filter_key__Smth", "60"),
        ]);
        let trail = EffectEntry::from_pairs(&[
            ("EffectMoaID", MOTION_TRAIL),
            ("external_filter_key__Lngt", &format!("{} 0", hex("160.00 pixels"))),
            ("external_filter_key__TApe", "40"),
            ("external_filter_key__Drct", "0"),
        ]);
        // A disc of radius 60 px at full size, left of the middle.
        let draw = |e: &EffectEntry, k: f64| {
            let (w, h) = ((400.0 * k) as u32, (200.0 * k) as u32);
            let mut img = RgbaImage::new(w, h, Rgba::TRANSPARENT);
            for (x, y) in (0..i64::from(h)).flat_map(|y| (0..i64::from(w)).map(move |x| (x, y))) {
                let (dx, dy) = ((x as f64 + 0.5) / k - 100.0, (y as f64 + 0.5) / k - 100.0);
                if dx.hypot(dy) < 60.0 {
                    img.set(x, y, Rgba::new(90, 120, 200, 255));
                }
            }
            let effect = e.effect().unwrap_or_else(|| panic!("an effect"));
            effect.apply_with(&mut img, ColorMath::Classic);
            img
        };
        for (effect, key, scaled) in
            [(bevel, "external_filter_key__Smth", "28"), (trail, "external_filter_key__TApe", "80")]
        {
            let full = draw(&effect, 1.0);
            let mut half = effect.clone();
            scale_effects(std::slice::from_mut(&mut half), &scale(0.5, 0.5));
            assert_eq!(half.get(key), Some(scaled));
            let mut left = half.clone();
            left.set(key, effect.get(key).unwrap_or(""));
            // The mean difference from the full-size picture shrunk (premultiplied averages).
            let off = |e: &EffectEntry| {
                let small = draw(e, 0.5);
                let mut sum = 0.0;
                for (x, y) in (0..100).flat_map(|y| (0..200).map(move |x| (x, y))) {
                    let level = |p: Rgba| [p.r, p.g, p.b, 255].map(|c| f64::from(c) * f64::from(p.a) / 255.0);
                    let mut mean = [0.0; 4];
                    for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let p = full.get(2 * x + i, 2 * y + j).unwrap_or(Rgba::TRANSPARENT);
                        for (m, v) in mean.iter_mut().zip(level(p)) {
                            *m += v / 4.0;
                        }
                    }
                    let p = level(small.get(x, y).unwrap_or(Rgba::TRANSPARENT));
                    sum += mean.iter().zip(p).map(|(a, b)| (a - b).abs()).sum::<f64>();
                }
                sum / 20_000.0
            };
            let (with, without) = (off(&half), off(&left));
            println!("{key}: {with:.3} scaled, {without:.3} left as it was");
            assert!(with * 2.0 < without, "{key}: {with} {without}");
        }
        // Within the dialogs' range; nothing to scale stays nothing.
        let mut none = EffectEntry::from_pairs(&[("EffectMoaID", BEVEL_BOSS), ("external_filter_key__Smth", "0")]);
        scale_effects(std::slice::from_mut(&mut none), &scale(3.0, 3.0));
        assert_eq!(none.get("external_filter_key__Smth"), Some("0"));
        let mut most = EffectEntry::from_pairs(&[("EffectMoaID", BEVEL_BOSS), ("external_filter_key__Smth", "50")]);
        scale_effects(std::slice::from_mut(&mut most), &scale(3.0, 3.0));
        assert_eq!(most.get("external_filter_key__Smth"), Some("100"));
    }

    fn ps_live() -> EffectEntry {
        let mut e = EffectEntry::from_pairs(&[("EffectMoaID", firecraft_raster::psfx::MOA)]);
        for (name, record) in firecraft_raster::psfx::DEFAULTS {
            e.set(name, record);
        }
        e
    }

    fn ps_field(e: &EffectEntry, name: &str, field: &str) -> f64 {
        firecraft_raster::psfx::Record::parse(name, e.get(name).unwrap_or("")).num(field, f64::NAN)
    }

    #[test]
    fn ps_live_effects_scale_and_turn_too() {
        // A FireCraft addition: CS6 leaves them as they were.
        let mut e = ps_live();
        scale_effects(std::slice::from_mut(&mut e), &scale(3.0, 3.0));
        assert_eq!(ps_field(&e, "dropShadow", "distance"), 15.0);
        assert_eq!(ps_field(&e, "dropShadow", "blur"), 15.0);
        assert_eq!(ps_field(&e, "dropShadow", "opacity"), 75.0);
        assert!(e.get("outerGlow").is_some_and(|t| t.contains("75.000000:0.000000:15.000000:0.000000:0.000000:50.000000")));
        assert_eq!(ps_field(&e, "bevelEmboss", "blur"), 15.0);
        assert_eq!(ps_field(&e, "bevelEmboss", "strengthRatio"), 100.0);
        assert_eq!(ps_field(&e, "satin", "distance"), 33.0);
        assert_eq!(ps_field(&e, "stroke", "size"), 9.0);
        assert_eq!(ps_field(&e, "patternFill", "scale"), 300.0);
        // The gradient's scale is a percentage of the object already.
        assert_eq!(ps_field(&e, "gradientFill", "scale"), 100.0);
        // Untouched records keep their text, and so does everything after a field that changed.
        assert_eq!(e.get("solidFill"), ps_live().get("solidFill"));
        assert!(e.get("stroke").is_some_and(|t| t.ends_with("&outsetFrame&solidColor&")));
        // A stroke stays at least a pixel wide.
        let mut e = ps_live();
        scale_effects(std::slice::from_mut(&mut e), &scale(0.05, 0.05));
        assert_eq!(ps_field(&e, "stroke", "size"), 1.0);
        // Angles turn, except the global light's.
        let mut e = ps_live();
        let local = e.get("innerShadow").unwrap_or("").replacen("0&75.000000&1&", "0&75.000000&0&", 1);
        e.set("innerShadow", local);
        scale_effects(std::slice::from_mut(&mut e), &rotate(90.0));
        assert_eq!(ps_field(&e, "dropShadow", "localLightingAngle"), 120.0);
        assert_eq!(ps_field(&e, "innerShadow", "localLightingAngle"), 30.0);
        assert_eq!(ps_field(&e, "gradientFill", "angle"), 0.0);
        assert_eq!(ps_field(&e, "innerShadow", "distance"), 5.0);
    }

    #[test]
    fn instances_scale_only_what_fireworks_scales() {
        // MX and CS6 measured: at 50% a symbol's Drop Shadow halves, its plug-ins and PS Live
        // Effects keep their values.
        let trail = EffectEntry::from_pairs(&[
            ("EffectMoaID", firecraft_raster::plugins::MOTION_TRAIL),
            ("external_filter_key__Lngt", &format!("{} 0", hex("40.00 pixels"))),
            ("external_filter_key__Drct", "30"),
        ]);
        let mut all = [shadow("315"), trail.clone(), ps_live()];
        scale_fireworks_effects(&mut all, &scale(0.5, 0.5).then(&rotate(90.0)));
        assert_eq!(all[0].get("ShadowDistance"), Some("4"));
        assert_eq!(all[1].get("external_filter_key__Lngt"), trail.get("external_filter_key__Lngt"));
        assert_eq!(all[1].get("external_filter_key__Drct"), Some("30"));
        for (name, record) in firecraft_raster::psfx::DEFAULTS {
            assert_eq!(all[2].get(name), Some(record));
        }
    }
}
