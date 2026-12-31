//! The Library panel (Assets): the document's symbols. Select one to preview it; double-click
//! the name to rename; drag it onto the canvas (or use the insert button) to place an instance;
//! edit, duplicate or delete it with the buttons below, or change its name and type in Properties.

use egui::{Color32, RichText, Sense, vec2};
use firecraft_doc::SymbolKind;
use instant::Instant;

use crate::icons::{self, Glyph};
use crate::{FireCraftApp, theme};

/// What a Library row carries when dragged onto the canvas.
#[derive(Clone, Copy, Debug)]
pub struct SymbolDrag {
    pub doc: u64,
    pub symbol: u32,
}

#[derive(Clone, Default)]
struct LibraryUi {
    selected: Option<u32>,
    renaming: Option<(u32, String)>,
    /// The symbol picked up with the button still down.
    carrying: Option<u32>,
    preview: Option<Preview>,
}

/// The selected symbol's picture.
#[derive(Clone)]
struct Preview {
    symbol: u32,
    /// The document revision it was last checked at.
    revision: u64,
    /// The newest revision, and since when: a change is drawn once it has settled.
    seen: (u64, Instant),
    /// What it shows; `None` for a symbol too big for a picture.
    shows: Option<(std::sync::Arc<firecraft_doc::Document>, egui::TextureHandle)>,
}

/// A changed symbol's preview is drawn again once the document has stayed the same this long and no
/// button is down: drawn at each step, it made turning an object in a Symbol Editor three to five times slower.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(250);

/// Bring the preview of symbol `id` up to date, if it is time to.
fn refresh_preview(st: &mut LibraryUi, ui: &egui::Ui, d: &firecraft_engine::DocState, id: u32) {
    let mut old = st.preview.take().filter(|p| p.symbol == id);
    if let Some(p) = &mut old {
        if p.seen.0 != d.revision {
            p.seen = (d.revision, Instant::now());
        }
        let settled = p.seen.1.elapsed() >= SETTLE && !ui.input(|i| i.pointer.any_down());
        if p.revision == d.revision || !settled {
            if p.revision != d.revision {
                ui.ctx().request_repaint_after(SETTLE);
            }
            st.preview = old;
            return;
        }
    }
    let shows = d.symbol_picture(id).and_then(|doc| {
        // (The change was to something else, or only to where the symbol is used.)
        if let Some(shown) = old.and_then(|p| p.shows).filter(|s| *s.0 == doc) {
            return Some(shown);
        }
        let img = render_preview(&doc)?;
        let size = [img.width() as usize, img.height() as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, &img.to_rgba_bytes());
        let tex = ui.ctx().load_texture("library_preview", color, egui::TextureOptions::LINEAR);
        Some((std::sync::Arc::new(doc), tex))
    });
    st.preview = Some(Preview { symbol: id, revision: d.revision, seen: (d.revision, Instant::now()), shows });
}

/// The symbol type's icon, drawn (the UI font has no such characters): a diamond for
/// Graphic, a play triangle for Animation, a framed square for Button.
fn kind_icon(ui: &mut egui::Ui, kind: SymbolKind) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), Sense::hover());
    paint_kind(ui.painter(), r.center(), kind, ui.visuals().text_color());
    resp
}

/// [`kind_icon`] about `c`.
fn paint_kind(p: &egui::Painter, c: egui::Pos2, kind: SymbolKind, col: Color32) {
    match kind {
        SymbolKind::Graphic => {
            let pts = vec![
                c + egui::vec2(0.0, -5.0),
                c + egui::vec2(5.0, 0.0),
                c + egui::vec2(0.0, 5.0),
                c + egui::vec2(-5.0, 0.0),
            ];
            p.add(egui::Shape::convex_polygon(pts, col, egui::Stroke::NONE));
        }
        SymbolKind::Animation => {
            let pts = vec![
                c + egui::vec2(-4.0, -5.0),
                c + egui::vec2(5.0, 0.0),
                c + egui::vec2(-4.0, 5.0),
            ];
            p.add(egui::Shape::convex_polygon(pts, col, egui::Stroke::NONE));
        }
        SymbolKind::Button => {
            let sq = egui::Rect::from_center_size(c, egui::vec2(10.0, 10.0));
            p.rect_stroke(sq, 1.0, egui::Stroke::new(1.2, col), egui::StrokeKind::Inside);
            p.rect_filled(sq.shrink(3.0), 0.0, col);
        }
        SymbolKind::Bitmap => {
            // Pixels: a checkered square.
            let at = c - egui::vec2(4.5, 4.5);
            for i in (0..9).step_by(2) {
                let cell = at + egui::vec2((i % 3) as f32, (i / 3) as f32) * 3.0;
                p.rect_filled(egui::Rect::from_min_size(cell, egui::vec2(3.0, 3.0)), 0.0, col);
            }
        }
    }
}

