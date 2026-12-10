//! Probe sheet for PS Live Effects (Fireworks CS's layer styles): psfx_probe <out.png> [kernel|grad|grad2|satin|bevel]
//!
//! One cell per case (180 x 180), each a bitmap of the same content: a disc of varied colour
//! with a soft edge on its right half and a half-transparent square stuck to its lower left.
//! Each cell's PS Live Effect has one sub-effect on (a few cases combine two) with the settings
//! listed in `CASES`. Re-save through tools/fwcs6-oracle/cs6_inspect.sh for CS6's render, then
//! compare with `cell_compare cs6_<out.png> 180 180`. Cell grid printed on stdout.
use firecraft_doc::{Bitmap, Document, EffectEntry, EffectParam, Element, ElementKind};
use firecraft_raster::psfx::{NAMES, Record, default_record};
use firecraft_raster::{Rgba, RgbaImage};

const N: u32 = 100;
const CELL: u32 = 180;
const COLS: u32 = 6;

/// (label, [(sub-effect, [(field, value)])]); listed sub-effects are switched on.
type Case = (&'static str, &'static [(&'static str, &'static [(&'static str, &'static str)])]);

const RED: &str = "RGBColor;255.000000;0.000000;0.000000";
const BLUE: &str = "RGBColor;0.000000;0.000000;255.000000";
const GAUSS: &str = "9$$0.000000;0.000000;1$32.000000;7.000000;1$64.000000;38.000000;1$96.000000;101.000000;1$128.000000;166.000000;1$159.000000;209.000000;1$191.000000;235.000000;1$223.000000;248.000000;1$255.000000;255.000000;1";

