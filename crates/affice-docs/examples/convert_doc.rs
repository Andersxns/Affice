//! `cargo run -p affice-docs --example convert_doc -- in.docx out.odt` — converts between document formats.
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (input, output) = (&args[1], &args[2]);
    let ext = |p: &str| p.rsplit('.').next().unwrap_or("").to_string();
    let bytes = std::fs::read(input).expect("read input");
    let doc = affice_docs::io::open(&bytes, &ext(input)).expect("open");
    let fmt = affice_docs::io::DocFormat::from_ext(&ext(output)).expect("output format");
    std::fs::write(output, affice_docs::io::save(&doc, fmt).expect("save")).expect("write");
    eprintln!("{} blocks, {} words", doc.blocks.len(), doc.word_count().0);
}
