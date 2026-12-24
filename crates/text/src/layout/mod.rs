//! Satz von Original-Text (09 §5, Laufzeitergebnisse 8a).
//!
//! # Breitenmodell (09 §5.6, B)
//!
//! ```text
//! v_i = round_half_up( ((advance(g_i) + kern_i) · PTSf/upm + fb) · HSCf ) + t
//! t   = RKNf · PTSf / 10      hinter JEDER Glyphe, nicht gerundet
//! fb  = 0,027 · PTSf bei Faux-Fett
//! kern_i: Paar-Kerning der Schrift zur nächsten Glyphe gleicher Schrift und Größe (auch über
//!         Laufgrenzen, T7); an, wenn die Story-Kerning-Art (/11) ≥ 1 bzw. ohne Story ATKb
//! ```
//! Ausrichtung mit `w_a = Σ v_i − t_letzte`; Rahmen = Vereinigung aus Vorschubbox und Tinten-Box
//! (Faux-Fett links `PTSf/72`, rechts `PTSf/36`, Faux-Kursiv geschert), nach außen gerundet.
//! Oben `TOP = Anker_y − ceil(asc·PTSf)` (erste Zeile), unten `BOT = ceil(letzte Grundlinie +
//! desc·PTSf)`.
//!
//! # Rahmenarten
//!
//! - **Punkttext** (`TFTi 0`): Zeilen nur an `\r`, `\u{3}`, `\n`; Anker = Ausrichtungspunkt der ersten
//!   Grundlinie. Bitgleich zur Python-Referenz `layout.layout_point_text` (bis auf Tabulatoren, die
//!   die Referenz nicht kennt, und die Absatzausrichtung je Absatz).
//! - **Rahmen fester Breite** (`TFTi 1`, A): Umbruch an Leerzeichen (und nach Bindestrichen),
//!   Erstzeileneinzug `PINf`, Blocksatz; Höhe = Oberkante + em-Höhe der ersten Zeile + Zeilenabstände
//!   (Testdateien T1/T2/T8: 200×100 → 80 px, Zeilenabstand exakt 30 → 110 px; 8/8 ohne den
//!   JS-Sonderfall `setTextRectangleAuto`), erste Grundlinie = Oberkante + lateinische Oberlänge
//!   ([`Font::roman_ascent`], Pixelvergleich T1/T2/T8).
//! - **Text auf Pfad** (`TFTi 2`, A): ungerundete Vorschübe (T3: Rahmen an der Linie exakt), Glyphenmitte
//!   auf dem Pfad, Drehung (`TAMi 0`) bzw. aufrecht/geschert nach `TAMi`, Versatz `CHOf`, Ausrichtung
//!   über die Pfadlänge; Laufweite entlang der um [`PATH_TEXT_OFFSET`] bzw.
//!   [`PATH_TEXT_OFFSET_UPRIGHT`] zur Glyphenoberseite versetzten Kurve (Geraden unverändert);
//!   Glyphen jenseits der Pfadenden sind unsichtbar. Rahmen = Hülle der Boxen
//!   (Tinte waagerecht, em-Ober-/Unterlänge senkrecht) der sichtbaren Glyphen.
//! - **Text in Pfad** (`TFTi 3`, A): Umbruch in den waagerechten Spannen der Form, erste Grundlinie =
//!   Formoberkante + lateinische Oberlänge, Zeilen außerhalb der Form unsichtbar (T2: Rahmen exakt).
//! - **Vertikal** (`ORIi` 1/3, A): eine Spalte je Zeile, lateinische Glyphen um 90° gedreht; Rahmen
//!   `PTSf` breit auf dem Anker zentriert, Höhe = Zeilenbreite (T5).
//! - **RTL** (`ORIi` 2): Ausrichtung und Rahmen wie links→rechts (T5); Abschnitte mit RTL-Schrift
//!   (Hebräisch/Arabisch) werden umgekehrt gesetzt (vereinfachte Bidi-Regel, kein vollständiges UAX #9).

// Pixel and geometry math: indices come from image sizes and loop bounds, which
// clippy::indexing_slicing can't see, so it would flag nearly every line.
#![allow(clippy::indexing_slicing)]

mod hit;
pub mod path;
mod types;

pub use hit::{Caret, HitResult};
pub use types::*;

use std::collections::HashMap;
use std::sync::Arc;

use crate::support::Rect;

use crate::clusters;
use crate::font::borrow::{self, is_borrowed};
use crate::font::{Font, FontDb};
use crate::model::EM_BASELINE;
use crate::model::{Alignment, CharAttrs, FrameKind, Orientation, PathTextMode, TextBlock, TextRun};
use crate::raster::Affine;

/// Versatz (px) der Kurve, entlang der das Original die Laufweite von Text auf Pfad misst, für
/// Modi mit gedrehter Grundlinie (drehen, waagerecht verzerrt), zur Glyphenoberseite. A, Laufzeit
/// phase5 `pt_kreis`, `pt_kreis2`: driftfrei wären Arial 20 pt ≈ 5,3, Arial 40 pt ≈ 6,6,
/// Myriad 20 pt ≈ 2,8, innen ≈ 7 – eine geschlossene Regel ergibt sich daraus nicht.
pub const PATH_TEXT_OFFSET: f64 = 5.0;

/// Versatz für aufrechte Glyphen (Modus senkrecht, vertikal verzerrt; Korpus 09 T3 am besten bei 2).
pub const PATH_TEXT_OFFSET_UPRIGHT: f64 = 2.0;

/// Shown width (px) of a horizontal fixed-width frame of width 0 (re 63 section 2.2, B: script
/// `addNewText` with a zero-width rect gives an object 14 px wide and no ink).
pub const ZERO_WIDTH_FRAME: f64 = 10.0;

/// Umbruchart eines Steuerzeichens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Break {
    /// `\r`: Absatzende.
    Paragraph,
    /// `\u{3}` oder `\n`: Zeilenumbruch im Absatz.
    Line,
}

fn break_kind(ch: char) -> Option<Break> {
    match ch {
        '\r' => Some(Break::Paragraph),
        '\n' | '\u{3}' | '\u{2028}' => Some(Break::Line),
        '\u{2029}' => Some(Break::Paragraph),
        _ => None,
    }
}

