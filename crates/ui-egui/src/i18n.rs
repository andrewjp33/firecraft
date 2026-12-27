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
pub const OFFERED: &[&str] = &["de", "es", "fr", "it", "ja", "pt-br", "ru", "tr"];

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

/// A shortcut as shown beside a menu item (`Ctrl+Shift+S`): each key's name in the interface
/// language (context `key`: German keyboards say Strg, French ones Maj), the `+` kept.
pub fn shortcut(keys: &str) -> String {
    if keys.is_empty() {
        return String::new();
    }
    let i18n: &'static I18n = &I18N;
    // "Ctrl++": the last key is "+" itself.
    let (keys, plus_key) = keys.strip_suffix("++").map_or((keys, false), |k| (k, true));
    let mut out = keys
        .split('+')
        .map(|k| i18n.get(current(), "key", k).unwrap_or(k))
        .collect::<Vec<_>>()
        .join("+");
    if plus_key {
        out.push_str("++");
    }
    out
}

/// Marks English that is translated where it is shown (a table's labels, an undo step's name):
/// the literal itself, so it fits in a `const`; the catalog test finds it by the mark.
#[macro_export]
macro_rules! tm {
    ($s:literal) => {
        $s
    };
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

/// The interface's English, as the catalogs key it, read from the sources: what the tests check
/// every catalog for. (context, source): `@plural` rows are `one|other`.
#[cfg(test)]
pub(crate) mod sources {
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    pub type Source = (String, String);

    /// The workspace's `crates/<name>/src`.
    fn src_dir(krate: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(krate).join("src")
    }

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                rust_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    /// A file's text up to its test module, without comment lines.
    fn code(path: &Path) -> String {
        let s = std::fs::read_to_string(path).unwrap_or_default();
        let s = match s.find("#[cfg(test)]\nmod ") {
            Some(i) => &s[..i],
            None => &s[..],
        };
        s.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
    }

    /// The Rust string literal at the start of `s` (after spaces): its value.
    fn literal(s: &str) -> Option<String> {
        let s = s.trim_start();
        let mut chars = s.strip_prefix('"')?.chars().peekable();
        let mut out = String::new();
        while let Some(c) = chars.next() {
            match c {
                '"' => return Some(out),
                '\\' => match chars.next()? {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    '0' => out.push('\0'),
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    '\'' => out.push('\''),
                    'u' => {
                        let hex: String = chars.by_ref().skip(1).take_while(|c| *c != '}').collect();
                        out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                    }
                    '\n' => {
                        while chars.peek().is_some_and(|c| c.is_whitespace()) {
                            chars.next();
                        }
                    }
                    _ => return None,
                },
                c => out.push(c),
            }
        }
        None
    }

    /// The top-level arguments of the call whose `(` ends `s[..at]`.
    fn args(s: &str, at: usize) -> Vec<&str> {
        let b = s.as_bytes();
        let (mut depth, mut start, mut i, mut out) = (0usize, at, at, Vec::new());
        while let Some(&c) = b.get(i) {
            match c {
                b'"' => {
                    i += 1;
                    while let Some(&d) = b.get(i) {
                        if d == b'\\' {
                            i += 1;
                        } else if d == b'"' {
                            break;
                        }
                        i += 1;
                    }
                }
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' if depth == 0 => {
                    out.extend(s.get(start..i));
                    return out;
                }
                b')' | b']' | b'}' => depth -= 1,
                b',' if depth == 0 => {
                    out.extend(s.get(start..i));
                    start = i + 1;
                }
                _ => {}
            }
            i += 1;
        }
        out
    }

    /// Literals passed as argument `index` of calls to `name(`.
    fn calls(s: &str, name: &str, index: usize, out: &mut BTreeSet<Source>, context: &str) {
        let pat = format!("{name}(");
        let mut from = 0;
        while let Some(i) = s.get(from..).and_then(|t| t.find(&pat)) {
            let start = from + i;
            let at = start + pat.len();
            from = at;
            let before = s.get(..start).unwrap_or("");
            let prev = before.chars().next_back();
            if prev.is_some_and(|c| c.is_alphanumeric() || c == '_') || before.ends_with("fn ") {
                continue;
            }
            if let Some(v) = args(s, at).get(index).and_then(|a| literal(a))
                && v.chars().any(char::is_alphabetic)
            {
                out.insert((context.to_owned(), v));
            }
        }
    }

    /// Every literal in the item (`fn`, `const`) that starts at `start`, up to its end, that
    /// reads as a label (a capital, or a space; no `_` or `$`).
    fn labels_in(s: &str, start: &str, out: &mut BTreeSet<Source>) {
        let mut from = 0;
        while let Some(i) = s.get(from..).and_then(|t| t.find(start)) {
            let at = from + i;
            from = at + start.len();
            let rest = &s[at..];
            let end = rest.find("\n}").or_else(|| rest.find("\n];")).unwrap_or(rest.len());
            let body = &rest[..end];
            let mut k = 0;
            while let Some(q) = body.get(k..).and_then(|t| t.find('"')) {
                let lit_at = k + q;
                let Some(v) = literal(&body[lit_at..]) else { break };
                let raw_len = body[lit_at + 1..].find('"').map_or(1, |e| e + 2);
                k = lit_at + raw_len.max(2);
                // Skip past the literal properly (escaped quotes).
                while body.get(lit_at + 1..k - 1).is_some_and(|t| t.ends_with('\\')) {
                    k += body[k..].find('"').map_or(0, |e| e + 1);
                }
                let looks = (v.starts_with(char::is_uppercase) || v.contains(' '))
                    && !v.contains('_')
                    && !v.contains('$')
                    && !v.contains('{')
                    && v.chars().any(char::is_alphabetic);
                if looks {
                    out.insert((String::new(), v));
                }
            }
        }
    }

    /// History step names: the label argument of the engine's recording calls (the engine
    /// keeps them in English; the History panel and Edit > Undo translate them).
    const STEP_CALLS: &[(&str, usize)] = &[
        ("add_element", 1), ("apply_filter", 1), ("begin_live_edit", 0), ("change_mask", 1),
        ("change_selected_text_objects", 0), ("delete_as", 0), (".edit", 0), ("edit_fill", 0),
        ("edit_gradient", 0), ("edit_stroke", 0), ("edit_text_path", 0), ("fill_area", 0),
        ("flatten_refs", 1), ("format_selected_text", 0), ("move_selection", 2),
        ("move_selection_exact", 2), ("path_edit", 1), ("select_step", 0), ("set_colors", 0),
        ("set_effects", 1), ("set_param_marks", 1), ("transform_from", 2), ("transform_from_exact", 2), ("history.push", 0),
    ];

    /// The interface's English: marked in the interface crate (`tl!`, `tm!`, `trf`, `trn`),
    /// the engine's step names and the labels other crates name things by.
    pub fn all() -> BTreeSet<Source> {
        let mut out = BTreeSet::new();
        let mut files = Vec::new();
        rust_files(&src_dir("ui-egui"), &mut files);
        rust_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/firecraft/src"), &mut files);
        for f in &files {
            let s = code(f);
            for m in ["tl!", "tm!", "trf", "tr"] {
                calls(&s, m, 0, &mut out, "");
            }
            // tl!("context", "English")
            let mut from = 0;
            while let Some(i) = s.get(from..).and_then(|t| t.find("tl!(")) {
                let at = from + i + 4;
                from = at;
                let a = args(&s, at);
                if let (Some(c), Some(v)) = (a.first().and_then(|x| literal(x)), a.get(1).and_then(|x| literal(x))) {
                    out.remove(&(String::new(), c.clone()));
                    out.insert((c, v));
                }
            }
            let mut from = 0;
            while let Some(i) = s.get(from..).and_then(|t| t.find("trn(")) {
                let at = from + i + 4;
                from = at;
                let a = args(&s, at);
                if let (Some(one), Some(other)) = (a.get(1).and_then(|x| literal(x)), a.get(2).and_then(|x| literal(x))) {
                    out.insert(("@plural".to_owned(), format!("{one}|{other}")));
                }
            }
        }
        let mut engine = Vec::new();
        rust_files(&src_dir("engine"), &mut engine);
        for f in &engine {
            let s = code(f);
            for (name, index) in STEP_CALLS {
                calls(&s, name, *index, &mut out, "");
            }
            labels_in(&s, "pub fn label(self)", &mut out);
            labels_in(&s, "fn label(self)", &mut out);
        }
        for (krate, file, starts) in [
            ("engine", "fills.rs", &["pub const GRADIENT_FILLS", "pub fn fill_label", "pub const GRADIENT_PRESETS"][..]),
            ("raster", "psfx.rs", &["pub const BLEND_MODES", "pub const CONTOURS"][..]),
            ("raster", "blend.rs", &["pub fn label(self)"][..]),
            ("raster", "transform.rs", &["pub fn label(self)"][..]),
            ("doc", "export.rs", &["pub fn label(self)", "pub const PRESETS"][..]),
            ("doc", "lib.rs", &["pub fn label(self)"][..]),
            ("doc", "brush_presets.rs", &["pub const CATEGORY_LABELS", "const PRESET_LABELS"][..]),
        ] {
            let s = code(&src_dir(krate).join(file));
            for st in starts {
                labels_in(&s, st, &mut out);
            }
        }
        out.extend(crate::effects_ui::translatable());
        // What FireCraft names what it creates (`firecraft_doc::names`), in the doc, engine and
        // io crates.
        for krate in ["doc", "engine", "io"] {
            let mut files = Vec::new();
            rust_files(&src_dir(krate), &mut files);
            for f in &files {
                let s = code(f);
                calls(&s, "local_name", 0, &mut out, "");
                calls(&s, "local_numbered", 0, &mut out, "");
            }
        }
        // Brand names, units and codes, the same in every language.
        // The bundled plug-ins' names are product names, kept as they are.
        for keep in [
            "FireCraft", "Fireworks MX", "Fireworks", "PNG 32", "WebP", "JPEG XL", "AVIF", "GIF", "JPEG", "PNG", "RGB", "HEX:",
            "RGB:", "Eye Candy 4000 LE", "Alien Skin Splat LE", "Bevel Boss...", "Bevel Boss", "Marble...", "Marble",
            "Motion Trail...", "Motion Trail", "Edges...", "Edges", "PS Live Effects", "PS Live Effects...",
            "GIF Web 216", "GIF WebSnap 128", "GIF WebSnap 256", "Web 216", "PNG 8", "PNG 24", "TIFF 8", "TIFF 24",
            "TIFF 32", "BMP 8", "BMP 24", "ICO", "Windows", "Macintosh",
        ] {
            out.remove(&(String::new(), keep.to_owned()));
        }
        out.retain(|(_, v)| v.chars().any(char::is_alphabetic));
        out
    }

    /// The sources a catalog has no row for, as rows to fill in (`context<TAB>English<TAB>`).
    pub fn missing(code: &str, sources: impl IntoIterator<Item = Source>) -> Vec<String> {
        let Some(lang) = super::I18N.from_code(code) else { return vec![format!("{code}: not embedded")] };
        let esc = |t: &str| t.replace('\\', "\\\\").replace('\n', "\\n").replace('\t', "\\t");
        sources
            .into_iter()
            .filter(|(c, v)| {
                super::I18N.get(lang, c, v).is_none() && (c.starts_with('@') || super::I18N.get(lang, "", v).is_none())
            })
            .map(|(c, v)| format!("{}\t{}\t", esc(&c), esc(&v)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every catalog has a row for every string of the interface (missing ones are listed, ready
    /// to fill in; FIRECRAFT_I18N_TODO=dir writes them to <dir>/<locale>.todo.tsv).
    #[test]
    fn catalogs_translate_the_whole_interface() {
        let all = sources::all();
        assert!(all.len() > 500, "the source scan found only {} strings", all.len());
        let mut report = String::new();
        for code in OFFERED {
            let missing = sources::missing(code, all.iter().cloned());
            if let Ok(dir) = std::env::var("FIRECRAFT_I18N_TODO") {
                let _ = std::fs::write(std::path::Path::new(&dir).join(format!("{code}.todo.tsv")), missing.join("\n"));
            }
            if !missing.is_empty() {
                report += &format!("{code}: {} missing, e.g. {:?}\n", missing.len(), missing.iter().take(5).collect::<Vec<_>>());
            }
        }
        assert!(report.is_empty(), "{report}");
    }

    /// A menu item without a shortcut shows none (not a lone "+"); a "+" key stays one.
    #[test]
    fn shortcut_text_keeps_its_keys() {
        assert_eq!(shortcut(""), "");
        assert_eq!(shortcut("Ctrl+-"), "Ctrl+-");
        assert_eq!(shortcut("Ctrl++"), "Ctrl++");
    }

    /// The system's (or the browser's) regional locales reach the one catalog of their
    /// language: Spanish of Spain, Mexico or Latin America all get `es`; a language without a
    /// catalog falls through to the next one asked for, else English.
    #[test]
    fn regional_locales_find_their_language() {
        let es = I18N.from_code("es");
        for tag in ["es", "es-ES", "es_MX.UTF-8", "es-419", "es-AR", "es_US"] {
            assert_eq!(Some(I18N.match_tag(tag).unwrap_or(Lang::EN)), es, "{tag}");
        }
        let code = |tags: &[&str]| I18N.code(I18N.match_tags(tags.iter().copied()));
        assert_eq!(code(&["fr-CA"]), "fr");
        assert_eq!(code(&["de-AT"]), "de");
        assert_eq!(code(&["de-CH"]), "de");
        assert_eq!(code(&["ca-ES", "es-MX"]), "es");
        // Brazilian Portuguese also serves the other Portuguese locales.
        for tag in ["pt-BR", "pt_BR.UTF-8", "pt", "pt-PT"] {
            assert_eq!(code(&[tag, "es"]), "pt-br", "{tag}");
        }
        assert_eq!(code(&["tr_TR.UTF-8"]), "tr");
        assert_eq!(code(&["en-GB", "tr"]), "en");
        assert_eq!(code(&["ja-JP"]), "ja");
        assert_eq!(code(&["C.UTF-8"]), "en");
    }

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
