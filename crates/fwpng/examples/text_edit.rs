//! Edit every text record (`TXTv`) of a Fireworks PNG, to see how Fireworks reads a variant:
//! text_edit IN.png OUT.png OP...
//!
//! OPs, applied in order to each text: `run-font:OLD=NEW` (the runs' `TFSv/FONs`), `font:NEW`
//! (the record's own `FONs`), `cft:NEW` (`CFTs`), `bold:0|1` (every `BOLb`), `no-cft`,
//! `no-image` (drop the stored `IMGv`, so Fireworks lays the text out itself), `no-anchor` (drop `TFTi` and `LFAf`..`BOAf`).
use firecraft_fwpng::{FwPng, Node};
use std::io::Write;

fn edit(n: &mut Node, ops: &[String]) {
    if n.is("TXT") {
        for op in ops {
            let (name, arg) = op.split_once(':').unwrap_or((op.as_str(), ""));
            match name {
                "run-font" => {
                    let (old, new) = arg.split_once('=').unwrap_or((arg, arg));
                    for t in n.children.iter_mut().filter(|c| c.is("TFS")) {
                        for f in t.children.iter_mut().filter(|c| c.is("FON") && c.text == old) {
                            f.text = new.to_owned();
                        }
                    }
                }
                "font" => n.children.iter_mut().filter(|c| c.is("FON")).for_each(|f| f.text = arg.to_owned()),
                "cft" => n.children.iter_mut().filter(|c| c.is("CFT")).for_each(|f| f.text = arg.to_owned()),
                "bold" => {
                    let set = |c: &mut Node| {
                        if c.is("BOL") {
                            c.text = arg.to_owned();
                        }
                    };
                    n.children.iter_mut().for_each(set);
                    for t in n.children.iter_mut().filter(|c| c.is("TFS")) {
                        t.children.iter_mut().for_each(set);
                    }
                }
                "no-cft" => n.children.retain(|c| !c.is("CFT")),
                "no-image" => n.children.retain(|c| !c.is("IMG")),
                "no-anchor" => n
                    .children
                    .retain(|c| !["TFT", "LFA", "TOA", "RIA", "BOA"].iter().any(|t| c.is(t))),
                _ => eprintln!("unknown op {op}"),
            }
        }
    }
    for c in &mut n.children {
        edit(c, ops);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [input, out, ops @ ..] = a.as_slice() else {
        return Err("usage: text_edit IN.png OUT.png OP...".into());
    };
    let mut fw = FwPng::read(&std::fs::read(input)?)?;
    let mut tree = fw.tree()?.ok_or("no document")?;
    edit(&mut tree, ops);
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(&tree.to_bytes())?;
    let data = z.finish()?;
    if let Some(c) = fw.chunks.iter_mut().find(|c| c.is(b"mkTS")) {
        c.data = data;
    }
    std::fs::write(out, fw.to_bytes())?;
    Ok(())
}
