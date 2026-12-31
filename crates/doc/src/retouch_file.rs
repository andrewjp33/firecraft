//! A symbol's Painting layer in a file, read back ([`Symbol::plain_layers`] writes it).
//!
//! FireCraft's marks (`FCRi`) say which layer, masks, and bitmaps are which. Fireworks drops them when it
//! saves the file, but keeps an effect's parameters whole, unknown ones too (docs/fireworks-png.md, "Data
//! that survives a Fireworks MX re-save"). So the hidden Erased Area, written even with nothing
//! erased, also carries a note there, on an effect that is turned off and does nothing.

use crate::effects::EffectEntry;
use crate::element::{Bitmap, Element, ElementKind, MaskMode};
use crate::retouch::{MARK, is_wrapped, is_wrapper, left_by};
use crate::{Layer, Retouch, Symbol, SymbolKind, names};
use firecraft_raster::BlendMode;

/// The note's parameter: `bitmap` in a Bitmap symbol, `other` in one of another type.
const NOTE: &str = "firecraft_symbol";

/// What the two bitmaps are called in files from before the note (until 2026-12-30), in the languages
/// FireCraft had. Later names needn't be added.
const PAINTING: [&str; 8] = ["Painting", "Gemaltes", "Pintura", "Peinture", "Pittura", "ペイント", "Рисунок", "Boyama"];
const ERASED: [&str; 9] = [
    "Erased Area", "Radierter Bereich", "Área borrada", "Zone effacée", "Area cancellata", "消去した領域", "Área apagada",
    "Стёртая область", "Silinen Alan",
];

/// The effect with the note: Fireworks' own Hue/Saturation, off and at zero.
fn note(kind: SymbolKind) -> EffectEntry {
    EffectEntry::from_pairs(&[
        ("EffectIsVisible", "false"),
        ("EffectMoaID", "{3439b08d-1922-11d3-9bde00e02910d580}"),
        ("name", "Hue/Saturation..."),
        ("category", "Adjust Color"),
        ("MB_filter_preview_tile_size", "-1 -1"),
        ("hue_amount", "0"),
        ("saturation_amount", "0"),
        ("lightness_amount", "0"),
        ("hls_colorize", "false"),
        (NOTE, if kind == SymbolKind::Bitmap { "bitmap" } else { "other" }),
    ])
}

fn note_on(e: &Element) -> Option<&str> {
    e.effects.iter().find_map(|f| f.get(NOTE))
}

fn named(e: &Element, names: &[&str]) -> bool {
    e.name.as_deref().is_some_and(|n| names.contains(&n))
}

fn bitmap_of(e: &Element) -> Option<&Bitmap> {
    match &e.kind {
        ElementKind::Bitmap(b) => Some(b),
        _ => None,
    }
}

/// Whether a layer Fireworks saved is a Painting layer: by the note, or by the names.
fn was_painting(l: &Layer) -> bool {
    if l.web || !(l.shared || l.cells.len() <= 1) {
        return false;
    }
    let objects = l.elements(0);
    if objects.iter().any(|e| note_on(e).is_some()) {
        return true;
    }
    // (Empty: nothing had been painted or erased.)
    let by_name = PAINTING.contains(&l.name.as_str());
    let known = |e: &Element| (named(e, &ERASED) && !e.visible) || (by_name && named(e, &PAINTING));
    l.shared && objects.iter().all(|e| bitmap_of(e).is_some()) && (objects.iter().any(known) || (by_name && objects.is_empty()))
}

/// What is in `e` if it is art behind the mask FireCraft made for the erased area `gone` and nothing
/// else (`place` from it).
fn unmasked(e: &Element, gone: &Bitmap) -> Option<Vec<Element>> {
    let ElementKind::Masked { content, mask, mode: MaskMode::Grayscale, flags, .. } = &e.kind else { return None };
    let plain = |e: &Element| e.visible && e.opacity >= 100.0 && e.blend == BlendMode::Normal && e.effects.is_empty();
    let b = bitmap_of(mask)?;
    let w = i64::from(b.image.width()).max(1);
    let same = |(i, p): (usize, &firecraft_raster::Rgba)| {
        let v = left_by(gone, i as i64 % w + b.x, i as i64 / w + b.y);
        (p.r, p.g, p.b, p.a) == (v, v, v, 255)
    };
    if !(plain(e) && flags.enabled && b.image.pixels().iter().enumerate().all(same)) {
        return None;
    }
    let content = match content.as_slice() {
        // (The group FireCraft puts a lone bitmap in, where it is still there.)
        [g @ Element { kind: ElementKind::Group(inner), name: None, .. }] if plain(g) && matches!(inner.as_slice(), [e] if bitmap_of(e).is_some()) => inner,
        _ => content,
    };
    Some(content.iter().map(|c| Element { place: e.place, ..c.clone() }).collect())
}