/// Zeichen mit starker RTL-Richtung (Hebräisch, Arabisch, Syrisch, Thaana, NKo, Präsentationsformen).
fn is_rtl(ch: char) -> bool {
    matches!(ch as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
}

/// Zeichen mit starker LTR-Richtung (Buchstaben/Ziffern außerhalb der RTL-Bereiche).
fn is_strong_ltr(ch: char) -> bool {
    ch.is_alphanumeric() && !is_rtl(ch)
}

/// Ein gesetztes Element (Glyphe) während des Satzes.
#[derive(Debug, Clone)]
struct Item {
    ch: char,
    char_index: usize,
    char_len: usize,
    run: usize,
    font: Arc<Font>,
    /// The run's own font ([`PositionedGlyph::line_font`]).
    line_font: Arc<Font>,
    /// [`PositionedGlyph::scale`].
    scale: f64,
    gid: u16,
    kern_on: bool,
    tab: bool,
    /// HarfBuzz: Vorschub in Font-Einheiten (inkl. Kerning) und Versatz.
    hb_advance: Option<(i32, i32, i32)>,
    adv: f64,
    trk: f64,
}

/// Rohzeile vor dem Positionieren.
#[derive(Debug, Clone)]
struct RawLine {
    items: Vec<Item>,
    /// Lauf, der für leere Zeilen und Absatzabstände gilt (Lauf des Umbruchzeichens davor).
    meta_run: usize,
    para_start: bool,
    /// Zeichenbereich inklusive abschließendem Umbruchzeichen.
    chars: std::ops::Range<usize>,
    /// Breite für die Ausrichtung beim Umbruch (ohne Leerzeichen am Ende).
    wrapped: bool,
    last_of_paragraph: bool,
}

/// Setzt einen Textblock mit den Systemschriften ([`FontDb::shared`]) und Standardeinstellungen.
pub fn layout_simple(block: &TextBlock) -> TextLayout {
    layout(block, &FontDb::shared(), &LayoutOptions::default())
}

/// Setzt einen Textblock. Fehlende Schriften werden durch die Rückfall-Schrift ersetzt (Name in
/// [`TextLayout::missing_fonts`]); ohne jede Schrift entsteht ein Layout ohne Glyphen.
pub fn layout(block: &TextBlock, fonts: &FontDb, opts: &LayoutOptions) -> TextLayout {
    // Vertical text, and Fireworks MX's right-to-left text (Fireworks CS draws that as ordinary
    // text): laid out as horizontal lines, then placed.
    let turned = block.orientation.is_vertical()
        || (block.em_box_lines && block.orientation == Orientation::HorizontalRtl);
    if turned && block.path.is_none() {
        let mut flat = TextBlock {
            orientation: Orientation::HorizontalLtr,
            ..block.clone()
        };
        // Vertical columns break at line breaks, and in a block of fixed height where the next
        // character (one em tall) would pass its bottom (measured 2026-12-06: 240 px of 18 px
        // characters hold 13 a column, broken between words).
        if block.orientation.is_vertical() {
            flat.flat_columns = true;
            flat.bounds.right = if block.column_wrap {
                flat.bounds.left + (block.bounds.bottom - block.bounds.top)
            } else {
                flat.bounds.left + 1.0e6
            };
        }
        let mut lay = Builder::new(&flat, fonts, opts).run();
        orient(&mut lay, block);
        return lay;
    }
    Builder::new(block, fonts, opts).run()
}

/// Fireworks MX's right-to-left horizontal text: each line's characters mirrored.
fn mirror_lines(lay: &mut TextLayout, block: &TextBlock) {
    for line in &lay.lines {
        // Mirrored within the span its characters cover (spaces ending a wrapped line left
        // out, a justified or stretched line's whole width counted; measured 2026-12-06).
        // A justified or stretched line of a fixed block is mirrored within the block's width:
        // one that can't be spread (a single character) ends up on the right.
        let start = line.start;
        let spread = block.kind == FrameKind::FixedWidth
            && lay.glyphs[line.glyphs.clone()].first().is_some_and(|g| {
                block
                    .runs
                    .get(g.run)
                    .is_some_and(|r| matches!(r.attrs.alignment, Alignment::Justify | Alignment::Stretch))
            });
        let ink_end = lay.glyphs[line.glyphs.clone()]
            .iter()
            .filter(|g| !g.ch.is_whitespace())
            .map(|g| g.x + g.advance - g.tracking)
            .fold(start, f64::max);
        let end = if spread { ink_end.max(f64::from(block.bounds.right)) } else { ink_end };
        // Each character mirrored without the spacing after it (tracking, a justified line's
        // spread), so the gaps stay between the characters.
        for g in &mut lay.glyphs[line.glyphs.clone()] {
            let x = start + end - (g.x + g.advance - g.tracking);
            g.transform.e += x - g.x;
            g.x = x;
        }
    }
}

/// Each column's size and how far its near edge is from the first column's, for vertical text
/// laid out as lines (see [`orient`]).
fn column_places(lay: &TextLayout, block: &TextBlock) -> Vec<(f64, f64)> {
    let cs = !block.em_box_lines;
    let mut columns: Vec<(f64, f64)> = Vec::with_capacity(lay.lines.len());
    let mut before: Option<f64> = None;
    for line in &lay.lines {
        let size = lay.glyphs[line.glyphs.clone()].iter().map(|g| g.size).fold(0.0, f64::max);
        let size = if size > 0.0 {
            size
        } else {
            block.runs.first().map_or(12.0, |r| r.attrs.size)
        };
        let spacing = before.map_or(0.0, |y| line.baseline - y);
        let start = columns.last().map_or(0.0, |&(s, at)| {
            if cs { at + s / 2.0 + spacing - size / 2.0 } else { at + s + spacing - size }
        });
        before = Some(line.baseline);
        columns.push((size, start));
    }
    columns
}

/// The other orientations. Fireworks MX (measured with its Convert to Paths, Arial 24):
/// vertical text stacks the characters upright, one column per line, each column one em wide
/// (left to right, `ORIi` 3, or right to left, 1) and each character one em tall, centred in the
/// column at `round(left + (em - advance) / 2)`, the baselines whole pixels one em apart from
/// `top + 0.8 em`; the alignment places a column within the block's height. Between two columns
/// is what the second's line spacing is more than its size (measured 2026-12-17: leading 100,
/// 120 and 150%, 50 px, mixed sizes, space after). Right-to-left horizontal text (`ORIi` 2)
/// mirrors each line's characters.
///
/// Fireworks CS's vertical text (CS6, measured 2026-12-17, Arial and DejaVu Sans) is upright too,
/// the columns right to left whatever `ORIi` says and their middles a line spacing apart, the
/// first baseline 0.88 em below the column's top. Point text has its anchor in the middle of the
/// first column, at its top, middle or bottom by the alignment; in a block the first column's
/// middle is the font's Latin ascent less 0.36 em from the right edge. Its spacing around a
/// change of size isn't matched (45 px between 30 and 48 px columns at 120%).
fn orient(lay: &mut TextLayout, block: &TextBlock) {
    let cs = !block.em_box_lines;
    let point = block.kind == FrameKind::Point;
    let b = block.bounds;
    let (left, top) = (f64::from(b.left), f64::from(b.top));
    lay.orientation = block.orientation;
    lay.decorations.clear();
    if block.orientation == Orientation::HorizontalRtl {
        mirror_lines(lay, block);
        return;
    }
    let columns = column_places(lay, block);
    let width = columns.iter().map(|&(s, at)| at + s).fold(0.0, f64::max);
    let first_size = columns.first().map_or(0.0, |c| c.0);
    let rtl = cs || block.orientation == Orientation::VerticalRtl;
    // The near edge of the first column: the right one for columns right to left.
    let near = match (cs, point) {
        (true, true) => left + first_size / 2.0,
        (true, false) => {
            let ascent = lay.glyphs.first().map_or(0.72, |g| g.line_font.roman_ascent());
            f64::from(b.right) - (ascent - 0.36) * first_size + first_size / 2.0
        }
        _ if rtl => left + width,
        _ => left,
    };
    let mut right = if cs { f64::NEG_INFINITY } else { left };
    let mut bottom = if cs { f64::NEG_INFINITY } else { top };
    let (mut leftmost, mut topmost) = (if cs { f64::INFINITY } else { left }, if cs { f64::INFINITY } else { top });
    for (line, &(size, start)) in lay.lines.iter_mut().zip(&columns) {
        let glyphs = &mut lay.glyphs[line.glyphs.clone()];
        let col_left = if rtl { near - start - size } else { near + start };
        let rows = glyphs
            .iter()
            .map(|g| g.char_index.saturating_sub(line.chars.start) + 1)
            .max()
            .unwrap_or(0) as f64;
        // The alignment along the column, within the block's height.
        let height = f64::from(b.bottom) - top;
        let align = glyphs
            .first()
            .and_then(|g| block.runs.get(g.run))
            .map(|r| r.attrs.alignment)
            .unwrap_or_default();
        // A column of fixed height, justified or stretched, fills it (Fireworks MX, measured
        // 2026-12-06, every column, the last too): Justify spaces out its characters, Stretch
        // draws them taller. Spaces ending the column don't count.
        let ink_rows = glyphs
            .iter()
            .filter(|g| !g.ch.is_whitespace())
            .map(|g| g.char_index.saturating_sub(line.chars.start) + 1)
            .max()
            .unwrap_or(0) as f64;
        let room = block.column_wrap && ink_rows > 0.0 && height > ink_rows * size;
        // Centred and right-aligned columns are placed without the spaces ending them, as lines
        // are (measured 2026-12-06: "Vertical " centred in 200 px starts 10 px lower than with
        // its space counted).
        // The column's pair kerning shortens it too ("Ve" right-aligned: 2 px lower).
        let kerning: f64 = if block.auto_kern && !cs {
            glyphs
                .windows(2)
                .filter(|w| {
                    let (a, b) = (&w[0], &w[1]);
                    !b.ch.is_whitespace()
                        && b.char_index == a.char_index + 1
                        && Arc::ptr_eq(&a.font, &b.font)
                })
                .map(|w| f64::from(w[0].font.legacy_kerning(w[0].glyph_id, w[1].glyph_id) as i16) * w[1].font.kerning_scale(w[1].size))
                .sum()
        } else {
            0.0
        };
        let free = height - ink_rows * size - kerning;
        // Fireworks CS's point text stands on its anchor, with no height of its own.
        let free = if cs && point { free } else { free.max(0.0) };
        let (step, scale) = match align {
            Alignment::Justify if room && ink_rows > 1.0 => (size + (height - ink_rows * size) / (ink_rows - 1.0), 1.0),
            Alignment::Stretch if room => {
                let f = height / (ink_rows * size);
                (size * f, f)
            }
            _ => (size, 1.0),
        };
        let shift = match align {
            Alignment::Center => free / 2.0,
            Alignment::Right => free,
            _ => 0.0,
        };
        // Whole pixels as a C cast rounds them: `(int)(v + 0.5)`, towards zero for negatives
        // (measured: a centred column's first baseline at -44 from -44.8).
        let pixel = |v: f64| if cs { v } else { (v + 0.5).trunc() };
        // Down the column: one em a character, less the pair kerning (MX applies it here too,
        // scaled as across: "Ve" in Arial 24 puts the e 1 px higher).
        let first = if cs { 0.88 } else { EM_BASELINE };
        let mut down = top + shift + first * size * scale;
        let mut prev: Option<(usize, u16, Arc<Font>)> = None;
        for g in glyphs.iter_mut() {
            let row = g.char_index.saturating_sub(line.chars.start);
            if let Some((r, gid, font)) = &prev {
                down += (row - r) as f64 * step;
                if !cs && row == r + 1 && block.auto_kern && Arc::ptr_eq(font, &g.font) {
                    down +=
                        f64::from(font.legacy_kerning(*gid, g.glyph_id) as i16) * font.kerning_scale(g.size);
                }
            } else {
                down += row as f64 * step;
            }
            prev = Some((row, g.glyph_id, g.font.clone()));
            let exact = g.font.advance(g.glyph_id) as f64 * g.size * g.scale / g.font.units_per_em() as f64 * g.h_scale;
            let x = pixel(col_left + (size - exact) / 2.0);
            let y = pixel(down) - (line.baseline - g.y);
            g.transform.e += x - g.x;
            g.transform.f += y - g.y;
            g.x = x;
            g.y = y;
            if scale != 1.0 {
                // Taller about its baseline.
                g.transform.c *= scale;
                g.transform.d *= scale;
            }
        }
        line.baseline = col_left + size / 2.0;
        line.start = top + shift;
        leftmost = leftmost.min(col_left);
        topmost = topmost.min(if cs { top + shift } else { top });
        right = right.max(col_left + size);
        bottom = bottom.max(top + shift + (rows - 1.0).max(0.0) * step + size * scale);
    }
    if lay.lines.is_empty() {
        (leftmost, topmost, right, bottom) = (left, top, left, top);
    }
    lay.frame = Rect::new(leftmost as f32, topmost as f32, right as f32, bottom as f32);
    lay.frame_exact = [leftmost, topmost, right, bottom];
}

/// The fonts that draw the text's emoji (❤️, 👩🏿‍🦰), by cluster: the run's own font when it's an
/// emoji font with all of it, else the platform's ([`FontDb::emoji_font`]). Emoji no font here
/// has are drawn a character at a time, as other text.
fn emoji_fonts(block: &TextBlock, run_fonts: &[Option<Arc<Font>>], fonts: &FontDb) -> HashMap<String, Arc<Font>> {
    let mut out: HashMap<String, Arc<Font>> = HashMap::new();
    let mut missing: Vec<String> = Vec::new();
    for (r, own) in block.runs.iter().zip(run_fonts) {
        let Some(own) = own else { continue };
        for (_, c) in clusters::clusters(&r.text) {
            if !clusters::is_emoji(c) || out.contains_key(c) || missing.iter().any(|m| m == c) {
                continue;
            }
            let has_all = own.has_color_glyphs()
                && c.chars().filter(|&ch| !clusters::is_default_ignorable(ch)).all(|ch| own.has_glyph(ch));
            match if has_all { Some(own.clone()) } else { fonts.emoji_font(c) } {
                Some(f) => {
                    out.insert(c.to_owned(), f);
                }
                None => missing.push(c.to_owned()),
            }
        }
    }
    out
}

/// A run's font as asked for: family, bold, italic.
type FaceKey = (String, bool, bool);

/// The fonts that draw the characters a run's own font lacks (see [`FontDb::borrow`]).
fn borrowed_fonts(
    block: &TextBlock,
    run_fonts: &[Option<Arc<Font>>],
    emoji: &HashMap<String, Arc<Font>>,
    fonts: &FontDb,
) -> HashMap<(char, bool, bool), Arc<Font>> {
    let mut lacking: HashMap<(bool, bool), Vec<char>> = HashMap::new();
    for (r, font) in block.runs.iter().zip(run_fonts) {
        let Some(font) = font else { continue };
        // Emoji drawn with an emoji font don't need fonts of their own.
        let own: String = clusters::clusters(&r.text)
            .filter(|(_, c)| !emoji.contains_key(*c))
            .map(|(_, c)| c)
            .collect();
        for ch in own.chars().filter(|&c| is_borrowed(c)) {
            let chars = lacking.entry((r.attrs.bold, r.attrs.italic)).or_default();
            if !chars.contains(&ch) && !font.has_glyph(ch) {
                chars.push(ch);
            }
        }
    }
    let mut out = HashMap::new();
    for ((bold, italic), chars) in lacking {
        let found = fonts.borrow(&chars, bold, italic);
        out.extend(found.into_iter().map(|(c, f)| ((c, bold, italic), f)));
    }
    out
}

struct Builder<'a> {
    block: &'a TextBlock,
    opts: &'a LayoutOptions,
    run_fonts: Vec<Option<Arc<Font>>>,
    missing: Vec<String>,
    /// Fonts for the characters their run's font lacks, by the run's bold and italic.
    borrowed: HashMap<(char, bool, bool), Arc<Font>>,
    /// Fonts for the text's emoji, by cluster ([`emoji_fonts`]).
    emoji: HashMap<String, Arc<Font>>,
    default_attrs: CharAttrs,
}

