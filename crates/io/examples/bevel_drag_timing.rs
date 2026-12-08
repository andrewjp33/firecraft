//! Time Bevel Boss as a slider drag sees it: eye3's 1000 px cone applied repeatedly with the
//! Height changing (the outline distances are reused), then the Width, then the Smoothness, then the Height again (smoothed).
use firecraft_raster::plugins::BevelBoss;
use firecraft_raster::{Rgba, RgbaImage};

fn main() {
    let n = 1010u32;
    let mut img = RgbaImage::new(n, n, Rgba::TRANSPARENT);
    let c = n as f64 / 2.0;
    for y in 0..n {
        for x in 0..n {
            let d = ((x as f64 + 0.5 - c).powi(2) + (y as f64 + 0.5 - c).powi(2)).sqrt();
            let a = (500.0 - d + 0.5).clamp(0.0, 1.0);
            if a > 0.0 {
                img.set(x as i64, y as i64, Rgba::new(200, 60, 200, (a * 255.0).round() as u8));
            }
        }
    }
    let mut b = BevelBoss {
        width: 1000.0,
        height: 50.0,
        smoothness: 0.0,
        outside: false,
        shade_interior: true,
        direction: 135.0,
        inclination: 45.0,
        brightness: 100.0,
        highlight_size: 100.0,
        highlight: Rgba::WHITE,
        shadow: Rgba::BLACK,
        profile: vec![(0.0, 0.423), (1.0, 0.0)],
        profile_sharp: vec![false, false],
        darken: 0.0,
    };
    for step in 0..12 {
        if step >= 9 {
            b.height = 40.0 + step as f32;
        } else if step >= 6 {
            b.smoothness = 100.0 - step as f32;
        } else if step >= 3 {
            b.width = 1000.0 - step as f32 * 10.0;
        } else {
            b.height = 50.0 + step as f32;
        }
        let mut work = img.clone();
        let t = std::time::Instant::now();
        b.apply(&mut work);
        println!("width {} height {} smoothness {}: {:?}", b.width, b.height, b.smoothness, t.elapsed());
    }
}
