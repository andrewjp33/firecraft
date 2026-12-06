//! Each character's advance in TEXT, in font units and at SIZE px (exact, and accumulated with
//! whole-pixel rounding both ways Fireworks MX might place them): glyph_advances FONT SIZE TEXT.
//! FONT is a family or PostScript name (fonts from FP_FONT_DIRS and the system).
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (Some(name), Some(size), Some(text)) = (a.get(1), a.get(2).and_then(|s| s.parse::<f64>().ok()), a.get(3)) else {
        eprintln!("usage: glyph_advances FONT SIZE TEXT");
        return;
    };
    let Some(f) = firecraft_text::FontDb::shared().resolve(name, false, false).map(|r| r.font) else {
        eprintln!("no font {name}");
        return;
    };
    let k = size / f64::from(f.units_per_em());
    let (mut exact, mut each) = (0.0f64, 0i64);
    println!("{} upem {}", f.subfamily(), f.units_per_em());
    for c in text.chars() {
        let g = f.glyph_index(c);
        let adv = f64::from(f.advance(g));
        use firecraft_text::font::face::HintStyle;
        let hinted = [HintStyle::Mono, HintStyle::Normal, HintStyle::Light]
            .map(|st| f.hinted_advance_with(g, size as f32, st).unwrap_or(f64::NAN));
        println!(
            "{c:?} gid {g} {adv} units = {:.3} px, hinted {hinted:?}; pen exact {:.3} (rounded {}), each rounded {}",
            adv * k,
            exact,
            (exact + 0.5).floor(),
            each
        );
        exact += adv * k;
        each += (adv * k + 0.5).floor() as i64;
    }
}
