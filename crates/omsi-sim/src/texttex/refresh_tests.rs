use super::*;

#[test]
fn explicit_refresh_discovers_nested_fonts_and_retries_cached_misses() {
    let root = std::env::temp_dir().join(format!("openomsi-font-refresh-{}", std::process::id()));
    std::fs::create_dir_all(root.join("Fonts")).unwrap();
    let mut lib = FontLibrary::only(&root);
    let decode = |_: &Path| Some((2, 8, vec![255; 64]));
    assert!(lib.get("New font", &decode).is_none());
    assert!(lib.available_names().is_empty());

    let folder = root.join("Fonts/Pack/Nested");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("new.oft"),
        "[newfont]\nNew font\ncolor.bmp\nalpha.bmp\n8\n0\n",
    )
    .unwrap();
    // Normal lookups keep using the index instead of walking folders every frame.
    assert!(lib.get("New font", &decode).is_none());
    lib.refresh_index();
    assert_eq!(lib.available_names(), ["New font"]);
    let atlas = lib.get("New font", &decode).unwrap();
    lib.refresh_index();
    assert!(Arc::ptr_eq(
        &atlas,
        &lib.get("New font", &|_| panic!("decoded working font again"))
            .unwrap()
    ));
    std::fs::remove_dir_all(root).unwrap();
}
