//! Parameters (a FireCraft feature): Live Effect settings picked out to be changed from the
//! Parameters panel. Each is marked inside its own effect, as an extra key of the effect's
//! parameter dictionary: `firecraft_param__<setting>` = `<id> <rank> <name>`.
//!
//! The key must be a JavaScript name: Fireworks MX writes an object's effects out as a script
//! (`{key:value,...}`, keys unquoted) when an effect is added in its Property inspector, and a
//! colon there stops it with "missing } after property list" (found 2026-12-11; FireCraft
//! wrote `firecraft_param:<setting>` before, and still reads it, renamed on reading). So
//! characters other than letters, digits and `_` in `<setting>` are written `$` and two hex
//! digits per UTF-8 byte (`$` itself too): `psfx/x/y` is `psfx$2Fx$2Fy`.
//!
//! - `<setting>` names the setting: the effect's own key (`gaussian_blur_radius`,
//!   `external_filter_key__Wdth`), or for PS Live Effects `psfx/<sub-effect>/<field>`.
//! - `<id>`: 16 hex digits, unique in the document; tells a moved object (Cut, then Paste) from
//!   a copy (whose marks are dropped: copies don't share parameters).
//! - `<rank>`: the panel's order (lowest first), one scale for the document and its symbols, so
//!   a symbol's parameters keep their places among the document's.
//! - `<name>`: what the user calls it (anything, spaces included).
//!
//! Fireworks MX keeps such keys through a re-save, even when the effect is edited there, and
//! draws the effect as before (tested 2026-12-10: Gaussian Blur and Eye Candy's Bevel Boss).

use crate::effects::{EffectEntry, EffectParam};

/// Key prefix of a parameter mark.
pub const PREFIX: &str = "firecraft_param__";

/// The prefix FireCraft wrote before 2026-12-11 (`firecraft_param:<setting>`, setting as is).
pub const LEGACY_PREFIX: &str = "firecraft_param:";

/// The effect key that marks `setting`.
pub fn key(setting: &str) -> String {
    let mut out = String::from(PREFIX);
    for b in setting.bytes() {
        if b.is_ascii_alphanumeric() || b == b'_' {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("${b:02X}"));
        }
    }
    out
}

/// The setting a key marks (`None` if it isn't a mark's key), from either form.
pub fn setting_of(key: &str) -> Option<String> {
    if let Some(s) = key.strip_prefix(LEGACY_PREFIX) {
        return Some(s.to_owned());
    }
    let s = key.strip_prefix(PREFIX)?;
    let mut bytes = Vec::with_capacity(s.len());
    let mut it = s.bytes();
    while let Some(b) = it.next() {
        if b == b'$' {
            let hex = [it.next()?, it.next()?];
            bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            bytes.push(b);
        }
    }
    String::from_utf8(bytes).ok()
}

/// Whether `key` is a mark's (either form).
pub fn is_mark_key(key: &str) -> bool {
    key.starts_with(PREFIX) || key.starts_with(LEGACY_PREFIX)
}

/// Rename marks stored the old way (`firecraft_param:<setting>`) to the current form, in place.
pub fn upgrade_keys(params: &mut [(String, EffectParam)]) {
    for (k, _) in params.iter_mut() {
        if let Some(s) = k.strip_prefix(LEGACY_PREFIX) {
            *k = key(s);
        }
    }
}

/// A setting marked as a parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub id: u64,
    pub rank: f64,
    pub name: String,
}

impl Mark {
    /// From its stored text (`None` if it isn't one).
    pub fn parse(s: &str) -> Option<Mark> {
        let mut it = s.splitn(3, ' ');
        let id = u64::from_str_radix(it.next()?, 16).ok()?;
        let rank: f64 = it.next()?.parse().ok()?;
        if !rank.is_finite() {
            return None;
        }
        Some(Mark {
            id,
            rank,
            name: it.next().unwrap_or("").to_owned(),
        })
    }

    /// As stored.
    pub fn text(&self) -> String {
        format!("{:016x} {} {}", self.id, self.rank, self.name)
    }
}

