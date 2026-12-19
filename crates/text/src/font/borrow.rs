//! Characters a font lacks, borrowed from another one: Arial has no Japanese, so "日本語" set in
//! Arial is drawn with a Japanese font's glyphs. The text keeps its font (and so does the file);
//! only the glyphs come from elsewhere. Fireworks MX does this through Windows
//! (docs/behavior/text.md, "Characters the font lacks").

use std::collections::HashMap;
use std::sync::Arc;

use super::{Font, FontDb};

// The order within each list: Windows' own choice for Fireworks MX first (by the look and the
// widths of fallbackFonts.png), then Windows', macOS's and Linux's usual fonts.
const JAPANESE: &[&str] = &[
    "MS UI Gothic",
    "MS PGothic",
    "MS Gothic",
    "Yu Gothic UI",
    "Yu Gothic",
    "Meiryo UI",
    "Meiryo",
    "BIZ UDPGothic",
    "Hiragino Sans",
    "Hiragino Kaku Gothic ProN",
    "Noto Sans CJK JP",
    "Noto Sans JP",
    "IPAexGothic",
    "IPAPGothic",
    "IPAGothic",
    "TakaoPGothic",
    "VL PGothic",
];
const KOREAN: &[&str] = &[
    "Gulim",
    "Malgun Gothic",
    "Dotum",
    "Batang",
    "Apple SD Gothic Neo",
    "AppleGothic",
    "Noto Sans CJK KR",
    "Noto Sans KR",
    "NanumGothic",
    "UnDotum",
];
const CHINESE: &[&str] = &[
    "Microsoft YaHei",
    "SimSun",
    "Microsoft JhengHei",
    "PMingLiU",
    "MingLiU",
    "PingFang SC",
    "PingFang TC",
    "Hiragino Sans GB",
    "Heiti SC",
    "Noto Sans CJK SC",
    "Noto Sans SC",
    "Noto Sans CJK TC",
    "Noto Sans TC",
    "WenQuanYi Micro Hei",
    "WenQuanYi Zen Hei",
];
const OTHER: &[&str] = &[
    "Segoe UI",
    "Tahoma",
    "Segoe UI Symbol",
    "Arial Unicode MS",
    "Nirmala UI",
    "Leelawadee UI",
    "Ebrima",
    "Helvetica",
    "Lucida Grande",
    "Apple Symbols",
    "Noto Sans",
    "Noto Sans Symbols",
    "Noto Sans Symbols2",
    "DejaVu Sans",
    "Liberation Sans",
    "Droid Sans Fallback",
    "Ubuntu",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Script {
    Kana,
    Hangul,
    /// Characters Japanese, Chinese and Korean share, and their punctuation.
    Han,
    Other,
}

impl Script {
    const ALL: [Script; 4] = [Script::Kana, Script::Hangul, Script::Han, Script::Other];

    fn of(ch: char) -> Script {
        match u32::from(ch) {
            0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF65..=0xFF9F => Script::Kana,
            0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xFFA0..=0xFFDC => Script::Hangul,
            0x2E80..=0x303F | 0x3100..=0x312F | 0x3190..=0x31EF | 0x3200..=0x9FFF | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x2_0000..=0x3_FFFF => Script::Han,
            _ => Script::Other,
        }
    }

    /// The fonts to borrow from, best first.
    fn families(self) -> Vec<&'static str> {
        let lists: &[&[&'static str]] = match self {
            Script::Kana => &[JAPANESE, CHINESE],
            Script::Hangul => &[KOREAN],
            Script::Han => &[JAPANESE, CHINESE, KOREAN],
            Script::Other => &[OTHER, JAPANESE, KOREAN, CHINESE],
        };
        lists.concat()
    }
}

/// Whether a character its font lacks is borrowed. Not plain ASCII (a symbol font's own business),
/// nor what isn't drawn (spaces, controls, joiners, variation selectors), nor accents that
/// combine with the letter before them (another font's wouldn't sit on it), nor private
/// characters, which mean something else in every font.
pub fn is_borrowed(ch: char) -> bool {
    !(ch.is_ascii()
        || ch.is_whitespace()
        || ch.is_control()
        || matches!(
            u32::from(ch),
            0xAD | 0x300..=0x36F | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0x20D0..=0x20FF
                | 0xE000..=0xF8FF | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0xFEFF | 0xE_0000..
        ))
}

/// A family for each of `chars` (the characters of one text its font lacks): per script, the
/// first that has them all, so a line of Chinese doesn't mix fonts; failing that the first that
/// has each. Characters no family has are left out.
fn choose<'a>(
    chars: &[char],
    families: impl Fn(Script) -> Vec<&'a str>,
    has: impl Fn(&str, char) -> bool,
) -> Vec<(char, &'a str)> {
    let mut out = Vec::new();
    for script in Script::ALL {
        let wanted: Vec<char> = chars.iter().copied().filter(|&c| Script::of(c) == script).collect();
        if wanted.is_empty() {
            continue;
        }
        let families = families(script);
        let all = families.iter().find(|f| wanted.iter().all(|&c| has(f, c)));
        for c in wanted {
            if let Some(f) = all.or_else(|| families.iter().find(|f| has(f, c))) {
                out.push((c, *f));
            }
        }
    }
    out
}

