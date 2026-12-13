//! Embeds the interface catalogs as `CATALOGS`, the table craft-i18n reads: one entry per locale,
//! (locale, shared catalog, FireCraft's catalog).
//!
//! FireCraft's own catalogs are `i18n/<locale>.tsv` at the workspace root, always embedded, so
//! every build (desktop, web, release) shows them. With `CRAFT_I18N_DIR` set to a checkout of
//! the Craft apps' shared catalogs (storytold/craft-i18n), its `locales/<locale>/common.tsv` is
//! embedded under each as the shared catalog, for strings FireCraft's own catalog lacks.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo::rerun-if-env-changed=CRAFT_I18N_DIR");
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let dir = manifest.join("../../i18n");
    println!("cargo::rerun-if-changed={}", dir.display());
    let shared_root = std::env::var("CRAFT_I18N_DIR").ok().filter(|d| !d.is_empty()).map(PathBuf::from);
    if let Some(root) = &shared_root
        && !root.join("locales").is_dir()
    {
        println!("cargo::warning=CRAFT_I18N_DIR has no locales/ directory; only FireCraft's own catalogs are embedded");
    }
    let mut locales: Vec<(String, PathBuf)> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "tsv"))
        .filter_map(|p| Some((p.file_stem()?.to_str()?.to_ascii_lowercase(), p)))
        .collect();
    locales.sort();
    let mut out = String::from(
        "/// (locale, shared catalog, FireCraft's catalog), from build.rs.\n\
         pub static CATALOGS: &craft_i18n::Embedded = &[\n",
    );
    for (code, path) in &locales {
        println!("cargo::rerun-if-changed={}", path.display());
        let shared = shared_root
            .as_ref()
            .map(|r| r.join("locales").join(code).join("common.tsv"))
            .filter(|p| p.is_file());
        if let Some(p) = &shared {
            println!("cargo::rerun-if-changed={}", p.display());
        }
        let _ = writeln!(out, "    ({code:?}, {}, {}),", include(shared.as_deref()), include(Some(path)));
    }
    out.push_str("];\n");
    let target = PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default()).join("firecraft_i18n.rs");
    if let Err(e) = std::fs::write(&target, out) {
        println!("cargo::error=writing {}: {e}", target.display());
    }
}

/// `include_str!` of an absolute path (escaped with `{:?}`, so Windows backslashes survive), or `""`.
fn include(path: Option<&Path>) -> String {
    let Some(p) = path else { return "\"\"".to_owned() };
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    format!("include_str!({:?})", abs.display().to_string())
}
