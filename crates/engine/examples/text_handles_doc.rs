//! A document for measuring how Fireworks MX resizes text blocks with the Pointer's handles:
//! text_handles_doc <out.png>. A growing block (a click) "Grow with me" in Arial 24 at 40,40 and a
//! fixed one (a drag) at 40,150, 200 wide, in Arial 18, long enough to wrap.
use firecraft_doc::Document;
use firecraft_engine::text::{self, new_text};
use firecraft_engine::{DocState, ToolOptions};
use firecraft_raster::Rgba;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).ok_or("usage: text_handles_doc <out.png>")?;
    let mut d = DocState::new(Document::new(400, 300, 72.0, Some(Rgba::WHITE)));
    let mut o = ToolOptions {
        fill: Some(Rgba::new(30, 30, 160, 255)),
        ..ToolOptions::default()
    };
    o.text_style.font = "Arial".into();
    o.text_style.size = 24.0;
    let r = d.start_new_text(new_text((40.0, 40.0, 41.0, 64.0), true, &o));
    d.change_text(r, |t| text::insert(t, 0, "Grow with me", None));
    d.commit_live_edit();
    o.text_style.size = 18.0;
    let r = d.start_new_text(new_text((40.0, 150.0, 240.0, 168.0), false, &o));
    d.change_text(r, |t| text::insert(t, 0, "A fixed block that has to wrap across lines", None));
    d.commit_live_edit();
    std::fs::write(&out, firecraft_io::save_fireworks_png(&d.doc)?)?;
    Ok(())
}