const CASES: &[Case] = &[
    ("drop default", &[("dropShadow", &[])]),
    (
        "drop 10/30 size 12 spread 30 normal red",
        &[(
            "dropShadow",
            &[
                ("distance", "10.000000"),
                ("useGlobalAngle", "0"),
                ("localLightingAngle", "30.000000"),
                ("blur", "12.000000"),
                ("chokeMatte", "30.000000"),
                ("mode", "normal"),
                ("color", RED),
                ("opacity", "100.000000"),
            ],
        )],
    ),
    ("drop size 0", &[("dropShadow", &[("blur", "0.000000"), ("opacity", "100.000000")])]),
    ("drop size 1", &[("dropShadow", &[("blur", "1.000000"), ("opacity", "100.000000")])]),
    ("drop size 2", &[("dropShadow", &[("blur", "2.000000"), ("opacity", "100.000000")])]),
    ("drop contour gauss", &[("dropShadow", &[("transferSpec", GAUSS), ("blur", "10.000000")])]),
    ("inner shadow default", &[("innerShadow", &[])]),
    (
        "inner shadow 8/-45 size 10 choke 40",
        &[(
            "innerShadow",
            &[
                ("distance", "8.000000"),
                ("useGlobalAngle", "0"),
                ("localLightingAngle", "-45.000000"),
                ("blur", "10.000000"),
                ("chokeMatte", "40.000000"),
                ("opacity", "100.000000"),
                ("mode", "normal"),
                ("color", BLUE),
            ],
        )],
    ),
    ("outer glow default", &[("outerGlow", &[])]),
    (
        "outer glow 15 spread 20 range 80 normal blue",
        &[(
            "outerGlow",
            &[
                ("params", "100.000000:20.000000:15.000000:0.000000:0.000000:80.000000"),
                ("mode", "normal"),
                ("color", BLUE),
            ],
        )],
    ),
    (
        "outer glow precise 8",
        &[(
            "outerGlow",
            &[
                ("params", "100.000000:0.000000:8.000000:0.000000:0.000000:50.000000"),
                ("glowTechnique", "preciseMatte"),
                ("mode", "normal"),
                ("color", RED),
            ],
        )],
    ),
    ("inner glow default", &[("innerGlow", &[])]),
    (
        "inner glow center 12 range 70 normal red",
        &[(
            "innerGlow",
            &[
                ("params", "100.000000:0.000000:12.000000:0.000000:0.000000:70.000000"),
                ("innerGlowSource", "centerGlow"),
                ("mode", "normal"),
                ("color", RED),
            ],
        )],
    ),
    (
        "inner glow edge 10 normal blue",
        &[(
            "innerGlow",
            &[
                ("params", "100.000000:0.000000:10.000000:0.000000:0.000000:50.000000"),
                ("mode", "normal"),
                ("color", BLUE),
            ],
        )],
    ),
    ("bevel inner default", &[("bevelEmboss", &[])]),
    ("bevel outer", &[("bevelEmboss", &[("bevelStyle", "outerBevel")])]),
    ("bevel emboss", &[("bevelEmboss", &[("bevelStyle", "emboss")])]),
    ("bevel pillow", &[("bevelEmboss", &[("bevelStyle", "pillowEmboss")])]),
    (
        "bevel chisel hard 8",
        &[("bevelEmboss", &[("bevelTechnique", "preciseMatte"), ("blur", "8.000000")])],
    ),
    (
        "bevel down size 10 soften 4",
        &[(
            "bevelEmboss",
            &[("bevelDirection", "stampIn"), ("blur", "10.000000"), ("softness", "4.000000")],
        )],
    ),
    ("satin default", &[("satin", &[])]),
    (
        "satin invert 20 size 8 normal blue 100",
        &[(
            "satin",
            &[
                ("invert", "1"),
                ("distance", "20.000000"),
                ("blur", "8.000000"),
                ("mode", "normal"),
                ("color", BLUE),
                ("opacity", "100.000000"),
            ],
        )],
    ),
    ("color overlay multiply 60", &[("solidFill", &[("mode", "multiply"), ("opacity", "60.000000")])]),
    ("gradient radial 50", &[("gradientFill", &[("type", "radial"), ("opacity", "50.000000")])]),
    (
        "gradient 30 reverse scale 150",
        &[("gradientFill", &[("angle", "30.000000"), ("reverse", "1"), ("scale", "150.000000")])],
    ),
    ("stroke outside 3", &[("stroke", &[])]),
    ("stroke inside 4", &[("stroke", &[("size", "4.000000"), ("style", "insetFrame")])]),
    (
        "stroke center 6 multiply",
        &[("stroke", &[("size", "6.000000"), ("style", "centeredFrame"), ("mode", "multiply")])],
    ),
    ("pattern", &[("patternFill", &[])]),
    (
        "drop + stroke",
        &[("dropShadow", &[("opacity", "100.000000")]), ("stroke", &[("size", "6.000000")])],
    ),
    (
        "outer glow + stroke",
        &[("outerGlow", &[("params", "100.000000:0.000000:8.000000:0.000000:0.000000:50.000000")]), ("stroke", &[])],
    ),
    (
        "inner shadow + color overlay",
        &[("innerShadow", &[("opacity", "100.000000")]), ("solidFill", &[("opacity", "50.000000")])],
    ),
    (
        "drop conceal off",
        &[("dropShadow", &[("layerConceals", "0"), ("opacity", "100.000000"), ("distance", "0.000000")])],
    ),
    (
        "drop noise 40",
        &[("dropShadow", &[("noise", "40.000000"), ("opacity", "100.000000")])],
    ),
    (
        "bevel 30 depth 300 alt 60",
        &[(
            "bevelEmboss",
            &[("blur", "15.000000"), ("strengthRatio", "300.000000"), ("localLightingAltitude", "60.000000")],
        )],
    ),
    (
        "inner glow precise 6",
        &[(
            "innerGlow",
            &[
                ("params", "100.000000:0.000000:6.000000:0.000000:0.000000:50.000000"),
                ("glowTechnique", "preciseMatte"),
                ("mode", "normal"),
                ("color", RED),
            ],
        )],
    ),
];

fn content() -> RgbaImage {
    let mut img = RgbaImage::new(N, N, Rgba::TRANSPARENT);
    let c = 52.0f32;
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let r = (fx - c).hypot(fy - 46.0);
            // Hard edge on the left half, a 10-pixel ramp on the right half.
            let a = if fx < c {
                (34.0 - r + 0.5).clamp(0.0, 1.0) * 255.0
            } else {
                ((40.0 - r) / 10.0).clamp(0.0, 1.0) * 255.0
            };
            let (mut a, mut col) = (a, [(x * 2 + 40) as u8, (y * 2 + 30) as u8, (200 - x) as u8]);
            // Half-transparent square at the lower left.
            if (6..34).contains(&x) && (62..94).contains(&y) && a < 128.0 {
                a = 128.0;
                col = [230, 200, 40];
            }
            let a = a.round() as u8;
            if a > 0 {
                img.set(x as i64, y as i64, Rgba::new(col[0], col[1], col[2], a));
            }
        }
    }
    img
}

