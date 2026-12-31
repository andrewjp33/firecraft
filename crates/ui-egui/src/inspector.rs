//! The Property inspector: one context-sensitive panel for the active tool, the selection or
//! the document (Fireworks MX's signature panel).

use egui::{DragValue, Rect, Sense, Slider, vec2};
use firecraft_doc::{Element, ElementKind};
use firecraft_engine::{LiveTool, MarqueeStyle, Tool};
use firecraft_raster::{AntiAliasStyle, Edge};

use crate::fill_ui;
use crate::fpui::color_picker::{self as cp, ColorChoice, Footer};
use crate::gradient_ui::Target;
use crate::{FireCraftApp, icons, theme};

/// The Tolerance sliders' width: a little longer than egui's 100, so about two values per point.
const TOLERANCE_RAIL: f32 = 150.0;

/// One of the W, H, X and Y fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Geom {
    W,
    H,
    X,
    Y,
}

/// W over H, with X over Y beside them (Fireworks' layout), made in the order W, H, X, Y so Tab
/// goes down the first column and then the second, as in Fireworks. `field` adds each value.
pub(crate) fn geometry_grid(ui: &mut egui::Ui, id: &str, mut field: impl FnMut(&mut egui::Ui, Geom)) {
    ui.push_id(id, |ui| {
        ui.horizontal_top(|ui| {
            for pair in [[Geom::W, Geom::H], [Geom::X, Geom::Y]] {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for g in pair {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let label = match g {
                                Geom::W => tl!("W:"),
                                Geom::H => tl!("H:"),
                                Geom::X => "X:",
                                Geom::Y => "Y:",
                            };
                            ui.add_sized(vec2(14.0, 18.0), egui::Label::new(label));
                            field(ui, g);
                        });
                    }
                });
            }
        });
    });
}

fn header(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let mut open = app.pi_open;
    let _ = theme::group_header(ui, tl!("Properties"), &mut open);
    app.pi_open = open;
}

/// Left column: icon + name, like Fireworks' PI.
fn identity(ui: &mut egui::Ui, title: &str, tool: Option<Tool>, extra: impl FnOnce(&mut egui::Ui)) {
    ui.vertical(|ui| {
        ui.set_width(150.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
            if let Some(t) = tool {
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(r.center(), vec2(20.0, 20.0)),
                    t,
                    true,
                );
            }
            ui.label(egui::RichText::new(crate::i18n::tr_any(title)).size(11.0));
        });
        extra(ui);
    });
    ui.separator();
}

pub(crate) fn edge_combo(ui: &mut egui::Ui, id: &str, edge: &mut Edge) {
    let label = match edge {
        Edge::Hard => tl!("Hard Edge"),
        Edge::AntiAlias => tl!("Anti-alias"),
        Edge::Feather(_) => tl!("Feather"),
    };
    ui.label(tl!("Edge:"));
    crate::theme::combo(id)
        .width(90.0)
        .selected_text(label)
        .show_ui(ui, |ui| {
            let amount = match edge {
                Edge::Feather(a) => *a,
                _ => 10,
            };
            ui.selectable_value(edge, Edge::Hard, tl!("Hard Edge"));
            ui.selectable_value(edge, Edge::AntiAlias, tl!("Anti-alias"));
            ui.selectable_value(edge, Edge::Feather(amount), tl!("Feather"));
        });
    // The amount box is only live for Feather (grayed otherwise), exactly as in Fireworks MX.
    let mut amount = match edge {
        Edge::Feather(a) => *a,
        _ => 0,
    };
    let feather = matches!(edge, Edge::Feather(_));
    if ui
        .add_enabled(feather, DragValue::new(&mut amount).range(0..=250).update_while_editing(false))
        .changed()
    {
        *edge = Edge::Feather(amount);
    }
}

pub fn show(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    header(app, ui);
    if !app.pi_open {
        return;
    }
    ui.add_space(2.0);
    // A window narrower than the row (text's controls are the widest) scrolls it sideways, so
    // the Effects list at its end is never cut off. The panel's height is fixed, so the row
    // never scrolls up and down: a plain mouse wheel scrolls it sideways too. (egui reads that
    // from the Ui around the scroll area; the Effects list inside keeps the usual wheel.)
    ui.scope(|ui| {
        ui.style_mut().always_scroll_the_only_direction = true;
        egui::ScrollArea::horizontal().id_salt("pi_row").auto_shrink([false, true]).show(ui, |ui| {
            ui.style_mut().always_scroll_the_only_direction = false;
            row(app, ui);
        });
    });
}

/// The inspector's controls for the tool and selection, side by side.
fn row(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    ui.horizontal_top(|ui| {
        let tool = app.session.tool;
        let has_selection = app.session.active_doc().is_some_and(|d| !d.selection.is_empty());
        match tool {
            Tool::MagicWand => wand(app, ui),
            Tool::Text => {
                identity(ui, Tool::Text.label(), Some(Tool::Text), |_| {});
                crate::text_tool::inspector(app, ui);
            }
            Tool::Brush => brush(app, ui),
            Tool::Pencil => pencil(app, ui),
            Tool::Eraser => eraser(app, ui),
            Tool::RubberStamp => rubber_stamp(app, ui),
            Tool::PaintBucket => paint_bucket(app, ui),
            Tool::Gradient => gradient_tool(app, ui),
            Tool::ContentFill => content_fill(app, ui),
            Tool::ContentBrush => content_brush(app, ui),
            Tool::NineSlice => crate::nine::inspector(app, ui),
            // The crop box's W, H, X and Y under the Document's name, its hint beside.
            Tool::Crop => {
                document_with(app, ui, true);
                crate::crop_tool::inspector(app, ui);
            }
            // With objects selected, their Property inspector (W, H, X and Y follow the box as it's
            // dragged), as Fireworks MX shows it with the transform tools.
            Tool::Scale | Tool::Skew | Tool::Distort if has_selection => object(app, ui),
            t @ (Tool::Scale | Tool::Skew | Tool::Distort) => crate::transform_tool::inspector(app, ui, t),
            Tool::Marquee | Tool::OvalMarquee | Tool::Lasso | Tool::PolygonLasso | Tool::SelectionBrush => marquee(app, ui, tool),
            Tool::Rectangle | Tool::Ellipse | Tool::Shape(_) | Tool::Line | Tool::Pen if !has_selection => {
                shape_tool(app, ui, tool)
            }
            Tool::Zoom | Tool::Hand => view_tool(ui, tool),
            _ if has_selection => object(app, ui),
            _ => document(app, ui),
        }
    });
}

fn wand(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    identity(ui, tm!("Magic Wand tool"), Some(Tool::MagicWand), |_| {});
    let o = &mut app.session.options;
    let before = (o.tolerance, o.wand_edge, o.aa_style, o.wand_gaps, o.wand_entire_document);
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.label(tl!("Tolerance:"));
            // A rail long enough for each of the 256 values to have its own point.
            ui.spacing_mut().slider_width = TOLERANCE_RAIL;
            crate::theme::slider(ui, theme::precise(Slider::new(&mut o.tolerance, 0..=255)));
            edge_combo(ui, "wand_edge", &mut o.wand_edge);
        });
        ui.horizontal(|ui| {
            // FireCraft addition (see docs/behavior/magic-wand.md): Fireworks MX ties the
            // anti-alias strength to Tolerance; "Smooth" computes real edge coverage instead.
            ui.label(tl!("Anti-alias:"));
            let (smooth, classic) = (tl!("anti-alias", "Smooth"), tl!("anti-alias", "Classic"));
            crate::theme::combo("aa_style")
                .width(crate::theme::combo_width(ui, &[smooth, classic]))
                .selected_text(match o.aa_style {
                    AntiAliasStyle::Smooth => tl!("anti-alias", "Smooth"),
                    AntiAliasStyle::Classic => tl!("anti-alias", "Classic"),
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut o.aa_style, AntiAliasStyle::Smooth, tl!("anti-alias", "Smooth"))
                        .on_hover_text(tl!("Edge coverage from the image itself, independent of Tolerance"));
                    ui.selectable_value(&mut o.aa_style, AntiAliasStyle::Classic, tl!("anti-alias", "Classic"))
                        .on_hover_text(tl!("Bit-compatible with Fireworks MX: edge strength equals Tolerance"));
                });
            ui.add_space(8.0);
            ui.checkbox(&mut o.wand_live, tl!("Live marquee"))
                .on_hover_text(tl!("Changing Tolerance or Edge redoes the selection the Magic Wand just made"));
        });
        ui.horizontal(|ui| {
            // FireCraft's own, both.
            let hint = tl!("Openings up to this many pixels wide count as closed, so the selection doesn't run out through them");
            ui.label(tl!("Close gaps:")).on_hover_text(hint);
            ui.add(DragValue::new(&mut o.wand_gaps).range(0..=999)).on_hover_text(hint);
            ui.add_space(8.0);
            ui.checkbox(&mut o.wand_entire_document, tl!("Use Entire Document"))
                .on_hover_text(tl!("Selects by everything visible, not just by one bitmap"));
        });
    });
    let o = &app.session.options;
    if o.wand_live && (o.tolerance, o.wand_edge, o.aa_style, o.wand_gaps, o.wand_entire_document) != before {
        live_marquee(app, ui, LiveTool::MagicWand);
    }
}

