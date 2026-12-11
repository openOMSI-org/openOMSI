/// Embed the runtime-only loading artwork when the official asset package is installed.
fn main() {
    let source = std::path::Path::new("../../assets/loading");
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("build directory"));
    let directory = source.join("backgrounds");
    println!("cargo:rerun-if-changed={}", directory.display());
    let mut backgrounds = std::fs::read_dir(&directory)
        .into_iter()
        .flatten()
        .map(|entry| entry.expect("read loading background").path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("webp"))
        })
        .collect::<Vec<_>>();
    backgrounds.sort_unstable();
    let mut catalog = String::from("&[\n");
    for path in backgrounds.into_iter().take(64) {
        let name = path
            .file_name()
            .expect("loading image filename")
            .to_str()
            .expect("UTF-8 community photo name");
        let path = path.canonicalize().expect("loading image path");
        let size = path.metadata().expect("loading image metadata").len();
        assert!(
            size <= 12 * 1024 * 1024,
            "loading image exceeds the decoding limit"
        );
        catalog.push_str(&format!("    ({name:?}, include_bytes!({path:?})),\n"));
    }
    catalog.push_str("]\n");
    std::fs::write(output.join("backgrounds.rs"), catalog).expect("write background catalog");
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
