//! Schriftverwaltung: Systemschriften zur **Laufzeit** indizieren und laden, Auflösung nach
//! PostScript-/Familien-/Stilnamen wie das Original (09 §6.6), Rückfall-Schrift.
//!
//! Es werden keine Schriften eingebettet. [`FontDb::system`] durchsucht `%WINDIR%\Fonts`, den
//! Benutzer-Schriftordner (`%LOCALAPPDATA%\Microsoft\Windows\Fonts`) und die Ordner aus der
//! Umgebungsvariablen `FP_FONT_DIRS` (durch `;` getrennt); unter macOS die System-, Rechner- und
//! Benutzerordner, unter Linux `/usr/share/fonts`, `/usr/local/share/fonts`, `~/.local/share/fonts`
//! und `~/.fonts` samt Unterordnern. Der Index liest nur Tabellenverzeichnis,
//! `name`, `OS/2` und `head`; die Schrift selbst wird erst bei Bedarf geladen und geteilt.
//!
//! Auflösung ([`FontDb::resolve`]):
//! 1. PostScript-Name (`TFSv/FONs`, `CFTs`), ohne Groß-/Kleinschreibung und Leerzeichen (B: das Original
//!    speichert und sucht den PostScript-Namen);
//! 2. Familienname (+ Stil fett/kursiv), z. B. der Anzeigename aus `TXTv/FONs`;
//! 3. PostScript-Name der Form `Familie-Stil` gegen Familie (ohne Leerzeichen) und Stil;
//! 4. Rückfall-Schrift (Vorgabe Myriad Pro, wie die Ersatzschrift von ATE, 09 §5.3), dann Arial,
//!    Segoe UI, Tahoma, Liberation Sans, DejaVu Sans, sonst die erste indizierte Schrift.
//!
//! Type-1-Schriften (`.pfb`/`.pfm`) und Bitmap-Schriften (`.fon`) werden nicht unterstützt.

pub mod borrow;
pub mod face;
pub mod outline;
pub(crate) mod sfnt;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub use face::Font;
pub use outline::{GlyphOutline, Segment};
pub use sfnt::FontNames;

/// Eintrag des Schriftindex.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaceInfo {
    /// Datei (oder leer bei Schriften aus dem Speicher).
    pub path: PathBuf,
    /// Index in einer Sammlung.
    pub index: u32,
    /// Namen.
    pub names: FontNames,
    /// `OS/2.usWeightClass`.
    pub weight: u16,
    /// Fett laut Stilangaben.
    pub bold: bool,
    /// Kursiv laut Stilangaben.
    pub italic: bool,
}

/// Ergebnis einer Schriftauflösung.
#[derive(Debug, Clone)]
pub struct ResolvedFont {
    /// Die geladene Schrift.
    pub font: Arc<Font>,
    /// `true`, wenn der gesuchte Name genau gefunden wurde (PostScript- oder Familie+Stil).
    pub exact: bool,
    /// Ersatzschrift (der gesuchte Name war nicht vorhanden).
    pub substituted: bool,
}

/// Normalisierter Schlüssel: Kleinbuchstaben ohne Leerzeichen, Bindestriche und Unterstriche.
fn key(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Normalisierter PostScript-Name (Kleinbuchstaben ohne Leerzeichen; Bindestrich bleibt).
fn ps_key(s: &str) -> String {
    s.chars()
        .filter(|c| *c != ' ')
        .flat_map(char::to_lowercase)
        .collect()
}

/// Stilwörter als (fett, kursiv) bzw. `None` bei unbekanntem Stil.
pub(crate) fn style_flags(style: &str) -> (bool, bool) {
    let s = style.to_lowercase();
    let bold = s.contains("bold") || s.contains("black") || s.contains("heavy") || s.contains("fett");
    let italic = s.contains("italic") || s.contains("oblique") || s.ends_with("it") || s.contains("kursiv");
    (bold, italic)
}

/// How Windows names a face, which is how Fireworks MX finds fonts: the family of four styles it
/// belongs to (`name` ID 1, e.g. "Akrobat Black" or "Arial") and whether it is that family's bold
/// and italic member; plus its PostScript name, which Fireworks CS records too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsName {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    pub ps_name: String,
}

/// One style of a font family, as a style list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FamilyStyle {
    /// The face's index entry.
    pub id: usize,
    /// Its style name (`name` ID 17, else 2): "Black", "Bold Italic".
    pub name: String,
}