impl<'a> Builder<'a> {
    fn new(block: &'a TextBlock, fonts: &FontDb, opts: &'a LayoutOptions) -> Self {
        let mut missing = Vec::new();
        let mut cache: Vec<(FaceKey, Option<Arc<Font>>)> = Vec::new();
        let run_fonts: Vec<Option<Arc<Font>>> = block
            .runs
            .iter()
            .map(|r| {
                // The family's bold or italic face when it has one (as Windows picks it for
                // Fireworks MX: Arial bold is Arial Bold's own outlines and advances); only a
                // family without one is emboldened or slanted (see `faux_styles`).
                let key = (r.attrs.font.clone(), r.attrs.bold, r.attrs.italic);
                if let Some((_, f)) = cache.iter().find(|(n, _)| *n == key) {
                    return f.clone();
                }
                let res = fonts.resolve(&r.attrs.font, r.attrs.bold, r.attrs.italic);
                if res.as_ref().is_none_or(|x| x.substituted) && !missing.contains(&r.attrs.font) {
                    missing.push(r.attrs.font.clone());
                }
                let f = res.map(|x| x.font);
                cache.push((key, f.clone()));
                f
            })
            .collect();
        let emoji = emoji_fonts(block, &run_fonts, fonts);
        let borrowed = borrowed_fonts(block, &run_fonts, &emoji, fonts);
        Self {
            block,
            opts,
            borrowed,
            emoji,
            run_fonts,
            missing,
            default_attrs: CharAttrs::default(),
        }
    }

    fn attrs(&self, run: usize) -> &CharAttrs {
        self.block
            .runs
            .get(run)
            .map(|r| &r.attrs)
            .unwrap_or(&self.default_attrs)
    }

    /// Kerning-Schalter je Zeichen (Story `/11` vor `ATKb`).
    fn kern_flags(&self, n: usize) -> Vec<bool> {
        let mut v = vec![self.block.auto_kern; n];
        if let Some(sk) = &self.block.story_kerning {
            let mut i = 0usize;
            for r in sk {
                for _ in 0..r.len {
                    if i >= n {
                        break;
                    }
                    if let Some(k) = r.kind {
                        v[i] = k.is_on();
                    }
                    i += 1;
                }
            }
        }
        v
    }

    /// The font that draws `ch` in run `r`: its own, or the one the character is borrowed from.
    fn glyph_font(&self, r: &TextRun, ch: char, own: &Arc<Font>) -> Arc<Font> {
        self.borrowed
            .get(&(ch, r.attrs.bold, r.attrs.italic))
            .filter(|_| !own.has_glyph(ch))
            .unwrap_or(own)
            .clone()
    }

    fn run(self) -> TextLayout {
        let n_chars = self.block.char_count();
        let kern = self.kern_flags(n_chars);
        // 1. Zeichen → Elemente, Zeilen an Umbruchzeichen
        let mut lines: Vec<RawLine> = vec![RawLine {
            items: Vec::new(),
            meta_run: 0,
            para_start: true,
            chars: 0..0,
            wrapped: false,
            last_of_paragraph: true,
        }];
        let mut ci = 0usize;
        for (ri, r) in self.block.runs.iter().enumerate() {
            let font = self.run_fonts[ri].clone();
            for (_, cluster) in clusters::clusters(&r.text) {
                // An emoji with its font: shaped as one, so a sequence becomes the font's one
                // picture (a woman, a skin tone and red hair: one woman with red hair).
                if let (Some(efont), Some(line_font)) = (self.emoji.get(cluster), font.clone())
                    && cluster.chars().all(|c| break_kind(c).is_none())
                {
                    let scale = if Arc::ptr_eq(efont, &line_font) {
                        1.0
                    } else {
                        borrow::scale(&line_font, efont)
                    };
                    let seg: Vec<Item> = cluster
                        .chars()
                        .map(|ch| {
                            let idx = ci;
                            ci += 1;
                            Item {
                                ch,
                                char_index: idx,
                                char_len: 1,
                                run: ri,
                                font: efont.clone(),
                                line_font: line_font.clone(),
                                scale,
                                gid: efont.glyph_index(ch),
                                kern_on: kern.get(idx).copied().unwrap_or(true),
                                tab: false,
                                hb_advance: None,
                                adv: 0.0,
                                trk: 0.0,
                            }
                        })
                        .collect();
                    let shaped = shape_segment(&seg, false).unwrap_or(seg);
                    if let Some(l) = lines.last_mut() {
                        l.chars.end = ci;
                        l.items.extend(shaped);
                    }
                    continue;
                }
                for ch in cluster.chars() {
                    let idx = ci;
                    ci += 1;
                    if let Some(b) = break_kind(ch) {
                        if let Some(l) = lines.last_mut() {
                            l.chars.end = idx + 1;
                            l.last_of_paragraph = b == Break::Paragraph;
                        }
                        lines.push(RawLine {
                            items: Vec::new(),
                            meta_run: ri,
                            para_start: b == Break::Paragraph,
                            chars: idx + 1..idx + 1,
                            wrapped: false,
                            last_of_paragraph: true,
                        });
                        continue;
                    }
                    let Some(line_font) = font.clone() else { continue };
                    let mut font = self.glyph_font(r, ch, &line_font);
                    let mut hb_advance = None;
                    // Joiners and variation selectors steer the character before them: they go
                    // with its font, and where that lacks them they're nothing, not a box.
                    if clusters::is_default_ignorable(ch) && !font.has_glyph(ch) {
                        let before = lines.last().and_then(|l| l.items.last()).map(|it| it.font.clone());
                        match before.filter(|f| f.has_glyph(ch)) {
                            Some(f) => font = f,
                            None => hb_advance = Some((0, 0, 0)),
                        }
                    }
                    let scale = if Arc::ptr_eq(&font, &line_font) {
                        1.0
                    } else {
                        borrow::scale(&line_font, &font)
                    };
                    let tab = ch == '\t';
                    let gid = if tab || hb_advance.is_some() {
                        font.glyph_index(' ')
                    } else {
                        font.glyph_index(ch)
                    };
                    if let Some(l) = lines.last_mut() {
                        l.chars.end = idx + 1;
                        l.items.push(Item {
                            ch,
                            char_index: idx,
                            char_len: 1,
                            run: ri,
                            font,
                            line_font,
                            scale,
                            gid,
                            kern_on: kern.get(idx).copied().unwrap_or(true),
                            tab,
                            hb_advance,
                            adv: 0.0,
                            trk: 0.0,
                        });
                    }
                }
            }
        }
        // 2. Shaping (optional) und Vorschübe
        let unrounded = self.block.kind == FrameKind::OnPath;
        for l in &mut lines {
            if self.opts.shaping == Shaping::Harfbuzz {
                self.shape_line(l);
            }
            self.advances(&mut l.items, unrounded);
        }
        // 3. Umbruch bei Rahmen- und Formtext
        match self.block.kind {
            FrameKind::FixedWidth => {
                let w = (self.block.bounds.right - self.block.bounds.left) as f64;
                lines = self.wrap(lines, &|_| Some((0.0, w)));
            }
            FrameKind::InPath => return self.in_path(lines, n_chars),
            _ => {}
        }
        self.position(lines, n_chars)
    }

