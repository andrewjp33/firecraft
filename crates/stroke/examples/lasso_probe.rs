//! Fill coverage of a polygon as Fireworks rasterizes paths, printed as a PGM (stdout), for
//! comparing with Fireworks MX's Lasso selections.
//!
//!   cargo run -p firecraft-stroke --example lasso_probe -- W H MODE "x,y x,y ..."
//!
//! MODE: hard-nz, hard-eo, aa-winding, aa-xor, aa-lasso, hard-lasso.
use firecraft_stroke::coverage::{coverage_hard, coverage_lasso, coverage_lasso_hard, coverage_winding, coverage_xor};
use firecraft_stroke::support::geom::{IRect, Vec2};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (Some(w), Some(h), Some(mode), Some(pts)) = (a.first(), a.get(1), a.get(2), a.get(3)) else {
        eprintln!("usage: lasso_probe W H MODE \"x,y ...\"");
        return;
    };
    let (w, h): (i32, i32) = (w.parse().unwrap_or(0), h.parse().unwrap_or(0));
    let poly: Vec<Vec2> = pts
        .split_whitespace()
        .filter_map(|p| p.split_once(','))
        .filter_map(|(x, y)| Some(Vec2::new(x.parse().ok()?, y.parse().ok()?)))
        .collect();
    let polys = [poly.as_slice()];
    let r = IRect::new(0, 0, w, h);
    let cov = match mode.as_str() {
        "hard-nz" => coverage_hard(&polys, r, true),
        "hard-eo" => coverage_hard(&polys, r, false),
        "aa-winding" => coverage_winding(&polys, r),
        "aa-lasso" => coverage_lasso(&polys, r),
        "hard-lasso" => coverage_lasso_hard(&polys, r),
        _ => coverage_xor(&polys, r),
    };
    print!("P2\n{w} {h}\n255\n");
    for row in cov.data.chunks(w.max(1) as usize) {
        println!("{}", row.iter().map(u8::to_string).collect::<Vec<_>>().join(" "));
    }
}
