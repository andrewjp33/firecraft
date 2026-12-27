//! Export settings in a Fireworks PNG: `MKBv > EXPv` (Fireworks MX's `dom.exportOptions`).
//!
//! Field codes measured with the oracle (each option set by script, the file saved, the record
//! compared): `FMTi` format (0 GIF, 1 JPEG, 2 PNG, 3 custom: the file type in `MCTi`, `TIFF` or
//! `BMP `, 4 GIF animation), `CLRi` colour mode (0 indexed, 1 24 bit, 2 32 bit), `PLTi` palette (0 custom, 1 adaptive, 2 grid = uniform, 3
//! monochrome = grayscale, 4 Macintosh, 5 Windows, 6 exact, 7 Web 216), `PLRi` colours,
//! `PTNi` transparency (0 none, 1 index, 2 index alpha, 3 rgba), `APSb` WebSnap Adaptive,
//! `ASTi` its tolerance, `PLDi` dither percent, `GFIb` interlaced, `GLTi` GIF loss, `JPQi`
//! JPEG quality, `JPSi` smoothing, `JPPb` progressive, `FLPi` animation repeats (0 forever),
//! `FNLv` the frames, `AACb`/`AADb` the animation's Auto Crop and Auto Difference, `PLOb` Remove
//! Unused Colors (`optimized` in its script API). FireCraft's
//! own options use `FC..` fields, which Fireworks ignores (`FCOi`: the PNG optimization level).
//!
//! The color table is `PALv` (`PLNi` entries): each entry an `FCLi` color (0xAARRGGBB) followed
//! by the flags that are set, `CLLb` locked, `CLTb` transparent, `CLMb` edited with `BCLi` the
//! color it exports as (tags from Fireworks MX's writer, Fireworks.exe 0x79cd39). `FCLi` stays
//! the color pixels are matched to: Fireworks MX's script API shows `BCLi` as `newColorValue`,
//! and exports pixels of the `FCLi` color in the `BCLi` one (probes/custom_palette_mx2). Fireworks
//! MX keeps the table it last built for every palette; FireCraft reads it as the palette of a
//! custom one (`PLTi` 0) and otherwise takes only its locked colors.

use firecraft_doc::export::PNG_LEVEL_6_5;
use firecraft_doc::{ExportFormat, ExportSettings, Frame, PaletteEntry, PaletteKind, Transparency};
use firecraft_fwpng::Node;
use firecraft_raster::Rgba;

/// FireCraft's format code for formats Fireworks doesn't have (`FCFi`).
const FC_WEBP: i64 = 1;
const FC_JPEG_XL: i64 = 2;
const FC_ICO: i64 = 3;
const FC_AVIF: i64 = 4;

/// The file types of a custom format (`MCTi`), and Fireworks' creator code beside them (`MCCi`).
const TYPE_TIFF: i64 = 0x5449_4646;
const TYPE_BMP: i64 = 0x424d_5020;
const CREATOR: i64 = 0x4d4b_4259;