/// The list of blend modes, opening at the `current` one: another one if it was picked.
fn blend_combo(ui: &mut egui::Ui, id: &str, current: firecraft_raster::BlendMode) -> Option<firecraft_raster::BlendMode> {
    let combo = crate::theme::combo(id).width(90.0).selected_text(crate::i18n::tr_any(current.label()));
    blend_list(ui, combo, id, Some(current), &firecraft_raster::BlendMode::ALL)
}

/// The blend modes `modes` in `combo`, in their groups: the Properties panel's list, and Color
/// Fill's.
pub(crate) fn blend_list(
    ui: &mut egui::Ui,
    combo: egui::ComboBox,
    id: &str,
    current: Option<firecraft_raster::BlendMode>,
    modes: &[firecraft_raster::BlendMode],
) -> Option<firecraft_raster::BlendMode> {
    let mut chosen = None;
    combo
        // Fifty modes: as much of them as fits, not egui's usual dozen lines.
        .height(480.0)
        .show_ui(ui, |ui| {
            // Show the current mode when the list opens (its first pass only measures), then leave
            // the scrolling to the user: (pass it opened in, pass it was last shown in).
            let (now, key) = (ui.ctx().cumulative_pass_nr(), egui::Id::unique((id, "blend_list_shown")));
            let opened = ui.data_mut(|d| {
                let since = match d.get_temp::<(u64, u64)>(key) {
                    Some((since, last)) if last + 1 >= now => since,
                    _ => now,
                };
                d.insert_temp(key, (since, now));
                now <= since + 1
            });
            for &m in modes {
                if m.starts_group() {
                    ui.separator();
                }
                let row = ui.selectable_label(Some(m) == current, crate::i18n::tr_any(m.label()));
                if Some(m) == current && opened {
                    row.scroll_to_me_animation(Some(egui::Align::Center), egui::style::ScrollAnimation::none());
                }
                if row.clicked() && Some(m) != current {
                    chosen = Some(m);
                }
            }
        });
    chosen
}

/// Opacity and blend mode, shared by the painting tools.
fn paint_blend(ui: &mut egui::Ui, o: &mut firecraft_engine::PaintOptions) {
    ui.horizontal(|ui| {
        ui.add(DragValue::new(&mut o.opacity).range(0..=100).suffix("%"));
        if let Some(m) = blend_combo(ui, "paint_blend", o.blend) {
            o.blend = m;
        }
    });
}

/// Opacity, blend mode and Preserve Transparency, shared by the painting tools that have it.
fn paint_mix(ui: &mut egui::Ui, o: &mut firecraft_engine::PaintOptions) {
    ui.vertical(|ui| {
        paint_blend(ui, o);
        ui.checkbox(&mut o.preserve_transparency, tl!("Preserve Transparency"));
    });
}

fn brush(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    identity(ui, Tool::Brush.label(), Some(Tool::Brush), |_| {});
    crate::stroke_panel::show(app, ui, crate::stroke_panel::Target::Tool);
    ui.separator();
    paint_mix(ui, &mut app.session.options.paint);
}

fn pencil(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    identity(ui, Tool::Pencil.label(), Some(Tool::Pencil), |_| {});
    let o = &mut app.session.options;
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            icons::glyph(ui, icons::Glyph::Pencil, 16.0);
            let footer = Footer::Stroke {
                placement: None,
                enabled: false,
                options: false,
            };
            match cp::color_box(ui, "pencil_color", vec2(22.0, 14.0), o.stroke, footer) {
                Some(ColorChoice::Color(c)) => o.stroke = Some(cp::to_rgba(c)),
                Some(ColorChoice::None) => o.stroke = None,
                _ => {}
            }
        });
        ui.checkbox(&mut o.paint.pencil_anti_alias, tl!("Anti-Aliased"))
            .on_hover_text(tl!("Smooths the edges of the lines you draw"));
        ui.checkbox(&mut o.paint.pencil_auto_erase, tl!("Auto Erase"))
            .on_hover_text(tl!("Pressing on a pixel of the stroke color draws in the fill color"));
    });
    ui.separator();
    paint_mix(ui, &mut o.paint);
}

/// The size of the Eraser's or Rubber Stamp's tip.
fn tip_size(ui: &mut egui::Ui, size: &mut u32) {
    // Fireworks MX takes sizes typed up to 999 (5000 became 999; measured 2026-11-28);
    // its slider, and dragging here, stop at 100.
    let before = *size;
    let resp = ui.add(DragValue::new(size).range(1..=999));
    *size = crate::fpui::fields::cap_drag(&resp, f64::from(before), f64::from(*size), 100.0) as u32;
}

/// Fireworks MX's fields for it, in its places.
fn rubber_stamp(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    identity(ui, Tool::RubberStamp.label(), Some(Tool::RubberStamp), |_| {});
    let o = &mut app.session.options.paint;
    egui::Grid::new("stamp_tip").num_columns(2).show(ui, |ui| {
        ui.label(tl!("Size:"));
        tip_size(ui, &mut o.stamp_size);
        ui.end_row();
        ui.label(tl!("Edge:"));
        ui.add(DragValue::new(&mut o.stamp_edge).range(0..=100).suffix("%"));
        ui.end_row();
    });
    ui.vertical(|ui| {
        ui.checkbox(&mut o.stamp_aligned, tl!("Source Aligned"))
            .on_hover_text(tl!("The source moves along with the pointer from stroke to stroke; otherwise every stroke copies from the same place again"));
        ui.checkbox(&mut o.stamp_entire_document, tl!("Use Entire Document"))
            .on_hover_text(tl!("Copies from everything visible, not just from the bitmap you paint on"));
        ui.weak(if app.session.stamp.is_set() {
            tl!("Alt+click to copy from another place")
        } else {
            tl!("Click where to copy from")
        });
    });
    ui.separator();
    paint_blend(ui, o);
}

fn eraser(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    identity(ui, Tool::Eraser.label(), Some(Tool::Eraser), |_| {});
    let o = &mut app.session.options.paint;
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.label(tl!("Size:"));
            tip_size(ui, &mut o.eraser_size);
            ui.selectable_value(&mut o.eraser_round, true, tl!("Round"));
            ui.selectable_value(&mut o.eraser_round, false, tl!("Square"));
        });
        ui.horizontal(|ui| {
            ui.label(tl!("Edge:"));
            ui.add(DragValue::new(&mut o.eraser_edge).range(0..=100).suffix("%"));
            ui.label(tl!("Opacity:"));
            ui.add(DragValue::new(&mut o.eraser_opacity).range(0..=100).suffix("%"));
        });
    });
}

fn paint_bucket(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    identity(ui, Tool::PaintBucket.label(), Some(Tool::PaintBucket), |_| {});
    // The tools' fill, as the shape tools and the Tools panel show it (Fireworks MX's Paint
    // Bucket fills with all of it: gradient, pattern and texture too).
    ui.vertical(|ui| {
        tool_fill_row(app, ui);
        tool_texture_row(app, ui);
    });
    ui.separator();
    fill_area_fields(ui, "bucket", &mut app.session.options.paint);
    ui.separator();
    paint_mix(ui, &mut app.session.options.paint);
}

/// What the Paint Bucket and the Gradient tool fill on a bitmap (they share it, as in Fireworks
/// MX): the tolerance and edge of the similar pixels taken, or the whole pixel selection.
fn fill_area_fields(ui: &mut egui::Ui, id: &str, paint: &mut firecraft_engine::PaintOptions) {
    let selection = &mut paint.bucket_fill_selection;
    area_fields(ui, id, &mut paint.bucket_tolerance, &mut paint.bucket_edge, selection);
}

