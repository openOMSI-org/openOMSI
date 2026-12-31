//! A crash outside Rust leaves the module it happened in, on Windows.
#![cfg(windows)]

#[test]
fn a_crash_in_a_library_names_it() {
    if std::env::var_os("OMSI_TEST_CRASH").is_some() {
        omsi_platform::diagnostics::game_started(true);
        unsafe { std::ptr::null_mut::<u8>().write_volatile(1) };
    }
    let home = std::env::temp_dir().join(format!("omsi-native-crash-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let ended = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "a_crash_in_a_library_names_it"])
        .env("OMSI_TEST_CRASH", "1")
        .env("OMSI_USER_DIR", &home)
        .status()
        .unwrap();
    assert_eq!(ended.code(), Some(0xc000_0005_u32 as i32));
    let record = std::fs::read_dir(home.join("diagnostics"))
        .unwrap()
        .flatten()
        .map(|f| std::fs::read_to_string(f.path()).unwrap())
        .find(|t| t.contains("access violation"))
        .expect("no record of the crash");
    let record: serde_json::Value = serde_json::from_str(&record).unwrap();
    let stack = record["error"]["stack"].as_array().unwrap();
    assert!(
        stack[0].as_str().unwrap().starts_with("native_crash"),
        "{stack:?}"
    );
    assert!(stack.len() > 1, "{stack:?}");
    let _ = std::fs::remove_dir_all(&home);
}
