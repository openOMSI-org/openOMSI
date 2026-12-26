//! Lists the files under `src/builtin` for `builtin.rs`: (place under the content root, bytes).

use std::hash::{Hash, Hasher};
use std::path::Path;

fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            walk(&path, root, out);
        } else if !path.file_name().unwrap().to_string_lossy().starts_with('.') {
            let rel = path.strip_prefix(root).unwrap().to_str().unwrap();
            out.push(rel.replace('\\', "/"));
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=src/builtin");
    let root = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("src/builtin");
    let mut files = Vec::new();
    walk(&root, &root, &mut files);
    files.sort();
    let mut hash = std::hash::DefaultHasher::new();
    for f in &files {
        (f, std::fs::read(root.join(f)).unwrap()).hash(&mut hash);
    }
    println!("cargo:rustc-env=BUILTIN_HASH={:016x}", hash.finish());
    let list: String = files
        .iter()
        .map(|f| {
            let path = root.join(f);
            format!("({f:?}, include_bytes!({:?})),\n", path.to_str().unwrap())
        })
        .collect();
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("builtin.rs");
    std::fs::write(out, format!("&[\n{list}]\n")).unwrap();
}
