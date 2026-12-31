//! Probe: symbols inside 9-slice symbols, for comparing with Fireworks CS6 (docs/behavior/symbols.md).
//! nine_nested_probe <out.png> <x scale> <y scale> [<set 1 to 4>]
//!
//! Each row has one placement, each column something placed there: a symbol of paths, the same paths
//! as a group, a symbol of a bitmap, the bitmap itself, the paths' symbol scaled, and turned. Cells are
//! 420 x 260 about their middles; the 9-slice symbols are 240 x 160, their guides 40 and 27 from the middle.
use firecraft_doc::{Bitmap, Document, Element, ElementKind, SymbolKind};
use firecraft_engine::text;
use firecraft_engine::{DocState, ElementRef, ToolOptions};
use firecraft_raster::transform::Affine;
use firecraft_raster::{Rgba, RgbaImage};
use std::sync::Arc;

const PLACES: [(f64, f64, f64, f64); 9] = [
    (-20.0, -10.0, 40.0, 20.0),    // the middle
    (-110.0, -70.0, 40.0, 20.0),   // corners
    (70.0, 45.0, 40.0, 20.0),
    (-20.0, -70.0, 40.0, 20.0),    // edges
    (70.0, -10.0, 40.0, 20.0),
    (20.0, -10.0, 40.0, 20.0),     // across one guide
    (-60.0, -40.0, 40.0, 24.0),    // across a corner
    (-90.0, -10.0, 180.0, 20.0),   // across both
    (-120.0, -80.0, 240.0, 160.0), // all of it
];
const MARKS: [Rgba; 4] =
    [Rgba::new(255, 0, 0, 255), Rgba::new(0, 160, 0, 255), Rgba::new(0, 0, 255, 255), Rgba::new(0, 0, 0, 255)];

