/// Embed the runtime-only loading artwork when the official asset package is installed (the
/// background photos are embedded by `omsi-photos`).
fn main() {
    let source = std::path::Path::new("../../assets/loading");
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("build directory"));
    for file in ["wordmark.png", "mark.png", "mark-frames.json"] {
        let path = source.join(file);
        println!("cargo:rerun-if-changed={}", path.display());
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => panic!("{}: {error}", path.display()),
        };
        std::fs::write(output.join(file), bytes).expect("write loading asset");
    }
}
