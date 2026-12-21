//! Characters a font lacks, borrowed from another one: Arial has no Japanese, so "日本語" set in
//! Arial is drawn with a Japanese font's glyphs. The text keeps its font (and so does the file);
//! only the glyphs come from elsewhere. Fireworks MX does this through Windows
//! (docs/behavior/text.md, "Characters the font lacks").
//!
//! On the desktop the operating system says which of its fonts has a character
//! ([`FontDb::set_system_lender`]). A browser only lists the fonts' names, so there (and in tools
//! without a window) the usual fonts are looked for by name.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use super::{Font, FontDb};

/// Asks the operating system for a font that has a character, or all of a cluster's (an emoji
/// sequence).
type SystemLender = Box<dyn Fn(&str) -> Option<Arc<Font>> + Send + Sync>;

static SYSTEM: OnceLock<SystemLender> = OnceLock::new();

// The usual fonts of Windows, macOS and Linux, for where the system can't be asked. The first of
// each list is Windows 11's own choice for Fireworks MX (measured on fallback_probe.png with the
// same fonts): see [`Script::fireworks`].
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
    "Malgun Gothic",
    "Gulim",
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
    "SimSun",
    "Microsoft YaHei",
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

/// Fonts that draw emoji, best first: Windows', macOS' and Linux's color emoji fonts, other color
/// ones, then ones in black and white.
const EMOJI: &[&str] = &[
    "Segoe UI Emoji",
    "Apple Color Emoji",
    "Noto Color Emoji",
    "Twemoji Mozilla",
    "Twitter Color Emoji",
    "JoyPixels",
    "EmojiOne Color",
    "Noto Emoji",
    "Segoe UI Symbol",
    "Symbola",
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

    /// What Windows gives Fireworks MX for the script, best first, tried before the system's own
    /// answer so text looks as it does there. Only Windows has them.
    fn fireworks(self) -> &'static [&'static str] {
        match self {
            Script::Kana => &["MS UI Gothic"],
            Script::Han => &["MS UI Gothic", "SimSun"],
            Script::Hangul => &["Malgun Gothic"],
            Script::Other => &[],
        }
    }

    /// The usual fonts to borrow from, best first.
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

/// The languages whose characters few fonts have; each has a free Noto font a browser can download.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cjk {
    Japanese,
    Korean,
    Chinese,
}

impl Cjk {
    pub const ALL: [Cjk; 3] = [Cjk::Japanese, Cjk::Korean, Cjk::Chinese];

    /// Its Noto font. The Chinese one has simplified and traditional characters.
    pub fn family(self) -> &'static str {
        match self {
            Cjk::Japanese => "Noto Sans JP",
            Cjk::Korean => "Noto Sans KR",
            Cjk::Chinese => "Noto Sans SC",
        }
    }
}

/// The ideographs U+4E00..U+9FFF Japanese uses, a bit each, lowest first: those of Windows' Japanese
/// code page 932 (from Python's `chr(c).encode("cp932")`). Noto Sans JP has them all.
static JAPANESE_HAN: &[u8] = include_bytes!("japanese_han.bin");

/// Whether Japanese uses the character (one that isn't an ideograph of that block counts).
fn in_japanese(ch: char) -> bool {
    let Some(i) = u32::from(ch).checked_sub(0x4E00).filter(|&i| i < 0x5200) else {
        return true;
    };
    JAPANESE_HAN.get(i as usize / 8).is_some_and(|b| b >> (i % 8) & 1 == 1)
}

