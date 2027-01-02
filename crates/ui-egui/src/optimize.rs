//! The Optimize panel: the active document's export format and its options (Fireworks MX's
//! Optimize panel), with FireCraft's WebP, JPEG XL, AVIF and ICO, and for formats with a palette (GIF,
//! PNG 8, TIFF 8, BMP 8) the color table.

use egui::{DragValue, Slider, Ui};
use firecraft_doc::export::{PNG_LEVEL_6_5, PRESETS};
use firecraft_doc::{ExportFormat, ExportSettings, PaletteKind, Transparency};
use firecraft_io::export::{PNG_LEVELS, png_level};
use firecraft_raster::Rgba;

use crate::{FireCraftApp, SlowExports};

mod table;

pub(crate) use table::{TableState, highlight_color, shows};

pub(crate) fn panel(app: &mut FireCraftApp, ui: &mut Ui) {
    table::receive_palette(app);
    let Some(d) = app.session.active_doc_mut() else {
        ui.weak(tl!("No document"));
        return;
    };
    let id = d.id;
    let before = d.doc.export.clone();
    let mut s = before.clone();
    let slow = app.platform.slow_exports();
    let load = settings(ui, &mut s, (d.doc.width, d.doc.height), slow);
    // Another palette keeps the table's entries with something set (Fireworks MX keeps its
    // table, and applies it to the new palette where the colors meet).
    if s.palette != PaletteKind::Custom && before.palette == PaletteKind::Custom {
        s.table.retain(ExportSettings::flagged);
    }
    if s != before {
        d.doc.export = s.clone();
        d.dirty = true;
    }
    if load {
        table::load_palette(app);
    }
    if s.format.indexed() {
        ui.add_space(4.0);
        table::color_table(app, ui, id);
    }
    // Last, so the table doesn't move between Original and Preview: the file size, as the
    // Preview tab shows the export.
    ui.add_space(4.0);
    let view = app.views.get(&id);
    let doc = app.session.docs.iter().find(|d| d.id == id);
    let current = view.zip(doc).is_some_and(|(v, d)| crate::canvas::optimized_current(v, d));
    match view.filter(|v| v.preview).and_then(|v| v.optimized.as_ref()) {
        Some(o) => match &o.result {
            // (Being made: its size isn't known yet.)
            Ok(_) if !current => {
                ui.label(crate::i18n::tr_any(s.format.label()));
            }
            Ok((bytes, colors)) => {
                let mut line = format!("{}  {}", crate::i18n::tr_any(s.format.label()), crate::canvas::file_size(*bytes));
                if s.format.indexed() {
                    line += &format!("  {}", crate::i18n::trn(*colors as u64, "{n} color", "{n} colors"));
                }
                ui.label(line);
                if s.format.png() && s.png_optimize > 0 && slow != SlowExports::WithoutOptimizer {
                    ui.weak(tl!("Export optimizes the PNG further (smaller than shown)."));
                }
            }
            Err(e) => {
                ui.colored_label(crate::theme::pal().error, e);
            }
        },
        None => {
            ui.weak(tl!("Preview shows the export and its file size."));
        }
    }
}

/// The settings above the color table, for a document of this `size`; true when Custom... asks for a
/// palette file.
fn settings(ui: &mut Ui, s: &mut ExportSettings, size: (u32, u32), slow: SlowExports) -> bool {
    let mut load = false;
    ui.horizontal(|ui| {
        ui.label(tl!("Settings:"));
        let current = s.preset_name().unwrap_or(tm!("(custom)"));
        crate::theme::combo("opt_preset")
            .selected_text(tl!(current))
            // Narrower in a narrow dock, so the row fits.
            .width(ui.available_width().min(170.0))
            .show_ui(ui, |ui| {
                for name in PRESETS {
                    if ui.selectable_label(current == name, tl!(name)).clicked()
                        && let Some(p) = ExportSettings::preset(name)
                    {
                        let raw = s.raw.take();
                        // The table stays (locked colors, edits), whatever the palette.
                        let table = s.table.iter().filter(|e| ExportSettings::flagged(e)).copied().collect();
                        *s = ExportSettings { raw, table, sort: s.sort, ..p };
                    }
                }
            });
    });
    ui.horizontal(|ui| {
        crate::theme::combo("opt_format")
            .selected_text(crate::i18n::tr_any(s.format.label()))
            .width(110.0)
            // (All the formats at once.)
            .height(400.0)
            .show_ui(ui, |ui| {
                for f in ExportFormat::ALL {
                    if matches!(f, ExportFormat::Png8 | ExportFormat::Tiff8) {
                        ui.separator();
                    }
                    if ui.selectable_label(s.format == f, crate::i18n::tr_any(f.label())).clicked() {
                        s.format = f;
                    }
                }
            });
        matte(ui, s);
    });
    match s.format {
        ExportFormat::Gif | ExportFormat::AnimatedGif | ExportFormat::Png8 | ExportFormat::Tiff8 | ExportFormat::Bmp8 => {
            load = indexed(ui, s);
        }
        ExportFormat::Jpeg => jpeg(ui, s),
        ExportFormat::Png24
        | ExportFormat::Png32
        | ExportFormat::Tiff24
        | ExportFormat::Tiff32
        | ExportFormat::Bmp24 => {}
        ExportFormat::Ico => ico(ui, s, size),
        ExportFormat::WebP | ExportFormat::JpegXl | ExportFormat::Avif => modern(ui, s),
    }
    if s.format.png() {
        png_optimizer(ui, s, slow);
    }
    load
}

