//! The right-hand panel dock: Optimize, Layers, Pages, Frames, and History, Assets, Parameters.

use egui::{Color32, Rect, RichText, Sense, Stroke, vec2};
use firecraft_doc::{Element, ElementKind, Item, MaskMode, Sublayer};
use firecraft_engine::{DocState, Dragged as Moved, ElementRef, Spot, find_item, items_in};

use crate::icons::{self, Glyph};
use crate::thumbs::{self, Subject, Which};
use crate::{FireCraftApp, theme};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Optimize,
    Layers,
    Frames,
    Assets,
    /// FireCraft's, where Fireworks MX had Answers (help from a web service long gone).
    Parameters,
}

/// Each group's key in the preferences (`Prefs::dock_open`).
const GROUP_KEYS: [(Group, &str); 5] = [
    (Group::Optimize, "optimize"),
    (Group::Layers, "layers"),
    (Group::Frames, "frames"),
    (Group::Assets, "assets"),
    (Group::Parameters, "parameters"),
];

fn group_open(ui: &egui::Ui, g: Group, default: bool) -> bool {
    ui.ctx()
        .data(|d| d.get_temp(egui::Id::unique(("dock_open", g as u8))))
        .unwrap_or(default)
}

/// Open the Parameters panel (when a setting first becomes a parameter, so it is seen).
pub(crate) fn show_parameters(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(("dock_open", Group::Parameters as u8)), true));
}

fn set_group_open(ui: &egui::Ui, g: Group, v: bool) {
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::unique(("dock_open", g as u8)), v));
}

/// A dock group: its title bar (click to open or close) and, when open, `body`. With `menu`,
/// the title bar has an options-menu button (Fireworks MX's panel menus); its response is
/// returned for the caller to attach the menu to.
fn group(
    ui: &mut egui::Ui,
    g: Group,
    title: &str,
    default: bool,
    menu: bool,
    body: impl FnOnce(&mut egui::Ui),
) -> Option<egui::Response> {
    let mut open = group_open(ui, g, default);
    let p = theme::pal();
    let mut menu_button = None;
    // Modern: each group is a rounded card, the title on it. The dock's own width, whatever a
    // group above did (one too wide for the dock, a long name, made the cards below it wider
    // and cut off at the dock's edge).
    let w = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(egui::Id::unique("dock_width")))
        .unwrap_or_else(|| ui.available_width());
    ui.allocate_ui(vec2(w, 0.0), |ui| {
        ui.set_max_width(w);
        theme::card(ui, p.panel, p.panel_bottom, 6, |ui| {
            let header = theme::group_header(ui, title, &mut open);
            if menu {
                let rect = theme::group_menu_rect(header.rect);
                let resp = ui
                    .interact(rect, egui::Id::unique(("group_menu", g as u8)), Sense::click())
                    .on_hover_text(tl!("Options menu"));
                let name = crate::i18n::trf("{panel} Options", &[("panel", title)]);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                if resp.hovered() {
                    ui.painter().rect_filled(rect.expand(1.0), 2.0, p.button_active.gamma_multiply(0.6));
                }
                icons::paint_glyph(ui.painter(), rect.shrink(2.0), Glyph::Options, p.header_ink);
                menu_button = Some(resp);
            }
            if open {
                egui::Frame::new()
                    .fill(if p.modern { Color32::TRANSPARENT } else { p.panel })
                    .inner_margin(egui::Margin::same(3))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        body(ui);
                    });
            }
        });
    });
    set_group_open(ui, g, open);
    ui.add_space(if p.modern { 10.0 } else { 2.0 });
    menu_button
}

pub fn dock(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    // The panels are laid out in a child area that never reports more than the dock's width:
    // egui keeps a resizable panel as wide as its contents, and at fractional scales (UI Scale
    // 140-150%) a full-width row rounds up by part of a pixel, so the dock grew a little on
    // every repaint. Anything wider is clipped instead.
    let rect = ui.available_rect_before_wrap();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(*ui.layout()));
    child.shrink_clip_rect(rect);
    dock_contents(app, &mut child);
    ui.allocate_rect(rect, egui::Sense::hover());
}

fn dock_contents(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    // Groups start as the preferences say (as the user left them, as Fireworks MX keeps its
    // panels), and what the user opens or closes goes back into them.
    let pref_open = |app: &FireCraftApp, g: Group| {
        GROUP_KEYS
            .iter()
            .find(|(x, _)| *x == g)
            .is_some_and(|(_, k)| app.prefs.dock_open.iter().any(|o| o == k))
    };
    let start = GROUP_KEYS.map(|(g, _)| pref_open(app, g));
    let default = |g: Group| {
        GROUP_KEYS
            .iter()
            .position(|(x, _)| *x == g)
            .and_then(|i| start.get(i).copied())
            .unwrap_or(false)
    };
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let w = ui.available_width();
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("dock_width"), w));
            if theme::pal().modern {
                // The cards' shadows reach into the dock's 6 px margins.
                let clip = ui.clip_rect().expand2(vec2(6.0, 0.0));
                ui.set_clip_rect(clip);
            }
            // Fireworks MX groups the Align panel with Optimize as a second tab.
            group(ui, Group::Optimize, tl!("Optimize and Align"), default(Group::Optimize), false, |ui| optimize_align(app, ui));
            if let Some(resp) = group(ui, Group::Layers, tl!("Layers"), default(Group::Layers), true, |ui| layers(app, ui)) {
                egui::Popup::menu(&resp)
                    .style(theme::menu_popup_style())
                    .show(|ui| crate::menus::layers_options(app, ui));
            }
            group(ui, Group::Frames, tl!("Pages, Frames, and History"), default(Group::Frames), false, |ui| {
                frames_history(app, ui)
            });
            group(ui, Group::Assets, tl!("Assets (Library)"), default(Group::Assets), false, |ui| {
                crate::library::panel(app, ui)
            });
            group(ui, Group::Parameters, tl!("Parameters"), default(Group::Parameters), false, |ui| {
                crate::params_ui::panel(app, ui)
            });
        });
    let open: Vec<String> = GROUP_KEYS
        .iter()
        .zip(start)
        .filter(|((g, _), was)| group_open(ui, *g, *was))
        .map(|((_, k), _)| (*k).to_owned())
        .collect();
    if open != app.prefs.dock_open {
        app.prefs.dock_open = open;
    }
}

/// Layers panel state between frames (kept in egui's temporary data).
#[derive(Clone, Default)]
struct LayersUi {
    /// Renaming a layer (object `None`) or an object, and the name being typed.
    renaming: Option<Rename>,
    /// Masked objects and groups shown open, listing the objects inside them.
    open: std::collections::HashSet<ElementRef>,
    /// Masks of masks whose content group row is open (keyed by the mask).
    open_content: std::collections::HashSet<ElementRef>,
    /// The rows' thumbnails.
    thumbs: thumbs::Cache,
    /// A row being dragged.
    dragging: Option<Dragged>,
    /// Each row's height when it was last laid out, for the rows out of view, and what the
    /// heights were measured at (points per pixel, a line of text): other sizes measure again.
    heights: std::collections::HashMap<Row, f32>,
    heights_at: (f32, f32),
}

/// What is being renamed, and the name being typed.
type Rename = (Row, String);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dragged {
    Layer(usize),
    /// The selected objects, or a sublayer.
    Item(Moved),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Row {
    Layer(usize),
    /// A sublayer of a layer, by its id.
    Sublayer(usize, u32),
    /// An object's row: top-level, or inside a group or a mask.
    Object(ElementRef),
}

/// Where a drag would drop, and the y of the insertion line: objects into a list inside an object
/// (layer, the object, index), objects or a sublayer somewhere in a layer (and how deep), or a
/// layer to a slot (bottom first). `Into`: a layer or sublayer into the row framed.
enum Drop {
    Inside(usize, ElementRef, usize, f32),
    Item(Spot, usize, f32),
    Into(Spot, Rect),
    Layer(usize, f32),
}

/// The top of what layer `li` or its sublayer holds.
fn top_spot(d: &DocState, li: usize, sublayer: Option<u32>) -> Option<Spot> {
    let tree = d.doc.layers.get(li)?.tree(d.doc.current_frame);
    Some(Spot { layer: li, sublayer, at: items_in(&tree, sublayer)?.len() })
}

/// Where an object or sublayer `dragged` over row `row` (at `rect`) would go.
fn item_target(d: &DocState, (rect, row): (Rect, Row), dragged: Moved, y: f32) -> Option<Drop> {
    let upper = y < rect.center().y;
    let frame = d.doc.current_frame;
    // Rows list the top of a stack first: the upper half drops above (after) it.
    let beside = |li: usize, above: bool, is: &dyn Fn(&Item) -> bool| {
        let layer = d.doc.layers.get(li)?;
        let (sublayer, i) = find_item(&layer.tree(frame), is)?;
        let depth = sublayer.and_then(|id| layer.sublayers.as_ref()?.chain(id)).map_or(0, |c| c.len());
        let spot = Spot { layer: li, sublayer, at: if above { i + 1 } else { i } };
        Some(Drop::Item(spot, depth, if above { rect.top() } else { rect.bottom() }))
    };
    let target = match row {
        Row::Object(r) => match r.parent() {
            // (A group or mask holds objects, not sublayers.)
            Some(p) if dragged == Moved::Selection && d.selection_fits_layer(r.layer) => Some(Drop::Inside(
                r.layer,
                p,
                if upper { r.position() + 1 } else { r.position() },
                if upper { rect.top() } else { rect.bottom() },
            )),
            Some(_) => None,
            None => beside(r.layer, upper, &|i| *i == Item::Object(r.index)),
        },
        Row::Sublayer(li, id) => {
            let layer = d.doc.layers.get(li)?;
            let sub = layer.sublayer(id)?;
            let tree = layer.tree(frame);
            let inside = items_in(&tree, Some(id))?;
            let is = |i: &Item| matches!(i, Item::Sublayer(s, _) if *s == id);
            // The row's top edge drops above it, the middle into it, at the top; the bottom edge
            // below it, unless what it holds is listed there.
            let edge = rect.height() / 4.0;
            if y < rect.top() + edge {
                beside(li, true, &is)
            } else if y > rect.bottom() - edge && (!sub.disclosed || inside.is_empty()) {
                beside(li, false, &is)
            } else if dragged != Moved::Selection {
                Some(Drop::Into(top_spot(d, li, Some(id))?, rect))
            } else {
                let depth = layer.sublayers.as_ref()?.chain(id)?.len();
                Some(Drop::Item(Spot { layer: li, sublayer: Some(id), at: inside.len() }, depth, rect.bottom()))
            }
        }
        // A sublayer dropped on the edge of a layer's row becomes a layer there: above it, or
        // below it unless what it holds is listed there (below the Web Layer: the top one).
        Row::Layer(li) if dragged != Moved::Selection => {
            let layer = d.doc.layers.get(li)?;
            let edge = rect.height() / 4.0;
            let closed = !layer.disclosed || layer.tree(frame).is_empty();
            if !layer.is_ordinary() {
                // (A Painting layer, always under the Web Layer, lists what is on it below its row.)
                let below = li.checked_sub(1).and_then(|i| d.doc.layers.get(i)).is_none_or(|l| l.is_ordinary());
                (below && (layer.web || closed)).then_some(Drop::Layer(li, rect.bottom()))
            } else if y > rect.bottom() - edge && closed {
                Some(Drop::Layer(li, rect.bottom()))
            } else if y < rect.top() + edge {
                Some(Drop::Layer(li + 1, rect.top()))
            } else {
                Some(Drop::Into(top_spot(d, li, None)?, rect))
            }
        }
        Row::Layer(li) => Some(Drop::Item(top_spot(d, li, None)?, 0, rect.bottom())),
    }?;
    // Ordinary objects never go on the Web Layer, nor web objects off it, nor a sublayer into
    // itself: no line there.
    match &target {
        Drop::Item(spot, ..) | Drop::Into(spot, _) if !d.can_move_to(dragged, *spot) => None,
        _ => Some(target),
    }
}

/// The rows as drop places: the space between two rows is shared between them, so that a drop there
/// counts, and the line above one row is the line below the row over it.
fn touching(rows: &[(Rect, Row)]) -> Vec<(Rect, Row)> {
    let mut out = rows.to_vec();
    for i in 1..out.len() {
        if let Some([(a, _), (b, _)]) = out.get_mut(i - 1..=i) {
            let middle = (a.bottom() + b.top()) / 2.0;
            (a.max.y, b.min.y) = (middle, middle);
        }
    }
    out
}

fn drop_target(
    d: &firecraft_engine::DocState,
    rows: &[(Rect, Row)],
    dragged: Dragged,
    y: f32,
) -> Option<Drop> {
    // A sublayer just below the list becomes the bottom layer.
    if let (Dragged::Item(Moved::Sublayer(..)), Some((last, _))) = (dragged, rows.last())
        && (last.bottom()..last.bottom() + last.height()).contains(&y)
    {
        return Some(Drop::Layer(0, last.bottom()));
    }
    let rows = touching(rows);
    let (rect, row) = rows.iter().find(|(r, _)| y >= r.top() && y < r.bottom()).copied()?;
    match dragged {
        Dragged::Item(what) => item_target(d, (rect, row), what, y),
        Dragged::Layer(from) => {
            // On the middle of another layer's or a sublayer's row: into it.
            let into = match row {
                Row::Layer(li) => Some((li, None)),
                Row::Sublayer(li, id) => Some((li, Some(id))),
                Row::Object(_) => None,
            };
            if let Some((li, id)) = into
                && (y - rect.center().y).abs() < rect.height() / 4.0
                && let Some(spot) = top_spot(d, li, id)
                && d.can_move_to(Moved::Layer(from), spot)
            {
                return Some(Drop::Into(spot, rect));
            }
            // The layer's whole block (its row and its objects' rows).
            let layer_of = |r: &Row| match r {
                Row::Layer(li) | Row::Sublayer(li, _) => *li,
                Row::Object(o) => o.layer,
            };
            let li = layer_of(&row);
            let block = rows
                .iter()
                .filter(|(_, r)| layer_of(r) == li)
                .map(|(r, _)| *r)
                .reduce(|a, b| a.union(b))?;
            let above = y < block.center().y;
            Some(Drop::Layer(
                if above { li + 1 } else { li },
                if above { block.top() } else { block.bottom() },
            ))
        }
    }
}

/// A name being edited: Enter or clicking elsewhere keeps it, Escape cancels.
fn name_edit(ui: &mut egui::Ui, st: &mut LayersUi, rename: &mut Option<Rename>) {
    let Some((row, text)) = st.renaming.as_mut() else {
        return;
    };
    let r = ui.add(egui::TextEdit::singleline(text).desired_width(110.0));
    if !r.has_focus() && !r.lost_focus() {
        r.request_focus();
    }
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        st.renaming = None;
    } else if r.lost_focus() {
        *rename = Some((*row, text.clone()));
        st.renaming = None;
    }
}