impl FontDb {
    /// Fonts to draw `chars` with, characters the text's own font lacks. Characters no font here
    /// has are left out (they stay the font's own box).
    pub fn borrow(&self, chars: &[char], bold: bool, italic: bool) -> HashMap<char, Arc<Font>> {
        let font = |family: &str| self.find_family(family, bold, italic).and_then(|(id, _)| self.load(id));
        choose(chars, Script::families, |f, c| font(f).is_some_and(|f| f.has_glyph(c)))
            .into_iter()
            .filter_map(|(c, family)| Some((c, font(family)?)))
            .collect()
    }

    /// The families that may have `ch`, best first: what to load where fonts have to be asked
    /// for (the browser).
    pub fn lenders(ch: char) -> Vec<&'static str> {
        Script::of(ch).families()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_borrow_from_their_own_fonts() {
        let first = |c| FontDb::lenders(c).first().copied();
        assert_eq!(first('レ'), Some("MS UI Gothic"));
        assert_eq!(first('日'), Some("MS UI Gothic"));
        assert_eq!(first('。'), Some("MS UI Gothic"));
        assert_eq!(first('한'), Some("Gulim"));
        assert_eq!(first('ก'), Some("Segoe UI"));
    }

    #[test]
    fn only_characters_with_a_shape_of_their_own_are_borrowed() {
        assert!(['日', 'レ', '한', 'Ж', '→', '😀'].into_iter().all(is_borrowed));
        let not = ['A', '\t', '\u{a0}', '\u{3000}', '\u{200d}', '\u{307}', '\u{fe0f}', '\u{e001}', '\u{feff}'];
        assert!(!not.into_iter().any(is_borrowed));
    }

    #[test]
    fn one_font_draws_a_script_when_it_has_all_of_it() {
        let families = |s| if s == Script::Han { vec!["Japan", "China"] } else { vec!["Korea"] };
        // 们 is simplified Chinese: the Japanese font lacks it, so the Chinese one draws both.
        let has = |f: &str, c: char| match f {
            "Japan" => "日本語".contains(c),
            "China" => "日本们".contains(c),
            _ => c == '한',
        };
        let pick = |s: &str| choose(&s.chars().collect::<Vec<_>>(), families, has);
        assert_eq!(pick("日本"), [('日', "Japan"), ('本', "Japan")]);
        assert_eq!(pick("日们"), [('日', "China"), ('们', "China")]);
        // Neither has all: each character from the first that has it, and none for the rest.
        assert_eq!(pick("語们龍"), [('語', "Japan"), ('们', "China")]);
        assert_eq!(pick("日한"), [('한', "Korea"), ('日', "Japan")]);
    }
}
