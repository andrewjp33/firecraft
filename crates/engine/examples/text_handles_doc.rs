//! Documents for measuring Fireworks MX's text blocks: text_handles_doc <dir>, writes
//!
//! * text.png: how the Pointer's handles resize a block. A growing block (a click) "Grow with
//!   me" in Arial 24 at 40,40 and a fixed one (a drag) at 40,150, 200 wide, in Arial 18, long
//!   enough to wrap.
//! * align.png: Justify and Stretch in DejaVu Sans 18 (a font Fireworks MX under Wine has too),
//!   blocks 300 wide: a justified paragraph that wraps, a stretched short line, a stretched word
//!   without spaces, and justified and stretched growing blocks.
//! * vertical.png: vertical text (columns right to left) in a fixed block and a growing one, and
//!   vertical text with columns left to right.
//!
//! * align2.png and align3.png: every alignment on wrapping paragraphs, horizontal, right to
//!   left and in vertical columns (both directions).
//!
//! * kern.png: Auto Kern on and off, Arial Bold and Arial 96, "Hello AVTe St"; kern2.png the
//!   same at 12, 24, 48 and 96 px, a row each.
//! * pairs_arial.png and pairs_liberation.png: 16 kerning pairs, each between two "l"s, at 24,
//!   48 and 96 px with Auto Kern on and off, in Arial (for Windows) and Liberation Sans (Arial's
//!   metrics, for Fireworks MX and CS6 under Wine).
//!
//! With NO_IMAGES set the texts are saved without their stored images, so Fireworks MX draws
//! them itself (it shows a text's stored image until it is edited).
use firecraft_doc::Document;
use firecraft_engine::text::{self, new_text};
use firecraft_engine::{DocState, ToolOptions};
use firecraft_raster::Rgba;

fn block(d: &mut DocState, o: &ToolOptions, rect: (f64, f64, f64, f64), auto: bool, s: &str, edit: impl Fn(&mut firecraft_doc::Text)) {
    let r = d.start_new_text(new_text(rect, auto, o));
    d.change_text(r, |t| {
        text::insert(t, 0, s, None);
        edit(t);
    });
    d.commit_live_edit();
}

/// The document as saved: without the texts' stored images when NO_IMAGES is set.
fn saved(d: &DocState) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut doc = d.doc.clone();
    if std::env::var_os("NO_IMAGES").is_some() {
        for l in &mut doc.layers {
            for cell in &mut l.cells {
                for e in cell {
                    if let firecraft_doc::ElementKind::Text(t) = &mut e.kind {
                        t.cached = None;
                    }
                }
            }
        }
    }
    Ok(firecraft_io::save_fireworks_png(&doc)?)
}