    /// Vorschübe nach dem Breitenmodell (09 §5.6). Tabulatoren erhalten ihren Vorschub erst beim
    /// Positionieren.
    fn advances(&self, items: &mut [Item], unrounded: bool) {
        let n = items.len();
        // Fireworks MX (through Windows; docs/behavior/text.md#auto-kern): exact advances, the
        // `kern` table's pair kerning scaled by the font's cell height; with Auto Kern off each
        // advance rounded on its own.
        let mx = self.block.em_box_lines && !unrounded;
        for i in 0..n {
            let a = self.attrs(items[i].run).clone();
            let k = a.size * items[i].scale / items[i].font.units_per_em() as f64;
            let trk = a.tracking_px();
            items[i].trk = trk;
            if items[i].tab {
                items[i].adv = 0.0;
                continue;
            }
            let next = items.get(i + 1).filter(|nx| {
                !nx.tab && Arc::ptr_eq(&nx.font, &items[i].font) && self.attrs(nx.run).size == a.size
            });
            let borrowed = !Arc::ptr_eq(&items[i].font, &items[i].line_font);
            let extra = if mx && borrowed && a.bold {
                // Windows' made-up bold hardly widens the fonts it lends (0.001 em a character,
                // fallback_probe.png's last row).
                0.0
            } else if faux_styles(&a, &items[i].font).0 {
                FAUX_BOLD_ADVANCE * a.size
            } else {
                0.0
            };
            if mx && items[i].hb_advance.is_none() {
                let font = &items[i].font;
                let kern = match next {
                    Some(nx) if items[i].kern_on => font.legacy_kerning(items[i].gid, nx.gid),
                    _ => 0,
                };
                let pair = next.map(|nx| (items[i].ch, nx.ch));
                let kern_px = if items[i].kern_on {
                    mx_pair_kerning(font, pair, kern, a.size)
                } else {
                    0.0
                };
                let v = (font.advance(items[i].gid) as f64 * k + extra) * a.h_scale + kern_px * a.h_scale + trk;
                // Auto Kern on: the exact advances, the characters at fractional positions
                // (Fireworks MX on Windows, measured 2026-12-06 on helloText2.png and
                // autokern_probe.png: "lo" and "Hello" in Arial 96 match to the pixel; FireCraft
                // put them on whole pixels before). Auto Kern off: each advance rounded to whole
                // pixels on its own and added up (exact at 24 and 48 px; at 96 px Fireworks MX
                // makes Arial's 53.39 px "e" 54). Toggling moves the characters by those
                // fractions, as it does in Fireworks MX.
                if items[i].kern_on {
                    items[i].adv = v;
                } else {
                    items[i].adv = (v + 0.5).floor();
                }
                continue;
            }
            let base = match items[i].hb_advance {
                Some((adv, _, _)) => adv as f64,
                None => {
                    let kern = match next {
                        Some(nx) if items[i].kern_on => items[i].font.kerning(items[i].gid, nx.gid),
                        _ => 0,
                    };
                    items[i].font.advance(items[i].gid) as f64 + kern as f64
                }
            };
            let v = (base * k + extra) * a.h_scale;
            items[i].adv = if unrounded {
                v + trk
            } else {
                (v + 0.5).floor() + trk
            };
        }
    }

    /// HarfBuzz-Shaping einer Zeile: Abschnitte gleicher Schrift/Größe/Richtung werden mit rustybuzz
    /// gesetzt (Ligaturen an, Kerning nach Schalter).
    fn shape_line(&self, line: &mut RawLine) {
        let items = std::mem::take(&mut line.items);
        let mut out: Vec<Item> = Vec::with_capacity(items.len());
        let mut i = 0;
        while i < items.len() {
            let mut j = i + 1;
            let rtl = is_rtl(items[i].ch);
            while j < items.len()
                && !items[j].tab
                && !items[i].tab
                && Arc::ptr_eq(&items[j].font, &items[i].font)
                && items[j].run == items[i].run
                && items[j].kern_on == items[i].kern_on
                && (is_rtl(items[j].ch) == rtl || !is_strong_ltr(items[j].ch) && !is_rtl(items[j].ch))
            {
                j += 1;
            }
            let seg = &items[i..j];
            if seg[0].tab {
                out.extend_from_slice(seg);
                i = j;
                continue;
            }
            match shape_segment(seg, rtl) {
                Some(mut v) => out.append(&mut v),
                None => out.extend_from_slice(seg),
            }
            i = j;
        }
        line.items = out;
    }

    /// Greedy-Umbruch an Leerzeichen (und nach Bindestrichen). `span(i)` liefert (x links, Breite)
    /// der Ausgabezeile `i`; `None` = kein Platz mehr (der Rest bleibt in einer Überlaufzeile).
    fn wrap(&self, lines: Vec<RawLine>, span: &dyn Fn(usize) -> Option<(f64, f64)>) -> Vec<RawLine> {
        let mut out: Vec<RawLine> = Vec::new();
        for l in lines {
            let indent = if l.para_start {
                l.items.first().map(|it| self.attrs(it.run).indent).unwrap_or(0.0)
            } else {
                0.0
            };
            if l.items.is_empty() {
                out.push(l);
                continue;
            }
            let mut start = 0usize;
            let mut first = true;
            let items = &l.items;
            while start < items.len() {
                let avail = span(out.len()).map(|s| s.1).unwrap_or(f64::INFINITY);
                let width = if first { avail - indent } else { avail };
                let mut x = 0.0;
                let mut last_break: Option<usize> = None;
                let mut end = items.len();
                for (k, it) in items.iter().enumerate().skip(start) {
                    // A vertical column: each character takes one em (see `TextBlock::column_wrap`).
                    let (adv, trk) = if self.block.column_wrap {
                        (self.attrs(it.run).size, 0.0)
                    } else if it.tab {
                        (self.tab_advance(x), it.trk)
                    } else {
                        (it.adv, it.trk)
                    };
                    let fit = x + adv - trk;
                    if !it.ch.is_whitespace() && fit > width + 1e-9 && k > start {
                        end = match last_break {
                            Some(b) if b > start => b,
                            _ => k,
                        };
                        break;
                    }
                    x += adv;
                    if it.ch == ' ' || it.ch == '\u{3000}' || it.ch == '-' {
                        last_break = Some(k + 1);
                    }
                }
                let chunk: Vec<Item> = items[start..end].to_vec();
                let c0 = if first {
                    l.chars.start
                } else {
                    chunk.first().map(|c| c.char_index).unwrap_or(l.chars.start)
                };
                let c1 = if end >= items.len() {
                    l.chars.end
                } else {
                    items[end].char_index
                };
                // After a character wider than the block that ends a paragraph, Fireworks MX has no
                // room for the paragraph's break either: it goes on a line of its own (measured
                // 2026-12-17).
                let lone_break = match chunk.as_slice() {
                    [it] if self.block.em_box_lines && !self.block.column_wrap && !it.tab => {
                        let break_at = it.char_index + it.char_len;
                        (end >= items.len() && it.adv - it.trk > width + 1e-9 && l.chars.end > break_at)
                            .then_some((it.run, break_at))
                    }
                    _ => None,
                };
                out.push(RawLine {
                    items: chunk,
                    meta_run: l.meta_run,
                    para_start: first && l.para_start,
                    chars: c0..lone_break.map_or(c1, |(_, at)| at),
                    wrapped: end < items.len() || lone_break.is_some(),
                    last_of_paragraph: end >= items.len() && lone_break.is_none() && l.last_of_paragraph,
                });
                if let Some((run, at)) = lone_break {
                    out.push(RawLine {
                        items: Vec::new(),
                        meta_run: run,
                        para_start: false,
                        chars: at..c1,
                        wrapped: false,
                        last_of_paragraph: l.last_of_paragraph,
                    });
                }
                first = false;
                start = end;
            }
        }
        out
    }

    /// Vorschub eines Tabulators an der Stelle `x` (relativ zum Zeilenbeginn): bis zum nächsten
    /// Vielfachen von [`LayoutOptions::tab_interval`], das mindestens `tab_min_gap` entfernt ist.
    fn tab_advance(&self, x: f64) -> f64 {
        let iv = self.opts.tab_interval.max(1.0);
        let mut stop = ((x / iv).floor() + 1.0) * iv;
        while stop - x < self.opts.tab_min_gap {
            stop += iv;
        }
        stop - x
    }

