//! Edit every text record (`TXTv`) of a Fireworks PNG, to see how Fireworks reads a variant:
//! text_edit IN.png OUT.png OP...
//!
//! OPs, applied in order to each text: `run-font:OLD=NEW` (the runs' `TFSv/FONs`), `font:NEW`
//! (the record's own `FONs`), `cft:NEW` (`CFTs`), `bold:0|1` (every `BOLb`), `add-dta` (an empty `DTAv`), `add:TAGi=HEX` / `add:TAGb=0|1` (when missing), `unique-rnd` (a
//! different `RNDi` each), `tfs-full` (the run attributes repeated at the start of `TFSv`), `shift:TAG=DELTA` (a
//! point text's float field moved; `shift-box:` a box's), `no-cft`,
//! `no-image` (drop the stored `IMGv`, so Fireworks lays the text out itself), `no-anchor` (drop `TFTi` and `LFAf`..`BOAf`).
use firecraft_fwpng::{FwPng, Node};
use std::io::Write;

fn edit(n: &mut Node, ops: &[String]) {
    static NEXT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0x0070_0000);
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
                "add-dta" => {
                    if n.child("DTA").is_none() {
                        n.children.push(Node::vector("DTA", vec![]));
                    }
                }
                "add" => {
                    // add:TAG=VALUE, an int (`i`) or bool (`b`) node, when missing.
                    let (tag, v) = arg.split_once('=').unwrap_or((arg, "0"));
                    if n.child(&tag[..3]).is_none() {
                        let node = match &tag[3..] {
                            "b" => Node::bool(&tag[..3], v == "1"),
                            _ => Node::int(&tag[..3], i64::from_str_radix(v, 16).unwrap_or(0)),
                        };
                        n.children.push(node);
                    }
                }
                "unique-rnd" => {
                    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    n.children.iter_mut().filter(|c| c.is("RND")).for_each(|c| *c = Node::int("RND", id));
                }
                "tfs-full" => {
                    // The record's own run attributes again at the start of `TFSv`, as CS writes.
                    const ATTRS: [&str; 14] =
                        ["FON", "PTS", "BOL", "ITL", "UND", "HSC", "RKN", "BLS", "LED", "LDM", "JST", "PIN", "PSB", "PSA"];
                    let mut head: Vec<Node> = ATTRS.iter().filter_map(|t| n.child(t).cloned()).collect();
                    if let Some(fcl) = n.child("PAT").and_then(|p| p.child("FCL")).cloned() {
                        let at = head.iter().position(|c| c.is("PIN")).unwrap_or(head.len());
                        head.insert(at, fcl);
                    }
                    if let Some(t) = n.children.iter_mut().find(|c| c.is("TFS")) {
                        t.children.splice(0..0, head);
                    }
                }
                "shift" | "shift-box" => {
                    // shift:TAG=DELTA on point text (`TFTi` 0) only, e.g. shift:TOA=10.
                    let (tag, v) = arg.split_once('=').unwrap_or((arg, "0"));
                    let d: f64 = v.parse().unwrap_or(0.0);
                    if n.int_of("TFT") == Some(if name == "shift" { 0 } else { 1 })
                        && let Some(c) = n.children.iter_mut().find(|c| c.is(&tag[..3]))
                        && let Some(x) = c.as_float()
                    {
                        *c = Node::float(&tag[..3], x + d);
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