/// The fields themselves, which Content-Aware Fill has too, with a Fill Selection of its own.
fn area_fields(ui: &mut egui::Ui, id: &str, tolerance: &mut u8, edge: &mut Edge, fill_selection: &mut bool) {
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.label(tl!("Tolerance:"));
            // A rail long enough for each of the 256 values to have its own point.
            ui.spacing_mut().slider_width = TOLERANCE_RAIL;
            crate::theme::slider(ui, theme::precise(Slider::new(tolerance, 0..=255)));
        });
        ui.horizontal(|ui| {
            edge_combo(ui, &format!("{id}_edge"), edge);
            ui.checkbox(fill_selection, tl!("Fill Selection"))
                .on_hover_text(tl!("Fill the whole pixel selection instead of the similar pixels in it"));
        });
    });
}

fn marquee(app: &mut FireCraftApp, ui: &mut egui::Ui, tool: Tool) {
    // Fireworks MX shows the marquee's bounds under the tool's name (with no marquee, the
    // selection's). Typing there scales or moves the selected pixels in Fireworks (a floating
    // "Transform"); FireCraft has no floating pixels yet, so they only show (docs/roadmap.md).
    let bounds = app.session.active_doc().and_then(|d| {
        let origin = d.symbol_link.map_or((0.0, 0.0), |l| l.offset);
        let b = match &d.pixels {
            Some(p) => p.mask.bounds().map(|(x, y, w, h)| {
                ((p.x + i64::from(x)) as f64, (p.y + i64::from(y)) as f64, f64::from(w), f64::from(h))
            }),
            None => d.selection_bounds(),
        };
        b.map(|(x, y, w, h)| firecraft_engine::covered_pixels((x - origin.0, y - origin.1, w, h)))
    });
    identity(ui, tool.label(), Some(tool), |ui| {
        let Some((x, y, w, h)) = bounds else { return };
        geometry_grid(ui, "marquee_geom", |ui, g| {
            let mut v = match g {
                Geom::W => w,
                Geom::H => h,
                Geom::X => x,
                Geom::Y => y,
            };
            ui.add_enabled(false, DragValue::new(&mut v))
                .on_disabled_hover_text(tl!("The selection's bounds. Scaling or moving the selected pixels from here isn't built yet."));
        });
    });
    if tool == Tool::SelectionBrush {
        selection_brush_options(app, ui);
        return;
    }
    // The Lasso and Polygon Lasso have only the Edge (Fireworks MX), their own and shared.
    let lasso = matches!(tool, Tool::Lasso | Tool::PolygonLasso);
    if lasso {
        lasso_options(app, ui);
        return;
    }
    let live_tool = match tool {
        Tool::Marquee => Some(LiveTool::Marquee),
        Tool::OvalMarquee => Some(LiveTool::OvalMarquee),
        _ => None,
    };
    let selected = app.session.active_doc().is_some_and(|d| d.pixels.is_some());
    let o = &mut app.session.options;
    let edge = o.marquee_edge;
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            if live_tool.is_some() {
                ui.label(tl!("Style:"));
                crate::theme::combo("marquee_style")
                    .width(90.0)
                    .selected_text(crate::i18n::tr_any(o.marquee_style.label()))
                    .show_ui(ui, |ui| {
                        for st in MarqueeStyle::ALL {
                            ui.selectable_value(&mut o.marquee_style, st, crate::i18n::tr_any(st.label()));
                        }
                    });
            }
            edge_combo(ui, "marquee_edge", &mut o.marquee_edge);
        });
        if live_tool.is_some() {
            ui.horizontal(|ui| {
                // Width and height: the ratio's parts or the fixed size; grayed with 0 for Normal
                // (Fireworks MX).
                let mut none = (0, 0);
                let (pair, tip) = match o.marquee_style {
                    MarqueeStyle::Normal => (&mut none, ""),
                    MarqueeStyle::FixedRatio => (&mut o.marquee_ratio, tl!("ratio")),
                    MarqueeStyle::FixedSize => (&mut o.marquee_size, tl!("in pixels")),
                };
                let on = o.marquee_style != MarqueeStyle::Normal;
                let max = crate::tool_settings::MARQUEE_MAX;
                for (glyph, v, what) in [(icons::Glyph::ArrowsH, &mut pair.0, tl!("Width")), (icons::Glyph::ArrowsV, &mut pair.1, tl!("Height"))] {
                    icons::glyph(ui, glyph, 16.0);
                    let range = if on { 1..=max } else { 0..=0 };
                    ui.add_enabled(on, DragValue::new(v).range(range).update_while_editing(false))
                        .on_hover_text(format!("{what} ({tip})"));
                }
                ui.add_space(8.0);
                ui.checkbox(&mut o.marquee_live, tl!("Live marquee"))
                    .on_hover_text(tl!("Changing the Edge redoes the selection this tool just made"));
            });
        }
        // With nothing selected there is nothing to combine with: the keys shape the box.
        ui.weak(if selected || o.marquee_style != MarqueeStyle::Normal {
            tl!("Shift: add to selection   Alt: subtract   Shift+Alt: intersect")
        } else {
            tl!("Shift: square   Alt: from the center")
        });
    });
    if let Some(t) = live_tool
        && app.session.options.marquee_live
        && app.session.options.marquee_edge != edge
    {
        live_marquee(app, ui, t);
    }
}

/// The Selection Brush's tip, as the other brushes'.
fn selection_brush_options(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let o = &mut app.session.options;
    ui.vertical(|ui| {
        egui::Grid::new("selection_brush_tip").num_columns(2).show(ui, |ui| {
            ui.label(tl!("Size:"));
            ui.horizontal(|ui| {
                tip_size(ui, &mut o.selection_brush_size);
                ui.selectable_value(&mut o.selection_brush_round, true, tl!("Round"));
                ui.selectable_value(&mut o.selection_brush_round, false, tl!("Square"));
            });
            ui.end_row();
            ui.label(tl!("Edge:"));
            ui.add(DragValue::new(&mut o.selection_brush_edge).range(0..=100).suffix("%"));
            ui.end_row();
        });
        ui.weak(tl!("Drag: add to selection   Alt: subtract   Shift: straight line"));
    });
}

/// The Lasso and Polygon Lasso's Edge (Anti-alias by default, as the other selection tools) and Live
/// marquee.
fn lasso_options(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let o = &mut app.session.options;
    let edge = o.lasso_edge;
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            edge_combo(ui, "lasso_edge", &mut o.lasso_edge);
            ui.add_space(8.0);
            ui.checkbox(&mut o.lasso_live, tl!("Live marquee"))
                .on_hover_text(tl!("Changing the Edge redoes the selection this tool just made"));
        });
        ui.weak(tl!("Shift: add to selection   Alt: subtract   Shift+Alt: intersect"));
    });
    if app.session.options.lasso_live && app.session.options.lasso_edge != edge {
        live_marquee(app, ui, LiveTool::Lasso);
    }
}

/// Live marquee (Fireworks CS3 and later): `tool`'s settings changed this frame, so redo the
/// selection it just made with them. Changes while one press drags a slider or number amend a
/// single undo step.
fn live_marquee(app: &mut FireCraftApp, ui: &egui::Ui, tool: LiveTool) {
    let id = egui::Id::unique("live_marquee_press");
    let press = ui.input(|i| i.pointer.press_start_time());
    let last: Option<Option<f64>> = ui.data(|m| m.get_temp(id));
    let amend = press.is_some() && last == Some(press);
    ui.data_mut(|m| m.insert_temp(id, press));
    let opts = app.session.options.clone();
    if let Some(d) = app.session.active_doc_mut() {
        d.live_reselect(tool, &opts, amend);
    }
}

