//! `cargo run -p affice-slides --example convert_slides -- in.pptx out.pptx` — converts between presentation formats.
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ext = |p: &str| p.rsplit('.').next().unwrap_or("").to_string();
    let bytes = std::fs::read(&args[1]).expect("read input");
    let p = affice_slides::io::open(&bytes, &ext(&args[1])).expect("open");
    let fmt = affice_slides::io::SlidesFormat::from_ext(&ext(&args[2])).expect("output format");
    std::fs::write(&args[2], affice_slides::io::save(&p, fmt).expect("save")).expect("write");
    eprint!("{}", p.outline());
}