/// The tint of a row whose objects inside hold the selection (FireCraft; FirePixel's group
/// tree marks such rows the same way).
const HOLDS_SELECTION: Color32 = Color32::from_rgb(0x99, 0x77, 0xFF);

/// The same for a group (mint, told apart from a mask's purple; the user's choice), also with
/// white text.
const GROUP_HOLDS_SELECTION: Color32 = Color32::from_rgb(0x66, 0xEE, 0xBB);

/// A row's band and text colours: the highlight (Classic: blue and white) when selected; while it holds the
/// selection, purple for a mask or masked object, mint for a group, both with white text.
fn row_colors(selected: bool, holds: bool, group: bool) -> Option<(Color32, Color32)> {
    match (selected, holds, group) {
        (true, ..) => Some((theme::pal().highlight, theme::pal().highlight_text)),
        (false, true, true) => Some((GROUP_HOLDS_SELECTION, Color32::WHITE)),
        (false, true, false) => Some((HOLDS_SELECTION, Color32::WHITE)),
        _ => None,
    }
}

/// The frame of a selected mask's thumbnail (Fireworks CS).
pub(crate) const MASK_EDIT_GREEN: Color32 = Color32::from_rgb(0x66, 0xFF, 0x00);

/// Width of an object row's open/close arrow, and the indent per level inside groups and masks.
const ARROW_W: f32 = 12.0;
const LEVEL_INDENT: f32 = 12.0;

/// Where the objects' names and thumbnails start, after the eye and lock columns.
const NAMES_AT: f32 = 56.0;

/// What the object rows asked for, applied once the list is drawn.
#[derive(Default)]
struct RowActions {
    select: Option<ElementRef>,
    /// A masked object whose link to its mask toggles (the chain).
    toggle_link: Option<ElementRef>,
    /// A content group row to open or close (keyed by its mask).
    toggle_content: Option<ElementRef>,
    /// Several objects to select at once (a content group row).
    select_many: Option<Vec<ElementRef>>,
    /// Disable or enable a masked object's mask.
    mask_enabled: Option<(ElementRef, bool)>,
    /// Ask how to delete a masked object's mask.
    delete_mask: Option<ElementRef>,
    /// Invert a masked object's mask.
    invert_mask: Option<ElementRef>,
    toggle_vis: Option<ElementRef>,
    toggle_lock: Option<ElementRef>,
    toggle_open: Option<ElementRef>,
    /// A drag started on this top-level object's row.
    drag: Option<ElementRef>,
    /// Sublayers (layer, id) to make current, show or hide, lock or unlock, open or close, drag.
    sub_current: Option<(usize, u32)>,
    sub_vis: Option<(usize, u32)>,
    sub_lock: Option<(usize, u32)>,
    sub_open: Option<(usize, u32)>,
    sub_drag: Option<(usize, u32)>,
    rename: Option<Rename>,
}

/// Whether the object opens in the Layers panel to list what is inside it: a group's members,
/// a masked object's mask and content (FireCraft; Fireworks lists only top-level objects).
fn expandable(el: &Element) -> bool {
    match &el.kind {
        ElementKind::Group(c) => !c.is_empty(),
        ElementKind::Masked { .. } => true,
        _ => false,
    }
}

/// An object row's name, as Fireworks CS shows it: a masked object is named after its content
/// (the mask thumbnail beside it shows it is masked), and an unnamed group, or a mask over
/// several objects, by its number of objects.
fn row_label(el: &Element) -> String {
    let group = |n: usize| crate::i18n::trn(n as u64, "Group: {n} object", "Group: {n} objects");
    match (&el.name, &el.kind) {
        (None, ElementKind::Masked { content, .. }) => match content.as_slice() {
            [one] => row_label(one),
            many => group(many.len()),
        },
        (None, ElementKind::Group(_)) if firecraft_doc::auto_shape::name(el).is_some() => crate::inspector::shape_label(el),
        (None, ElementKind::Group(c)) => group(c.len()),
        // The kind's name in the interface language; a name, a text's own words or a symbol's
        // name as they are.
        (None, ElementKind::Bitmap(_) | ElementKind::Path(_)) => crate::i18n::tr_any(&el.label()).to_owned(),
        _ => el.label(),
    }
}

/// Whether `inner` is an object somewhere inside `outer`.
fn is_inside(inner: ElementRef, outer: ElementRef) -> bool {
    let mut p = inner.parent();
    while let Some(x) = p {
        if x == outer {
            return true;
        }
        p = x.parent();
    }
    false
}

/// The kind of mask, as Fireworks CS's Property inspector names it.
fn mask_kind(mask: &Element, mode: MaskMode) -> &'static str {
    match (&mask.kind, mode) {
        (ElementKind::Bitmap(_), _) => tl!("Bitmap mask"),
        (_, MaskMode::PathOutline) => tl!("Vector mask (path outline)"),
        _ => tl!("Vector mask"),
    }
}