fn rect(d: &mut DocState, (x, y, w, h): (f64, f64, f64, f64), color: Rgba) -> ElementRef {
    let o = ToolOptions { stroke: None, fill: Some(color), ..ToolOptions::default() };
    d.add_shape((x, y, x + w, y + h), false, &o);
    d.selection[0]
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let scale = |i: usize| a.get(i).and_then(|v| v.parse::<f64>().ok()).unwrap_or(1.6);
    let (sx, sy) = (scale(2), scale(3));
    // Set 2: a symbol of a text, the text, the bitmap's symbol scaled, and turned, a 9-slice symbol made
    // half as big again, and a symbol in a symbol.
    let second = a.get(4).is_some_and(|v| v == "2");
    // Set 3: a turned path, an ellipse, the ellipse's symbol, a symbol of an ellipse and a symbol, a symbol
    // in a group, and a bitmap's symbol in a symbol.
    let third = a.get(4).is_some_and(|v| v == "3");
    let cols = 6;
    let mut d = DocState::new(Document::new(420 * cols, 260 * PLACES.len() as u32, 72.0, Some(Rgba::WHITE)));
    for (row, p) in PLACES.iter().enumerate() {
        for col in 0..cols {
            let (cx, cy) = (f64::from(col * 420 + 210), (row * 260 + 130) as f64);
            let first = d.doc.layers[0].cells[0].len();
            // What sets the symbol's size.
            for (x, y) in [(-120.0, -80.0), (114.0, -80.0), (-120.0, 74.0), (114.0, 74.0)] {
                rect(&mut d, (cx + x, cy + y, 6.0, 6.0), Rgba::new(200, 200, 200, 255));
            }
            let (x, y, w, h) = (cx + p.0, cy + p.1, p.2, p.3);
            let start = d.doc.layers[0].cells[0].len();
            let corners = [(x, y), (x + w - 6.0, y), (x, y + h - 6.0), (x + w - 6.0, y + h - 6.0)];
            if third && (1..4).contains(&col) {
                let o = ToolOptions { stroke: None, fill: Some(Rgba::new(255, 230, 120, 255)), ..ToolOptions::default() };
                d.add_shape((x, y, x + w, y + h), true, &o);
                if col == 3 {
                    rect(&mut d, (x + 4.0, y + 4.0, w - 8.0, 6.0), MARKS[0]);
                    rect(&mut d, (x + 4.0, y + 4.0, 6.0, 12.0), MARKS[2]);
                }
            } else if second && col < 2 {
                let mut o = ToolOptions { stroke: None, fill: Some(MARKS[0]), ..ToolOptions::default() };
                o.text_style.font = "Arial".into();
                o.text_style.size = 18.0;
                let r = d.start_new_text(text::new_text((x + 4.0, y, x + 5.0, y + 18.0), true, &o));
                d.change_text(r, |t| _ = text::insert(t, 0, "H4", None));
                d.commit_live_edit();
            } else if (col == 2 || col == 3) || second && col < 4 || third && col == 5 {
                let mut image = RgbaImage::new(w as u32, h as u32, Rgba::new(255, 230, 120, 255));
                for ((mx, my), c) in corners.iter().zip(MARKS) {
                    for (i, j) in (0..6).flat_map(|i| (0..6).map(move |j| (i, j))) {
                        image.set((mx - x) as i64 + i, (my - y) as i64 + j, c);
                    }
                }
                d.add_element(Element::new(ElementKind::Bitmap(Bitmap { x: x as i64, y: y as i64, image })), "Add");
            } else {
                rect(&mut d, (x, y, w, h), Rgba::new(255, 230, 120, 255));
                for ((mx, my), c) in corners.iter().zip(MARKS) {
                    rect(&mut d, (*mx, *my, 6.0, 6.0), c);
                }
            }
            let end = d.doc.layers[0].cells[0].len();
            d.selection = (start..end).map(|i| ElementRef::new(0, i)).collect();
            if a.get(4).is_some_and(|v| v == "4") {
                // Set 4: behind a path mask, the paths' symbol, or the paths.
                if col % 2 == 0 {
                    d.convert_to_symbol(&format!("In {row} {col}"), SymbolKind::Graphic).expect("a symbol");
                }
                let content: Vec<Element> = d.selection.iter().filter_map(|r| d.element(*r).cloned()).collect();
                let cell = &mut d.doc.layers[0].cells[0];
                cell.truncate(start);
                rect(&mut d, (x + 3.0, y + 3.0, w - 6.0, h - 6.0), Rgba::WHITE);
                let mask = Box::new(d.doc.layers[0].cells[0].pop().expect("the mask"));
                let kind = ElementKind::Masked {
                    content,
                    mask,
                    mode: firecraft_doc::MaskMode::PathOutline,
                    cache: None,
                    cache_key: 0,
                    flags: Default::default(),
                };
                d.add_element(Element::new(kind), "Mask");
            } else if third {
                if col == 0 {
                    d.group();
                }
                if col == 3 {
                    d.selection = vec![ElementRef::new(0, start + 1), ElementRef::new(0, start + 2)];
                    d.convert_to_symbol(&format!("In {row}"), SymbolKind::Graphic).expect("a symbol");
                    d.selection = vec![ElementRef::new(0, start), ElementRef::new(0, start + 1)];
                }
                if col > 1 {
                    d.convert_to_symbol(&format!("Mid {row} {col}"), SymbolKind::Graphic).expect("a symbol");
                }
                if col == 4 {
                    d.group();
                }
                if col == 5 {
                    d.convert_to_symbol(&format!("Mid2 {row}"), SymbolKind::Graphic).expect("a symbol");
                }
            } else if second {
                if col != 1 {
                    let id = d.convert_to_symbol(&format!("In {row} {col}"), SymbolKind::Graphic).expect("a symbol");
                    if let Some(s) = Arc::make_mut(&mut d.doc.symbols).iter_mut().find(|s| s.id == id && col == 4) {
                        s.nine = Some((8.0 - w / 2.0, w / 2.0 - 8.0, 7.0 - h / 2.0, h / 2.0 - 7.0));
                    }
                }
                if col == 5 {
                    d.convert_to_symbol(&format!("Mid {row}"), SymbolKind::Graphic).expect("a symbol");
                }
            } else if col == 1 {
                d.group();
            } else if col != 3 {
                d.convert_to_symbol(&format!("In {row} {col}"), SymbolKind::Graphic).expect("a symbol");
            }
            if if a.get(4).is_some_and(|v| v == "4") { false } else if third { col == 0 } else if second { (2..5).contains(&col) } else { col >= 4 } {
                let r = d.selection[0];
                let e = d.element(r).cloned().expect("it");
                let (mx, my) = (x + w / 2.0, y + h / 2.0);
                let (sin, cos) = 0.5f64.sin_cos();
                let by = if second && col == 4 {
                    Affine { a: 1.5, d: 1.5, ..Affine::IDENTITY }
                } else if col == 4 || second && col == 2 {
                    Affine { a: 0.5, d: 0.75, ..Affine::IDENTITY }
                } else {
                    Affine { a: cos, b: sin, c: -sin, d: cos, ..Affine::IDENTITY }
                };
                let m = Affine::translate(mx, my).then(&by).then(&Affine::translate(-mx, -my));
                d.transform_from(&[(r, e)], &m, "Turn");
            }
            let end = d.doc.layers[0].cells[0].len();
            d.selection = (first..end).map(|i| ElementRef::new(0, i)).collect();
            let id = d.convert_to_symbol(&format!("Out {row} {col}"), SymbolKind::Graphic).expect("a symbol");
            if let Some(s) = Arc::make_mut(&mut d.doc.symbols).iter_mut().find(|s| s.id == id) {
                s.nine = Some((-40.0, 40.0, -27.0, 27.0));
            }
            let r = d.selection[0];
            let e = d.element(r).cloned().expect("it");
            let m = Affine { a: sx, d: sy, e: cx - cx * sx, f: cy - cy * sy, ..Affine::IDENTITY };
            d.transform_from(&[(r, e)], &m, "Scale");
            d.deselect();
        }
    }
    // (FIRECRAFT_PIXEL_CORRECT=1: as FireCraft draws it with Perspective symbols: Pixel correct.)
    d.doc.mx_perspective = std::env::var_os("FIRECRAFT_PIXEL_CORRECT").is_none();
    std::fs::write(&a[1], firecraft_io::save_fireworks_png(&d.doc).expect("saved")).expect("written");
}
