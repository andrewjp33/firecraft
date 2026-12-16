//! Layers panel thumbnails (the panel itself is in the interface, whose code debug builds don't
//! optimize; this goes over every pixel of the object).

use firecraft_raster::{Rgba, RgbaImage};

use crate::{Element, MaskMode, RenderCtx};

/// `elements` at their place on the `page` (width, height), averaged down to fit `size`,
/// transparent around them. `mask`: drawn grey on black, how much it reveals by this mode.
pub fn thumbnail(
    elements: &[Element],
    mask: Option<MaskMode>,
    page: (u32, u32),
    size: (u32, u32),
    ctx: &RenderCtx,
) -> RgbaImage {
    let (tw, th) = size;
    let mut out = RgbaImage::new(tw, th, Rgba::TRANSPARENT);
    let (pw, ph) = (page.0.max(1) as f64, page.1.max(1) as f64);
    let s = (tw as f64 / pw).min(th as f64 / ph);
    // The page's place in the picture.
    let (ox, oy) = ((tw as f64 - pw * s) / 2.0, (th as f64 - ph * s) / 2.0);
    // Sums of premultiplied colour per thumbnail pixel.
    let mut acc = vec![[0f64; 4]; (tw * th) as usize];
    for el in elements {
        // A hidden object still shows in its thumbnail.
        let shown;
        let el = if el.visible && el.opacity > 0.0 {
            el
        } else {
            shown = Element { visible: true, opacity: if el.opacity > 0.0 { el.opacity } else { 100.0 }, ..el.clone() };
            &shown
        };
        // Only the part on the page counts (thumbnails show the page).
        let Some((rx, ry, rw, rh)) = el.full_region(ctx) else { continue };
        let (x0, y0) = (rx.max(0), ry.max(0));
        let (x1, y1) = ((rx + rw as i64).min(page.0 as i64), (ry + rh as i64).min(page.1 as i64));
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let mut img = RgbaImage::new((x1 - x0) as u32, (y1 - y0) as u32, Rgba::TRANSPARENT);
        crate::render_kept_onto(el, &mut img, x0, y0, ctx);
        for y in 0..img.height() as i64 {
            let ty = oy + (y0 + y) as f64 * s;
            for x in 0..img.width() as i64 {
                let Some(px) = img.get(x, y) else { continue };
                if px.a == 0 {
                    continue;
                }
                let tx = ox + (x0 + x) as f64 * s;
                // The thumbnail pixels this page pixel lands on (one, or a block on a page
                // smaller than the thumbnail).
                let (cx0, cy0) = (tx as i64, ty as i64);
                let (cx1, cy1) = ((tx + s) as i64, (ty + s) as i64);
                let (cx1, cy1) = (cx1.max(cx0 + 1), cy1.max(cy0 + 1));
                let a = px.a as f64 / 255.0;
                let (r, g, b) = match mask {
                    // A mask: how much it reveals, as grey.
                    Some(mode) => {
                        let v = match mode {
                            // The luma masks reveal by (Fireworks' weights, as rendering).
                            MaskMode::Grayscale => {
                                ((px.r as u32 * 109 + px.g as u32 * 366 + px.b as u32 * 37) >> 9) as f64 * a
                            }
                            MaskMode::Alpha | MaskMode::PathOutline => 255.0 * a,
                        };
                        (v, v, v)
                    }
                    None => (px.r as f64 * a, px.g as f64 * a, px.b as f64 * a),
                };
                for cy in cy0.max(0)..cy1.min(th as i64) {
                    for cx in cx0.max(0)..cx1.min(tw as i64) {
                        if let Some(c) = acc.get_mut((cy * tw as i64 + cx) as usize) {
                            c[0] += r;
                            c[1] += g;
                            c[2] += b;
                            c[3] += if mask.is_some() { 255.0 } else { a * 255.0 };
                        }
                    }
                }
            }
        }
    }
    // Each thumbnail pixel covers 1/s^2 page pixels.
    let cover = (1.0 / (s * s)).max(1.0);
    for (i, c) in acc.iter().enumerate() {
        let (x, y) = ((i as u32 % tw) as i64, (i as u32 / tw) as i64);
        if mask.is_some() {
            // Grey on black, opaque.
            let v = (c[0] / cover).round().clamp(0.0, 255.0) as u8;
            if c[3] > 0.0 {
                out.set(x, y, Rgba::new(v, v, v, 255));
            }
            continue;
        }
        let a = (c[3] / cover).clamp(0.0, 255.0);
        if a <= 0.0 {
            continue;
        }
        let un = |v: f64| (v / cover * 255.0 / a).round().clamp(0.0, 255.0) as u8;
        out.set(x, y, Rgba::new(un(c[0]), un(c[1]), un(c[2]), a.round() as u8));
    }
    out
}
