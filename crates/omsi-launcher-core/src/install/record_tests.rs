use super::*;

#[test]
fn a_record_has_one_folder_a_line() {
    for bad in ["a/b\nVehicles/c", "Vehicles/Foo\r/x.bus"] {
        assert_eq!(safe_rel(bad), None, "{bad:?}");
    }
    assert!(safe_rel("Vehicles/Foo/Icon\r").is_some());
}

#[test]
fn an_uninstalled_mod_takes_no_whole_content_folder_along() {
    let content = std::env::temp_dir().join(format!("omsi-records-{}", std::process::id()));
    let records = content.join("Mods").join(RECORDS);
    for dir in ["Vehicles/Old", "Vehicles/Big Bus", "maps/Hill Town"] {
        std::fs::create_dir_all(content.join(dir)).unwrap();
    }
    std::fs::create_dir_all(&records).unwrap();
    let text = "Vehicles\nmaps/\nVehicles/Big Bus\n";
    std::fs::write(records.join("Big Bus.txt"), text).unwrap();
    let gone = uninstall_removed_now(&content);
    let left = |dir: &str| content.join(dir).is_dir();
    let left = ["Vehicles/Old", "maps/Hill Town", "Vehicles/Big Bus"].map(left);
    let _ = std::fs::remove_dir_all(&content);
    assert_eq!((gone, left), (vec!["Big Bus".into()], [true, true, false]));
}