/// The kerning pairs of pairs_*.png, each between two "l"s.
const PAIRS: [&str; 16] = [" A", " T", " Y", "St", "AV", "Te", "To", "LT", "Yo", "Ta", "PA", "Ty", "AT", "VA", "r.", "F,"];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).ok_or("usage: text_handles_doc <dir>")?);
    let mut o = ToolOptions {
        fill: Some(Rgba::new(30, 30, 160, 255)),
        ..ToolOptions::default()
    };
    o.text_style.font = "Arial".into();
    o.text_style.size = 24.0;
    let mut d = DocState::new(Document::new(400, 300, 72.0, Some(Rgba::WHITE)));
    block(&mut d, &o, (40.0, 40.0, 41.0, 64.0), true, "Grow with me", |_| {});
    o.text_style.size = 18.0;
    block(&mut d, &o, (40.0, 150.0, 240.0, 168.0), false, "A fixed block that has to wrap across lines", |_| {});
    std::fs::write(dir.join("text.png"), saved(&d)?)?;

    o.text_style.font = "DejaVu Sans".into();
    let align = |a: u8| move |t: &mut firecraft_doc::Text| {
        let n = text::char_count(t);
        text::format(t, 0..n, &|r| r.align = a);
    };
    let mut d = DocState::new(Document::new(400, 400, 72.0, Some(Rgba::WHITE)));
    block(
        &mut d,
        &o,
        (20.0, 20.0, 320.0, 38.0),
        false,
        "Justified text spreads its words over the width of the block, all lines but the last of each paragraph",
        align(3),
    );
    block(&mut d, &o, (20.0, 180.0, 320.0, 198.0), false, "Stretch me", align(4));
    block(&mut d, &o, (20.0, 230.0, 320.0, 248.0), false, "Stretched", align(4));
    block(&mut d, &o, (20.0, 280.0, 21.0, 298.0), true, "Justify growing", align(3));
    block(&mut d, &o, (20.0, 330.0, 21.0, 348.0), true, "Stretch growing", align(4));
    std::fs::write(dir.join("align.png"), saved(&d)?)?;

    let mut d = DocState::new(Document::new(400, 400, 72.0, Some(Rgba::WHITE)));
    let vertical = |o: u8| move |t: &mut firecraft_doc::Text| t.orientation = o;
    block(&mut d, &o, (60.0, 40.0, 78.0, 240.0), false, "Vertical text in a fixed block", vertical(1));
    block(&mut d, &o, (200.0, 40.0, 218.0, 41.0), true, "Growing vertical", vertical(1));
    block(&mut d, &o, (300.0, 40.0, 318.0, 200.0), false, "Left to right columns", vertical(3));
    std::fs::write(dir.join("vertical.png"), saved(&d)?)?;
    // Every alignment on paragraphs that wrap (a hard return between them), horizontal blocks
    // 300 wide in rows of three, then right-to-left text and vertical columns 200 tall.
    let mut d = DocState::new(Document::new(1000, 900, 72.0, Some(Rgba::WHITE)));
    let para = "First paragraph that wraps over a few lines\rSecond one\rx";
    for (i, a) in [0u8, 1, 2, 3, 4].iter().enumerate() {
        let (x, y) = (20.0 + 330.0 * (i % 3) as f64, 20.0 + 170.0 * (i / 3) as f64);
        block(&mut d, &o, (x, y, x + 300.0, y + 18.0), false, para, align(*a));
    }
    for (i, a) in [0u8, 3, 4].iter().enumerate() {
        let x = 20.0 + 330.0 * i as f64;
        block(&mut d, &o, (x, 360.0, x + 300.0, 378.0), false, para, move |t: &mut firecraft_doc::Text| {
            align(*a)(t);
            t.orientation = 2;
        });
    }
    for (i, a) in [0u8, 1, 2, 3, 4].iter().enumerate() {
        let x = 40.0 + 120.0 * i as f64;
        block(&mut d, &o, (x, 560.0, x + 18.0, 760.0), false, "Vertical columns that wrap\rEnd", move |t: &mut firecraft_doc::Text| {
            align(*a)(t);
            t.orientation = 1;
        });
    }
    std::fs::write(dir.join("align2.png"), saved(&d)?)?;
    // The rest: right-to-left text centred and right-aligned, and left-to-right columns.
    let mut d = DocState::new(Document::new(1000, 500, 72.0, Some(Rgba::WHITE)));
    for (i, a) in [1u8, 2].iter().enumerate() {
        let x = 20.0 + 330.0 * i as f64;
        block(&mut d, &o, (x, 20.0, x + 300.0, 38.0), false, para, move |t: &mut firecraft_doc::Text| {
            align(*a)(t);
            t.orientation = 2;
        });
    }
    for (i, a) in [0u8, 1, 2, 3, 4].iter().enumerate() {
        let x = 40.0 + 120.0 * i as f64;
        block(&mut d, &o, (x, 200.0, x + 18.0, 400.0), false, "Vertical columns that wrap\rEnd", move |t: &mut firecraft_doc::Text| {
            align(*a)(t);
            t.orientation = 3;
        });
    }
    std::fs::write(dir.join("align3.png"), saved(&d)?)?;
    // Auto Kern on and off: "Hello" and pairs with and without kerning, Arial regular and bold.
    let mut d = DocState::new(Document::new(900, 600, 72.0, Some(Rgba::WHITE)));
    let mut k = o.clone();
    k.text_style.font = "Arial".into();
    k.text_style.size = 96.0;
    for (i, (bold, kern)) in [(true, true), (true, false), (false, true), (false, false)].iter().enumerate() {
        let y = 20.0 + 140.0 * i as f64;
        k.text_style.bold = *bold;
        k.text_auto_kern = *kern;
        block(&mut d, &k, (20.0, y, 21.0, y + 96.0), true, "Hello AVTe St", |_| {});
    }
    std::fs::write(dir.join("kern.png"), saved(&d)?)?;
    // Auto Kern on and off at several sizes, each text on its own row: kern2.png.
    let mut d = DocState::new(Document::new(1600, 1400, 72.0, Some(Rgba::WHITE)));
    let mut y = 10.0;
    for size in [12.0, 24.0, 48.0, 96.0] {
        for bold in [false, true] {
            for kern in [true, false] {
                k.text_style.size = size;
                k.text_style.bold = bold;
                k.text_auto_kern = kern;
                block(&mut d, &k, (10.0, y, 1590.0, y + size), false, "Hello wave Typography LT AV To", |_| {});
                y += size * 1.4;
            }
        }
    }
    std::fs::write(dir.join("kern2.png"), saved(&d)?)?;
    // Kerning pairs between two "l"s (which kern with nothing), at 24, 48 and 96 px, Auto Kern on
    // (left column) and off (right): the distance between the l's is the pair's spacing.
    // pairs_arial.png for Fireworks MX on Windows, pairs_liberation.png (Liberation Sans, Arial's
    // metrics) for Fireworks MX and CS6 under Wine.
    for (file, font) in [("pairs_arial.png", "Arial"), ("pairs_liberation.png", "Liberation Sans")] {
        let mut d = DocState::new(Document::new(900, 3500, 72.0, Some(Rgba::WHITE)));
        let mut y = 10.0;
        for size in [24.0, 48.0, 96.0] {
            for pair in PAIRS {
                for (col, kern) in [(0.0, true), (450.0, false)] {
                    let mut p = k.clone();
                    p.text_style.font = font.into();
                    p.text_style.size = size;
                    p.text_style.bold = false;
                    p.text_auto_kern = kern;
                    block(&mut d, &p, (10.0 + col, y, 440.0 + col, y + size), false, &format!("l{pair}l"), |_| {});
                }
                y += size * 1.25;
            }
        }
        std::fs::write(dir.join(file), saved(&d)?)?;
    }
    println!("-> {}", dir.display());
    Ok(())
}