/// The arrow that opens and closes a row (a layer's, sublayer's, group's...) called `name`, in a
/// space of `size`, and that space.
fn open_arrow(ui: &mut egui::Ui, size: egui::Vec2, open: bool, name: &str) -> (Rect, egui::Response) {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    let g = if open { Glyph::TriangleDown } else { Glyph::TriangleRight };
    let c = if resp.hovered() { theme::select() } else { theme::pal().text_weak };
    icons::paint_glyph(ui.painter(), Rect::from_center_size(r.center(), vec2(ARROW_W, ARROW_W)), g, c);
    let label = if open {
        crate::i18n::trf("Close {name}", &[("name", name)])
    } else {
        crate::i18n::trf("Open {name}", &[("name", name)])
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    (r, resp)
}

/// The object's eye and lock (Fireworks CS), in the layer's eye and lock columns; returns the
/// columns' rectangle.
fn eye_and_lock(ui: &mut egui::Ui, r: ElementRef, el: &Element, edited: bool, out: &mut RowActions) -> Rect {
    ui.horizontal(|ui| {
        ui.add_space(14.0 + ui.spacing().item_spacing.x);
        let eye = icons::glyph_toggle(ui, Glyph::Eye, 16.0, el.own_visible());
        if eye.on_hover_text(tl!("Show/Hide Object")).clicked() {
            out.toggle_vis = Some(r);
        }
        let lock = icons::glyph_toggle(ui, Glyph::Lock, 14.0, el.own_locked());
        if !el.own_locked() {
            // The bitmap the pixel selection applies to shows a pencil in this column, as in
            // Fireworks MX.
            if edited {
                icons::paint_glyph(ui.painter(), lock.rect.shrink(2.0), Glyph::Pencil, theme::pal().glyph);
            }
        }
        if lock.on_hover_text(tl!("Lock/Unlock Object")).clicked() {
            out.toggle_lock = Some(r);
        }
    })
    .response
    .rect
}

/// An object's row and, when it is open, the rows of what is inside it: a masked object's
/// mask, then its content; a group's members (top first). `depth` counts the levels inside
/// top-level objects; `locked_above` is set inside a locked object, whose members can't be
/// selected either.
#[allow(clippy::too_many_arguments)]
fn object_rows(
    ui: &mut egui::Ui,
    st: &mut LayersUi,
    d: &DocState,
    page: &thumbs::Page,
    r: ElementRef,
    el: &Element,
    depth: usize,
    locked_above: bool,
    out: &mut RowActions,
    rows: &mut Vec<(Rect, Row)>,
) {
    lazy_row(ui, st, rows, Row::Object(r), |ui, st, rows| {
        object_row(ui, st, d, page, r, el, depth, locked_above, out, rows);
    });
    if !(expandable(el) && st.open.contains(&r)) {
        return;
    }
    let mask_ref = matches!(el.kind, ElementKind::Masked { .. }).then(|| r.mask()).flatten();
    let locked = locked_above || el.locked;
    match &el.kind {
        ElementKind::Masked { content, mask, mode, .. } => {
            if let Some(m) = mask_ref {
                mask_row(ui, st, d, page, m, mask, *mode, depth + 1, locked, false, out, rows);
            }
            for (i, c) in content.iter().enumerate().rev() {
                if let Some(cr) = r.child(i) {
                    object_rows(ui, st, d, page, cr, c, depth + 1, locked, out, rows);
                }
            }
        }
        ElementKind::Group(children) => {
            for (i, c) in children.iter().enumerate().rev() {
                if let Some(cr) = r.child(i) {
                    object_rows(ui, st, d, page, cr, c, depth + 1, locked, out, rows);
                }
            }
        }
        _ => {}
    }
}

/// An object's own row: its eye and lock, arrow, thumbnails and name.
#[allow(clippy::too_many_arguments)]
fn object_row(
    ui: &mut egui::Ui,
    st: &mut LayersUi,
    d: &DocState,
    page: &thumbs::Page,
    r: ElementRef,
    el: &Element,
    depth: usize,
    locked_above: bool,
    out: &mut RowActions,
    rows: &mut Vec<(Rect, Row)>,
) {
    // A selected mask keeps its object's row highlighted (Fireworks CS); the mask thumbnail
    // shows it is the mask.
    let mask_ref = matches!(el.kind, ElementKind::Masked { .. }).then(|| r.mask()).flatten();
    let mask_selected = mask_ref.is_some_and(|m| d.selection.contains(&m));
    let selected = d.selection.contains(&r) || mask_selected;
    let holds = !selected && d.selection.iter().any(|s| is_inside(*s, r));
    let edited = d.pixels.as_ref().and_then(|p| p.target) == Some(r);
    let editing = st
        .renaming
        .as_ref()
        .is_some_and(|(row, _)| *row == Row::Object(r));
    let open = expandable(el) && st.open.contains(&r);
    // The whole row (thumbnail, name and the space after it) selects the object.
    let background = ui.painter().add(egui::Shape::Noop);
    let mut buttons = Rect::NOTHING;
    let mut arrow = Rect::NOTHING;
    let mut mask_thumb = Rect::NOTHING;
    let mut link_rect = Rect::NOTHING;
    let row = ui.horizontal(|ui| {
        buttons = eye_and_lock(ui, r, el, edited, out);
        ui.add_space(depth as f32 * LEVEL_INDENT);
        if !expandable(el) {
            arrow = ui.allocate_exact_size(vec2(ARROW_W, 20.0), Sense::click()).0;
        } else {
            let (a, resp) = open_arrow(ui, vec2(ARROW_W, 20.0), open, &row_label(el));
            arrow = a;
            let tip = if matches!(el.kind, ElementKind::Masked { .. }) {
                tl!("Show or hide the mask and the objects it masks")
            } else {
                tl!("Show or hide the objects in this group")
            };
            if resp.on_hover_text(tip).clicked() {
                out.toggle_open = Some(r);
            }
        }
        match &el.kind {
            ElementKind::Masked {
                content,
                mask,
                mode,
                flags,
                ..
            } => {
                let subject = Subject { elements: content, mask: None };
                thumbs::show(ui, &mut st.thumbs, page, (r, Which::Object), &subject, false);
                // The chain: the mask moves with the object while it shows (Fireworks CS); a
                // click links or unlinks.
                let (link, link_resp) = ui.allocate_exact_size(vec2(10.0, 23.0), Sense::hover());
                link_rect = link;
                // Unlinked: a faint chain, barely there.
                let c = if flags.linked {
                    theme::pal().ink
                } else {
                    Color32::from_rgba_unmultiplied(128, 128, 128, 45)
                };
                icons::paint_glyph(ui.painter(), link.shrink2(vec2(1.0, 4.0)), Glyph::Link, c);
                link_resp.on_hover_text(if flags.linked {
                    tl!("Linked: the mask moves with the objects. Click to unlink")
                } else {
                    tl!("Unlinked: the objects move without their mask. Click to link")
                });
                let subject = Subject {
                    elements: std::slice::from_ref(&**mask),
                    mask: Some(*mode),
                };
                mask_thumb = thumbs::show(ui, &mut st.thumbs, page, (r, Which::Mask), &subject, mask_selected)
                    .on_hover_text(crate::i18n::trf("{mask}: click to select the mask", &[("mask", mask_kind(mask, *mode))]))
                    .rect;
                if !flags.enabled {
                    disabled_cross(ui.painter(), mask_thumb);
                }
            }
            _ => {
                let subject = Subject { elements: std::slice::from_ref(el), mask: None };
                thumbs::show(ui, &mut st.thumbs, page, (r, Which::Object), &subject, false);
            }
        }
        if editing {
            name_edit(ui, st, &mut out.rename);
            return;
        }
        let label = row_label(el);
        let group = matches!(el.kind, ElementKind::Group(_));
        let text = match row_colors(selected, holds, group) {
            Some((_, c)) => RichText::new(label).color(c),
            None => RichText::new(label),
        };
        // Long names end in an ellipsis (the whole name in a tooltip) rather than widen the dock.
        ui.add(egui::Label::new(text).selectable(false).truncate());
        ui.add_space(ui.available_width());
    });
    let rect = row.response.rect;
    rows.push((rect, Row::Object(r)));
    let band = Rect::from_min_max(egui::pos2(buttons.right(), rect.top()), rect.max);
    if let Some((fill, _)) = row_colors(selected, holds, matches!(el.kind, ElementKind::Group(_))) {
        ui.painter().set(background, egui::Shape::rect_filled(band, theme::row_radius(band), fill));
    }
    if !editing {
        let hit = Rect::from_min_max(egui::pos2(arrow.right(), rect.top()), rect.max);
        let hint = if !r.is_nested() {
            tl!("Double-click to rename; drag to move (also to another layer, or into a group or mask)")
        } else {
            tl!("Click to select this object inside its group or mask; double-click to rename; drag to \
             reorder it, or out of the group or mask")
        };
        let click = ui
            .interact(hit, ui.scope_id().with(("layer_row", r)), Sense::click_and_drag())
            .on_hover_text(hint);
        // Locked objects can't be selected (Fireworks CS).
        let selectable = !el.locked && !locked_above;
        if click.clicked() && selectable {
            // The mask thumbnail selects the mask, the rest of the row the object.
            let at = click.interact_pointer_pos();
            if at.is_some_and(|p| link_rect.contains(p)) {
                out.toggle_link = Some(r);
            } else {
                let on_mask = at.is_some_and(|p| mask_thumb.contains(p));
                out.select = if on_mask { mask_ref.or(Some(r)) } else { Some(r) };
            }
        }
        if mask_ref.is_some() {
            egui::Popup::context_menu(&click)
                .style(theme::menu_popup_style())
                .show(|ui| mask_menu(ui, d, r, out));
        }
        if click.double_clicked() {
            st.renaming = Some((Row::Object(r), el.name.clone().unwrap_or_default()));
        }
        if click.drag_started() && selectable {
            out.drag = Some(r);
        }
    }
}

/// A disabled mask's thumbnail: a red cross over it (Fireworks CS).
fn disabled_cross(p: &egui::Painter, r: Rect) {
    let s = Stroke::new(2.0, Color32::from_rgb(0xE0, 0x10, 0x10));
    let r = r.shrink(3.0);
    p.line_segment([r.left_top(), r.right_bottom()], s);
    p.line_segment([r.right_top(), r.left_bottom()], s);
}

/// The right-click menu of a masked object's row and its mask's row.
fn mask_menu(ui: &mut egui::Ui, d: &DocState, owner: ElementRef, out: &mut RowActions) {
    let Some((_, flags, _)) = d.mask_settings(owner) else { return };
    if ui.button(if flags.enabled { tl!("Disable Mask") } else { tl!("Enable Mask") }).clicked() {
        out.mask_enabled = Some((owner, !flags.enabled));
        ui.close();
    }
    if ui.button(if flags.linked { tl!("Unlink Mask") } else { tl!("Link Mask") }).clicked() {
        out.toggle_link = Some(owner);
        ui.close();
    }
    if ui.button(tl!("Invert Mask")).clicked() {
        out.invert_mask = Some(owner);
        ui.close();
    }
    if ui.button(tl!("Delete Mask...")).clicked() {
        out.delete_mask = Some(owner);
        ui.close();
    }
}

/// The row of a masked object's mask (`r`), above its content: a click selects the mask, as the
/// mask thumbnail does. A mask that is a group or itself masked opens like other rows, and the
/// objects in it can be selected.
#[allow(clippy::too_many_arguments)]
fn mask_row(
    ui: &mut egui::Ui,
    st: &mut LayersUi,
    d: &DocState,
    page: &thumbs::Page,
    r: ElementRef,
    mask: &Element,
    mode: MaskMode,
    depth: usize,
    locked: bool,
    named: bool,
    out: &mut RowActions,
    rows: &mut Vec<(Rect, Row)>,
) {
    let selected = d.selection.contains(&r);
    let holds = !selected && d.selection.iter().any(|s| is_inside(*s, r));
    let open = expandable(mask) && st.open.contains(&r);
    let background = ui.painter().add(egui::Shape::Noop);
    let mut buttons = Rect::NOTHING;
    let mut arrow = Rect::NOTHING;
    let mut thumb = Rect::NOTHING;
    let mut inner_link = Rect::NOTHING;
    let mut inner_thumb = Rect::NOTHING;
    let editing = st
        .renaming
        .as_ref()
        .is_some_and(|(row, _)| *row == Row::Object(r));
    let row = ui.horizontal(|ui| {
        // Empty eye and lock columns: the mask shows and hides with its object.
        buttons = ui
            .horizontal(|ui| {
                ui.add_space(14.0 + ui.spacing().item_spacing.x);
                ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            })
            .response
            .rect;
        ui.add_space(depth as f32 * LEVEL_INDENT);
        let (a, resp) = ui.allocate_exact_size(vec2(ARROW_W, 20.0), Sense::click());
        arrow = a;
        if expandable(mask) {
            let g = if open { Glyph::TriangleDown } else { Glyph::TriangleRight };
            let c = if resp.hovered() { theme::select() } else { theme::pal().text_weak };
            icons::paint_glyph(ui.painter(), a.shrink2(vec2(0.0, 4.0)), g, c);
            let name = if open { tl!("Close mask objects") } else { tl!("Open mask objects") };
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            if resp.on_hover_text(tl!("Show or hide the objects the mask is made of")).clicked() {
                out.toggle_open = Some(r);
            }
        }
        match &mask.kind {
            // A mask that has a mask of its own (cone3): shown like a masked object, its
            // content, the chain of its own link, and its mask.
            ElementKind::Masked {
                content,
                mask: inner,
                mode: inner_mode,
                flags: inner_flags,
                ..
            } => {
                let subject = Subject { elements: content, mask: None };
                thumb = thumbs::show(ui, &mut st.thumbs, page, (r, Which::Object), &subject, false).rect;
                let (link, link_resp) = ui.allocate_exact_size(vec2(10.0, 23.0), Sense::hover());
                inner_link = link;
                let c = if inner_flags.linked {
                    theme::pal().ink
                } else {
                    Color32::from_rgba_unmultiplied(128, 128, 128, 45)
                };
                icons::paint_glyph(ui.painter(), link.shrink2(vec2(1.0, 4.0)), Glyph::Link, c);
                link_resp.on_hover_text(if inner_flags.linked {
                    tl!("This mask's own mask is linked: its objects move together. Click to unlink")
                } else {
                    tl!("This mask's own mask is unlinked: its objects move alone. Click to link")
                });
                let inner_sel = r.mask().is_some_and(|m| d.selection.contains(&m));
                let subject = Subject {
                    elements: std::slice::from_ref(&**inner),
                    mask: Some(*inner_mode),
                };
                inner_thumb = thumbs::show(ui, &mut st.thumbs, page, (r, Which::Mask), &subject, inner_sel)
                    .on_hover_text(crate::i18n::trf("{mask}: click to select this mask's mask", &[("mask", mask_kind(inner, *inner_mode))]))
                    .rect;
                if !inner_flags.enabled {
                    disabled_cross(ui.painter(), inner_thumb);
                }
            }
            _ => {
                let subject = Subject { elements: std::slice::from_ref(mask), mask: Some(mode) };
                thumb = thumbs::show(ui, &mut st.thumbs, page, (r, Which::Mask), &subject, selected).rect;
            }
        }
        if editing {
            name_edit(ui, st, &mut out.rename);
            return;
        }
        // A masked object's mask is named for its kind ("Vector mask", "Vector mask (Logo)" for
        // an instance of the symbol Logo, "Vector mask (Group: 1 object)") unless given a
        // name; the
        // mask of a mask (cone3's two circles) for what it is ("Group: 2 objects").
        // A symbol instance (Convert to Symbol on the mask) adds its symbol's name.
        let label = match (&mask.name, &mask.kind) {
            (Some(n), _) => n.clone(),
            (None, _) if named => row_label(mask),
            (None, ElementKind::Instance { name, .. }) => format!("{} ({name})", mask_kind(mask, mode)),
            // A group (Group on the mask): "Vector mask (Group: 1 object)".
            (None, ElementKind::Group(_)) => format!("{} ({})", mask_kind(mask, mode), row_label(mask)),
            (None, _) => mask_kind(mask, mode).to_owned(),
        };
        let text = RichText::new(label).italics();
        let group = matches!(mask.kind, ElementKind::Group(_));
        let text = match row_colors(selected, holds, group) {
            Some((_, c)) => text.color(c),
            None => text,
        };
        // Long names end in an ellipsis (the whole name in a tooltip) rather than widen the dock.
        ui.add(egui::Label::new(text).selectable(false).truncate());
        ui.add_space(ui.available_width());
    });
    let rect = row.response.rect;
    let band = Rect::from_min_max(egui::pos2(buttons.right(), rect.top()), rect.max);
    if selected || holds {
        let fill = row_colors(selected, holds, matches!(mask.kind, ElementKind::Group(_))).map_or(HOLDS_SELECTION, |c| c.0);
        ui.painter().set(background, egui::Shape::rect_filled(band, theme::row_radius(band), fill));
    }
    let mode_text = match mode {
        MaskMode::Grayscale => tl!("It shows the content by its grayscale."),
        MaskMode::Alpha => tl!("It shows the content by its alpha channel."),
        MaskMode::PathOutline => tl!("It shows the content inside its path outline."),
    };
    // (While its name is typed, the row takes no clicks.)
    if !editing {
        let hit = Rect::from_min_max(egui::pos2(arrow.right(), rect.top()), rect.max);
        let click = ui
            .interact(hit, ui.scope_id().with(("mask_row", r)), Sense::click())
            .on_hover_text(crate::i18n::trf(
                "{mask} ({name}): {mode} Click to select it; double-click to rename it.",
                &[("mask", mask_kind(mask, mode)), ("name", &row_label(mask)), ("mode", mode_text)],
            ));
        if click.double_clicked() {
            st.renaming = Some((Row::Object(r), mask.name.clone().unwrap_or_default()));
        }
        if click.clicked() && !locked {
            let at = click.interact_pointer_pos();
            if at.is_some_and(|p| inner_link.contains(p)) {
                out.toggle_link = Some(r);
            } else if at.is_some_and(|p| inner_thumb.contains(p)) {
                out.select = r.mask().or(Some(r));
            } else {
                out.select = Some(r);
            }
        }
        if let Some(owner) = r.parent() {
            egui::Popup::context_menu(&click)
                .style(theme::menu_popup_style())
                .show(|ui| mask_menu(ui, d, owner, out));
        }
    }
    if let Some(owner) = r.parent()
        && d.mask_settings(owner).is_some_and(|s| !s.1.enabled)
    {
        disabled_cross(ui.painter(), thumb);
    }
    if !open {
        return;
    }
    match &mask.kind {
        ElementKind::Group(children) => {
            for (i, c) in children.iter().enumerate().rev() {
                if let Some(cr) = r.child(i) {
                    object_rows(ui, st, d, page, cr, c, depth + 1, locked, out, rows);
                }
            }
        }
        // A mask that is itself masked (cone3): as broken apart in Fireworks, its own mask and
        // its content side by side, the content as one group row ("Group: 4 objects").
        ElementKind::Masked {
            content,
            mask: inner,
            mode: inner_mode,
            ..
        } => {
            if let Some(m) = r.mask() {
                mask_row(ui, st, d, page, m, inner, *inner_mode, depth + 1, locked, true, out, rows);
            }
            match content.as_slice() {
                [one] => {
                    if let Some(cr) = r.child(0) {
                        object_rows(ui, st, d, page, cr, one, depth + 1, locked, out, rows);
                    }
                }
                _ => content_row(ui, st, d, page, r, content, depth + 1, locked, out, rows),
            }
        }
        _ => {}
    }
}

/// The content of a mask that has a mask of its own, as one group row: a click selects all of
/// its objects (Shift adds or removes them), the arrow lists them.
#[allow(clippy::too_many_arguments)]
fn content_row(
    ui: &mut egui::Ui,
    st: &mut LayersUi,
    d: &DocState,
    page: &thumbs::Page,
    owner: ElementRef,
    content: &[Element],
    depth: usize,
    locked: bool,
    out: &mut RowActions,
    rows: &mut Vec<(Rect, Row)>,
) {
    let refs: Vec<ElementRef> = (0..content.len()).filter_map(|i| owner.child(i)).collect();
    let selected = !refs.is_empty() && refs.iter().all(|c| d.selection.contains(c));
    let holds = !selected && d.selection.iter().any(|s| refs.iter().any(|c| *s == *c || s.is_within(*c)));
    let open = st.open_content.contains(&owner);
    let background = ui.painter().add(egui::Shape::Noop);
    let mut buttons = Rect::NOTHING;
    let mut arrow = Rect::NOTHING;
    let row = ui.horizontal(|ui| {
        buttons = ui
            .horizontal(|ui| {
                ui.add_space(14.0 + ui.spacing().item_spacing.x);
                ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            })
            .response
            .rect;
        ui.add_space(depth as f32 * LEVEL_INDENT);
        let (a, resp) = ui.allocate_exact_size(vec2(ARROW_W, 20.0), Sense::click());
        arrow = a;
        let g = if open { Glyph::TriangleDown } else { Glyph::TriangleRight };
        let c = if resp.hovered() { theme::select() } else { theme::pal().text_weak };
        icons::paint_glyph(ui.painter(), a.shrink2(vec2(0.0, 4.0)), g, c);
        let label = crate::i18n::trn(content.len() as u64, "Group: {n} object", "Group: {n} objects");
        let name = if open {
            crate::i18n::trf("Close {name}", &[("name", &label)])
        } else {
            crate::i18n::trf("Open {name}", &[("name", &label)])
        };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        if resp.on_hover_text(tl!("Show or hide the objects in this group")).clicked() {
            out.toggle_content = Some(owner);
        }
        let subject = Subject { elements: content, mask: None };
        thumbs::show(ui, &mut st.thumbs, page, (owner, Which::Object), &subject, false);
        let text = match row_colors(selected, holds, true) {
            Some((_, c)) => RichText::new(label).color(c),
            None => RichText::new(label),
        };
        // Long names end in an ellipsis (the whole name in a tooltip) rather than widen the dock.
        ui.add(egui::Label::new(text).selectable(false).truncate());
        ui.add_space(ui.available_width());
    });
    let rect = row.response.rect;
    if let Some((fill, _)) = row_colors(selected, holds, true) {
        let band = Rect::from_min_max(egui::pos2(buttons.right(), rect.top()), rect.max);
        ui.painter().set(background, egui::Shape::rect_filled(band, theme::row_radius(band), fill));
    }
    let hit = Rect::from_min_max(egui::pos2(arrow.right(), rect.top()), rect.max);
    let click = ui
        .interact(hit, ui.scope_id().with(("content_row", owner)), Sense::click())
        .on_hover_text(tl!("The objects this mask is made of, grouped by their own mask: click to select them all"));
    if click.clicked() && !locked {
        out.select_many = Some(refs);
    }
    if !open {
        return;
    }
    for (i, c) in content.iter().enumerate().rev() {
        if let Some(cr) = owner.child(i) {
            object_rows(ui, st, d, page, cr, c, depth + 1, locked, out, rows);
        }
    }
}

/// How far beyond the panel's visible part rows are still laid out, in points.
const OVERSCAN: f32 = 200.0;

/// A row (`row`'s own, not the rows inside it), laid out by `draw`, which pushes its rect first.
/// Out of view (a document of 500 layers has thousands of rows) it only takes its room, as high
/// as when it was last laid out: laying every row out took 15 ms of every frame at 500 layers.
/// The room takes the automatic id the row's `horizontal` would, so the rows after it keep theirs.
/// A row being renamed is always laid out (its text box keeps the keyboard).
fn lazy_row(
    ui: &mut egui::Ui,
    st: &mut LayersUi,
    rows: &mut Vec<(Rect, Row)>,
    row: Row,
    draw: impl FnOnce(&mut egui::Ui, &mut LayersUi, &mut Vec<(Rect, Row)>),
) {
    let renaming = st.renaming.as_ref().is_some_and(|(r, _)| *r == row);
    if !renaming && let Some(&h) = st.heights.get(&row) {
        let top = ui.cursor().top();
        let view = ui.clip_rect().expand2(vec2(0.0, OVERSCAN));
        if top + h < view.top() || top > view.bottom() {
            let (_, rect) = ui.allocate_space(vec2(ui.available_width(), h));
            rows.push((rect, row));
            return;
        }
    }
    let n = rows.len();
    draw(ui, st, rows);
    if let Some((rect, _)) = rows.get(n) {
        st.heights.insert(row, rect.height());
    }
}

/// The rows of what a layer or sublayer holds (`items`), top first. `depth` counts the sublayers
/// they are in.
#[allow(clippy::too_many_arguments)]
fn tree_rows(
    ui: &mut egui::Ui,
    st: &mut LayersUi,
    d: &DocState,
    page: &thumbs::Page,
    li: usize,
    items: &[Item],
    depth: usize,
    out: &mut RowActions,
    rows: &mut Vec<(Rect, Row)>,
) {
    let Some(layer) = d.doc.layers.get(li) else { return };
    for item in items.iter().rev() {
        match item {
            Item::Object(i) => {
                if let Some(el) = layer.elements(page.ctx.frame).get(*i) {
                    object_rows(ui, st, d, page, ElementRef::new(li, *i), el, depth, false, out, rows);
                }
            }
            Item::Sublayer(id, inside) => {
                let Some(sub) = layer.sublayer(*id) else { continue };
                lazy_row(ui, st, rows, Row::Sublayer(li, *id), |ui, st, rows| {
                    sublayer_row(ui, st, d, li, sub, depth, out, rows);
                });
                if sub.disclosed {
                    tree_rows(ui, st, d, page, li, inside, depth + 1, out, rows);
                }
            }
        }
    }
}

/// The part of a row from here to its right end (at least `height` high), to click: made before what
/// it shows, so that names and marks on it keep their tooltips. Call it inside the row's `horizontal`.
fn row_hit(ui: &egui::Ui, id: impl egui::AsIdSalt, height: f32, sense: Sense) -> egui::Response {
    let (left, row) = (ui.cursor().left(), ui.max_rect());
    let size = vec2((row.right() - left).max(0.0), row.height().max(height));
    ui.interact(Rect::from_min_size(egui::pos2(left, row.top()), size), ui.scope_id().with(id), sense)
}

/// Fill the rest of a row, so that it is as long as the list.
fn row_end(ui: &mut egui::Ui) {
    ui.add_space(ui.available_width().max(0.0));
}

/// Room at the right end of the rows of a list that scrolls (`count` rows, `height` high): its scroll
/// bar shows over them.
fn bar_room(ui: &egui::Ui, count: usize, height: f32) -> f32 {
    let scrolls = count as f32 * (height + ui.spacing().item_spacing.y) > LIST_HEIGHT;
    if scrolls { bar_width(ui) } else { 0.0 }
}

/// How far a scroll bar reaches in from the right edge when the pointer is on it.
fn bar_width(ui: &egui::Ui) -> f32 {
    let scroll = ui.spacing().scroll;
    scroll.bar_width + scroll.bar_outer_margin
}

/// A row's name, the text only (the row takes the clicks), cut off with an ellipsis where it must.
fn row_name(ui: &mut egui::Ui, text: RichText) -> egui::Response {
    ui.add(egui::Label::new(text).selectable(false).truncate())
}

/// A sublayer's row: a layer's, in the columns of the objects beside it.
#[allow(clippy::too_many_arguments)]
fn sublayer_row(
    ui: &mut egui::Ui,
    st: &mut LayersUi,
    d: &DocState,
    li: usize,
    sub: &Sublayer,
    depth: usize,
    out: &mut RowActions,
    rows: &mut Vec<(Rect, Row)>,
) {
    let this = Some((li, sub.id));
    let row = ui.horizontal(|ui| {
        ui.add_space(14.0 + ui.spacing().item_spacing.x);
        let eye = icons::glyph_toggle(ui, Glyph::Eye, 16.0, sub.visible);
        if eye.on_hover_text(tl!("Show/Hide Layer")).clicked() {
            out.sub_vis = this;
        }
        let lock = icons::glyph_toggle(ui, Glyph::Lock, 14.0, sub.locked);
        if lock.on_hover_text(tl!("Lock/Unlock Layer")).clicked() {
            out.sub_lock = this;
        }
        ui.add_space(depth as f32 * LEVEL_INDENT);
        if open_arrow(ui, vec2(ARROW_W, 14.0), sub.disclosed, &sub.name).1.clicked() {
            out.sub_open = this;
        }
        if st.renaming.as_ref().is_some_and(|(row, _)| *row == Row::Sublayer(li, sub.id)) {
            icons::glyph(ui, Glyph::Folder, 15.0);
            name_edit(ui, st, &mut out.rename);
            return;
        }
        let r = row_hit(ui, ("sublayer_row", li, sub.id), 0.0, Sense::click_and_drag());
        icons::glyph(ui, Glyph::Folder, 15.0);
        let name = if d.doc.current_layer == li && d.current_sublayer() == Some(sub.id) {
            theme::current_label(ui, sub.name.clone(), Sense::hover())
        } else {
            row_name(ui, RichText::new(&sub.name))
        };
        name.on_hover_text(tl!("Double-click to rename; drag to reorder"));
        row_end(ui);
        if r.clicked() {
            out.sub_current = this;
        }
        if r.double_clicked() {
            st.renaming = Some((Row::Sublayer(li, sub.id), sub.name.clone()));
        }
        if r.drag_started() {
            out.sub_drag = this;
        }
    });
    rows.push((row.response.rect, Row::Sublayer(li, sub.id)));
}

/// The object rows' drag start, open/close, link and Disable Mask requests.
fn row_actions(d: &mut DocState, st: &mut LayersUi, actions: &mut RowActions) {
    if let Some(r) = actions.drag {
        // Dragging an unselected object moves just that one.
        if !d.selection.contains(&r) {
            d.selection = vec![r];
            d.pixels = None;
        }
        st.dragging = Some(Dragged::Item(Moved::Selection));
    }
    if let Some((li, id)) = actions.sub_drag {
        st.dragging = Some(Dragged::Item(Moved::Sublayer(li, id)));
    }
    if let Some((li, id)) = actions.sub_vis {
        d.toggle_sublayer_visible(li, id);
    }
    if let Some((li, id)) = actions.sub_lock {
        d.toggle_sublayer_locked(li, id);
    }
    if let Some((li, id)) = actions.sub_open
        && let Some(s) = d.doc.layers.get_mut(li).and_then(|l| l.sublayer_mut(id))
    {
        s.disclosed = !s.disclosed;
    }
    if let Some((li, id)) = actions.sub_current {
        d.set_current_sublayer(li, id);
    }
    if let Some(r) = actions.toggle_open
        && !st.open.remove(&r)
    {
        st.open.insert(r);
    }
    if let Some(r) = actions.toggle_content
        && !st.open_content.remove(&r)
    {
        st.open_content.insert(r);
    }
    if let Some(refs) = actions.select_many.take()
        && let Some(first) = refs.first()
    {
        // Picked in the Layers panel, hidden objects show (one "Show Object" step).
        d.show_picked(&refs);
        d.make_current(*first);
        d.selection = refs;
        d.pixels = None;
    }
    if let Some(o) = actions.toggle_link
        && let Some((_, f, _)) = d.mask_settings(o)
    {
        d.set_mask_linked(o, !f.linked);
    }
    if let Some((o, on)) = actions.mask_enabled {
        d.set_mask_enabled(o, on);
    }
    if let Some(o) = actions.invert_mask {
        d.invert_mask(o);
    }
}

/// A drag in progress: show where it would land; drop on release.
fn drag_rows(ui: &egui::Ui, d: &mut DocState, st: &mut LayersUi, rows: &[(Rect, Row)]) {
    if let Some(dragged) = st.dragging {
        let (pos, released, down) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.any_released(),
                i.pointer.any_down(),
            )
        });
        let target = pos.and_then(|p| drop_target(d, rows, dragged, p.y));
        if let Some(t) = &target {
            let line = Stroke::new(2.0, theme::select());
            let mut x = rows.first().map_or(ui.min_rect().x_range(), |(r, _)| r.x_range());
            match t {
                Drop::Into(_, row) => {
                    let frame = Rect::from_x_y_ranges(x, row.y_range());
                    ui.painter().rect_stroke(frame, theme::row_radius(frame), line, egui::StrokeKind::Inside);
                }
                Drop::Inside(_, _, _, y) | Drop::Layer(_, y) => {
                    ui.painter().hline(x, *y, line);
                }
                Drop::Item(_, depth, y) => {
                    // In a sublayer the line starts where its objects do.
                    if *depth > 0 {
                        x.min = (x.min + NAMES_AT + *depth as f32 * LEVEL_INDENT).min(x.max);
                    }
                    ui.painter().hline(x, *y, line);
                }
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if released || !down {
            match (dragged, target) {
                (Dragged::Item(_), Some(Drop::Inside(li, parent, index, _))) => {
                    d.move_selection_into(li, Some(parent), index);
                }
                (Dragged::Item(what), Some(Drop::Item(spot, _, _) | Drop::Into(spot, _))) => d.move_to(what, spot),
                (Dragged::Item(Moved::Sublayer(li, id)), Some(Drop::Layer(slot, _))) => d.sublayer_to_layer(li, id, slot),
                (Dragged::Layer(from), Some(Drop::Into(spot, _))) => d.move_to(Moved::Layer(from), spot),
                (Dragged::Layer(from), Some(Drop::Layer(slot, _))) => {
                    d.move_layer(from, if from < slot { slot - 1 } else { slot });
                }
                _ => {}
            }
            st.dragging = None;
        }
    }
}

