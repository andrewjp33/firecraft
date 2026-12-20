//! Layers panel thumbnails, drawn as Fireworks CS draws them (measured by FirePixel, its RE spec
//! 73): the object at its place on the page reduced to fit the thumbnail, checkered where it is
//! transparent; a masked object's content alone; a mask grey on black (its brightness times its
//! alpha for a grayscale mask, its alpha otherwise). They follow the document but not during a
//! drag or stroke: a thumbnail whose object is changing keeps its old picture until the mouse is
//! released.

use std::collections::HashMap;
use std::time::Duration;

// Not std::time::Instant: it panics in the browser ("time not implemented on this platform").
use instant::Instant;

use egui::{Color32, Rect, Sense, Stroke, StrokeKind, vec2};
use firecraft_doc::{Element, MaskMode, RenderCtx};
use firecraft_engine::ElementRef;
use firecraft_raster::RgbaImage;

/// The thumbnail frame (1 px border around the picture), as in Fireworks CS (34 x 23).
pub const FRAME: egui::Vec2 = vec2(34.0, 23.0);

/// How long thumbnails may take to draw in one frame; the rest follow in later frames.
const BUDGET: Duration = Duration::from_millis(12);

/// A changed object's thumbnail is drawn again once the object has stayed the same this long:
/// nudging with the arrow keys redrew bolBadge.png's badge (60 ms) on every press.
const SETTLE: Duration = Duration::from_millis(250);

/// Which picture of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Which {
    /// The object itself (or a masked object's content).
    Object,
    /// A masked object's mask.
    Mask,
}

#[derive(Clone)]
struct Entry {
    key: u64,
    /// The document revision `key` was last checked at (unchanged since: no need to check).
    checked: u64,
    tex: egui::TextureHandle,
    used: u64,
    /// The object's newest fingerprint and since when it has had it (see [`SETTLE`]).
    settling: Option<(u64, Instant)>,
}

/// Thumbnails drawn so far, per document, row and picture.
#[derive(Clone, Default)]
pub struct Cache {
    map: HashMap<(u64, ElementRef, Which), Entry>,
    tick: u64,
    deadline: Option<Instant>,
    pending: bool,
    /// Whether a thumbnail was drawn this frame (one always is, however long the frame took).
    drawn: bool,
    /// The document revision shown last, and whether this frame is its first: the panel is laid
    /// out before the canvas, which draws the objects the thumbnails can then use.
    seen: Option<u64>,
    before_canvas: bool,
}

impl Cache {
    /// Start a frame of the Layers panel, for document `revision`.
    pub fn begin(&mut self, revision: u64) {
        self.before_canvas = self.seen.replace(revision) != Some(revision);
        self.tick += 1;
        self.deadline = Some(Instant::now() + BUDGET);
        self.pending = false;
        self.drawn = false;
    }

    /// End it: forget thumbnails of rows not shown for a while; true when some thumbnails
    /// still have to be drawn (ask for another frame).
    pub fn end(&mut self) -> bool {
        let tick = self.tick;
        self.map.retain(|_, e| tick.saturating_sub(e.used) < 600);
        self.pending
    }
}

/// What a thumbnail shows.
pub struct Subject<'a> {
    /// The objects drawn (a masked object's content, or the object).
    pub elements: &'a [Element],
    /// `Some` for a mask: drawn grey on black by this mode.
    pub mask: Option<MaskMode>,
}

/// Where thumbnails are drawn from: the page and how to render.
pub struct Page<'a> {
    pub doc_id: u64,
    /// The document's revision (thumbnails are checked again only when it changed).
    pub revision: u64,
    pub width: u32,
    pub height: u32,
    pub ctx: RenderCtx<'a>,
}

