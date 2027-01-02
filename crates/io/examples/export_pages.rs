//! Export every page of a document, as a browser gets them: export_pages <in.png> <out.zip>
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [input, out] = a.as_slice() else { return Err("usage: export_pages <in.png> <out.zip>".into()) };
    let doc = firecraft_io::open(&std::fs::read(input)?, None)?;
    let files = firecraft_io::export::export_pages(&doc, None)?;
    let files = files.into_iter().map(|f| Ok((f.name, f.content.finish()?))).collect::<Result<Vec<_>, firecraft_io::Error>>()?;
    std::fs::write(out, firecraft_io::export::zip(&files))?;
    for (name, bytes) in &files {
        println!("{name}: {} bytes", bytes.len());
    }
    Ok(())
}