/// The row just right-clicked: it is picked, as by a click, and the options menu opens (Fireworks
/// CS6). Not a masked object's, which has its mask's menu instead.
fn right_clicked(ui: &egui::Ui, d: &DocState, rows: &[(Rect, Row)]) -> Option<Row> {
    let p = ui.input(|i| i.pointer.secondary_clicked().then(|| i.pointer.interact_pos()).flatten())?;
    if !ui.clip_rect().contains(p) || ui.ctx().layer_id_at(p) != Some(ui.layer_id()) {
        return None;
    }
    let masked = |r: ElementRef| d.element(r).is_some_and(|e| matches!(e.kind, ElementKind::Masked { .. })) || r.is_mask();
    let row = rows.iter().find(|(r, _)| r.y_range().contains(p.y)).map(|(_, row)| *row)?;
    (!matches!(row, Row::Object(r) if masked(r))).then_some(row)
}

fn layers(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let Some(d) = app.session.active_doc_mut() else {
        ui.weak(tl!("No document"));
        return;
    };
    let state_id = egui::Id::unique(("layers_ui", d.id));
    // Taken out and put back rather than cloned: it holds every row's thumbnail and height.
    let mut st: LayersUi = ui.ctx().data_mut(|m| std::mem::take(m.get_temp_mut_or_default::<LayersUi>(state_id)));
    let at = (ui.ctx().pixels_per_point(), ui.text_style_height(&egui::TextStyle::Body));
    if st.heights_at != at {
        st.heights.clear();
        st.heights_at = at;
    }
    let frame = d.doc.current_frame;
    // Rows left open by objects that are gone (or moved) close.
    st.open.retain(|r| d.element(*r).is_some_and(expandable));
    st.open_content
        .retain(|r| matches!(d.element(*r).map(|e| &e.kind), Some(ElementKind::Masked { content, .. }) if content.len() > 1));
    let mut set_current: Option<usize> = None;
    // Renaming or deleting the Web Layer (`false`) or the Painting layer was tried: Fireworks MX's
    // notice.
    let mut notice: Option<bool> = None;
    let mut toggle_vis: Option<usize> = None;
    let mut toggle_lock: Option<usize> = None;
    let mut toggle_disc: Option<usize> = None;
    let mut rename: Option<Rename> = None;
    let mut actions = RowActions::default();
    let mut rows: Vec<(Rect, Row)> = Vec::new();
    // (Another page's rows are other objects at the same places.)
    let stamp = d.doc.pages.as_deref().and_then(|p| p.list.get(p.current)).map_or(0, |p| p.stamp);
    let page = thumbs::Page {
        doc_id: d.id ^ (u64::from(stamp) << 32),
        revision: d.revision,
        width: d.doc.width,
        height: d.doc.height,
        ctx: firecraft_doc::RenderCtx {
            mx_perspective: d.doc.mx_perspective,
            symbols: &d.doc.symbols,
            frame,
            math: d.doc.color_math,
            interpolation: d.doc.interpolation,
            ..firecraft_doc::RenderCtx::EMPTY
        },
    };
    st.thumbs.begin(d.revision);
    let current_sub = d.current_sublayer();
    // Top layer first, as Fireworks lists them.
    for li in (0..d.doc.layers.len()).rev() {
        let Some(layer) = d.doc.layers.get(li) else {
            continue;
        };
        let current = d.doc.current_layer == li && current_sub.is_none();
        lazy_row(ui, &mut st, &mut rows, Row::Layer(li), |ui, st, rows| {
            let header = ui.horizontal(|ui| {
                let shown = if layer.web { tl!("Web Layer") } else { layer.name.as_str() };
                if open_arrow(ui, vec2(14.0, 14.0), layer.disclosed, shown).1.clicked() {
                    toggle_disc = Some(li);
                }
                let eye = icons::glyph_toggle(ui, Glyph::Eye, 16.0, layer.visible);
                if eye.on_hover_text(tl!("Show/Hide Layer")).clicked() {
                    toggle_vis = Some(li);
                }
                let lock = icons::glyph_toggle(ui, Glyph::Lock, 14.0, layer.locked);
                if lock.on_hover_text(tl!("Lock/Unlock Layer")).clicked() {
                    toggle_lock = Some(li);
                }
                let icon = match layer {
                    l if l.web => Glyph::Globe,
                    l if l.is_painting() => Glyph::Painting,
                    _ => Glyph::Folder,
                };
                if st
                    .renaming
                    .as_ref()
                    .is_some_and(|(row, _)| *row == Row::Layer(li))
                {
                    icons::glyph(ui, icon, 15.0);
                    name_edit(ui, st, &mut rename);
                    return;
                }
                let r = row_hit(ui, ("layer_header", li), 0.0, Sense::click_and_drag());
                icons::glyph(ui, icon, 15.0);
                // The Web Layer is described, not named by the user: in the interface language.
                let name = if layer.web { tl!("Web Layer").to_owned() } else { layer.name.clone() };
                let name = if current { theme::current_label(ui, name, Sense::hover()) } else { row_name(ui, RichText::new(name)) };
                if layer.is_ordinary() {
                    name.on_hover_text(tl!("Double-click to rename; drag to reorder"));
                }
                if r.clicked() {
                    set_current = Some(li);
                }
                if r.double_clicked() {
                    if !layer.is_ordinary() {
                        // Fireworks MX's notice: the Web Layer can't be renamed.
                        notice = Some(layer.is_painting());
                    } else {
                        st.renaming = Some((Row::Layer(li), layer.name.clone()));
                    }
                }
                if r.drag_started() && layer.is_ordinary() {
                    st.dragging = Some(Dragged::Layer(li));
                }
                // Shared across frames: a film strip at the row's right end, as in Fireworks MX.
                if layer.shared {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (rect, resp) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        icons::paint_glyph(ui.painter(), rect.shrink(2.0), Glyph::Shared, theme::pal().glyph);
                        resp.on_hover_text(tl!("Shared across frames"));
                    });
                }
                if layer.page_share().is_some() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (rect, resp) = ui.allocate_exact_size(vec2(17.0, 14.0), Sense::hover());
                        icons::paint_glyph(ui.painter(), rect, Glyph::SharedPages, theme::pal().glyph);
                        resp.on_hover_text(tl!("Shared with other pages"));
                    });
                }
                row_end(ui);
            });
            rows.push((header.response.rect, Row::Layer(li)));
        });
        if layer.disclosed {
            tree_rows(ui, &mut st, d, &page, li, &layer.tree(frame), 0, &mut actions, &mut rows);
        }
    }
    if st.thumbs.end() {
        // Thumbnails left for later frames.
        ui.ctx().request_repaint();
    }
    let picked = right_clicked(ui, d, &rows);
    match picked {
        Some(Row::Layer(li)) => set_current = Some(li),
        Some(Row::Sublayer(li, id)) => actions.sub_current = Some((li, id)),
        Some(Row::Object(r)) if d.element(r).is_some_and(|e| !e.locked) && !d.selection.contains(&r) => actions.select = Some(r),
        _ => {}
    }
    row_actions(d, &mut st, &mut actions);
    rename = rename.or(actions.rename.take());
    if let Some(o) = actions.delete_mask {
        app.dialogs.delete_mask = Some(o);
    }
    let (select, toggle_obj_vis, toggle_obj_lock) = (actions.select, actions.toggle_vis, actions.toggle_lock);
    drag_rows(ui, d, &mut st, &rows);
    if let Some((row, name)) = rename {
        match row {
            Row::Layer(li) => d.rename_layer(li, &name),
            Row::Sublayer(li, id) => d.rename_sublayer(li, id, &name),
            Row::Object(r) => d.rename_object(r, &name),
        }
    }
    if let Some(i) = toggle_vis {
        d.toggle_layer_visible(i);
    }
    if let Some(i) = toggle_lock
        && let Some(l) = d.doc.layers.get_mut(i)
    {
        l.locked = !l.locked;
    }
    if let Some(r) = toggle_obj_vis {
        d.toggle_object_visible(r);
    }
    if let Some(r) = toggle_obj_lock {
        d.toggle_object_locked(r);
    }
    if let Some(i) = toggle_disc
        && let Some(l) = d.doc.layers.get_mut(i)
    {
        l.disclosed = !l.disclosed;
    }
    if let Some(i) = set_current {
        d.set_current_layer(i);
    }
    // With pixels selected, picking a bitmap keeps the selection and edits that bitmap with
    // it (Fireworks MX, "Edit Bitmap"); the same selection can then be cleared or filled on
    // one bitmap after another.
    let shift = ui.input(|i| i.modifiers.shift);
    // A hidden object picked here shows ("Show Object", undone with the selection before the
    // click), whether it's selected or, with pixels selected, edited.
    if let Some(r) = select {
        d.show_picked(&[r]);
    }
    if let Some(r) = select
        && (shift || !d.edit_bitmap(r))
    {
        d.make_current(r);
        // Shift+click adds or removes an object, as on the canvas.
        if shift {
            if let Some(k) = d.selection.iter().position(|s| *s == r) {
                d.selection.remove(k);
            } else {
                d.selection.push(r);
            }
        } else {
            d.selection = vec![r];
        }
        d.pixels = None;
    }
    ui.ctx().data_mut(|m| m.insert_temp(state_id, st));
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(crate::i18n::trf("Frame {n}", &[("n", &(frame + 1).to_string())]));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Clear of the dock's scroll bar, which shows over the panels when they are taller
            // than the window (always, so that the buttons stay put when it comes and goes), and
            // a little more, so that a near miss doesn't scroll.
            ui.add_space(bar_width(ui) + 4.0);
            if icons::glyph_button(ui, Glyph::Trash, 16.0, true)
                .on_hover_text(tl!("Delete Selection"))
                .clicked()
            {
                let fixed = d.doc.layers.get(d.doc.current_layer).filter(|l| !l.is_ordinary()).map(|l| l.is_painting());
                match d.selection.as_slice() {
                    // A selected mask: apply or discard it?
                    [r] if r.is_mask() => app.dialogs.delete_mask = d.mask_owner(*r),
                    [] if fixed.is_some() && d.pixels.is_none() && !d.can_delete_painting_layer(d.doc.current_layer) => notice = fixed,
                    _ => d.delete_selection_or_layer(),
                }
            }
            if icons::glyph_button(ui, Glyph::NewBitmap, 16.0, true)
                .on_hover_text(tl!("New Bitmap Image"))
                .clicked()
            {
                d.insert_empty_bitmap();
            }
            // Fireworks MX's Add Mask: Reveal Selection with a marquee, else Reveal All.
            let from_sel = d.can_add_mask_from_selection();
            let can = from_sel || d.can_add_mask();
            let tip = if from_sel {
                tl!("Add Mask (Reveal Selection): a bitmap mask showing the marquee's area")
            } else {
                tl!("Add Mask (Reveal All): a white bitmap mask to paint on")
            };
            if icons::glyph_button(ui, Glyph::AddMask, 16.0, can).on_hover_text(tip).clicked() {
                if from_sel {
                    d.add_mask_from_selection(true);
                } else {
                    d.add_mask(true);
                }
            }
            if icons::glyph_button(ui, Glyph::NewSubLayer, 16.0, d.can_add_sublayer())
                .on_hover_text(tl!("New Sublayer"))
                .clicked()
            {
                d.new_sublayer();
            }
            if icons::glyph_button(ui, Glyph::NewLayer, 16.0, true)
                .on_hover_text(tl!("New Layer"))
                .clicked()
            {
                d.new_layer();
            }
        });
    });
    if let Some(painting) = notice {
        crate::dialogs::offer_layer_notice(app, painting);
    }
    let area = ui.interact(ui.min_rect(), egui::Id::unique("layers_context_menu"), Sense::hover());
    egui::Popup::menu(&area)
        .open_memory(picked.is_some().then_some(egui::SetOpenCommand::Bool(true)))
        .at_pointer_fixed()
        .style(theme::menu_popup_style())
        .show(|ui| crate::menus::layers_options(app, ui));
}

