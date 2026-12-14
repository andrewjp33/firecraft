//! A document for checking how Fireworks MX and CS read FireCraft's text records (font names,
//! Fireworks CS's block): text_names_doc OUT.png, with texts made as the Text tool makes them:
//!
//! * a click (growing, CS point text), Open Sans in its Extrabold style, 40 px, centred;
//! * a drag (fixed block, CS box) 560 wide, Open Sans Light 32 with one word in Extrabold;
//! * a click, DejaVu Sans with Bold on (Windows' bold member of the family), right-aligned.
//!
//! Open Sans Extrabold and Light are Windows families of their own ("Open Sans Extrabold"), as
//! Akrobat's weights are. With NO_IMAGES set the texts are saved without their stored images, so
//! Fireworks lays them out itself; with MX_TEXT set the document's Text is Fireworks MX.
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).ok_or("usage: text_names_doc OUT.png")?;
    let mut o = ToolOptions {
        fill: Some(Rgba::BLACK),
        ..ToolOptions::default()
    };
    let mut d = DocState::new(Document::new(700, 400, 72.0, Some(Rgba::WHITE)));
    text::set_family(&mut o.text_style, "Open Sans");
    text::set_style(&mut o.text_style, "Extrabold");
    o.text_style.size = 40.0;
    o.text_style.align = 1;
    block(&mut d, &o, (350.0, 30.0, 351.0, 70.0), true, "Extrabold centred", |_| {});
    text::set_style(&mut o.text_style, "Light");
    o.text_style.size = 32.0;
    o.text_style.align = 0;
    block(&mut d, &o, (40.0, 140.0, 600.0, 172.0), false, "Light and Extrabold words in a block", |t| {
        text::format(t, 10..19, &|r| text::set_style(r, "Extrabold"));
    });
    text::set_family(&mut o.text_style, "DejaVu Sans");
    o.text_style.bold = true;
    o.text_style.align = 2;
    o.text_style.size = 30.0;
    block(&mut d, &o, (400.0, 300.0, 401.0, 330.0), true, "DejaVu Bold", |_| {});
    let mut doc = d.doc.clone();
    doc.mx_text = std::env::var_os("MX_TEXT").is_some();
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
    std::fs::write(out, firecraft_io::save_fireworks_png(&doc)?)?;
    Ok(())
}