fn matte(ui: &mut Ui, s: &mut ExportSettings) {
    use crate::fpui::color_picker::{self as cp, ColorChoice, Footer};
    ui.label(tl!("Matte:")).on_hover_text(
        tl!("The color semi-transparent edges are blended onto where the format can't keep them \
         (for an image going on that background color). None (as in Fireworks MX): edges keep \
         their own color, and fully transparent areas become the canvas color, or white."),
    );
    match cp::color_box(ui, "opt_matte", egui::vec2(22.0, 14.0), s.matte, Footer::NoneOnly) {
        Some(ColorChoice::Color(c)) => {
            let c = cp::to_rgba(c);
            s.matte = Some(Rgba { a: 255, ..c });
        }
        Some(ColorChoice::None) => s.matte = None,
        _ => {}
    }
}

/// The options of the formats with a palette; true when Custom... asks for a palette file.
fn indexed(ui: &mut Ui, s: &mut ExportSettings) -> bool {
    let mut load = false;
    ui.horizontal(|ui| {
        crate::theme::combo("opt_palette")
            .selected_text(crate::i18n::tr_any(s.palette.label()))
            .width(130.0)
            .show_ui(ui, |ui| {
                for p in PaletteKind::ALL {
                    ui.selectable_value(&mut s.palette, p, crate::i18n::tr_any(p.label()));
                }
                // Fireworks MX's Custom... loads a palette (an .act file or a GIF's colors).
                if ui
                    .selectable_label(s.palette == PaletteKind::Custom, tl!("Custom..."))
                    .on_hover_text(tl!("Load a palette: a color table (.act), or the colors of a GIF or PNG 8"))
                    .clicked()
                {
                    load = true;
                }
            });
    });
    ui.horizontal(|ui| {
        ui.label(tl!("Colors:"));
        let fixed = matches!(s.palette, PaletteKind::BlackWhite | PaletteKind::Custom);
        ui.add_enabled_ui(!fixed, |ui| {
            if fixed {
                let mut n = s.color_limit() as u16;
                number_combo(ui, "opt_colors", &mut n, &COLOR_COUNTS, 2..=256);
            } else {
                number_combo(ui, "opt_colors", &mut s.colors, &COLOR_COUNTS, 2..=256);
            }
        });
    });
    ui.horizontal(|ui| {
        ui.label(tl!("Dither:"));
        deferred_drag(ui, "opt_dither", &mut s.dither, |v| DragValue::new(v).range(0..=100).suffix("%"));
    });
    if s.palette == PaletteKind::WebAdaptive {
        ui.horizontal(|ui| {
            ui.label(tl!("WebSnap tolerance:"))
                .on_hover_text(tl!("Palette colors this close to a Web 216 color snap to it"));
            ui.add(DragValue::new(&mut s.websnap_tolerance).range(0..=50));
        });
    }
    if s.format.clear_colors() {
        crate::theme::combo("opt_transparency")
            .selected_text(crate::i18n::tr_any(s.transparency.label()))
            .width(150.0)
            .show_ui(ui, |ui| {
                for t in Transparency::ALL {
                    ui.selectable_value(&mut s.transparency, t, crate::i18n::tr_any(t.label()));
                }
            });
    }
    let alpha_palette = matches!(
        s.palette,
        PaletteKind::Adaptive | PaletteKind::WebAdaptive | PaletteKind::Exact
    );
    if s.format == ExportFormat::Png8 && s.transparency == Transparency::Alpha && alpha_palette {
        ui.checkbox(&mut s.smooth_alpha, tl!("Smoother alpha")).on_hover_text(
            tl!("When the colors and their transparency don't all fit the color count, keep every \
             transparency level (smoother soft edges, colors a little coarser) instead of \
             rounding it to 16 levels as Fireworks MX does. When everything fits, transparency \
             is always kept exactly."),
        );
    }
    if matches!(s.format, ExportFormat::Gif | ExportFormat::AnimatedGif) {
        ui.checkbox(&mut s.interlaced, tl!("Interlaced"));
    }
    ui.checkbox(&mut s.remove_unused, tl!("Remove unused colors")).on_hover_text(
        tl!("Leave palette colors no pixel uses out of the file (locked colors stay), as Fireworks MX \
         does by default. Off: the whole palette is written, e.g. for images that must share one."),
    );
    if s.format == ExportFormat::AnimatedGif {
        ui.checkbox(&mut s.auto_crop, tl!("Auto Crop"))
            .on_hover_text(tl!("Each frame only covers the area that changed since the previous frame"));
        ui.checkbox(&mut s.auto_difference, tl!("Auto Difference"))
            .on_hover_text(tl!("Pixels a frame doesn't change are left transparent, so the file is smaller"));
        let adaptive = matches!(
            s.palette,
            PaletteKind::Adaptive
                | PaletteKind::WebAdaptive
                | PaletteKind::Exact
                | PaletteKind::Grayscale
                | PaletteKind::Uniform
                | PaletteKind::Web216
                | PaletteKind::Windows
                | PaletteKind::Macintosh
        );
        ui.add_enabled(adaptive, egui::Checkbox::new(&mut s.frame_palettes, tl!("Maximize colors per frame")))
            .on_hover_text(
                tl!("Each frame gets its own color table (up to the Colors count), made for the pixels \
                 it draws, so the animation can show more than 256 colors in all. With Auto Crop \
                 and Auto Difference each table only has to cover what changed. With Web 216, \
                 Windows, or Macintosh and fewer colors than the palette has, each frame takes the \
                 palette's entries that fit it best. Takes longer to export. With dithering, areas a frame redraws can shimmer between frames \
                 (Auto Difference leaves unchanged pixels alone)."),
            )
            .on_disabled_hover_text(
                tl!("Not for Black & White (always the same two colors) or a custom palette (one color table)"),
            );
        ui.horizontal(|ui| {
            ui.label(tl!("Loops:"));
            ui.add(DragValue::new(&mut s.loops).range(0..=1000))
                .on_hover_text(tl!("Times the animation plays; 0 = forever"));
            if s.loops == 0 {
                ui.weak("forever");
            }
        });
    }
    load
}