    /// Relative Lagen der Elemente einer Zeile (Tabulatoren aufgelöst, RTL-Abschnitte umgekehrt):
    /// liefert (Reihenfolge der Elemente in visueller Folge, x je Element relativ, Breite, w_a).
    fn arrange(&self, items: &mut [Item]) -> (Vec<usize>, Vec<f64>, f64, f64) {
        let mut x = 0.0;
        for it in items.iter_mut() {
            if it.tab {
                it.adv = self.tab_advance(x);
            }
            x += it.adv;
        }
        let w = x;
        let wa = items.last().map(|l| w - l.trk).unwrap_or(0.0);
        let order = self.visual_order(items);
        let mut xs = vec![0.0; items.len()];
        let mut x = 0.0;
        for &i in &order {
            xs[i] = x;
            x += items[i].adv;
        }
        (order, xs, w, wa)
    }

    /// Visuelle Reihenfolge: RTL-Abschnitte umgekehrt; bei RTL-Absatzrichtung auch die Abschnitte.
    fn visual_order(&self, items: &[Item]) -> Vec<usize> {
        let n = items.len();
        let para_rtl = self.block.orientation == Orientation::HorizontalRtl;
        if !items.iter().any(|it| is_rtl(it.ch)) {
            // rein lateinische Zeilen stehen auch bei RTL-Absatzrichtung wie links→rechts (T5)
            return (0..n).collect();
        }
        // Richtung je Element: stark RTL/LTR, neutral erbt die vorige starke Richtung
        let mut cur = para_rtl;
        let mut segs: Vec<(bool, Vec<usize>)> = Vec::new();
        for (i, it) in items.iter().enumerate() {
            if is_rtl(it.ch) {
                cur = true;
            } else if is_strong_ltr(it.ch) {
                cur = false;
            }
            match segs.last_mut() {
                Some((d, v)) if *d == cur => v.push(i),
                _ => segs.push((cur, vec![i])),
            }
        }
        // HarfBuzz liefert RTL-Abschnitte bereits in visueller Folge
        for (d, v) in segs.iter_mut() {
            if *d && self.opts.shaping == Shaping::Original {
                v.reverse();
            }
        }
        if para_rtl {
            segs.reverse();
        }
        segs.into_iter().flat_map(|(_, v)| v).collect()
    }

    /// Oberlänge (px, inkl. Grundlinienversatz) und Unterlänge einer Zeile; leere Zeilen nutzen die
    /// Attribute `fallback_run`.
    fn line_extents(&self, items: &[Item], fallback_run: usize) -> (f64, f64, f64) {
        let mut asc = f64::NEG_INFINITY;
        let mut desc = f64::NEG_INFINITY;
        let mut emb = f64::NEG_INFINITY;
        for it in items {
            let a = self.attrs(it.run);
            asc = asc.max(it.line_font.ascent() * a.size + a.baseline_shift);
            desc = desc.max(it.line_font.descent() * a.size - a.baseline_shift);
            emb = emb.max((1.0 - it.line_font.ascent()) * a.size - a.baseline_shift);
        }
        if items.is_empty() {
            let a = self.attrs(fallback_run);
            match self.run_fonts.get(fallback_run).cloned().flatten() {
                Some(f) => {
                    asc = f.ascent() * a.size;
                    desc = f.descent() * a.size;
                    emb = (1.0 - f.ascent()) * a.size;
                }
                None => {
                    asc = 0.0;
                    desc = 0.0;
                    emb = 0.0;
                }
            }
        }
        (asc, desc, emb)
    }

    /// How far the first baseline sits below the block's top for this font and size.
    fn first_ascent(&self, font: &Font, size: f64) -> f64 {
        if self.block.em_box_lines {
            EM_BASELINE * size
        } else {
            font.roman_ascent() * size
        }
    }

    /// The largest type on a line, for Fireworks MX's em-box lines.
    fn line_size(&self, items: &[Item], fallback_run: usize) -> f64 {
        let size = items
            .iter()
            .map(|it| self.attrs(it.run).size)
            .fold(f64::NEG_INFINITY, f64::max);
        if size.is_finite() {
            size
        } else {
            self.attrs(fallback_run).size
        }
    }

    /// The largest Latin ascent on a line, pixels. Not counting baseline shifts: shifted characters
    /// leave the line where it is, also when all of it is shifted (Fireworks MX and CS6, measured
    /// 2026-12-17).
    fn roman_ascent(&self, items: &[Item], fallback_run: usize) -> f64 {
        let v = items
            .iter()
            .map(|it| {
                let a = self.attrs(it.run);
                self.first_ascent(&it.line_font, a.size)
            })
            .fold(f64::NEG_INFINITY, f64::max);
        if v.is_finite() {
            return v;
        }
        let a = self.attrs(fallback_run);
        if self.block.em_box_lines {
            return EM_BASELINE * a.size;
        }
        self.run_fonts
            .get(fallback_run)
            .cloned()
            .flatten()
            .map(|f| f.roman_ascent() * a.size)
            .unwrap_or(0.0)
    }

    /// Zeilenabstand vor einer Zeile (größter Wert der Zeichen der Zeile) und Absatzabstand.
    fn line_step(&self, l: &RawLine) -> f64 {
        let meta = l.items.first().map(|it| it.run).unwrap_or(l.meta_run);
        let mut step = f64::NEG_INFINITY;
        for it in &l.items {
            step = step.max(self.attrs(it.run).line_advance());
        }
        if l.items.is_empty() {
            step = self.attrs(meta).line_advance();
        }
        if l.para_start {
            // The space after the paragraph before is that of its end (its break), the space before
            // this one its own (Fireworks MX and CS6, measured 2026-12-17).
            step += self.attrs(l.meta_run).space_after + self.attrs(meta).space_before;
        }
        step
    }

    fn alignment_of(&self, l: &RawLine) -> Alignment {
        let run = l.items.first().map(|it| it.run).unwrap_or(l.meta_run);
        self.attrs(run).alignment
    }