/// The fill row of the tools that draw shapes: its box and Fill Options.
fn tool_fill_row(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        icons::glyph(ui, icons::Glyph::Bucket, 16.0);
        let special = app
            .session
            .options
            .new_fill((0.0, 0.0, 64.0, 64.0))
            .filter(|f| !fill_ui::is_plain(f));
        match &special {
            Some(f) => {
                let resp = fill_ui::swatch(ui, vec2(22.0, 14.0), f);
                if resp.clicked() {
                    fill_ui::open(app, Target::ToolFill, f, &resp, egui::Id::unique("tool_fill"));
                }
            }
            None => {
                let o = &mut app.session.options;
                match cp::color_box_at(
                    ui,
                    "tool_fill",
                    vec2(22.0, 14.0),
                    o.fill,
                    Footer::Fill { kinds: true },
                ) {
                    (Some(ColorChoice::Color(c)), _) => o.fill = Some(cp::to_rgba(c)),
                    (Some(ColorChoice::None), _) => o.fill = None,
                    (Some(kind), r) => fill_ui::footer_kind(app, Target::ToolFill, kind, r, egui::Id::unique("tool_fill")),
                    (None, _) => {}
                }
            }
        }
        let o = &app.session.options;
        let label = if o.fill.is_none() {
            tm!("None")
        } else {
            firecraft_engine::fill_label(&o.fill_category)
        };
        if let Some(pick) = fill_ui::fill_options(ui, "fill_kind", label, false) {
            fill_ui::choose(app, Target::ToolFill, pick);
        }
    });
}

/// The tools' fill texture: its name, amount and Transparent (as a selected path's).
fn tool_texture_row(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let o = &app.session.options;
    let has = o.fill.is_some();
    let name = o.fill_texture.as_ref().map(|t| t.name.clone()).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.add_enabled(has, egui::Label::new(tl!("Texture:")));
        if let Some(t) = crate::stroke_panel::texture_picker(app, ui, crate::stroke_panel::TextureSlot::Fill, &name, has) {
            app.session.options.fill_texture = Some(t);
        }
        let o = &mut app.session.options;
        let mut pct = (o.fill_texture_amount as f64 / 10.0).round();
        if ui
            .add_enabled(has, DragValue::new(&mut pct).range(0.0..=100.0).max_decimals(0).suffix("%"))
            .changed()
        {
            o.fill_texture_amount = (pct.round() as u16).min(100) * 10;
        }
        ui.add_enabled(has, egui::Checkbox::new(&mut o.fill_texture_transparent, tl!("Transparent")))
            .on_hover_text(tl!("The texture makes the fill transparent instead of lighter"));
    });
}

fn gradient_tool(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    identity(ui, Tool::Gradient.label(), Some(Tool::Gradient), |_| {});
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            icons::glyph(ui, icons::Glyph::Bucket, 16.0);
            let g = app.session.options.tool_gradient();
            let resp = crate::gradient_ui::swatch(ui, vec2(22.0, 14.0), &g);
            if resp.clicked() {
                crate::gradient_ui::open(app, Target::GradientTool, &resp);
            }
            let o = &mut app.session.options;
            // The kind of the tools' fill gradient it uses.
            let kind = if o.fill_gradient.is_some() { &o.fill_category } else { &o.gradient_category };
            let label = firecraft_engine::fill_label(kind);
            if let Some(fill_ui::FillPick::Category(c)) =
                fill_ui::fill_options(ui, "gradient_tool_kind", label, true)
                && firecraft_raster::gradient::GradientKind::from_category(c).is_some()
            {
                o.gradient_category = c.to_owned();
                o.set_fill_category(c);
            }
        });
        tool_texture_row(app, ui);
        ui.weak(tl!("Click to fill, drag to set the gradient's start and direction."));
    });
    ui.separator();
    fill_area_fields(ui, "gradient", &mut app.session.options.paint);
    ui.separator();
    paint_mix(ui, &mut app.session.options.paint);
}

fn content_fill(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    identity(ui, Tool::ContentFill.label(), Some(Tool::ContentFill), |_| {});
    let paint = &mut app.session.options.paint;
    ui.vertical(|ui| {
        area_fields(
            ui,
            "content_fill",
            &mut paint.bucket_tolerance,
            &mut paint.bucket_edge,
            &mut paint.aware_fill_selection,
        );
        ui.horizontal(|ui| {
            ui.label(tl!("Expand:"));
            ui.add(DragValue::new(&mut paint.aware_expand).range(crate::tool_settings::AWARE_EXPAND))
                .on_hover_text(tl!("Also replace this many pixels around the similar ones, for their soft edge"));
        });
    });
    ui.separator();
    aware_fields(ui, paint);
}

/// What the Content-Aware tools have in common.
fn aware_fields(ui: &mut egui::Ui, paint: &mut firecraft_engine::PaintOptions) {
    ui.vertical(|ui| {
        ui.checkbox(&mut paint.aware_entire_document, tl!("Use Entire Document"))
            .on_hover_text(tl!("Copies from everything visible, not just from the bitmap you fill. Without a bitmap to fill, the result goes into a new one."));
        ui.checkbox(&mut paint.aware_match_colors, tl!("Match Colors"))
            .on_hover_text(tl!("Evens out slight color steps where the copied parts meet. Without it only exact copies are made, so no new colors appear."));
        // They give the Lasso (`canvas::alt_shift_tool`).
        ui.weak(tl!("Shift: add to selection   Alt: subtract   Shift+Alt: intersect"));
    });
}

/// The Content-Aware Brush: its tip as the Rubber Stamp's.
fn content_brush(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    identity(ui, Tool::ContentBrush.label(), Some(Tool::ContentBrush), |_| {});
    let paint = &mut app.session.options.paint;
    egui::Grid::new("content_brush_tip").num_columns(2).show(ui, |ui| {
        ui.label(tl!("Size:"));
        tip_size(ui, &mut paint.aware_size);
        ui.end_row();
        ui.label(tl!("Edge:"));
        ui.add(DragValue::new(&mut paint.aware_edge).range(0..=100).suffix("%"));
        ui.end_row();
    });
    ui.separator();
    ui.vertical(|ui| {
        ui.checkbox(&mut paint.aware_fill_transparent, tl!("Fill Transparent Pixels"))
            .on_hover_text(tl!("Also fills the transparent pixels you brush over. Without it they stay transparent, so cut-out shapes keep their edges."));
        ui.checkbox(&mut paint.aware_refine, tl!("Refine on Pause"))
            .on_hover_text(tl!("Fills the whole area again when you pause or let go, which usually looks cleaner. Without it you keep what you saw while dragging."));
    });
    ui.separator();
    aware_fields(ui, paint);
}

/// A selected fill's Edge: Hard Edge, Anti-Alias or Feather and its amount.
fn fill_edge_row(ui: &mut egui::Ui, d: &mut firecraft_engine::DocState, anti_alias: bool, feather: u16) {
    ui.horizontal(|ui| {
        ui.label(tl!("Edge:"));
        let label = if feather > 0 {
            "Feather"
        } else if anti_alias {
            "Anti-Alias"
        } else {
            "Hard Edge"
        };
        crate::theme::combo("fill_edge")
            .width(90.0)
            .selected_text(crate::i18n::tr_any(label))
            .show_ui(ui, |ui| {
                if ui.selectable_label(label == "Hard Edge", tl!("Hard Edge")).clicked() {
                    d.set_fill_edge(false, 0, false);
                }
                if ui.selectable_label(label == "Anti-Alias", tl!("Anti-Alias")).clicked() {
                    d.set_fill_edge(true, 0, false);
                }
                // A newly feathered edge is 10 pixels wide (Fireworks MX).
                if ui.selectable_label(label == "Feather", tl!("Feather")).clicked() && feather == 0 {
                    d.set_fill_edge(true, 10, false);
                }
            });
        let mut amount = feather as f32;
        let resp = ui.add_enabled(
            feather > 0,
            DragValue::new(&mut amount).range(0.0..=100.0).max_decimals(0),
        );
        value_drag(d, &resp, tm!("Fill Edge"), |d, live| {
            d.set_fill_edge(true, amount as u16, live)
        });
    });
}

fn shape_tool(app: &mut FireCraftApp, ui: &mut egui::Ui, tool: Tool) {
    identity(ui, tool.label(), Some(tool), |_| {});
    ui.vertical(|ui| {
        tool_fill_row(app, ui);
        tool_texture_row(app, ui);
        // Below the fill, as a selected rectangle's.
        if tool == Tool::Rectangle {
            let o = &mut app.session.options;
            ui.horizontal(|ui| {
                ui.label(tl!("Rectangle roundness:"));
                let mut pct = o.roundness * 100.0;
                if ui
                    .add(
                        DragValue::new(&mut pct)
                            .range(0.0..=100.0)
                            .max_decimals(0)
                            .suffix("%"),
                    )
                    .changed()
                {
                    o.roundness = (pct / 100.0).clamp(0.0, 1.0);
                }
            });
        }
    });
    // Fireworks CS's stroke controls (FirePixel's layout).
    ui.separator();
    crate::stroke_panel::show(app, ui, crate::stroke_panel::Target::Tool);
}

