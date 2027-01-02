#[path = "src/dictionary_pack.rs"]
mod dictionary_pack;

fn main() {
    println!("cargo:rerun-if-changed=../setvar-dictionaries");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    for lang in ["en", "de", "zh"] {
        let root = std::path::Path::new("../setvar-dictionaries").join(lang);
        let pack = dictionary_pack::assemble(|file| {
            std::fs::read_to_string(root.join(file)).map_err(|e| format!("{lang}/{file}: {e}"))
        })
        .unwrap_or_else(|e| panic!("Invalid Setvar dictionary {lang}: {e}"));
        std::fs::write(out.join(format!("setvar-dictionary.{lang}.json")), pack).unwrap();
    }
    // the interface texts come from the game's translation tables
    println!("cargo:rerun-if-changed=../../crates/omsi-app/locales");
    // Rebuild the embedded page when any launcher UI asset changes.
    println!("cargo:rerun-if-changed=../ui");
    tauri_build::build()
}