/// A case as owned data: (label, [(sub-effect, [(field, value)])]).
type Owned = (String, Vec<(String, Vec<(String, String)>)>);

fn owned(c: &Case) -> Owned {
    (
        c.0.to_owned(),
        c.1.iter()
            .map(|(n, f)| (n.to_string(), f.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()))
            .collect(),
    )
}

/// The `kernel` set: a 40 x 40 opaque grey square, distance 0, opacity 100, normal mode, one
/// parameter swept per group (blur sizes, spread/choke, glow range and technique).
fn kernel_cases() -> Vec<Owned> {
    let mut v: Vec<Owned> = Vec::new();
    let f = |k: &str, x: String| (k.to_owned(), x);
    let n = |x: f64| format!("{x:.6}");
    let shadow = |size: f64, choke: f64| {
        vec![
            f("distance", n(0.0)),
            f("blur", n(size)),
            f("chokeMatte", n(choke)),
            f("opacity", n(100.0)),
            f("mode", "normal".into()),
            f("layerConceals", "0".into()),
        ]
    };
    let glow = |size: f64, choke: f64, range: f64, tech: &str| {
        vec![
            f("params", format!("{}:{}:{}:0.000000:0.000000:{}", n(100.0), n(choke), n(size), n(range))),
            f("glowTechnique", tech.into()),
            f("mode", "normal".into()),
            f("color", "RGBColor;0.000000;0.000000;0.000000".into()),
        ]
    };
    for s in [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 7.0, 10.0, 15.0, 20.0, 30.0, 50.0] {
        v.push((format!("drop size {s}"), vec![("dropShadow".into(), shadow(s, 0.0))]));
    }
    for c in [10.0, 25.0, 50.0, 75.0, 90.0, 100.0] {
        v.push((format!("drop size 10 spread {c}"), vec![("dropShadow".into(), shadow(10.0, c))]));
    }
    for s in [1.0, 2.0, 5.0, 10.0, 20.0, 50.0] {
        v.push((format!("inner shadow size {s}"), vec![("innerShadow".into(), shadow(s, 0.0))]));
    }
    for (s, c, r, t) in [
        (5.0, 0.0, 50.0, "softMatte"),
        (10.0, 0.0, 50.0, "softMatte"),
        (10.0, 0.0, 100.0, "softMatte"),
        (10.0, 0.0, 25.0, "softMatte"),
        (10.0, 50.0, 50.0, "softMatte"),
        (10.0, 0.0, 50.0, "preciseMatte"),
        (10.0, 0.0, 100.0, "preciseMatte"),
        (10.0, 0.0, 25.0, "preciseMatte"),
        (5.0, 40.0, 70.0, "preciseMatte"),
    ] {
        v.push((format!("outer glow {s} spread {c} range {r} {t}"), vec![("outerGlow".into(), glow(s, c, r, t))]));
        v.push((format!("inner glow {s} choke {c} range {r} {t}"), vec![("innerGlow".into(), glow(s, c, r, t))]));
    }
    for (s, st) in [(1.0, "outsetFrame"), (3.0, "outsetFrame"), (10.0, "outsetFrame"), (3.0, "insetFrame"), (5.0, "centeredFrame"), (10.0, "insetFrame")] {
        v.push((
            format!("stroke {s} {st}"),
            vec![("stroke".into(), vec![f("size", n(s)), f("style", st.into()), f("color", "RGBColor;0.000000;0.000000;0.000000".into())])],
        ));
    }
    v
}