/// A value field in the Property inspector: changes apply as it's dragged and one History state
/// is recorded on mouse up, as in Fireworks. `apply` gets whether this is part of a drag.
pub(crate) fn value_drag(
    d: &mut firecraft_engine::DocState,
    resp: &egui::Response,
    label: &str,
    apply: impl FnOnce(&mut firecraft_engine::DocState, bool),
) {
    if resp.drag_started() {
        d.begin_live_edit(label);
    }
    if resp.changed() {
        apply(d, resp.dragged() || resp.drag_stopped());
    }
    if resp.drag_stopped() {
        d.commit_live_edit();
    }
}

/// A selected mask's settings: Mask: Path outline / Grayscale and "Show fill and stroke" for a
/// vector mask, Mask: Alpha channel / Grayscale for a bitmap mask (Fireworks MX's names).
fn mask_fields(app: &mut FireCraftApp, ui: &mut egui::Ui, owner: firecraft_engine::ElementRef) {
    use firecraft_doc::MaskMode;
    let Some(d) = app.session.active_doc_mut() else { return };
    let Some((mode, flags, bitmap)) = d.mask_settings(owner) else { return };
    ui.vertical(|ui| {
        let mut chosen = mode;
        ui.label(tl!("Mask:"));
        let outline = if bitmap { MaskMode::Alpha } else { MaskMode::PathOutline };
        let outline_name = if bitmap { tl!("Alpha channel") } else { tl!("Path outline") };
        let outline_tip = if bitmap {
            tl!("The mask shows the objects where it is opaque")
        } else {
            tl!("The mask shows the objects inside its path, ignoring its fill and stroke")
        };
        ui.radio_value(&mut chosen, outline, outline_name).on_hover_text(outline_tip);
        ui.radio_value(&mut chosen, MaskMode::Grayscale, tl!("Grayscale"))
            .on_hover_text(tl!("The mask shows the objects by its brightness: white shows, black hides"));
        if chosen != mode {
            d.set_mask_mode(owner, chosen);
        }
        if !bitmap {
            let mut show = flags.show_attrs;
            if ui
                .add_enabled(mode == MaskMode::PathOutline, egui::Checkbox::new(&mut show, tl!("Show fill and stroke")))
                .on_hover_text(tl!("Draw the mask path's fill and stroke under the objects"))
                .changed()
            {
                d.set_mask_show_attrs(owner, show);
            }
        }
        // A one-off action, not a setting: the file keeps no "inverted" flag, so it looks the
        // same in Fireworks.
        let tip = if bitmap {
            tl!("Invert the mask: what it shows is hidden and the rest shows. Press again to invert back")
        } else {
            tl!("Invert the mask: what it shows is hidden and the rest shows. A vector mask becomes a \
             bitmap mask (pixels can't invert a path). Press again to invert back")
        };
        if ui.button(tl!("Invert")).on_hover_text(tip).clicked() {
            d.invert_mask(owner);
        }
    });
}

/// What W, H, X and Y show for an object's real (possibly sub-pixel) box: the whole pixels it
/// covers, partly covered ones included ([`firecraft_engine::covered_pixels`]), the same box the
/// canvas outlines when it's selected. A typed value applies as a change from the shown one
/// (`real + (typed - shown)`). Keep this (the user relies on it; docs/behavior/objects.md
/// "Sub-pixel steps from the Property inspector"):
/// * whole numbers move or resize by whole pixels, so a sub-pixel edge keeps its look (40.4
///   wide shows 41; typing 45 makes it 44.4);
/// * a fraction adds a sub-pixel step: 50 wide, typing 50.1 makes it 50.1 (a faint right edge;
///   shows 51), then typing 51.9 adds the rest: exactly 51, a solid edge. X and Y the same.
fn from_shown(real: f64, shown: f64, typed: f64) -> f64 {
    real + (typed - shown)
}

/// The Property inspector's title and its tool button for the selection: an Auto Shape (`shape`),
/// `count` objects, a mask, or what `paint` is.
fn object_title(shape: Option<&Element>, paint: Option<&Element>, count: usize, mask: bool, animation: bool) -> (String, Option<Tool>) {
    match paint.map(|e| &e.kind) {
        _ if let Some(s) = shape => {
            let tool = firecraft_doc::auto_shape::kind(s).map_or(Tool::Pointer, Tool::Shape);
            (shape_label(s), Some(tool))
        }
        _ if count > 1 => (crate::i18n::trn(count as u64, "{n} object", "{n} objects"), Some(Tool::Pointer)),
        // A mask selected from the Layers panel (Fireworks CS's names).
        Some(ElementKind::Bitmap(_)) if mask => (tl!("Bitmap mask").into(), Some(Tool::Marquee)),
        Some(_) if mask => (tl!("Vector mask").into(), Some(Tool::Pointer)),
        Some(ElementKind::Bitmap(_)) => (tl!("Bitmap").into(), Some(Tool::Marquee)),
        Some(ElementKind::Path(p)) if p.rect.is_some() => (tl!("Rectangle").into(), Some(Tool::Rectangle)),
        Some(ElementKind::Path(p)) if p.contours.iter().all(|c| c.closed) => (tl!("Path").into(), Some(Tool::Pen)),
        Some(ElementKind::Path(_)) => (tl!("Path").into(), Some(Tool::Line)),
        Some(ElementKind::Text(_)) => (tl!("Text").into(), Some(Tool::Text)),
        Some(ElementKind::Group(_)) => (tl!("Group").into(), Some(Tool::Pointer)),
        Some(ElementKind::Masked { content, .. }) => (crate::i18n::trn(content.len() as u64, "Group: {n} object", "Group: {n} objects"), Some(Tool::Pointer)),
        Some(ElementKind::Instance { .. }) if animation => (tl!("Animation").into(), Some(Tool::Pointer)),
        Some(ElementKind::Instance { name, .. }) => (crate::i18n::trf("Symbol: {name}", &[("name", name.as_str())]), Some(Tool::Pointer)),
        Some(ElementKind::Other { kind, .. }) => (kind.clone(), Some(Tool::Slice)),
        None => ("".into(), None),
    }
}

/// An Auto Shape's name as the Layers panel and the Property inspector show it, Fireworks CS's way:
/// "Star Auto Shape".
pub(crate) fn shape_label(el: &firecraft_doc::Element) -> String {
    let name = firecraft_doc::auto_shape::name(el).unwrap_or_default();
    crate::i18n::trf("{name} Auto Shape", &[("name", crate::i18n::tr_any(name))])
}

/// A number field for a value of the selected objects: `range` limits what is typed or dragged, not
/// what they have. (egui otherwise puts a value past it back into the range at once, which changed the
/// object just by selecting it, again after each Undo: circles_hi_bs3_rot2_fc.png's inner symbol,
/// 31112 pixels high with its transparent corners.)
pub(crate) fn limited<N: egui::emath::Numeric>(value: &mut N, range: std::ops::RangeInclusive<N>) -> DragValue<'_> {
    DragValue::new(value).range(range).clamp_existing_to_range(false)
}

/// The largest W or H the Property inspector takes.
const MAX_SIZE: f64 = 30_000.0;

/// What a drag on W or H scales from: the selected objects, their bounds, and the box shown, when
/// it began.
type ResizeStart = (Vec<(firecraft_engine::ElementRef, firecraft_doc::Element)>, (f64, f64, f64, f64), (f64, f64, f64, f64));