/// How far from the press (in points) a row must be dragged to be picked up. (egui also calls a press
/// held for a while a drag, and a hand is never quite still: neither is meant to move a symbol.)
const PICK_UP: f32 = 8.0;

/// Whether symbol `id` is picked up now, by dragging its `row`: once per press, so Esc lets go of it for
/// good. `carrying` keeps which one it is until the button is up.
fn picked_up(ui: &egui::Ui, row: &egui::Response, id: u32, carrying: &mut Option<u32>) -> bool {
    let far = ui.input(|i| {
        let from = i.pointer.press_origin();
        from.zip(i.pointer.latest_pos()).is_some_and(|(a, b)| a.distance(b) >= PICK_UP)
    });
    let now = carrying.is_none() && far && row.dragged_by(egui::PointerButton::Primary);
    if now {
        *carrying = Some(id);
    }
    now
}

/// The symbol being dragged, shown next to the pointer. (It lands with its middle at the pointer.)
fn paint_carried(ui: &egui::Ui, name: &str, kind: SymbolKind) {
    let Some(at) = ui.ctx().pointer_latest_pos() else { return };
    let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("library_carried")));
    let col = ui.visuals().text_color();
    let text = p.layout_no_wrap(name.to_owned(), egui::TextStyle::Body.resolve(ui.style()), col);
    let r = egui::Rect::from_min_size(at + vec2(12.0, 8.0), text.size() + vec2(28.0, 6.0));
    p.rect_filled(r, 3.0, ui.visuals().window_fill());
    p.rect_stroke(r, 3.0, egui::Stroke::new(1.0, theme::border()), egui::StrokeKind::Inside);
    paint_kind(&p, r.left_center() + vec2(11.0, 0.0), kind, col);
    p.galley(r.min + vec2(22.0, 3.0), text, col);
}

/// What a Bitmap symbol is for.
pub(crate) fn bitmap_symbol_hint() -> &'static str {
    tl!("You can paint, erase, fill, and select pixels on its instances on the canvas, at the symbol's resolution. The symbol keeps its own objects as they are, and what you paint on a layer above them.")
}

/// A symbol's row: selected at the press, renamed by a double-click, dragged onto the canvas.
fn symbol_row(ui: &mut egui::Ui, st: &mut LibraryUi, doc_id: u64, id: u32, name: &str, kind: SymbolKind) {
    let row = ui
        .horizontal(|ui| {
            kind_icon(ui, kind).on_hover_text(crate::i18n::tr_any(kind.label()));
            if st.selected == Some(id) {
                theme::current_label(ui, name, Sense::hover());
            } else {
                ui.add(egui::Label::new(RichText::new(name)).selectable(false));
            }
            ui.add_space(ui.available_width());
        })
        .response;
    let click = ui.interact(
        row.rect,
        egui::Id::unique(("library_click", doc_id, id)),
        Sense::click_and_drag(),
    );
    if picked_up(ui, &click, id, &mut st.carrying) {
        egui::DragAndDrop::set_payload(ui.ctx(), SymbolDrag { doc: doc_id, symbol: id });
    }
    if st.carrying == Some(id) && egui::DragAndDrop::has_payload_of_type::<SymbolDrag>(ui.ctx()) {
        paint_carried(ui, name, kind);
    }
    let click = click.on_hover_text(tl!("Drag onto the canvas to place an instance; double-click to rename"));
    // (At the press, however long it is held then.)
    if click.is_pointer_button_down_on() || click.clicked() {
        st.selected = Some(id);
    }
    if click.double_clicked() {
        st.renaming = Some((id, name.to_owned()));
    }
}

