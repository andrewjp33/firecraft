//! Pages (docs/behavior/pages.md): showing one, and what the Pages list does with them.
//!
//! The document is the page shown (`firecraft_doc::Pages` has the others). Undo steps are the whole
//! document's, so undoing an edit made on another page shows that page. Showing a page is no step.

use std::sync::Arc;

use firecraft_doc::{Page, Pages, names};

use crate::DocState;

impl DocState {
    /// The pages' names, and which is the master page.
    pub fn page_list(&self) -> Vec<(String, bool)> {
        match self.doc.pages.as_deref() {
            Some(p) => p.list.iter().map(|p| (p.name.clone(), p.master)).collect(),
            None => vec![(names::local_numbered("Page {n}", 1), false)],
        }
    }

    pub fn current_page(&self) -> usize {
        self.doc.pages.as_deref().map_or(0, |p| p.current)
    }

    /// End what is being done on the page shown: nothing stays selected.
    fn leave_page(&mut self) {
        self.commit_live_edit();
        self.selection.clear();
        self.pixels = None;
        self.bitmap_edit = None;
        self.drop_empty_bitmaps();
    }

    fn set_page(&mut self, i: usize) {
        firecraft_io::show_page(&mut self.doc, i);
        // Symbols may have changed since the page was last shown.
        if let Some(id) = self.doc.symbols.first().map(|s| s.id) {
            crate::symbols::refresh_instances(&mut self.doc, id);
        }
        self.revision = self.revision.wrapping_add(1);
    }

    /// Show page `i`.
    pub fn show_page(&mut self, i: usize) {
        if i != self.current_page() && i < self.page_list().len() {
            self.leave_page();
            self.set_page(i);
        }
    }

    /// `name`, or the first of `more` no page has.
    fn free_page_name(&self, name: String, more: impl Fn(usize) -> String) -> String {
        let taken = self.page_list();
        let free = |n: &String| taken.iter().all(|(t, _)| t != n);
        std::iter::once(name).chain((1..).map(more)).find(free).unwrap_or_default()
    }

    fn new_page_name(&self) -> String {
        let n = self.page_list().len() + 1;
        let name = |n| names::local_numbered("Page {n}", n);
        self.free_page_name(name(n), |k| name(n + k))
    }

    /// New Page: an empty one of this one's size, resolution and canvas, after it, and shown.
    pub fn new_page(&mut self) {
        let (name, at) = (self.new_page_name(), self.current_page() + 1);
        self.leave_page();
        self.edit("New Page", |s| {
            firecraft_io::add_page(&mut s.doc, at, Page::new(name));
            s.set_page(at);
        });
    }

    /// Duplicate Page: a copy of page `i` after it, shown.
    pub fn duplicate_page(&mut self, i: usize) {
        let Some((name, _)) = self.page_list().into_iter().nth(i) else { return };
        let copy = names::local_name("{name} Copy").replace("{name}", &name);
        let name = self.free_page_name(copy.clone(), |k| format!("{copy} {k}"));
        self.leave_page();
        let shown = i == self.current_page();
        let mut page = self.doc.pages.as_deref().and_then(|p| p.list.get(i)).cloned().unwrap_or_else(|| Page::new(""));
        (page.name, page.master) = (name, false);
        if shown {
            page.content = Some(self.doc.page_content());
        }
        if let Some(n) = &mut page.node {
            // Ids of its own, given when it is saved.
            n.children.retain(|c| !c.is("PID") && !c.is("RQN"));
        }
        // (Its parameters stay the original's.)
        for e in page.content.iter_mut().flat_map(|c| &mut c.layers).flat_map(|l| l.cells.iter_mut().flatten()) {
            crate::params::drop_marks(e);
        }
        self.edit("Duplicate Page", |s| {
            firecraft_io::add_page(&mut s.doc, i + 1, page);
            s.set_page(i + 1);
        });
    }

    /// Delete page `i`. The only one is replaced by an empty one, as in Fireworks CS6.
    pub fn delete_page(&mut self, i: usize) {
        let (count, current) = (self.page_list().len(), self.current_page());
        if i >= count {
            return;
        }
        let name = self.new_page_name();
        self.leave_page();
        self.edit("Delete Page", |s| {
            if count == 1 {
                firecraft_io::add_page(&mut s.doc, 1, Page::new(name));
            }
            if i == current {
                s.set_page(if i == 0 { 1 } else { i - 1 });
            }
            firecraft_io::remove_page(&mut s.doc, i);
        });
    }