pub(crate) fn read(exp: &Node) -> ExportSettings {
    let d = ExportSettings::default();
    let int = |t: &str| exp.int_of(t);
    let byte = |t: &str, def: u8| int(t).map_or(def, |v| v.clamp(0, 255) as u8);
    let mut format = match (int("FMT"), int("CLR")) {
        (Some(1), _) => ExportFormat::Jpeg,
        (Some(2), Some(1)) => ExportFormat::Png24,
        (Some(2), Some(2)) => ExportFormat::Png32,
        (Some(2), _) => ExportFormat::Png8,
        (Some(4), _) => ExportFormat::AnimatedGif,
        (Some(3), clr) => match (int("MCT"), clr) {
            (Some(TYPE_TIFF), Some(1)) => ExportFormat::Tiff24,
            (Some(TYPE_TIFF), Some(2)) => ExportFormat::Tiff32,
            (Some(TYPE_TIFF), _) => ExportFormat::Tiff8,
            // (Fireworks MX keeps an opened 32-bit BMP as one; its menu has 8 and 24.)
            (Some(TYPE_BMP), Some(1 | 2)) => ExportFormat::Bmp24,
            (Some(TYPE_BMP), _) => ExportFormat::Bmp8,
            _ => ExportFormat::Gif,
        },
        _ => ExportFormat::Gif,
    };
    match int("FCF") {
        Some(FC_WEBP) => format = ExportFormat::WebP,
        Some(FC_JPEG_XL) => format = ExportFormat::JpegXl,
        Some(FC_ICO) => format = ExportFormat::Ico,
        Some(FC_AVIF) => format = ExportFormat::Avif,
        _ => {}
    }
    let colors = int("PLR").map_or(d.colors, |v| v.clamp(2, 256) as u16);
    let snap = exp.bool_of("APS").unwrap_or(false);
    let palette = match int("PLT") {
        Some(2) => PaletteKind::Uniform,
        Some(3) if colors <= 2 => PaletteKind::BlackWhite,
        Some(3) => PaletteKind::Grayscale,
        Some(4) => PaletteKind::Macintosh,
        Some(5) => PaletteKind::Windows,
        Some(6) => PaletteKind::Exact,
        Some(7) => PaletteKind::Web216,
        Some(0) if exp.child("PAL").is_some_and(|p| p.children_tagged("FCL").next().is_some()) => {
            PaletteKind::Custom
        }
        Some(1) | None if snap => PaletteKind::WebAdaptive,
        _ => PaletteKind::Adaptive,
    };
    let mut table = read_table(exp);
    if palette != PaletteKind::Custom {
        // Fireworks MX keeps its whole last table; only the entries with something set matter.
        table.retain(ExportSettings::flagged);
    }
    let transparency = match int("PTN") {
        Some(1) => Transparency::Index,
        Some(2) | Some(3) => Transparency::Alpha,
        _ => Transparency::None,
    };
    ExportSettings {
        format,
        palette,
        colors,
        websnap_tolerance: byte("AST", d.websnap_tolerance),
        dither: byte("PLD", 0).min(100),
        transparency,
        png_optimize: byte("FCO", d.png_optimize).min(PNG_LEVEL_6_5),
        smooth_alpha: exp.bool_of("FCX").unwrap_or(false),
        matte: int("FCM").map(|v| {
            let v = v as u32;
            Rgba::new((v >> 16) as u8, (v >> 8) as u8, v as u8, 255)
        }),
        interlaced: exp.bool_of("GFI").unwrap_or(false),
        loops: int("FLP").map_or(0, |v| v.clamp(0, 65535) as u16),
        auto_crop: exp.bool_of("AAC").unwrap_or(true),
        auto_difference: exp.bool_of("AAD").unwrap_or(true),
        frame_palettes: exp.bool_of("FCP").unwrap_or(false),
        jpeg_quality: byte("JPQ", d.jpeg_quality).min(100),
        jpeg_smoothing: byte("JPS", 0).min(8),
        progressive: exp.bool_of("JPP").unwrap_or(false),
        jpeg_full_color: exp.bool_of("FCJ").unwrap_or(true),
        quality: byte("FCQ", d.quality).min(100),
        alpha_quality: byte("FCA", d.alpha_quality).min(100),
        lossless: exp.bool_of("FCL").unwrap_or(false),
        ico_sizes: byte("FCZ", d.ico_sizes),
        remove_unused: exp.bool_of("PLO").unwrap_or(true),
        table,
        sort: firecraft_doc::PaletteSort::None,
        raw: Some(exp.clone()),
    }
}

fn argb(c: Rgba) -> i64 {
    i64::from((u32::from(c.a) << 24) | (u32::from(c.r) << 16) | (u32::from(c.g) << 8) | u32::from(c.b))
}

fn from_argb(v: u32) -> Rgba {
    Rgba::new((v >> 16) as u8, (v >> 8) as u8, v as u8, (v >> 24) as u8)
}

