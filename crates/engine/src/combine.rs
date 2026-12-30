//! Modify > Combine Paths: Join and Split, as Fireworks MX and CS6 do them (measured 2026-12-30,
//! docs/behavior/paths.md).

use firecraft_doc::stroke_fw::texture_origin;
use firecraft_doc::{Contour, Element, ElementKind, Path};

use crate::paths::{PointRef, reverse};
use crate::{DocState, ElementRef};

/// The one contour of an open path that has a single one.
fn only_open(p: &Path) -> Option<&Contour> {
    match p.contours.as_slice() {
        [c] if !c.closed && c.points.len() >= 2 => Some(c),
        _ => None,
    }
}

/// Which end of open path `p` is among the selected points `pts`: `Some(true)` its first point
/// (also when both are), `Some(false)` its last.
fn selected_end(p: &Path, pts: &[PointRef]) -> Option<bool> {
    let last = only_open(p)?.points.len() - 1;
    let has = |index| pts.contains(&PointRef { contour: 0, index });
    if has(0) { Some(true) } else { has(last).then_some(false) }
}

/// Two open paths joined into one contour at their selected ends: `top` leading up to its
/// selected end, `bottom` going on from its own.
fn connect(top: (&Path, bool), bottom: (&Path, bool)) -> Option<Contour> {
    let mut joined = only_open(top.0)?.clone();
    let mut rest = only_open(bottom.0)?.clone();
    if top.1 {
        reverse(&mut joined);
    }
    if !bottom.1 {
        reverse(&mut rest);
    }
    joined.points.append(&mut rest.points);
    Some(joined)
}

