//! Emoji in text: sequences laid out as one picture in an emoji font's colors, and the invisible
//! characters around them never drawn as boxes.

use firecraft_text::{CharAttrs, Font, FontDb, LayoutOptions, TextBlock, TextLayout, TextRun, layout, render};

static UBUNTU: &[u8] = include_bytes!("../../ui-egui/fonts/Ubuntu-Regular.ttf");

/// The emoji font of this computer, if it has one (a build server may not).
const EMOJI_FONTS: &[&str] = &[
    "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
    "/usr/share/fonts/noto/NotoColorEmoji.ttf",
    "C:\\Windows\\Fonts\\seguiemj.ttf",
    "/System/Library/Fonts/Apple Color Emoji.ttc",
];

fn fonts(with_emoji: bool) -> FontDb {
    let mut db = FontDb::new();
    if let Ok(f) = Font::from_data(UBUNTU.to_vec(), 0) {
        db.add_font(f);
    }
    if with_emoji && let Some(p) = EMOJI_FONTS.iter().map(std::path::Path::new).find(|p| p.exists()) {
        db.add_file(p);
    }
    db
}

fn laid_out(db: &FontDb, text: &str) -> TextLayout {
    let attrs = CharAttrs {
        font: "Ubuntu".into(),
        size: 40.0,
        ..CharAttrs::default()
    };
    layout(&TextBlock::point(0.0, 50.0, vec![TextRun::new(text, attrs)]), db, &LayoutOptions::default())
}

#[test]
fn joiners_and_variation_selectors_are_never_boxes() {
    // Ubuntu has neither: they draw nothing and take no room.
    let db = fonts(false);
    let l = laid_out(&db, "a\u{FE0F}\u{200D}b");
    assert!(l.glyphs.iter().all(|g| g.glyph_id != 0), "{:?}", l.glyphs.iter().map(|g| g.glyph_id).collect::<Vec<_>>());
    let plain = laid_out(&db, "ab");
    let width = |l: &TextLayout| l.lines.first().map_or(0.0, |l| l.width);
    assert_eq!(width(&l), width(&plain));
}

#[test]
fn an_emoji_sequence_is_one_picture_in_its_colors() {
    let db = fonts(true);
    if db.emoji_font("😀").is_none() {
        println!("no emoji font here: skipped");
        return;
    }
    // A woman, a dark skin tone, a joiner and red hair: one glyph for all four characters.
    let l = laid_out(&db, "a\u{1F469}\u{1F3FF}\u{200D}\u{1F9B0}b");
    let woman: Vec<_> = l.glyphs.iter().filter(|g| g.char_index >= 1 && g.char_index < 5).collect();
    assert_eq!(woman.len(), 1, "one glyph");
    assert_eq!(woman.first().map(|g| g.char_len), Some(4));
    assert!(woman.iter().all(|g| g.is_color()));
    // Drawn in color over the letters, not as part of their coverage.
    let (letters, colors) = render::render_parts(&l, None);
    let colors = colors.map(|c| c.data().iter().filter(|p| p[3] > 0 && (p[0] != p[1] || p[1] != p[2])).count());
    assert!(colors.is_some_and(|n| n > 50), "colored pixels: {colors:?}");
    assert!(!letters.is_empty());
}

#[test]
fn an_emoji_painted_again_matches_a_fresh_one() {
    let (kept, fresh) = (fonts(true), fonts(true));
    if kept.emoji_font("😀").is_none() {
        println!("no emoji font here: skipped");
        return;
    }
    let moved = |db: &FontDb, dx: f64, dy: f64| {
        let mut l = laid_out(db, "\u{1F600}");
        for g in &mut l.glyphs {
            g.transform = g.transform.translated(dx, dy);
        }
        l
    };
    let l = moved(&kept, 0.0, 0.0);
    let b = render::ink_bounds(&l).inflate(2, 2);
    let first = render::color_layer(&l, b).map(|i| i.data().to_vec());
    assert!(first.as_ref().is_some_and(|d| d.iter().any(|p| p[3] > 0)), "painted");
    // Moved by whole pixels, from the kept painting and from a font that paints it anew.
    let shifted = firecraft_text::support::IRect::new(b.left + 7, b.top - 3, b.right + 7, b.bottom - 3);
    let again = render::color_layer(&moved(&kept, 7.0, -3.0), shifted).map(|i| i.data().to_vec());
    let anew = render::color_layer(&moved(&fresh, 7.0, -3.0), shifted).map(|i| i.data().to_vec());
    assert!(again == first && anew == first);
    // A part of it is that part of the whole.
    let half = firecraft_text::support::IRect::new(b.left, b.top, (b.left + b.right) / 2, b.bottom);
    let part = render::color_layer(&l, half).map(|i| i.data().to_vec());
    let (w, hw) = (b.width() as usize, half.width() as usize);
    let expected: Option<Vec<[u8; 4]>> = first.map(|d| d.chunks(w).flat_map(|row| row.iter().take(hw).copied()).collect());
    assert!(part == expected);
}
