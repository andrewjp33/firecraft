//! How closely FireCraft redraws each text of a Fireworks-saved file: text_fit_mx <file.png>
//!
//! Each top-level text is laid out and drawn as editing it would, and compared with the image
//! Fireworks stored for it: its block before and after, and the pixels off, as a part of the ink.
//! Set FP_FONT_DIRS to a folder with the fonts of the computer that saved the file.
use firecraft_doc::ElementKind;
use firecraft_raster::{Rgba, RgbaImage};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: text_fit_mx <file.png>")?;
    let doc = firecraft_io::open(&std::fs::read(&path)?, Some(path.clone()))?;
    for e in doc.layers.iter().flat_map(|l| l.elements(0)) {
        let ElementKind::Text(before) = &e.kind else { continue };
        let mut after = before.clone();
        firecraft_engine::text::refresh(&mut after);
        let (Some(a), Some(b)) = (&before.cached, &after.cached) else { continue };
        let (w, h) = (doc.width as i64, doc.height as i64);
        let draw = |bmp: &firecraft_doc::Bitmap| {
            let mut img = RgbaImage::new(w as u32, h as u32, Rgba::TRANSPARENT);
            img.draw(&bmp.image, bmp.x, bmp.y, 255);
            img
        };
        let (a, b) = (draw(a), draw(b));
        let (mut ink, mut off, mut worst) = (0i64, 0i64, 0i64);
        for (p, q) in a.pixels().iter().zip(b.pixels()) {
            let d = (i64::from(p.a) - i64::from(q.a)).abs();
            (ink, off, worst) = (ink + i64::from(p.a), off + d, worst.max(d));
        }
        println!(
            "{:?} {} {}: grows {}, block {:?} -> {:?}, {:.1}% of the ink off, worst {worst}",
            before.text,
            before.font,
            before.size,
            before.auto_width,
            before.rect,
            after.rect,
            off as f64 * 100.0 / ink.max(1) as f64
        );
    }
    Ok(())
}