impl DocState {
    /// The paths Combine Paths works on, bottom first: those selected and those in selected
    /// groups, at any depth. Masked objects are left alone, with everything in them (Fireworks
    /// takes a path out of its mask and drops the mask).
    fn combinable_paths(&self) -> Vec<ElementRef> {
        if self.pixels.is_some() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut todo = self.stacking_selection();
        todo.retain(|r| !self.in_masked(*r));
        while let Some(r) = todo.pop() {
            match self.element(r) {
                Some(e) if !e.visible || e.locked => {}
                Some(Element { kind: ElementKind::Path(p), .. }) if !p.contours.is_empty() => out.push(r),
                Some(Element { kind: ElementKind::Group(members), .. }) => {
                    todo.extend((0..members.len()).filter_map(|i| r.child(i)));
                }
                _ => {}
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// Whether `r` is a mask or somewhere inside a masked object.
    fn in_masked(&self, r: ElementRef) -> bool {
        let masked = |r| matches!(self.element(r).map(|e| &e.kind), Some(ElementKind::Masked { .. }));
        r.in_mask() || std::iter::successors(r.parent(), |p| p.parent()).any(masked)
    }

    /// Whether Join has something to do: several paths selected, or an open one to close.
    pub fn can_join_paths(&self) -> bool {
        match self.combinable_paths().as_slice() {
            [] => false,
            [one] => self.path(*one).is_some_and(|p| only_open(p).is_some()),
            _ => true,
        }
    }

    /// Whether Split has something to do: a selected path made of several contours.
    pub fn can_split_paths(&self) -> bool {
        !self.splittable_paths().is_empty()
    }

    /// The selected paths with several contours, bottom first. Paths in a selected group stay
    /// as they are, as in Fireworks.
    fn splittable_paths(&self) -> Vec<ElementRef> {
        let mut refs = self.combinable_paths();
        refs.retain(|r| self.selection.contains(r) && self.path(*r).is_some_and(|p| p.contours.len() > 1));
        refs
    }

    /// Modify > Combine Paths > Join: the selected paths become one, their contours together
    /// (where they overlap there's a hole). It has the bottom path's attributes, no name, and
    /// goes on top of the current layer. An open path on its own is closed. Two open paths with
    /// an end point selected in each (`points`: the selected points of each path) are connected
    /// there. Returns the points where they were, in the new path.
    pub fn join_paths(&mut self, points: &[(ElementRef, Vec<PointRef>)]) -> Vec<PointRef> {
        if !self.can_join_paths() {
            return Vec::new();
        }
        let refs = self.combinable_paths();
        let paths: Vec<&Path> = refs.iter().filter_map(|r| self.path(*r)).collect();
        let mut joints = Vec::new();
        let contours = match (paths.as_slice(), refs.as_slice()) {
            ([one], _) => one.contours.iter().map(|c| Contour { closed: true, ..c.clone() }).collect(),
            ([bottom, top], [bottom_ref, top_ref]) => {
                let end = |p: &Path, r: &ElementRef| {
                    points.iter().find(|(o, _)| o == r).and_then(|(_, pts)| selected_end(p, pts))
                };
                let connected = end(top, top_ref)
                    .zip(end(bottom, bottom_ref))
                    .and_then(|(t, b)| connect((top, t), (bottom, b)));
                match connected {
                    Some(c) => {
                        let first = only_open(top).map_or(0, |c| c.points.len());
                        joints = [first - 1, first].map(|index| PointRef { contour: 0, index }).to_vec();
                        vec![c]
                    }
                    None => together(&paths),
                }
            }
            _ => together(&paths),
        };
        let Some(mut joined) = refs.first().and_then(|r| self.element(*r)).cloned() else {
            return Vec::new();
        };
        if let ElementKind::Path(p) = &mut joined.kind {
            set_contours(p, contours);
        }
        joined.name = None;
        self.edit("Join Paths", |s| s.replace_on_top(refs, vec![joined]));
        joints
    }

    /// Modify > Combine Paths > Split: every selected path with several contours becomes a path
    /// for each, without names, on top of the current layer; the topmost is selected. They keep
    /// the path's attributes, its opacity, blend mode and effects too (as in Fireworks CS6;
    /// Fireworks MX drops those three).
    pub fn split_paths(&mut self) {
        let refs = self.splittable_paths();
        let mut parts = Vec::new();
        // From the top: the parts of a lower path end up above those of a higher one (Fireworks).
        for e in refs.iter().rev().filter_map(|r| self.element(*r)) {
            let ElementKind::Path(p) = &e.kind else { continue };
            for (i, c) in p.contours.iter().enumerate().rev() {
                let mut part = e.clone();
                part.name = None;
                if let ElementKind::Path(p) = &mut part.kind {
                    set_contours(p, vec![c.clone()]);
                }
                // One of them keeps the path's Parameters entries.
                if i > 0 {
                    crate::params::drop_marks(&mut part);
                }
                parts.push(part);
            }
        }
        if !parts.is_empty() {
            self.edit("Split Paths", |s| s.replace_on_top(refs, parts));
        }
    }

    /// Take `refs` away (groups they leave empty too) and put `new` on top of the current
    /// layer, the topmost of them selected.
    fn replace_on_top(&mut self, refs: Vec<ElementRef>, new: Vec<Element>) {
        self.remove_objects(refs);
        self.bitmap_edit = None;
        let layer = self.writable_layer();
        self.selection = self.push_new(layer, new).pop().into_iter().collect();
    }
}

/// All the contours of `paths` (bottom first) in Fireworks' order: each goes before those so far.
fn together(paths: &[&Path]) -> Vec<Contour> {
    let mut all: Vec<Contour> = paths.iter().flat_map(|p| p.contours.iter().cloned()).collect();
    all.reverse();
    all
}

/// Give `p` other contours; its texture stays where it is.
fn set_contours(p: &mut Path, contours: Vec<Contour>) {
    p.texture_origin = Some(texture_origin(p));
    p.contours = contours;
    p.rect = None;
    p.pcl = None;
}

#[cfg(test)]
mod tests {
    use firecraft_doc::{BezierPoint, Contour, Document, Element, ElementKind, Path, RectShape};
    use firecraft_raster::BlendMode;

    use crate::paths::PointRef;
    use crate::{DocState, ElementRef};

    fn path(name: &str, points: &[(f64, f64)], closed: bool) -> Element {
        let points = points.iter().map(|&(x, y)| BezierPoint::corner(x, y)).collect();
        let mut e = Element::new(ElementKind::Path(Path {
            contours: vec![Contour { points, closed }],
            ..Path::default()
        }));
        e.name = Some(name.into());
        e
    }

    /// A rectangle, a primitive as the Rectangle tool draws it.
    fn rect(name: &str, l: f64, t: f64) -> Element {
        let shape = RectShape::new(l, t, l + 60.0, t + 50.0, 0.0);
        let mut e = path(name, &[], true);
        if let ElementKind::Path(p) = &mut e.kind {
            p.contours = vec![shape.contour()];
            p.rect = Some(shape);
        }
        e
    }

    fn doc(elements: Vec<Element>) -> DocState {
        let mut d = DocState::new(Document::new(300, 300, 72.0, None));
        let layer = d.writable_layer();
        d.push_new(layer, elements);
        d
    }

    /// The probes' document: A, M, B, C, D from the bottom.
    fn basic() -> DocState {
        doc(vec![
            rect("A", 10.0, 10.0),
            rect("M", 200.0, 200.0),
            rect("B", 40.0, 30.0),
            rect("C", 80.0, 50.0),
            rect("D", 220.0, 10.0),
        ])
    }

    fn lines() -> DocState {
        doc(vec![
            path("L1", &[(20.0, 50.0), (90.0, 50.0)], false),
            path("L2", &[(110.0, 80.0), (180.0, 80.0)], false),
        ])
    }

    fn list(d: &DocState) -> &[Element] {
        d.doc.layers[d.doc.current_layer].elements(0)
    }

    fn pick(d: &mut DocState, names: &[&str]) {
        let layer = d.doc.current_layer;
        d.selection = names
            .iter()
            .map(|n| {
                let i = list(d).iter().position(|e| e.name.as_deref() == Some(n)).expect("named");
                ElementRef::new(layer, i)
            })
            .collect();
    }

    /// Each object from the top, as the probes list them: its name (`-`: none) and each
    /// contour's first x.
    fn stack(d: &DocState) -> Vec<String> {
        fn show(e: &Element) -> String {
            let inside = match &e.kind {
                ElementKind::Path(p) => p.contours.iter().map(|c| c.points[0].x.to_string()).collect::<Vec<_>>(),
                ElementKind::Group(m) => m.iter().rev().map(show).collect(),
                _ => Vec::new(),
            };
            format!("{} {}", e.name.as_deref().unwrap_or("-"), inside.join(","))
        }
        list(d).iter().rev().map(show).collect()
    }

    fn xs(d: &DocState) -> Vec<f64> {
        d.path(d.selection[0]).expect("a path").contours[0].points.iter().map(|p| p.x).collect()
    }

    #[test]
    fn join_makes_one_path_on_top_with_the_bottom_ones_attributes() {
        let mut d = basic();
        pick(&mut d, &["A"]);
        let a = d.selection[0];
        d.element_mut(a).expect("A").opacity = 40.0;
        // Whatever the order they were selected in.
        pick(&mut d, &["C", "A", "B"]);
        assert!(d.can_join_paths() && !d.can_split_paths());
        d.join_paths(&[]);
        assert_eq!(stack(&d), ["- 80,40,10", "D 220", "M 200"]);
        let e = d.element(d.selection[0]).expect("the joined path");
        assert_eq!(e.opacity, 40.0);
        assert!(matches!(&e.kind, ElementKind::Path(p) if p.rect.is_none()));
        assert_eq!(d.selection.len(), 1);
        d.undo();
        assert_eq!(stack(&d), ["D 220", "C 80", "B 40", "M 200", "A 10"]);
    }

    #[test]
    fn split_keeps_opacity_blend_mode_and_effects() {
        let mut d = basic();
        pick(&mut d, &["A", "C"]);
        d.join_paths(&[]);
        let r = d.selection[0];
        let effect = firecraft_doc::EffectEntry::new(Vec::new());
        let e = d.element_mut(r).expect("joined");
        (e.opacity, e.blend, e.effects) = (40.0, BlendMode::Multiply, vec![effect]);
        assert!(d.can_split_paths());
        d.split_paths();
        assert_eq!(stack(&d), ["- 80", "- 10", "D 220", "B 40", "M 200"]);
        // The topmost part is selected (Fireworks MX and CS6).
        assert_eq!(d.selection, [ElementRef::new(d.doc.current_layer, 4)]);
        for e in list(&d).iter().rev().take(2) {
            assert_eq!((e.opacity, e.blend, e.effects.len()), (40.0, BlendMode::Multiply, 1));
            // The texture stays where it was on the whole path.
            assert!(matches!(&e.kind, ElementKind::Path(p) if p.texture_origin == Some((10.0, 10.0))));
        }
        assert_ne!(list(&d)[4].id.number(), list(&d)[3].id.number());
    }

    #[test]
    fn splitting_several_puts_the_lower_ones_parts_on_top() {
        let mut d = basic();
        pick(&mut d, &["A", "B"]);
        d.join_paths(&[]);
        let r = d.selection[0];
        d.element_mut(r).expect("J1").name = Some("J1".into());
        pick(&mut d, &["C", "M"]);
        d.join_paths(&[]);
        let r = d.selection[0];
        d.element_mut(r).expect("J2").name = Some("J2".into());
        pick(&mut d, &["J1", "J2", "D"]);
        d.split_paths();
        assert_eq!(stack(&d), ["- 40", "- 10", "- 80", "- 200", "D 220"]);
    }

    #[test]
    fn open_paths_close_or_connect_at_their_selected_ends() {
        let mut d = lines();
        pick(&mut d, &["L1"]);
        d.join_paths(&[]);
        assert!(d.path(d.selection[0]).expect("a path").contours[0].closed);
        // Closed: nothing more to join.
        assert!(!d.can_join_paths());

        // Without selected ends: two open contours in one path.
        let mut d = lines();
        pick(&mut d, &["L1", "L2"]);
        assert!(d.join_paths(&[]).is_empty());
        assert_eq!(stack(&d), ["- 110,20"]);

        // The end selected in L1 and in L2 (0 the first point), and the points MX gives.
        for (a, b, want) in [
            (vec![1], vec![0], [180.0, 110.0, 90.0, 20.0]),
            (vec![0], vec![1], [110.0, 180.0, 20.0, 90.0]),
            (vec![0], vec![0], [180.0, 110.0, 20.0, 90.0]),
            (vec![0, 1], vec![0, 1], [180.0, 110.0, 20.0, 90.0]),
        ] {
            let mut d = lines();
            pick(&mut d, &["L1", "L2"]);
            let points: Vec<_> = d
                .selection
                .iter()
                .zip([a, b])
                .map(|(r, i)| (*r, i.into_iter().map(|index| PointRef { contour: 0, index }).collect()))
                .collect();
            let joints = d.join_paths(&points);
            assert_eq!(xs(&d), want);
            assert_eq!(joints, [1, 2].map(|index| PointRef { contour: 0, index }));
            assert!(!d.path(d.selection[0]).expect("a path").contours[0].closed);
            // One end only: not connected.
            let mut d = lines();
            pick(&mut d, &["L1", "L2"]);
            d.join_paths(&points[..1]);
            assert_eq!(stack(&d), ["- 110,20"]);
        }
    }

    #[test]
    fn paths_leave_their_groups() {
        // A whole group.
        let mut d = basic();
        pick(&mut d, &["A", "B"]);
        d.group();
        d.join_paths(&[]);
        assert_eq!(stack(&d), ["- 40,10", "D 220", "C 80", "M 200"]);
        // Some of a group's members: the others stay in it. Split leaves groups alone.
        let mut d = basic();
        pick(&mut d, &["A", "B", "C"]);
        d.group();
        let g = d.selection[0];
        d.selection = [0, 2].iter().filter_map(|&i| g.child(i)).collect();
        d.join_paths(&[]);
        assert_eq!(stack(&d), ["- 80,10", "D 220", "- B 40", "M 200"]);
        d.group();
        assert!(!d.can_split_paths());
    }

    #[test]
    fn the_result_goes_to_the_current_layer() {
        let mut d = basic();
        let below = d.doc.current_layer;
        pick(&mut d, &["A"]);
        let a = d.selection[0];
        d.new_layer();
        let above = d.doc.current_layer;
        d.push_new(above, vec![rect("E", 150.0, 150.0), rect("F", 150.0, 220.0)]);
        d.selection = vec![a, ElementRef::new(above, 0)];
        d.doc.current_layer = below;
        d.join_paths(&[]);
        assert_eq!(stack(&d), ["- 150,10", "D 220", "C 80", "B 40", "M 200"]);
        assert_eq!(d.doc.layers[above].elements(0).len(), 1);
    }

    #[test]
    fn masked_objects_stay_whole() {
        let mut d = basic();
        pick(&mut d, &["A", "B"]);
        d.group_as_mask();
        let masked = d.selection[0];
        assert!(!d.can_join_paths());
        pick(&mut d, &["C"]);
        d.selection.push(masked);
        assert!(!d.can_join_paths());
        d.selection.extend(masked.child(0));
        assert!(!d.can_join_paths());
    }
}
