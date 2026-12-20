//! Replace the script of every Auto Shape in a Fireworks PNG, to try a script in Fireworks CS:
//! swap_shape_script <in.png> <script.js> <out.png>
use firecraft_fwpng::{FwPng, Node};

fn swap(n: &mut Node, script: &str, count: &mut usize) {
    if n.is("ISS")
        && let Some(j) = n.child_mut("JSV")
    {
        j.children = vec![Node::string("JSS", script)];
        *count += 1;
    }
    for c in &mut n.children {
        swap(c, script, count);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().collect();
    let (input, script, out) = (a.get(1).ok_or("in")?, a.get(2).ok_or("script")?, a.get(3).ok_or("out")?);
    let mut png = FwPng::read(&std::fs::read(input)?)?;
    let script = std::fs::read_to_string(script)?;
    let mut tree = png.tree()?.ok_or("not a Fireworks PNG")?;
    let (mut pages, secondary) = (png.pages()?, png.secondary_tree()?);
    let mut count = 0;
    std::iter::once(&mut tree).chain(&mut pages).for_each(|n| swap(n, &script, &mut count));
    // The picture and the bitmaps' tiles stay as they are; the rest is put together again.
    let tiles: Vec<_> = png.chunks.iter().filter(|c| c.is(b"mkBT")).cloned().collect();
    png.chunks.retain(|c| ![b"mkBF", b"mkTS", b"mkBS", b"mkBT", b"prVW", b"iTXt"].iter().any(|k| c.is(k)));
    let mut new = FwPng::assemble(&png.to_bytes(), &tree, &pages, secondary.as_ref(), &[], &[])?;
    let at = new.chunks.iter().position(|c| c.is(b"IDAT")).ok_or("no IDAT")?;
    new.chunks.splice(at..at, tiles);
    std::fs::write(out, new.to_bytes())?;
    println!("{count} script(s) replaced");
    Ok(())
}
