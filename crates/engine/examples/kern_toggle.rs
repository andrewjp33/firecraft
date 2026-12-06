//! Where each character of TEXT lands with Auto Kern on and off (Fireworks MX's layout):
//! kern_toggle FONT SIZE BOLD TEXT, e.g. kern_toggle Arial 96 1 Hello.
use firecraft_engine::ToolOptions;
use firecraft_engine::text::{insert, layout_of, new_text, refresh};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (Some(font), Some(size), Some(bold), Some(s)) = (a.get(1), a.get(2).and_then(|v| v.parse::<f64>().ok()), a.get(3), a.get(4)) else {
        eprintln!("usage: kern_toggle FONT SIZE BOLD TEXT");
        return;
    };
    for kern in [true, false] {
        let mut o = ToolOptions::default();
        o.text_style.font = font.clone();
        o.text_style.size = size;
        o.text_style.bold = bold == "1";
        o.text_auto_kern = kern;
        let mut t = new_text((0.0, 0.0, 1.0, size), true, &o);
        insert(&mut t, 0, s, None);
        refresh(&mut t);
        let lay = layout_of(&t);
        let xs: Vec<String> = lay.glyphs.iter().map(|g| format!("{}{:.2}", g.ch, g.x)).collect();
        println!("auto kern {kern}: {}", xs.join(" "));
    }
}