fn object(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    let Some(d) = app.session.active_doc() else { return };
    let count = d.selection.len();
    let first = d.selection.first().and_then(|r| d.element(*r)).cloned();
    // What the fill, stroke and text controls show: a masked object holding one object is that
    // object (Fireworks MX); its opacity, blending and effects are the masked object's. An Auto
    // Shape shows its first path's, and its fill and stroke change all its paths (Fireworks CS).
    let shape = match d.selection.as_slice() {
        [r] => d.element(d.paint_ref(*r)).filter(|e| firecraft_doc::auto_shape::name(e).is_some()).cloned(),
        _ => None,
    };
    let paint = match d.selection.as_slice() {
        [r] => d.element(d.paint_shown(*r)).cloned(),
        _ => first.clone(),
    };
    let animation = d.selected_animation().map(|(_, a)| a);
    // An animation symbol shows its whole motion (Fireworks MX).
    // Several objects: the box around them all (Fireworks MX).
    // A transform tool's box being dragged: its bounds, live.
    let dragging = crate::transform_tool::dragged_bounds(&app.transform, d);
    // Text: its block grown by 4 px (Fireworks MX's X, Y, W and H for text).
    let bounds = dragging
        .or_else(|| d.animation_bounds())
        .or_else(|| d.selection_inspector_bounds());
    // What the fields show of them: whole pixels, a symbol's as it is drawn.
    let shown = match dragging {
        Some(b) => Some(crate::transform_tool::dragged_shown(&app.transform, d).unwrap_or_else(|| firecraft_engine::covered_pixels(b))),
        None => d.animation_bounds().map(firecraft_engine::covered_pixels).or_else(|| d.selection_shown_box()),
    };
    let mask = count == 1 && d.selection.first().is_some_and(|r| r.is_mask());
    let (title, tool) = object_title(shape.as_ref(), paint.as_ref(), count, mask, animation.is_some());
    let mut moved: Vec<(f64, f64, egui::Response)> = Vec::new();
    // W/H typed or dragged: (height?, new size, field).
    let mut sized: Vec<(bool, f64, egui::Response)> = Vec::new();
    // An animation's W/H cover its whole motion, which scaling the instance doesn't map onto.
    let resizable = animation.is_none();
    // In the Symbol Editor positions are the symbol's own (0,0 = its origin), as in Fireworks.
    let origin = d.symbol_link.map_or((0.0, 0.0), |l| l.offset);
    identity(ui, &title, tool, |ui| {
        if let Some((sx, sy, sw, sh)) = shown {
            let (sx, sy) = (sx - origin.0, sy - origin.1);
            let (mut nx, mut ny) = (sx, sy);
            let (mut nw, mut nh) = (sw.max(1.0), sh.max(1.0));
            // Typed values apply on Enter (or leaving the field), not at every keystroke: typing
            // 120 would otherwise scale to 1, 12 and 120, resampling a bitmap three times.
            geometry_grid(ui, "pi_geom", |ui, g| match g {
                Geom::W => {
                    let resp = ui
                        .add_enabled(resizable, limited(&mut nw, 1.0..=MAX_SIZE).update_while_editing(false))
                        .on_hover_text(tl!("Width: scales the selection, keeping its left side"));
                    sized.push((false, nw, resp));
                }
                Geom::H => {
                    let resp = ui
                        .add_enabled(resizable, limited(&mut nh, 1.0..=MAX_SIZE).update_while_editing(false))
                        .on_hover_text(tl!("Height: scales the selection, keeping its top"));
                    sized.push((true, nh, resp));
                }
                Geom::X => {
                    let resp = ui.add(DragValue::new(&mut nx).update_while_editing(false));
                    moved.push((nx - sx, 0.0, resp));
                }
                Geom::Y => {
                    let resp = ui.add(DragValue::new(&mut ny).update_while_editing(false));
                    moved.push((0.0, ny - sy, resp));
                }
            });
        }
    });
    if let Some(d) = app.session.active_doc_mut() {
        // X and Y change by the typed amount from the shown position (see
        // `from_shown`): a sub-pixel place keeps its look, and a typed fraction moves by it, in
        // bitmaps and symbols too. Fireworks MX names the step
        // "Transform", as for W and H.
        for (dx, dy, resp) in &moved {
            value_drag(d, resp, tm!("Transform"), |d, live| {
                if live {
                    d.move_selection_live(*dx, *dy);
                } else {
                    d.move_selection_exact(*dx, *dy, tm!("Transform"));
                }
            });
        }
        // A drag on W or H scales the objects as they were when it began, so the bitmaps are
        // resampled once, not once per step.
        let start_id = egui::Id::unique("pi_resize_start");
        for (height, value, resp) in &sized {
            if resp.drag_started()
                && let Some((b, s)) = bounds.zip(shown)
            {
                let start = std::sync::Arc::new((d.selected_elements(), b, s));
                ui.data_mut(|m| m.insert_temp(start_id, start));
            }
            value_drag(d, resp, tm!("Transform"), |d, live| {
                let start = if live {
                    ui.data(|m| m.get_temp::<std::sync::Arc<ResizeStart>>(start_id))
                } else {
                    bounds.zip(shown).map(|(b, s)| std::sync::Arc::new((d.selected_elements(), b, s)))
                };
                if let Some(start) = start {
                    let (originals, from, (_, _, sw, sh)) = &*start;
                    // The typed amount from the shown size (pixels covered), as X and Y
                    // (`from_shown`).
                    let size = if *height {
                        (from.2, from_shown(from.3, sh.max(1.0), *value))
                    } else {
                        (from_shown(from.2, sw.max(1.0), *value), from.3)
                    };
                    d.resize_from(originals, *from, size, live);
                }
            });
            if resp.drag_stopped() {
                ui.data_mut(|m| m.remove::<std::sync::Arc<ResizeStart>>(start_id));
            }
        }
    }
    if let Some(a) = animation {
        animation_fields(app, ui, a);
        ui.separator();
    }
    // A symbol instance: edit its symbol, or turn it back into objects.
    if count == 1
        && let Some(ElementKind::Instance { symbol, .. }) = paint.as_ref().map(|e| &e.kind)
    {
        let id = *symbol;
        ui.vertical(|ui| {
            if ui
                .button(tl!("Edit Symbol..."))
                .on_hover_text(tl!("Open the symbol in the Symbol Editor (or double-click the instance)"))
                .clicked()
            {
                let i = app.session.active;
                app.session.edit_symbol(i, id);
            }
            let can = app.session.active_doc().is_some_and(firecraft_engine::DocState::can_break_apart);
            if ui
                .add_enabled(can, egui::Button::new(tl!("Break Apart")))
                .on_hover_text(tl!("Replace the instance with the symbol's objects"))
                .clicked()
                && let Some(d) = app.session.active_doc_mut()
            {
                d.break_apart();
            }
        });
        ui.separator();
    }
    // A selected mask: its mode and "Show fill and stroke" (Fireworks MX/CS).
    if let Some(owner) = app
        .session
        .active_doc()
        .and_then(|d| d.selection.first().copied().filter(|r| mask && r.is_mask()))
        .and_then(|r| app.session.active_doc()?.mask_owner(r))
    {
        mask_fields(app, ui, owner);
        ui.separator();
    }
    if matches!(paint.as_ref().map(|e| &e.kind), Some(ElementKind::Text(_))) && !mask {
        crate::text_tool::inspector(app, ui);
    }
    // Fill/stroke of a single path.
    let mut fill_choice: Option<Option<firecraft_raster::Rgba>> = None;
    let is_path = matches!(paint.as_ref().map(|e| &e.kind), Some(ElementKind::Path(_)));
    if let Some(ElementKind::Path(p)) = paint.as_ref().map(|e| &e.kind) {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                icons::glyph(ui, icons::Glyph::Bucket, 16.0);
                match p.fill.as_ref().filter(|f| !fill_ui::is_plain(f)) {
                    Some(f) => {
                        let resp = fill_ui::swatch(ui, vec2(22.0, 14.0), f);
                        if resp.clicked() {
                            fill_ui::open(app, Target::Selection, f, &resp, egui::Id::unique("sel_fill"));
                        }
                    }
                    None => {
                        let fill = cp::color_box_at(
                            ui,
                            "sel_fill",
                            vec2(22.0, 14.0),
                            p.fill.as_ref().map(|f| f.color),
                            Footer::Fill { kinds: true },
                        );
                        match fill {
                            (Some(ColorChoice::Color(c)), _) => fill_choice = Some(Some(cp::to_rgba(c))),
                            (Some(ColorChoice::None), _) => fill_choice = Some(None),
                            (Some(kind), r) => {
                                fill_ui::footer_kind(app, Target::Selection, kind, r, egui::Id::unique("sel_fill"));
                            }
                            (None, _) => {}
                        }
                    }
                }
                let label = p
                    .fill
                    .as_ref()
                    .map_or(tm!("None"), |f| firecraft_engine::fill_label(&f.category));
                if let Some(pick) = fill_ui::fill_options(ui, "sel_fill_kind", label, false) {
                    fill_ui::choose(app, Target::Selection, pick);
                }
            });
            if let (Some(f), Some(d)) = (p.fill.as_ref(), app.session.active_doc_mut()) {
                fill_edge_row(ui, d, f.anti_alias, f.feather);
            }
            // Texture, its amount and Transparent (Fireworks' fill section).
            let f = p.fill.as_ref();
            let has = f.is_some();
            let (name, amount, transparent) = f.map_or((String::new(), 0, false), |f| {
                (
                    f.texture.as_ref().map(|t| t.name.clone()).unwrap_or_default(),
                    f.texture_amount,
                    f.texture_transparent,
                )
            });
            ui.horizontal(|ui| {
                ui.add_enabled(has, egui::Label::new(tl!("Texture:")));
                if let Some(t) = crate::stroke_panel::texture_picker(
                    app,
                    ui,
                    crate::stroke_panel::TextureSlot::Fill,
                    &name,
                    has,
                ) && let Some(d) = app.session.active_doc_mut()
                {
                    d.edit_fill(tm!("Fill Texture"), false, move |f| f.texture = Some(t.clone()));
                }
                let mut pct = (amount as f64 / 10.0).round();
                let resp = ui.add_enabled(
                    has,
                    DragValue::new(&mut pct)
                        .range(0.0..=100.0)
                        .max_decimals(0)
                        .suffix("%"),
                );
                if let Some(d) = app.session.active_doc_mut() {
                    let v = (pct.round() as u16).min(100) * 10;
                    value_drag(d, &resp, tm!("Fill Texture"), |d, live| {
                        d.edit_fill(tm!("Fill Texture"), live, move |f| f.texture_amount = v);
                    });
                }
                let mut tr = transparent;
                if ui
                    .add_enabled(has, egui::Checkbox::new(&mut tr, tl!("Transparent")))
                    .on_hover_text(tl!("The texture makes the fill transparent instead of lighter"))
                    .changed()
                    && let Some(d) = app.session.active_doc_mut()
                {
                    d.edit_fill(tm!("Fill Texture"), false, move |f| f.texture_transparent = tr);
                }
            });
            // Rectangle roundness (Fireworks: rectangle primitives only).
            if let Some(r) = p.rect {
                ui.horizontal(|ui| {
                    ui.label(tl!("Rectangle roundness:"));
                    let mut pct = (r.roundness * 100.0).round();
                    let resp = ui.add(
                        DragValue::new(&mut pct)
                            .range(0.0..=100.0)
                            .max_decimals(0)
                            .suffix("%"),
                    );
                    if let Some(d) = app.session.active_doc_mut() {
                        value_drag(d, &resp, tm!("Rectangle Roundness"), |d, live| {
                            d.set_roundness(pct / 100.0, live);
                        });
                    }
                });
            }
        });
        ui.separator();
    }
    if let Some(d) = app.session.active_doc_mut()
        && let Some(c) = fill_choice
    {
        d.set_fill_color(c);
    }
    // Fireworks CS's stroke controls (FirePixel's layout).
    let is_text = matches!(paint.as_ref().map(|e| &e.kind), Some(ElementKind::Text(_)));
    if is_path || is_text {
        crate::stroke_panel::show(app, ui, crate::stroke_panel::Target::Selection);
        ui.separator();
    }
    // Opacity / blend / effects column.
    let mut opacity = first.as_ref().map(|e| e.opacity).unwrap_or(100.0);
    // A Bitmap symbol's Painting has no blend mode or effects of its own, its Erased Area no opacity
    // either.
    let doc = app.session.active_doc();
    let (painting, erased) = doc.map_or((false, false), |d| (d.painting_selected(), d.only_erased_area_selected()));
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            icons::glyph(ui, icons::Glyph::Opacity, 16.0);
            let resp = ui.add_enabled(
                !erased,
                DragValue::new(&mut opacity)
                    .range(0.0..=100.0)
                    .max_decimals(1)
                    .suffix("%"),
            );
            if let Some(d) = app.session.active_doc_mut() {
                value_drag(d, &resp, tm!("Opacity"), |d, live| d.set_opacity(opacity, live));
            }
            let current = first.as_ref().map(|e| e.blend).unwrap_or_default();
            let chosen = ui.add_enabled_ui(!painting, |ui| blend_combo(ui, "blend", current)).inner;
            if let (Some(m), Some(d)) = (chosen, app.session.active_doc_mut()) {
                d.set_blend(m);
            }
        });
        ui.add_enabled_ui(!painting, |ui| crate::effects_ui::panel(app, ui));
    });
}