    /// Positioniert waagerechte Zeilen (Punkttext, Rahmen) bzw. vertikale Spalten und Pfadtext.
    // Die Zeilenschleife greift auf Vorgänger-Daten und mehrere Felder derselben Zeile zu.
    #[allow(clippy::needless_range_loop)]
    fn position(mut self, mut lines: Vec<RawLine>, n_chars: usize) -> TextLayout {
        let b = self.block;
        let fixed = b.kind == FrameKind::FixedWidth;
        let on_path = b.kind == FrameKind::OnPath && b.path.as_ref().is_some_and(|p| !p.contours.is_empty());
        // Text am Pfad zeigt wie im Original nur den ersten Absatz (m1 Nebenbefund zu Q-16: TX2 mit
        // drei Absätzen an P2 hat im Original nur die Tinte von „Zeile eins“, 50,390–104,408)
        let first_para_end = lines
            .iter()
            .find(|l| l.last_of_paragraph)
            .map(|l| l.chars.end)
            .unwrap_or(n_chars);
        if on_path {
            // Pfadtext ist einzeilig: Umbrüche entfallen
            lines = join_for_path(lines, n_chars);
        }
        // Fireworks CS draws nothing of a block that one of its characters is too wide for (CS6,
        // measured 2026-12-17, as TW-40 found). Fireworks MX, and so FireCraft's own text, gives
        // such a character a line of its own, sticking out of the block.
        let too_narrow = fixed && !b.em_box_lines && {
            let width = (b.bounds.right - b.bounds.left) as f64;
            lines
                .iter()
                .flat_map(|l| l.items.iter())
                .any(|it| !it.tab && !it.ch.is_whitespace() && it.adv - it.trk > width + 1e-9)
        };
        let y_anchor = b.bounds.top as f64;
        let mut out_lines: Vec<LineLayout> = Vec::new();
        let mut glyphs: Vec<PositionedGlyph> = Vec::new();
        let mut decorations = Vec::new();
        let mut lefts: Vec<f64> = Vec::new();
        let mut rights: Vec<f64> = Vec::new();
        let first_ext = self.line_extents(&lines[0].items, 0);
        // Rahmentext: Höhe nach em-Boxen (oben asc·PTSf), Glyphen aber mit der ersten Grundlinie auf
        // Oberkante + lateinische Oberlänge (A, siehe Font::roman_ascent)
        let mut y = if fixed { y_anchor + first_ext.0 } else { y_anchor };
        let base_shift = if fixed {
            first_ext.0 - self.roman_ascent(&lines[0].items, 0)
        } else {
            0.0
        };
        let last_run = b.runs.len().saturating_sub(1);
        let n_lines = lines.len();
        let mut last_ext = first_ext;
        let mut last_base = y - base_shift;
        for li in 0..n_lines {
            if li > 0 {
                y += self.line_step(&lines[li]);
            }
            let fallback = if li == n_lines - 1 && lines[li].items.is_empty() {
                last_run
            } else {
                lines[li].meta_run
            };
            let ext = self.line_extents(&lines[li].items, if li == 0 { 0 } else { fallback });
            last_ext = ext;
            let align = self.alignment_of(&lines[li]);
            let para_start = lines[li].para_start;
            let wrapped = lines[li].wrapped;
            let chars = lines[li].chars.clone();
            let items = &mut lines[li].items;
            // Paragraph indent (TW-204, re 60 section 3): the first line of every paragraph moves
            // by the indent, on point text as on fixed-width text (text on a path ignores it)
            let indent = if para_start && !on_path {
                items.first().map(|it| self.attrs(it.run).indent).unwrap_or(0.0)
            } else {
                0.0
            };
            // Leerzeichen am Ende umbrochener Zeilen zählen für die Ausrichtung nicht
            let (order, mut xs, w, mut wa) = self.arrange(items);
            if fixed && wrapped {
                wa = trimmed_width(items);
            }
            // A fixed-width line that is justified (or stretched) fills the width (Fireworks MX,
            // measured 2026-12-06, docs/behavior/text.md#justify-and-stretch; Fireworks CS6 the
            // same, the user checked): Justify spaces out the characters of every line, the last
            // too; Stretch widens the glyphs.
            let justify = fixed && !b.flat_columns && matches!(align, Alignment::Justify | Alignment::Stretch);
            let mut stretch = 1.0;
            if justify {
                let width = (b.bounds.right - b.bounds.left) as f64 - indent;
                if align == Alignment::Stretch {
                    stretch = stretch_line(items, &order, &mut xs, width, wa);
                } else {
                    letter_space_line(items, &order, &mut xs, width - wa);
                }
            }
            let x0 = line_x(&b.bounds, fixed, align, indent, wa);
            let g0 = glyphs.len();
            let mut carets = vec![x0 + w; chars.len() + 1];
            // TW-214 (re 63 section 2.3): fixed-width text sits on whole pixels, each line at
            // `round(top + d·s + k·step)` (Arial 12 pt: 109/123/137 from 108.6). The hinted
            // rasterizer rounds the baseline (`render::snapped_origin`); the layout keeps the exact
            // value, which "Convert to Paths" needs (TW-56b, Myriad Pro 14 pt ink bottom 194)
            for (k, it) in items.iter().enumerate() {
                let g = self.glyph(it, x0 + xs[k], y - base_shift, li, stretch);
                for c in 0..it.char_len {
                    let ci = it.char_index + c;
                    if ci >= chars.start && ci < chars.end {
                        carets[ci - chars.start] = g.x + (it.adv - it.trk) * c as f64 / it.char_len as f64;
                    }
                }
                glyphs.push(g);
            }
            // Caret am Ende eines Umbruchzeichens = Zeilenende; Zeichen ohne Glyphe bekommen die Lage
            // der folgenden Glyphe
            fill_caret_gaps(&glyphs[g0..], &chars, &mut carets);
            // Rahmen horizontal: Vorschubbox ∪ Tinte; an indented line of point text keeps the
            // unindented start, so the object keeps its position (re 60 section 3)
            let (lo, hi) = self.ink_extent(&glyphs[g0..], (x0.min(x0 - indent), x0 + w));
            lefts.push(lo);
            rights.push(hi);
            underlines(b, &glyphs[g0..], &mut decorations);
            out_lines.push(LineLayout {
                chars,
                glyphs: g0..glyphs.len(),
                baseline: y - base_shift,
                start: x0,
                width: w,
                align_width: wa,
                ascent: ext.0,
                descent: ext.1,
                carets,
                paragraph_start: para_start,
            });
            last_base = y - base_shift;
        }
        let asc = first_ext.0;
        let desc = last_ext.1;
        let mut frame_exact = [
            lefts.iter().copied().fold(f64::INFINITY, f64::min),
            y_anchor - asc,
            rights.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            y + desc,
        ];
        let mut frame = Rect::new(
            (frame_exact[0] + 1e-6).floor() as f32,
            (y_anchor - (asc - 1e-9).ceil()) as f32,
            (frame_exact[2] - 1e-6).ceil() as f32,
            (frame_exact[3] - 1e-6).ceil() as f32,
        );
        if fixed {
            (frame_exact, frame) = self.fixed_frame(&lines, last_base, desc);
        }
        if too_narrow {
            glyphs.clear();
            decorations.clear();
            for l in &mut out_lines {
                l.glyphs = 0..0;
            }
        }
        let mut lay = TextLayout {
            kind: b.kind,
            orientation: b.orientation,
            frame,
            frame_exact,
            lines: out_lines,
            glyphs,
            decorations,
            antialias: b.antialias,
            hinting: self.opts.hinting,
            fireworks_mx: self.block.drawn_as_mx(),
            transformed: false,
            missing_fonts: std::mem::take(&mut self.missing),
            char_count: n_chars,
        };
        if on_path {
            self.place_on_path(&mut lay, first_para_end);
        }
        lay
    }

    /// The glyph of `it` with its pen at `gx` on line `line`, whose baseline is at `baseline`.
    /// `stretch`: how much wider the glyph is drawn than its run's own horizontal scale (a
    /// stretched line in Fireworks MX; 1 otherwise).
    fn glyph(&self, it: &Item, gx: f64, baseline: f64, line: usize, stretch: f64) -> PositionedGlyph {
        let mut a = self.attrs(it.run).clone();
        a.h_scale *= stretch;
        let gy = baseline - a.baseline_shift;
        let ksz = a.size * it.scale / it.font.units_per_em() as f64;
        let (faux_bold, faux_italic) = faux_styles(&a, &it.font);
        let tan = if faux_italic { self.opts.italic_shear } else { 0.0 };
        let (ox, oy) = it
            .hb_advance
            .map(|(_, dx, dy)| (dx as f64 * ksz, dy as f64 * ksz))
            .unwrap_or((0.0, 0.0));
        let transform = Affine {
            a: ksz * a.h_scale,
            b: 0.0,
            c: ksz * tan,
            d: -ksz,
            e: gx + ox,
            f: gy - oy,
        };
        PositionedGlyph {
            font: it.font.clone(),
            line_font: it.line_font.clone(),
            scale: it.scale,
            glyph_id: it.gid,
            char_index: it.char_index,
            char_len: it.char_len,
            ch: it.ch,
            run: it.run,
            line,
            x: gx,
            y: gy,
            size: a.size,
            advance: it.adv,
            tracking: it.trk,
            h_scale: a.h_scale,
            faux_bold,
            bold_stroke: if a.faux_bold { cs_bold_stroke(a.size) } else { a.size * FAUX_BOLD_STROKE },
            faux_italic,
            color: a.color,
            transform,
            visible: true,
            is_tab: it.tab,
        }
    }

    /// A line's horizontal frame: `start` (its advance box) grown to its glyphs' ink.
    fn ink_extent(&self, glyphs: &[PositionedGlyph], start: (f64, f64)) -> (f64, f64) {
        let (mut lo, mut hi) = start;
        for g in glyphs {
            if g.is_tab {
                continue;
            }
            let o = g.font.outline(g.glyph_id);
            let k = g.size * g.scale / g.font.units_per_em() as f64;
            let tan = if g.faux_italic {
                self.opts.italic_shear / g.h_scale
            } else {
                0.0
            };
            let Some((ix0, ix1)) = o.ink_x_sheared(tan) else {
                continue;
            };
            let (el, er) = if g.faux_bold {
                (FAUX_BOLD_INK.0 * g.size, FAUX_BOLD_INK.1 * g.size)
            } else {
                (0.0, 0.0)
            };
            lo = lo.min(g.x + ix0 * k * g.h_scale - el);
            hi = hi.max(g.x + ix1 * k * g.h_scale + er);
        }
        (lo, hi)
    }

    /// A fixed-width frame (exact, and as shown): the block's width, down to the last line's
    /// descent.
    fn fixed_frame(
        &self,
        lines: &[RawLine],
        last_base: f64,
        desc: f64,
    ) -> ([f64; 4], Rect) {
        let b = self.block;
        let y_anchor = b.bounds.top as f64;
        let last_run = b.runs.len().saturating_sub(1);
        // TW-214 (re 63 section 2.3, B): the horizontal frame ends at the descent (`head.yMin`)
        // below the unrounded last baseline, rounded up; one line is `ceil((d + desc)·s)`
        // (Arial 12/15/30/60 pt -> 13/16/32/63, Myriad Pro 60 -> 58, Times 60 -> 61), each
        // further line adds leading·s (Arial 12 pt, three lines: 42). Corpus of stored fixed
        // frames: bottom exact 630/676 (before, with the em box rounded: 305/676)
        let em_bottom = b.em_box_lines.then(|| {
            let last = lines.last().map_or(&[][..], |l| l.items.as_slice());
            last_base + (1.0 - EM_BASELINE) * self.line_size(last, last_run)
        });
        let bottom = em_bottom.unwrap_or(last_base + desc);
        let mut frame_exact = [b.bounds.left as f64, y_anchor, b.bounds.right as f64, bottom];
        let bottom = if em_bottom.is_some() {
            bottom
        } else {
            (bottom - 1e-6).ceil()
        };
        // a frame of width 0 (script `addNewText` with a zero-width rect) shows 10 px wide,
        // without ink (re 63 section 2.2: object 14 px wide incl. the 2 px margins)
        let right = if b.bounds.right <= b.bounds.left {
            frame_exact[2] = b.bounds.left as f64 + ZERO_WIDTH_FRAME;
            b.bounds.left + ZERO_WIDTH_FRAME as f32
        } else {
            b.bounds.right
        };
        (frame_exact, Rect::new(b.bounds.left, b.bounds.top, right, bottom as f32))
    }

