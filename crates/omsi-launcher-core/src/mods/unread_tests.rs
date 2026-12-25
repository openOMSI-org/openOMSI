//! The list of mods when its file cannot be read.

use super::*;

#[test]
fn a_list_that_cannot_be_read_is_not_written_over() {
    let c = std::env::temp_dir().join(format!("openomsi_mods_unread_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&c);
    std::fs::create_dir_all(c.join("Vehicles/Big Bus")).unwrap();
    std::fs::write(c.join("Vehicles/Big Bus/big.bus"), b"[name]").unwrap();
    let f = registry_file(&c);
    // (a folder in the file's place: there, and not readable)
    std::fs::create_dir_all(&f).unwrap();
    record(&c, "Big Bus", &["Vehicles/Big Bus".into()], &[]);
    assert!(set_enabled_in(&c, "Big Bus", false, &[c.clone()]).is_err());
    assert!(c.join("Vehicles/Big Bus/big.bus").is_file());
    std::fs::remove_dir(&f).unwrap();
    // a damaged one is kept beside the new one
    std::fs::write(&f, "{\"mods\": [").unwrap();
    record(&c, "Big Bus", &["Vehicles/Big Bus".into()], &[]);
    assert_eq!(
        std::fs::read_to_string(f.with_file_name(".mods.json.damaged")).unwrap(),
        "{\"mods\": ["
    );
    assert_eq!(load(&c).mods.len(), 1);
    let _ = std::fs::remove_dir_all(&c);
}