/// A number box whose value takes effect when the change is finished: at the end of a drag, or
/// when typing is confirmed (Enter, or clicking elsewhere). In between it shows the value being
/// set but leaves `value` alone, so an export preview that takes a while isn't redone for every
/// step of a drag or every digit typed. Arrow-key steps apply at once.
fn deferred_drag<T: egui::emath::Numeric>(
    ui: &mut Ui,
    id: &str,
    value: &mut T,
    widget: impl FnOnce(&mut T) -> DragValue<'_>,
) {
    let key = egui::Id::unique(("deferred_drag", id));
    let pending: Option<f64> = ui.data(|m| m.get_temp(key));
    let mut shown = pending.map_or(*value, T::from_f64);
    let resp = ui.add(widget(&mut shown).update_while_editing(false));
    if resp.dragged() {
        // Still dragging: remember where it is.
        ui.data_mut(|m| m.insert_temp(key, shown.to_f64()));
    } else {
        // Finished (drag released), or a typed value confirmed, or an arrow-key step.
        if pending.is_some() || resp.changed() {
            *value = shown;
        }
        ui.data_mut(|m| m.remove::<f64>(key));
    }
}

/// The preset color counts of the Colors box.
const COLOR_COUNTS: [u16; 8] = [2, 4, 8, 16, 32, 64, 128, 256];

/// A number box with a drop-down of preset values attached, like Fireworks' editable combo
/// boxes: type (or drag) any value, or pick one from the list.
fn number_combo(
    ui: &mut Ui,
    id: &str,
    value: &mut u16,
    presets: &[u16],
    range: std::ops::RangeInclusive<u16>,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        deferred_drag(ui, id, value, |v| DragValue::new(v).range(range).speed(0.25));
        crate::theme::combo(id)
            .selected_text("")
            .width(14.0)
            .show_ui(ui, |ui| {
                for &n in presets {
                    ui.selectable_value(value, n, n.to_string());
                }
            });
    });
}