/// An animation symbol's settings, as Fireworks MX's Property inspector shows them: Frames,
/// Opacity from/to, Scaling, Rotation with clockwise/counter-clockwise (movement and direction
/// are in the Animate dialog only). Each change is one "Instance Properties" step.
fn animation_fields(app: &mut FireCraftApp, ui: &mut egui::Ui, a: firecraft_doc::Animation) {
    let mut s = firecraft_engine::AnimateSettings::of(&a);
    let mut resps: Vec<egui::Response> = Vec::new();
    let mut turn: Option<bool> = None;
    ui.vertical(|ui| {
        egui::Grid::new("pi_animation").spacing(vec2(4.0, 2.0)).show(ui, |ui| {
            ui.label(tl!("Frames:"));
            resps.push(ui.add(limited(&mut s.frames, 1..=10_000).speed(0.2)));
            ui.label(tl!("Opacity:"));
            ui.horizontal(|ui| {
                resps.push(ui.add(DragValue::new(&mut s.start_opacity).range(0.0..=100.0)));
                ui.label("to");
                resps.push(ui.add(DragValue::new(&mut s.end_opacity).range(0.0..=100.0)));
            });
            ui.end_row();
            ui.label(tl!("Scaling:"));
            resps.push(ui.add(limited(&mut s.scale, 0.0..=10_000.0)));
            ui.label(tl!("Rotation:"));
            ui.horizontal(|ui| {
                resps.push(ui.add(limited(&mut s.rotation, 0.0..=36_000.0)));
                for (ccw, glyph, tip) in [
                    (false, icons::Glyph::TurnCw, tl!("Clockwise")),
                    (true, icons::Glyph::TurnCcw, tl!("Counter-clockwise")),
                ] {
                    let on = s.ccw == ccw;
                    let (rect, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::click());
                    if on {
                        ui.painter().rect_filled(rect, 2.0, crate::theme::select().gamma_multiply(0.35));
                        ui.painter().rect_stroke(
                            rect,
                            2.0,
                            egui::Stroke::new(1.0, crate::theme::select()),
                            egui::StrokeKind::Inside,
                        );
                    } else if resp.hovered() {
                        ui.painter().rect_stroke(
                            rect,
                            2.0,
                            egui::Stroke::new(1.0, crate::theme::pal().text_weak),
                            egui::StrokeKind::Inside,
                        );
                    }
                    icons::paint_glyph(ui.painter(), rect.shrink(2.0), glyph, crate::theme::pal().glyph);
                    if resp.on_hover_text(tip).clicked() {
                        turn = Some(ccw);
                    }
                }
            });
            ui.end_row();
        });
    });
    if let Some(ccw) = turn {
        s.ccw = ccw;
    }
    let anim = s.apply(Some(&a));
    let Some(d) = app.session.active_doc_mut() else { return };
    let mut missing = 0;
    if turn.is_some() {
        missing = d.set_animation(anim);
    }
    for resp in &resps {
        if resp.drag_started() {
            d.begin_live_edit(tm!("Instance Properties"));
        }
        if resp.changed() {
            if resp.dragged() || resp.drag_stopped() {
                d.set_animation_live(anim);
            } else {
                missing = d.set_animation(anim);
            }
        }
        if resp.drag_stopped() {
            d.commit_live_edit();
            missing = d.animation_frames_missing();
        }
    }
    crate::dialogs::offer_frames(app, missing);
}

fn document(app: &mut FireCraftApp, ui: &mut egui::Ui) {
    document_with(app, ui, false);
}

