//! The interface language: FireCraft's catalogs (`i18n/<locale>.tsv`, embedded by build.rs) read
//! with the Craft apps' `craft-i18n`. The English text is the key: [`tl!`] looks it up in the
//! current language, and a missing translation shows the English.
//!
//! Text with values in it is one template, `{name}` placeholders filled by [`trf`], so a
//! translation can put the values where its grammar needs them. Names the engine records in
//! English (undo steps) are translated where they are shown ([`tr_any`]).

use std::cell::Cell;
use std::sync::LazyLock;

use craft_i18n::{I18n, Lang};

include!(concat!(env!("OUT_DIR"), "/firecraft_i18n.rs"));

/// The languages FireCraft offers besides English (its catalogs cover these).
pub const OFFERED: &[&str] = &["de", "es", "fr", "it", "ru", "tr"];

/// The setting's value for the system's language.
pub const AUTO: &str = "auto";

/// The catalogs, indexed on first use (each locale is parsed on its first lookup).
pub static I18N: LazyLock<I18n> = LazyLock::new(|| {
    let (i18n, problems) = I18n::new(CATALOGS, OFFERED);
    problems.iter().for_each(|p| log::warn!("translation catalog: {p}"));
    i18n
});

thread_local! {
    /// The interface language (the UI thread's; other threads draw no text).
    static CURRENT: Cell<Lang> = const { Cell::new(Lang::EN) };
}

/// The interface language now.
pub fn current() -> Lang {
    CURRENT.get()
}

/// Show the interface in `lang` from the next lookup on.
pub fn set(lang: Lang) {
    CURRENT.set(lang);
}

/// The language a setting names: [`AUTO`] (or an unknown code) is the system's, if FireCraft
/// has it, else English.
pub fn from_setting(setting: &str) -> Lang {
    match setting {
        AUTO => I18N.system_lang(),
        code => I18N.from_code(code).unwrap_or_else(|| I18N.system_lang()),
    }
}

/// The languages to offer (English first) with their names in themselves.
pub fn languages() -> Vec<(Lang, &'static str)> {
    let i18n: &'static I18n = &I18N;
    i18n.languages().into_iter().map(|l| (l, i18n.name(l))).collect()
}

/// A language's code (`tr`), for the setting.
pub fn code(lang: Lang) -> &'static str {
    let i18n: &'static I18n = &I18N;
    i18n.code(lang)
}

/// `source` (English) in the interface language.
pub fn tr(source: &'static str) -> &'static str {
    let i18n: &'static I18n = &I18N;
    i18n.t(current(), source)
}

/// [`tr`] for English that isn't a literal (an undo step's name the engine recorded); itself
/// when the catalogs have no row for it.
pub fn tr_any(source: &str) -> &str {
    I18N.t(current(), source)
}

/// `source` with a `context` telling it apart from the same English meaning something else
/// (`menu`); the plain row when the context has none.
pub fn trc(context: &str, source: &'static str) -> &'static str {
    let i18n: &'static I18n = &I18N;
    i18n.tc(current(), context, source)
}

/// `template` (English with `{name}` placeholders) in the interface language, filled in.
pub fn trf(template: &'static str, args: &[(&str, &str)]) -> String {
    craft_i18n::fmt(tr(template), args)
}

/// A count's wording: `one` and `other` are the English forms with `{n}`.
pub fn trn(n: u64, one: &str, other: &str) -> String {
    I18N.trn(current(), n, one, other)
}

/// `tl!("Save")`: [`tr`]; `tl!("menu", "Open")`: [`trc`].
#[macro_export]
macro_rules! tl {
    ($s:expr) => {
        $crate::i18n::tr($s)
    };
    ($ctx:expr, $s:expr) => {
        $crate::i18n::trc($ctx, $s)
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every catalog parses without a bad row, and offers its language by name.
    #[test]
    fn catalogs_parse_and_name_their_language() {
        assert!(I18N.check_all().is_empty(), "{:#?}", I18N.check_all());
        for code in OFFERED {
            let lang = I18N.from_code(code).unwrap_or(Lang::EN);
            assert_ne!(lang, Lang::EN, "{code} is not embedded");
            assert_ne!(I18N.name(lang), *code, "{code} has no language.name row");
        }
    }
}
