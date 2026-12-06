//! Compare FireCraft's Modify > Flatten Selection and Merge Down with Fireworks MX's:
//! flatten_compare <dir>
//!
//! `dir` holds the probes (flat_a.png and flat_a_b.png from crates/ui-egui/examples/flatten_doc.rs,
//! merge.png from merge_doc.rs) and Fireworks MX's results, fw_<case>.png (the same selection
//! flattened or merged through JSF `dom.flattenSelection()` / `dom.mergeDown()`, then saved;
//! Merge Down cases start with `md_`). Cases without a result are skipped. For each: where the
//! bitmap went, its rectangle, and how its pixels differ. Merge Down cases Fireworks MX refused
//! are listed with whether FireCraft refuses them too.
use firecraft_doc::{Document, ElementKind};
use firecraft_engine::{DocState, ElementRef};

/// Case name, source file, selection (layer, index; bottom first as FireCraft counts).
type Case = (&'static str, &'static str, &'static [(usize, usize)]);

const CASES: &[Case] = &[
    ("all", "flat_a", &[(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)]),
    ("skip", "flat_a", &[(0, 0), (0, 2)]),
    ("disc", "flat_a", &[(0, 1)]),
    ("cross", "flat_a", &[(0, 0), (1, 1)]),
    ("off", "flat_a", &[(1, 0)]),
    ("ell", "flat_a", &[(0, 0)]),
    ("ellipse", "flat_a", &[(0, 2)]),
    ("ell_disc", "flat_a", &[(0, 1), (0, 2)]),
    ("red_disc", "flat_a", &[(0, 0), (0, 1)]),
    ("green_ell", "flat_a", &[(0, 2), (1, 0)]),
    ("orange", "flat_a", &[(1, 1)]),
    ("margin", "flat_a_b", &[(0, 0)]),
    ("margin_hidden", "flat_a_b", &[(0, 0), (0, 1)]),
    ("hidden", "flat_a_b", &[(0, 1)]),
    // merge.png, bottom first: Layer 1 base, disc, red, ellipse; Layer 2 green, top, orange.
    ("md_red", "merge", &[(0, 2)]),
    ("md_red_ell", "merge", &[(0, 2), (0, 3)]),
    ("md_orange", "merge", &[(1, 2)]),
    ("md_disc", "merge", &[(0, 1)]),
    ("md_red_orange", "merge", &[(0, 2), (1, 2)]),
    ("md_ell_disc", "merge", &[(0, 1), (0, 3)]),
];

/// Merge Down selections Fireworks MX refused (nothing it could merge into).
const REFUSED: &[(&str, &[(usize, usize)])] = &[
    ("ellipse over the red rectangle", &[(0, 3)]),
    ("green, Layer 1's top an ellipse", &[(1, 0)]),
    ("base, at the bottom", &[(0, 0)]),
    ("top, over the green rectangle", &[(1, 1)]),
];

fn open(path: &std::path::Path) -> Result<Document, Box<dyn std::error::Error>> {
    Ok(firecraft_io::open(&std::fs::read(path)?, None)?)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).ok_or("usage: flatten_compare <dir>")?);
    if let Ok(doc) = open(&dir.join("merge.png")) {
        for (what, sel) in REFUSED {
            let mut d = DocState::new(doc.clone());
            d.selection = sel.iter().map(|&(l, i)| ElementRef::new(l, i)).collect();
            println!("refused by Fireworks MX, {what}: FireCraft can merge down {}", d.can_merge_down());
        }
    }
    for (case, src, sel) in CASES {
        let Ok(mx) = open(&dir.join(format!("fw_{case}.png"))) else {
            continue;
        };
        let mut d = DocState::new(open(&dir.join(format!("{src}.png")))?);
        d.selection = sel.iter().map(|&(l, i)| ElementRef::new(l, i)).collect();
        if case.starts_with("md_") {
            d.merge_down();
        } else {
            d.flatten_selection();
        }
        let Some(&r) = d.selection.first() else {
            println!("{case}: FireCraft flattened nothing");
            continue;
        };
        let counts = |doc: &Document| doc.layers.iter().map(|l| l.elements(0).len()).collect::<Vec<_>>();
        let (fc_counts, mx_counts) = (counts(&d.doc), counts(&mx));
        let fc = match d.element(r).map(|e| &e.kind) {
            Some(ElementKind::Bitmap(b)) => b.clone(),
            _ => return Err(format!("{case}: not a bitmap").into()),
        };
        let mx_el = mx.layers.get(r.layer).and_then(|l| l.elements(0).get(r.index));
        let Some((mx_bm, mx_visible)) = mx_el.and_then(|e| match &e.kind {
            ElementKind::Bitmap(b) => Some((b.clone(), e.visible)),
            _ => None,
        }) else {
            println!("{case}: FireCraft put it at {r:?}, Fireworks has no bitmap there (objects per layer FC {fc_counts:?} MX {mx_counts:?})");
            continue;
        };
        let fr = (fc.x, fc.y, fc.image.width(), fc.image.height());
        let mr = (mx_bm.x, mx_bm.y, mx_bm.image.width(), mx_bm.image.height());
        // Pixel differences over the union of both rectangles.
        let (x0, y0) = (fr.0.min(mr.0), fr.1.min(mr.1));
        let x1 = (fr.0 + fr.2 as i64).max(mr.0 + mr.2 as i64);
        let y1 = (fr.1 + fr.3 as i64).max(mr.1 + mr.3 as i64);
        let (mut differ, mut max, mut sum, mut alpha_differ) = (0usize, 0i32, 0i64, 0usize);
        let mut worst = None;
        for y in y0..y1 {
            for x in x0..x1 {
                let px = |b: &firecraft_doc::Bitmap| b.image.get(x - b.x, y - b.y).unwrap_or_default();
                let (a, b) = (px(&fc), px(&mx_bm));
                // Colour only counts where there's something to see.
                let dc = if a.a == 0 && b.a == 0 {
                    0
                } else {
                    [(a.r, b.r), (a.g, b.g), (a.b, b.b)]
                        .iter()
                        .map(|&(p, q)| (i32::from(p) - i32::from(q)).abs())
                        .max()
                        .unwrap_or(0)
                };
                let d = dc.max((i32::from(a.a) - i32::from(b.a)).abs());
                if a.a != b.a {
                    alpha_differ += 1;
                }
                if d > 0 {
                    differ += 1;
                    sum += i64::from(d);
                }
                if d > max {
                    max = d;
                    worst = Some((x, y, a, b));
                }
            }
        }
        println!(
            "{case}: at {r:?} (FC {fc_counts:?}, MX {mx_counts:?}); rect FC {fr:?} MX {mr:?}{}; {differ} px differ ({alpha_differ} in alpha), max {max}, mean {:.2}{}",
            if mx_visible { "" } else { " (MX: hidden)" },
            if differ > 0 { sum as f64 / differ as f64 } else { 0.0 },
            worst.map_or(String::new(), |(x, y, a, b)| format!(", worst at {x},{y}: FC {a:?} MX {b:?}"))
        );
    }
    Ok(())
}