/// The Document inspector; `crop`: with the Crop tool's box fields under its name.
fn document_with(app: &mut FireCraftApp, ui: &mut egui::Ui, crop: bool) {
    let Some(d) = app.session.active_doc() else {
        identity(ui, app.session.tool.label(), Some(app.session.tool), |_| {});
        ui.weak(crate::i18n::trf(
            "No document open. File > New ({new}) or File > Open ({open}), or drop a PNG here.",
            &[("new", &crate::i18n::shortcut(crate::menus::NEW_KEY)), ("open", &crate::i18n::shortcut("Ctrl+O"))],
        ));
        return;
    };
    let canvas = d.doc.canvas;
    let color_math = d.doc.color_math;
    let title = d.doc.title();
    let id = d.id;
    identity(ui, tm!("Document"), None, |ui| {
        ui.label(egui::RichText::new(title).size(11.0));
        if crop {
            crate::crop_tool::geometry(&mut app.crop, id, ui);
        }
    });
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.label(tl!("Canvas:"));
            match cp::color_box(ui, "canvas_color", vec2(22.0, 14.0), canvas, Footer::Canvas) {
                Some(ColorChoice::Color(c)) => {
                    if let Some(d) = app.session.active_doc_mut() {
                        d.set_canvas(Some(cp::to_rgba(c)));
                    }
                }
                Some(ColorChoice::None) => {
                    if let Some(d) = app.session.active_doc_mut() {
                        d.set_canvas(None);
                    }
                }
                _ => {}
            }
            if ui.button(tl!("Canvas Size...")).clicked() {
                app.dialogs.open_canvas_size(app.session.active_doc());
            }
            if ui.button(tl!("Image Size...")).clicked() {
                app.dialogs.open_image_size(app.session.active_doc());
            }
        });
        ui.horizontal(|ui| {
            ui.label(tl!("Color math:"));
            let mut math = color_math;
            if crate::dialogs::color_math_combo(ui, "doc_color_math", &mut math)
                && let Some(d) = app.session.settings_doc_mut()
            {
                d.set_color_math(math);
            }
        })
        .response
        .on_hover_text(crate::dialogs::color_math_help());
        ui.horizontal(|ui| {
            ui.label(tl!("Perspective symbols:"));
            let mut mx = app.session.active_doc().is_some_and(|d| d.doc.mx_perspective);
            if crate::dialogs::perspective_combo(ui, "doc_perspective", &mut mx)
                && let Some(d) = app.session.settings_doc_mut()
            {
                d.set_mx_perspective(mx);
            }
        })
        .response
        .on_hover_text(crate::dialogs::perspective_help());
        ui.horizontal(|ui| {
            ui.label(tl!("Text:"));
            let mut mx = app.session.active_doc().is_some_and(|d| d.doc.mx_text);
            if crate::dialogs::text_combo(ui, "doc_text", &mut mx)
                && let Some(d) = app.session.settings_doc_mut()
            {
                d.set_mx_text(mx);
            }
        })
        .response
        .on_hover_text(crate::dialogs::text_setting_help());
    });
}

fn view_tool(ui: &mut egui::Ui, tool: Tool) {
    identity(ui, tool.label(), Some(tool), |_| {});
    ui.vertical(|ui| {
        if tool == Tool::Zoom {
            ui.label(tl!("Click: zoom in    Right-click or Alt+click: zoom out"));
            ui.label(tl!("Drag a box: zoom to fit it    Ctrl+wheel: zoom at the pointer"));
        } else {
            ui.label(tl!("Drag to scroll the view    Mouse wheel: scroll"));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::from_shown;
    use firecraft_engine::covered_pixels;

    /// Selecting an object leaves it alone, whatever its sizes: a W, H, text size, or stroke past what
    /// its field takes was put back into the field's range, again after each Undo.
    #[test]
    fn selecting_an_object_past_the_fields_ranges_changes_nothing() {
        use crate::FireCraftApp;
        struct NoPlatform;
        impl crate::Platform for NoPlatform {
            fn open_file(&mut self) -> Option<(String, Vec<u8>)> {
                None
            }
            fn save_file(&mut self, _: &str, _: &[u8]) -> crate::SaveStatus {
                crate::SaveStatus::Cancelled
            }
        }
        use firecraft_doc::{Bitmap, Document, Element, ElementKind, SymbolKind};
        use firecraft_engine::{DocState, ElementRef};
        use firecraft_raster::{Rgba, RgbaImage, transform::Affine};
        let red = Rgba::new(200, 0, 0, 255);
        let mut docs = Vec::new();
        for scale in [400.0, 0.01] {
            // A symbol up to 40000 pixels wide.
            let mut d = DocState::new(Document::new(300, 300, 72.0, Some(Rgba::WHITE)));
            let image = RgbaImage::new(100, 90, red);
            d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x: 0, y: 0, image })), "Add");
            d.selection = vec![ElementRef::new(0, 0)];
            d.convert_to_symbol("S", SymbolKind::Graphic).expect("a symbol");
            let start = d.selected_elements();
            d.transform_from(&start, &Affine { a: scale, d: scale, ..Affine::IDENTITY }, "Scale");
            docs.push(d);
            // Text of size 9600 and 0.24.
            let mut d = DocState::new(Document::new(300, 300, 72.0, Some(Rgba::WHITE)));
            let mut t = firecraft_engine::text::new_text((0.0, 0.0, 200.0, 40.0), true, &Default::default());
            firecraft_engine::text::insert(&mut t, 0, "Hi", None);
            t.runs.iter_mut().for_each(|r| r.size = 24.0 * scale);
            d.add_element(Element::new(ElementKind::Text(t)), "Add");
            d.selection = vec![ElementRef::new(0, 0)];
            docs.push(d);
            // A stroke 4000 and 0.1 pixels wide.
            let mut d = DocState::new(Document::new(300, 300, 72.0, Some(Rgba::WHITE)));
            d.add_shape((50.0, 50.0, 90.0, 90.0), false, &firecraft_engine::ToolOptions { stroke: Some(red), ..Default::default() });
            d.edit_stroke("Size", false, |s| s.diameter = 10.0 * scale);
            docs.push(d);
        }
        let mut changed = Vec::new();
        for (i, d) in docs.into_iter().enumerate() {
            let mut app = FireCraftApp::new(Box::new(NoPlatform));
            let before = (d.doc.layers.clone(), d.revision);
            app.session.docs.push(d);
            app.session.active = 0;
            let ctx = egui::Context::default();
            for _ in 0..4 {
                let size = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 300.0));
                let input = egui::RawInput { screen_rect: Some(size), ..Default::default() };
                ctx.run_ui(input, |ui| super::show(&mut app, ui)).textures_delta.clear();
            }
            let d = &app.session.docs[0];
            if d.doc.layers != before.0 || d.revision != before.1 {
                changed.push((i, d.history.next_undo().map(str::to_owned)));
            }
        }
        assert!(changed.is_empty(), "{changed:?}");
    }

    /// Type `typed` into W for a box at `x`, `w` wide: the new real width and what W then shows.
    fn type_w(x: f64, w: f64, typed: f64) -> (f64, f64) {
        let shown = covered_pixels((x, 0.0, w, 1.0)).2;
        let nw = from_shown(w, shown, typed);
        (nw, covered_pixels((x, 0.0, nw, 1.0)).2)
    }

    #[test]
    fn typed_values_step_from_the_shown_value() {
        // A fraction adds a sub-pixel step, shown as the pixels covered: 50 -> 50.1 (shows 51),
        // then 51.9 fills the rest: exactly 51.
        let (w, shows) = type_w(10.0, 50.0, 50.1);
        assert!((w - 50.1).abs() < 1e-9 && shows == 51.0);
        let (w, shows) = type_w(10.0, w, 51.9);
        assert!((w - 51.0).abs() < 1e-9 && shows == 51.0);
        // Half steps the same way.
        let (w, shows) = type_w(10.0, 50.0, 50.5);
        assert_eq!((w, shows), (50.5, 51.0));
        assert_eq!(type_w(10.0, w, 51.5), (51.0, 51.0));
        // Whole numbers keep a sub-pixel edge's look: 40.4 shows 41; 45 makes it 44.4.
        let (w, shows) = type_w(10.0, 40.4, 45.0);
        assert!((w - 44.4).abs() < 1e-9 && shows == 45.0);
        // At x 10.5 a 20-wide box covers 21 pixels; typing 21 changes nothing.
        assert_eq!(type_w(10.5, 20.0, 21.0), (20.0, 21.0));
        // X: 10.5 shows 10 (the pixel its edge is in); typing 11 moves it 1, to 11.5.
        let sx = covered_pixels((10.5, 0.0, 20.0, 1.0)).0;
        assert_eq!((sx, from_shown(10.5, sx, 11.0)), (10.0, 11.5));
        assert_eq!(from_shown(10.0, 10.0, 10.5), 10.5);
    }
}
