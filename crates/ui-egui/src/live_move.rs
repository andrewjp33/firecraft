//! Objects following the pointer during a live drag, by whole pixels or (Ctrl) exactly: the
//! Pointer and the Subselection tool.
use crate::transform_tool::{Baked, picture_preview};
use firecraft_doc::Element;
use firecraft_engine::{DocState, ElementRef};
use firecraft_raster::transform::Affine;

#[derive(Clone, Default)]
pub(crate) struct LiveMove {
    /// The moving objects as the drag began (after Alt's copies): a fraction is applied to these,
    /// so a bitmap is resampled once, not once per move.
    originals: Vec<(ElementRef, Element)>,
    /// How sub-pixel offsets show, decided the first time there is one: `Some(None)` the objects
    /// redrawn, `Some(Some(..))` pictures of them (slow to render) until the release.
    pictures: Option<Option<Vec<Baked>>>,
}

impl LiveMove {
    /// The selected objects, where they are now.
    pub fn of(d: &DocState) -> Self {
        Self { originals: d.selected_elements(), pictures: None }
    }

    /// Takes the objects from `applied` (from where they began) to `target`.
    pub fn follow(&mut self, d: &mut DocState, applied: (f64, f64), target: (f64, f64)) {
        let fraction = |(x, y): (f64, f64)| x.fract() != 0.0 || y.fract() != 0.0;
        // Once pictures stand in, they do until the release, whole steps too (going back to
        // the objects on every whole step redrew bolBadge.png's badge each time: at 200%,
        // every other 3-pixel mouse step is a whole canvas pixel).
        let picturing = matches!(self.pictures, Some(Some(_)));
        if fraction(target) || picturing {
            // Objects slow to render (effects) move as pictures of themselves until the
            // release, as with the Scale tool.
            let pictures = self
                .pictures
                .get_or_insert_with(|| picture_preview(d, &self.originals, "Ctrl move"));
            match pictures {
                Some(baked) => d.preview_transform(baked, &Affine::translate(target.0, target.1)),
                None => d.move_from_live(&self.originals, target.0, target.1),
            }
        } else if fraction(applied) {
            d.move_from_live(&self.originals, target.0, target.1);
        } else {
            d.move_selection_live(target.0 - applied.0, target.1 - applied.1);
        }
    }

    /// The drag ends at `at`: where pictures stood in for slow objects, the real ones go there.
    pub fn settle(&self, d: &mut DocState, at: (f64, f64)) {
        if matches!(self.pictures, Some(Some(_))) {
            d.move_from_live(&self.originals, at.0, at.1);
        }
    }
}