/// Draw a row's thumbnail (allocating its frame), rendering it if the object changed since
/// it was last drawn and there is time left in this frame. `selected` frames it in the
/// selection colour, `mask_edit` in Fireworks CS's green for the mask being edited.
pub fn show(
    ui: &mut egui::Ui,
    cache: &mut Cache,
    page: &Page,
    slot: (ElementRef, Which),
    subject: &Subject,
    mask_edit: bool,
) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(FRAME, Sense::hover());
    let id = (page.doc_id, slot.0, slot.1);
    // The fingerprint is checked only after the document changed (hashing every row's objects
    // each frame would be slow).
    let known = cache.map.get(&id).map(|e| (e.key, e.checked));
    let held = ui.input(|i| i.pointer.any_down());
    let key = match known {
        Some((k, checked)) if checked == page.revision => k,
        // While the mouse is held (a drag or a stroke) thumbnails keep their pictures: no
        // need to look for changes until it is released.
        Some((k, _)) if held => k,
        _ => subject_key(subject, page),
    };
    if let Some(e) = cache.map.get_mut(&id)
        && e.key == key
        && !held
    {
        e.checked = page.revision;
    }
    let stale = known.is_none_or(|(k, _)| k != key);
    // While the mouse is held (a drag or a stroke), a changed object keeps its old picture.
    let keep_old = stale && held && cache.map.contains_key(&id);
    // And until it has stopped changing for a moment (key presses).
    let settling = stale
        && !keep_old
        && cache.map.get_mut(&id).is_some_and(|e| {
            let now = Instant::now();
            match e.settling {
                Some((k, since)) if k == key => now.duration_since(since) < SETTLE,
                _ => {
                    e.settling = Some((key, now));
                    true
                }
            }
        });
    if settling {
        ui.ctx().request_repaint_after(SETTLE);
    }
    if stale && !keep_old && !settling {
        if cache.before_canvas {
            cache.pending = true;
        } else if !cache.drawn || cache.deadline.is_some_and(|d| Instant::now() < d) {
            cache.drawn = true;
            let img = render(subject, page, r.size() - vec2(2.0, 2.0));
            let color = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img.to_rgba_bytes());
            let tex = ui.ctx().load_texture(
                format!("layer_thumb_{}_{:?}_{:?}", page.doc_id, slot.0, slot.1),
                color,
                egui::TextureOptions::LINEAR,
            );
            cache.map.insert(
                id,
                Entry {
                    key,
                    checked: page.revision,
                    tex,
                    used: cache.tick,
                    settling: None,
                },
            );
        } else {
            cache.pending = true;
        }
    }
    let p = ui.painter();
    let inner = r.shrink(1.0);
    // The page fitted inside: checkered (transparent) for objects, black for masks.
    let pr = page_rect(inner, page);
    if subject.mask.is_some() {
        p.rect_filled(inner, 0.0, Color32::BLACK);
    } else {
        p.rect_filled(inner, 0.0, Color32::WHITE);
        checker(p, pr);
    }
    if let Some(e) = cache.map.get_mut(&id) {
        e.used = cache.tick;
        p.image(e.tex.id(), inner, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    }
    if mask_edit {
        p.rect_stroke(r, 0.0, Stroke::new(2.0, crate::panels::MASK_EDIT_GREEN), StrokeKind::Outside);
    } else {
        p.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_gray(0x69)), StrokeKind::Inside);
    }
    resp
}

/// The Pages list's thumbnails: a page's picture, kept until the page changes. The page shown
/// follows the document as the Layers panel's do: once it has settled, not during a drag.
#[derive(Clone, Default)]
pub struct PageCache {
    /// By page stamp (`firecraft_doc::Page::stamp`; 0: a document's only page).
    map: HashMap<u32, PageEntry>,
    tick: u64,
    /// A picture was drawn this frame: one is enough, whole pages can take long.
    drawn: bool,
    pending: bool,
    /// The revision seen last, and since when.
    seen: Option<(u64, Instant)>,
}

#[derive(Clone)]
struct PageEntry {
    /// The document revision it was drawn at, for the page shown.
    revision: Option<u64>,
    size: (u32, u32),
    tex: egui::TextureHandle,
    used: u64,
}