/// The `grad` set: gradient overlays (opacity 100, normal) on a 160 x 20 bar (rows 0-1) and a
/// 100 x 100 square (other rows).
fn grad_cases() -> Vec<Owned> {
    let f = |k: &str, x: &str| (k.to_owned(), x.to_owned());
    let g = |stops: &str| format!("Custom,customStops,4096.000000${stops}");
    let bw = "RGBColor;0.000000;0.000000;0.000000";
    let wh = "RGBColor;255.000000;255.000000;255.000000";
    let two = |mid: u32| g(&format!("2$2,0${mid}$userStop${bw},4096$50$userStop${wh},100.000000$0$50,100.000000$4096$50"));
    let mut v: Vec<Owned> = Vec::new();
    let mut add = |label: &str, fields: Vec<(String, String)>| v.push((label.to_owned(), vec![("gradientFill".to_owned(), fields)]));
    let base = |extra: Vec<(String, String)>| {
        let mut x = vec![f("angle", "0.000000"), f("gradient", &two(50))];
        x.extend(extra);
        x
    };
    // Bars (cells 0-11).
    add("bar linear 0", base(vec![]));
    add("bar linear 180", base(vec![f("angle", "180.000000")]));
    add("bar scale 50", base(vec![f("scale", "50.000000")]));
    add("bar scale 150", base(vec![f("scale", "150.000000")]));
    add("bar mid 25", base(vec![f("gradient", &two(25))]));
    add("bar mid 75", base(vec![f("gradient", &two(75))]));
    add("bar reflected", base(vec![f("type", "reflected")]));
    add("bar offset h 20", base(vec![f("horizontal", "20.000000")]));
    add(
        "bar 3 stops red mid",
        base(vec![f(
            "gradient",
            &g(&format!("3$2,0$50$userStop${bw},2048$50$userStop$RGBColor;255.000000;0.000000;0.000000,4096$50$userStop${wh},100.000000$0$50,100.000000$4096$50")),
        )]),
    );
    add(
        "bar opacity stops 100-0",
        base(vec![f("gradient", &g(&format!("2$2,0$50$userStop${bw},4096$50$userStop${wh},100.000000$0$50,0.000000$4096$50")))]),
    );
    add("bar reverse", base(vec![f("reverse", "1")]));
    add("bar align off", base(vec![f("align", "0")]));
    // Squares (cells 12-).
    add("sq linear 45", base(vec![f("angle", "45.000000")]));
    add("sq radial", base(vec![f("type", "radial")]));
    add("sq radial scale 50", base(vec![f("type", "radial"), f("scale", "50.000000")]));
    add("sq angle", base(vec![f("type", "angle")]));
    add("sq angle 30", base(vec![f("type", "angle"), f("angle", "30.000000")]));
    add("sq diamond", base(vec![f("type", "diamond")]));
    add("sq reflected 90", base(vec![f("type", "reflected"), f("angle", "90.000000")]));
    add("sq radial offset 20 -10", base(vec![f("type", "radial"), f("horizontal", "20.000000"), f("vertical", "-10.000000")]));
    add("sq linear 90", base(vec![f("angle", "90.000000")]));
    add("sq linear 30 scale 150", base(vec![f("angle", "30.000000"), f("scale", "150.000000")]));
    add("sq radial align off", base(vec![f("type", "radial"), f("align", "0")]));
    add("sq diamond 30", base(vec![f("type", "diamond"), f("angle", "30.000000")]));
    v
}

/// The `grad2` set: squares only (angles, scales, the angle and diamond types, alignment).
fn grad2_cases() -> Vec<Owned> {
    let f = |k: &str, x: String| (k.to_owned(), x);
    let mut v: Vec<Owned> = Vec::new();
    let cases: &[(&str, f64, f64, &str, &str)] = &[
        ("linear", 30.0, 100.0, "1", "100x100"),
        ("linear", 60.0, 100.0, "1", "100x100"),
        ("linear", 15.0, 100.0, "1", "100x100"),
        ("linear", 30.0, 50.0, "1", "100x100"),
        ("linear", -30.0, 100.0, "1", "100x100"),
        ("linear", 120.0, 100.0, "1", "100x100"),
        ("angle", 30.0, 100.0, "1", ""),
        ("angle", 90.0, 100.0, "1", ""),
        ("angle", 180.0, 100.0, "1", ""),
        ("diamond", 30.0, 100.0, "1", ""),
        ("diamond", 45.0, 100.0, "1", ""),
        ("reflected", 30.0, 100.0, "1", ""),
        ("radial", 0.0, 100.0, "0", ""),
        ("linear", 0.0, 100.0, "0", ""),
        ("linear", 90.0, 100.0, "0", ""),
        ("radial", 30.0, 100.0, "1", ""),
        ("radial", 90.0, 150.0, "1", ""),
        ("linear", 0.0, 10.0, "1", ""),
    ];
    for (ty, ang, scale, align, _) in cases {
        v.push((
            format!("{ty} {ang} scale {scale} align {align}"),
            vec![(
                "gradientFill".to_owned(),
                vec![
                    f("type", (*ty).to_owned()),
                    f("angle", format!("{ang:.6}")),
                    f("scale", format!("{scale:.6}")),
                    f("align", (*align).to_owned()),
                ],
            )],
        ));
    }
    v
}

