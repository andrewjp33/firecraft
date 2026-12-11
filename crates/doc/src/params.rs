//! Parameters (a FireCraft feature): Live Effect settings picked out to be changed from the
//! Parameters panel. Each is marked inside its own effect, as an extra key of the effect's
//! parameter dictionary: `firecraft_param:<setting>` = `<id> <rank> <name>`.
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
pub const PREFIX: &str = "firecraft_param:";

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
                let setting = k.strip_prefix(PREFIX)?;
                let EffectParam::Text(t) = v else { return None };
                Some((setting.to_owned(), Mark::parse(t)?))
            })
            .collect()
    }

    /// The mark of `setting`, if it is a parameter.
    pub fn mark(&self, setting: &str) -> Option<Mark> {
        Mark::parse(self.get(&format!("{PREFIX}{setting}"))?)
    }

    /// Mark `setting` as a parameter, or with `None` unmark it. Marks don't change what the
    /// effect draws: no re-parse.
    pub fn set_mark(&mut self, setting: &str, mark: Option<Mark>) {
        let key = format!("{PREFIX}{setting}");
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
        self.params.iter().any(|(k, _)| k.starts_with(PREFIX))
    }

    /// Unmark every setting.
    pub fn clear_marks(&mut self) {
        self.params.retain(|(k, _)| !k.starts_with(PREFIX));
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