impl PageCache {
    pub fn begin(&mut self, revision: u64) {
        self.tick += 1;
        (self.drawn, self.pending) = (false, false);
        if self.seen.is_none_or(|(r, _)| r != revision) {
            self.seen = Some((revision, Instant::now()));
        }
    }

    /// End a frame: true when some are still to be drawn.
    pub fn end(&mut self) -> bool {
        let tick = self.tick;
        self.map.retain(|_, e| tick.saturating_sub(e.used) < 600);
        self.pending
    }
}

/// Draw the thumbnail of page `i` of `d` (allocating its frame); the page shown has a blue frame.
pub fn show_page(ui: &mut egui::Ui, cache: &mut PageCache, d: &firecraft_engine::DocState, i: usize) {
    let (r, _) = ui.allocate_exact_size(FRAME, Sense::hover());
    let stamp = d.doc.pages.as_deref().and_then(|p| p.list.get(i)).map_or(0, |p| p.stamp);
    let shown = i == d.current_page();
    let known = cache.map.get(&stamp).map(|e| e.revision);
    let stale = match known {
        None => true,
        Some(at) => shown && at != Some(d.revision),
    };
    let settled = cache.seen.is_some_and(|(_, since)| since.elapsed() >= SETTLE) && !ui.input(|i| i.pointer.any_down());
    if stale && known.is_some() && !settled {
        ui.ctx().request_repaint_after(SETTLE);
    } else if stale && cache.drawn {
        cache.pending = true;
    } else if stale {
        cache.drawn = true;
        let view = if shown { None } else { firecraft_io::page_view(&d.doc, i) };
        let doc = view.as_ref().unwrap_or(&d.doc);
        let size = r.size() - vec2(2.0, 2.0);
        let img = page_picture(doc, (size.x as u32, size.y as u32));
        let color = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img.to_rgba_bytes());
        let tex = ui.ctx().load_texture(format!("page_thumb_{}_{stamp}", d.id), color, egui::TextureOptions::LINEAR);
        let entry = PageEntry { revision: shown.then_some(d.revision), size: (doc.width, doc.height), tex, used: cache.tick };
        cache.map.insert(stamp, entry);
    }
    let p = ui.painter();
    let inner = r.shrink(1.0);
    p.rect_filled(inner, 0.0, crate::theme::pal().field);
    if let Some(e) = cache.map.get_mut(&stamp) {
        e.used = cache.tick;
        let (w, h) = (e.size.0.max(1) as f32, e.size.1.max(1) as f32);
        let s = (inner.width() / w).min(inner.height() / h);
        checker(p, Rect::from_center_size(inner.center(), vec2(w * s, h * s)));
        p.image(e.tex.id(), inner, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    }
    let blue = Stroke::new(2.0, crate::theme::select());
    if shown && crate::theme::pal().highlight == blue.color {
        // On a selected row of the same blue: a white line around it.
        p.rect_stroke(r, 0.0, Stroke::new(1.0, crate::theme::pal().highlight_text), StrokeKind::Inside);
        p.rect_stroke(r.shrink(1.0), 0.0, blue, StrokeKind::Inside);
    } else {
        let frame = if shown { blue } else { Stroke::new(1.0, Color32::from_gray(0x69)) };
        p.rect_stroke(r, 0.0, frame, StrokeKind::Inside);
    }
}

/// The page `doc` shows, on its canvas, averaged down to fit `size`.
fn page_picture(doc: &firecraft_doc::Document, size: (u32, u32)) -> RgbaImage {
    let picture = firecraft_doc::Bitmap { x: 0, y: 0, image: doc.render(doc.current_frame) };
    let picture = Element::new(firecraft_doc::ElementKind::Bitmap(picture));
    firecraft_doc::thumbnail(std::slice::from_ref(&picture), None, (doc.width, doc.height), size, &RenderCtx::EMPTY)
}