/// The Gaussian contour (satin's default).
fn gauss() -> String {
    firecraft_raster::psfx::CONTOURS.iter().find(|c| c.0 == "Gaussian").map_or(String::new(), |c| c.1.to_owned())
}

/// The `satin` set: the 40 x 40 square, satin with a linear contour, normal black at 100%.
fn satin_cases() -> Vec<Owned> {
    let f = |k: &str, x: String| (k.to_owned(), x);
    let lin = "2$$0.000000;0.000000;1$255.000000;255.000000;1".to_owned();
    let mut v: Vec<Owned> = Vec::new();
    for (ang, dist, size, inv, contour) in [
        (0.0, 10.0, 0.0, "0", lin.clone()),
        (0.0, 10.0, 1.0, "0", lin.clone()),
        (0.0, 10.0, 5.0, "0", lin.clone()),
        (0.0, 10.0, 10.0, "0", lin.clone()),
        (0.0, 5.0, 10.0, "0", lin.clone()),
        (0.0, 20.0, 10.0, "0", lin.clone()),
        (90.0, 10.0, 5.0, "0", lin.clone()),
        (30.0, 10.0, 5.0, "0", lin.clone()),
        (0.0, 10.0, 5.0, "1", lin.clone()),
        (19.0, 11.0, 14.0, "1", gauss()),
        (0.0, 10.0, 5.0, "0", gauss()),
        (45.0, 3.0, 2.0, "0", lin.clone()),
    ] {
        v.push((
            format!("satin {ang} d{dist} s{size} inv{inv}"),
            vec![(
                "satin".to_owned(),
                vec![
                    f("localLightingAngle", format!("{ang:.6}")),
                    f("distance", format!("{dist:.6}")),
                    f("blur", format!("{size:.6}")),
                    f("invert", inv.to_owned()),
                    f("mappingShape", contour),
                    f("mode", "normal".to_owned()),
                    f("opacity", "100.000000".to_owned()),
                ],
            )],
        ));
    }
    v
}

/// The `bevel` set: the 40 x 40 square, light from the right (0 degrees, local), highlight and
/// shadow normal white and black at 100%, one setting changed per case.
fn bevel_cases() -> Vec<Owned> {
    let f = |k: &str, x: &str| (k.to_owned(), x.to_owned());
    let base = |extra: &[(&str, &str)]| {
        let mut v = vec![
            f("useGlobalAngle", "0"),
            f("localLightingAngle", "0.000000"),
            f("highlightMode", "normal"),
            f("shadowMode", "normal"),
            f("highlightOpacity", "100.000000"),
            f("shadowOpacity", "100.000000"),
        ];
        for (k, x) in extra {
            match v.iter_mut().find(|(n, _)| n == k) {
                Some(slot) => slot.1 = (*x).to_owned(),
                None => v.push(f(k, x)),
            }
        }
        v
    };
    let cases: &[(&str, &[(&str, &str)])] = &[
        ("smooth 1", &[("blur", "1.000000")]),
        ("smooth 3", &[("blur", "3.000000")]),
        ("smooth 5", &[]),
        ("smooth 10", &[("blur", "10.000000")]),
        ("smooth 20", &[("blur", "20.000000")]),
        ("smooth 10 depth 50", &[("blur", "10.000000"), ("strengthRatio", "50.000000")]),
        ("smooth 10 depth 300", &[("blur", "10.000000"), ("strengthRatio", "300.000000")]),
        ("smooth 10 alt 0", &[("blur", "10.000000"), ("localLightingAltitude", "0.000000")]),
        ("smooth 10 alt 60", &[("blur", "10.000000"), ("localLightingAltitude", "60.000000")]),
        ("smooth 10 alt 90", &[("blur", "10.000000"), ("localLightingAltitude", "90.000000")]),
        ("smooth 10 soften 4", &[("blur", "10.000000"), ("softness", "4.000000")]),
        ("smooth 10 down", &[("blur", "10.000000"), ("bevelDirection", "stampIn")]),
        ("hard 5", &[("bevelTechnique", "preciseMatte")]),
        ("hard 10", &[("bevelTechnique", "preciseMatte"), ("blur", "10.000000")]),
        ("soft chisel 10", &[("bevelTechnique", "slopeLimitMatte"), ("blur", "10.000000")]),
        ("outer 10", &[("bevelStyle", "outerBevel"), ("blur", "10.000000")]),
        ("emboss 10", &[("bevelStyle", "emboss"), ("blur", "10.000000")]),
        ("pillow 10", &[("bevelStyle", "pillowEmboss"), ("blur", "10.000000")]),
        ("smooth 10 angle 120", &[("blur", "10.000000"), ("localLightingAngle", "120.000000")]),
        ("smooth 10 angle 45", &[("blur", "10.000000"), ("localLightingAngle", "45.000000")]),
        ("smooth 10 gloss cone", &[("blur", "10.000000"), ("transparencyShape", "3$$0.000000;0.000000;1$128.000000;255.000000;0$255.000000;0.000000;1")]),
        ("smooth 10 highlight only", &[("blur", "10.000000"), ("shadowOpacity", "0.000000")]),
        ("smooth 10 screen/multiply 75", &[("blur", "10.000000"), ("highlightMode", "screen"), ("shadowMode", "multiply"), ("highlightOpacity", "75.000000"), ("shadowOpacity", "75.000000")]),
        ("hard 10 depth 300", &[("bevelTechnique", "preciseMatte"), ("blur", "10.000000"), ("strengthRatio", "300.000000")]),
    ];
    cases.iter().map(|(l, x)| ((*l).to_owned(), vec![("bevelEmboss".to_owned(), base(x))])).collect()
}