/// Index der verfügbaren Schriften mit Ladecache. Thread-sicher (`Send + Sync`).
#[derive(Default)]
pub struct FontDb {
    faces: Vec<FaceInfo>,
    memory: HashMap<usize, Arc<Font>>,
    by_ps: HashMap<String, usize>,
    by_family: HashMap<String, Vec<usize>>,
    /// Family names in other languages (ＭＳ Ｐゴシック for MS PGothic), as Fireworks on such
    /// a system saves them: looked at only when no family has the name in `by_family`.
    by_other_family: HashMap<String, Vec<usize>>,
    /// Full names (`name` ID 4, "Arial Bold"), which Windows finds fonts by too.
    by_full: HashMap<String, usize>,
    loaded: Mutex<HashMap<usize, Option<Arc<Font>>>>,
    fallback_names: Vec<String>,
}

impl std::fmt::Debug for FontDb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontDb")
            .field("faces", &self.faces.len())
            .finish_non_exhaustive()
    }
}

/// Ein Ordner und seine Unterordner (sortiert, höchstens vier Ebenen tief) für [`FontDb::system_dirs`].
fn collect_font_dirs(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    out.push(dir.to_path_buf());
    if depth >= 4 {
        return;
    }
    let mut subs: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    subs.sort();
    for d in subs {
        collect_font_dirs(&d, depth + 1, out);
    }
}

impl FontDb {
    /// Leerer Index mit den Standard-Rückfallnamen.
    pub fn new() -> Self {
        Self {
            fallback_names: [
                "MyriadPro-Regular",
                "ArialMT",
                "SegoeUI",
                "Tahoma",
                "LiberationSans",
                "DejaVuSans",
                // FireCraft's own (see `add_bundled`), before whatever font happens to be first.
                "Ubuntu",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
            ..Self::default()
        }
    }

    /// Standardordner der Systemschriften (siehe Moduldoku).
    pub fn system_dirs() -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        if cfg!(target_os = "macos") {
            // macOS: System-, Zusatz-, Rechner- und Benutzerschriften (nicht rekursiv gelesen)
            dirs.extend(
                [
                    "/System/Library/Fonts",
                    "/System/Library/Fonts/Supplemental",
                    "/Library/Fonts",
                ]
                .map(PathBuf::from),
            );
            // Vom Benutzer installierte Schriften (Schriftsammlung, Doppelklick auf eine Datei)
            if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
                dirs.push(PathBuf::from(home).join("Library").join("Fonts"));
            }
        } else if cfg!(unix) {
            // Linux/BSD: System-, lokale und Benutzerschriften; die Ordner sind dort verschachtelt
            // (z. B. truetype/dejavu), daher mit allen Unterordnern
            let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
            let home = env("HOME");
            let mut roots = vec![
                PathBuf::from("/usr/share/fonts"),
                PathBuf::from("/usr/local/share/fonts"),
            ];
            roots.extend(
                env("XDG_DATA_HOME")
                    .or_else(|| home.as_ref().map(|h| h.join(".local").join("share")))
                    .map(|d| d.join("fonts")),
            );
            roots.extend(home.map(|h| h.join(".fonts")));
            for r in roots {
                collect_font_dirs(&r, 0, &mut dirs);
            }
        } else {
            let windir = std::env::var_os("WINDIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
            dirs.push(windir.join("Fonts"));
            if let Some(l) = std::env::var_os("LOCALAPPDATA") {
                dirs.push(PathBuf::from(l).join("Microsoft").join("Windows").join("Fonts"));
            }
        }
        if let Some(extra) = std::env::var_os("FP_FONT_DIRS") {
            dirs.extend(std::env::split_paths(&extra));
        }
        dirs
    }

    /// Index über alle Systemschriften (siehe [`FontDb::system_dirs`]).
    pub fn system() -> Self {
        let mut db = Self::new();
        for d in Self::system_dirs() {
            db.add_dir(&d);
        }
        db
    }