/// The languages whose Noto fonts `text` needs for `lacking`, characters of it no font here has.
/// Characters Japanese, Korean and Chinese share go with the kana or Hangul in the text; without
/// either they are Japanese if Japanese uses them all, else Chinese. `have`: fonts that are here (and
/// lack these characters).
pub fn cjk_needed(text: &str, lacking: &[char], have: impl Fn(Cjk) -> bool) -> Vec<Cjk> {
    let of = |script| lacking.iter().copied().filter(move |&c| Script::of(c) == script);
    let in_text = |script| text.chars().any(|c| Script::of(c) == script);
    let mut out = Vec::new();
    if of(Script::Kana).next().is_some() {
        out.push(Cjk::Japanese);
    }
    if of(Script::Hangul).next().is_some() {
        out.push(Cjk::Korean);
    }
    if of(Script::Han).next().is_some() {
        let likely = if in_text(Script::Kana) {
            Cjk::Japanese
        } else if in_text(Script::Hangul) {
            Cjk::Korean
        } else if of(Script::Han).all(in_japanese) {
            Cjk::Japanese
        } else {
            Cjk::Chinese
        };
        // (the Chinese font has the most)
        out.push(if have(likely) { Cjk::Chinese } else { likely });
    }
    out.retain(|&l| !have(l));
    out.dedup();
    out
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

/// How large a borrowed font is drawn, as a part of the text's size: as Windows scales the fonts
/// it lends Fireworks MX (see [`windows_scale`]). Other fonts, which Fireworks MX wouldn't have
/// drawn with, keep the text's size.
pub fn scale(own: &Font, lent: &Font) -> f64 {
    match (own.win_line(), lent.win_line()) {
        (Some(o), Some(l)) => windows_scale(own.family(), o, lent.family(), l),
        _ => 1.0,
    }
}

/// Microsoft Sans Serif's line (ascent plus descent), in ems.
const SANS_SERIF_LINE: f64 = 2318.0 / 2048.0;

/// Windows' scale for a borrowed font, from the families' names and their lines above and below
/// the baseline in ems. Measured on fallback_probe.png (11 text fonts, 14 sizes; widths exact to
/// 0.001 em):
/// - MS UI Gothic and SimSun come linked to Microsoft Sans Serif, which is scaled to a line as
///   tall as the text font's: 0.987 in Arial, 1.232 in Comic Sans MS;
/// - Malgun Gothic is made to fit the text font's line above and below the baseline, and never
///   enlarged: 0.832 in Arial, 0.765 in Courier New;
/// - fonts Windows links to them directly keep the text's size.
fn windows_scale(own: &str, own_line: (f64, f64), lent: &str, lent_line: (f64, f64)) -> f64 {
    let linked = |fonts: &[&str]| fonts.contains(&own);
    match lent {
        "MS UI Gothic" | "SimSun" if !linked(&["Tahoma", "Segoe UI"]) => (own_line.0 + own_line.1) / SANS_SERIF_LINE,
        "Malgun Gothic" if !linked(&["Segoe UI"]) => {
            (own_line.0 / lent_line.0).min(own_line.1 / lent_line.1).min(1.0)
        }
        _ => 1.0,
    }
}

/// Where fonts to borrow from come from; `F` is a font.
trait Lenders<F> {
    fn has(&self, font: &F, ch: char) -> bool;
    /// Fireworks MX's fonts for the script that are here, best first.
    fn fireworks(&self, script: Script) -> Vec<F>;
    /// The system's font for a character.
    fn system(&self, ch: char) -> Option<F>;
    /// The first of the script's usual fonts that is here and has all of `chars`.
    fn listed(&self, script: Script, chars: &[char]) -> Option<F>;

    /// One font with all of `chars`, which start with one of `script`.
    fn with_all(&self, script: Script, chars: &[char]) -> Option<F> {
        let all = |f: &F| chars.iter().all(|&c| self.has(f, c));
        self.fireworks(script)
            .into_iter()
            .find(all)
            .or_else(|| self.system(*chars.first()?).filter(all))
            .or_else(|| self.listed(script, chars))
    }
}

/// `chars` by script. Han characters go with the kana or Hangul beside them, so Japanese is
/// drawn with one font rather than a Japanese and a Chinese one.
fn groups(chars: &[char]) -> Vec<(Script, Vec<char>)> {
    let mut groups: Vec<(Script, Vec<char>)> = Vec::new();
    for script in Script::ALL {
        let mut of: Vec<char> = chars.iter().copied().filter(|&c| Script::of(c) == script).collect();
        if of.is_empty() {
            continue;
        }
        match groups.first_mut() {
            Some((_, first)) if script == Script::Han => first.append(&mut of),
            _ => groups.push((script, of)),
        }
    }
    groups
}

/// A font for each of `chars` (the characters of one text its font lacks): one for a whole group
/// when some font has it all, else each character's own. Characters no font has are left out.
fn choose<F: Clone>(chars: &[char], from: &impl Lenders<F>) -> Vec<(char, F)> {
    let mut out = Vec::new();
    for (script, chars) in groups(chars) {
        if let Some(font) = from.with_all(script, &chars) {
            out.extend(chars.into_iter().map(|c| (c, font.clone())));
        } else {
            out.extend(chars.into_iter().filter_map(|c| Some((c, from.with_all(Script::of(c), &[c])?))));
        }
    }
    out
}

/// A database's fonts and the system's, in one style.
struct Styled<'a> {
    db: &'a FontDb,
    bold: bool,
    italic: bool,
}

