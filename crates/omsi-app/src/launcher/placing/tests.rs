use super::*;

#[test]
fn old_preview_failures_do_not_block_a_new_version() {
    let dir = std::env::temp_dir().join(format!(
        "openomsi-preview-old-failures-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bus = "Vehicles/test/bus.bus";
    std::fs::write(dir.join("showroom-skip.txt"), bus).unwrap();
    std::fs::write(dir.join("showroom-placing.txt"), bus).unwrap();
    std::fs::write(preview_guard_path(&dir, "skip", "0.1.1"), bus).unwrap();
    std::fs::write(preview_guard_path(&dir, "placing", "0.1.1"), bus).unwrap();

    assert!(!preview_is_skipped(&dir, "0.1.2", bus));
    assert!(!preview_guard_path(&dir, "skip", "0.1.2").exists());
    assert!(preview_guard_path(&dir, "placing", "0.1.1").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_preview_unfinished_twice_is_blocked_in_the_same_version() {
    let dir = std::env::temp_dir().join(format!(
        "openomsi-preview-current-failure-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bus = "Vehicles/test/bus.bus";
    let mark = preview_guard_path(&dir, "placing", "0.1.1");
    std::fs::write(&mark, bus).unwrap();
    assert!(!preview_is_skipped(&dir, "0.1.1", bus), "once is no hang");
    assert!(!mark.exists());
    preview_worked(&dir, "0.1.1", bus);
    std::fs::write(&mark, bus).unwrap();
    assert!(!preview_is_skipped(&dir, "0.1.1", bus), "it worked since");
    std::fs::write(&mark, bus).unwrap();

    assert!(preview_is_skipped(&dir, "0.1.1", bus));
    assert!(!mark.exists());
    assert!(preview_is_skipped(&dir, "0.1.1", bus));
    assert!(!preview_is_skipped(
        &dir,
        "0.1.1",
        "Vehicles/test/other.bus"
    ));
    assert!(!preview_is_skipped(&dir, "0.1.2", bus));
    std::fs::remove_dir_all(dir).unwrap();
}
