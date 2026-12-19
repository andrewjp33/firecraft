//! `FIRECRAFT_REPORT=1`: once the window shows, describe the computer in the log (version,
//! system, graphics, display, language, fonts). For bug reports, and for the Mac smoke test's log
//! (scripts/macos-smoke-test.sh). Nothing is sent anywhere.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use firecraft_text::FontDb;

/// Text in scripts Arial lacks or has, to see which font draws it.
const SAMPLES: [(&str, &str); 9] = [
    ("Japanese", "日本語レイヤー"),
    ("Korean", "한국어"),
    ("Chinese (simplified)", "简体们这"),
    ("Chinese (traditional)", "繁體們這"),
    ("Arabic", "العربية"),
    ("Hebrew", "עברית"),
    ("Thai", "ภาษาไทย"),
    ("Hindi", "हिन्दी"),
    ("Symbols", "→✓★"),
];

/// Whether the report was asked for.
pub fn wanted() -> bool {
    std::env::var_os("FIRECRAFT_REPORT").is_some()
}

/// What draws the window.
pub fn graphics(cc: &eframe::CreationContext<'_>) -> String {
    cc.wgpu_render_state.as_ref().map_or_else(
        || "OpenGL (glow)".to_owned(),
        |r| {
            let i = r.adapter.get_info();
            format!("wgpu {:?}, {} ({:?}), driver {} {}", i.backend, i.name, i.device_type, i.driver, i.driver_info)
        },
    )
}

/// Write the report to the log. Fonts are looked up on another thread: the app keeps running.
pub fn start(ctx: &egui::Context, graphics: &str) {
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    let build = if cfg!(debug_assertions) { "debug" } else { "release" };
    let mut text = format!("FireCraft {} ({build}) on {os} {arch}\n", env!("CARGO_PKG_VERSION"));
    let size = ctx.content_rect().size();
    let (scale, native) = (ctx.pixels_per_point(), ctx.native_pixels_per_point().unwrap_or(1.0));
    let language = firecraft_ui_egui::i18n::code(firecraft_ui_egui::i18n::current());
    let _ = writeln!(text, "Graphics: {graphics}");
    let _ = writeln!(text, "Window: {} x {} points at scale {scale} (display {native})", size.x, size.y);
    let _ = writeln!(text, "Interface language: {language}");
    std::thread::spawn(move || log::warn!("Environment report:\n{text}{}", fonts()));
}

/// The installed fonts, and the one each script is drawn with in Arial text.
fn fonts() -> String {
    let db = FontDb::shared();
    let families = db.families();
    let mut out = format!("Fonts: {} families, {} faces, from:\n", families.len(), db.len());
    for dir in FontDb::system_dirs().iter().filter(|d| d.is_dir()) {
        let _ = writeln!(out, "  {}", dir.display());
    }
    let own = db.resolve("Arial", false, false);
    let name = own.as_ref().map_or("no font".into(), |f| {
        format!("{}{}", f.font.family(), if f.substituted { " (no Arial)" } else { "" })
    });
    let _ = writeln!(out, "Characters missing from {name} are drawn with:");
    for (script, sample) in SAMPLES {
        // Each character once (Thai's sample repeats one).
        let lacking: BTreeSet<char> = sample
            .chars()
            .filter(|&c| own.as_ref().is_none_or(|f| !f.font.has_glyph(c)))
            .collect();
        let lacking: Vec<char> = lacking.into_iter().collect();
        let found = db.borrow(&lacking, false, false);
        let mut from: Vec<&str> = found.values().map(|f| f.family()).collect();
        from.sort_unstable();
        from.dedup();
        let missing = lacking.len() - found.len();
        let _ = match (lacking.is_empty(), missing) {
            (true, _) => writeln!(out, "  {script}: (it has them)"),
            (_, 0) => writeln!(out, "  {script}: {}", from.join(", ")),
            _ => writeln!(out, "  {script}: {} - {missing} of {} in NO font", from.join(", "), lacking.len()),
        };
    }
    let _ = write!(out, "Families: {}", families.join(", "));
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_report_covers_every_script() {
        let text = super::fonts();
        assert!(super::SAMPLES.iter().all(|(script, _)| text.contains(&format!("  {script}: "))), "{text}");
    }
}