/// Where the page sits in a thumbnail's picture area (fitted, centred).
fn page_rect(inner: Rect, page: &Page) -> Rect {
    let (w, h) = (page.width.max(1) as f32, page.height.max(1) as f32);
    let s = (inner.width() / w).min(inner.height() / h);
    Rect::from_center_size(inner.center(), vec2(w * s, h * s))
}

fn checker(p: &egui::Painter, r: Rect) {
    const CELL: f32 = 3.0;
    p.rect_filled(r, 0.0, Color32::WHITE);
    let (nx, ny) = ((r.width() / CELL).ceil() as i32, (r.height() / CELL).ceil() as i32);
    for j in 0..ny {
        for i in (j % 2..nx).step_by(2) {
            let min = r.min + vec2(i as f32 * CELL, j as f32 * CELL);
            let cell = Rect::from_min_size(min, vec2(CELL, CELL)).intersect(r);
            p.rect_filled(cell, 0.0, Color32::from_gray(0xCC));
        }
    }
}

fn subject_key(subject: &Subject, page: &Page) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for e in subject.elements {
        firecraft_doc::element_key(e, &page.ctx).hash(&mut h);
        (e.opacity.to_bits(), e.blend.fw_code()).hash(&mut h);
    }
    format!("{:?}", subject.mask).hash(&mut h);
    (page.width, page.height, page.ctx.frame).hash(&mut h);
    h.finish()
}

/// The thumbnail picture (`size` = the picture area in points, one pixel per point).
fn render(subject: &Subject, page: &Page, size: egui::Vec2) -> RgbaImage {
    let size = (size.x.max(1.0) as u32, size.y.max(1.0) as u32);
    firecraft_doc::thumbnail(subject.elements, subject.mask, (page.width, page.height), size, &page.ctx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use firecraft_doc::{Bitmap, ElementKind};
    use firecraft_raster::Rgba;

    fn page() -> Page<'static> {
        Page {
            doc_id: 1,
            revision: 0,
            width: 64,
            height: 42,
            ctx: RenderCtx::EMPTY,
        }
    }

    /// A bitmap of `c` over the page's left half.
    fn left_half(c: Rgba) -> Element {
        Element::new(ElementKind::Bitmap(Bitmap {
            x: 0,
            y: 0,
            image: RgbaImage::new(32, 42, c),
        }))
    }

    #[test]
    fn an_object_shows_at_its_place_on_the_page() {
        let el = [left_half(Rgba::new(200, 0, 0, 255))];
        let img = render(&Subject { elements: &el, mask: None }, &page(), vec2(32.0, 21.0));
        assert_eq!((img.width(), img.height()), (32, 21));
        assert_eq!(img.get(4, 10), Some(Rgba::new(200, 0, 0, 255)));
        assert_eq!(img.get(28, 10).map(|p| p.a), Some(0));
    }

    #[test]
    fn a_hidden_object_still_shows() {
        let mut el = left_half(Rgba::new(0, 0, 200, 255));
        el.visible = false;
        let img = render(&Subject { elements: &[el], mask: None }, &page(), vec2(32.0, 21.0));
        assert_eq!(img.get(4, 10), Some(Rgba::new(0, 0, 200, 255)));
    }

    #[test]
    fn a_mask_is_grey_by_what_it_reveals() {
        // Mid grey reveals half (grayscale mask), so its thumbnail is mid grey; nothing drawn
        // stays clear (black shows from the frame).
        let el = [left_half(Rgba::new(128, 128, 128, 255))];
        let gray = render(
            &Subject { elements: &el, mask: Some(MaskMode::Grayscale) },
            &page(),
            vec2(32.0, 21.0),
        );
        assert_eq!(gray.get(4, 10), Some(Rgba::new(128, 128, 128, 255)));
        assert_eq!(gray.get(28, 10).map(|p| p.a), Some(0));
        // By alpha, an opaque grey reveals all.
        let alpha = render(&Subject { elements: &el, mask: Some(MaskMode::Alpha) }, &page(), vec2(32.0, 21.0));
        assert_eq!(alpha.get(4, 10), Some(Rgba::new(255, 255, 255, 255)));
    }
}