    /// Text auf Pfad: Glyphen entlang der ersten Pfadkontur platzieren (A, siehe Moduldoku).
    fn place_on_path(&self, lay: &mut TextLayout, first_para_end: usize) {
        let Some(tp) = self.block.path.as_ref() else {
            return;
        };
        let Some(c) = tp.contours.first() else { return };
        let sampler = path::PathSampler::new(c, tp.reversed);
        // Laufweite entlang einer um PATH_TEXT_OFFSET zur Glyphenoberseite versetzten Kurve
        // (Laufzeit phase5 `pt_kreis*`: Radius der Verteilung = Pfadradius + 4,3 px, unabhängig
        // von Radius, Schriftgröße und Grundlinienversatz, innen −4,3; Gerade unverändert).
        let delta = match tp.mode {
            PathTextMode::Rotate | PathTextMode::SkewHorizontal => PATH_TEXT_OFFSET,
            PathTextMode::Vertical | PathTextMode::SkewVertical => PATH_TEXT_OFFSET_UPRIGHT,
        };
        let ocum = sampler.offset_cum(delta);
        let len = ocum.last().copied().unwrap_or(0.0);
        let Some(line) = lay.lines.first().cloned() else {
            return;
        };
        let start = match self.alignment_of_first() {
            Alignment::Center => (len - line.align_width) / 2.0,
            Alignment::Right => len - line.align_width,
            _ => 0.0,
        } + tp.offset;
        let x_line0 = line.start;
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        lay.decorations.clear();
        for g in lay.glyphs.iter_mut() {
            let k = g.size * g.scale / g.font.units_per_em() as f64;
            let core = g.advance - g.tracking;
            let half = core / 2.0;
            let s_mid = start + (g.x - x_line0) + half;
            g.visible = !g.is_tab && s_mid >= 0.0 && s_mid <= len && g.char_index < first_para_end;
            let Some((p, th)) = sampler.at(sampler.path_s(&ocum, s_mid)) else {
                continue;
            };
            let (sn, cs) = th.sin_cos();
            // Bildachsen der Glyphe: t = Laufrichtung (x), nrm = „unten“ (−y) im Dokument
            let (t, nrm) = match tp.mode {
                PathTextMode::Rotate => ([cs, sn], [-sn, cs]),
                PathTextMode::Vertical => ([1.0, 0.0], [0.0, 1.0]),
                PathTextMode::SkewVertical => ([cs, sn], [0.0, 1.0]),
                PathTextMode::SkewHorizontal => ([1.0, 0.0], [-sn, cs]),
            };
            let tan_it = if g.faux_italic {
                self.opts.italic_shear
            } else {
                0.0
            };
            let bls = g.y - line.baseline; // −BLSf
            g.transform = Affine {
                a: t[0] * k * g.h_scale,
                b: t[1] * k * g.h_scale,
                c: t[0] * k * tan_it - nrm[0] * k,
                d: t[1] * k * tan_it - nrm[1] * k,
                e: p[0] - t[0] * half + nrm[0] * bls,
                f: p[1] - t[1] * half + nrm[1] * bls,
            };
            if !g.visible {
                continue;
            }
            // Rahmen: Box aus Tinte (x) und em-Ober-/Unterlänge (y) im Glyphensystem
            let o = g.font.outline(g.glyph_id);
            let upm = g.font.units_per_em() as f64;
            let (ix0, ix1) = o.ink.map(|b| (b[0], b[1])).unwrap_or((0.0, core / k));
            let (ya, yd) = (g.line_font.ascent() * upm / g.scale, -g.line_font.descent() * upm / g.scale);
            for q in [[ix0, yd], [ix1, yd], [ix0, ya], [ix1, ya]] {
                let r = g.transform.apply(q);
                lo[0] = lo[0].min(r[0]);
                lo[1] = lo[1].min(r[1]);
                hi[0] = hi[0].max(r[0]);
                hi[1] = hi[1].max(r[1]);
            }
        }
        if lo[0].is_finite() {
            lay.frame_exact = [lo[0], lo[1], hi[0], hi[1]];
            lay.frame = Rect::new(
                (lo[0] + 1e-6).floor() as f32,
                (lo[1] + 1e-6).floor() as f32,
                (hi[0] - 1e-6).ceil() as f32,
                (hi[1] - 1e-6).ceil() as f32,
            );
        }
    }

    fn alignment_of_first(&self) -> Alignment {
        self.attrs(0).alignment
    }

    /// Text in Pfad (A): Zeilen laufen in den waagerechten Spannen der Form von oben nach unten;
    /// Zeilen, deren em-Band nicht mehr in die Form passt, sind unsichtbar.
    fn in_path(self, lines: Vec<RawLine>, n_chars: usize) -> TextLayout {
        let polys = self
            .block
            .path
            .as_ref()
            .map(|p| path::polygons(&p.contours))
            .unwrap_or_default();
        let Some((ytop, ybot)) = path::y_range(&polys) else {
            // keine Form: wie Punkttext am Benutzerrahmen
            return self.position(lines, n_chars);
        };
        // Schätzung für den Umbruch: gleichmäßiger Zeilenabstand der ersten Zeile
        // erste Grundlinie = Oberkante der Form + lateinische Oberlänge (A, `t2_frames`: Rahmen oben/unten
        // exakt); eine Zeile passt, solange ihr Band [Grundlinie − Oberlänge, Grundlinie + Unterlänge]
        // in der Form liegt
        let first = lines.first().map(|l| l.items.as_slice()).unwrap_or(&[]);
        let ra = self.roman_ascent(first, 0);
        let (_, desc, _) = self.line_extents(first, 0);
        let step = first
            .iter()
            .map(|it| self.attrs(it.run).line_advance())
            .fold(f64::NEG_INFINITY, f64::max);
        let step = if step.is_finite() {
            step.max(1.0)
        } else {
            self.attrs(0).line_advance().max(1.0)
        };
        let span_at = |base: f64, asc: f64, desc: f64| -> Option<(f64, f64)> {
            if base + desc > ybot + 1e-6 {
                return None;
            }
            path::band_span(&polys, base - asc, base + desc).map(|(l, r)| (l, r - l))
        };
        let first_base = ytop + ra;
        let wrapped = self.wrap(lines, &|i| span_at(first_base + i as f64 * step, ra, desc));
        // als Punkttext an der ersten Grundlinie setzen, dann jede Zeile in ihre Spanne schieben
        let mut block = self.block.clone();
        block.kind = FrameKind::Point;
        block.bounds = Rect::new(0.0, first_base as f32, 0.0, 0.0);
        let inner = Builder {
            block: &block,
            opts: self.opts,
            run_fonts: self.run_fonts.clone(),
            missing: self.missing.clone(),
            borrowed: HashMap::new(), // (the glyphs are chosen already)
            emoji: HashMap::new(),
            default_attrs: CharAttrs::default(),
        };
        let mut lay = inner.position(wrapped, n_chars);
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for line in lay.lines.iter_mut() {
            let gl = &lay.glyphs[line.glyphs.clone()];
            let ra_line = gl
                .iter()
                .map(|g| g.line_font.roman_ascent() * g.size)
                .fold(ra, f64::max);
            let span = span_at(line.baseline, ra_line, line.descent.max(0.0));
            let align = lay
                .glyphs
                .get(line.glyphs.start)
                .map(|g| block.runs[g.run].attrs.alignment)
                .unwrap_or_default();
            let (dx, visible) = match span {
                Some((l, w)) => {
                    let x0 = match align {
                        Alignment::Center => l + (w - line.align_width) / 2.0,
                        Alignment::Right => l + w - line.align_width,
                        _ => l,
                    };
                    (x0 - line.start, true)
                }
                None => (0.0, false),
            };
            line.start += dx;
            for c in line.carets.iter_mut() {
                *c += dx;
            }
            for g in &mut lay.glyphs[line.glyphs.clone()] {
                g.x += dx;
                g.transform = g.transform.translated(dx, 0.0);
                g.visible = visible && !g.is_tab;
                if g.visible {
                    if let Some(r) = g.ink_bounds() {
                        lo[0] = lo[0].min(r.left as f64);
                        hi[0] = hi[0].max(r.right as f64);
                    }
                    lo[0] = lo[0].min(g.x);
                    hi[0] = hi[0].max(g.x + g.advance);
                    lo[1] = lo[1].min(g.y - g.line_font.ascent() * g.size);
                    hi[1] = hi[1].max(g.y + g.line_font.descent() * g.size);
                }
            }
        }
        lay.decorations.clear();
        for line in &lay.lines {
            let gs: Vec<PositionedGlyph> = lay.glyphs[line.glyphs.clone()]
                .iter()
                .filter(|g| g.visible)
                .cloned()
                .collect();
            underlines(&block, &gs, &mut lay.decorations);
        }
        if lo[0].is_finite() {
            lay.frame_exact = [lo[0], lo[1], hi[0], hi[1]];
            lay.frame = Rect::new(
                (lo[0] + 1e-6).floor() as f32,
                (lo[1] + 1e-6).floor() as f32,
                (hi[0] - 1e-6).ceil() as f32,
                (hi[1] - 1e-6).ceil() as f32,
            );
        }
        lay.kind = FrameKind::InPath;
        lay
    }
}

/// Fireworks MX's underline: its top below the baseline, and its thickness, over the text's size.
const FIREWORKS_UNDERLINE_DEPTH: f64 = 0.144;
const FIREWORKS_UNDERLINE_THICKNESS: f64 = 0.072;