fn align_tab_id() -> egui::Id {
    egui::Id::unique("optimize_align_tab")
}

/// Window > Align: open the Optimize and Align group on its Align tab (as Fireworks MX does).
pub fn show_align(app: &mut FireCraftApp, ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::unique(("dock_open", Group::Optimize as u8)), true);
        d.insert_temp(align_tab_id(), true);
    });
    app.prefs.show_dock = true;
}

fn optimize_align(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    // The tab starts as the preferences say (as the user left it); Window > Align picks Align.
    let mut align = ui.ctx().data(|d| d.get_temp::<bool>(align_tab_id())).unwrap_or(app.prefs.align_tab);
    ui.horizontal(|ui| {
        ui.selectable_value(&mut align, false, tl!("Optimize"));
        ui.selectable_value(&mut align, true, tl!("Align"));
    });
    ui.ctx().data_mut(|d| d.insert_temp(align_tab_id(), align));
    app.prefs.align_tab = align;
    if align {
        crate::align_panel::panel(app, ui);
    } else {
        crate::optimize::panel(app, ui);
    }
}

/// The tabs of the Pages, Frames, and History group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FramesTab {
    Pages,
    #[default]
    Frames,
    History,
}

impl FramesTab {
    pub const ALL: [Self; 3] = [Self::Pages, Self::Frames, Self::History];