/// The entries of `PALv`: each `FCLi` starts one, the flags after it belong to it.
fn read_table(exp: &Node) -> Vec<PaletteEntry> {
    let mut table: Vec<PaletteEntry> = Vec::new();
    let Some(pal) = exp.child("PAL") else { return table };
    let mut edited = false;
    for c in &pal.children {
        if c.is("FCL") {
            table.push(PaletteEntry::new(from_argb(c.as_u32().unwrap_or(0xff00_0000))));
            edited = false;
            continue;
        }
        let Some(e) = table.last_mut() else { continue };
        if c.is("CLL") {
            e.locked = c.as_bool().unwrap_or(false);
        } else if c.is("CLT") {
            e.transparent = c.as_bool().unwrap_or(false);
        } else if c.is("CLM") {
            edited = c.as_bool().unwrap_or(false);
        } else if c.is("BCL")
            && edited
            && let Some(new) = c.as_u32().map(from_argb)
        {
            // The entry's color was the one matched; the new one is what it exports as.
            e.original = Some(e.color);
            e.color = new;
        }
    }
    table
}

/// `PALv` for these entries, as Fireworks MX writes it.
fn table_node(table: &[PaletteEntry]) -> Node {
    let mut children = Vec::new();
    for e in table {
        children.push(Node::int("FCL", argb(e.source())));
        if e.locked {
            children.push(Node::bool("CLL", true));
        }
        if e.transparent {
            children.push(Node::bool("CLT", true));
        }
        if e.original.is_some() {
            children.push(Node::bool("CLM", true));
            children.push(Node::int("BCL", argb(e.color)));
        }
    }
    Node::vector("PAL", children)
}

/// Whether `s` is what `raw` already says (then the record is kept exactly as Fireworks wrote
/// it, custom palettes and all).
pub(crate) fn unchanged(raw: &Node, s: &ExportSettings) -> bool {
    let mut a = read(raw);
    a.raw = None;
    let mut b = s.clone();
    b.raw = None;
    // Not saved.
    b.sort = a.sort;
    a == b
}

