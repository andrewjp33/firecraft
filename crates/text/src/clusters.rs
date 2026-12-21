//! Characters that go together: grapheme clusters (a letter and its accents, an emoji and its
//! skin tone, joined emoji), which text is laid out and edited by, and which of them are emoji.

use unicode_properties::{EmojiStatus, UnicodeEmoji};
use unicode_segmentation::UnicodeSegmentation;

/// Zero width joiner: joins emoji into one (👩 + 🦰 = a woman with red hair).
const ZWJ: char = '\u{200D}';
/// Variation selector 15: the character as text, not as an emoji.
const TEXT_STYLE: char = '\u{FE0E}';
/// Variation selector 16: the character as an emoji (❤️ rather than ❤).
const EMOJI_STYLE: char = '\u{FE0F}';
/// Combining enclosing keycap (1️⃣).
const KEYCAP: char = '\u{20E3}';

/// The character indices where `text`'s clusters start, and its length at the end: where a caret
/// may stand.
pub fn boundaries(text: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut at = 0;
    for g in text.graphemes(true) {
        out.push(at);
        at += g.chars().count();
    }
    out.push(at);
    out
}

/// The clusters of `text` with the character index each starts at.
pub fn clusters(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.graphemes(true).scan(0, |at, g| {
        let start = *at;
        *at += g.chars().count();
        Some((start, g))
    })
}

/// The cluster boundary before character index `i` in `text` (0 at the start).
pub fn previous_boundary(text: &str, i: usize) -> usize {
    boundaries(text).into_iter().take_while(|&b| b < i).last().unwrap_or(0)
}

/// The cluster boundary after character index `i` in `text` (its length at the end).
pub fn next_boundary(text: &str, i: usize) -> usize {
    let all = boundaries(text);
    let end = all.last().copied().unwrap_or(0);
    all.into_iter().find(|&b| b > i).unwrap_or(end)
}

/// `i` moved to the start of the cluster it's inside (unchanged on a boundary).
pub fn snap(text: &str, i: usize) -> usize {
    boundaries(text).into_iter().take_while(|&b| b <= i).last().unwrap_or(0)
}

/// Whether a character is never drawn and doesn't need a font of its own: joiners, variation
/// selectors and tags, which only steer the characters around them.
pub fn is_default_ignorable(ch: char) -> bool {
    matches!(
        u32::from(ch),
        0xAD | 0x34F | 0x61C | 0x115F..=0x1160 | 0x17B4..=0x17B5 | 0x180B..=0x180F | 0x200B..=0x200F
            | 0x202A..=0x202E | 0x2060..=0x206F | 0x3164 | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFF8
            | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0000..=0xE0FFF
    )
}

/// Skin tones (🏻 to 🏿).
fn is_modifier(ch: char) -> bool {
    matches!(u32::from(ch), 0x1F3FB..=0x1F3FF)
}

/// Regional indicators, two of which are a flag (🇯🇵).
fn is_regional_indicator(ch: char) -> bool {
    matches!(u32::from(ch), 0x1F1E6..=0x1F1FF)
}

/// Tags, which make subdivision flags (🏴󠁧󠁢󠁳󠁣󠁴󠁿).
fn is_tag(ch: char) -> bool {
    matches!(u32::from(ch), 0xE0020..=0xE007F)
}

/// Whether a character can be an emoji (😀, ❤, but not plain letters and digits).
pub fn is_emoji_char(ch: char) -> bool {
    !ch.is_ascii() && ch.is_emoji_char()
}

/// Whether a cluster is an emoji: one shown as an emoji by default (😀, 👩), or one made an emoji
/// by what follows it (❤️, 1️⃣, a skin tone, a joined sequence, a flag). It's drawn with an emoji
/// font as one picture where the font has one. ❤ alone, ©, and anything with the text style
/// (❤︎) stay text.
pub fn is_emoji(cluster: &str) -> bool {
    let mut chars = cluster.chars();
    let Some(first) = chars.next() else { return false };
    if cluster.contains(TEXT_STYLE) || first.is_ascii() && !cluster.contains(KEYCAP) {
        return false;
    }
    let status = first.emoji_status();
    if matches!(status, EmojiStatus::NonEmoji) {
        return false;
    }
    let marked = chars.any(|c| c == EMOJI_STYLE || c == ZWJ || c == KEYCAP || is_modifier(c) || is_tag(c));
    marked
        || is_regional_indicator(first)
        || matches!(
            status,
            EmojiStatus::EmojiPresentation
                | EmojiStatus::EmojiPresentationAndModifierBase
                | EmojiStatus::EmojiPresentationAndEmojiComponent
                | EmojiStatus::EmojiPresentationAndModifierAndEmojiComponent
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_sequences_are_one_cluster() {
        let text = "a\u{1F469}\u{1F3FF}\u{200D}\u{1F9B0}\u{2764}\u{FE0F}e\u{301}1\u{FE0F}\u{20E3}\u{1F1EF}\u{1F1F5}b";
        let starts: Vec<usize> = clusters(text).map(|(i, _)| i).collect();
        assert_eq!(starts, [0, 1, 5, 7, 9, 12, 14], "woman+tone+ZWJ+hair, heart+VS16, e+accent, keycap, flag");
        assert_eq!(boundaries(text).last(), Some(&15));
        assert_eq!(previous_boundary(text, 5), 1);
        assert_eq!(next_boundary(text, 1), 5);
        assert_eq!(next_boundary(text, 15), 15);
        assert_eq!(snap(text, 3), 1, "inside the woman");
        assert_eq!(snap(text, 5), 5);
    }

    #[test]
    fn which_clusters_are_emoji() {
        for e in ["😀", "👩🏿‍🦰", "❤️", "1️⃣", "🇯🇵", "👍🏽", "🏴󠁧󠁢󠁳󠁣󠁴󠁿"] {
            assert!(is_emoji(e), "{e}");
        }
        for t in ["a", "1", "❤", "©", "❤︎", "é", "日", "→"] {
            assert!(!is_emoji(t), "{t}");
        }
    }
}
