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
    println!("-> {}", dir.display());
    Ok(())
}
