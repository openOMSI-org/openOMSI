//! What a session on a map's own base (`omsi_cfg::own_base`) shares: another player has no copy
//! of that base, as everyone has one of OMSI 2, so its files go to them like a mod's.

use omsi_lan::mods::session_files;
use std::path::Path;

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn the_files_of_a_maps_own_base_go_to_who_joins() {
    let root = std::env::temp_dir().join(format!("openomsi-base-session-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    write(&root, "envir.cfg", "");
    write(&root, "Texture/sky.bmp", "");
    write(&root, "Weather/Clear.owt", "");
    write(&root, "maps/Example/global.cfg", "[name]\nExample\n");
    omsi_cfg::add_content_root(root.clone());
    let shared = || {
        omsi_cfg::content_changed();
        let (files, _) = session_files(
            "maps/Example/global.cfg",
            None,
            Some("Weather/Clear.owt"),
            Some(&root),
        );
        let mut names: Vec<String> = files.into_iter().map(|(rel, _)| rel).collect();
        names.sort();
        names
    };
    // as OMSI 2's folder it is taken to be on every machine
    assert!(shared().is_empty());
    write(
        &root,
        omsi_cfg::own_base::FILE,
        "[name]\nExample City\n[author]\nExample Studio\n[licence]\nCC BY 4.0\n",
    );
    assert_eq!(shared(), ["Weather/Clear.owt", "maps/Example/global.cfg"]);
    let _ = std::fs::remove_dir_all(&root);
}