    /// The preferences file's value.
    pub fn key(self) -> &'static str {
        match self {
            Self::Pages => "pages",
            Self::Frames => "frames",
            Self::History => "history",
        }
    }
}

/// What the Pages list was asked to do, with the pages' positions.
enum PageAction {
    Show(usize),
    New,
    Duplicate(Vec<usize>),
    Delete(Vec<usize>),
    Rename(usize, String),
    /// Move pages in front of the one at a position.
    Move(Vec<usize>, usize),
    /// Link pages to the master page, or end their links.
    Link(Vec<usize>, bool),
    /// Make a page the master page (`None`: have none).
    Master(Option<usize>),
    Export(Vec<usize>),
}

/// The Pages list's state between frames (kept in egui's temporary data).
#[derive(Clone, Default)]
struct PagesUi {
    renaming: Option<(usize, String)>,
    dragging: Option<usize>,
    thumbs: thumbs::PageCache,
    /// The selected pages, while the pages (and the one shown) are still `of`.
    selected: Vec<usize>,
    of: (Vec<(String, bool)>, usize),
}

/// A click on page `i` with page `shown` on the canvas, as in Fireworks CS6: with Ctrl (`toggle`)
/// the page joins or leaves the selected ones, with Shift (`range`) all up to it join them; else it
/// is the only one. Whether to show it.
fn pick_page(selected: &mut Vec<usize>, shown: usize, i: usize, toggle: bool, range: bool) -> bool {
    if range {
        selected.extend(shown.min(i)..=shown.max(i));
    } else if toggle && selected.contains(&i) {
        // (One stays.)
        if selected.len() > 1 {
            selected.retain(|k| *k != i);
        }
    } else if toggle {
        selected.push(i);
    } else {
        *selected = vec![i];
        return i != shown;
    }
    selected.sort_unstable();
    selected.dedup();
    false
}