/// The lossless PNG optimizer's level (applied by File > Export, after the Preview).
fn png_optimizer(ui: &mut Ui, s: &mut ExportSettings, slow: SlowExports) {
    let label = |l: u8| match l {
        0 => tl!("Off").to_owned(),
        1 => tl!("1 (fastest)").to_owned(),
        7 => tl!("7 (smallest, slow)").to_owned(),
        // (The browser version's strongest; the desktop version has it only in documents from there.)
        PNG_LEVEL_6_5 if PNG_LEVELS.contains(&l) => tl!("6.5 (smallest, slow)").to_owned(),
        PNG_LEVEL_6_5 => "6.5".to_owned(),
        l => l.to_string(),
    };
    ui.horizontal(|ui| {
        ui.label(tl!("Optimize PNG:")).on_hover_text(if PNG_LEVELS.contains(&7) {
            tl!("Lossless recompression on export, like OptiPNG's -o levels: higher levels try more \
             filters, bit depths, and palette reductions and compress harder. 7 adds Zopfli and \
             can take a long time on large images. The pixels never change.")
        } else {
            tl!("Lossless recompression on export, like OptiPNG's -o levels: higher levels try more \
             filters, bit depths, and palette reductions and compress harder. 6.5 adds Zopfli and \
             can take a long time on large images; level 7, in the desktop version, makes some \
             images slightly smaller still. The pixels never change.")
        });
        // (The document keeps its level.)
        let missing = slow == SlowExports::WithoutOptimizer;
        let level = if missing { 0 } else { png_level(s.png_optimize) };
        ui.add_enabled_ui(!missing, |ui| {
            crate::theme::combo("opt_png_level")
                .selected_text(label(level))
                .width(120.0)
                .show_ui(ui, |ui| {
                    for l in PNG_LEVELS {
                        if ui.selectable_label(level == l, label(l)).clicked() {
                            s.png_optimize = l;
                        }
                    }
                })
                .response
                .on_disabled_hover_text(tl!("FireCraft's version for older browsers doesn't have the PNG optimizer."));
        });
    });
}

fn jpeg(ui: &mut Ui, s: &mut ExportSettings) {
    ui.horizontal(|ui| {
        ui.label(tl!("Quality:"));
        crate::theme::slider(ui, crate::theme::precise(Slider::new(&mut s.jpeg_quality, 0..=100)));
    });
    ui.horizontal(|ui| {
        ui.label(tl!("Smoothing:"));
        crate::theme::combo("opt_smoothing")
            .selected_text(if s.jpeg_smoothing == 0 {
                tl!("No Smoothing").to_owned()
            } else {
                s.jpeg_smoothing.to_string()
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut s.jpeg_smoothing, 0, tl!("No Smoothing"));
                for n in 1..=8u8 {
                    ui.selectable_value(&mut s.jpeg_smoothing, n, n.to_string());
                }
            });
    });
    ui.checkbox(&mut s.progressive, tl!("Progressive JPEG"));
    ui.checkbox(&mut s.jpeg_full_color, tl!("Full-resolution color"))
        .on_hover_text(tl!("No chroma subsampling (as Fireworks MX writes JPEGs); off: smaller 4:2:0 files"));
}

/// The sizes in an icon: the full one, and others beside it.
fn ico(ui: &mut Ui, s: &mut ExportSettings, (w, h): (u32, u32)) {
    ui.label(tl!("Sizes:")).on_hover_text(
        tl!("The icon holds the picture at each checked size. The numbered sizes are square: a picture \
         that isn't is centered on a transparent background. Some programs only read icons up to 256 \
         pixels."),
    );
    let mut full = s.ico_full();
    let label = crate::i18n::trf("Full size ({size})", &[("size", &format!("{w} x {h}"))]);
    if ui.checkbox(&mut full, label).changed() {
        s.set_ico_full(full);
    }
    egui::Grid::new("opt_ico_sizes").num_columns(4).show(ui, |ui| {
        for (i, n) in firecraft_doc::export::ICO_SIZES.into_iter().enumerate() {
            // The full size again, or more than there is: neither is a choice.
            let (same, larger) = (full && (w, h) == (n, n), n > w.max(h));
            let mut on = same || !larger && s.has_ico_size(n);
            if ui.add_enabled(!same && !larger, egui::Checkbox::new(&mut on, n.to_string())).changed() {
                s.set_ico_size(n, on);
            }
            if i % 4 == 3 {
                ui.end_row();
            }
        }
    });
}

fn modern(ui: &mut Ui, s: &mut ExportSettings) {
    // (The AVIF encoder has no lossless mode.)
    let avif = s.format == ExportFormat::Avif;
    // (Nor is it encoded for each digit typed: it takes long.)
    fn slider(value: &mut u8, live: bool) -> Slider<'_> {
        crate::theme::precise(Slider::new(value, 0..=100)).update_while_editing(live)
    }
    if !avif {
        ui.checkbox(&mut s.lossless, tl!("Lossless"));
    }
    ui.add_enabled_ui(avif || !s.lossless, |ui| {
        ui.horizontal(|ui| {
            ui.label(tl!("Quality:"));
            crate::theme::slider(ui, slider(&mut s.quality, !avif));
        });
        ui.horizontal(|ui| {
            ui.label(tl!("Alpha Quality:"))
                .on_hover_text(if avif {
                    tl!("Quality of the transparency (100 keeps it almost exact)")
                } else {
                    tl!("Quality of the transparency (100 keeps it exact)")
                });
            crate::theme::slider(ui, slider(&mut s.alpha_quality, !avif));
        });
    });
}