/// The record for `s`: the one read from the file with FireCraft's settings written over it,
/// or Fireworks MX's default record for a new document. `frames` fill `FNLv`.
pub(crate) fn write(s: &ExportSettings, frames: &[Frame]) -> Node {
    let mut n = s.raw.clone().unwrap_or_else(template);
    let (fmt, clr) = match s.format {
        ExportFormat::Gif => (0, 0),
        ExportFormat::Jpeg => (1, 1),
        ExportFormat::Png8 => (2, 0),
        ExportFormat::Png24 => (2, 1),
        // Fireworks MX exports FireCraft's own formats as PNG 32.
        ExportFormat::Png32
        | ExportFormat::WebP
        | ExportFormat::JpegXl
        | ExportFormat::Avif
        | ExportFormat::Ico => (2, 2),
        ExportFormat::AnimatedGif => (4, 0),
        ExportFormat::Tiff8 | ExportFormat::Bmp8 => (3, 0),
        ExportFormat::Tiff24 | ExportFormat::Bmp24 => (3, 1),
        ExportFormat::Tiff32 => (3, 2),
    };
    let file_type = match s.format {
        ExportFormat::Tiff8 | ExportFormat::Tiff24 | ExportFormat::Tiff32 => Some(TYPE_TIFF),
        ExportFormat::Bmp8 | ExportFormat::Bmp24 => Some(TYPE_BMP),
        _ => None,
    };
    let plt = match s.palette {
        PaletteKind::Adaptive | PaletteKind::WebAdaptive => 1,
        PaletteKind::Uniform => 2,
        PaletteKind::Grayscale | PaletteKind::BlackWhite => 3,
        PaletteKind::Macintosh => 4,
        PaletteKind::Windows => 5,
        PaletteKind::Exact => 6,
        PaletteKind::Web216 => 7,
        PaletteKind::Custom => 0,
    };
    let colors = s.color_limit() as u16;
    let ptn = match s.transparency {
        Transparency::None => 0,
        Transparency::Index => 1,
        Transparency::Alpha if s.format == ExportFormat::Png8 => 3,
        Transparency::Alpha => 2,
    };
    set(&mut n, Node::int("FMT", fmt));
    // Right after the format, as Fireworks writes them, and only with a custom one.
    n.children.retain(|c| !c.is("MCT") && !c.is("MCC"));
    if let Some(t) = file_type {
        let at = n.children.iter().position(|c| c.is("FMT")).map_or(0, |i| i + 1);
        n.children.splice(at..at, [Node::int("MCT", t), Node::int("MCC", CREATOR)]);
    }
    set(&mut n, Node::int("CLR", clr));
    set(&mut n, Node::int("PLT", plt));
    // The color table: a custom palette's entries, otherwise the ones with something set
    // (Fireworks MX writes its whole last table; it rebuilds the rest).
    set(&mut n, table_node(&s.table));
    set(&mut n, Node::int("PLN", s.table.len() as i64));
    set(&mut n, Node::int("PLR", i64::from(colors)));
    set(&mut n, Node::int("PTN", ptn));
    set(&mut n, Node::bool("PLO", s.remove_unused));
    set(&mut n, Node::bool("APS", s.palette == PaletteKind::WebAdaptive));
    set(&mut n, Node::int("AST", i64::from(s.websnap_tolerance)));
    set(&mut n, Node::int("PLD", i64::from(s.dither.min(100))));
    set(&mut n, Node::int("JPQ", i64::from(s.jpeg_quality.min(100))));
    set(&mut n, Node::int("JPS", i64::from(s.jpeg_smoothing.min(8))));
    set(&mut n, Node::bool("JPP", s.progressive));
    set(&mut n, Node::bool("GFI", s.interlaced));
    set(&mut n, Node::int("FLP", i64::from(s.loops)));
    set(&mut n, Node::bool("AAC", s.auto_crop));
    set(&mut n, Node::bool("AAD", s.auto_difference));
    // FireCraft's own fields, at the end (Fireworks ignores fields it doesn't know).
    n.children.retain(|c| {
        !["FCF", "FCQ", "FCA", "FCL", "FCJ", "FCM", "FCX", "FCO", "FCP", "FCZ"]
            .iter()
            .any(|t| c.is(t))
    });
    match s.format {
        ExportFormat::WebP => n.children.push(Node::int("FCF", FC_WEBP)),
        ExportFormat::JpegXl => n.children.push(Node::int("FCF", FC_JPEG_XL)),
        ExportFormat::Ico => n.children.push(Node::int("FCF", FC_ICO)),
        ExportFormat::Avif => n.children.push(Node::int("FCF", FC_AVIF)),
        _ => {}
    }
    n.children.push(Node::int("FCQ", i64::from(s.quality.min(100))));
    n.children.push(Node::int("FCA", i64::from(s.alpha_quality.min(100))));
    n.children.push(Node::bool("FCL", s.lossless));
    n.children.push(Node::bool("FCJ", s.jpeg_full_color));
    n.children.push(Node::int("FCO", i64::from(s.png_optimize.min(PNG_LEVEL_6_5))));
    n.children.push(Node::bool("FCX", s.smooth_alpha));
    if s.ico_sizes != ExportSettings::default().ico_sizes {
        n.children.push(Node::int("FCZ", i64::from(s.ico_sizes)));
    }
    if s.frame_palettes {
        n.children.push(Node::bool("FCP", true));
    }
    if let Some(m) = s.matte {
        let v = (u32::from(m.r) << 16) | (u32::from(m.g) << 8) | u32::from(m.b);
        n.children.push(Node::int("FCM", i64::from(v)));
    }
    write_frames(&mut n, frames);
    n
}

/// `FNLv`: one `FNMv{FNPi, FNDi, VISb}` per frame, after `FLPi` as Fireworks writes it. Frames
/// already recorded keep their other fields.
fn write_frames(n: &mut Node, frames: &[Frame]) {
    if n.child("FNL").is_none() {
        let at = n
            .children
            .iter()
            .position(|c| c.is("FLP"))
            .map_or(n.children.len(), |i| i + 1);
        n.children.insert(at, Node::vector("FNL", Vec::new()));
    }
    let Some(fnl) = n.child_mut("FNL") else { return };
    let mut old = fnl.children.iter().filter(|c| c.is("FNM")).cloned();
    let list: Vec<Node> = frames
        .iter()
        .map(|f| {
            let mut m = old.next().unwrap_or_else(|| Node::vector("FNM", vec![Node::int("FNP", 0)]));
            set(&mut m, Node::int("FND", i64::from(f.delay)));
            set(&mut m, Node::bool("VIS", f.export));
            m
        })
        .collect();
    fnl.children = list;
}

