//! Variants of a Fireworks document for oracle probes of an effect:
//! effect_variant <in.png> <out.png> [arg...]
//!
//! Arguments, applied in order to every top-level element (all layers, frame 1):
//! - `transparent`: no canvas colour, so the render keeps the effect's alpha;
//! - `fx<N>.<key>=<value>`: set parameter `key` of Live Effect N (0-based), e.g.
//!   `fx0.external_filter_key__TApe=50`;
//! - `drop<N>`: remove Live Effect N;
//! - `bitmap=<file.png>`: replace the first bitmap element's image (placed at 0,0);
//! - `at=<x>,<y>`: move the first bitmap element's image there;
//! - `only=<n>`: keep only the n-th top-level element of the first layer (0-based);
//! - `edit_text`: mark text as edited, so FireCraft draws it (and its effects) itself instead
//!   of showing the image Fireworks stored;
//! - `render=<file.png>`: also write FireCraft's render (Classic colour math) of the variant.
//!
//! Re-save `out.png` through tools/fwmx-oracle/fw_inspect.sh for Fireworks MX's render.
use firecraft_doc::ElementKind;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [input, out, rest @ ..] = a.as_slice() else {
        return Err("usage: effect_variant <in.png> <out.png> [arg...]".into());
    };
    let mut doc = firecraft_io::open(&std::fs::read(input)?, Some(input.clone()))?;
    let mut render = None;
    for arg in rest {
        if arg == "transparent" {
            doc.canvas = None;
        } else if let Some(n) = arg.strip_prefix("only=") {
            let n: usize = n.parse()?;
            if let Some(els) = doc.layers.first_mut().and_then(|l| l.elements_mut(0)) {
                let keep = els.get(n).cloned().ok_or("only=: no such element")?;
                els.clear();
                els.push(keep);
            }
        } else if arg == "edit_text" {
            for layer in &mut doc.layers {
                for el in layer.elements_mut(0).into_iter().flatten() {
                    if let ElementKind::Text(t) = &mut el.kind {
                        t.edited = true;
                    }
                }
            }
        } else if let Some(f) = arg.strip_prefix("render=") {
            render = Some(f.to_owned());
        } else if let Some(f) = arg.strip_prefix("bitmap=") {
            let img = firecraft_io::decode_png(&std::fs::read(f)?)?;
            let mut done = false;
            for layer in &mut doc.layers {
                for el in layer.elements_mut(0).into_iter().flatten() {
                    if let (false, ElementKind::Bitmap(b)) = (done, &mut el.kind) {
                        b.x = 0;
                        b.y = 0;
                        b.image = img.clone();
                        done = true;
                    }
                }
            }
        } else if let Some(xy) = arg.strip_prefix("at=") {
            let (x, y) = xy.split_once(',').ok_or("at=<x>,<y>")?;
            let (x, y): (i64, i64) = (x.parse()?, y.parse()?);
            let mut done = false;
            for layer in &mut doc.layers {
                for el in layer.elements_mut(0).into_iter().flatten() {
                    if let (false, ElementKind::Bitmap(b)) = (done, &mut el.kind) {
                        b.x = x;
                        b.y = y;
                        done = true;
                    }
                }
            }
        } else if let Some(n) = arg.strip_prefix("drop") {
            let n: usize = n.parse()?;
            for layer in &mut doc.layers {
                for el in layer.elements_mut(0).into_iter().flatten() {
                    if n < el.effects.len() {
                        el.effects.remove(n);
                    }
                }
            }
        } else if let Some(spec) = arg.strip_prefix("fx") {
            let (n, kv) = spec.split_once('.').ok_or("fx<N>.<key>=<value>")?;
            let (k, v) = kv.split_once('=').ok_or("fx<N>.<key>=<value>")?;
            let n: usize = n.parse()?;
            for layer in &mut doc.layers {
                for el in layer.elements_mut(0).into_iter().flatten() {
                    if let Some(e) = el.effects.get_mut(n) {
                        e.set(k, v);
                    }
                }
            }
        } else {
            return Err(format!("unknown argument {arg}").into());
        }
    }
    std::fs::write(out, firecraft_io::save_fireworks_png(&doc)?)?;
    if let Some(f) = render {
        doc.color_math = firecraft_raster::ColorMath::Classic;
        std::fs::write(f, firecraft_io::encode_png(&doc.render(0), doc.resolution)?)?;
    }
    Ok(())
}
