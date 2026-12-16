//! An object's Live Effects list as stored by Fireworks (`EFLv` > `EPSv` per effect > `DCEv`
//! key/value pairs), with what FireCraft renders for each.
//!
//! The stored parameters are the source of truth: editing changes them and re-parses the
//! rendered effect, and saving writes them back in their original order, so effects FireCraft
//! doesn't render (or render yet) survive untouched.

use std::collections::HashMap;

use firecraft_fwpng::{Kind, Node};
use firecraft_raster::effects::Effect;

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
pub fn read_list(efl: &Node) -> Vec<EffectEntry> {
    efl.children_tagged("EPS").map(EffectEntry::read).collect()
}

/// An `EFLv` node for `list`, keeping `previous`'s other children (`CATs`/`INMs`, the list's
/// preset name) when there was one.
pub fn write_list(list: &[EffectEntry], previous: Option<&Node>) -> Node {
    let mut children: Vec<Node> = match previous {
        Some(p) => p.children.iter().filter(|c| !c.is("EPS")).cloned().collect(),
        None => vec![Node::string("CAT", "UNUSED"), Node::string("INM", "UNUSED")],
    };
    children.extend(list.iter().map(EffectEntry::write));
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
        let efl = write_list(&[e.clone()], None);
        assert_eq!(read_list(&efl), vec![e]);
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
/// Blurs, sharpening, plug-ins and the rest keep their values (Gaussian Blur's radius stays 8 at
/// 50% in Fireworks MX). A perspective transform leaves them all, as it leaves stroke widths.
pub fn scale_effects(effects: &mut [EffectEntry], m: &firecraft_raster::transform::Affine) {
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
}