fn set(parent: &mut Node, node: Node) {
    match parent.children.iter_mut().find(|c| c.tag == node.tag) {
        Some(slot) => *slot = node,
        None => parent.children.push(node),
    }
}

/// Fireworks MX's record for a new document, field for field (read from a file it saved).
fn template() -> Node {
    let i = Node::int;
    let b = Node::bool;
    Node::vector(
        "EXP",
        vec![
            i("FMT", 0),
            i("CLR", 0),
            i("PLT", 1),
            Node::vector("PAL", Vec::new()),
            i("PLN", 0),
            i("PLR", 128),
            i("PTN", 0),
            b("PLO", true),
            b("APL", true),
            b("APS", true),
            b("AAC", true),
            b("AAD", true),
            i("AST", 14),
            i("PLD", 0),
            i("GLT", 0),
            i("JPQ", 80),
            i("JPS", 0),
            i("JPO", 0),
            b("JPP", false),
            b("GFI", false),
            i("JSQ", 90),
            b("JSE", false),
            b("JST", true),
            b("JSB", false),
            i("FLP", 0),
            b("GSL", false),
            b("LSU", false),
            b("DSU", false),
            b("LSD", false),
            b("NYS", true),
            i("LSS", 1),
            i("HTM", 0),
            Node::string("HTT", "Dreamweaver"),
            i("XFS", 0),
            i("XMD", 0),
            b("TRM", true),
            b("HTM", true),
            b("XDA", true),
            Node::vector("NM4", vec![i("NM4", 0)]),
            Node::vector("NMF", vec![i("NMF", 1)]),
            i("TAL", 0),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_the_record() {
        let frames = vec![Frame::default(), Frame { delay: 50, ..Frame::default() }];
        for s in [
            ExportSettings::default(),
            ExportSettings {
                format: ExportFormat::Png8,
                palette: PaletteKind::Exact,
                colors: 64,
                dither: 37,
                transparency: Transparency::Alpha,
                png_optimize: PNG_LEVEL_6_5,
                smooth_alpha: true,
                interlaced: true,
                remove_unused: false,
                ..ExportSettings::default()
            },
            ExportSettings {
                format: ExportFormat::Jpeg,
                jpeg_quality: 63,
                jpeg_smoothing: 3,
                progressive: true,
                matte: Some(Rgba::new(1, 2, 3, 255)),
                ..ExportSettings::default()
            },
            ExportSettings {
                format: ExportFormat::JpegXl,
                quality: 70,
                alpha_quality: 40,
                lossless: true,
                ..ExportSettings::default()
            },
            ExportSettings {
                format: ExportFormat::Avif,
                quality: 65,
                alpha_quality: 40,
                ..ExportSettings::default()
            },
            ExportSettings {
                format: ExportFormat::AnimatedGif,
                palette: PaletteKind::BlackWhite,
                colors: 2,
                loops: 3,
                auto_crop: false,
                auto_difference: false,
                ..ExportSettings::default()
            },
            ExportSettings {
                format: ExportFormat::AnimatedGif,
                palette: PaletteKind::Grayscale,
                colors: 16,
                frame_palettes: true,
                ..ExportSettings::default()
            },
        ] {
            let node = write(&s, &frames);
            let back = read(&node);
            assert!(back.same_effect(&s), "{s:?} came back as {back:?}");
            assert_eq!(back.matte, s.matte);
            let fnl = node.child("FNL").expect("frames");
            assert_eq!(fnl.children.len(), 2);
        }
    }

    #[test]
    fn the_color_table_survives_the_record() {
        use firecraft_doc::PaletteEntry;
        let red = Rgba::new(255, 0, 0, 255);
        let table = vec![
            PaletteEntry {
                original: Some(Rgba::new(250, 3, 4, 255)),
                locked: true,
                ..PaletteEntry::new(red)
            },
            PaletteEntry {
                transparent: true,
                ..PaletteEntry::new(Rgba::new(0, 0, 255, 255))
            },
            PaletteEntry::new(Rgba::new(1, 2, 3, 255)),
        ];
        let s = ExportSettings {
            palette: PaletteKind::Custom,
            table: table.clone(),
            ..ExportSettings::default()
        };
        let n = write(&s, &[Frame::default()]);
        assert_eq!((n.int_of("PLT"), n.int_of("PLN"), n.int_of("PLR")), (Some(0), Some(3), Some(3)));
        let pal = n.child("PAL").expect("table");
        let tags: Vec<&str> = pal.children.iter().map(Node::tag_str).collect();
        assert_eq!(tags, ["FCL", "CLL", "CLM", "BCL", "FCL", "CLT", "FCL"]);
        // FCLi: the color matched (the original), BCLi: the color exported (Fireworks MX).
        assert_eq!(pal.children[0].as_u32(), Some(0xfffa_0304));
        assert_eq!(pal.children[3].as_u32(), Some(0xffff_0000));
        let back = read(&n);
        assert_eq!(back.palette, PaletteKind::Custom);
        assert_eq!(back.table, table);
        // Another palette keeps only the entries with something set.
        let s = ExportSettings {
            palette: PaletteKind::Adaptive,
            ..s
        };
        let back = read(&write(&s, &[Frame::default()]));
        assert_eq!(back.palette, PaletteKind::Adaptive);
        assert_eq!(back.table, table[..2]);
    }

    #[test]
    fn tiff_and_bmp_are_stored_as_fireworks_mx_does() {
        // A document set to each in Fireworks MX, and its next save as a GIF.
        for (format, kind, clr) in [
            (ExportFormat::Tiff8, TYPE_TIFF, 0),
            (ExportFormat::Tiff24, TYPE_TIFF, 1),
            (ExportFormat::Tiff32, TYPE_TIFF, 2),
            (ExportFormat::Bmp8, TYPE_BMP, 0),
            (ExportFormat::Bmp24, TYPE_BMP, 1),
        ] {
            let s = ExportSettings { format, ..ExportSettings::default() };
            let n = write(&s, &[Frame::default()]);
            assert_eq!((n.int_of("FMT"), n.int_of("MCT"), n.int_of("CLR")), (Some(3), Some(kind), Some(clr)));
            let tags: Vec<&str> = n.children.iter().take(4).map(Node::tag_str).collect();
            assert_eq!(tags, ["FMT", "MCT", "MCC", "CLR"]);
            let mut back = read(&n);
            assert_eq!(back.format, format);
            back.format = ExportFormat::Gif;
            let n = write(&back, &[Frame::default()]);
            assert!(n.child("MCT").is_none() && n.child("MCC").is_none());
        }
    }

    #[test]
    fn ico_keeps_its_sizes() {
        let mut s = ExportSettings { format: ExportFormat::Ico, ..ExportSettings::default() };
        s.set_ico_size(48, false);
        s.set_ico_size(64, true);
        s.set_ico_full(false);
        let n = write(&s, &[Frame::default()]);
        assert_eq!((n.int_of("FMT"), n.int_of("CLR")), (Some(2), Some(2)), "PNG 32 in Fireworks");
        let back = read(&n);
        assert_eq!((back.format, back.ico_sizes), (ExportFormat::Ico, s.ico_sizes));
        assert!(back.has_ico_size(64) && !back.has_ico_size(48) && !back.ico_full());
        s.set_ico_full(true);
        assert_eq!(read(&write(&s, &[Frame::default()])).ico_sizes, s.ico_sizes);
    }

    #[test]
    fn webp_falls_back_to_png_32_in_fireworks() {
        let s = ExportSettings {
            format: ExportFormat::WebP,
            ..ExportSettings::default()
        };
        let n = write(&s, &[Frame::default()]);
        assert_eq!((n.int_of("FMT"), n.int_of("CLR"), n.int_of("FCF")), (Some(2), Some(2), Some(1)));
    }
}