impl EffectEntry {
    /// The settings marked as parameters: (setting, mark), in stored order.
    pub fn marks(&self) -> Vec<(String, Mark)> {
        self.params
            .iter()
            .filter_map(|(k, v)| {
                let setting = setting_of(k)?;
                let EffectParam::Text(t) = v else { return None };
                Some((setting, Mark::parse(t)?))
            })
            .collect()
    }

    /// The mark of `setting`, if it is a parameter.
    pub fn mark(&self, setting: &str) -> Option<Mark> {
        Mark::parse(self.get(&key(setting))?)
    }

    /// Mark `setting` as a parameter, or with `None` unmark it. Marks don't change what the
    /// effect draws: no re-parse.
    pub fn set_mark(&mut self, setting: &str, mark: Option<Mark>) {
        let key = key(setting);
        // An old-style key for it goes (the new one takes its place).
        let legacy = format!("{LEGACY_PREFIX}{setting}");
        self.params.retain(|(k, _)| *k != legacy);
        match mark {
            Some(m) => {
                let value = EffectParam::Text(m.text());
                match self.params.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, v)) => *v = value,
                    None => self.params.push((key, value)),
                }
            }
            None => self.params.retain(|(k, _)| *k != key),
        }
    }

    /// Whether any setting is a parameter.
    pub fn has_marks(&self) -> bool {
        self.params.iter().any(|(k, _)| is_mark_key(k))
    }

    /// Unmark every setting.
    pub fn clear_marks(&mut self) {
        self.params.retain(|(k, _)| !is_mark_key(k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mark_text_round_trips() {
        let m = Mark {
            id: 0x9f3a_2c1b_7d4e_5f60,
            rank: 2.5,
            name: "Sky tint, left side".into(),
        };
        assert_eq!(m.text(), "9f3a2c1b7d4e5f60 2.5 Sky tint, left side");
        assert_eq!(Mark::parse(&m.text()), Some(m));
        assert_eq!(Mark::parse("12 3").map(|m| m.name), Some(String::new()));
        assert_eq!(Mark::parse("zz 3 x"), None);
        assert_eq!(Mark::parse("12 NaN x"), None);
    }

    #[test]
    fn keys_are_javascript_names() {
        for setting in ["gaussian_blur_radius", "external_filter_key__RndS", "psfx/drop shadow/size", "a$b", "é"] {
            let k = key(setting);
            assert!(k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$'), "{k}");
            assert_eq!(setting_of(&k).as_deref(), Some(setting));
        }
        assert_eq!(key("psfx/x/y"), "firecraft_param__psfx$2Fx$2Fy");
        assert_eq!(key("a$b"), "firecraft_param__a$24b");
        assert_eq!(setting_of("firecraft_param:psfx/x/y").as_deref(), Some("psfx/x/y"));
        assert_eq!(setting_of("firecraft_param__bad$2"), None);
        assert_eq!(setting_of("gaussian_blur_radius"), None);
    }

    #[test]
    fn old_marks_are_renamed_on_reading() {
        let e = EffectEntry::from_pairs(&[
            ("EffectMoaID", "x"),
            ("brightness_amount", "0"),
            ("firecraft_param:brightness_amount", "0000000000000001 1 Moon details"),
        ]);
        assert_eq!(e.params[2].0, "firecraft_param__brightness_amount");
        assert_eq!(e.mark("brightness_amount").map(|m| m.name), Some("Moon details".to_owned()));
    }

    #[test]
    fn marks_on_an_effect() {
        let mut e = EffectEntry::from_pairs(&[("EffectMoaID", "x"), ("gaussian_blur_radius", "4")]);
        assert!(!e.has_marks());
        let m = Mark {
            id: 1,
            rank: 1.0,
            name: "Softness".into(),
        };
        e.set_mark("gaussian_blur_radius", Some(m.clone()));
        assert_eq!(e.mark("gaussian_blur_radius"), Some(m.clone()));
        assert_eq!(e.marks(), vec![("gaussian_blur_radius".to_owned(), m)]);
        e.clear_marks();
        assert!(e.marks().is_empty());
        assert_eq!(e.get("gaussian_blur_radius"), Some("4"));
    }
}
