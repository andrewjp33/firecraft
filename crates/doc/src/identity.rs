//! Which object is which across undo steps: an object keeps its [`ObjectId`] while it is edited,
//! moved, grouped and brought back by undo. Never saved.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::{Element, ElementKind, Layer};

/// An object's identity. A clone has its original's, until [`settle_ids`] gives a copy in the same
/// frame its own.
#[derive(Clone, Copy, Debug)]
pub struct ObjectId(u32);

impl ObjectId {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }

    /// To compare or look up by.
    pub fn number(self) -> u32 {
        self.0
    }
}

/// Always equal: two objects alike in all else are equal ([`Element`]'s `==`), as before they had
/// an identity. Compare [`number`](ObjectId::number) to tell objects apart.
impl PartialEq for ObjectId {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// After an edit: copies in `frame` get an identity of their own. Copies go above their originals,
/// and a group or mask made around an object comes before what is in it, so the first keeps it.
pub fn settle_ids(layers: &mut [Layer], frame: usize) {
    fn settle(e: &mut Element, seen: &mut HashSet<u32>) {
        if !seen.insert(e.id.number()) {
            e.id = ObjectId::new();
            seen.insert(e.id.number());
        }
        match &mut e.kind {
            ElementKind::Group(inside) => inside.iter_mut().for_each(|e| settle(e, seen)),
            ElementKind::Masked { content, mask, .. } => {
                content.iter_mut().for_each(|e| settle(e, seen));
                settle(mask, seen);
            }
            _ => {}
        }
    }
    let mut seen = HashSet::new();
    for layer in layers {
        let cell = if layer.shared { 0 } else { frame };
        for e in layer.cells.get_mut(cell).into_iter().flatten() {
            settle(e, &mut seen);
        }
    }
}