    pub fn rename_page(&mut self, i: usize, name: &str) {
        let name = name.trim();
        if name.is_empty() || self.page_list().get(i).is_none_or(|(n, _)| n == name) {
            return;
        }
        self.edit("Rename Page", |s| {
            s.change_pages(|p| {
                if let Some(p) = p.list.get_mut(i) {
                    p.name = name.to_owned();
                }
            });
        });
    }

    /// Move page `from` to position `to`.
    pub fn move_page(&mut self, from: usize, to: usize) {
        let count = self.page_list().len();
        let to = to.min(count.saturating_sub(1));
        if from == to || from >= count {
            return;
        }
        self.edit("Move Page", |s| {
            s.change_pages(|p| {
                let page = p.list.remove(from);
                p.list.insert(to, page);
                p.current = match p.current {
                    c if c == from => to,
                    c if from < c && c <= to => c - 1,
                    c if to <= c && c < from => c + 1,
                    c => c,
                };
            });
        });
    }

    fn change_pages(&mut self, change: impl FnOnce(&mut Pages)) {
        let name = names::local_numbered("Page {n}", 1);
        let one = || Arc::new(Pages { list: vec![Page::new(name)], current: 0, common: None, shared: Vec::new() });
        change(Arc::make_mut(self.doc.pages.get_or_insert_with(one)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_doc::{Bitmap, Document, Element, ElementKind};
    use firecraft_raster::{Rgba, RgbaImage};

    fn add(d: &mut DocState, x: i64) {
        let image = RgbaImage::new(4, 4, Rgba::WHITE);
        d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x, y: 0, image })), "Add");
    }

    /// Every page with how many objects it has, `*` the one shown.
    fn show(d: &DocState) -> String {
        let one = |(i, (name, _)): (usize, (String, bool))| {
            let page = firecraft_io::page_view(&d.doc, i);
            let n: usize = page.as_ref().unwrap_or(&d.doc).layers.iter().map(|l| l.elements(0).len()).sum();
            format!("{}{name} {n}", if i == d.current_page() { "*" } else { "" })
        };
        d.page_list().into_iter().enumerate().map(one).collect::<Vec<_>>().join(", ")
    }

    /// Names and places as in Fireworks CS6 (2026-12-19).
    #[test]
    fn pages_come_and_go() {
        let mut d = DocState::new(Document::new(60, 40, 72.0, Some(Rgba::WHITE)));
        add(&mut d, 1);
        assert_eq!(show(&d), "*Page 1 1");
        d.new_page();
        assert_eq!((show(&d).as_str(), d.doc.width, d.selection.len()), ("Page 1 1, *Page 2 0", 60, 0));
        add(&mut d, 2);
        add(&mut d, 3);
        d.show_page(0);
        d.new_page();
        assert_eq!(show(&d), "Page 1 1, *Page 3 0, Page 2 2");
        d.duplicate_page(2);
        assert_eq!(show(&d), "Page 1 1, Page 3 0, Page 2 2, *Page 2 Copy 2");
        d.duplicate_page(2);
        assert_eq!(show(&d), "Page 1 1, Page 3 0, Page 2 2, *Page 2 Copy 1 2, Page 2 Copy 2");
        d.delete_page(3);
        d.delete_page(1);
        assert_eq!(show(&d), "Page 1 1, *Page 2 2, Page 2 Copy 2");
        d.move_page(0, 2);
        assert_eq!(show(&d), "*Page 2 2, Page 2 Copy 2, Page 1 1");
        d.rename_page(2, " Home ");
        d.delete_page(0);
        assert_eq!(show(&d), "*Page 2 Copy 2, Home 1");
        d.delete_page(0);
        d.delete_page(0);
        assert_eq!(show(&d), "*Page 2 0", "the only one leaves an empty one");
    }

    #[test]
    fn undo_goes_back_to_the_page_of_the_edit() {
        let mut d = DocState::new(Document::new(60, 40, 72.0, None));
        d.new_page();
        add(&mut d, 1);
        d.show_page(0);
        add(&mut d, 2);
        d.show_page(1);
        add(&mut d, 3);
        let steps = d.history.labels().count();
        assert_eq!((show(&d).as_str(), steps), ("Page 1 1, *Page 2 2", 4), "showing a page is no step");
        d.undo();
        assert_eq!(show(&d), "Page 1 1, *Page 2 1");
        d.undo();
        assert_eq!(show(&d), "*Page 1 0, Page 2 1");
        d.redo();
        assert_eq!(show(&d), "Page 1 1, *Page 2 1");
        for _ in 0..3 {
            d.undo();
        }
        assert_eq!(show(&d), "*Page 1 0");
        assert!(d.doc.pages.is_none());
    }
}