/// The right-click menu of the selected pages (Fireworks CS6's items).
fn page_menu(ui: &mut egui::Ui, d: &DocState, st: &mut PagesUi, out: &mut Option<PageAction>) {
    let pages = d.page_list();
    let picked = st.selected.clone();
    let one = if let [i] = picked.as_slice() { Some(*i) } else { None };
    let is_master = |i: usize| pages.get(i).is_some_and(|(_, m)| *m);
    let mut item = |ui: &mut egui::Ui, label: &str, on: bool, action: PageAction| {
        if ui.add_enabled(on, egui::Button::new(label)).clicked() {
            *out = Some(action);
            ui.close();
        }
    };
    item(ui, tl!("New Page"), true, PageAction::New);
    item(ui, tl!("Duplicate Page"), true, PageAction::Duplicate(picked.clone()));
    item(ui, tl!("Delete Page"), true, PageAction::Delete(picked.clone()));
    if ui.add_enabled(one.is_some(), egui::Button::new(tl!("Rename Page"))).clicked() {
        st.renaming = one.and_then(|i| Some((i, pages.get(i)?.0.clone())));
        ui.close();
    }
    // (The master page can't be linked: with it selected, none.)
    let links: Option<Vec<bool>> = picked.iter().map(|i| d.page_link(*i)).collect();
    if links.as_ref().is_some_and(|l| l.contains(&true)) {
        item(ui, tl!("Unlink From Master Page"), true, PageAction::Link(picked.clone(), false));
    } else {
        item(ui, tl!("Link to Master Page"), links.is_some(), PageAction::Link(picked.clone(), true));
    }
    ui.separator();
    item(ui, tl!("Set As Master Page"), one.is_some_and(|i| !is_master(i)), PageAction::Master(one));
    item(ui, tl!("Reset Master Page"), pages.iter().any(|(_, m)| *m), PageAction::Master(None));
    ui.separator();
    item(ui, tl!("Export Selected Pages..."), pages.len() > 1, PageAction::Export(picked));
}

/// The rows of the Pages list, clickable along their whole length: a click shows a page (with Ctrl
/// or Shift it selects several), a double-click renames it, a drag moves the selected ones, a
/// right-click opens their menu. Returns the selected pages.
fn page_rows(ui: &mut egui::Ui, d: &DocState, out: &mut Option<PageAction>) -> Vec<usize> {
    let state_id = egui::Id::unique(("pages_ui", d.id));
    let mut st: PagesUi = ui.ctx().data(|m| m.get_temp(state_id)).unwrap_or_default();
    let current = d.current_page();
    let of = (d.page_list(), current);
    if st.of != of {
        // Other pages, or another one shown: that one is selected.
        (st.selected, st.of) = (vec![current], of);
    }
    let mut rows: Vec<Rect> = Vec::new();
    let mut number = 0;
    let bar = bar_room(ui, st.of.0.len(), thumbs::FRAME.y);
    st.thumbs.begin(d.revision);
    for (i, (name, master)) in d.page_list().into_iter().enumerate() {
        // As Fireworks CS6: the master page isn't counted.
        number += usize::from(!master);
        let linked = d.page_link(i) == Some(true);
        let selected = st.selected.contains(&i);
        let editing = st.renaming.as_ref().is_some_and(|(k, _)| *k == i);
        // The selected rows' band, drawn behind the row once its size is known.
        let background = ui.painter().add(egui::Shape::Noop);
        let hint = if master {
            tl!("The master page: the other pages show its objects")
        } else {
            tl!("Double-click to rename; drag to reorder; Ctrl-click or Shift-click to select several")
        };
        let row = ui.horizontal(|ui| {
            let sense = if editing { Sense::hover() } else { Sense::click_and_drag() };
            let hit = row_hit(ui, ("page_row", i), thumbs::FRAME.y, sense);
            thumbs::show_page(ui, &mut st.thumbs, d, i);
            if let Some((_, text)) = st.renaming.as_mut().filter(|_| editing) {
                let r = ui.add(egui::TextEdit::singleline(text).desired_width(130.0));
                if !r.has_focus() && !r.lost_focus() {
                    r.request_focus();
                }
                let text = text.clone();
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    st.renaming = None;
                } else if r.lost_focus() {
                    *out = Some(PageAction::Rename(i, text));
                    st.renaming = None;
                }
                return hit;
            }
            let text = if master {
                crate::i18n::trf("{name} [Master Page]", &[("name", &name)])
            } else {
                format!("{number:02}  {name}")
            };
            let mut text = RichText::new(text);
            if selected {
                text = text.color(theme::pal().highlight_text);
            }
            let room = vec2(ui.available_width() - if linked { LINK_W + bar } else { 0.0 }, ui.available_height());
            ui.allocate_ui_with_layout(room, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                row_name(ui, text).on_hover_text(hint);
            });
            row_end(ui);
            hit
        });
        let (rect, r) = (row.response.rect, row.inner);
        rows.push(rect);
        if selected {
            let band = egui::Shape::rect_filled(rect, theme::row_radius(rect), theme::pal().highlight);
            ui.painter().set(background, band);
        }
        let link = Rect::from_min_size(egui::pos2(rect.right() - bar - LINK_W, rect.top()), vec2(LINK_W, rect.height()));
        if linked {
            let color = if selected { theme::pal().highlight_text } else { theme::pal().glyph };
            icons::paint_glyph(ui.painter(), Rect::from_center_size(link.center(), vec2(10.0, 16.0)), Glyph::Link, color);
            ui.interact(link, ui.scope_id().with(("page_link", i)), Sense::hover())
                .on_hover_text(tl!("Linked to the master page: it has its size, resolution, and canvas"));
        }
        if editing {
            continue;
        }
        let keys = ui.input(|i| i.modifiers);
        let plain = !keys.command && !keys.shift;
        let show = if r.clicked() {
            pick_page(&mut st.selected, current, i, keys.command, keys.shift)
        } else {
            // The menu is the selected pages', or this one's.
            r.secondary_clicked() && !selected && pick_page(&mut st.selected, current, i, false, false)
        };
        if show {
            *out = Some(PageAction::Show(i));
        }
        if r.double_clicked() && plain {
            st.renaming = Some((i, name));
        }
        if r.drag_started() {
            st.dragging = Some(i);
        }
        egui::Popup::context_menu(&r).style(theme::menu_popup_style()).show(|ui| page_menu(ui, d, &mut st, out));
    }
    if st.thumbs.end() {
        ui.ctx().request_repaint();
    }
    drag_pages(ui, &mut st, &rows, out);
    let selected = st.selected.clone();
    ui.ctx().data_mut(|m| m.insert_temp(state_id, st));
    selected
}

/// Room at the right end of a page's row for the link to the master page.
const LINK_W: f32 = 18.0;

