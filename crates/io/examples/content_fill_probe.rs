//! Content-Aware Fill on a flat picture, timed.
//! `content_fill_probe IN.png OUT.png EVEN SEED x,y,w,h[,o] ...` (`o`: an ellipse in that box;
//! EVEN: 1 evens out the joins, 0 copies exactly).
use firecraft_raster::content_fill::{ContentFillOptions, content_fill};
use firecraft_raster::{Mask, RgbaImage};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, output, even, seed, areas @ ..] = args.as_slice() else {
        return Err("usage: IN OUT EVEN SEED x,y,w,h[,o] ...".into());
    };
    let doc = firecraft_io::open(&std::fs::read(input)?, None)?;
    let mut image: RgbaImage = firecraft_io::decode_png(&firecraft_io::export_png(&doc)?)?;
    let mut mask = Mask::new(image.width(), image.height());
    for a in areas {
        let v: Vec<&str> = a.split(',').collect();
        let [x, y, w, h, kind @ ..] = v.as_slice() else { return Err("bad area".into()) };
        let (x, y, w, h): (i64, i64, i64, i64) = (x.parse()?, y.parse()?, w.parse()?, h.parse()?);
        for j in 0..h {
            for i in 0..w {
                let (u, v) = ((2 * i + 1 - w) as f64 / w as f64, (2 * j + 1 - h) as f64 / h as f64);
                if kind.is_empty() || u * u + v * v <= 1.0 {
                    mask.set(x + i, y + j, 255);
                }
            }
        }
    }
    let n = mask.data().iter().filter(|v| **v > 0).count();
    let start = std::time::Instant::now();
    let done = content_fill(&mut image, &mask, ContentFillOptions { seed: seed.parse()?, even_out: even == "1", picture: None });
    println!("{done} {n} pixels {:?}", start.elapsed());
    std::fs::write(output, firecraft_io::encode_png(&image, 72.0)?)?;
    Ok(())
}