    fn slot() -> &'static std::sync::RwLock<Arc<FontDb>> {
        static DB: std::sync::OnceLock<std::sync::RwLock<Arc<FontDb>>> = std::sync::OnceLock::new();
        DB.get_or_init(|| {
            let mut db = FontDb::system();
            db.add_bundled();
            std::sync::RwLock::new(Arc::new(db))
        })
    }

    fn bundled() -> &'static Mutex<Vec<&'static [u8]>> {
        static BUNDLED: std::sync::OnceLock<Mutex<Vec<&'static [u8]>>> = std::sync::OnceLock::new();
        BUNDLED.get_or_init(|| Mutex::new(Vec::new()))
    }

    /// A font the app ships (FireCraft's interface font, Ubuntu), offered for text everywhere,
    /// like its built-in textures. Call before the fonts are first used; [`FontDb::add_bundled`]
    /// adds it to a font list built afterwards.
    pub fn register_bundled(data: &'static [u8]) {
        let mut list = Self::bundled().lock().unwrap_or_else(|e| e.into_inner());
        if !list.iter().any(|d| std::ptr::eq(*d, data)) {
            list.push(data);
        }
    }

    /// Add the app's own fonts ([`FontDb::register_bundled`]), last and only where no font of
    /// their family is here already: an installed copy (with its other styles) wins.
    pub fn add_bundled(&mut self) {
        let list = Self::bundled().lock().unwrap_or_else(|e| e.into_inner()).clone();
        for data in list {
            if let Ok(font) = Font::from_data(data.to_vec(), 0)
                && !self.by_family.contains_key(&key(font.family()))
            {
                self.add_font(font);
            }
        }
    }

    /// The fonts everything uses (the system's, indexed on first use).
    pub fn shared() -> Arc<FontDb> {
        match Self::slot().read() {
            Ok(db) => db.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Replace the fonts everything uses (a chosen folder added, or the browser's).
    pub fn set_shared(db: FontDb) {
        match Self::slot().write() {
            Ok(mut slot) => *slot = Arc::new(db),
            Err(poisoned) => *poisoned.into_inner() = Arc::new(db),
        }
    }

    /// Rückfallnamen (PostScript- oder Familiennamen) in Reihenfolge setzen.
    pub fn set_fallbacks(&mut self, names: &[&str]) {
        self.fallback_names = names.iter().map(|s| s.to_string()).collect();
    }

    /// Alle Schriftdateien eines Ordners (nicht rekursiv, sortiert) aufnehmen.
    pub fn add_dir(&mut self, dir: &Path) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut files: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        files.sort_by_key(|p| p.file_name().map(|n| n.to_ascii_lowercase()));
        for p in files {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if matches!(ext.as_str(), "ttf" | "otf" | "ttc" | "otc") {
                self.add_file(&p);
            }
        }
    }

    /// Eine Schriftdatei (auch Sammlung) aufnehmen; liefert die Anzahl neuer Einträge.
    pub fn add_file(&mut self, path: &Path) -> usize {
        let qs = sfnt::quick_scan(path);
        let n = qs.len();
        for q in qs {
            self.push(FaceInfo {
                path: path.to_path_buf(),
                index: q.index,
                names: q.names,
                weight: q.weight,
                bold: q.bold,
                italic: q.italic,
            });
        }
        n
    }

    /// Schrift aus dem Speicher aufnehmen (z. B. für Tests oder eingebettete Dokumentschriften).
    pub fn add_font(&mut self, font: Font) -> usize {
        let (bold, italic) = style_flags(font.subfamily());
        let info = FaceInfo {
            path: PathBuf::new(),
            index: font.index(),
            names: font.names().clone(),
            weight: if bold { 700 } else { 400 },
            bold,
            italic,
        };
        let id = self.push(info);
        self.memory.insert(id, Arc::new(font));
        id
    }

    fn push(&mut self, info: FaceInfo) -> usize {
        let id = self.faces.len();
        if !info.names.ps_name.is_empty() {
            self.by_ps.entry(ps_key(&info.names.ps_name)).or_insert(id);
        }
        if !info.names.full_name.is_empty() {
            self.by_full.entry(key(&info.names.full_name)).or_insert(id);
        }
        for fam in [&info.names.family, &info.names.legacy_family] {
            if !fam.is_empty() {
                let v = self.by_family.entry(key(fam)).or_default();
                if !v.contains(&id) {
                    v.push(id);
                }
            }
        }
        for fam in &info.names.other_families {
            let v = self.by_other_family.entry(key(fam)).or_default();
            if !v.contains(&id) {
                v.push(id);
            }
        }
        self.faces.push(info);
        id
    }

    /// Alle Indexeinträge.
    pub fn faces(&self) -> &[FaceInfo] {
        &self.faces
    }

    /// Anzahl der Einträge.
    pub fn len(&self) -> usize {
        self.faces.len()
    }

    /// Leer?
    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// Namen aller Familien (sortiert, ohne Doppelte) für die Schriftauswahl der UI.
    pub fn families(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .faces
            .iter()
            .map(|f| f.names.family.clone())
            .filter(|s| !s.is_empty())
            .collect();
        v.sort_by_key(|s| s.to_lowercase());
        v.dedup();
        v
    }

    /// Family names in one language, by their usual (English) family: `primary` is a
    /// Windows primary language ID (Japanese 0x11, German 0x07, …). Only families whose
    /// name there differs are in the map. For showing and searching; documents keep
    /// storing the usual family.
    pub fn localized_families(&self, primary: u16) -> HashMap<String, String> {
        let mut out = HashMap::new();
        for f in &self.faces {
            if f.names.family.is_empty() || out.contains_key(&f.names.family) {
                continue;
            }
            if let Some((_, name)) = f
                .names
                .localized_families
                .iter()
                .find(|(lid, _)| lid & 0x3ff == primary)
                && name != &f.names.family
            {
                out.insert(f.names.family.clone(), name.clone());
            }
        }
        out
    }

    /// Lädt Eintrag `id` (zwischengespeichert; defekte Dateien → `None`).
    pub fn load(&self, id: usize) -> Option<Arc<Font>> {
        if let Some(f) = self.memory.get(&id) {
            return Some(f.clone());
        }
        let mut cache = self.loaded.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(f) = cache.get(&id) {
            return f.clone();
        }
        let info = self.faces.get(id)?;
        let f = Font::from_file(&info.path, info.index).ok().map(Arc::new);
        cache.insert(id, f.clone());
        f
    }

    /// Sucht den Eintrag zu einem PostScript-Namen.
    pub fn find_ps(&self, name: &str) -> Option<usize> {
        self.by_ps.get(&ps_key(name)).copied()
    }

    /// Sucht in einer Familie den Stil mit (fett, kursiv); `exact = false`, wenn nur ein anderer Stil
    /// der Familie existiert (dann der regulärste).
    pub fn find_family(&self, family: &str, bold: bool, italic: bool) -> Option<(usize, bool)> {
        let k = key(family);
        let ids = self.by_family.get(&k).or_else(|| self.by_other_family.get(&k))?;
        let score = |i: usize| {
            let Some(f) = self.faces.get(i) else {
                return (i32::MAX, i32::MAX);
            };
            let fb = f.bold || f.weight >= 600;
            let sub = f.names.subfamily.to_lowercase();
            let width_penalty = ["cond", "narrow", "semi", "light", "black", "medium"]
                .iter()
                .any(|w| sub.contains(w));
            let w = (fb != bold) as i32 * 4 + (f.italic != italic) as i32 * 4 + width_penalty as i32;
            (w, (f.weight as i32 - if bold { 700 } else { 400 }).abs())
        };
        let best = ids.iter().copied().min_by_key(|&i| score(i))?;
        let (w, _) = score(best);
        Some((best, w == 0))
    }

    /// Löst einen Schriftnamen auf (Reihenfolge siehe Moduldoku). `bold`/`italic` wählen nur bei der
    /// Familiensuche den Stil; Faux-Fett/-Kursiv aus den Laufattributen bleiben davon unberührt.
    pub fn resolve(&self, name: &str, bold: bool, italic: bool) -> Option<ResolvedFont> {
        if let Some(id) = self.find_ps(name)
            && (self.has_style(id, bold, italic) || self.find_family(name, bold, italic).is_none())
            && let Some(font) = self.load(id)
        {
            return Some(ResolvedFont {
                font,
                exact: true,
                substituted: false,
            });
        }
        if let Some((id, exact)) = self.find_family(name, bold, italic)
            && let Some(font) = self.load(id)
        {
            return Some(ResolvedFont {
                font,
                exact,
                substituted: false,
            });
        }
        // A full name ("Arial Bold"), as Windows finds it for Fireworks MX.
        if let Some(&id) = self.by_full.get(&key(name))
            && let Some(font) = self.load(id)
        {
            return Some(ResolvedFont {
                font,
                exact: true,
                substituted: false,
            });
        }
        if let Some((fam, style)) = name.split_once('-') {
            let (b, i) = style_flags(style);
            if let Some((id, exact)) = self.find_family(fam, b || bold, i || italic)
                && let Some(font) = self.load(id)
            {
                return Some(ResolvedFont {
                    font,
                    exact,
                    substituted: false,
                });
            }
        }
        self.fallback().map(|font| ResolvedFont {
            font,
            exact: false,
            substituted: true,
        })
    }

    /// Whether face `id` is bold and italic where asked. A family that is also a regular face's
    /// PostScript name ("DejaVu Sans", `DejaVuSans`) with Bold asked for means the family's bold
    /// face, as Windows (and Fireworks MX through it) finds it, not the regular one made bold.
    fn has_style(&self, id: usize, bold: bool, italic: bool) -> bool {
        self.faces.get(id).is_some_and(|f| {
            let (sb, si) = style_flags(&f.names.subfamily);
            (!bold || f.bold || sb || f.weight >= 600) && (!italic || f.italic || si)
        })
    }

    /// The face [`FontDb::resolve`] would use for a name, without falling back to another font.
    pub fn find(&self, name: &str, bold: bool, italic: bool) -> Option<usize> {
        // A family that is also a regular face's PostScript name ("DejaVu Sans", `DejaVuSans`)
        // with bold or italic asked for means that style of the family.
        if let Some(id) = self.find_ps(name)
            && (self.has_style(id, bold, italic) || self.find_family(name, bold, italic).is_none())
        {
            return Some(id);
        }
        if let Some((id, _)) = self.find_family(name, bold, italic) {
            return Some(id);
        }
        if let Some(&id) = self.by_full.get(&key(name)) {
            return Some(id);
        }
        let (fam, style) = name.split_once('-')?;
        let (b, i) = style_flags(style);
        self.find_family(fam, b || bold, i || italic).map(|(id, _)| id)
    }

    /// A run's font (any name [`FontDb::resolve`] takes, with its bold and italic) as Windows
    /// names it; `None` when it isn't installed. Bold or italic the face doesn't have stays asked
    /// for (drawn slanted or thickened).
    pub fn windows_name(&self, name: &str, bold: bool, italic: bool) -> Option<WindowsName> {
        let f = self.faces.get(self.find(name, bold, italic)?)?;
        let n = &f.names;
        let (fb, fi) = if n.legacy_subfamily.is_empty() {
            (f.bold, f.italic)
        } else {
            let s = n.legacy_subfamily.to_lowercase();
            (s.contains("bold"), s.contains("italic") || s.contains("oblique"))
        };
        // Asked-for bold or italic the face already has (Akrobat's Bold is the Regular of the
        // Windows family "Akrobat Bold") isn't asked for again.
        let (sb, si) = style_flags(&n.subfamily);
        let (face_bold, face_italic) = (fb || sb || f.bold || f.weight >= 600, fi || si || f.italic);
        let family = if self.only_other_family(name) {
            // Found by its name in another language: saved as the document named it, which is
            // how Windows in that language names it to Fireworks.
            name
        } else if n.legacy_family.is_empty() {
            &n.family
        } else {
            &n.legacy_family
        };
        (!family.is_empty()).then(|| WindowsName {
            family: family.to_owned(),
            bold: fb || (bold && !face_bold),
            italic: fi || (italic && !face_italic),
            ps_name: n.ps_name.clone(),
        })
    }

    /// A run's font as Fireworks CS names it in its runs: the face's PostScript name, with bold
    /// and italic left only where the face lacks them (Fireworks CS draws `BOLb` as added bold,
    /// even over a bold face). `None` when it isn't installed.
    pub fn postscript_name(&self, name: &str, bold: bool, italic: bool) -> Option<(String, bool, bool)> {
        let id = self.find(name, bold, italic)?;
        let ps = &self.faces.get(id)?.names.ps_name;
        (!ps.is_empty()).then(|| {
            (
                ps.clone(),
                bold && !self.has_style(id, true, false),
                italic && !self.has_style(id, false, true),
            )
        })
    }

    /// The name, bold and italic a run's font is saved under in a FireCraft text set to Fireworks
    /// CS: a family's regular face by the family's name ("Arial", "Akrobat"), which both programs
    /// find; any other face by its PostScript name (`Akrobat-Black`, `Arial-BoldMT`), with bold
    /// and italic only where added to it. Fireworks CS's text engine (its Property inspector,
    /// scripts and editing) knows fonts by PostScript or family name only: "Akrobat Black" or
    /// "Arial" + `BOLb` it doesn't find, or draws with bold added. Fireworks MX finds only Windows'
    /// families, so such a face is a missing font there (measured on Windows 2026-12-14): shown as
    /// stored, a replacement once edited; the Fireworks MX setting saves Windows' names instead.
    pub fn fireworks_name(&self, name: &str, bold: bool, italic: bool) -> Option<(String, bool, bool)> {
        let id = self.find(name, bold, italic)?;
        let f = self.faces.get(id)?;
        let (ps, b, i) = self.postscript_name(name, bold, italic)?;
        let regular = !f.names.family.is_empty()
            && self.find_family(&f.names.family, false, false).is_some_and(|(r, _)| r == id);
        Some(match regular {
            // Found by its name in another language: kept as the document named it.
            true if self.only_other_family(name) => (name.to_owned(), b, i),
            true => (f.names.family.clone(), b, i),
            false => (ps, b, i),
        })
    }

    /// Whether `name` finds a font only as a family name in another language (ＭＳ Ｐゴシック),
    /// not by any of the names fonts are otherwise found by.
    fn only_other_family(&self, name: &str) -> bool {
        let k = key(name);
        self.by_other_family.contains_key(&k)
            && !self.by_family.contains_key(&k)
            && !self.by_full.contains_key(&k)
            && self.find_ps(name).is_none()
    }

    /// The family (`name` ID 16, else 1) and style a run's font shows as: ("Akrobat", "Black").
    pub fn family_and_style(&self, name: &str, bold: bool, italic: bool) -> Option<(String, String)> {
        let f = self.faces.get(self.find(name, bold, italic)?)?;
        (!f.names.family.is_empty()).then(|| (f.names.family.clone(), f.names.subfamily.clone()))
    }

    /// The styles of a family (as [`FontDb::families`] names it), lightest first, each upright
    /// style before its italic.
    pub fn styles(&self, family: &str) -> Vec<FamilyStyle> {
        let k = key(family);
        let mut found: Vec<(u16, bool, FamilyStyle)> = Vec::new();
        for (id, f) in self.faces.iter().enumerate() {
            if key(&f.names.family) != k || found.iter().any(|(_, _, s)| s.name == f.names.subfamily) {
                continue;
            }
            found.push((f.weight, f.italic, FamilyStyle {
                id,
                name: f.names.subfamily.clone(),
            }));
        }
        found.sort_by_key(|(w, i, _)| (*w, *i));
        found.into_iter().map(|(_, _, s)| s).collect()
    }

    /// Index entry `id`.
    pub fn face(&self, id: usize) -> Option<&FaceInfo> {
        self.faces.get(id)
    }

    /// Die Rückfall-Schrift (erste vorhandene der Rückfallnamen, sonst die erste ladbare Schrift).
    pub fn fallback(&self) -> Option<Arc<Font>> {
        for n in &self.fallback_names {
            if let Some(id) = self
                .find_ps(n)
                .or_else(|| self.find_family(n, false, false).map(|x| x.0))
                && let Some(f) = self.load(id)
            {
                return Some(f);
            }
        }
        (0..self.faces.len()).find_map(|i| self.load(i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An index entry with these names (no file: only names are looked up).
    fn face(db: &mut FontDb, family: &str, sub: &str, legacy: (&str, &str), ps: &str, weight: u16) {
        let (bold, italic) = (legacy.1.contains("Bold"), legacy.1.contains("Italic"));
        db.push(FaceInfo {
            path: PathBuf::new(),
            index: 0,
            names: FontNames {
                family: family.into(),
                subfamily: sub.into(),
                ps_name: ps.into(),
                full_name: format!("{family} {sub}").replace(" Regular", ""),
                legacy_family: legacy.0.into(),
                legacy_subfamily: legacy.1.into(),
                ..Default::default()
            },
            weight,
            bold,
            italic,
        });
    }

    /// Akrobat (each weight its own Windows family, as the real font names them) and Arial
    /// (Regular, Bold, Italic and Bold Italic one Windows family, Black another).
    fn fonts() -> FontDb {
        let mut db = FontDb::new();
        face(&mut db, "Akrobat", "Black", ("Akrobat Black", "Regular"), "Akrobat-Black", 900);
        face(&mut db, "Akrobat", "Regular", ("Akrobat", "Regular"), "Akrobat-Regular", 400);
        face(&mut db, "Akrobat", "Thin", ("Akrobat Thin", "Regular"), "Akrobat-Thin", 100);
        face(&mut db, "Akrobat", "Bold", ("Akrobat Bold", "Regular"), "Akrobat-Bold", 700);
        face(&mut db, "Arial", "Regular", ("Arial", "Regular"), "ArialMT", 400);
        face(&mut db, "Arial", "Bold", ("Arial", "Bold"), "Arial-BoldMT", 700);
        face(&mut db, "Arial", "Italic", ("Arial", "Italic"), "Arial-ItalicMT", 400);
        face(&mut db, "Arial", "Bold Italic", ("Arial", "Bold Italic"), "Arial-BoldItalicMT", 700);
        face(&mut db, "Arial", "Black", ("Arial Black", "Regular"), "Arial-Black", 900);
        face(&mut db, "DejaVu Sans", "Book", ("DejaVu Sans", "Book"), "DejaVuSans", 400);
        face(&mut db, "DejaVu Sans", "Bold", ("DejaVu Sans", "Bold"), "DejaVuSans-Bold", 700);
        db
    }

    fn windows(db: &FontDb, name: &str, bold: bool, italic: bool) -> Option<(String, bool, bool, String)> {
        db.windows_name(name, bold, italic)
            .map(|w| (w.family, w.bold, w.italic, w.ps_name))
    }

    #[test]
    fn fonts_are_named_as_windows_and_fireworks_mx_name_them() {
        let db = fonts();
        let w = |name, bold, italic| windows(&db, name, bold, italic);
        let name = |family: &str, bold, italic, ps: &str| Some((family.into(), bold, italic, ps.into()));
        // Fireworks CS's PostScript names.
        assert_eq!(w("Akrobat-Black", false, false), name("Akrobat Black", false, false, "Akrobat-Black"));
        assert_eq!(w("Arial-BoldMT", false, false), name("Arial", true, false, "Arial-BoldMT"));
        // A family with Bold asked for: Akrobat's Bold is a family of its own, not bold Akrobat.
        assert_eq!(w("Akrobat", true, false), name("Akrobat Bold", false, false, "Akrobat-Bold"));
        assert_eq!(w("Arial", true, false), name("Arial", true, false, "Arial-BoldMT"));
        // Windows' own names come back unchanged.
        assert_eq!(w("Akrobat Black", false, false), name("Akrobat Black", false, false, "Akrobat-Black"));
        assert_eq!(w("Arial Black", false, false), name("Arial Black", false, false, "Arial-Black"));
        // Italic the face doesn't have stays asked for (drawn slanted).
        assert_eq!(w("Akrobat-Black", false, true), name("Akrobat Black", false, true, "Akrobat-Black"));
        assert_eq!(w("Missing Font", false, false), None);
        // A full name, as Windows finds it.
        assert_eq!(w("Arial Bold Italic", false, false), name("Arial", true, true, "Arial-BoldItalicMT"));
        // A family named like its regular face's PostScript name, with Bold on.
        assert_eq!(w("DejaVu Sans", true, false), name("DejaVu Sans", true, false, "DejaVuSans-Bold"));
        assert_eq!(w("DejaVu Sans", false, false), name("DejaVu Sans", false, false, "DejaVuSans"));
        // Fireworks CS's names: the bold face itself, no added bold.
        let ps = |n, b| db.postscript_name(n, b, false);
        assert_eq!(ps("Arial", true), Some(("Arial-BoldMT".into(), false, false)));
        assert_eq!(ps("Akrobat Black", false), Some(("Akrobat-Black".into(), false, false)));
        assert_eq!(ps("Akrobat Thin", true), Some(("Akrobat-Thin".into(), true, false)));
        // Saved by FireCraft set to Fireworks CS: a regular face by its family, others by
        // PostScript name.
        let saved = |n, b, i| db.fireworks_name(n, b, i);
        assert_eq!(saved("Arial", true, false), Some(("Arial-BoldMT".into(), false, false)));
        assert_eq!(saved("Arial", false, true), Some(("Arial-ItalicMT".into(), false, false)));
        assert_eq!(saved("Arial", false, false), Some(("Arial".into(), false, false)));
        assert_eq!(saved("ArialMT", false, false), Some(("Arial".into(), false, false)));
        assert_eq!(saved("Akrobat Black", false, false), Some(("Akrobat-Black".into(), false, false)));
        assert_eq!(saved("Akrobat", false, false), Some(("Akrobat".into(), false, false)));
        assert_eq!(saved("Akrobat Thin", true, false), Some(("Akrobat-Thin".into(), true, false)));
        assert_eq!(saved("Arial Black", false, false), Some(("Arial-Black".into(), false, false)));
    }

    #[test]
    fn fonts_are_found_by_their_names_in_other_languages_too() {
        let mut db = fonts();
        let gothic = |db: &mut FontDb, other: &[&str]| {
            db.push(FaceInfo {
                path: PathBuf::new(),
                index: 0,
                names: FontNames {
                    family: "MS PGothic".into(),
                    subfamily: "Regular".into(),
                    ps_name: "MS-PGothic".into(),
                    full_name: "MS PGothic".into(),
                    legacy_family: "MS PGothic".into(),
                    legacy_subfamily: "Regular".into(),
                    other_families: other.iter().map(|s| (*s).to_owned()).collect(),
                    ..Default::default()
                },
                weight: 400,
                bold: false,
                italic: false,
            })
        };
        let id = gothic(&mut db, &["ＭＳ Ｐゴシック"]);
        assert_eq!(db.find("ＭＳ Ｐゴシック", false, false), Some(id));
        assert_eq!(db.find("MS PGothic", false, false), Some(id), "the usual name as before");
        // Saved as the document named it, as Windows in Japanese names it to Fireworks.
        let w = db.windows_name("ＭＳ Ｐゴシック", false, false).map(|w| w.family);
        assert_eq!(w.as_deref(), Some("ＭＳ Ｐゴシック"));
        let w = db.windows_name("MS PGothic", false, false).map(|w| w.family);
        assert_eq!(w.as_deref(), Some("MS PGothic"));
        let saved = db.fireworks_name("ＭＳ Ｐゴシック", false, false).map(|s| s.0);
        assert_eq!(saved.as_deref(), Some("ＭＳ Ｐゴシック"));
        // A family's own name always wins over another font's name in some language.
        gothic(&mut db, &["Arial"]);
        let arial = db.find("Arial", false, false).and_then(|i| db.face(i)).map(|f| f.names.family.clone());
        assert_eq!(arial.as_deref(), Some("Arial"));
    }

    #[test]
    fn light_variable_fonts_are_drawn_and_named_regular() {
        // An `fvar` table with one axis: minimum, default, maximum.
        let fvar = |tag: &[u8; 4], min: i32, default: i32, max: i32| {
            let mut t = vec![0, 1, 0, 0, 0, 16, 0, 2, 0, 1, 0, 20, 0, 0, 0, 0];
            t.extend_from_slice(tag);
            [min, default, max].iter().for_each(|v| t.extend_from_slice(&(v << 16).to_be_bytes()));
            t.extend_from_slice(&[0; 4]);
            t
        };
        let weight = |t: Vec<u8>| sfnt::regular_weight(&t);
        assert_eq!(weight(fvar(b"wght", 100, 100, 900)), Some(400.0), "Noto Sans JP");
        assert_eq!(weight(fvar(b"wght", 300, 400, 700)), None, "Bahnschrift");
        assert_eq!(weight(fvar(b"wght", 100, 200, 300)), None, "has no Regular");
        assert_eq!(weight(fvar(b"opsz", 6, 11, 27)), None);
        assert_eq!(weight(vec![0; 5]), None, "cut short");
        let named = sfnt::regular_names(FontNames {
            family: "Noto Sans JP".into(),
            subfamily: "Thin".into(),
            ps_name: "NotoSansJP-Thin".into(),
            full_name: "Noto Sans JP Thin".into(),
            legacy_family: "Noto Sans JP Thin".into(),
            legacy_subfamily: "Regular".into(),
            ..Default::default()
        });
        assert_eq!((named.subfamily.as_str(), named.ps_name.as_str()), ("Regular", "NotoSansJP-Regular"));
        assert_eq!((named.legacy_family.as_str(), named.full_name.as_str()), ("Noto Sans JP", "Noto Sans JP"));
    }

    #[test]
    fn every_font_of_a_collection_is_read() {
        let font: &[u8] = include_bytes!("../../../ui-egui/fonts/Ubuntu-Regular.ttf");
        assert_eq!(Font::all_from_data(font.to_vec()).len(), 1);
        // The same font listed twice in a `.ttc`, whose tables count from the file's start.
        let mut file = b"ttcf\0\x01\0\0\0\0\0\x02\0\0\0\x14\0\0\0\x14".to_vec();
        let tables = usize::from(u16::from_be_bytes([font[4], font[5]]));
        let mut moved = font.to_vec();
        for i in 0..tables {
            let at = 12 + 16 * i + 8;
            let offset = u32::from_be_bytes([font[at], font[at + 1], font[at + 2], font[at + 3]]) + 20;
            moved[at..at + 4].copy_from_slice(&offset.to_be_bytes());
        }
        file.extend_from_slice(&moved);
        let fonts = Font::all_from_data(file);
        assert_eq!(fonts.iter().map(Font::index).collect::<Vec<_>>(), [0, 1]);
        assert!(fonts.iter().all(|f| f.family() == "Ubuntu" && f.has_glyph('A')));
    }

    #[test]
    fn the_apps_own_font_is_offered_unless_its_family_is_installed() {
        static UBUNTU: &[u8] = include_bytes!("../../../ui-egui/fonts/Ubuntu-Regular.ttf");
        FontDb::register_bundled(UBUNTU);
        let mut db = FontDb::new();
        db.add_bundled();
        assert!(db.families().iter().any(|f| f == "Ubuntu"), "offered: {:?}", db.families());
        // An installed Ubuntu (with its other styles) is used instead.
        let mut installed = FontDb::new();
        face(&mut installed, "Ubuntu", "Bold", ("Ubuntu", "Bold"), "Ubuntu-Bold", 700);
        installed.add_bundled();
        assert_eq!(installed.len(), 1);
    }

    #[test]
    fn a_family_lists_its_styles_lightest_first() {
        let db = fonts();
        let names = |family| db.styles(family).into_iter().map(|s| s.name).collect::<Vec<_>>();
        assert_eq!(names("Akrobat"), ["Thin", "Regular", "Bold", "Black"]);
        assert_eq!(names("Arial"), ["Regular", "Italic", "Bold", "Bold Italic", "Black"]);
        let style = |name, bold| db.family_and_style(name, bold, false);
        assert_eq!(style("Akrobat Black", false), Some(("Akrobat".into(), "Black".into())));
        assert_eq!(style("Arial", true), Some(("Arial".into(), "Bold".into())));
    }
}