/// A drag in the Pages list: a line where the pages go, and their move when it ends. A page that
/// isn't selected goes alone.
fn drag_pages(ui: &egui::Ui, st: &mut PagesUi, rows: &[Rect], out: &mut Option<PageAction>) {
    let Some(from) = st.dragging else { return };
    let (pos, down) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.any_down()));
    // The slot above the first row whose middle is below the pointer.
    let slot = pos.map(|p| rows.iter().position(|r| p.y < r.center().y).unwrap_or(rows.len()));
    if let Some(slot) = slot {
        let y = rows.get(slot).map(|r| r.top()).or(rows.last().map(|r| r.bottom()));
        if let (Some(y), Some(first)) = (y, rows.first()) {
            ui.painter().hline(first.x_range(), y, Stroke::new(2.0, theme::select()));
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    if !down {
        if let Some(slot) = slot {
            let pages = if st.selected.contains(&from) { st.selected.clone() } else { vec![from] };
            *out = Some(PageAction::Move(pages, slot));
        }
        st.dragging = None;
    }
}

/// Do what the Pages list was asked, ending edits in progress on the page shown.
fn page_action(app: &mut FireCraftApp, action: PageAction) {
    let i = app.session.active;
    if let PageAction::Export(pages) = &action {
        return crate::menus::export_pages(app, Some(pages));
    }
    if !matches!(action, PageAction::Rename(..) | PageAction::Move(..)) {
        app.end_editing(i);
    }
    let Some(d) = app.session.active_doc_mut() else { return };
    match action {
        PageAction::Show(p) => d.show_page(p),
        PageAction::New => d.new_page(),
        PageAction::Duplicate(p) => d.duplicate_pages(&p),
        PageAction::Delete(p) => d.delete_pages(&p),
        PageAction::Rename(p, name) => d.rename_page(p, &name),
        PageAction::Move(p, slot) => d.move_pages(&p, slot),
        PageAction::Link(p, on) => d.link_pages(&p, on),
        PageAction::Master(p) => d.set_master_page(p),
        PageAction::Export(_) => {}
    }
}

/// New Page (Edit > Insert).
pub(crate) fn new_page(app: &mut FireCraftApp) {
    page_action(app, PageAction::New);
}

/// The previous or next page (Page Up, Page Down), if there is one.
pub(crate) fn step_page(app: &mut FireCraftApp, back: bool) {
    let Some(d) = app.session.active_doc() else { return };
    let (at, count) = (d.current_page(), d.page_list().len());
    let to = if back { at.checked_sub(1) } else { Some(at + 1).filter(|p| *p < count) };
    if let Some(p) = to {
        page_action(app, PageAction::Show(p));
    }
}

fn frames_history(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let tab_id = egui::Id::unique("frames_history_tab");
    // The tab starts as the preferences say (as the user left it).
    let mut tab = ui.ctx().data(|d| d.get_temp::<FramesTab>(tab_id)).unwrap_or(app.prefs.frames_tab);
    ui.horizontal(|ui| {
        theme::mode_value(ui, &mut tab, FramesTab::Pages, tl!("Pages"));
        theme::mode_value(ui, &mut tab, FramesTab::Frames, tl!("Frames"));
        theme::mode_value(ui, &mut tab, FramesTab::History, tl!("History"));
    });
    ui.ctx().data_mut(|d| d.insert_temp(tab_id, tab));
    app.prefs.frames_tab = tab;
    let mut action = None;
    let Some(d) = app.session.active_doc_mut() else {
        return;
    };
    // Every tab: a list of one fixed height that scrolls, and a footer of one fixed height, so
    // new history steps (or switching tabs) never move the panels below (the Parameters panel's
    // controls stay where the hand expects them).
    let list = |ui: &mut egui::Ui, salt: &str, body: &mut dyn FnMut(&mut egui::Ui)| {
        egui::ScrollArea::vertical()
            .id_salt(salt)
            .max_height(LIST_HEIGHT)
            // Inside the dock's own scroll area egui would otherwise settle at its 64-point
            // minimum once the list is longer.
            .min_scrolled_height(LIST_HEIGHT)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_min_height(LIST_HEIGHT);
                body(ui)
            });
    };
    let footer = |ui: &mut egui::Ui, body: &mut dyn FnMut(&mut egui::Ui)| {
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), FOOTER_HEIGHT),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_height(FOOTER_HEIGHT);
                body(ui);
            },
        );
    };
    if tab == FramesTab::Pages {
        // (A symbol open in the Symbol Editor has none.)
        let can = d.symbol_link.is_none();
        let mut selected = Vec::new();
        list(ui, "pages_list", &mut |ui| {
            if can {
                selected = page_rows(ui, d, &mut action);
            }
        });
        let (at, pages) = (d.current_page(), d.page_list());
        let counted = |to: usize| pages.iter().take(to).filter(|(_, master)| !master).count();
        footer(ui, &mut |ui| {
            ui.horizontal(|ui| {
                if can && pages.get(at).is_some_and(|(_, master)| *master) {
                    ui.label(tl!("Master Page"));
                } else if can {
                    let (n, count) = (counted(at + 1).to_string(), counted(pages.len()).to_string());
                    ui.label(crate::i18n::trf("Page {n} of {count}", &[("n", &n), ("count", &count)]));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::glyph_button(ui, Glyph::Trash, 16.0, can).on_hover_text(tl!("Delete Page")).clicked() {
                        action = Some(PageAction::Delete(selected.clone()));
                    }
                    if icons::glyph_button(ui, Glyph::NewPage, 16.0, can).on_hover_text(tl!("New Page")).clicked() {
                        action = Some(PageAction::New);
                    }
                });
            });
        });
        if let Some(a) = action {
            page_action(app, a);
        }
    } else if tab == FramesTab::History {
        // Every step, oldest first; steps after the current one are greyed (undone). Clicking a
        // step moves the document to the state just after it, backwards or forwards.
        let done: Vec<String> = d.history.labels().map(str::to_owned).collect();
        let undone: Vec<String> = d.history.redo_labels().map(str::to_owned).collect();
        let current = done.len();
        let mut target: Option<usize> = None;
        // Scrolled to the current step when it changes (a new step, undo, another document).
        let seen_id = egui::Id::unique("history_seen");
        let now = (d.id, current, done.len() + undone.len());
        let moved = ui.ctx().data(|m| m.get_temp::<(u64, usize, usize)>(seen_id)) != Some(now);
        ui.ctx().data_mut(|m| m.insert_temp(seen_id, now));
        let row = |ui: &mut egui::Ui, i: usize, text: String| {
            let height = ui.text_style_height(&egui::TextStyle::Body);
            let rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), height));
            // (No gaps between the rows.)
            let rect = rect.expand2(vec2(0.0, ui.spacing().item_spacing.y / 2.0));
            let hit = ui.interact(rect, ui.scope_id().with(("history_row", i)), Sense::click());
            let color = if i == current {
                ui.painter().rect_filled(rect, theme::row_radius(rect), theme::pal().highlight);
                theme::pal().highlight_text
            } else if i < current {
                ui.visuals().text_color()
            } else {
                theme::pal().text_weak
            };
            // (As high as the text: `horizontal` makes rows for buttons.)
            let size = vec2(ui.available_width(), height);
            ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add_space(ROW_INDENT);
                row_name(ui, RichText::new(text).color(color));
            });
            if i == current && moved {
                hit.scroll_to_me(Some(egui::Align::Center));
            }
            hit.clicked()
        };
        list(ui, "history_list", &mut |ui| {
            // (The first and last rows' bands reach past their text too.)
            let margin = ui.spacing().item_spacing.y / 2.0;
            ui.add_space(margin);
            if row(ui, 0, tl!("(Original)").into()) {
                target = Some(0);
            }
            for (i, l) in done.iter().chain(undone.iter()).enumerate() {
                if row(ui, i + 1, format!("{}. {}", i + 1, crate::i18n::tr_any(l))) {
                    target = Some(i + 1);
                }
            }
            ui.add_space(margin);
        });
        if let Some(t) = target {
            // A paused stroke becomes a step first (and the undone ones are gone then).
            let serial = d.history.serial();
            d.finish_stroke();
            if d.history.serial() != serial {
                d.undo();
            }
            for _ in t..current {
                d.undo();
            }
            for _ in current..t {
                d.redo();
            }
        }
        let limit = d.history.limit;
        footer(ui, &mut |ui| {
            ui.horizontal(|ui| {
                ui.add_enabled(false, egui::Button::new(tl!("Replay")))
                    .on_disabled_hover_text(tl!("Replaying steps is on the roadmap"));
                ui.weak(crate::i18n::trf("{current} of {limit} steps", &[("current", &current.to_string()), ("limit", &limit.to_string())]));
            });
        });
    } else {
        let mut pick = None;
        let (frames, current) = (&d.doc.frames, d.doc.current_frame);
        list(ui, "frames_list", &mut |ui| {
            let bar = bar_room(ui, frames.len(), ui.spacing().interact_size.y);
            for (i, f) in frames.iter().enumerate() {
                let cur = i == current;
                let color = if cur { theme::pal().highlight_text } else { ui.visuals().text_color() };
                let weak = if cur { color } else { theme::pal().text_weak };
                let background = ui.painter().add(egui::Shape::Noop);
                let row = ui.horizontal(|ui| {
                    if row_hit(ui, ("frame_row", i), 0.0, Sense::click()).clicked() {
                        pick = Some(i);
                    }
                    ui.add_space(ROW_INDENT);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(ROW_INDENT + bar);
                        row_name(ui, RichText::new(f.delay.to_string()).color(weak)).on_hover_text(tl!("Frame delay (1/100 s)"));
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            row_name(ui, RichText::new(format!("{}  {}", i + 1, f.name)).color(color));
                        });
                    });
                });
                if cur {
                    let rect = row.response.rect;
                    let band = egui::Shape::rect_filled(rect, theme::row_radius(rect), theme::pal().highlight);
                    ui.painter().set(background, band);
                }
            }
        });
        if let Some(i) = pick {
            d.doc.current_frame = i;
        }
        footer(ui, &mut |ui| {
            ui.weak(tl!("Adding, removing, and timing frames is on the roadmap."));
        });
    }
}

/// Where the text of a frame's or history step's row starts, and how far from its end it stays.
const ROW_INDENT: f32 = 5.0;

/// Height of the Frames and History lists (about eight rows); longer lists scroll.
const LIST_HEIGHT: f32 = 150.0;

/// Height of the line under them (the History's Replay button, the Frames' note).
const FOOTER_HEIGHT: f32 = 32.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_select_pages_as_in_fireworks_cs6() {
        let mut s = vec![0];
        // Ctrl: in and out, nothing shown; one stays.
        assert!(!pick_page(&mut s, 0, 3, true, false) && !pick_page(&mut s, 0, 2, true, false));
        assert_eq!(s, [0, 2, 3]);
        pick_page(&mut s, 0, 0, true, false);
        pick_page(&mut s, 0, 2, true, false);
        pick_page(&mut s, 0, 3, true, false);
        assert_eq!(s, [3]);
        // Shift: from the page shown.
        let mut s = vec![1];
        pick_page(&mut s, 1, 3, false, true);
        assert_eq!(s, [1, 2, 3]);
        pick_page(&mut s, 1, 0, false, true);
        assert_eq!(s, [0, 1, 2, 3]);
        // Plain: only it, shown.
        assert!(pick_page(&mut s, 1, 2, false, false));
        assert_eq!(s, [2]);
        assert!(!pick_page(&mut s, 2, 2, false, false));
    }

    fn plain() -> Element {
        Element::new(ElementKind::Group(Vec::new()))
    }

    fn masked(n: usize) -> Element {
        Element::new(ElementKind::Masked {
            content: (0..n).map(|_| plain()).collect(),
            mask: Box::new(plain()),
            mode: MaskMode::Grayscale,
            cache: None,
            cache_key: 0,
            flags: Default::default(),
        })
    }

    #[test]
    fn rows_are_named_as_in_fireworks_cs() {
        // One masked object takes its content's name; several count as a group.
        let mut one = masked(1);
        if let ElementKind::Masked { content, .. } = &mut one.kind {
            content[0].name = Some("Photo".into());
        }
        assert_eq!(row_label(&one), "Photo");
        assert_eq!(row_label(&masked(3)), "Group: 3 objects");
        let group = Element::new(ElementKind::Group(vec![plain(), plain()]));
        assert_eq!(row_label(&group), "Group: 2 objects");
        let single = Element::new(ElementKind::Group(vec![plain()]));
        assert_eq!(row_label(&single), "Group: 1 object");
        let mut named = masked(3);
        named.name = Some("Banner".into());
        assert_eq!(row_label(&named), "Banner");
    }

    #[test]
    fn masked_objects_and_groups_open() {
        assert!(expandable(&masked(1)));
        assert!(expandable(&Element::new(ElementKind::Group(vec![plain()]))));
        assert!(!expandable(&plain()));
    }

    #[test]
    fn inside_follows_the_child_path() {
        let top = ElementRef::new(1, 2);
        let child = top.child(0).unwrap();
        let grandchild = child.child(3).unwrap();
        assert!(is_inside(child, top));
        assert!(is_inside(grandchild, top));
        assert!(is_inside(grandchild, child));
        assert!(!is_inside(top, top));
        assert!(!is_inside(child, ElementRef::new(1, 3)));
    }

    #[test]
    fn objects_drop_between_rows_at_one_line() {
        use firecraft_doc::{Bitmap, Document};
        let mut d = DocState::new(Document::new(50, 50, 72.0, None));
        for _ in 0..3 {
            let image = firecraft_raster::RgbaImage::new(4, 4, firecraft_raster::Rgba::WHITE);
            d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x: 0, y: 0, image })), "Add");
        }
        let li = d.selection[0].layer;
        d.selection = vec![ElementRef::new(li, 0)];
        // Rows 23 high, 3 apart, the top object first.
        let row = |top: f32, i| (Rect::from_x_y_ranges(0.0..=100.0, top..=top + 23.0), Row::Object(ElementRef::new(li, i)));
        let rows = [row(100.0, 2), row(126.0, 1), row(152.0, 0)];
        let at = |y: f32| match drop_target(&d, &rows, Dragged::Item(Moved::Selection), y) {
            Some(Drop::Item(spot, _, line)) => Some((spot.at, line)),
            _ => None,
        };
        // From the middle of the top row to the middle of the next: one place, one line.
        for y in [113.0, 122.9, 123.0, 124.0, 125.0, 126.0, 137.0] {
            assert_eq!(at(y), Some((2, 124.5)), "at {y}");
        }
        assert_eq!([99.0, 105.0, 140.0, 174.0, 176.0].map(at), [None, Some((3, 100.0)), Some((1, 150.5)), Some((0, 175.0)), None]);
    }
}