pub fn panel(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    // In a Symbol Editor the Library is still the document's (the editor holds a copy of its
    // symbols only so nested instances render).
    let active = app
        .session
        .active_doc()
        .and_then(|d| d.symbol_link)
        .and_then(|l| app.session.docs.iter().position(|d| d.id == l.parent))
        .unwrap_or(app.session.active);
    let Some(d) = app.session.docs.get(active) else {
        ui.weak(tl!("No document"));
        return;
    };
    let state_id = egui::Id::unique(("library_ui", d.id));
    let mut st: LibraryUi = ui.ctx().data(|m| m.get_temp(state_id)).unwrap_or_default();
    let doc_id = d.id;
    let symbols: Vec<(u32, String, SymbolKind)> = d
        .doc
        .symbols
        .iter()
        .map(|s| (s.id, s.name.clone(), s.kind))
        .collect();
    let nines: Vec<u32> = d
        .doc
        .symbols
        .iter()
        .filter(|s| s.nine.is_some())
        .map(|s| s.id)
        .collect();
    if st.selected.is_some_and(|id| !symbols.iter().any(|s| s.0 == id)) {
        st.selected = None;
    }
    // Preview of the selected symbol.
    let preview_size = vec2(ui.available_width().min(220.0), 90.0);
    let (rect, _) = ui.allocate_exact_size(preview_size, Sense::hover());
    ui.painter().rect_filled(rect, 0.0, Color32::WHITE);
    ui.painter().rect_stroke(
        rect,
        0.0,
        egui::Stroke::new(1.0, theme::border()),
        egui::StrokeKind::Inside,
    );
    if let Some(id) = st.selected {
        refresh_preview(&mut st, ui, d, id);
        if let Some((_, tex)) = st.preview.as_ref().and_then(|p| p.shows.as_ref()) {
            let s = tex.size_vec2();
            let scale = ((rect.width() - 8.0) / s.x)
                .min((rect.height() - 8.0) / s.y)
                .min(1.0);
            let r = egui::Rect::from_center_size(rect.center(), s * scale);
            ui.painter().image(
                tex.id(),
                r,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    }
    ui.label(crate::i18n::trn(symbols.len() as u64, "{n} item", "{n} items"));
    let mut rename: Option<(u32, String)> = None;
    let mut edit: Option<u32> = None;
    if !ui.input(|i| i.pointer.primary_down()) {
        st.carrying = None;
    }
    for (id, name, kind) in &symbols {
        if st.renaming.as_ref().is_some_and(|(r, _)| r == id) {
            ui.horizontal(|ui| {
                kind_icon(ui, *kind);
                if let Some((_, text)) = st.renaming.as_mut() {
                    let r = ui.add(egui::TextEdit::singleline(text).desired_width(140.0));
                    if !r.has_focus() && !r.lost_focus() {
                        r.request_focus();
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        st.renaming = None;
                    } else if r.lost_focus() {
                        rename = Some((*id, text.clone()));
                        st.renaming = None;
                    }
                }
            });
            continue;
        }
        symbol_row(ui, &mut st, doc_id, *id, name, *kind);
    }
    if symbols.is_empty() {
        ui.weak(tl!("No symbols. Select objects and press F8 (Modify > Symbol > Convert to Symbol)."));
    }
    ui.separator();
    let sel = st.selected;
    let mut insert = false;
    let mut duplicate = false;
    let mut properties = false;
    let mut delete = false;
    let mut nine: Option<bool> = None;
    let mut bitmap: Option<bool> = None;
    if let Some(id) = sel {
        let mut on = nines.contains(&id);
        let kind = symbols.iter().find(|s| s.0 == id).map(|s| s.2);
        if matches!(kind, Some(SymbolKind::Graphic | SymbolKind::Bitmap)) {
            let mut paintable = kind == Some(SymbolKind::Bitmap);
            let check = egui::Checkbox::new(&mut paintable, tl!("Bitmap symbol"));
            if ui.add(check).on_hover_text(bitmap_symbol_hint()).changed() {
                bitmap = Some(paintable);
            }
        }
        if ui
            .checkbox(&mut on, tl!("9-slice scaling guides"))
            .on_hover_text(tl!("Scaled instances keep their corners' size (Fireworks CS); move the guides in the Symbol Editor. Fireworks MX ignores them."))
            .changed()
        {
            nine = Some(on);
        }
    }
    ui.horizontal_wrapped(|ui| {
        insert = icons::glyph_button(ui, Glyph::Plus, 16.0, sel.is_some())
            .on_hover_text(tl!("Place an instance in the middle of the canvas"))
            .clicked();
        if icons::glyph_button(ui, Glyph::Pencil, 16.0, sel.is_some())
            .on_hover_text(tl!("Edit Symbol"))
            .clicked()
        {
            edit = sel;
        }
        duplicate = ui
            .add_enabled(sel.is_some(), egui::Button::new(tl!("Duplicate")).small())
            .clicked();
        delete = icons::glyph_button(ui, Glyph::Trash, 16.0, sel.is_some())
            .on_hover_text(tl!("Delete the symbol and its instances"))
            .clicked();
        properties = ui
            .add_enabled(sel.is_some(), egui::Button::new(tl!("Properties...")).small())
            .on_hover_text(tl!("The symbol's name and type"))
            .clicked();
    });
    ui.ctx().data_mut(|m| m.insert_temp(state_id, st.clone()));
    let Some(d) = app.session.docs.get_mut(active) else {
        return;
    };
    if let Some((id, name)) = rename {
        d.rename_symbol(id, &name);
    }
    if let Some(id) = sel {
        if insert {
            let (w, h) = (d.doc.width as f64, d.doc.height as f64);
            d.insert_instance(id, w / 2.0, h / 2.0);
        }
        if duplicate && let Some(new) = d.duplicate_symbol(id) {
            st.selected = Some(new);
            ui.ctx().data_mut(|m| m.insert_temp(state_id, st));
        }
        if properties {
            app.dialogs.symbol_properties = crate::dialogs::SymbolProperties::of(d, id);
        }
        if delete {
            d.delete_symbol(id);
        }
        if let Some(on) = nine {
            d.set_symbol_nine(id, on);
        }
        if let Some(on) = bitmap {
            d.set_symbol_kind(id, if on { SymbolKind::Bitmap } else { SymbolKind::Graphic });
        }
    }
    if let Some(id) = edit {
        app.session.edit_symbol(active, id);
    }
}

/// The first frame of a symbol's document ([`firecraft_engine::DocState::symbol_picture`]), at most 200 px across. `None`: nothing to show (a texture without pixels
/// ends the program: a symbol too big for a picture did so until 2026-12-31).
fn render_preview(doc: &firecraft_doc::Document) -> Option<firecraft_raster::RgbaImage> {
    let doc = firecraft_doc::Document { canvas: Some(firecraft_raster::Rgba::WHITE), ..doc.clone() };
    let img = doc.render(0);
    if img.width() == 0 || img.height() == 0 {
        return None;
    }
    let scale = (200.0 / img.width().max(img.height()) as f64).min(1.0);
    if scale >= 1.0 {
        return Some(img);
    }
    let m = firecraft_raster::transform::Affine {
        a: scale,
        d: scale,
        ..firecraft_raster::transform::Affine::IDENTITY
    };
    firecraft_raster::transform::transform_image(&img, 0, 0, &m).map(|(i, _, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, Pos2, pos2};

    /// Every symbol gets a preview the graphics card takes: one warped to an enormous size ended the program.
    #[test]
    fn a_preview_has_pixels_and_fits() {
        use firecraft_doc::{Bitmap, Element, ElementKind, SymbolKind};
        use firecraft_raster::{Rgba, RgbaImage, transform::Affine};
        for scale in [1.0, 300.0] {
            let mut d = firecraft_engine::DocState::new(firecraft_doc::Document::new(300, 300, 72.0, Some(Rgba::WHITE)));
            let image = RgbaImage::new(300, 300, Rgba::new(200, 0, 0, 255));
            d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x: 0, y: 0, image })), "Add");
            d.selection = vec![firecraft_engine::ElementRef::new(0, 0)];
            d.convert_to_symbol("In", SymbolKind::Graphic).expect("a symbol");
            let r = d.selection[0];
            let e = d.element(r).cloned().expect("it");
            d.transform_from(&[(r, e)], &Affine { a: scale, d: scale, ..Affine::IDENTITY }, "Scale");
            let id = d.convert_to_symbol("Out", SymbolKind::Graphic).expect("a symbol");
            let p = render_preview(&d.symbol_picture(id).expect("it")).expect("a preview");
            assert!((1..=201).contains(&p.width()) && (1..=201).contains(&p.height()), "{}x{}", p.width(), p.height());
            assert!(p.pixels().iter().any(|p| p.r > 150 && p.g < 100), "the red shows at {scale}");
        }
    }

    /// The preview waits for a change to settle, and stays as it is when the symbol looks the same.
    #[test]
    fn a_preview_is_drawn_once_a_change_has_settled() {
        use firecraft_doc::{Bitmap, Element, ElementKind, SymbolKind};
        use firecraft_raster::{Rgba, RgbaImage, transform::Affine};
        let mut d = firecraft_engine::DocState::new(firecraft_doc::Document::new(100, 100, 72.0, Some(Rgba::WHITE)));
        let image = RgbaImage::new(30, 20, Rgba::new(200, 0, 0, 255));
        d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x: 0, y: 0, image })), "Add");
        d.selection = vec![firecraft_engine::ElementRef::new(0, 0)];
        let inner = d.convert_to_symbol("In", SymbolKind::Graphic).expect("a symbol");
        let outer = d.convert_to_symbol("Out", SymbolKind::Graphic).expect("a symbol");
        let ctx = egui::Context::default();
        let mut st = LibraryUi::default();
        let mut look = |d: &firecraft_engine::DocState, id: u32, wait: bool| {
            if let Some(p) = st.preview.as_mut().filter(|_| wait) {
                p.seen = (d.revision, Instant::now().checked_sub(SETTLE).expect("later than that"));
            }
            ctx.run_ui(egui::RawInput::default(), |ui| refresh_preview(&mut st, ui, d, id)).textures_delta.clear();
            st.preview.as_ref().and_then(|p| p.shows.as_ref()).map(|s| s.1.id()).expect("a picture")
        };
        let first = look(&d, outer, false);
        // Turn the inner symbol in the outer one.
        let turn = |d: &mut firecraft_engine::DocState| {
            let symbols = std::sync::Arc::make_mut(&mut d.doc.symbols);
            let sym = symbols.iter_mut().find(|s| s.id == outer).expect("it");
            if let Some(ElementKind::Instance { matrix, .. }) = sym.layers.iter_mut().flat_map(|l| l.cells.iter_mut().flatten()).map(|e| &mut e.kind).next() {
                *matrix = matrix.then(&Affine { a: 0.0, b: 1.0, c: -1.0, d: 0.0, ..Affine::IDENTITY });
            }
            d.revision += 1;
        };
        turn(&mut d);
        assert_eq!(look(&d, outer, false), first, "not at each step");
        let turned = look(&d, outer, true);
        assert_ne!(turned, first, "drawn once settled");
        // Another symbol: at once. What it doesn't contain changes nothing in it.
        let other = look(&d, inner, false);
        assert_ne!(other, turned);
        turn(&mut d);
        assert_eq!(look(&d, inner, true), other, "looks the same");
    }

    /// Which frame (counted from the press) picks the row up, with the pointer at `at` in each, 0.5 s apart.
    fn frames_picking_up(at: &[Pos2]) -> Vec<usize> {
        let ctx = egui::Context::default();
        let mut carrying = None;
        let mut out = Vec::new();
        let press = |pos| Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Default::default() };
        // (Two frames before the press, for egui to know the row.)
        for k in 0..at.len() + 2 {
            let pos = at[k.saturating_sub(2)];
            let mut events = vec![Event::PointerMoved(pos)];
            if k == 2 {
                events.push(press(pos));
            }
            let input = egui::RawInput { events, time: Some(k as f64 * 0.5), ..Default::default() };
            let mut shown = ctx.run_ui(input, |ui| {
                let rect = egui::Rect::from_min_size(pos2(10.0, 10.0), vec2(200.0, 16.0));
                let row = ui.interact(rect, egui::Id::unique("row"), Sense::click_and_drag());
                if picked_up(ui, &row, 5, &mut carrying) {
                    out.push(k - 2);
                }
            });
            shown.textures_delta.clear();
        }
        assert_eq!(carrying, (!out.is_empty()).then_some(5));
        out
    }

    #[test]
    fn a_symbol_is_only_picked_up_by_dragging_it() {
        let p = |x: f32| pos2(50.0 + x, 18.0);
        assert!(frames_picking_up(&[p(0.0); 8]).is_empty(), "held still for long");
        assert!(frames_picking_up(&[p(0.0), p(3.0), p(-4.0), p(6.0), p(2.0)]).is_empty(), "an unsteady hand");
        assert_eq!(frames_picking_up(&[p(0.0), p(4.0), p(20.0), p(60.0), p(0.0), p(80.0)]), [2], "once");
    }
}
