//! Characters FireCraft's own fonts lack: the operating system says which installed font has them
//! (DirectWrite, Core Text or fontconfig, through egui's font provider). One provider serves the
//! interface (Japanese menus, names in any script) and document text (Japanese typed in Arial).
//! It lists the fonts in the background and reads one only when a character needs it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use egui::{FallbackRequest, FontFamily, FontInsert, FontProvider as _};
use egui_system_font_provider::SystemFontProvider;
use firecraft_text::{Font, FontDb};

/// The system's answers for document text, kept: by character (or emoji sequence), and each font
/// once.
#[derive(Default)]
struct Answers {
    chars: HashMap<String, Option<Arc<Font>>>,
    fonts: HashMap<String, Option<Arc<Font>>>,
}

/// Let the interface and document text use the system's fonts.
pub fn install(ctx: &egui::Context) {
    let provider = Arc::new(SystemFontProvider::new());
    let interface = provider.clone();
    ctx.add_font_provider(Arc::new(move |r: &FallbackRequest<'_>| interface.font_for(r).map(at_regular)));
    let answers = Mutex::new(Answers::default());
    FontDb::set_system_lender(move |cluster| {
        let mut answers = answers.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = answers.chars.get(cluster) {
            return known.clone();
        }
        let font = font_for(&provider, cluster, &mut answers.fonts);
        answers.chars.insert(cluster.to_owned(), font.clone());
        font
    });
}

/// A variable font whose default is lighter than Regular (Noto Sans JP's is Thin) at Regular, as
/// [`Font`] draws it in documents.
fn at_regular(mut font: FontInsert) -> FontInsert {
    let bytes: &[u8] = font.data.font.as_ref().as_ref();
    if let Some(weight) = Font::regular_weight(bytes, font.data.index) {
        font.data.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", weight)]);
    }
    font
}

/// The system's font for `cluster` (a character, or an emoji sequence), if it has all of it.
fn font_for(
    provider: &SystemFontProvider,
    cluster: &str,
    fonts: &mut HashMap<String, Option<Arc<Font>>>,
) -> Option<Arc<Font>> {
    let found = provider.font_for(&FallbackRequest {
        cluster,
        family: &FontFamily::Proportional,
    })?;
    fonts
        .entry(found.name)
        .or_insert_with(|| {
            let bytes: &[u8] = found.data.font.as_ref().as_ref();
            Font::from_data(bytes.to_vec(), found.data.index).ok().map(Arc::new)
        })
        .clone()
        .filter(|f| {
            cluster
                .chars()
                .filter(|&c| !firecraft_text::clusters::is_default_ignorable(c))
                .all(|c| f.has_glyph(c))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Which fonts there are depends on the computer (maybe none, on a build server); the ones
    /// it names must have the characters, and one script gets one font.
    #[test]
    fn document_text_borrows_from_the_systems_fonts() {
        install(&egui::Context::default());
        for text in ["日本語", "レイヤー", "한국어"] {
            let chars: Vec<char> = text.chars().collect();
            let found = FontDb::new().borrow(&chars, false, false);
            println!("{text}: {:?}", found.values().next().map(|f| f.family().to_owned()));
            assert!(found.iter().all(|(c, f)| f.has_glyph(*c)));
            let mut families: Vec<&str> = found.values().map(|f| f.family()).collect();
            families.dedup();
            assert!(families.len() <= 1, "{text}: {families:?}");
            // macOS always comes with fonts for these.
            assert!(!cfg!(target_os = "macos") || found.len() == chars.len(), "{text}: {families:?}");
        }
    }
}