impl Styled<'_> {
    fn family(&self, name: &str) -> Option<Arc<Font>> {
        let (id, _) = self.db.find_family(name, self.bold, self.italic)?;
        self.db.load(id)
    }
}

impl Lenders<Arc<Font>> for Styled<'_> {
    fn has(&self, font: &Arc<Font>, ch: char) -> bool {
        font.has_glyph(ch)
    }

    fn fireworks(&self, script: Script) -> Vec<Arc<Font>> {
        script.fireworks().iter().filter_map(|name| self.family(name)).collect()
    }

    fn system(&self, ch: char) -> Option<Arc<Font>> {
        let font = SYSTEM.get()?(ch.encode_utf8(&mut [0; 4]))?;
        // The system gives the regular face: the family's bold or italic one when asked for.
        let styled = (self.bold || self.italic).then(|| self.family(font.family())).flatten();
        Some(styled.filter(|f| f.has_glyph(ch)).unwrap_or(font))
    }

    fn listed(&self, script: Script, chars: &[char]) -> Option<Arc<Font>> {
        script
            .families()
            .into_iter()
            .filter_map(|name| self.family(name))
            .find(|f| chars.iter().all(|&c| f.has_glyph(c)))
    }
}

impl FontDb {
    /// How to ask the operating system for a font that has a character, or all of a cluster's.
    /// Set once, by the desktop app; the answers should be kept (text is laid out often).
    pub fn set_system_lender(lender: impl Fn(&str) -> Option<Arc<Font>> + Send + Sync + 'static) {
        // A second call (the window made again with another renderer) keeps the first.
        let _ = SYSTEM.set(Box::new(lender));
    }

    /// Fonts to draw `chars` with, characters the text's own font lacks. Characters no font here
    /// has are left out (they stay the font's own box).
    pub fn borrow(&self, chars: &[char], bold: bool, italic: bool) -> HashMap<char, Arc<Font>> {
        choose(chars, &Styled { db: self, bold, italic }).into_iter().collect()
    }