/// A 160 x 20 opaque grey bar, or a 100 x 100 opaque grey square, in a 160 x 100 image.
fn grad_shape(bar: bool) -> RgbaImage {
    let mut img = RgbaImage::new(160, 100, Rgba::TRANSPARENT);
    let (x0, x1, y0, y1) = if bar { (0, 160, 40, 60) } else { (30, 130, 0, 100) };
    for y in y0..y1 {
        for x in x0..x1 {
            img.set(x, y, Rgba::new(128, 128, 128, 255));
        }
    }
    img
}

fn square() -> RgbaImage {
    let mut img = RgbaImage::new(N, N, Rgba::TRANSPARENT);
    for y in 30..70 {
        for x in 30..70 {
            img.set(x, y, Rgba::new(128, 128, 128, 255));
        }
    }
    img
}

fn entry(case: &Owned) -> EffectEntry {
    let t = |s: &str| EffectParam::Text(s.into());
    let mut params = vec![
        ("mkbFile_WriteOnly_TemporaryEffectUiName".to_owned(), t("Photoshop Live Effects")),
        ("EffectIsVisible".to_owned(), t("true")),
        ("EffectMoaID".to_owned(), t(firecraft_raster::psfx::MOA)),
        ("Dict".to_owned(), t("10")),
    ];
    for name in NAMES {
        let mut r = Record::parse(name, default_record(name));
        if let Some((_, sets)) = case.1.iter().find(|(n, _)| n == name) {
            r.set("enabled", "1");
            for (k, v) in sets {
                r.set(k, v);
            }
        }
        params.push((name.to_owned(), t(&r.text())));
    }
    EffectEntry::new(params)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let out = a.first().ok_or("usage: psfx_probe <out.png> [kernel|grad|grad2|satin|bevel]")?;
    let set = a.get(1).map_or("", String::as_str);
    let (cases, img) = match set {
        "kernel" => (kernel_cases(), square()),
        "grad" => (grad_cases(), grad_shape(true)),
        "grad2" => (grad2_cases(), grad_shape(false)),
        "satin" => (satin_cases(), square()),
        "bevel" => (bevel_cases(), square()),
        _ => (CASES.iter().map(owned).collect(), content()),
    };
    let rows = (cases.len() as u32).div_ceil(COLS);
    let mut doc = Document::new(CELL * COLS, CELL * rows, 72.0, None);
    for (i, case) in cases.iter().enumerate() {
        let (col, row) = (i as u32 % COLS, i as u32 / COLS);
        let image = if set == "grad" { grad_shape(i < 12) } else { img.clone() };
        let (x, y) = (
            (col * CELL + (CELL - image.width()) / 2) as i64,
            (row * CELL + (CELL - image.height()) / 2) as i64,
        );
        let mut el = Element::new(ElementKind::Bitmap(Bitmap { x, y, image }));
        el.name = Some(case.0.clone());
        el.effects.push(entry(case));
        if let Some(v) = doc.layers.first_mut().and_then(|l| l.elements_mut(0)) {
            v.push(el);
        }
        println!("{i}\t{col}\t{row}\t{}", case.0);
    }
    std::fs::write(out, firecraft_io::save_fireworks_png(&doc)?)?;
    Ok(())
}