/// Unterstreichungen einer Zeile (09 §6.5, A, gemessen an `t4_faux.fw.png`): Mitte = Grundlinie −
/// `post.underlinePosition`·k + 0,1·PTSf, Stärke = `post.underlineThickness`·k; von der ersten bis
/// zum Vorschubende der letzten unterstrichenen Glyphe (ohne deren Laufweite).
fn underlines(block: &TextBlock, glyphs: &[PositionedGlyph], out: &mut Vec<Decoration>) {
    let ul = |g: &PositionedGlyph| block.runs.get(g.run).is_some_and(|r| r.attrs.underline);
    let mut i = 0;
    while i < glyphs.len() {
        let g = &glyphs[i];
        if !ul(g) {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        // Fireworks MX underlines each stretch of one colour on its own, in that colour.
        let same = |h: &PositionedGlyph| {
            if block.drawn_as_mx() {
                h.color == g.color && h.y == g.y
            } else {
                Arc::ptr_eq(&h.line_font, &g.line_font) && h.size == g.size && h.y == g.y
            }
        };
        while j < glyphs.len() && ul(&glyphs[j]) && same(&glyphs[j]) {
            j += 1;
        }
        let upm = g.line_font.units_per_em() as f64;
        let k = g.size / upm;
        let (pos, th) = g
            .line_font
            .underline_metrics()
            .map(|(p, t)| (p as f64, t as f64))
            .unwrap_or((-upm / 10.0, upm / 20.0));
        let last = &glyphs[j - 1];
        let (x0, x1) = (g.x, last.x + last.advance - last.tracking);
        let (top, bottom) = if block.drawn_as_mx() {
            // Fireworks MX: whole pixels, by the text's size alone, not the font's own underline
            // (measured on Windows in 8 faces and under Wine at 97 sizes from 8 to 150).
            let top = g.y.round() + (FIREWORKS_UNDERLINE_DEPTH * g.size).round();
            (top, top + (FIREWORKS_UNDERLINE_THICKNESS * g.size).round().max(1.0))
        } else {
            let c = g.y - pos * k + UNDERLINE_EXTRA_DEPTH * g.size;
            let h = (th * k).max(0.0) / 2.0;
            (c - h, c + h)
        };
        let (x0, x1) = if block.drawn_as_mx() {
            (x0.round(), x1.round())
        } else {
            (x0, x1)
        };
        out.push(Decoration {
            quad: [[x0, top], [x1, top], [x1, bottom], [x0, bottom]],
            color: g.color,
            run: g.run,
        });
        i = j;
    }
}

/// Text on a path is one line: its lines joined, without their breaks.
fn join_for_path(lines: Vec<RawLine>, n_chars: usize) -> Vec<RawLine> {
    let mut all = RawLine {
        items: Vec::new(),
        meta_run: 0,
        para_start: true,
        chars: 0..n_chars,
        wrapped: false,
        last_of_paragraph: true,
    };
    for l in lines {
        all.items.extend(l.items);
    }
    vec![all]
}

/// The advance width of a wrapped line without its trailing spaces.
fn trimmed_width(items: &[Item]) -> f64 {
    let mut k = items.len();
    while k > 0 && items[k - 1].ch.is_whitespace() {
        k -= 1;
    }
    items[..k].iter().map(|it| it.adv).sum::<f64>() - items[..k].last().map(|it| it.trk).unwrap_or(0.0)
}

/// Where a line of advance width `wa` starts: fixed-width text aligns in its frame after the
/// indent; point text aligns about its anchor, moved by the indent.
fn line_x(bounds: &Rect, fixed: bool, align: Alignment, indent: f64, wa: f64) -> f64 {
    let x_anchor = bounds.left as f64;
    if fixed {
        let width = (bounds.right - bounds.left) as f64 - indent;
        let left = x_anchor + indent;
        match align {
            Alignment::Center => left + (width - wa) / 2.0,
            Alignment::Right => left + width - wa,
            _ => left,
        }
    } else {
        indent
            + match align {
                Alignment::Center => x_anchor - wa / 2.0,
                Alignment::Right => x_anchor - wa,
                _ => x_anchor,
            }
    }
}

/// Carets: the end of a break character is the line's end; a character without a glyph takes
/// the place of the glyph after it.
fn fill_caret_gaps(glyphs: &[PositionedGlyph], chars: &std::ops::Range<usize>, carets: &mut [f64]) {
    for k in (0..chars.len()).rev() {
        let ci = chars.start + k;
        if !glyphs
            .iter()
            .any(|g| ci >= g.char_index && ci < g.char_index + g.char_len)
        {
            carets[k] = carets[k + 1];
        }
    }
}

/// The pair kerning Fireworks MX applies, in pixels at `size`: the `kern` table's `units` scaled
/// by the font's cell height, except that it leaves out " A" and kerns "St" (in no table) by
/// " A"'s amount cut to whole pixels (measured 2026-12-06 on Windows, kernpairs_probe.png, and
/// under Wine, in Arial and Liberation Sans: "St" -1, -2, -4 px at 24, 48, 96 px, " A" 0).
fn mx_pair_kerning(font: &Font, pair: Option<(char, char)>, units: i32, size: f64) -> f64 {
    let scale = font.kerning_scale(size);
    match pair {
        Some((' ', 'A')) => 0.0,
        Some(('S', 't')) if units == 0 => {
            let a = font.legacy_kerning(font.glyph_index(' '), font.glyph_index('A'));
            (f64::from(a) * scale).trunc()
        }
        _ => f64::from(units) * scale,
    }
}

/// Whether bold and italic are made up for `font` (bold drawn thicker, italic slanted): when the
/// run asks for them and the face isn't already bold or italic, or asks for them whatever the face.
fn faux_styles(a: &CharAttrs, font: &Font) -> (bool, bool) {
    let (bold, italic) = crate::font::style_flags(font.subfamily());
    (a.faux_bold || (a.bold && !bold), a.faux_italic || (a.italic && !italic))
}

/// Fireworks MX's Justify: `extra` px shared out evenly between the line's characters (after
/// each but the last one before any spaces ending the line).
fn letter_space_line(items: &mut [Item], order: &[usize], xs: &mut [f64], extra: f64) {
    if extra <= 0.0 {
        return;
    }
    let mut last = items.len();
    while last > 0 && items[last - 1].ch.is_whitespace() {
        last -= 1;
    }
    if last < 2 {
        return;
    }
    // Spacing after the character, as tracking is (right-to-left text mirrors the characters
    // without it, so the gaps stay between them).
    let per = extra / (last - 1) as f64;
    for it in items.iter_mut().take(last - 1) {
        it.adv += per;
        it.trk += per;
    }
    let mut x = 0.0;
    for &i in order {
        xs[i] = x;
        x += items[i].adv;
    }
}

/// Fireworks MX's Stretch: the line's glyphs drawn wider so that its `natural` width (without
/// spaces ending it) fills `width`, or narrower for a character wider than that (measured
/// 2026-12-17). Returns the factor.
fn stretch_line(items: &mut [Item], order: &[usize], xs: &mut [f64], width: f64, natural: f64) -> f64 {
    if natural <= 0.0 || width <= 0.0 {
        return 1.0;
    }
    let s = width / natural;
    for it in items.iter_mut() {
        it.adv *= s;
        it.trk *= s;
    }
    let mut x = 0.0;
    for &i in order {
        xs[i] = x;
        x += items[i].adv;
    }
    s
}

/// Setzt einen Abschnitt mit rustybuzz. `None`, wenn die Schrift nicht lesbar ist.
fn shape_segment(seg: &[Item], rtl: bool) -> Option<Vec<Item>> {
    let first = seg.first()?;
    let face = rustybuzz::Face::from_slice(first.font.data(), first.font.index())?;
    let text: String = seg.iter().map(|i| i.ch).collect();
    let mut buf = rustybuzz::UnicodeBuffer::new();
    buf.push_str(&text);
    buf.set_direction(if rtl {
        rustybuzz::Direction::RightToLeft
    } else {
        rustybuzz::Direction::LeftToRight
    });
    let kern_tag = rustybuzz::ttf_parser::Tag::from_bytes(b"kern");
    let features = [rustybuzz::Feature::new(kern_tag, first.kern_on as u32, ..)];
    let gb = rustybuzz::shape(&face, &features, buf);
    // Byte-Offset → Index im Abschnitt
    let byte_to_idx: Vec<(usize, usize)> = text
        .char_indices()
        .enumerate()
        .map(|(i, (b, _))| (b, i))
        .collect();
    let idx_of = |cluster: u32| -> usize {
        byte_to_idx
            .iter()
            .rev()
            .find(|(b, _)| *b <= cluster as usize)
            .map(|(_, i)| *i)
            .unwrap_or(0)
    };
    let infos = gb.glyph_infos();
    let poss = gb.glyph_positions();
    let mut clusters: Vec<usize> = infos.iter().map(|g| idx_of(g.cluster)).collect();
    clusters.push(seg.len());
    let mut out = Vec::with_capacity(infos.len());
    for (k, (gi, gp)) in infos.iter().zip(poss).enumerate() {
        let ci = clusters[k];
        // Clusterlänge: Abstand zum nächsten anderen Cluster (in logischer Richtung)
        let mut next = seg.len();
        for &c in clusters.iter().take(infos.len()) {
            if c > ci && c < next {
                next = c;
            }
        }
        let src = &seg[ci.min(seg.len() - 1)];
        let same_cluster_before = clusters[..k].contains(&ci);
        out.push(Item {
            ch: src.ch,
            char_index: src.char_index,
            char_len: if same_cluster_before {
                0
            } else {
                (next - ci).max(1)
            },
            run: src.run,
            font: src.font.clone(),
            line_font: src.line_font.clone(),
            scale: src.scale,
            gid: gi.glyph_id as u16,
            kern_on: src.kern_on,
            tab: false,
            hb_advance: Some((gp.x_advance, gp.x_offset, gp.y_offset)),
            adv: 0.0,
            trk: 0.0,
        });
    }
    Some(out)
}