    /// The families that may have `ch`, best first: what to load where fonts have to be asked
    /// for (the browser). Emoji fonts first for an emoji.
    pub fn lenders(ch: char) -> Vec<&'static str> {
        let mut families = Script::of(ch).families();
        if crate::clusters::is_emoji_char(ch) {
            families.splice(0..0, EMOJI.iter().copied());
        }
        families
    }

    /// The font that draws emoji `cluster` (😀, ❤️, 👩🏿‍🦰): one with all its characters, the
    /// platform's color emoji font first, else the one the system picks for it. Emoji fonts
    /// have no bold or italic of their own.
    pub fn emoji_font(&self, cluster: &str) -> Option<Arc<Font>> {
        let needed: Vec<char> = cluster.chars().filter(|&c| !crate::clusters::is_default_ignorable(c)).collect();
        let all = |f: &Arc<Font>| !needed.is_empty() && needed.iter().all(|&c| f.has_glyph(c));
        let regular = Styled {
            db: self,
            bold: false,
            italic: false,
        };
        EMOJI
            .iter()
            .filter_map(|name| regular.family(name))
            .find(all)
            .or_else(|| SYSTEM.get().and_then(|ask| ask(cluster)).filter(all))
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
        assert_eq!(first('한'), Some("Malgun Gothic"));
        assert_eq!(first('ก'), Some("Segoe UI"));
    }

    #[test]
    fn each_text_needs_the_font_of_its_language() {
        use Cjk::{Chinese, Japanese, Korean};
        let needed = |text: &str, have: &[Cjk]| {
            let lacking: Vec<char> = text.chars().filter(|&c| is_borrowed(c)).collect();
            cjk_needed(text, &lacking, |l| have.contains(&l))
        };
        assert_eq!(needed("Fire 日本語レイヤー", &[]), [Japanese]);
        assert_eq!(needed("한국어", &[Japanese]), [Korean]);
        assert_eq!(needed("简们这", &[]), [Chinese]);
        assert_eq!(needed("简们这", &[Japanese, Korean]), [Chinese]);
        assert_eq!(needed("日本語", &[]), [Japanese], "shared characters Japanese uses");
        assert_eq!(needed("韓國 한국", &[]), [Korean]);
        assert_eq!(needed("レイヤー 한국어", &[]), [Japanese, Korean]);
        assert_eq!(needed("简", &[Japanese, Korean, Chinese]), []);
        assert_eq!(needed("Text Жя", &[]), []);
        assert!(in_japanese('語') && in_japanese('。') && !in_japanese('们'));
    }

    #[test]
    fn only_characters_with_a_shape_of_their_own_are_borrowed() {
        assert!(['日', 'レ', '한', 'Ж', '→', '😀'].into_iter().all(is_borrowed));
        let not = ['A', '\t', '\u{a0}', '\u{3000}', '\u{200d}', '\u{307}', '\u{fe0f}', '\u{e001}', '\u{feff}'];
        assert!(!not.into_iter().any(is_borrowed));
    }

    #[test]
    fn borrowed_fonts_are_scaled_as_windows_does_for_fireworks_mx() {
        // Ascent and descent (usWin...) in ems, and the scales measured on fallback_probe.png.
        let (gothic, malgun) = ((0.8594, 0.1406), (1.0884, 0.2417));
        for (own, line, japanese, korean) in [
            ("Arial", (0.9053, 0.2119), 0.987, 0.832),
            ("Times New Roman", (0.8911, 0.2163), 0.978, 0.819),
            ("Verdana", (1.0054, 0.2100), 1.073, 0.871),
            ("Georgia", (0.9170, 0.2192), 1.004, 0.843),
            ("Courier New", (0.8325, 0.3003), 1.001, 0.765),
            ("Comic Sans MS", (1.1021, 0.2915), 1.232, 1.0),
            ("Segoe UI", (1.0791, 0.2510), 1.0, 1.0),
            ("Tahoma", (1.0005, 0.2065), 1.0, 0.859),
        ] {
            let near = |got: f64, want: f64| assert!((got - want).abs() < 0.006, "{own}: {got} for {want}");
            near(windows_scale(own, line, "MS UI Gothic", gothic), japanese);
            near(windows_scale(own, line, "SimSun", gothic), japanese);
            near(windows_scale(own, line, "Malgun Gothic", malgun), korean);
            near(windows_scale(own, line, "Noto Sans CJK JP", (1.16, 0.288)), 1.0);
        }
    }

    /// Fonts by name, each with its characters; `system` answers with the first that has one.
    struct Fake {
        fireworks: Option<&'static str>,
        system: &'static [&'static str],
        listed: &'static [&'static str],
    }

    impl Lenders<&'static str> for Fake {
        fn has(&self, font: &&'static str, ch: char) -> bool {
            match *font {
                "Japan" => "日本語レ".contains(ch),
                "China" => "日本们".contains(ch),
                _ => "한日".contains(ch),
            }
        }
        fn fireworks(&self, script: Script) -> Vec<&'static str> {
            self.fireworks.filter(|_| script != Script::Hangul).into_iter().collect()
        }
        fn system(&self, ch: char) -> Option<&'static str> {
            self.system.iter().copied().find(|f| self.has(f, ch))
        }
        fn listed(&self, _: Script, chars: &[char]) -> Option<&'static str> {
            self.listed.iter().copied().find(|f| chars.iter().all(|&c| self.has(f, c)))
        }
    }

    fn pick(text: &str, from: &Fake) -> Vec<(char, &'static str)> {
        choose(&text.chars().collect::<Vec<_>>(), from)
    }

    #[test]
    fn one_font_draws_a_text_when_it_has_all_of_it() {
        // The browser: only the usual fonts by name.
        let listed = Fake { fireworks: None, system: &[], listed: &["Japan", "China", "Korea"] };
        assert_eq!(pick("日本", &listed), [('日', "Japan"), ('本', "Japan")]);
        // 们 is simplified Chinese: the Japanese font lacks it, so the Chinese one draws both.
        assert_eq!(pick("日们", &listed), [('日', "China"), ('们', "China")]);
        // None has all: each character from the first that has it, and nothing for the rest.
        assert_eq!(pick("語们龍", &listed), [('語', "Japan"), ('们', "China")]);
    }

    #[test]
    fn the_system_is_asked_before_the_list_and_after_fireworks_own_font() {
        let system = Fake { fireworks: None, system: &["China", "Japan", "Korea"], listed: &["Japan"] };
        assert_eq!(pick("日", &system), [('日', "China")]);
        // Kana decides the font of the Han characters beside it, Hangul too.
        assert_eq!(pick("日レ", &system), [('レ', "Japan"), ('日', "Japan")]);
        assert_eq!(pick("日한", &system), [('한', "Korea"), ('日', "Korea")]);
        let windows = Fake { fireworks: Some("Japan"), ..system };
        assert_eq!(pick("日", &windows), [('日', "Japan")]);
        assert_eq!(pick("日们", &windows), [('日', "China"), ('们', "China")]);
    }
}
