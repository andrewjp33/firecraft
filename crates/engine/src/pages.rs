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
    pub(crate) fn leave_page(&mut self) {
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
        let name = |n| names::local_numbered("Page {n}", n);
        self.free_page_name(name(1), |k| name(k + 1))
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

    /// The positions in `pages` there are pages at, in order.
    fn pages_at(&self, pages: &[usize]) -> Vec<usize> {
        (0..self.page_list().len()).filter(|i| pages.contains(i)).collect()
    }

    /// A copy of page `i` as a page of its own.
    fn copy_of_page(&self, i: usize) -> Option<Page> {
        let (name, _) = self.page_list().into_iter().nth(i)?;
        let copy = names::local_name("{name} Copy").replace("{name}", &name);
        let name = self.free_page_name(copy.clone(), |k| format!("{copy} {k}"));
        let mut page = self.doc.pages.as_deref().and_then(|p| p.list.get(i)).cloned().unwrap_or_else(|| Page::new(""));
        (page.name, page.master) = (name, false);
        if i == self.current_page() {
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
        Some(page)
    }

    /// Duplicate Page: a copy of each of `pages` after it. The copy of the page shown is shown (or
    /// the first one).
    pub fn duplicate_pages(&mut self, pages: &[usize]) {
        let (pages, current) = (self.pages_at(pages), self.current_page());
        let show = pages.iter().position(|i| *i == current).unwrap_or(0);
        let Some(shown) = pages.get(show).map(|i| i + show + 1) else { return };
        self.leave_page();
        self.edit("Duplicate Page", |s| {
            for (before, i) in pages.iter().enumerate() {
                if let Some(page) = s.copy_of_page(i + before) {
                    firecraft_io::add_page(&mut s.doc, i + before + 1, page);
                }
            }
            s.set_page(shown);
        });
    }

    /// Delete `pages`. The only page is replaced by an empty one; of several, the first one stays
    /// if all are to go (Fireworks CS6).
    pub fn delete_pages(&mut self, pages: &[usize]) {
        let (count, current) = (self.page_list().len(), self.current_page());
        let mut gone = self.pages_at(pages);
        if count > 1 && gone.len() == count {
            gone.retain(|i| *i != 0);
        }
        if gone.is_empty() {
            return;
        }
        let name = self.new_page_name();
        self.leave_page();
        self.edit("Delete Page", |s| {
            if count == 1 {
                firecraft_io::add_page(&mut s.doc, 1, Page::new(name));
            }
            if gone.contains(&current) {
                // The one before it, or else after it.
                let stays = |i: &usize| !gone.contains(i);
                if let Some(to) = (0..current).rev().find(stays).or_else(|| (current + 1..count.max(2)).find(stays)) {
                    s.set_page(to);
                }
            }
            for i in gone.iter().rev() {
                firecraft_io::remove_page(&mut s.doc, *i);
            }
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

    /// Move `pages` together in front of the page at position `slot` (the number of pages: to the
    /// end).
    pub fn move_pages(&mut self, pages: &[usize], slot: usize) {
        let (count, moved) = (self.page_list().len(), self.pages_at(pages));
        let mut order: Vec<usize> = (0..count).filter(|i| !moved.contains(i)).collect();
        let at = order.iter().filter(|i| **i < slot).count();
        order.splice(at..at, moved);
        if order.iter().copied().eq(0..count) {
            return;
        }
        self.edit("Move Page", |s| {
            s.change_pages(|p| {
                p.current = order.iter().position(|i| *i == p.current).unwrap_or(0);
                let mut old: Vec<Option<Page>> = p.list.drain(..).map(Some).collect();
                p.list = order.iter().filter_map(|i| old.get_mut(*i)?.take()).collect();
            });
        });
    }

    /// Set As Master Page: page `i` moves to the front, and the others show its objects. Reset
    /// Master Page (`None`): there is none.
    pub fn set_master_page(&mut self, i: Option<usize>) {
        let pages = self.page_list();
        let now = pages.iter().position(|(_, m)| *m);
        if i == now || i.is_some_and(|i| i >= pages.len()) {
            return;
        }
        self.leave_page();
        self.edit(if i.is_some() { "Set Master Page" } else { "Reset Master Page" }, |s| {
            firecraft_io::set_master_page(&mut s.doc, i);
        });
    }

    /// Whether page `i` is linked to the master page; `None` if it can't be.
    pub fn page_link(&self, i: usize) -> Option<bool> {
        let master = self.page_list().iter().position(|(_, m)| *m)?;
        (master != i).then(|| firecraft_io::page_linked(&self.doc, i))
    }

    /// Link to Master Page, Unlink From Master Page.
    pub fn link_pages(&mut self, pages: &[usize], on: bool) {
        let pages: Vec<usize> = pages.iter().copied().filter(|i| self.page_link(*i) == Some(!on)).collect();
        if !pages.is_empty() {
            self.leave_page();
            self.edit(if on { "Link to Master Page" } else { "Unlink From Master Page" }, |s| {
                for i in pages {
                    firecraft_io::link_page(&mut s.doc, i, on);
                }
            });
        }
    }

    /// Whether Add Master Page Layer has one to add to the page shown.
    pub fn can_add_master_layer(&self) -> bool {
        firecraft_io::has_master_layer(&self.doc) == Some(false)
    }

    pub fn add_master_layer(&mut self) {
        if self.can_add_master_layer() {
            self.leave_page();
            self.edit("Add Master Page Layer", |s| firecraft_io::add_master_layer(&mut s.doc));
        }
    }

    /// Whether layer `li` can be shared with other pages: there are some, and it is neither the Web
    /// Layer nor the master page's (shown on the other pages anyway).
    pub fn can_share_to_pages(&self, li: usize) -> bool {
        let master = self.page_list().iter().position(|(_, m)| *m) == Some(self.current_page());
        self.page_list().len() > 1 && !master && self.doc.layers.get(li).is_some_and(|l| l.is_ordinary() && !self.is_master_layer(li))
    }

    /// Whether layer `li` is the Master Page Layer.
    fn is_master_layer(&self, li: usize) -> bool {
        li == 0 && firecraft_io::has_master_layer(&self.doc) == Some(true)
    }

    /// Which pages have layer `li`.
    pub fn layer_pages(&self, li: usize) -> Vec<bool> {
        firecraft_io::layer_pages(&self.doc, li)
    }

    /// Whether pages made later get layer `li` too (Share Layer To All Pages).
    pub fn layer_on_new_pages(&self, li: usize) -> bool {
        firecraft_io::layer_on_new_pages(&self.doc, li)
    }

    /// Share Layer To Pages: layer `li` is on the pages `on` says and no others. With none it stays
    /// on this page, as its own (the caller asks). `new_too`: also on pages made later (Share
    /// Layer To All Pages).
    pub fn share_layer_to_pages(&mut self, li: usize, mut on: Vec<bool>, new_too: bool) {
        if !self.can_share_to_pages(li) {
            return;
        }
        let here = self.current_page();
        if !on.contains(&true)
            && let Some(h) = on.get_mut(here)
        {
            *h = true;
        }
        if on == self.layer_pages(li) && new_too == self.layer_on_new_pages(li) {
            return;
        }
        if on.get(here) == Some(&false) {
            // The page shown loses it.
            self.leave_page();
            self.doc.current_sublayer = None;
        }
        self.edit("Share Layer To Pages", |s| firecraft_io::share_layer_to_pages(&mut s.doc, li, &on, new_too));
    }

    /// Detach Shared Layer: the layer stays on this page as its own.
    pub fn detach_layer(&mut self, li: usize) {
        if self.doc.layers.get(li).is_some_and(|l| l.page_share().is_some()) {
            self.edit("Detach Shared Layer", |s| firecraft_io::detach_layer(&mut s.doc, li));
        }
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
        d.duplicate_pages(&[2]);
        assert_eq!(show(&d), "Page 1 1, Page 3 0, Page 2 2, *Page 2 Copy 2");
        d.duplicate_pages(&[2]);
        assert_eq!(show(&d), "Page 1 1, Page 3 0, Page 2 2, *Page 2 Copy 1 2, Page 2 Copy 2");
        d.delete_pages(&[3]);
        d.delete_pages(&[1]);
        assert_eq!(show(&d), "Page 1 1, *Page 2 2, Page 2 Copy 2");
        d.move_pages(&[0], 3);
        assert_eq!(show(&d), "*Page 2 2, Page 2 Copy 2, Page 1 1");
        d.rename_page(2, " Home ");
        d.delete_pages(&[0]);
        assert_eq!(show(&d), "*Page 2 Copy 2, Home 1");
        d.delete_pages(&[0]);
        d.delete_pages(&[0]);
        assert_eq!(show(&d), "*Page 1 0", "the only one leaves an empty one");
    }

    /// The layers of every page with how many objects each has, without the Web Layer.
    fn layers(d: &DocState) -> Vec<String> {
        let of = |doc: &Document| {
            let l = doc.layers.iter().filter(|l| !l.web);
            l.map(|l| format!("{} {}", l.name, l.elements(0).len())).collect::<Vec<_>>().join(", ")
        };
        (0..d.page_list().len()).map(|i| firecraft_io::page_view(&d.doc, i).map_or_else(|| of(&d.doc), |v| of(&v))).collect()
    }

    fn saved(d: &DocState) -> DocState {
        let bytes = firecraft_io::save_fireworks_png(&d.doc).expect("saves");
        DocState::new(firecraft_io::open(&bytes, None).expect("opens"))
    }

    /// Three pages with 1, 2 and 3 objects, the first shown.
    fn three() -> DocState {
        let mut d = DocState::new(Document::new(60, 40, 72.0, Some(Rgba::WHITE)));
        add(&mut d, 1);
        for n in 2..=3 {
            d.new_page();
            (0..n).for_each(|x| add(&mut d, x));
        }
        d.show_page(0);
        d
    }

    #[test]
    fn a_master_page_shows_on_the_others() {
        let mut d = three();
        // It goes to the front (Fireworks CS6), and to the bottom of every other page.
        d.set_master_page(Some(1));
        let all = ["Layer 1 2", "Master Page Layer 2, Layer 1 1", "Master Page Layer 2, Layer 1 3"];
        assert_eq!((show(&d).as_str(), layers(&d)), ("Page 2 2, *Page 1 3, Page 3 5", all.map(str::to_owned).to_vec()));
        assert!(d.doc.layers[0].locked && d.page_link(0).is_none());
        // It follows the master page; a new page gets it.
        d.show_page(0);
        add(&mut d, 9);
        d.show_page(2);
        d.new_page();
        assert_eq!(layers(&d)[1..], ["Master Page Layer 3, Layer 1 1", "Master Page Layer 3, Layer 1 3", "Master Page Layer 3, Layer 1 0"]);
        assert_eq!(layers(&saved(&d)), layers(&d));
        // Off one page and back.
        assert!(!d.can_add_master_layer());
        d.delete_layer(0);
        assert_eq!(layers(&saved(&d))[3], "Layer 1 0");
        d.add_master_layer();
        assert_eq!(layers(&d)[3], "Master Page Layer 3, Layer 1 0");
        // Another one, then none.
        d.set_master_page(Some(1));
        assert_eq!(layers(&d)[..2], ["Layer 1 1", "Master Page Layer 1, Layer 1 3"]);
        d.set_master_page(None);
        assert_eq!(layers(&d), ["Layer 1 1", "Layer 1 3", "Layer 1 3", "Layer 1 0"]);
        assert_eq!(layers(&saved(&d)), layers(&d));
        d.undo();
        assert_eq!(layers(&d)[1], "Master Page Layer 1, Layer 1 3");
    }

    #[test]
    fn layers_are_shared_between_pages() {
        let mut d = three();
        d.new_layer();
        add(&mut d, 5);
        d.share_layer_to_pages(1, vec![true, false, true], false);
        let all = ["Layer 1 1, Layer 2 1", "Layer 1 2", "Layer 1 3, Layer 2 1"];
        assert_eq!((layers(&d), d.layer_pages(1)), (all.map(str::to_owned).to_vec(), vec![true, false, true]));
        // A change is for all of them, also in the file.
        d.show_page(2);
        assert_eq!(d.doc.layers[1].name, "Layer 2");
        d.set_current_layer(1);
        add(&mut d, 6);
        assert_eq!(layers(&d)[0], "Layer 1 1, Layer 2 2");
        let mut back = saved(&d);
        assert_eq!(layers(&back), layers(&d));
        assert_eq!(back.layer_pages(1), [true, false, true]);
        back.set_current_layer(1);
        add(&mut back, 7);
        assert_eq!(layers(&back)[2], "Layer 1 3, Layer 2 3");
        // With all pages, also new ones.
        d.share_layer_to_pages(1, vec![true; 3], true);
        d.new_page();
        assert_eq!(layers(&d)[1], "Layer 1 2, Layer 2 2");
        assert_eq!(layers(&d)[3], "Layer 1 0, Layer 2 2");
        let mut back = saved(&d);
        back.new_page();
        assert_eq!(layers(&back)[1], "Layer 1 0, Layer 2 2", "as the file says");
        // Detached here, it no longer changes there; a copy is the page's own too.
        d.detach_layer(1);
        d.set_current_layer(1);
        add(&mut d, 8);
        assert_eq!((layers(&d)[0].as_str(), layers(&d)[3].as_str()), ("Layer 1 1, Layer 2 2", "Layer 1 0, Layer 2 3"));
        d.show_page(0);
        d.set_current_layer(1);
        d.duplicate_layer(1, crate::CopyPlace::Before);
        assert!(d.doc.layers[2].page_share().is_none() && d.doc.layers[1].page_share().is_some());
        // With no page: it stays on this one, not shared.
        d.share_layer_to_pages(1, vec![false; 4], false);
        assert!(d.doc.layers[1].page_share().is_none());
        assert_eq!(layers(&saved(&d))[2], "Layer 1 3");
    }

    /// Several pages at once, each in one undo step.
    #[test]
    fn several_pages_at_once() {
        let names = |d: &DocState| {
            let list = d.page_list().into_iter().enumerate();
            list.map(|(i, (n, _))| if i == d.current_page() { format!("{n}*") } else { n }).collect::<Vec<_>>()
        };
        let mut d = three();
        let start = ["Page 1*", "Page 2", "Page 3"];
        let objects = layers(&d);
        assert_eq!(names(&d), start);
        d.duplicate_pages(&[2, 0]);
        assert_eq!(names(&d), ["Page 1", "Page 1 Copy*", "Page 2", "Page 3", "Page 3 Copy"]);
        assert_eq!(layers(&d), ["Layer 1 1", "Layer 1 1", "Layer 1 2", "Layer 1 3", "Layer 1 3"]);
        assert_eq!(layers(&saved(&d)), layers(&d));
        d.undo();
        assert_eq!((names(&d), layers(&d)), (start.map(str::to_owned).to_vec(), objects.clone()));
        d.duplicate_pages(&[1, 2]);
        assert_eq!(names(&d), ["Page 1", "Page 2", "Page 2 Copy*", "Page 3", "Page 3 Copy"]);
        d.undo();
        d.delete_pages(&[0, 2]);
        assert_eq!(names(&d), ["Page 2*"]);
        d.undo();
        assert_eq!((names(&d), layers(&d)), (start.map(str::to_owned).to_vec(), objects.clone()));
        d.show_page(1);
        d.delete_pages(&[1, 2]);
        assert_eq!(names(&d), ["Page 1*"]);
        d.undo();
        // All: the first one stays.
        d.delete_pages(&[0, 1, 2]);
        assert_eq!((names(&d), layers(&d)), (vec!["Page 1*".to_owned()], vec!["Layer 1 1".to_owned()]));
        d.undo();
        assert_eq!(names(&d), ["Page 1", "Page 2*", "Page 3"]);
        d.move_pages(&[0, 1], 3);
        assert_eq!(names(&d), ["Page 3", "Page 1", "Page 2*"]);
        assert_eq!(layers(&d), ["Layer 1 3", "Layer 1 1", "Layer 1 2"]);
        d.undo();
        d.move_pages(&[0, 2], 1);
        assert_eq!(names(&d), ["Page 1", "Page 3", "Page 2*"]);
        d.undo();
        let steps = d.history.labels().count();
        d.move_pages(&[0, 1], 1);
        d.move_pages(&[], 2);
        d.delete_pages(&[7]);
        assert_eq!(d.history.labels().count(), steps);
        d.set_master_page(Some(0));
        d.link_pages(&[0, 1, 2], true);
        assert_eq!([0, 1, 2].map(|i| d.page_link(i)), [None, Some(true), Some(true)]);
        d.undo();
        assert_eq!([0, 1, 2].map(|i| d.page_link(i)), [None, Some(false), Some(false)]);
    }

    /// Pages of 200x100, 300x150 and 120x240, with an object at 10, 50 and 70 across, 10 down
    /// (as measured in Fireworks CS6), the first shown.
    fn three_sizes() -> DocState {
        let mut d = DocState::new(Document::new(200, 100, 72.0, Some(Rgba::WHITE)));
        for (w, h, x) in [(200, 100, 10), (300, 150, 50), (120, 240, 70)] {
            if x > 10 {
                d.new_page();
                d.canvas_size(w, h, crate::Anchor::TopLeft);
            }
            let image = RgbaImage::new(8, 20, Rgba::WHITE);
            d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x, y: 10, image })), "Add");
        }
        d.show_page(0);
        d
    }

    /// Every page: its size, then each layer's objects.
    fn places(d: &DocState) -> Vec<String> {
        let of = |doc: &Document| {
            let els = doc.layers.iter().filter(|l| !l.web).map(|l| {
                let b = l.elements(0).iter().filter_map(Element::bounds);
                b.map(|b| format!("{},{} {}x{}", b.0, b.1, b.2, b.3)).collect::<Vec<_>>().join(" ")
            });
            format!("{}x{}: {}", doc.width, doc.height, els.collect::<Vec<_>>().join(" | "))
        };
        (0..d.page_list().len()).map(|i| firecraft_io::page_view(&d.doc, i).map_or_else(|| of(&d.doc), |v| of(&v))).collect()
    }

    #[test]
    fn canvas_size_of_all_pages() {
        use crate::Anchor::Center;
        let mut d = three_sizes();
        let before = places(&d);
        assert_eq!(before, ["200x100: 10,10 8x20", "300x150: 50,10 8x20", "120x240: 70,10 8x20"]);
        assert_eq!(d.page_sizes(), [(200, 100), (300, 150), (120, 240)]);
        assert!(d.canvas_size(260, 130, Center));
        assert_eq!(places(&d), ["260x130: 40,25 8x20", before[1].as_str(), before[2].as_str()]);
        d.undo();
        // Each by its own size, in one step.
        assert!(d.canvas_size_all(260, 130, Center));
        let after = ["260x130: 40,25 8x20", "260x130: 30,0 8x20", "260x130: "];
        assert_eq!(places(&d), after);
        assert_eq!(places(&saved(&d)), after);
        assert!(!d.canvas_size_all(260, 130, Center));
        d.undo();
        assert_eq!(places(&d), before);
        // From a page read from a file, which comes back; a shared layer moves once.
        d.new_layer();
        add(&mut d, 20);
        d.share_layer_to_pages(1, vec![true; 3], true);
        let mut d = saved(&d);
        d.show_page(1);
        let mut d = saved(&d);
        assert!(d.canvas_size_all(300, 260, crate::Anchor::BottomRight));
        assert_eq!(d.current_page(), 0);
        let after = [
            "300x260: 110,170 8x20 | 120,160 4x4",
            "300x260: 50,120 8x20 | 120,160 4x4",
            "300x260: 250,30 8x20 | 120,160 4x4",
        ];
        assert_eq!((places(&d), places(&saved(&d))), (after.map(str::to_owned).to_vec(), after.map(str::to_owned).to_vec()));
    }

    #[test]
    fn image_size_of_all_pages() {
        use firecraft_raster::transform::Resample::Bicubic;
        let mut d = three_sizes();
        let before = places(&d);
        // Without resampling the pixels stay.
        assert!(d.image_size_all(None, 144.0, false, Bicubic));
        assert_eq!(places(&d), before);
        let res = |d: &DocState, i| firecraft_io::page_view(&d.doc, i).map(|v| v.resolution);
        assert_eq!([0, 1, 2].map(|i| res(&d, i)), [Some(144.0); 3]);
        d.undo();
        assert_eq!([0, 1, 2].map(|i| res(&d, i)), [Some(72.0); 3]);
        // Every page gets the size (Fireworks CS6), shared layers scale with the page shown.
        d.new_layer();
        add(&mut d, 20);
        d.share_layer_to_pages(1, vec![true; 3], false);
        assert!(d.image_size_all(Some((100, 50)), 72.0, false, Bicubic));
        let after = [
            "100x50: 5,5 4x10 | 10,0 2x2",
            "100x50: 17,3 3x7 | 10,0 2x2",
            "100x50: 58,2 7x5 | 10,0 2x2",
        ];
        assert_eq!(places(&d), after);
        assert_eq!(places(&saved(&d)), after);
    }

    /// The Master Page Layer follows the master page alone, and links stay when all pages change.
    #[test]
    fn sizes_with_a_master_page() {
        use crate::Anchor::Center;
        use firecraft_raster::transform::Resample::Bicubic;
        let mut d = three_sizes();
        d.set_master_page(Some(0));
        d.link_pages(&[2], true);
        d.show_page(1);
        let start = places(&d);
        assert_eq!(start, ["200x100: 10,10 8x20", "300x150: 10,10 8x20 | 50,10 8x20", "200x100: 10,10 8x20 | 70,10 8x20"]);
        // The page shown only.
        assert!(d.canvas_size(260, 130, Center));
        assert_eq!(places(&d)[1], "260x130: 10,10 8x20 | 30,0 8x20");
        assert_eq!(d.can_add_master_layer(), false);
        d.undo();
        assert!(d.image_size(150, 75, 72.0, false, Bicubic));
        assert_eq!(places(&d)[1], "150x75: 10,10 8x20 | 25,5 4x10");
        d.undo();
        // All.
        assert!(d.canvas_size_all(260, 130, Center));
        let after = ["260x130: 40,25 8x20", "260x130: 40,25 8x20 | 30,0 8x20", "260x130: 40,25 8x20 | 100,25 8x20"];
        assert_eq!(places(&d), after);
        assert_eq!(places(&saved(&d)), after);
        assert_eq!([1, 2].map(|i| firecraft_io::page_linked(&d.doc, i)), [false, true]);
        assert_eq!(firecraft_io::page_linked(&saved(&d).doc, 2), true);
        d.undo();
        assert_eq!(places(&d), start);
    }

    /// Fireworks CS6 draws shared and master layers at the same place in the document's coordinates
    /// and keeps every page's canvas at 0, 0 of them.
    #[test]
    fn shared_layers_on_pages_with_other_origins() {
        let origins = |d: &DocState| {
            let of = |i| firecraft_io::page_view(&d.doc, i).map_or_else(|| firecraft_io::canvas_origin(&d.doc), |v| firecraft_io::canvas_origin(&v));
            (0..d.page_list().len()).map(of).collect::<Vec<_>>()
        };
        let mut d = three_sizes();
        assert!(d.canvas_size_all(260, 130, crate::Anchor::Center));
        assert_eq!(origins(&saved(&d)), [(0.0, 0.0); 3]);
        assert!(d.canvas_size(100, 100, crate::Anchor::Center));
        assert_eq!(origins(&saved(&d)), [(0.0, 0.0); 3]);
        // A document without pages keeps its objects' coordinates (Fireworks MX); its new pages
        // start at the same place.
        let mut d = DocState::new(Document::new(200, 100, 72.0, Some(Rgba::WHITE)));
        add(&mut d, 10);
        d.canvas_size(260, 130, crate::Anchor::Center);
        d.new_page();
        assert_eq!(origins(&d), [(-30.0, -15.0); 2]);
        d.show_page(0);
        d.share_layer_to_pages(0, vec![true; 2], false);
        let both = ["260x130: 40,15 4x4", "260x130:  | 40,15 4x4"];
        assert_eq!((places(&d), places(&saved(&d))), (both.map(str::to_owned).to_vec(), both.map(str::to_owned).to_vec()));
        // Pages with other origins, as in a file.
        let mut d = three_sizes();
        firecraft_io::shift_canvas_origin(&mut d.doc, 5.0, 3.0);
        d.share_layer_to_pages(0, vec![true, true, false], false);
        let there = ["200x100: 10,10 8x20", "300x150: 50,10 8x20 | 15,13 8x20", "120x240: 70,10 8x20"];
        assert_eq!(places(&d), there);
        let mut d = saved(&d);
        assert_eq!(places(&d), there);
        d.show_page(1);
        d.show_page(0);
        assert_eq!(places(&d), there);
        let mut d = three_sizes();
        firecraft_io::shift_canvas_origin(&mut d.doc, 5.0, 3.0);
        d.set_master_page(Some(0));
        let there = ["200x100: 10,10 8x20", "300x150: 15,13 8x20 | 50,10 8x20", "120x240: 15,13 8x20 | 70,10 8x20"];
        assert_eq!(places(&d), there);
        assert_eq!(places(&saved(&d)), there);
        // Scaled, the origin does too: the layers stay where they are in the document.
        d.image_size(400, 200, 72.0, false, firecraft_raster::transform::Resample::Bicubic);
        let there = ["400x200: 20,20 16x40", "300x150: 30,26 16x40 | 50,10 8x20", "120x240: 30,26 16x40 | 70,10 8x20"];
        assert_eq!(places(&d), there);
        assert_eq!(places(&saved(&d)), there);
    }

    /// What was changed on a page before its shared layer went from there stays on the others.
    #[test]
    fn a_shared_layers_last_change_is_kept() {
        let ways: [fn(&mut DocState); 3] = [
            |d| d.delete_layer(1),
            |d| d.share_layer_to_pages(1, vec![false, true, true], false),
            |d| d.detach_layer(1),
        ];
        for (others, way) in [2, 3].into_iter().flat_map(|n| ways.map(|w| (n, w))) {
            for from_file in [false, true] {
                let mut d = three();
                d.new_layer();
                d.share_layer_to_pages(1, (0..3).map(|i| i < others).collect(), false);
                if from_file {
                    d = saved(&d);
                }
                d.set_current_layer(1);
                add(&mut d, 5);
                way(&mut d);
                assert_eq!(layers(&d)[1], "Layer 1 2, Layer 2 1");
                assert_eq!(layers(&saved(&d))[1], "Layer 1 2, Layer 2 1");
            }
        }
    }

    /// Fireworks CS6: the page shown can lose the layer like any other.
    #[test]
    fn a_shared_layer_can_leave_the_page_shown() {
        let mut d = three();
        d.new_layer();
        add(&mut d, 5);
        d.share_layer_to_pages(1, vec![true; 3], false);
        assert!(!d.layer_on_new_pages(1));
        d.share_layer_to_pages(1, vec![false, true, true], false);
        assert_eq!(layers(&d), ["Layer 1 1", "Layer 1 2, Layer 2 1", "Layer 1 3, Layer 2 1"]);
        assert_eq!((d.doc.current_layer, d.selection.len()), (0, 0));
        assert_eq!(layers(&saved(&d)), layers(&d));
        // Still shared by the other two; the last one left has it for itself.
        d.show_page(1);
        assert_eq!(d.layer_pages(1), [false, true, true]);
        d.share_layer_to_pages(1, vec![false, false, true], false);
        d.show_page(2);
        assert_eq!(layers(&d), ["Layer 1 1", "Layer 1 2", "Layer 1 3, Layer 2 1"]);
        assert!(d.doc.layers[1].page_share().is_none());
        // A page's only layer leaves an empty one; undo brings it back.
        let mut d = three();
        d.share_layer_to_pages(0, vec![true, true, false], true);
        assert!(d.layer_on_new_pages(0));
        d.share_layer_to_pages(0, vec![false, true, false], true);
        assert_eq!(layers(&d)[..2], ["Layer 1 0", "Layer 1 2, Layer 1 1"]);
        d.undo();
        assert_eq!(layers(&d)[..2], ["Layer 1 1", "Layer 1 2, Layer 1 1"]);
        // On no page any more, new pages don't get it either, also when the file is opened again.
        let mut d = saved(&d);
        assert!(d.layer_on_new_pages(0));
        d.share_layer_to_pages(0, vec![false; 3], false);
        let mut d = saved(&d);
        d.new_page();
        assert_eq!(layers(&d)[1], "Layer 1 0");
        // Deleted on one page of two, it is the other's own.
        let mut d = three();
        d.new_layer();
        d.share_layer_to_pages(1, vec![true, true, false], false);
        d.delete_layer(1);
        d.show_page(1);
        assert!(d.doc.layers[1].page_share().is_none());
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
