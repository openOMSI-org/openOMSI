//! A crash outside Rust leaves the module it happened in, on Windows.
#![cfg(all(windows, target_arch = "x86_64"))]

#[test]
fn a_crash_in_a_library_names_it() {
    if let Some(kind) = std::env::var_os("OMSI_TEST_CRASH") {
        omsi_platform::diagnostics::game_started(true);
        if kind == "call" {
            let nowhere = std::hint::black_box(0usize);
            unsafe { std::arch::asm!("call {}", in(reg) nowhere, clobber_abi("system")) };
        }
        unsafe { std::arch::asm!("mov byte ptr [{}], 1", in(reg) std::hint::black_box(0usize)) };
    }
    let written = crash("write");
    assert!(written[0].starts_with("crashing.exe+0x"), "{written:?}");
    assert!(written.len() > 1, "{written:?}");
    let called = crash("call");
    assert_eq!(called[0], "unknown", "{called:?}");
}

/// The stack in the record of a game that crashed this way.
fn crash(kind: &str) -> Vec<String> {
    let home =
        std::env::temp_dir().join(format!("omsi-native-crash-{kind}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    // (the test's own name ends in a long number, which the record leaves out)
    let program = home.join("crashing.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
    let ended = std::process::Command::new(program)
        .args(["--exact", "a_crash_in_a_library_names_it"])
        .env("OMSI_TEST_CRASH", kind)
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
    let _ = std::fs::remove_dir_all(&home);
    let stack = record["error"]["stack"].as_array().unwrap();
    stack.iter().map(|s| s.as_str().unwrap().into()).collect()
}