impl Symbol {
    /// The Erased Area as a file has it: with the note, a transparent pixel if nothing is erased.
    pub(crate) fn erased_for_file(&self) -> Element {
        let mut e = self.retouch.erased.clone().unwrap_or_else(|| {
            let mut e = Retouch::nothing_erased();
            if let (ElementKind::Bitmap(b), Some((x, y, ..))) = (&mut e.kind, self.content_bounds()) {
                (b.x, b.y) = (x.floor() as i64, y.floor() as i64);
            }
            e
        });
        e.effects = vec![note(self.kind)];
        e
    }

    /// Put what was painted and erased back in its place, out of the layers a file has
    /// ([`plain_layers`](Self::plain_layers)). `mark`: FireCraft's on the symbol (1 a Bitmap symbol, 2 one
    /// of another type); without it, as Fireworks saved it, whatever was changed there comes first.
    pub fn read_painting(&mut self, mark: Option<i64>) {
        if matches!(mark, Some(1 | 2)) {
            if mark == Some(1) && self.kind == SymbolKind::Graphic {
                self.kind = SymbolKind::Bitmap;
            }
            let at = self.layers.iter().position(Retouch::is_layer);
            let painting = at.map(|at| self.layers.remove(at));
            self.take_marked(painting);
        } else {
            self.take_unmarked();
        }
        let blank = |e: &Element| bitmap_of(e).is_some_and(|b| b.image.pixels().iter().all(|p| p.a == 0));
        self.retouch.erased = self.retouch.erased.take().filter(|e| !blank(e));
        if let Some(e) = &mut self.retouch.erased {
            e.effects.retain(|f| f.get(NOTE).is_none());
        }
    }

    fn take_marked(&mut self, painting: Option<Layer>) {
        for cell in self.layers.iter_mut().flat_map(|l| l.cells.iter_mut()) {
            if !cell.iter().any(is_wrapper) {
                continue;
            }
            for e in std::mem::take(cell) {
                match e {
                    Element { kind: ElementKind::Masked { content, .. }, ref raw, place, .. } if is_wrapped(raw) => {
                        let own = content.into_iter().flat_map(|c| match c {
                            Element { kind: ElementKind::Group(inner), ref raw, .. } if is_wrapped(raw) => inner,
                            c => vec![c],
                        });
                        cell.extend(own.map(|c| Element { place, ..c }));
                    }
                    e => cell.push(e),
                }
            }
        }
        for e in painting.into_iter().flat_map(|l| l.cells).flatten() {
            let mark = e.raw.as_ref().and_then(|r| r.int_of(MARK));
            match (&e.kind, mark) {
                // (3: written for a while on 2026-12-30.)
                (ElementKind::Bitmap(_), Some(2 | 3)) => self.retouch.erased = Some(e),
                (ElementKind::Bitmap(_), _) => self.retouch.paint = Some(e),
                _ => {}
            }
        }
    }

    /// From a file Fireworks saved. Only the top layer is one (above it nothing can lie), and the
    /// masks go only if all the art is behind them as FireCraft left it; else they stay, as they look
    /// right, and nothing counts as erased.
    fn take_unmarked(&mut self) {
        let Some(at) = self.layers.iter().rposition(|l| !l.web) else { return };
        let Some(l) = self.layers.get_mut(at).filter(|l| was_painting(l)) else { return };
        let shown = l.visible_in(0);
        let mut objects: Vec<Element> = l.cells.iter_mut().flat_map(std::mem::take).collect();
        let mut take = |is: &dyn Fn(&Element) -> bool| {
            let i = objects.iter().position(|e| bitmap_of(e).is_some() && is(e))?;
            Some(objects.remove(i))
        };
        let erased = take(&|e| note_on(e).is_some()).or_else(|| take(&|e| named(e, &ERASED)));
        let paint = take(&|e| named(e, &PAINTING)).or_else(|| take(&|_| true));
        let other_type = erased.as_ref().and_then(note_on) == Some("other");
        if objects.is_empty() {
            self.layers.remove(at);
        } else {
            // Put on the layer in Fireworks.
            l.cells = vec![objects];
            l.name = names::local_name("From Painting Layer");
        }
        if self.kind == SymbolKind::Graphic && !other_type {
            self.kind = SymbolKind::Bitmap;
        }
        self.retouch.paint = paint.map(|e| Element { visible: e.visible && shown, ..e });
        let Some(gone) = erased.as_ref().and_then(bitmap_of).filter(|b| b.image.pixels().iter().any(|p| p.a > 0)) else { return };
        let art = |l: &&mut Layer| !l.web;
        let own: Option<Vec<Vec<Element>>> = (self.layers.iter_mut().filter(art).flat_map(|l| &l.cells))
            .map(|cell| Some(cell.iter().map(|e| unmasked(e, gone)).collect::<Option<Vec<_>>>()?.concat()))
            .collect();
        let Some(own) = own else { return };
        let cells = self.layers.iter_mut().filter(art).flat_map(|l| l.cells.iter_mut());
        cells.zip(own).for_each(|(cell, own)| *cell = own);
        self.retouch.erased = erased.map(|e| Element { visible: false, ..e });
    }
}
